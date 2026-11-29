//! Recorded execution; the native runner owns authorization and process lifecycle.

use std::{
    ffi::{OsStr, OsString},
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use clap::ArgMatches;
use filelock_rs::filelock::{self, LockFile};
use history_rs::history::{self, GoString, Retention};
use runner_rs::runner::{Cause, Context, ExecOptions, Runner};

use crate::{cli, output};

struct Failure {
    bytes: Vec<u8>,
    code: u32,
}

impl Failure {
    fn message(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            code: 1,
        }
    }

    fn runner(error: runner_rs::runner::Error) -> Self {
        let code = error.causes.iter().find_map(|cause| match cause {
            Cause::Exit(code) if *code > 0 => Some(*code as u32),
            Cause::Signal(signal) => Some(128 + *signal as u32),
            _ => None,
        });
        Self {
            bytes: error.error_bytes().to_vec(),
            code: code.unwrap_or(1),
        }
    }
}

fn path_error(operation: &'static str, path: &Path, error: io::Error) -> Vec<u8> {
    filelock::Error::Path {
        operation,
        path: path.to_owned(),
        error: Box::new(filelock::Error::Os(error)),
    }
    .error_bytes()
}

fn report_run_id(path: &Path, id: &GoString) -> Result<(), Vec<u8>> {
    let mut options = OpenOptions::new();
    options.write(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3); // Go permits read/write sharing, without delete sharing.
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err([
                b"reporting run ID: ".as_slice(),
                &path_error("open", path, error),
            ]
            .concat());
        }
    };
    let mut file = LockFile::from_file(file, path);
    let write = file.file().and_then(|mut file| {
        let written = loop {
            match file.write(id.as_bytes()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => break result,
            }
        };
        written
            .and_then(|written| {
                if written == id.as_bytes().len() {
                    Ok(())
                } else {
                    Err(io::Error::other("short write"))
                }
            })
            .map_err(|error| filelock::Error::Path {
                operation: "write",
                path: path.to_owned(),
                error: Box::new(filelock::Error::Os(error)),
            })
    });
    let errors: Vec<_> = write.err().into_iter().chain(file.close().err()).collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err([
            b"reporting run ID: ".as_slice(),
            &errors
                .iter()
                .map(filelock::Error::error_bytes)
                .collect::<Vec<_>>()
                .join(&b'\n'),
        ]
        .concat())
    }
}

#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
    hangup: tokio::signal::unix::Signal,
    _pipe: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            _pipe: signal(SignalKind::pipe())?,
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    async fn cancelled(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {},
            _ = self.terminate.recv() => {},
            _ = self.hangup.recv() => {},
        }
    }
}

#[cfg(windows)]
struct Signals {
    interrupt: tokio::signal::windows::CtrlC,
    interrupt_group: tokio::signal::windows::CtrlBreak,
    close: tokio::signal::windows::CtrlClose,
    logoff: tokio::signal::windows::CtrlLogoff,
    shutdown: tokio::signal::windows::CtrlShutdown,
}

#[cfg(windows)]
impl Signals {
    fn new() -> io::Result<Self> {
        use tokio::signal::windows;
        Ok(Self {
            interrupt: windows::ctrl_c()?,
            interrupt_group: windows::ctrl_break()?,
            close: windows::ctrl_close()?,
            logoff: windows::ctrl_logoff()?,
            shutdown: windows::ctrl_shutdown()?,
        })
    }

    async fn cancelled(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {},
            _ = self.interrupt_group.recv() => {},
            _ = self.close.recv() => {},
            _ = self.logoff.recv() => {},
            _ = self.shutdown.recv() => {},
        }
    }
}

async fn recorded(
    matches: &ArgMatches,
    dir: &OsStr,
    command: OsString,
    trigger: &OsStr,
    run_id_file: &OsStr,
) -> Result<(), Failure> {
    let store = cli::get_store(matches).map_err(|error| Failure::message(error.error_bytes()))?;
    let dir = store_rs::store::absolute(Path::new(dir)).map_err(|error| {
        Failure::message(
            [
                b"resolving directory ".as_slice(),
                &output::path_bytes(Path::new(dir)),
                b": ",
                &error.error_bytes(),
            ]
            .concat(),
        )
    })?;
    let config = cli::config_path(matches)
        .map_err(|error| error.error_bytes())
        .and_then(|path| config_rs::port::load(&path).map_err(|error| error.error_bytes()));
    let (config, warnings) = match config {
        Ok(config) => (config, Vec::new()),
        Err(error) => {
            let warning = [b"using default settings: ".as_slice(), &error].concat();
            if trigger == "manual" {
                output::warning(&warning);
            }
            (config_rs::port::Config::default(), vec![warning.into()])
        }
    };
    // Observe SIGPIPE before output copying, so a detached reader cannot kill
    // the recorder before metadata and captured streams are finalized.
    let mut signals = Signals::new().map_err(|error| Failure::message(error.to_string()))?;
    let context = Context::default();
    let log = history::new(history::dir_for_store(store.path()));
    let mut id_error = None;
    let mut publish = |id: &GoString| {
        id_error = report_run_id(Path::new(run_id_file), id).err();
    };
    let (max_age, max_bytes) = config.history.retention();
    let mut options = ExecOptions::new(dir, command);
    options.history = Some(&log);
    options.trigger = trigger.as_encoded_bytes().to_vec().into();
    options.retention = Retention { max_age, max_bytes };
    options.max_output_bytes = config.history.max_output_bytes();
    options.warnings = warnings;
    if !run_id_file.is_empty() {
        options.on_start = Some(&mut publish);
    }
    let runner = Runner::new(&store);
    let result = {
        let execute = runner.exec(&context, options);
        tokio::pin!(execute);
        tokio::select! {
            result = &mut execute => result,
            () = signals.cancelled() => {
                context.cancel();
                execute.await
            }
        }
    };
    match (result, id_error) {
        (Ok(()), None) => Ok(()),
        (Ok(()), Some(error)) => Err(Failure::message(error)),
        (Err(error), id_error) => {
            let mut failure = Failure::runner(error);
            if let Some(error) = id_error {
                failure.bytes.push(b'\n');
                failure.bytes.extend(error);
            }
            Err(failure)
        }
    }
}

pub fn run(matches: &ArgMatches) -> ExitCode {
    let result = execute(matches);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = output::report_error(&error.bytes);
            // Windows process status is a DWORD; ExitCode::from only accepts u8.
            #[cfg(windows)]
            if error.code > u32::from(u8::MAX) {
                std::process::exit(error.code as i32);
            }
            ExitCode::from(error.code as u8)
        }
    }
}

fn execute(matches: &ArgMatches) -> Result<(), Failure> {
    let args: Vec<_> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .collect();
    if args.len() < 2 {
        return Err(Failure::message(format!(
            "requires at least 2 arg(s), only received {}",
            args.len()
        )));
    }
    let mut command = args[1..].iter().copied();
    let first = command.next().expect("minimum argument count checked");
    let command: Vec<_> = if first == "--" {
        command.collect()
    } else {
        std::iter::once(first).chain(command).collect()
    };
    if command.is_empty() {
        return Err(Failure::message(b"no command provided to execute".to_vec()));
    }
    let trigger = matches
        .get_one::<OsString>("trigger")
        .map_or(OsStr::new("cron"), OsString::as_os_str);
    if trigger != "cron" && trigger != "manual" {
        return Err(Failure::message(format!(
            "--trigger must be cron or manual, got {}",
            cronrc_rs::port::native::quote(trigger.as_encoded_bytes())
        )));
    }
    let run_id_file = matches
        .get_one::<OsString>("run-id-file")
        .map_or(OsStr::new(""), OsString::as_os_str);
    let mut joined = OsString::new();
    for (index, arg) in command.into_iter().enumerate() {
        if index > 0 {
            joined.push(" ");
        }
        joined.push(arg);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Failure::message(error.to_string()))?;
    runtime.block_on(recorded(matches, args[0], joined, trigger, run_id_file))
}
