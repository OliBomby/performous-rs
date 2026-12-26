use super::types::Level;

#[cfg(windows)]
pub(super) struct Terminal;

#[cfg(windows)]
impl Terminal {
    pub fn new() -> Self {
        Self
    }

    pub(crate) fn print(&self, error: bool, level: Level, line: &[u8], begin: usize, end: usize) {
        let color = match level {
            Level::Trace => 11,
            Level::Debug => 1,
            Level::Info => 15,
            Level::Notice => 2,
            Level::Warning => 14,
            _ => 79,
        };
        super::windows::write_console(error, color, line, begin, end);
    }
}

#[cfg(not(windows))]
pub(super) struct Terminal {
    stdout_color: bool,
    stderr_color: bool,
}

#[cfg(not(windows))]
impl Terminal {
    pub fn new() -> Self {
        use std::{
            env,
            io::{self, IsTerminal},
        };
        let color = env::var_os("COLORTERM").is_some()
            || env::var("TERM").is_ok_and(|term| {
                [
                    "ansi",
                    "color",
                    "console",
                    "cygwin",
                    "gnome",
                    "konsole",
                    "kterm",
                    "linux",
                    "msys",
                    "putty",
                    "rxvt",
                    "screen",
                    "vt100",
                    "xterm",
                    "alacritty",
                    "vt102",
                ]
                .iter()
                .any(|name| term.contains(name))
            });
        Self {
            stdout_color: color && io::stdout().is_terminal(),
            stderr_color: color && io::stderr().is_terminal(),
        }
    }

    pub(crate) fn print(&self, error: bool, level: Level, line: &[u8], begin: usize, end: usize) {
        use std::io::{self, Write};
        let emit = |out: &mut dyn Write, color: bool| -> io::Result<()> {
            if color {
                let code = match level {
                    Level::Trace => "\x1b[36m",
                    Level::Debug => "\x1b[34m",
                    Level::Info => "\x1b[37m",
                    Level::Notice => "\x1b[32m",
                    Level::Warning => "\x1b[33m",
                    _ => "\x1b[1m\x1b[41m",
                };
                out.write_all(&line[..begin])?;
                out.write_all(code.as_bytes())?;
                out.write_all(&line[begin..end])?;
                out.write_all(b"\x1b[m")?;
                out.write_all(&line[end..])?;
            } else {
                out.write_all(line)?;
            }
            out.flush()
        };
        if error {
            let _ = emit(&mut io::stderr().lock(), self.stderr_color);
        } else {
            let _ = emit(&mut io::stdout().lock(), self.stdout_color);
        }
    }
}
