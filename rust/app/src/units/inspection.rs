//! Overall status and task listing use the same inspected authorization snapshots.

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use clap::ArgMatches;
use store_rs::store::{self, Directory, Record, Skipped};

use crate::{cli, output};
use output::{display_error, display_path, path_bytes};

// The reference's unversioned development build uses this version. Release
// metadata is wired with the final standalone build recipes.
const VERSION: &str = "0.0.1";

fn single_line(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .flat_map(|byte| match byte {
            b'\r' => b"\\r".as_slice(),
            b'\n' => b"\\n",
            0 => b"\\x00",
            _ => std::slice::from_ref(byte),
        })
        .copied()
        .collect()
}

fn config_path(matches: &ArgMatches) -> store::Result<PathBuf> {
    let path = match matches.get_one::<OsString>("config") {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => config_rs::port::default_path_os(
            &std::env::var_os("XDG_CONFIG_HOME").unwrap_or_default(),
            output::home().as_deref(),
        )
        .map_err(|error| store::Error::Message(format!("resolving config path: {error}")))?,
    };
    store::absolute(&path)
}

struct Row {
    record: Record,
    status: &'static str,
    tasks: usize,
    problem: Option<Vec<u8>>,
}

fn status(
    ready: Vec<Directory>,
    skipped: Vec<Skipped>,
    matches: &ArgMatches,
) -> store::Result<Vec<u8>> {
    let allowed = ready.len();
    let tasks: usize = ready.iter().map(|dir| dir.file.tasks.len()).sum();
    let mut rows: Vec<_> = ready
        .into_iter()
        .map(|dir| Row {
            tasks: dir.file.tasks.len(),
            record: dir.record,
            status: "allowed",
            problem: None,
        })
        .chain(skipped.into_iter().map(|dir| Row {
            record: dir.record,
            status: dir.status.as_str(),
            tasks: 0,
            problem: Some(dir.problem.error_bytes()),
        }))
        .collect();
    rows.sort_by_key(|row| path_bytes(&row.record.dir));
    let path = config_path(matches)?;
    let config_error = config_rs::port::load(&path).err().map(|e| e.error_bytes());
    let config_state = if config_error.is_some() {
        "invalid"
    } else if path.metadata().is_ok() {
        "loaded"
    } else {
        "defaults"
    };
    let mut out = Vec::new();
    if output::agent_mode() {
        out.extend_from_slice(format!("version: {VERSION}\ntracked_dirs: {}\nallowed_dirs: {allowed}\ntotal_tasks: {tasks}\nconfig: ", rows.len()).as_bytes());
        out.extend_from_slice(&display_path(&path));
        out.extend_from_slice(format!("\nconfig_status: {config_state}\n").as_bytes());
        if let Some(error) = config_error {
            out.extend_from_slice(
                &[b"config_error: ".as_slice(), &display_error(&error), b"\n"].concat(),
            );
        }
        for row in rows {
            out.extend_from_slice(
                &[
                    b"dir: ".as_slice(),
                    &single_line(&display_path(&row.record.dir)),
                ]
                .concat(),
            );
            out.extend_from_slice(
                format!("\tstatus: {}\thash: {}", row.status, row.record.hash).as_bytes(),
            );
            match row.problem {
                Some(error) => out.extend_from_slice(
                    &[
                        b"\tproblem: ".as_slice(),
                        &single_line(&display_error(&error)),
                        b"\n",
                    ]
                    .concat(),
                ),
                None => out.extend_from_slice(format!("\ttasks: {}\n", row.tasks).as_bytes()),
            }
        }
        return Ok(out);
    }
    out.extend_from_slice(if config_error.is_some() {
        b"[WARN] cron-person system status: configuration invalid, defaults in use\n"
    } else {
        b"[OK] cron-person system status: active\n"
    });
    out.extend_from_slice(format!("  Version:              {VERSION}\n  Tracked Directories:  {}\n  Allowed Directories:  {allowed}\n  Active Tasks:         {tasks}\n  Configuration:        ", rows.len()).as_bytes());
    out.extend_from_slice(&display_path(&path));
    out.extend_from_slice(format!(" ({config_state})\n").as_bytes());
    if let Some(error) = config_error {
        out.extend_from_slice(
            &[
                b"  Configuration Error:  ".as_slice(),
                &display_error(&error),
                b"\n",
            ]
            .concat(),
        );
    }
    if rows.is_empty() {
        out.extend_from_slice(
            b"\nNo tracked directories. Use 'cron-person allow <path>' to authorize a directory.\n",
        );
    } else {
        out.extend_from_slice(b"\nTracked Directories:\n");
        for row in rows {
            let label: &[u8] = if row.problem.is_some() {
                b"  [WARN] "
            } else {
                b"  [OK] "
            };
            out.extend_from_slice(&[label, &single_line(&display_path(&row.record.dir))].concat());
            if row.problem.is_some() {
                out.extend_from_slice(format!(" ({})\n", row.status).as_bytes());
            } else {
                let plural = if row.tasks == 1 { "" } else { "s" };
                out.extend_from_slice(
                    format!(" ({}, {} task{plural})\n", row.status, row.tasks).as_bytes(),
                );
            }
            out.extend_from_slice(format!("     Hash: {}\n", row.record.hash).as_bytes());
            if let Some(error) = row.problem {
                out.extend_from_slice(
                    &[
                        b"     Problem: ".as_slice(),
                        &single_line(&display_error(&error)),
                        b"\n",
                    ]
                    .concat(),
                );
            }
        }
    }
    Ok(out)
}

fn tasks(ready: Vec<Directory>, skipped: Vec<Skipped>) -> store::Result<Vec<u8>> {
    for dir in skipped {
        output::warning(&single_line(
            &[
                b"skipped ".as_slice(),
                &display_path(&dir.record.dir),
                b": ",
                &display_error(&dir.problem.error_bytes()),
            ]
            .concat(),
        ));
    }
    let mut tasks = Vec::new();
    for dir in ready {
        for task in dir.file.tasks {
            let description =
                cronrc_rs::port::describe(String::from_utf8_lossy(&task.schedule).into_owned())
                    .map_err(|error| {
                        store::Error::Context(
                            [
                                b"describing schedule at ".as_slice(),
                                &path_bytes(&dir.file.path),
                                format!(":{}", task.line_number).as_bytes(),
                            ]
                            .concat(),
                            Box::new(store::Error::Message(error)),
                        )
                    })?;
            tasks.push((
                dir.record.dir.clone(),
                dir.file.path.clone(),
                task,
                description,
            ));
        }
    }
    let mut out = Vec::new();
    if output::agent_mode() {
        for (dir, path, task, description) in tasks {
            out.extend_from_slice(
                &[
                    b"dir: ".as_slice(),
                    &display_path(&dir),
                    b"\tfile: ",
                    &display_path(&path),
                ]
                .concat(),
            );
            out.extend_from_slice(format!("\tline: {}\tschedule: ", task.line_number).as_bytes());
            out.extend_from_slice(&task.schedule);
            out.extend_from_slice(format!("\tdescription: {description}\tcmd: ").as_bytes());
            out.extend_from_slice(&task.command);
            out.push(b'\n');
        }
    } else if tasks.is_empty() {
        out.extend_from_slice(b"No tasks found in authorized directories.\n");
    } else {
        out.extend_from_slice(format!("Total scheduled tasks: {}\n\n", tasks.len()).as_bytes());
        let mut current = PathBuf::new();
        for (dir, path, task, description) in tasks {
            if dir != current {
                out.extend_from_slice(
                    &[b"Directory: ".as_slice(), &display_path(&dir), b"\n"].concat(),
                );
                current = dir;
            }
            out.extend_from_slice(format!("  {description} [").as_bytes());
            out.extend_from_slice(&task.schedule);
            out.extend_from_slice(&[b"]\n    Source: ".as_slice(), &display_path(&path)].concat());
            out.extend_from_slice(format!(":{}\n    Command: ", task.line_number).as_bytes());
            out.extend_from_slice(&task.command);
            out.push(b'\n');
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
    let supported = matches.get_count("help") == 0
        && if command == "status" {
            args.is_empty()
        } else {
            args.len() == 1
                && args[0] == "list"
                && matches.get_many::<OsString>("limit").is_none()
                && matches.get_many::<OsString>("tail").is_none()
        };
    if !supported {
        return crate::original::run(&std::env::args_os().skip(1).collect::<Vec<_>>());
    }
    let result = cli::get_store(matches)
        .and_then(|st| st.schedulable())
        .and_then(|(ready, skipped)| {
            if command == "status" {
                status(ready, skipped, matches)
            } else {
                tasks(ready, skipped)
            }
        });
    match result {
        Ok(bytes) => output::write_stdout(&bytes),
        Err(error) => output::report_error(&error.error_bytes()),
    }
}
