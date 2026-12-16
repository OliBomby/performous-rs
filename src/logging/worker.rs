//! A single bounded queue preserves order across the console and both files.
use super::{
    LogFile, ProfileAction,
    ffi::{self, Level, System},
    open_log,
    terminal::Terminal,
};
use std::io::Write;
use std::{
    io,
    sync::{
        RwLock,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

const SYSTEMS: &[(System, &str)] = &[
    (System::AUDIO, "AUDIO"),
    (System::CONFIG, "CONFIG"),
    (System::CONTROLLERS, "CONTROLLERS"),
    (System::DANCING, "DANCING"),
    (System::DATABASE, "DATABASE"),
    (System::ENGINE, "ENGINE"),
    (System::FFMPEG, "FFMPEG"),
    (System::FILESYSTEM, "FILESYSTEM"),
    (System::I18N, "I18N"),
    (System::IMAGE, "IMAGE"),
    (System::INSTRUMENTS, "INSTRUMENTS"),
    (System::JSON, "JSON"),
    (System::LOGGER, "LOGGER"),
    (System::MIDI, "MIDI"),
    (System::OPENGL, "OPENGL"),
    (System::PROFILER, "PROFILER"),
    (System::SINGING, "SINGING"),
    (System::SONGCACHE, "SONGCACHE"),
    (System::SONGPARSER, "SONGPARSER"),
    (System::SONGS, "SONGS"),
    (System::STDERR, "STDERR"),
    (System::TEXT, "TEXT"),
    (System::WEBCAM, "WEBCAM"),
    (System::WEBSERVER, "WEBSERVER"),
];

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Notice => "NOTICE",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
            _ => "OFF",
        }
    }
}

/// The CLI uppercases the option using its active locale. WARN and unknown
/// options historically select the default notice threshold.
pub fn level(name: &str) -> Level {
    match name {
        "TRACE" => Level::Trace,
        "DEBUG" => Level::Debug,
        "INFO" => Level::Info,
        "WARNING" => Level::Warning,
        "ERROR" => Level::Error,
        "OFF" => Level::Off,
        _ => Level::Notice,
    }
}

enum Message {
    Record {
        at: SystemTime,
        system: System,
        level: Level,
        bytes: Vec<u8>,
    },
    Profile(bool),
}

struct Worker {
    sender: SyncSender<Message>,
    thread: JoinHandle<()>,
    main: bool,
    info_path: Vec<u8>,
    profiler: bool,
    attached: bool,
    trace: bool,
}

static WORKER: RwLock<Option<Worker>> = RwLock::new(None);

pub fn active() -> bool {
    WORKER.read().unwrap_or_else(|e| e.into_inner()).is_some()
}

pub fn writing_file() -> bool {
    WORKER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|w| w.main)
}

pub fn record(system: System, level: Level, message: &[u8]) {
    record_message(system, level, message);
}

// A producer with an owned message can hand it straight to the writer.
// Keep the copy for borrowed messages behind the log-level check.
pub(crate) fn record_message(system: System, level: Level, message: impl Into<Vec<u8>>) {
    let lock = WORKER.read().unwrap_or_else(|e| e.into_inner());
    if let Some(worker) = lock.as_ref() {
        if level == Level::Trace && !worker.trace {
            return;
        }
        let _ = worker.sender.send(Message::Record {
            at: SystemTime::now(),
            system,
            level,
            bytes: message.into(),
        });
    }
}

pub fn profile(enabled: bool) -> ProfileAction {
    let mut lock = WORKER.write().unwrap_or_else(|e| e.into_inner());
    let Some(worker) = lock.as_mut().filter(|w| w.profiler) else {
        return ProfileAction::Unavailable;
    };
    worker.attached = enabled && !worker.attached;
    let _ = worker.sender.send(Message::Profile(worker.attached));
    if worker.attached {
        ProfileAction::Start
    } else {
        ProfileAction::Stop
    }
}

enum Shutdown<'a> {
    Silent,
    Normal,
    Fatal(&'a [u8]),
}

pub fn stop() {
    shutdown(Shutdown::Silent);
}

pub fn finish() {
    shutdown(Shutdown::Normal);
}

/// Returns false before startup or after shutdown, so the caller can still
/// report the exception on stderr. The popup must wait for the writer.
pub fn fatal(exception: &[u8]) -> bool {
    shutdown(Shutdown::Fatal(exception))
}

fn shutdown(reason: Shutdown<'_>) -> bool {
    let Some(worker) = WORKER.write().unwrap_or_else(|e| e.into_inner()).take() else {
        return false;
    };
    // Detach first. All earlier sends have finished and the final diagnostic
    // and path will stay adjacent even if another thread is still logging.
    let send = |level, prefix: &[u8], suffix: &[u8]| {
        let _ = worker.sender.send(Message::Record {
            at: SystemTime::now(),
            system: System::LOGGER,
            level,
            bytes: [prefix, suffix].concat(),
        });
    };
    let report = match reason {
        Shutdown::Silent => false,
        Shutdown::Normal => worker.main,
        Shutdown::Fatal(message) => {
            send(Level::Error, b"Fatal error, exception=", message);
            true
        }
    };
    if report {
        send(
            Level::Notice,
            b"More details might be available in ",
            &worker.info_path,
        );
    }
    drop(worker.sender);
    let _ = worker.thread.join();
    true
}

pub fn start(
    info: &[u8],
    profiler: &[u8],
    package: &str,
    version: &str,
    date: &str,
    level: Level,
) -> io::Result<()> {
    let mut lock = WORKER.write().unwrap_or_else(|e| e.into_inner());
    if lock.is_some() {
        return Err(io::Error::other("Logger already running"));
    }
    let mut output = Output::new(level);
    let heading = format!(" {package} {version} starting, {date} ");
    let threshold = format!(" Logging any events of level {}, or higher. ", level.name());
    let header = format!("{heading:*^80}\n{threshold:*^80}\n");
    output.main = output.open(info, header.as_bytes(), true);
    output.profiler = output.open(profiler, header.as_bytes(), false);
    output.line(
        SystemTime::now(),
        package,
        Level::Notice,
        header.as_bytes(),
        Destination::Console,
    );
    if level == Level::Trace {
        for &(system, name) in SYSTEMS {
            if !matches!(system, System::PROFILER | System::LOGGER) {
                let text = format!("Logger subsystem initialized, system: {name}");
                output.line(
                    SystemTime::now(),
                    name,
                    Level::Trace,
                    text.as_bytes(),
                    Destination::Normal,
                );
            }
        }
    }
    let main = output.main.is_some();
    let profiler = output.profiler.is_some();
    let (sender, receiver) = sync_channel(2048);
    let thread = thread::Builder::new()
        .name("Performous log".into())
        .spawn(move || output.run(receiver))?;
    *lock = Some(Worker {
        sender,
        thread,
        main,
        info_path: info.to_vec(),
        profiler,
        attached: false,
        trace: level == Level::Trace,
    });
    Ok(())
}

#[derive(PartialEq)]
enum Destination {
    Normal,
    Console,
    Profiler,
}

struct Output {
    main: Option<Box<LogFile>>,
    profiler: Option<Box<LogFile>>,
    attached: bool,
    // The standalone profiler uses a dated timestamp until the first time
    // normal events are also routed to it.
    dated: bool,
    level: Level,
    terminal: Terminal,
    second: Option<u64>,
    clock: [u8; 20],
    buffer: Vec<u8>,
}

impl Output {
    fn new(level: Level) -> Self {
        Self {
            main: None,
            profiler: None,
            attached: false,
            dated: true,
            level,
            terminal: Terminal::new(),
            second: None,
            clock: [0; 20],
            buffer: Vec::with_capacity(256),
        }
    }

    fn open(&mut self, path: &[u8], header: &[u8], rolling: bool) -> Option<Box<LogFile>> {
        match open_log(path, header, rolling) {
            Ok(file) => Some(file),
            Err(error) => {
                let mut warning = b"Cannot start logging to ".to_vec();
                warning.extend_from_slice(path);
                let _ = write!(warning, ": {error}");
                self.line(
                    SystemTime::now(),
                    "LOGGER",
                    Level::Warning,
                    &warning,
                    Destination::Normal,
                );
                None
            }
        }
    }

    fn run(mut self, receiver: Receiver<Message>) {
        while let Ok(first) = receiver.recv() {
            let mut controllers = false;
            for message in std::iter::once(first).chain(receiver.try_iter()) {
                match message {
                    Message::Profile(enabled) => {
                        self.attached = enabled;
                        self.dated &= !enabled;
                    }
                    Message::Record {
                        at,
                        system,
                        level,
                        bytes,
                    } => {
                        controllers |= system == System::CONTROLLERS;
                        let name = SYSTEMS
                            .get(usize::from(system.repr))
                            .map_or("UNKNOWN", |entry| entry.1);
                        let dest = if system == System::PROFILER {
                            Destination::Profiler
                        } else {
                            Destination::Normal
                        };
                        self.line(at, name, level, &bytes, dest);
                    }
                }
            }
            // Let the input thread deliver the rest of a controller burst
            // without waking the log writer for every button and axis.
            if controllers {
                thread::sleep(std::time::Duration::from_micros(250));
            }
        }
        // Both buffered files close before the worker is joined. In
        // particular the fatal error handler can now abort immediately.
        for mut log in [self.main, self.profiler].into_iter().flatten() {
            let _ = log.flush();
        }
    }

    fn line(
        &mut self,
        at: SystemTime,
        name: &str,
        level: Level,
        bytes: &[u8],
        target: Destination,
    ) {
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
        if self.second != Some(since.as_secs()) {
            ffi::local_clock(since.as_secs() as i64, &mut self.clock);
            self.second = Some(since.as_secs());
        }
        let line = &mut self.buffer;
        line.clear();
        line.push(b'[');
        if target == Destination::Profiler && self.dated {
            line.extend_from_slice(&self.clock[..19]);
            let _ = write!(
                line,
                ".{:03}] [{name}] [{}] ",
                since.subsec_millis(),
                level.name()
            );
        } else {
            line.extend_from_slice(&self.clock[11..19]);
            let _ = write!(line, "]:::{name} / {}::: ", level.name());
        }
        line.extend_from_slice(bytes);
        if cfg!(windows) {
            line.push(b'\r');
        }
        line.push(b'\n');
        if target != Destination::Profiler {
            let begin = 13;
            let end = begin + name.len() + 3 + level.name().len();
            if level.repr >= self.level.repr {
                self.terminal.print(false, level, line, begin, end);
            }
            if level == Level::Error {
                self.terminal.print(true, level, line, begin, end);
            }
            if target == Destination::Console {
                return;
            }
            Self::store(&mut self.main, line);
        }
        if target == Destination::Profiler || self.attached {
            Self::store(&mut self.profiler, line);
        }
    }

    fn store(sink: &mut Option<Box<LogFile>>, line: &[u8]) {
        if let Some(file) = sink
            && file.record(line).is_err()
        {
            *sink = None;
        }
    }
}
