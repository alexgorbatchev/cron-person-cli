//! Byte-oriented capture. Capture failures are retained, never returned by writers.
use crate::{history::*, metadata, platform};
use filelock_rs::filelock::{self, LockFile};
use std::{
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Default, Clone, Debug)]
pub struct StartOptions {
    pub dir: GoString,
    pub command: GoString,
    pub trigger: Trigger,
    pub max_output_bytes: i64,
    pub warnings: Vec<GoString>,
}
/// Carries the process layer's actual error text and optional numeric exit status.
/// Signals and spawn failures have no numeric status. No process probing occurs.
#[derive(Clone, Debug)]
pub struct TaskError {
    pub message: GoString,
    pub exit_code: Option<i64>,
}
impl TaskError {
    pub fn new(message: impl Into<GoString>) -> Self {
        Self {
            message: message.into(),
            exit_code: None,
        }
    }
    pub fn exit(message: impl Into<GoString>, code: i64) -> Self {
        Self {
            message: message.into(),
            exit_code: (code >= 0).then_some(code),
        }
    }
}
#[derive(Debug)]
struct State {
    run: Run,
    dir: PathBuf,
    lock: Option<LockFile>,
    output: Option<LockFile>,
    error: Option<Error>,
    max_output: i64,
    written: i64,
    buffers: [Vec<u8>; 2],
}
#[derive(Clone, Debug)]
pub struct Recording {
    id: GoString,
    state: Arc<Mutex<State>>,
}
#[derive(Clone, Debug)]
pub struct StreamWriter {
    state: Arc<Mutex<State>>,
    stream: usize,
}
impl Log {
    pub fn start(&self, options: StartOptions) -> Result<Recording> {
        let now = Time::now();
        let id = new_run_id(&now)?;
        let task = task_id(options.dir.as_bytes(), options.command.as_bytes());
        let task_dir = self.root().join(&task);
        platform::mkdir_all(&task_dir).map_err(|e| e.context(b"creating run directory"))?;
        platform::write_json(
            &task_dir.join(TASK),
            &metadata::encode_task(&options.dir, &options.command),
        )?;
        let dir = task_dir.join(platform::path(&id));
        platform::mkdir(&dir).map_err(|e| e.context(b"creating run directory"))?;
        let mut state = State {
            run: Run {
                id: id.clone(),
                task_id: task.into(),
                dir: options.dir,
                command: options.command,
                trigger: options.trigger,
                status: STATUS_RUNNING.into(),
                started_at: now,
                warnings: options.warnings,
                ..Run::default()
            },
            dir,
            lock: None,
            output: None,
            error: None,
            max_output: options.max_output_bytes,
            written: 0,
            buffers: Default::default(),
        };
        if let Err(e) = state.open() {
            return Err(Error::join(
                Some(e)
                    .into_iter()
                    .chain(state.close_files())
                    .chain(platform::remove_all(&state.dir).err()),
            )
            .expect("initial error"));
        }
        Ok(Recording {
            id,
            state: Arc::new(Mutex::new(state)),
        })
    }
}
impl Recording {
    pub fn id(&self) -> &GoString {
        &self.id
    }
    pub fn stdout(&self) -> StreamWriter {
        StreamWriter {
            state: self.state.clone(),
            stream: 0,
        }
    }
    pub fn stderr(&self) -> StreamWriter {
        StreamWriter {
            state: self.state.clone(),
            stream: 1,
        }
    }
    pub fn warn(&self, message: impl Into<GoString>) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .run
            .warnings
            .push(message.into());
    }
    pub fn finish(&self, error: Option<&TaskError>) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(error) = error {
            state.run.status = STATUS_FAILED.into();
            state.run.error = error.message.clone();
            if let Some(code) = error.exit_code {
                state.run.exit_code = Some(code);
            }
        } else {
            state.run.status = STATUS_SUCCEEDED.into();
            state.run.exit_code = Some(0);
        }
        state.close()
    }
    pub fn reject(&self, reason: impl Into<GoString>) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.run.status = STATUS_BLOCKED.into();
        state.run.error = reason.into();
        state.close()
    }
}
impl State {
    fn open(&mut self) -> Result<()> {
        let path = self.dir.join(LOCK);
        let file = platform::open(&path, platform::Open::Lock)
            .map_err(|e| e.context(b"creating run lock"))?;
        self.lock = Some(LockFile::from_file(file, path));
        filelock::try_lock(self.lock.as_ref().unwrap())
            .map_err(|e| Error::lock(e).context(b"locking run"))?;
        let path = self.dir.join(OUTPUT);
        let file = platform::open(&path, platform::Open::Output)
            .map_err(|e| e.context(b"creating run output"))?;
        self.output = Some(LockFile::from_file(file, path));
        self.write_meta()
    }
    fn close_files(&mut self) -> Vec<Error> {
        let mut errors = Vec::new();
        if let Some(output) = &mut self.output
            && let Err(e) = output.close()
        {
            errors.push(Error::lock(e));
        }
        // Go history closes without an explicit unlock. Preserve that lifecycle.
        if let Some(lock) = &mut self.lock
            && let Err(e) = lock.close()
        {
            errors.push(Error::lock(e));
        }
        errors
    }
    fn close(&mut self) -> Result<()> {
        self.flush(0);
        self.flush(1);
        self.run.finished_at = Time::now();
        let meta = self.write_meta();
        let mut errors = self
            .error
            .clone()
            .into_iter()
            .chain(meta.err())
            .collect::<Vec<_>>();
        errors.extend(self.close_files());
        Error::join(errors).map_or(Ok(()), |e| {
            Err(e.context([b"recording run ".as_slice(), self.run.id.as_bytes()].concat()))
        })
    }
    fn write_meta(&self) -> Result<()> {
        let path = self.dir.join(META);
        let bytes = self
            .run
            .json()
            .map_err(|e| e.context(platform::label(b"encoding", &path)))?;
        platform::write_json(&path, &bytes)
    }
    fn flush(&mut self, stream: usize) {
        let buffer = std::mem::take(&mut self.buffers[stream]);
        if !buffer.is_empty() {
            self.line(stream, &buffer);
        }
    }
    fn line(&mut self, stream: usize, mut line: &[u8]) {
        loop {
            let n = line.len().min(MAX_PARTIAL_LINE);
            self.record(stream, &line[..n]);
            line = &line[n..];
            if line.is_empty() {
                break;
            }
        }
    }
    fn record(&mut self, stream: usize, chunk: &[u8]) {
        if self.error.is_some() || self.run.truncated {
            return;
        }
        let prefix = if stream == 0 { b"[out] " } else { b"[err] " };
        let size = (prefix.len() + chunk.len() + 1) as i64;
        let record = if self.max_output > 0 && self.written.wrapping_add(size) > self.max_output {
            self.run.truncated = true;
            format!(
                "[cron-person] output truncated after {} bytes\n",
                self.max_output
            )
            .into_bytes()
        } else {
            [prefix.as_slice(), chunk, b"\n"].concat()
        };
        let output = self.output.as_ref().expect("opened before publication");
        let path = output.path();
        // Write_all must keep the partial byte count for retention accounting.
        let mut at = 0;
        let result = loop {
            let write = match output.file() {
                Ok(mut f) => f.write(&record[at..]),
                Err(_) => Err(io::Error::other("file already closed")),
            };
            match write {
                Ok(0) => break Err(io::Error::new(io::ErrorKind::WriteZero, "short write")),
                Ok(n) => {
                    at += n;
                    if at == record.len() {
                        break Ok(());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => break Err(e),
            }
        };
        if !self.run.truncated {
            self.written = self.written.wrapping_add(at as i64);
        }
        if let Err(e) = result {
            self.error = Some(Error::io(e, "write", path).context(b"writing run output"));
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/recording_internals.rs"]
mod tests;
impl Write for StreamWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut buffer = std::mem::take(&mut state.buffers[self.stream]);
        buffer.extend_from_slice(bytes);
        let mut start = 0;
        for (i, &byte) in buffer.iter().enumerate() {
            if byte == b'\n' {
                state.line(self.stream, &buffer[start..i]);
                start = i + 1;
            }
        }
        buffer.drain(..start);
        state.buffers[self.stream] = buffer;
        if state.buffers[self.stream].len() >= MAX_PARTIAL_LINE {
            state.flush(self.stream);
        }
        Ok(bytes.len())
    }
    // Go's writer exposes no Flush; pending fragments flush only at the byte
    // threshold or finalization. Rust Write::flush therefore has no side effect.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
