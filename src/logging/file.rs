//! Buffered desktop logs. The caller serializes access on the logging worker.
use crate::library::path;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const MAX_BYTES: usize = 3 * 1024 * 1024;

pub struct LogFile {
    writer: Option<BufWriter<File>>,
    file: PathBuf,
    header: Vec<u8>,
    rolling: bool,
    bytes: usize,
}

fn rotate(file: &Path) -> io::Result<()> {
    if !file.try_exists()? {
        return Ok(());
    }
    for i in (1..=5).rev() {
        let from = if i == 1 {
            file.to_owned()
        } else {
            file.with_extension(format!("{}.txt", i - 1))
        };
        if from.try_exists()? {
            if !fs::symlink_metadata(&from)?.is_file() {
                return Err(io::Error::other("expected a log file"));
            }
            fs::rename(from, file.with_extension(format!("{i}.txt")))?;
        }
    }
    Ok(())
}

pub fn open_log(name: &[u8], header: &[u8], rolling: bool) -> io::Result<Box<LogFile>> {
    let file = path(name)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut log = LogFile {
        writer: None,
        file,
        header: header.to_vec(),
        rolling,
        bytes: 0,
    };
    log.start()?;
    Ok(Box::new(log))
}

impl LogFile {
    fn start(&mut self) -> io::Result<()> {
        self.flush()?;
        drop(self.writer.take());
        rotate(&self.file)?;
        // Another instance may have opened a fresh log during rotation.
        // Never truncate it or reopen the old file after a failed rename.
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ, as for an open desktop log
        }
        let mut writer = BufWriter::with_capacity(4096, options.open(&self.file)?);
        writer.write_all(&self.header)?;
        writer.write_all(b"\n")?;
        self.writer = Some(writer);
        self.bytes = 0;
        Ok(())
    }

    pub fn record(&mut self, message: &[u8]) -> io::Result<()> {
        if self.writer.is_none() {
            return Ok(());
        }
        if self.rolling && self.bytes.saturating_add(message.len()) > MAX_BYTES {
            self.start()?;
        }
        if let Some(writer) = &mut self.writer {
            writer.write_all(message)?;
            self.bytes = self.bytes.saturating_add(message.len());
        }
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(writer) = &mut self.writer {
            writer.flush()?;
        }
        Ok(())
    }
}
