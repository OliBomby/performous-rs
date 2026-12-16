//! Reassemble native library diagnostics from the desktop stderr pipe.
//! Preserve the original bytes, including CRs, nulls and non-UTF-8 text.

use super::{
    ffi::{Level, System},
    record,
};
use std::io::{self, PipeReader, PipeWriter, Read};
use std::thread::{self, JoinHandle};

pub struct StderrPipe(PipeWriter);

impl StderrPipe {
    /// Borrowed for the duration of installation. The CRT gets its own copy.
    pub fn endpoint(&self) -> usize {
        #[cfg(unix)]
        use std::os::fd::AsRawFd;
        #[cfg(windows)]
        use std::os::windows::io::AsRawHandle;

        #[cfg(unix)]
        return self.0.as_raw_fd() as usize;
        #[cfg(windows)]
        return self.0.as_raw_handle() as usize;
    }
}

struct Capture<H> {
    installed: Option<H>,
    worker: Option<JoinHandle<u32>>,
}

fn capture<H>(install: impl FnOnce(&StderrPipe) -> Option<H>) -> io::Result<Capture<H>> {
    let (reader, writer) = io::pipe()?;
    let worker = thread::Builder::new()
        .name("stderr".into())
        .spawn(move || consume(reader))?;
    let mut capture = Capture {
        installed: None,
        worker: Some(worker),
    };
    capture.installed = install(&StderrPipe(writer));
    Ok(capture)
}

impl<H> Capture<H> {
    fn join(&mut self) -> u32 {
        // Restoring the native descriptor closes the last writer. The worker
        // must finish forwarding pending lines before logging shuts down.
        self.installed = None;
        self.worker
            .take()
            .and_then(|worker| worker.join().ok())
            .unwrap_or_default()
    }
}

impl<H> Drop for Capture<H> {
    fn drop(&mut self) {
        self.join();
    }
}

struct InstalledStderr;

impl Drop for InstalledStderr {
    fn drop(&mut self) {
        super::native::restore_stderr();
    }
}

pub(super) struct DesktopCapture {
    _stderr: Option<Capture<InstalledStderr>>,
}

impl DesktopCapture {
    pub(super) fn new() -> Self {
        let mut log = Self { _stderr: None };
        if !super::native::has_stderr() {
            return log;
        }
        match capture(|pipe| super::native::install_stderr(pipe).then(|| InstalledStderr)) {
            Ok(capture) if capture.installed.is_some() => {
                log._stderr = Some(capture);
                record(
                    System::STDERR,
                    Level::Info,
                    b"Standard error output redirected here.",
                );
            }
            Ok(_) => {}
            Err(error) => {
                let message = format!("`pipe` returned an error: {error}");
                record(System::STDERR, Level::Notice, message.as_bytes());
            }
        }
        log
    }
}

fn consume(mut reader: PipeReader) -> u32 {
    let mut lines = Redirect::default();
    let mut block = [0; 4096];
    let mut message = Vec::from(b"stderr redirect: ");
    let prefix = message.len();
    while let Ok(n) = reader.read(&mut block) {
        if n == 0 {
            break;
        }
        lines.feed(&block[..n]);
        while lines.advance() {
            message.truncate(prefix);
            message.extend_from_slice(lines.text());
            let level = if lines.warning() {
                Level::Warning
            } else {
                Level::Info
            };
            record(System::STDERR, level, &message);
        }
    }
    let count = lines.count();
    if count > 0 {
        let message = format!("{count} messages redirected to log.");
        record(System::STDERR, Level::Notice, message.as_bytes());
    }
    count
}

#[derive(Default)]
pub struct Redirect {
    bytes: Vec<u8>,
    start: usize,
    end: usize,
    searched: usize,
    warning: bool,
    count: u32,
}

pub fn redirect() -> Box<Redirect> {
    Box::default()
}

impl Redirect {
    /// Discard consumed lines and keep a partial line across reads.
    pub fn feed(&mut self, data: &[u8]) {
        self.bytes.drain(..self.end);
        self.searched -= self.end;
        self.start = 0;
        self.end = 0;
        self.bytes.extend_from_slice(data);
    }

    pub fn advance(&mut self) -> bool {
        while let Some(n) = self.bytes[self.searched..].iter().position(|&b| b == b'\n') {
            self.start = self.end;
            self.end = self.searched + n + 1;
            self.searched = self.end;
            let line = self.text();
            // The console logger also writes errors to this pipe. Never
            // forward those again, or break an indented continuation.
            if line.get(9..13) == Some(b"]:::") || line.windows(8).any(|s| s == b" / ERROR") {
                continue;
            }
            self.warning = line.windows(4).any(|s| s == b"rror")
                || (self.warning && line.first() == Some(&b' '));
            self.count = self.count.wrapping_add(1);
            return true;
        }
        self.searched = self.bytes.len();
        false
    }

    pub fn text(&self) -> &[u8] {
        &self.bytes[self.start..self.end.saturating_sub(1)]
    }

    pub fn warning(&self) -> bool {
        self.warning
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_read_boundary_preserves_diagnostics_and_filters_console_echo() {
        let input = b"\nabc\r\nX Error\n[00:00:00]:::echo\n / ERROR\n  continued\n\xff\0\n partial";
        for size in 1..=input.len() {
            let mut reader = redirect();
            let mut output = Vec::new();
            for block in input.chunks(size) {
                reader.feed(block);
                while reader.advance() {
                    output.push((reader.warning(), reader.text().to_vec()));
                }
            }
            assert_eq!(
                output,
                [
                    (false, vec![]),
                    (false, b"abc\r".to_vec()),
                    (true, b"X Error".to_vec()),
                    (true, b"  continued".to_vec()),
                    (false, vec![0xff, 0]),
                ]
            );
            assert_eq!(reader.count(), 5);
        }
    }
}

#[cfg(test)]
mod capture_tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn pipe_handles_more_than_a_buffer_and_joins_after_the_last_writer_closes() {
        let mut capture = capture(|pipe| Some(pipe.0.try_clone().unwrap())).unwrap();
        let copy = capture.installed.as_mut().unwrap();
        copy.write_all(&vec![b'a'; 128 * 1024]).unwrap();
        copy.write_all(b"\nerror\n   detail\npartial").unwrap();
        assert_eq!(capture.join(), 3);
    }

    #[test]
    fn final_native_message_is_drained_before_joining() {
        struct FlushOnDrop(PipeWriter);
        impl Drop for FlushOnDrop {
            fn drop(&mut self) {
                self.0.write_all(b"closing\n").unwrap();
            }
        }
        let mut capture = capture(|pipe| Some(FlushOnDrop(pipe.0.try_clone().unwrap()))).unwrap();
        assert_eq!(capture.join(), 1);
    }

    #[test]
    fn failed_install_drops_the_unused_writer_before_joining() {
        let mut capture = capture(|_| None::<PipeWriter>).unwrap();
        assert_eq!(capture.join(), 0);
    }
}
