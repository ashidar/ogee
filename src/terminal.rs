//! Integrated terminal backed by a pseudo-terminal and `vt100` screen model.
//!
//! The child process runs in its own PTY, so the host terminal stays in raw
//! mode. Reader and waiter threads turn PTY output and process exit into
//! messages, which [`TerminalSession::drain`] applies on the UI thread. The UI
//! renders the parsed screen grid; raw PTY bytes are never written to stdout.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Lines of history kept above the live terminal screen.
pub const SCROLLBACK_LINES: usize = 2_000;

enum TerminalMessage {
    Output(Vec<u8>),
    Exited(String),
}

/// One running shell and its parsed screen state.
pub struct TerminalSession {
    master: Box<dyn MasterPty + Send>,
    writer: Option<Box<dyn Write + Send>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    rx: Receiver<TerminalMessage>,
    parser: vt100::Parser,
    cols: u16,
    rows: u16,
    exited: Option<String>,
}

impl TerminalSession {
    /// Start the user's shell in `cwd`.
    pub fn spawn(cwd: &Path, cols: u16, rows: u16) -> Result<Self> {
        let shell = std::env::var_os("SHELL")
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let mut command = CommandBuilder::new(shell);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        Self::spawn_command(command, cols, rows)
    }

    fn spawn_command(command: CommandBuilder, cols: u16, rows: u16) -> Result<Self> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let system = native_pty_system();
        let pair = system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to create a pseudo-terminal")?;
        let mut child = pair
            .slave
            .spawn_command(command)
            .context("failed to start shell")?;
        // The child owns the slave end now; keeping our copy open would stop
        // the master reader from seeing EOF when the shell exits.
        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .context("failed to read pseudo-terminal")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to write pseudo-terminal")?;
        let killer = child.clone_killer();

        let (tx, rx) = channel();
        let output_tx = tx.clone();
        thread::Builder::new()
            .name("og-terminal-output".to_string())
            .spawn(move || {
                let mut reader = reader;
                let mut buffer = [0u8; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => {
                            if output_tx
                                .send(TerminalMessage::Output(buffer[..read].to_vec()))
                                .is_err()
                            {
                                return;
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })
            .context("failed to start terminal reader")?;

        thread::Builder::new()
            .name("og-terminal-wait".to_string())
            .spawn(move || {
                let status = match child.wait() {
                    Ok(status) => status.to_string(),
                    Err(err) => format!("wait failed: {err}"),
                };
                let _ = tx.send(TerminalMessage::Exited(status));
            })
            .context("failed to start terminal waiter")?;

        let parser = vt100::Parser::new(
            NonZeroU16::new(rows).expect("rows is non-zero"),
            NonZeroU16::new(cols).expect("cols is non-zero"),
            SCROLLBACK_LINES,
        );

        Ok(Self {
            master: pair.master,
            writer: Some(writer),
            killer,
            rx,
            parser,
            cols,
            rows,
            exited: None,
        })
    }

    /// Apply pending PTY output and process-status messages.
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        loop {
            match self.rx.try_recv() {
                Ok(TerminalMessage::Output(bytes)) => {
                    self.parser.process(&bytes);
                    changed = true;
                }
                Ok(TerminalMessage::Exited(status)) => {
                    self.exited = Some(status);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.exited.is_none() {
                        self.exited = Some("process ended".to_string());
                        changed = true;
                    }
                    break;
                }
            }
        }
        changed
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn exited(&self) -> Option<&str> {
        self.exited.as_deref()
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    /// Resize the PTY and the parsed screen together.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let _ = self.master.resize(size);
        self.parser.set_size(
            NonZeroU16::new(rows).expect("rows is non-zero"),
            NonZeroU16::new(cols).expect("cols is non-zero"),
        );
    }

    pub fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let Some(writer) = self.writer.as_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "terminal is closed",
            ));
        };
        writer.write_all(bytes)?;
        writer.flush()
    }

    /// Scroll `lines` rows into history (positive) or toward the live screen
    /// (negative). Returns whether the viewport moved.
    pub fn scroll(&mut self, lines: isize) -> bool {
        let screen = self.parser.screen_mut();
        let max = screen.scrollback_len();
        let current = screen.scrollback();
        let next = if lines >= 0 {
            current.saturating_add(lines as usize).min(max)
        } else {
            current.saturating_sub(lines.unsigned_abs())
        };
        if next == current {
            return false;
        }
        screen.set_scrollback(next);
        true
    }

    /// Return the viewport to the live output.
    pub fn follow(&mut self) {
        self.parser.screen_mut().set_scrollback(0);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        // Drop the writer first so the slave side sees EOF, then make sure
        // the shell does not outlive the UI.
        self.writer.take();
        let _ = self.killer.kill();
    }
}

/// Serialise a crossterm key event into the bytes a terminal application
/// expects on its PTY input.
pub fn encode_key(key: &KeyEvent, application_cursor: bool) -> Vec<u8> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let mut out = Vec::new();

    match key.code {
        KeyCode::Char(ch) => {
            if ctrl {
                if let Some(byte) = control_byte(ch) {
                    if alt {
                        out.push(0x1b);
                    }
                    out.push(byte);
                } else if alt {
                    out.push(0x1b);
                    push_char(&mut out, ch);
                } else {
                    push_char(&mut out, ch);
                }
            } else {
                if alt {
                    out.push(0x1b);
                }
                push_char(&mut out, ch);
            }
        }
        KeyCode::Enter => {
            if alt {
                out.push(0x1b);
            }
            out.push(b'\r');
        }
        KeyCode::Backspace => {
            if alt {
                out.push(0x1b);
            }
            out.push(0x7f);
        }
        KeyCode::Tab => {
            if shift {
                out.extend_from_slice(b"\x1b[Z");
            } else {
                if alt {
                    out.push(0x1b);
                }
                out.push(b'\t');
            }
        }
        KeyCode::BackTab => out.extend_from_slice(b"\x1b[Z"),
        KeyCode::Esc => {
            out.push(0x1b);
        }
        KeyCode::Left => push_cursor_key(&mut out, 'D', key.modifiers, application_cursor),
        KeyCode::Right => push_cursor_key(&mut out, 'C', key.modifiers, application_cursor),
        KeyCode::Up => push_cursor_key(&mut out, 'A', key.modifiers, application_cursor),
        KeyCode::Down => push_cursor_key(&mut out, 'B', key.modifiers, application_cursor),
        KeyCode::Home => push_cursor_key(&mut out, 'H', key.modifiers, application_cursor),
        KeyCode::End => push_cursor_key(&mut out, 'F', key.modifiers, application_cursor),
        KeyCode::Insert => push_tilde_key(&mut out, 2, key.modifiers),
        KeyCode::Delete => push_tilde_key(&mut out, 3, key.modifiers),
        KeyCode::PageUp => push_tilde_key(&mut out, 5, key.modifiers),
        KeyCode::PageDown => push_tilde_key(&mut out, 6, key.modifiers),
        KeyCode::F(number) => push_function_key(&mut out, number, key.modifiers),
        KeyCode::Null => out.push(0),
        _ => {}
    }
    out
}

fn push_char(out: &mut Vec<u8>, ch: char) {
    let mut buffer = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
}

fn control_byte(ch: char) -> Option<u8> {
    match ch {
        'a'..='z' => Some((ch as u8) & 0x1f),
        'A'..='Z' => Some((ch.to_ascii_lowercase() as u8) & 0x1f),
        '@' | ' ' => Some(0),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' | '/' => Some(0x1f),
        '?' => Some(0x7f),
        _ => None,
    }
}

fn modifier_parameter(modifiers: KeyModifiers) -> u8 {
    let shift = modifiers.contains(KeyModifiers::SHIFT) as u8;
    let alt = modifiers.contains(KeyModifiers::ALT) as u8;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL) as u8;
    1 + shift + (alt << 1) + (ctrl << 2)
}

fn push_cursor_key(
    out: &mut Vec<u8>,
    final_byte: char,
    modifiers: KeyModifiers,
    application: bool,
) {
    let parameter = modifier_parameter(modifiers);
    if parameter > 1 {
        out.extend_from_slice(format!("\x1b[1;{parameter}{final_byte}").as_bytes());
    } else if application {
        out.extend_from_slice(format!("\x1bO{final_byte}").as_bytes());
    } else {
        out.extend_from_slice(format!("\x1b[{final_byte}").as_bytes());
    }
}

fn push_tilde_key(out: &mut Vec<u8>, number: u8, modifiers: KeyModifiers) {
    let parameter = modifier_parameter(modifiers);
    if parameter > 1 {
        out.extend_from_slice(format!("\x1b[{number};{parameter}~").as_bytes());
    } else {
        out.extend_from_slice(format!("\x1b[{number}~").as_bytes());
    }
}

fn push_function_key(out: &mut Vec<u8>, number: u8, modifiers: KeyModifiers) {
    let parameter = modifier_parameter(modifiers);
    if (1..=4).contains(&number) {
        let final_byte = (b'P' + (number - 1)) as char;
        if parameter > 1 {
            out.extend_from_slice(format!("\x1b[1;{parameter}{final_byte}").as_bytes());
        } else {
            out.extend_from_slice(format!("\x1bO{final_byte}").as_bytes());
        }
        return;
    }
    let code = match number {
        5 => 15,
        6 => 17,
        7 => 18,
        8 => 19,
        9 => 20,
        10 => 21,
        11 => 23,
        12 => 24,
        _ => return,
    };
    if parameter > 1 {
        out.extend_from_slice(format!("\x1b[{code};{parameter}~").as_bytes());
    } else {
        out.extend_from_slice(format!("\x1b[{code}~").as_bytes());
    }
}

/// Encode pasted text. Bracketed paste is wrapped only when the child asked
/// for it; otherwise newlines are sent as carriage returns so shells accept
/// them as Enter.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let mut out = Vec::with_capacity(text.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn ctrl_letters_become_control_codes() {
        assert_eq!(
            encode_key(&key(KeyCode::Char('c'), KeyModifiers::CONTROL), false),
            vec![0x03]
        );
        assert_eq!(
            encode_key(&key(KeyCode::Char('C'), KeyModifiers::CONTROL), false),
            vec![0x03]
        );
        assert_eq!(
            encode_key(&key(KeyCode::Char('p'), KeyModifiers::CONTROL), false),
            vec![0x10]
        );
    }

    #[test]
    fn alt_prefixes_a_character() {
        assert_eq!(
            encode_key(&key(KeyCode::Char('x'), KeyModifiers::ALT), false),
            b"\x1bx"
        );
        assert_eq!(
            encode_key(&key(KeyCode::Backspace, KeyModifiers::ALT), false),
            vec![0x1b, 0x7f]
        );
    }

    #[test]
    fn arrows_follow_application_cursor_mode() {
        let up = key(KeyCode::Up, KeyModifiers::NONE);
        assert_eq!(encode_key(&up, false), b"\x1b[A");
        assert_eq!(encode_key(&up, true), b"\x1bOA");
        assert_eq!(
            encode_key(&key(KeyCode::Right, KeyModifiers::CONTROL), false),
            b"\x1b[1;5C"
        );
    }

    #[test]
    fn function_keys_use_xterm_sequences() {
        assert_eq!(
            encode_key(&key(KeyCode::F(1), KeyModifiers::NONE), false),
            b"\x1bOP"
        );
        assert_eq!(
            encode_key(&key(KeyCode::F(5), KeyModifiers::NONE), false),
            b"\x1b[15~"
        );
        assert_eq!(
            encode_key(&key(KeyCode::F(12), KeyModifiers::CONTROL), false),
            b"\x1b[24;5~"
        );
    }

    #[test]
    fn shift_tab_and_unicode_input_are_encoded() {
        assert_eq!(
            encode_key(&key(KeyCode::BackTab, KeyModifiers::SHIFT), false),
            b"\x1b[Z"
        );
        assert_eq!(
            encode_key(&key(KeyCode::Char('あ'), KeyModifiers::NONE), false),
            "あ".as_bytes()
        );
    }

    #[test]
    fn paste_wraps_only_when_bracketed_mode_is_active() {
        assert_eq!(
            encode_paste("echo hi\n", true),
            b"\x1b[200~echo hi\n\x1b[201~"
        );
        assert_eq!(encode_paste("a\nb", false), b"a\rb");
    }

    #[cfg(unix)]
    #[test]
    fn scrollback_moves_through_older_lines_and_follow_returns() {
        let mut command = CommandBuilder::new("/bin/sh");
        command.args([
            "-c",
            "printf 'l1\\nl2\\nl3\\nl4\\nl5\\nl6\\nl7\\nl8\\nl9\\nl10\\n'",
        ]);
        let mut session = TerminalSession::spawn_command(command, 20, 3).expect("spawn");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            session.drain();
            if session.exited().is_some() && session.screen().contents().contains("l10") {
                break;
            }
            assert!(Instant::now() < deadline, "timed out waiting for output");
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(session.screen().scrollback(), 0);
        assert!(session.scroll(2));
        assert_eq!(session.screen().scrollback(), 2);
        assert!(session.screen().contents().contains("l8"));
        session.follow();
        assert_eq!(session.screen().scrollback(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn shell_output_reaches_the_screen_and_exit_is_reported() {
        let mut command = CommandBuilder::new("/bin/sh");
        command.args(["-c", "printf hello; exit 3"]);
        let mut session = TerminalSession::spawn_command(command, 40, 5).expect("spawn");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            session.drain();
            if session.exited().is_some() && session.screen().contents().contains("hello") {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for terminal output"
            );
            thread::sleep(Duration::from_millis(10));
        }
        assert!(session.screen().contents().contains("hello"));
        assert!(session.exited().is_some());
    }
}
