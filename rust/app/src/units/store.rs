//! Directory commands consume native authorization transactions and file snapshots.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::ArgMatches;
use cronrc_rs::port::{native, raw};
use store_rs::store::{self, Store};

use crate::{cli, output};

fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        path.as_os_str().as_encoded_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        path.to_string_lossy().as_bytes().to_vec()
    }
}

fn displayed(path: &Path) -> Vec<u8> {
    let home = output::home();
    display_rs::port::path(
        &path_bytes(path),
        home.as_deref().map(|h| h.as_encoded_bytes()),
    )
}

fn resolve_target(path: Option<&OsString>) -> store::Result<PathBuf> {
    if let Some(path) = path.filter(|p| !p.is_empty()) {
        return store::absolute(Path::new(path));
    }
    let cwd = std::env::current_dir().map_err(|error| {
        store::Error::Context(
            b"getting working directory: getwd".to_vec(),
            Box::new(store::Error::Io(filelock_rs::filelock::Error::Os(error))),
        )
    })?;
    Ok(raw::find_cronrc(&cwd)
        .ok()
        .flatten()
        .and_then(|path| path.parent().map(Path::to_owned))
        .unwrap_or(cwd))
}

fn with_path(prefix: &[u8], path: &Path, error: store::Error) -> store::Error {
    store::Error::Context([prefix, &path_bytes(path)].concat(), Box::new(error))
}

fn execute(command: &str, path: Option<&OsString>, matches: &ArgMatches) -> store::Result<Vec<u8>> {
    // Loading authorization precedes directory discovery except for syntax checking.
    let st = if command == "check" {
        None
    } else {
        Some(cli::get_store(matches)?)
    };
    let dir = resolve_target(path)?;
    let agent = output::agent_mode();
    if command == "check" {
        let parsed = native::parse_file(&dir.join(".cronrc")).map_err(|error| {
            store::Error::Context(
                b"invalid .cronrc".to_vec(),
                Box::new(store::Error::Cronrc(error)),
            )
        })?;
        if agent {
            return Ok([
                b"path: ".as_slice(),
                &displayed(&parsed.path),
                format!(
                    "\ntasks_count: {}\nhash: {}\n",
                    parsed.tasks.len(),
                    parsed.hash
                )
                .as_bytes(),
            ]
            .concat());
        }
        let mut out = [
            b"[OK] Syntax valid for ".as_slice(),
            &displayed(&parsed.path),
            format!("\n     Found {} scheduled task(s)\n", parsed.tasks.len()).as_bytes(),
        ]
        .concat();
        if !parsed.env.is_empty() {
            out.extend_from_slice(
                format!("     Environment variables: {} defined\n", parsed.env.len()).as_bytes(),
            );
        }
        for (i, task) in parsed.tasks.iter().enumerate() {
            out.extend_from_slice(
                format!("     Task #{} (line {}): ", i + 1, task.line_number).as_bytes(),
            );
            out.extend_from_slice(
                &[task.schedule.as_slice(), b" => ", &task.command, b"\n"].concat(),
            );
        }
        return Ok(out);
    }
    let st = st.ok_or_else(|| store::Error::Message("authorization store unavailable".into()))?;
    match command {
        "allow" => allow(&st, &dir, agent),
        "deny" => {
            st.deny(&dir)
                .map_err(|error| with_path(b"denying directory ", &dir, error))?;
            Ok(if agent {
                [b"dir: ".as_slice(), &displayed(&dir), b"\nstatus: denied\n"].concat()
            } else {
                [
                    b"[OK] Revoked authorization for ".as_slice(),
                    &displayed(&dir),
                    b"\n",
                ]
                .concat()
            })
        }
        "status" => status(&st, &dir, agent),
        _ => Err(store::Error::Message("unknown directory command".into())),
    }
}

fn allow(st: &Store, dir: &Path, agent: bool) -> store::Result<Vec<u8>> {
    let record = st
        .allow(dir)
        .map_err(|error| with_path(b"allowing directory ", dir, error))?;
    Ok(if agent {
        [
            b"dir: ".as_slice(),
            &displayed(&record.dir),
            b"\nstatus: allowed\nhash: ",
            record.hash.as_bytes(),
            b"\n",
        ]
        .concat()
    } else {
        [
            b"[OK] Authorized .cronrc in ".as_slice(),
            &displayed(&record.dir),
            b"\n     Hash: ",
            record.hash.as_bytes(),
            b"\n",
        ]
        .concat()
    })
}

fn status(st: &Store, dir: &Path, agent: bool) -> store::Result<Vec<u8>> {
    let inspected = st.inspect(dir)?;
    let parsed = inspected
        .snapshot
        .as_deref()
        .map(|snapshot| {
            let path = dir.join(".cronrc");
            native::parse(snapshot, &path)
                .map_err(|error| with_path(b"parsing ", &path, store::Error::Message(error)))
        })
        .transpose()?;
    let mut out = if agent {
        [
            b"dir: ".as_slice(),
            &displayed(dir),
            b"\nstatus: ",
            inspected.status.as_str().as_bytes(),
            b"\n",
        ]
        .concat()
    } else {
        [
            b"Directory: ".as_slice(),
            &displayed(dir),
            b"\nStatus:    ",
            inspected.status.as_str().as_bytes(),
            b"\n",
        ]
        .concat()
    };
    if let Some(record) = inspected.record {
        if agent {
            out.extend_from_slice(format!("hash: {}\n", record.hash).as_bytes());
        } else {
            let time = chrono::DateTime::parse_from_rfc3339(record.allowed_at.as_str())
                .map_err(|error| store::Error::Message(error.to_string()))?;
            out.extend_from_slice(
                format!(
                    "Hash:      {}\nAllowed:   {}\n",
                    record.hash,
                    time.format("%Y-%m-%d %H:%M:%S UTC")
                )
                .as_bytes(),
            );
        }
    }
    if !agent && let Some(parsed) = parsed {
        out.extend_from_slice(format!("\nTasks ({}):\n", parsed.tasks.len()).as_bytes());
        for (i, task) in parsed.tasks.iter().enumerate() {
            out.extend_from_slice(format!("  {}. [", i + 1).as_bytes());
            out.extend_from_slice(
                &[task.schedule.as_slice(), b"] ", &task.command, b"\n"].concat(),
            );
        }
    }
    Ok(out)
}

pub fn run(command: &str, matches: &ArgMatches) -> ExitCode {
    let args: Vec<&OsString> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .collect();
    let (operation, paths) = if command == "dir" {
        match args.split_first() {
            Some((operation, paths))
                if matches!(
                    operation.to_str(),
                    Some("allow" | "deny" | "check" | "status")
                ) =>
            {
                (operation.to_str(), paths)
            }
            _ => (None, args.as_slice()),
        }
    } else {
        (Some(command), args.as_slice())
    };
    if matches.get_count("help") == 0
        && paths.len() <= 1
        && let Some(operation) = operation
        && !args
            .iter()
            .any(|arg| arg.to_str().is_some_and(|s| s.starts_with('-')))
    {
        return match execute(operation, paths.first().copied(), matches) {
            Ok(bytes) => output::write_stdout(&bytes),
            Err(error) => output::report_error(&error.error_bytes()),
        };
    }
    crate::original::run(&std::env::args_os().skip(1).collect::<Vec<_>>())
}
