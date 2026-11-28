use base64::{Engine, engine::general_purpose::STANDARD};
use history_rs::history::*;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    time::{Duration, Instant},
};

fn emit(result: Result<Value>) {
    let value = match result {
        Ok(v) => v,
        Err(e) => {
            json!({"error":e.to_string(),"error_b64":STANDARD.encode(e.error_bytes()),"not_found":e.is_not_found()})
        }
    };
    println!("{}", value);
    io::stdout().flush().unwrap();
}
fn run_value(run: Run) -> Result<Value> {
    serde_json::from_slice(&run.json()?).map_err(|e| Error::new(e.to_string()))
}
struct ShortWriter(String);
impl Write for ShortWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.0.as_str() {
            "zero" => Ok(0),
            "short" => Ok(bytes.len() / 2),
            "error" => Err(io::Error::other("writer failed")),
            _ => panic!("unknown writer"),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let log = Log::new(&args[1]);
    match args[0].as_str() {
        #[cfg(unix)]
        "root64" => {
            use std::os::unix::ffi::OsStringExt;
            let root = std::ffi::OsString::from_vec(STANDARD.decode(&args[1]).unwrap());
            emit(
                Log::new(std::path::PathBuf::from(root))
                    .list(&Filter::default())
                    .and_then(|runs| {
                        runs.into_iter()
                            .map(run_value)
                            .collect::<Result<Vec<_>>>()
                            .map(Value::Array)
                    }),
            );
        }
        "writer" => emit(log.get(args[2].clone()).and_then(|r| {
            log.write_output(
                &mut ShortWriter(args[4].clone()),
                &r,
                args[3].parse().unwrap(),
            )
            .map(|()| json!(true))
        })),
        "get" => emit(log.get(args[2].clone()).and_then(run_value)),
        "list" => {
            let filter = args
                .get(2)
                .map(|s| serde_json::from_str::<Value>(s).unwrap())
                .unwrap_or(json!({}));
            let f = Filter {
                dir: filter["Dir"].as_str().unwrap_or("").into(),
                task_id: filter["TaskID"].as_str().unwrap_or("").into(),
                limit: filter["Limit"].as_i64().unwrap_or(0),
            };
            emit(log.list(&f).and_then(|runs| {
                runs.into_iter()
                    .map(run_value)
                    .collect::<Result<Vec<_>>>()
                    .map(Value::Array)
            }));
        }
        "prune" => emit(
            log.prune(
                Retention {
                    max_age: args[2].parse().unwrap(),
                    max_bytes: args[3].parse().unwrap(),
                },
                Time::parse(&args[4]).unwrap(),
            )
            .map(|()| json!(true)),
        ),
        "tail" | "follow" => {
            emit(log.get(args[2].clone()).and_then(|mut run| {
                let mut out = Vec::new();
                let tail = args[3].parse().unwrap();
                if args[0] == "tail" {
                    log.write_output(&mut out, &run, tail)?;
                } else {
                    let context = args
                        .get(4)
                        .map(|s| {
                            Context::with_deadline(
                                Instant::now() + Duration::from_millis(s.parse().unwrap()),
                            )
                        })
                        .unwrap_or_default();
                    run = log.follow(&context, &mut out, &run, tail, Duration::from_millis(1))?;
                }
                Ok(json!({"output":STANDARD.encode(out),"run":run_value(run)?}))
            }));
        }
        "hold" => {
            let opts = args
                .get(2)
                .map(|s| serde_json::from_str::<Value>(s).unwrap())
                .unwrap_or(json!({}));
            let rec = match log.start(StartOptions {
                dir: opts["Dir"].as_str().unwrap_or("/srv/a").into(),
                command: opts["Command"].as_str().unwrap_or("one").into(),
                trigger: opts["Trigger"].as_str().unwrap_or(TRIGGER_CRON).into(),
                max_output_bytes: opts["MaxOutputBytes"].as_i64().unwrap_or(0),
                warnings: opts["Warnings"]
                    .as_array()
                    .map(|v| {
                        v.iter()
                            .map(|s| GoString::from(s.as_str().unwrap()))
                            .collect()
                    })
                    .unwrap_or_default(),
            }) {
                Ok(r) => r,
                Err(e) => {
                    emit(Err(e));
                    return;
                }
            };
            emit(Ok(json!({"id":rec.id().text()})));
            for line in io::stdin().lock().lines() {
                let cmd: Value = serde_json::from_str(&line.unwrap()).unwrap();
                match cmd["Op"].as_str().unwrap() {
                    "out" | "err" => {
                        let bytes = STANDARD.decode(cmd["Data"].as_str().unwrap()).unwrap();
                        let mut writer = if cmd["Op"] == "out" {
                            rec.stdout()
                        } else {
                            rec.stderr()
                        };
                        emit(
                            writer
                                .write(&bytes)
                                .map(|n| json!(n))
                                .map_err(|e| Error::new(e.to_string())),
                        );
                    }
                    "warn" => {
                        rec.warn(cmd["Message"].as_str().unwrap());
                        emit(Ok(json!(true)));
                    }
                    "finish" => {
                        let code = cmd["Code"].as_i64().unwrap_or(0);
                        let error = (code != 0).then(|| {
                            let status = std::process::Command::new("/bin/sh")
                                .args(["-c", &format!("exit {code}")])
                                .status()
                                .unwrap();
                            let actual = i64::from(status.code().unwrap());
                            TaskError::exit(format!("exit status {actual}"), actual)
                        });
                        emit(rec.finish(error.as_ref()).map(|()| json!(true)));
                        return;
                    }
                    #[cfg(unix)]
                    "signal" => {
                        use std::os::unix::process::ExitStatusExt;
                        let status = std::process::Command::new("/bin/sh")
                            .args(["-c", "kill -KILL $$"])
                            .status()
                            .unwrap();
                        assert_eq!(status.signal(), Some(libc::SIGKILL));
                        emit(
                            rec.finish(Some(&TaskError::new("signal: killed")))
                                .map(|()| json!(true)),
                        );
                        return;
                    }
                    "reject" => {
                        emit(
                            rec.reject(cmd["Message"].as_str().unwrap())
                                .map(|()| json!(true)),
                        );
                        return;
                    }
                    "spawn" => {
                        emit(
                            rec.finish(Some(&TaskError::new(cmd["Message"].as_str().unwrap())))
                                .map(|()| json!(true)),
                        );
                        return;
                    }
                    "child" => {
                        let mut child = std::process::Command::new("sleep")
                            .arg("60")
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .spawn()
                            .unwrap();
                        let id = child.id();
                        std::thread::spawn(move || child.wait().unwrap());
                        emit(Ok(json!({"child":id})));
                    }
                    "abandon" => std::process::exit(0),
                    _ => panic!("unknown command"),
                }
            }
        }
        _ => panic!("unknown operation"),
    }
}
