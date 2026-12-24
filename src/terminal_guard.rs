//! Last-resort guard for losing the terminal.
//!
//! crossterm 0.29 spins forever inside [`event::poll`] once its tty hangs up
//! (crossterm-rs/crossterm#793): `read(2)` keeps returning EOF (or `EIO`) and
//! the reader never checks the poll timeout again, so the event loop cannot
//! notice that the terminal is gone. No amount of checking around the call
//! helps, because the loop body is never reached again.
//!
//! This module watches the tty from a thread of its own and terminates the
//! process as soon as the tty hangs up, independently of crossterm. A `SIGHUP`
//! handler covers the signal path and also works when the terminal is still
//! alive (for example `kill -HUP`).
//!
//! [`event::poll`]: https://docs.rs/crossterm/0.29.0/crossterm/event/fn.poll.html

#[cfg(unix)]
pub use unix::install;

/// Installs the terminal-loss guard.
///
/// Call this before entering raw mode: the termios state saved here is the one
/// restored if the terminal is still alive when the process is asked to exit.
#[cfg(not(unix))]
pub fn install() {}

#[cfg(unix)]
mod unix {
    use std::cell::UnsafeCell;
    use std::fs::File;
    use std::io;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsRawFd, RawFd};
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::thread;

    /// Escape sequences that undo the modes `main` turns on.
    pub(super) const RESTORE: &[u8] = b"\x1b[<1u\
\x1b[?1006l\x1b[?1015l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?2004l\
\x1b[0 q\x1b[?25h\x1b[0m\x1b[?1049l";

    struct TermiosSlot(UnsafeCell<MaybeUninit<libc::termios>>);

    // Only touched by `install`, before any other thread can read it, and then
    // read from the signal handler and the watchdog thread.
    unsafe impl Sync for TermiosSlot {}

    static ORIGINAL_TERMIOS: TermiosSlot = TermiosSlot(UnsafeCell::new(MaybeUninit::uninit()));
    static HAVE_TERMIOS: AtomicBool = AtomicBool::new(false);
    static WATCHED_FD: AtomicI32 = AtomicI32::new(-1);

    pub fn install() {
        let target = WatchTarget::discover();

        if let Some(target) = target {
            let WatchTarget { fd, file, termios } = target;
            if let Some(termios) = termios {
                unsafe { (*ORIGINAL_TERMIOS.0.get()).write(termios) };
                WATCHED_FD.store(fd, Ordering::Release);
                HAVE_TERMIOS.store(true, Ordering::Release);
            }
            let _ = thread::Builder::new()
                .name("og-terminal-watchdog".to_string())
                .spawn(move || watch(fd, file));
        }

        install_sighup_handler();
    }

    /// The tty crossterm reads input from: stdin when it is a terminal,
    /// `/dev/tty` otherwise (the same choice `crossterm` makes), with stdout as
    /// a last resort.
    struct WatchTarget {
        fd: RawFd,
        /// Keeps a `/dev/tty` handle alive for as long as the watchdog runs.
        file: Option<File>,
        termios: Option<libc::termios>,
    }

    impl WatchTarget {
        fn discover() -> Option<Self> {
            if is_tty(libc::STDIN_FILENO) {
                return Some(Self {
                    fd: libc::STDIN_FILENO,
                    file: None,
                    termios: termios_of(libc::STDIN_FILENO),
                });
            }

            match File::options().read(true).write(true).open("/dev/tty") {
                Ok(file) => {
                    let fd = file.as_raw_fd();
                    Some(Self {
                        fd,
                        file: Some(file),
                        termios: termios_of(fd),
                    })
                }
                Err(_) if is_tty(libc::STDOUT_FILENO) => Some(Self {
                    fd: libc::STDOUT_FILENO,
                    file: None,
                    termios: termios_of(libc::STDOUT_FILENO),
                }),
                Err(_) => None,
            }
        }
    }

    fn is_tty(fd: RawFd) -> bool {
        unsafe { libc::isatty(fd) == 1 }
    }

    fn termios_of(fd: RawFd) -> Option<libc::termios> {
        let mut termios = MaybeUninit::uninit();
        if unsafe { libc::tcgetattr(fd, termios.as_mut_ptr()) } == 0 {
            Some(unsafe { termios.assume_init() })
        } else {
            None
        }
    }

    /// Blocks until the tty reports a hangup, then restores the terminal and
    /// exits. `POLLIN` is requested as well because some platforms only report
    /// a hangup next to readability, but only `POLLHUP`/`POLLERR`/`POLLNVAL`
    /// terminate the process.
    fn watch(fd: RawFd, _tty_handle: Option<File>) {
        let mut poll_fd = libc::pollfd {
            fd,
            events: libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL,
            revents: 0,
        };

        loop {
            let ready = unsafe { libc::poll(&mut poll_fd, 1, -1) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            if ready > 0 && poll_fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
            {
                restore_and_exit();
            }
            poll_fd.revents = 0;
        }
    }

    /// Restores the terminal with async-signal-safe calls only and exits
    /// immediately. Used from both the `SIGHUP` handler and the watchdog.
    fn restore_and_exit() -> ! {
        unsafe {
            let mut offset = 0;
            while offset < RESTORE.len() {
                let rest = &RESTORE[offset..];
                let written = libc::write(libc::STDOUT_FILENO, rest.as_ptr().cast(), rest.len());
                if written <= 0 {
                    break;
                }
                offset += written as usize;
            }

            if HAVE_TERMIOS.load(Ordering::Acquire) {
                let fd = WATCHED_FD.load(Ordering::Acquire);
                if fd >= 0 {
                    let termios = (*ORIGINAL_TERMIOS.0.get()).assume_init_ref();
                    let _ = libc::tcsetattr(fd, libc::TCSANOW, termios);
                }
            }

            libc::_exit(0);
        }
    }

    extern "C" fn on_sighup(_signal: libc::c_int) {
        restore_and_exit();
    }

    /// Overrides an inherited `SIG_IGN`: pty harnesses and `nohup` ignore
    /// `SIGHUP`, and children inherit that disposition across `exec`.
    fn install_sighup_handler() {
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_sighup as *const () as libc::sighandler_t;
            libc::sigemptyset(&mut action.sa_mask);
            action.sa_flags = 0;
            let _ = libc::sigaction(libc::SIGHUP, &action, std::ptr::null_mut());
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn restore_sequence_undoes_the_modes_main_enables() {
        for sequence in [
            "\x1b[<1u",
            "\x1b[?1006l",
            "\x1b[?1015l",
            "\x1b[?1003l",
            "\x1b[?1002l",
            "\x1b[?1000l",
            "\x1b[?2004l",
            "\x1b[0 q",
            "\x1b[?25h",
            "\x1b[?1049l",
        ] {
            assert!(
                super::unix::RESTORE
                    .windows(sequence.len())
                    .any(|part| part == sequence.as_bytes()),
                "restore sequence is missing {sequence:?}"
            );
        }
    }
}
