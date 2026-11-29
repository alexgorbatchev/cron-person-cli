//! Manual execution through an isolated, history-owning native recorder.

#[path = "attachment/input.rs"]
mod input;
#[path = "attachment/platform.rs"]
mod platform;

use std::{
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::Path,
    process::{ExitCode, Stdio},
    sync::Arc,
};

use clap::ArgMatches;
use filelock_rs::filelock::{self, LockFile};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    process::{ChildStdin, Command},
    sync::{Mutex, mpsc},
    task::JoinHandle,
};

use crate::{cli, output};

const PROMPT: &[u8] = b"\nAlso terminate the task? [y/N] ";
const BACKLOG: usize = 64;

fn context(prefix: &[u8], error: io::Error) -> Vec<u8> {
    [prefix, &filelock::Error::Os(error).error_bytes()].concat()
}

fn diagnostic(bytes: &[u8]) {
    if let Err(error) = io::stderr().lock().write_all(bytes) {
        output::propagate_broken_pipe(&error);
    }
}

fn exit(code: u32) -> ExitCode {
    #[cfg(windows)]
    if code > u8::MAX as u32 {
        std::process::exit(code as i32);
    }
    ExitCode::from(code as u8)
}

/// The parent parser provides a directory followed by command words. The shell
/// command is joined exactly as Cobra's task-run boundary joins its arguments.
pub fn run(matches: &ArgMatches) -> ExitCode {
    let args: Vec<_> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .collect();
    if args.len() < 2 {
        return output::report_error(
            format!("requires at least 2 arg(s), only received {}", args.len()).as_bytes(),
        );
    }
    let result = prepare(matches, args[0], &args[1..]);
    match result {
        Ok(code) => exit(code),
        Err((message, code)) => {
            let _ = output::report_error(&message);
            exit(code)
        }
    }
}

fn prepare(matches: &ArgMatches, dir: &OsStr, words: &[&OsString]) -> Result<u32, (Vec<u8>, u32)> {
    let error = |message| (message, 1);
    let store = cli::get_store(matches).map_err(|e| error(e.error_bytes()))?;
    let config = cli::config_path(matches).map_err(|e| error(e.error_bytes()))?;
    let dir = store_rs::store::absolute(Path::new(dir)).map_err(|e| {
        error(
            [
                b"resolving directory ".as_slice(),
                &output::path_bytes(Path::new(dir)),
                b": ",
                &e.error_bytes(),
            ]
            .concat(),
        )
    })?;
    let exe = std::env::current_exe()
        .map_err(|e| error(context(b"locating the cron-person executable: ", e)))?;
    let id = run_id_file().map_err(error)?;
    let mut command = OsString::new();
    for (index, word) in words.iter().enumerate() {
        if index != 0 {
            command.push(" ");
        }
        command.push(word);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| error(context(b"starting task recorder: ", e)))?;
    runtime.block_on(attached(&exe, store.path(), &config, &dir, &command, &id))
}

fn run_id_file() -> Result<tempfile::TempPath, Vec<u8>> {
    // Let tempfile supply secure names and owned cleanup, while retaining the
    // actual native open error/path instead of its additional display context.
    let mut last_error = None;
    let file = tempfile::Builder::new()
        .prefix("cron-person-run-")
        .suffix(".id")
        .make(|path| {
            let mut options = OpenOptions::new();
            options.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.open(path).inspect_err(|error| {
                let native = error.raw_os_error().map_or_else(
                    || io::Error::from(error.kind()),
                    io::Error::from_raw_os_error,
                );
                last_error = Some(filelock::Error::Path {
                    operation: "open",
                    path: path.to_owned(),
                    error: Box::new(filelock::Error::Os(native)),
                });
            })
        })
        .map_err(|error| {
            [
                b"creating run ID file: ".as_slice(),
                &last_error.map_or_else(
                    || filelock::Error::Os(error).error_bytes(),
                    |error| error.error_bytes(),
                ),
            ]
            .concat()
        })?;
    let (file, path) = file.into_parts();
    LockFile::from_file(file, &path)
        .close()
        .map_err(|error| [b"creating run ID file: ".as_slice(), &error.error_bytes()].concat())?;
    Ok(path)
}

async fn relay<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    mut source: R,
    mut destination: W,
    serial: Arc<Mutex<()>>,
) {
    let mut bytes = [0; 4096];
    loop {
        match source.read(&mut bytes).await {
            Ok(0) => return,
            Ok(count) => {
                let _serial = serial.lock().await;
                let result = async {
                    destination.write_all(&bytes[..count]).await?;
                    destination.flush().await
                }
                .await;
                if let Err(error) = result {
                    output::propagate_broken_pipe(&error);
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return, // io.Copy errors are not task failures in Go.
        }
    }
}

struct Forward {
    sender: Option<mpsc::Sender<Vec<u8>>>,
    task: JoinHandle<()>,
}

impl Forward {
    fn new(mut writer: ChildStdin) -> Self {
        let (sender, mut receiver) = mpsc::channel::<Vec<u8>>(BACKLOG);
        let task = tokio::spawn(async move {
            let mut broken = false;
            while let Some(bytes) = receiver.recv().await {
                if !broken {
                    broken = writer.write_all(&bytes).await.is_err();
                }
            }
        });
        Self {
            sender: Some(sender),
            task,
        }
    }

    async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}

async fn attached(
    exe: &Path,
    store: &Path,
    config: &Path,
    dir: &Path,
    command: &OsStr,
    id: &Path,
) -> Result<u32, (Vec<u8>, u32)> {
    let error = |error| (context(b"starting task recorder: ", error), 1);
    let mut signals = platform::Signals::new().map_err(error)?;
    let interactive = io::stdin().is_terminal();
    let mut input = if interactive {
        Some(input::Input::new().map_err(error)?)
    } else {
        None
    };
    let mut child = Command::new(exe);
    child
        .args([
            OsStr::new("--store"),
            store.as_os_str(),
            OsStr::new("--config"),
            config.as_os_str(),
            OsStr::new("exec"),
            OsStr::new("--trigger"),
            OsStr::new("manual"),
            OsStr::new("--run-id-file"),
            id.as_os_str(),
            dir.as_os_str(),
            OsStr::new("--"),
            command,
        ])
        .stdin(if interactive {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    platform::recorder_attributes(&mut child);
    let mut child = child.spawn().map_err(error)?;
    let pid = child.id().expect("new recorder has a process ID");
    let serial = Arc::new(Mutex::new(()));
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let relays = async move {
        tokio::join!(
            relay(stdout, tokio::io::stdout(), serial.clone()),
            relay(stderr, tokio::io::stderr(), serial),
        );
    };
    // Take the pipes before borrowing child for Wait, including before relays
    // are first polled. The relays must be dropped on detach to close both ends.
    tokio::pin!(relays);
    let mut forward = child.stdin.take().map(Forward::new);
    let mut pending = None;
    let mut prompting = false;
    let mut relayed = false;
    loop {
        let sender = forward.as_ref().and_then(|forward| forward.sender.clone());
        tokio::select! {
            status = child.wait() => {
                if let Some(forward) = forward.take() { forward.stop().await; }
                drop(input.take());
                if !relayed { relays.await; }
                if prompting { diagnostic(b"\n"); }
                return platform::recorder_result(status);
            }
            _ = &mut relays, if !relayed => { relayed = true; }
            event = async { input.as_mut().expect("active input").next().await },
                if input.is_some() && (pending.is_none() || prompting) => {
                if prompting {
                    prompting = false;
                    if matches!(&event, input::Event::Data(bytes) if is_yes(bytes)) {
                        terminate(pid);
                        continue;
                    }
                    if let Some(forward) = forward.take() { forward.stop().await; }
                    drop(input.take());
                    // Dropping relays closes the foreground output pipes. The
                    // exec child catches EPIPE and retains its history capture.
                    return Ok(detached(id));
                }
                match event {
                    input::Event::Data(bytes) if sender.is_some() => { pending = Some(bytes); }
                    input::Event::Data(_) => {}
                    input::Event::End | input::Event::Closed => {
                        pending = None;
                        if let Some(forward) = forward.as_mut() { forward.sender.take(); }
                        if matches!(event, input::Event::Closed) { drop(input.take()); }
                    }
                }
            }
            permit = async { sender.as_ref().expect("active writer").reserve().await },
                if sender.is_some() && pending.is_some() => {
                if let Ok(permit) = permit { permit.send(pending.take().expect("pending input")); }
                else { pending = None; if let Some(forward) = forward.as_mut() { forward.sender.take(); } }
            }
            signal = signals.next() => {
                if signal == platform::Signal::Interrupt && input.is_some() && !prompting {
                    prompting = true;
                    diagnostic(PROMPT);
                } else {
                    prompting = false;
                    terminate(pid);
                }
            }
        }
    }
}

fn terminate(pid: u32) {
    if let Err(error) = platform::interrupt_recorder(pid) {
        diagnostic(&[b"terminating task: ".as_slice(), &error, b"\n"].concat());
    }
}

fn is_yes(bytes: &[u8]) -> bool {
    let answer = String::from_utf8_lossy(bytes);
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn detached(path: &Path) -> u32 {
    let bytes = fs::read(path).unwrap_or_default();
    let id = String::from_utf8_lossy(&bytes);
    let id = id.trim();
    let text = if output::agent_mode() {
        format!("detached: true\nrun_id: {id}\n")
    } else if id.is_empty() {
        "[INFO] The task keeps running in the background. Find it with: cron-person task history\n"
            .into()
    } else {
        format!(
            "[INFO] The task keeps running in the background as run {id}\n       Follow it with: cron-person task log --follow {id}\n"
        )
    };
    diagnostic(text.as_bytes());
    0
}
