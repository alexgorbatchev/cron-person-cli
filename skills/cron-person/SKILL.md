---
name: cron-person
description: >-
  Use when operating the cron-person CLI: authorizing per-directory .cronrc
  schedules, syncing them into the user crontab, running tasks manually, or
  inspecting task run history and captured logs.
author: alexgorbatchev
metadata:
  created_on: 2026-10-29 11:31
  last_modified: 2026-12-16 05:38
  status: current
---

# cron-person

`cron-person` runs cron tasks declared in per-directory `.cronrc` files. A directory's tasks run only after `cron-person allow` records its `.cronrc` hash; any change to the file revokes that until it is approved again. Authorized tasks are compiled into a tagged block of the user crontab, and every run is recorded with its exit status and captured output.

Set `AGENT=1` for compact `key: value` output. Paths under the home directory print as `~`.

Scheduling needs a cron daemon and `crontab` (Linux, macOS). On macOS, scheduled runs of a `.cronrc` in a protected location (`~/Desktop`, `~/Documents`, `~/Downloads`, iCloud Drive, external or network volumes) fail with `Operation not permitted` unless `/usr/sbin/cron` has Full Disk Access. Windows supports authorization, `exec`, `task run` and history only; tasks there need `SHELL` naming a shell that accepts `-c`.

## `.cronrc` format

Crontab syntax: `NAME=value` lines set environment variables for every task, schedule lines (`*/5 * * * * ./script.sh`, `@hourly make sync`) define tasks. Each task runs in the folder containing `.cronrc` through `$SHELL -c` (the `.cronrc` `SHELL`, then the inherited `SHELL`, then `/bin/sh`), with `CRON_PERSON_DIR`, `CRON_PERSON_CRONRC` and `PWD` set to the task's directory and file.

`.cronrc` variables reach only the task and never the crontab, so `TZ=`, `CRON_TZ=`, `MAILTO` and similar there do not affect scheduling. Set daemon settings in the user crontab above the managed block, only where the daemon honors them (`SHELL`, `HOME`, `MAILTO` on cronie, Debian and macOS cron; `MAILFROM`, `CRON_TZ` on cronie). A `SHELL` set there must be POSIX-compatible, because cron runs generated entries through it. Schedules fire in the daemon's time zone, and daylight-saving behavior is the daemon's.

A `.cronrc` must be a regular file (symlinks are followed) of at most 1 MiB. A task command cannot contain a carriage return or NUL, and `allow` refuses a directory path containing a line break or NUL.

Commands over every tracked directory skip directories whose tasks cannot run (changed, removed, non-regular, unreadable or unparseable `.cronrc`, an unschedulable path, or a store entry that is not the canonical path, which `cron-person deny <dir>` removes) and still exit 0. `task list`, `crontab show` and `crontab sync` print `[WARN] skipped <dir>: <reason>` (`WARN: ...` in agent mode) on stderr; `status` shows the reason in that directory's row.

## Workflows

```sh
cron-person dir check ~/projects/app   # validate syntax and list tasks
cron-person allow ~/projects/app       # record the .cronrc SHA-256 hash
cron-person crontab sync               # install authorized tasks into the user crontab

AGENT=1 cron-person task history ~/projects/app --limit 5   # investigate failures
AGENT=1 cron-person task log <run-id> --tail 50
cron-person task log --follow <run-id>                      # watch a running task
cron-person task run ~/projects/app ./scripts/backup.sh     # run by hand, recorded as manual
```

## Global flags and environment

- `--store` (string, default empty): authorization store. Empty selects `$XDG_STATE_HOME/cron-person/allowed.json`, or `~/.local/state/cron-person/allowed.json` when `XDG_STATE_HOME` is unset or relative. Run history lives in `runs/` beside the store.
- `--config` (string, default empty): configuration file. Empty selects `$XDG_CONFIG_HOME/cron-person/config.json`, or `~/.config/cron-person/config.json`.
- `--help`, `-h` (bool); `--version`, `-v` (bool): prints the bare version.
- `AGENT`: `1`, `true` or `yes` selects agent mode for output, errors and help. `SHELL`: the task shell when `.cronrc` sets none.

## Configuration

Optional `config.json`; unknown keys are rejected.

```json
{ "history": { "retention_days": 30, "max_size_mb": 100, "max_run_mb": 10 } }
```

`retention_days` deletes older finished runs; `max_size_mb` deletes the oldest finished runs until history fits; `max_run_mb` stops storing a run's output past that size (the log ends `[cron-person] output truncated after N bytes`). `0` disables each limit. Runs in progress and each task's newest run are never deleted.

An invalid configuration never fails a task: the run uses defaults and records a warning. `status` reports it as invalid, and `crontab sync` refuses to install until it is fixed.

## Commands

- `cron-person allow [path]` / `cron-person dir allow [path]`: authorize the `.cronrc` in `path`; without it, the nearest `.cronrc` in the current directory or its ancestors, else the current directory. Agent output: `dir`, `status: allowed`, `hash`.
- `cron-person deny [path]` / `cron-person dir deny [path]`: revoke authorization (resolved like `allow`); its tasks leave the crontab on the next sync. Agent output: `dir`, `status: denied`.
- `cron-person dir check [path]`: parse and report tasks without changing anything. Agent output: `path`, `tasks_count`, `hash`.
- `cron-person dir status [path]`: one directory's status, hash, approval time and tasks. Agent output: `dir`, `status`, and `hash` when tracked.
- `cron-person status`: agent output `version`, `tracked_dirs`, `allowed_dirs`, `total_tasks`, `config`, `config_status` (`defaults`, `loaded` or `invalid`), `config_error` when invalid, then one tab-separated line per directory: `dir`, `status`, `hash`, and `tasks` or `problem`. Directory statuses: `allowed`, `changed`, `orphan` (`.cronrc` gone), `missing_cronrc` (not a regular file), `unauthorized` (non-canonical store entry), `unreadable`, `invalid`.
- `cron-person crontab sync`: replace the managed block via `crontab -l` / `crontab -`, leaving other entries. Generated entries embed this binary's absolute path and the absolute `--store` and `--config`, so rerun sync after moving any of them. A `crontab -e` session opened before a sync reinstalls the old block when saved, so rerun sync after hand edits. On macOS an approval prompt on the desktop can stall it. Agent output: `synced_directories`, `skipped_directories`, `status: success`.
- `cron-person crontab show`: print the block sync would install. `cron-person crontab uninstall`: remove the managed block without reading the store. Agent output: `crontab: uninstalled`.
- `cron-person task list`: agent output, one tab-separated line per task: `dir`, `file`, `line`, `schedule`, `description`, `cmd`.
- `cron-person task run <dir> <command...>`: run as cron would, after the same authorization check, recorded with trigger `manual`. Exits with the task's code, `128+N` for signal `N`, or 1. With a terminal stdin, Ctrl+C asks `Also terminate the task? [y/N]`; any answer but `y` (or a second Ctrl+C) detaches: the command exits 0 and prints the run ID (agent stderr: `detached: true`, `run_id`) while the task keeps running and recording. Without a terminal, Ctrl+C, SIGTERM and SIGHUP terminate. Termination sends SIGTERM to the process group, then SIGKILL after 10 seconds (Windows: Ctrl+Break, then ends the job).
- `cron-person task history [dir]`: runs newest first, including refused runs. `--task` (string, default empty) filters by task ID; `--limit` (int, default 20; `0` lists all). Agent output, one tab-separated line per run: `id`, `task`, `status`, `exit` (`-` when none), `trigger` (`cron` or `manual`), `started` (RFC 3339 UTC), `duration_ms`, `warnings`, `dir`, `cmd`. Statuses: `succeeded`, `failed`, `blocked` (refused before starting; `task log` shows why), `running`, `interrupted` (the recorder died). A task ID derives from the directory and exact command, so editing a command starts a new history.
- `cron-person task log <run-id>`: metadata, then output lines prefixed `[out] ` or `[err] ` (ordered within a stream, approximately across streams; lines over 64 KiB split). `--tail` (int, default 0 = all lines); `--follow`, `-f` (bool) prints new output until the run ends, and Ctrl+C stops only the following. Agent output: `id`, `task`, `status`, `exit`, `trigger`, `started`, `duration_ms`, `dir`, `cmd`, `error` when present, one `warning` per warning, `truncated: true` when cut, then `output:` and the raw lines; `--follow` appends `final_status`, `final_exit`, `final_duration_ms`.
- `cron-person exec <dir> [--] <command...>`: the entry point crontab lines call; runs in the foreground with trigger `cron`. If a background process the task left keeps its output open, capture stops 10 seconds after the task exits and the run records a warning, so redirect background output.
- `cron-person dashboard`: serve the bundled web UI at `127.0.0.1:8080`; `--port` (int, default 8080; `0` picks a free port). Open the printed URL including its token fragment. Saving a `.cronrc` there never authorizes it; use its Allow button, then `cron-person crontab sync`.
- `cron-person hook <bash|zsh|fish>`: a prompt hook to `eval` (Bash, Zsh) or `source` (Fish) that warns when the nearest `.cronrc` is unauthorized or modified.
- `cron-person skill` prints the skill install command; `cron-person help` and `cron-person completion` are the standard Cobra commands.

## Errors and exit codes

Errors go to stderr as `[ERROR] <message>` (`ERR: <message>` in agent mode). Exit 0 on success and 1 on failure, except task runs (the task's own code) and failed child commands such as `crontab`, whose code is preserved (`128 + signal` when killed). A run whose history cannot be written still executes, then exits non-zero with the recording error. An unknown subcommand of `dir`, `task` or `crontab` fails with `unknown command`.

## Contributing fixes

When you verify a bug in this tool or a mismatch between this skill and the tool, fix it in
<https://github.com/alexgorbatchev/cron-person-cli> with a regression test that fails without the fix, and open a
pull request. Use a minimal sanitized reproduction; keep raw logs, transcripts, credentials, private
endpoints and caller data out of the pull request.
