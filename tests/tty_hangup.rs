//! End-to-end tests for the terminal-loss guard: run `og` on a pty and take the
//! pty away. Before the guard, crossterm's reader spun on EOF and `og` never
//! exited.

#![cfg(unix)]

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tempfile::TempDir;

struct Session {
    child: Child,
    drain: Drain,
    saw_output: Arc<AtomicBool>,
    output: Arc<Mutex<Vec<u8>>>,
    _repo: TempDir,
    _config: TempDir,
}

impl Session {
    /// Starts `og` on a fresh pty. `ignore_sighup` makes the child inherit
    /// `SIG_IGN`, the way pty harnesses and `nohup` do.
    fn start(ignore_sighup: bool) -> Option<Self> {
        let (master, slave) = open_pty()?;
        let repo = TempDir::new().ok()?;
        let config = TempDir::new().ok()?;

        let mut command = Command::new(env!("CARGO_BIN_EXE_og"));
        command
            .arg(repo.path())
            .env("XDG_CONFIG_HOME", config.path())
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(slave.try_clone().ok()?))
            .stdout(Stdio::from(slave.try_clone().ok()?))
            .stderr(Stdio::from(slave));

        if ignore_sighup {
            // SAFETY: the closure only calls async-signal-safe libc functions.
            unsafe {
                command.pre_exec(|| {
                    libc::signal(libc::SIGHUP, libc::SIG_IGN);
                    Ok(())
                });
            }
        }

        let child = command.spawn().ok()?;
        let saw_output = Arc::new(AtomicBool::new(false));
        let output = Arc::new(Mutex::new(Vec::new()));
        let drain = Drain::start(master, saw_output.clone(), output.clone());

        Some(Self {
            child,
            drain,
            saw_output,
            output,
            _repo: repo,
            _config: config,
        })
    }

    /// Waits until `needle` appears in everything `og` has written so far.
    fn wrote(&self, needle: &[u8], timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            if self
                .output
                .lock()
                .expect("output lock")
                .windows(needle.len())
                .any(|part| part == needle)
            {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_for_output(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.saw_output.load(Ordering::Relaxed) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.saw_output.load(Ordering::Relaxed)
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn exited(&mut self, timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) => {}
                Err(_) => return false,
            }
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.drain.close();
    }
}

/// Reads whatever `og` draws so the child never blocks on a full pty buffer.
/// Closing it drops the master fd, which hangs the pty up.
struct Drain {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drain {
    fn start(master: OwnedFd, saw_output: Arc<AtomicBool>, output: Arc<Mutex<Vec<u8>>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let fd = master.as_raw_fd();
        let thread = thread::spawn(move || {
            let _master = master;
            let mut buffer = [0u8; 8192];
            while !thread_stop.load(Ordering::Relaxed) {
                let mut poll_fd = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let ready = unsafe { libc::poll(&mut poll_fd, 1, 20) };
                if ready < 0 {
                    if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return;
                }
                if ready == 0 {
                    continue;
                }
                if poll_fd.revents & libc::POLLIN != 0 {
                    let count = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
                    if count <= 0 {
                        return;
                    }
                    output
                        .lock()
                        .expect("output lock")
                        .extend_from_slice(&buffer[..count as usize]);
                    saw_output.store(true, Ordering::Relaxed);
                }
                if poll_fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
                    return;
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Drain {
    fn drop(&mut self) {
        self.close();
    }
}

fn open_pty() -> Option<(OwnedFd, OwnedFd)> {
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    // SAFETY: both fds are only used after a successful call.
    let result = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if result != 0 {
        return None;
    }

    // SAFETY: `openpty` returned two valid, owned descriptors.
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };

    // `openpty` does not mark its descriptors close-on-exec. Without this the
    // child would inherit the master and the pty could never hang up.
    for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }

    // Ratatui needs a window size; an unset pty would be 0x0.
    let size = libc::winsize {
        ws_row: 40,
        ws_col: 120,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size) };

    Some((master, slave))
}

#[test]
fn exits_when_the_pty_master_closes() {
    let Some(mut session) = Session::start(false) else {
        eprintln!("skipping: openpty is unavailable");
        return;
    };

    assert!(
        session.wait_for_output(Duration::from_secs(10)),
        "og did not start drawing on the pty"
    );
    assert!(session.is_running(), "og exited before the pty was closed");

    // Let the event loop settle in `event::poll`, where the hangup used to
    // trap it.
    thread::sleep(Duration::from_millis(300));
    session.drain.close();

    assert!(
        session.exited(Duration::from_secs(10)),
        "og kept running after the pty master closed"
    );
}

#[test]
fn exits_on_sighup_even_when_it_was_inherited_as_ignored() {
    let Some(mut session) = Session::start(true) else {
        eprintln!("skipping: openpty is unavailable");
        return;
    };

    assert!(
        session.wait_for_output(Duration::from_secs(10)),
        "og did not start drawing on the pty"
    );
    assert!(session.is_running(), "og exited before the signal was sent");

    let pid = session.child.id() as libc::pid_t;
    // SAFETY: `pid` is the live child and `SIGHUP` is a plain signal number.
    unsafe { libc::kill(pid, libc::SIGHUP) };

    assert!(
        session.exited(Duration::from_secs(10)),
        "og ignored SIGHUP, which it inherited as SIG_IGN"
    );

    assert!(
        session.wrote(b"\x1b[?1049l", Duration::from_secs(2)),
        "og exited without leaving the alternate screen"
    );
    assert!(
        session.wrote(b"\x1b[?1006l", Duration::from_secs(2)),
        "og exited without disabling mouse capture"
    );
}
