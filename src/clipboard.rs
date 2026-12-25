//! Clipboard integration for copying selections out of the TUI and pasting
//! text back into it.
//!
//! Native helpers are preferred because they do not depend on terminal
//! support; OSC 52 is the fallback for copying in terminals and SSH sessions
//! where no helper exists.

use std::io::Write;
use std::process::{Command, Stdio};

pub fn copy(text: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    if command("pbcopy", &[], text).is_ok() {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        for (program, args) in [
            ("wl-copy", &[][..]),
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
        ] {
            if command(program, args, text).is_ok() {
                return Ok(());
            }
        }
    }

    osc52(text)
}

/// Read the clipboard through the platform's clipboard command. Reading OSC 52
/// would require querying the terminal and waiting for its response, so pasting
/// is limited to environments with a native helper for now.
pub fn paste() -> anyhow::Result<String> {
    #[cfg(target_os = "macos")]
    if let Ok(text) = read_command("pbpaste", &[]) {
        return Ok(text);
    }

    #[cfg(target_os = "linux")]
    {
        for (program, args) in [
            ("wl-paste", &[][..]),
            ("xclip", &["-selection", "clipboard", "-o"][..]),
            ("xsel", &["--clipboard", "--output"][..]),
        ] {
            if let Ok(text) = read_command(program, args) {
                return Ok(text);
            }
        }
    }

    anyhow::bail!("no clipboard read command found (pbpaste, wl-paste, xclip or xsel)")
}

fn read_command(program: &str, args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "{program} exited with {}",
        output.status
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn command(program: &str, args: &[&str], text: &str) -> anyhow::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    anyhow::ensure!(status.success(), "{program} exited with {status}");
    Ok(())
}

fn osc52(text: &str) -> anyhow::Result<()> {
    let encoded = base64(text.as_bytes());
    let mut stdout = std::io::stdout().lock();
    write!(stdout, "\x1b]52;c;{encoded}\x07")?;
    stdout.flush()?;
    Ok(())
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHABET[(chunk[0] >> 2) as usize] as char);
        out.push(ALPHABET[(((chunk[0] & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(third & 0b111111) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64("はろ".as_bytes()), "44Gv44KN");
    }
}
