//! History application rendering; persistence, liveness and streaming belong to history-rs.

use std::{
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
    time::Duration,
};

use crate::{cli, output};
use clap::ArgMatches;
use history_rs::history::{self, Filter, Run, Time};

fn append(out: &mut Vec<u8>, parts: &[&[u8]]) {
    for part in parts {
        out.extend_from_slice(part);
    }
}

fn displayed_path(bytes: &[u8]) -> Vec<u8> {
    display_rs::port::path(
        bytes,
        output::home().as_deref().map(|h| h.as_encoded_bytes()),
    )
}

fn exit(run: &Run) -> String {
    run.exit_code.map_or_else(|| "-".into(), |n| n.to_string())
}

fn status(run: &Run) -> Vec<u8> {
    let mut text = run.status.0.clone();
    if run.status.as_bytes() == b"failed"
        && let Some(code) = run.exit_code
    {
        text.extend_from_slice(format!(" (exit {code})").as_bytes());
    }
    text
}

fn duration(run: &Run) -> String {
    if run.finished_at.is_zero() {
        return "-".into();
    }
    // time.Duration.Round rounds ties away from zero and saturates on overflow.
    let n = i128::from(run.duration());
    let rounded = ((n.abs() + 500_000) / 1_000_000 * 1_000_000 * n.signum())
        .clamp(i128::from(i64::MIN), i128::from(i64::MAX));
    let n = rounded.unsigned_abs();
    if n == 0 {
        return "0s".into();
    }
    let sign = if rounded < 0 { "-" } else { "" };
    if n < 1_000_000_000 {
        return format!("{sign}{}ms", n / 1_000_000);
    }
    let seconds = n / 1_000_000_000;
    let mut out = sign.to_owned();
    if seconds >= 3600 {
        out.push_str(&format!("{}h", seconds / 3600));
    }
    if seconds >= 60 {
        out.push_str(&format!("{}m", seconds / 60 % 60));
    }
    out.push_str(&(seconds % 60).to_string());
    if n % 1_000_000_000 != 0 {
        out.push('.');
        out.push_str(format!("{:09}", n % 1_000_000_000).trim_end_matches('0'));
    }
    out.push('s');
    out
}

fn started(time: &Time) -> String {
    let text = time.format();
    let zone = if text.ends_with('Z') {
        "Z"
    } else {
        &text[text.len() - 6..]
    };
    format!("{}{zone}", &text[..19])
}

#[cfg(unix)]
fn local_zone() -> jiff::tz::TimeZone {
    use jiff::tz::TimeZone;
    use std::{fs, path::PathBuf};
    let tz = std::env::var_os("TZ");
    let name = tz.as_deref().map(|s| s.as_encoded_bytes());
    let name = name.map(|s| s.strip_prefix(b":").unwrap_or(s));
    let paths = match name {
        None => vec![PathBuf::from("/etc/localtime")],
        Some(b"" | b"UTC") => return TimeZone::UTC,
        Some(name) => {
            use std::os::unix::ffi::OsStrExt;
            let path = Path::new(std::ffi::OsStr::from_bytes(name));
            if path.is_absolute() {
                vec![path.to_owned()]
            } else if name.windows(2).any(|p| p == b"..") {
                return TimeZone::UTC;
            } else {
                [
                    "/usr/share/zoneinfo",
                    "/usr/share/lib/zoneinfo",
                    "/usr/lib/locale/TZ",
                    "/etc/zoneinfo",
                ]
                .iter()
                .map(|root| Path::new(root).join(path))
                .collect()
            }
        }
    };
    for path in paths {
        if let Ok(data) = fs::read(path)
            && let Ok(zone) = TimeZone::tzif("Local", &data)
        {
            return zone;
        }
    }
    TimeZone::UTC
}

fn human_time(time: &Time, zone: &jiff::tz::TimeZone) -> String {
    use chrono::{Datelike, Timelike};
    let text = time.format();
    // Time's public formatter is a validated calendar value, including Go's
    // accepted offsets beyond 24 hours. Chrono's RFC3339 parser rejects those.
    let civil = chrono::NaiveDateTime::parse_from_str(&text[..19], "%Y-%m-%dT%H:%M:%S")
        .expect("history Time has a valid calendar");
    let offset = if text.ends_with('Z') {
        0
    } else {
        let suffix = &text[text.len() - 6..];
        let h: i64 = suffix[1..3].parse().expect("Time offset hours");
        let m: i64 = suffix[4..6].parse().expect("Time offset minutes");
        (h * 3600 + m * 60) * if suffix.starts_with('-') { -1 } else { 1 }
    };
    let seconds = civil.and_utc().timestamp() - offset;
    let ts = jiff::Timestamp::from_second(seconds.clamp(
        jiff::Timestamp::MIN.as_second(),
        jiff::Timestamp::MAX.as_second(),
    ))
    .expect("clamped timestamp");
    let info = zone.to_offset_info(ts);
    let local = chrono::DateTime::from_timestamp(seconds + i64::from(info.offset().seconds()), 0)
        .expect("history calendar and local offset fit chrono");
    format!(
        "{}{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
        if local.year() < 0 { "-" } else { "" },
        local.year().unsigned_abs(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute(),
        local.second(),
        info.abbreviation()
    )
}

fn header(run: &Run, agent: bool, zone: &jiff::tz::TimeZone) -> Vec<u8> {
    let mut out = Vec::new();
    if agent {
        append(
            &mut out,
            &[
                b"id: ",
                &run.id.0,
                b"\ntask: ",
                &run.task_id.0,
                b"\nstatus: ",
                &run.status.0,
            ],
        );
        append(
            &mut out,
            &[
                format!("\nexit: {}\ntrigger: ", exit(run)).as_bytes(),
                &run.trigger.0,
            ],
        );
        append(
            &mut out,
            &[
                format!(
                    "\nstarted: {}\nduration_ms: {}\ndir: ",
                    started(&run.started_at),
                    run.duration() / 1_000_000
                )
                .as_bytes(),
                &displayed_path(&run.dir.0),
                b"\ncmd: ",
                &run.command.0,
                b"\n",
            ],
        );
    } else {
        append(
            &mut out,
            &[
                b"Run:        ",
                &run.id.0,
                b"\nTask:       ",
                &run.task_id.0,
                b"\nDirectory:  ",
                &displayed_path(&run.dir.0),
                b"\nCommand:    ",
                &run.command.0,
                b"\nTrigger:    ",
                &run.trigger.0,
                b"\nStatus:     ",
                &status(run),
                b"\n",
            ],
        );
    }
    if !run.error.is_empty() {
        append(
            &mut out,
            &[
                if agent { b"error: " } else { b"Error:      " },
                &output::display_error(&run.error.0),
                b"\n",
            ],
        );
    }
    for warning in &run.warnings {
        append(
            &mut out,
            &[
                if agent { b"warning: " } else { b"Warning:    " },
                &output::display_error(&warning.0),
                b"\n",
            ],
        );
    }
    if run.truncated {
        out.extend_from_slice(if agent {
            b"truncated: true\n"
        } else {
            b"Truncated:  output beyond history.max_run_mb was not stored\n"
        });
    }
    if agent {
        out.extend_from_slice(b"output:\n");
    } else {
        out.extend_from_slice(
            format!(
                "Started:    {}\nDuration:   {}\n\nOutput:\n",
                human_time(&run.started_at, zone),
                duration(run)
            )
            .as_bytes(),
        );
    }
    out
}

fn list(
    matches: &ArgMatches,
    log: &history::Log,
    agent: bool,
    zone: &jiff::tz::TimeZone,
) -> Result<Vec<u8>, Vec<u8>> {
    let mut filter = Filter {
        limit: *matches.get_one::<i64>("limit").expect("default limit"),
        ..Filter::default()
    };
    if let Some(dir) = matches.get_one::<OsString>("dir") {
        let path = store_rs::store::absolute(Path::new(dir)).map_err(|error| {
            [
                b"resolving directory ".as_slice(),
                dir.as_encoded_bytes(),
                b": ",
                &error.error_bytes(),
            ]
            .concat()
        })?;
        filter.dir = output::path_bytes(&path).into();
    }
    if let Some(task) = matches.get_one::<OsString>("task") {
        filter.task_id = task.as_encoded_bytes().to_vec().into();
    }
    if filter.limit < 0 {
        return Err(format!("--limit must be zero or greater, got {}", filter.limit).into_bytes());
    }
    let runs = log.list(&filter).map_err(|e| e.error_bytes().to_vec())?;
    let mut out = Vec::new();
    if !agent {
        out.extend_from_slice(if runs.is_empty() {
            b"No recorded task runs.\n"
        } else {
            b"Task Runs:\n"
        });
    }
    for run in runs {
        if agent {
            append(
                &mut out,
                &[
                    b"id: ",
                    &run.id.0,
                    b"\ttask: ",
                    &run.task_id.0,
                    b"\tstatus: ",
                    &run.status.0,
                ],
            );
            append(
                &mut out,
                &[
                    format!("\texit: {}\ttrigger: ", exit(&run)).as_bytes(),
                    &run.trigger.0,
                ],
            );
            append(
                &mut out,
                &[
                    format!(
                        "\tstarted: {}\tduration_ms: {}\twarnings: {}\tdir: ",
                        started(&run.started_at),
                        run.duration() / 1_000_000,
                        run.warnings.len()
                    )
                    .as_bytes(),
                    &displayed_path(&run.dir.0),
                    b"\tcmd: ",
                    &run.command.0,
                    b"\n",
                ],
            );
        } else {
            let tag: &[u8] = match run.status.as_bytes() {
                b"succeeded" => b"[OK]",
                b"running" => b"[INFO]",
                _ => b"[ERROR]",
            };
            append(
                &mut out,
                &[b"  ", tag, b" ", &run.id.0, b"  ", &status(&run), b"\n"],
            );
            append(
                &mut out,
                &[
                    format!(
                        "     Started: {}  Duration: {}  Trigger: ",
                        human_time(&run.started_at, zone),
                        duration(&run)
                    )
                    .as_bytes(),
                    &run.trigger.0,
                ],
            );
            if !run.warnings.is_empty() {
                out.extend_from_slice(
                    format!("  Warnings: {} (see task log)", run.warnings.len()).as_bytes(),
                );
            }
            append(
                &mut out,
                &[
                    b"\n     Task: ",
                    &run.task_id.0,
                    b"  ",
                    &displayed_path(&run.dir.0),
                    b"  ",
                    &run.command.0,
                    b"\n",
                ],
            );
        }
    }
    Ok(out)
}

fn show(
    matches: &ArgMatches,
    log: &history::Log,
    agent: bool,
    zone: &jiff::tz::TimeZone,
) -> Result<Vec<u8>, Vec<u8>> {
    let tail = *matches.get_one::<i64>("tail").expect("default tail");
    if tail < 0 {
        return Err(format!("--tail must be zero or greater, got {tail}").into_bytes());
    }
    let id = matches.get_one::<OsString>("id").expect("required run id");
    let run = log.get(id.as_encoded_bytes().to_vec()).map_err(|e| {
        if e.is_not_found() {
            [
                e.error_bytes(),
                b": run 'cron-person task history' to list recorded runs",
            ]
            .concat()
        } else {
            e.error_bytes().to_vec()
        }
    })?;
    let mut out = header(&run, agent, zone);
    if *matches.get_one::<bool>("follow").expect("default follow") {
        io::stdout()
            .lock()
            .write_all(&out)
            .map_err(|e| output::write_error("/dev/stdout", e))?;
        #[cfg(unix)]
        use std::os::fd::AsFd;
        #[cfg(windows)]
        use std::os::windows::io::AsHandle;
        let stdout = io::stdout();
        #[cfg(unix)]
        let descriptor = stdout.as_fd().try_clone_to_owned();
        #[cfg(windows)]
        let descriptor = stdout.as_handle().try_clone_to_owned();
        let stdout =
            std::fs::File::from(descriptor.map_err(|e| output::write_error("/dev/stdout", e))?);
        let final_run = log
            .follow_file(
                &history::Context::new(),
                stdout,
                std::path::Path::new("/dev/stdout"),
                &run,
                tail,
                Duration::from_millis(200),
            )
            .map_err(|e| {
                if e.is_broken_pipe() {
                    output::propagate_broken_pipe(&io::Error::from(io::ErrorKind::BrokenPipe));
                }
                e.error_bytes().to_vec()
            })?;
        if agent {
            return Ok([
                b"final_status: ".as_slice(),
                &final_run.status.0,
                format!(
                    "\nfinal_exit: {}\nfinal_duration_ms: {}\n",
                    exit(&final_run),
                    final_run.duration() / 1_000_000
                )
                .as_bytes(),
            ]
            .concat());
        }
        return Ok([
            b"\nFinished:   ".as_slice(),
            &status(&final_run),
            format!(" after {}\n", duration(&final_run)).as_bytes(),
        ]
        .concat());
    }
    let header_len = out.len();
    log.write_output(&mut out, &run, tail)
        .map_err(|e| e.error_bytes().to_vec())?;
    if out.len() == header_len && !agent {
        out.extend_from_slice(b"  (no output captured)\n");
    }
    Ok(out)
}

pub fn run(command: &str, matches: &ArgMatches) -> ExitCode {
    if matches.get_count("help") != 0 || !cfg!(unix) {
        return crate::original::run(&std::env::args_os().skip(1).collect::<Vec<_>>());
    }
    #[cfg(unix)]
    let zone = local_zone();
    #[cfg(not(unix))]
    let zone = jiff::tz::TimeZone::UTC;
    let result = cli::get_store(matches)
        .map_err(|e| e.error_bytes())
        .and_then(|store| {
            let log = history::new(history::dir_for_store(store.path()));
            if command == "history" {
                list(matches, &log, output::agent_mode(), &zone)
            } else {
                show(matches, &log, output::agent_mode(), &zone)
            }
        });
    match result {
        Ok(bytes) => output::write_stdout(&bytes),
        Err(error) => output::report_error(&error),
    }
}
