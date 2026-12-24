---
created_on: 2026-09-24 17:53
last_modified: 2026-12-02 14:27
status: current
---

# cron-person-cli

Higher-order per-directory crontab manager with direnv-style shell integration

## Commands
- **Build Local Binary:** `just build` (compiles to `bin/cron-person`)
- **Install Development Build:** `just dev-bootstrap` builds version `999.0.0-dev--<release>+<revision>` (`<release>` is the nearest reachable `vX.Y.Z` tag without its `v`, or `0.0.0`) and registers it through `dotfiles tool dev use cron-person`, preserving release payloads. Override the dotfiles root with `just dev-bootstrap /path/to/dotfiles`. Requires a dotfiles CLI with development override support. Run `dotfiles tool dev off cron-person` in that project to resume managed releases.
- **Run CLI with Arguments:** `just run [args...]` (builds `bin/cron-person` and runs `./bin/cron-person`)
- **Run CLI in Agent Mode:** `just run-ai [args...]` (`AGENT=1 ./bin/cron-person`)
- **Run Tests:** `just test` checks the native Rust packages, Python controllers and frontend types. `just test-affected [base]` selects changed packages and transitive consumers; CI uses the same selector. `just rust <module> test` runs one native component; `just test-go-reference` runs the original Go test oracle.
- **Test the Dashboard:** `just web check` runs frontend formatting, lint, types, unused-code analysis, Vitest unit tests, the offline glossary check and Bun Storybook play tests in Chromium. Coverage retains all production files, using Chromium counters for components and unit counters for API/schedule logic; the combined report under `.state/frontend-coverage/` requires 90% lines and functions. Run `just web build` to refresh embedded dashboard assets and dependency notices.
- **Refresh the Interface Glossary:** `just web glossary [CODE...]` rebuilds the embedded dashboard assets and photographs the listed entries again, or all of them, with stubbed API data; it needs Node 22, `ffmpeg` and Playwright's Chromium. `just web glossary --check` compares without replacing media. Each run that finds a difference shows it in `web/glossary/changes/index.html`. `just web glossary-check` works offline, is part of `just web check`, and fails when the code of an entry changed since its picture. The files listed in `web/glossary/tool.json` come from the `ui-glossary` skill and are not edited here. `devhost start --detach` serves the page.
- **Run Cron Daemon Integration Test:** `just test-daemon` installs generated native entries into real Debian cron inside a disposable container and waits for actual fires (about 5 minutes, needs Docker). It checks working directories, environment, literal percent signs, changed/revoked authorizations, in-place upgrades, moved binaries and uninstall. Ordinary tests use file-backed fake crontabs and never alter the user's crontab.
- **Verify a Published Release:** `just verify-release <tag>` reads the tag's release workflow run, assets, `checksums.txt`, and each binary's embedded version from GitHub without changing anything; run it after every release.
- **Measure Capacity:** `just bench` compares Go and Rust `status`, `task list`, `crontab show`, the prompt hook and `allow` with 10, 100 and 1000 tracked directories of ten-task `.cronrc` files. Run it before and after changes to whole-store paths.
- **Check Coverage and Races:** `just coverage [unit]` runs the strict Linux x64 production gates: >=90% of Rust lines and functions per package, plus the original Go race-enabled per-package >=90% statement gate (`.testcoverage.yml`). Application/dashboard replay requires `RUST_ANYTHING_TOOL` or `--tool` naming the qualified tool with adjacent provenance. Use hosted coverage when the native compiler, LLVM tools or reference toolchain are unavailable. Cross-process behavior requires the retained subprocess fixtures; the Go race detector only sees one process.
- **Scan for Vulnerabilities:** `just vuln` checks every Rust lockfile with cargo-audit and scans the original Go application once per released `GOOS` (linux, darwin, windows), including the pinned standard library. It needs the current advisory databases and network, so it is separate from `just check`; CI and release checks preserve both scans.
- **Run Static Analysis & Tests:** `just check` checks controllers, Rust formatting/strict Clippy, frontend types and production coverage. Use `just test-affected [base]` and the affected package coverage gates when only part of the input graph changes.
- **Run Linter / Static Analysis:** `just vet` or `just lint` runs strict native Clippy and frontend types; `just rust reference vet-go` vets the Go oracle.
- **Format Source Code:** `just fmt` formats Rust; `just fmt-check` checks formatting.

## Setup & Environment
- **Prerequisites:** Rust 1.100.0 with Cargo, `just`, and Python 3.14 through `uv`. Go's `go.mod` toolchain pin is required for original-oracle tests; Bun 1.4.5 is required only for frontend development. `just setup` fetches locked dependencies. The built application needs neither Go nor Bun.
- **Temporary Files:** Build and coverage scratch uses an invocation-owned child of `.tmp/` within the project root. Keep test suites on the system temporary directory; do not export project-local `TMPDIR`, `TMP`, `TEMP`, or `GOTMPDIR` into tests. `scripts/check-coverage.sh` passes its unique profile to the native coverage tool, stops consumer process groups, and removes owned scratch on success, failure, and cancellation. Preserve scratch if shutdown cannot be verified; never remove another invocation's directory. Local checks, CI, and release verification use this recipe.

## Conventions
- **Output Formatting & No Decorative Headers:** All CLI output must be plain text without emojis across all modes.
- **Help Screens & Terminal Width:** CLI help output (`--help`) must display an aligned hierarchical tree view with `├─` and `╰─` glyphs, with long text wrapped to the terminal width and never truncated. Human help takes its width from `$COLUMNS`, then the terminal; unsized nonterminal output stays unwrapped, and a single word wider than the screen stays whole on its own line. Agent help (`AGENT=1`) is never wrapped or shortened. Native help preserves the original `cobra-help-tree/v4` behavior; `cmd/cron-person/help_width_test.go` and native Go comparisons pin the contract.
- **Interface Glossary:** Codes such as `P03` refer to entries in `web/glossary/site/entries.js`; `web/glossary/captures.mjs` names their source. In the same commit as an interface change, run `just web glossary CODE...` for the changed parts, look at the new pictures and correct the text. Give a new part an entry and a capture. For a removed part, delete its entry, capture and media, and add its code to `retired`. Never renumber or reuse a code.
- **Agent Mode (`AGENT=1`):** When `AGENT=1` is set, output compact key-value pairs or bullets.
- **Hermetic Unit Tests:** All unit tests must remain 100% offline and hermetic. Check every fixture setup error (files, directories, approvals) instead of discarding it. Discovery tests place a `.cronrc` at the fixture root so the ancestor walk never leaves the fixture; only the no-`.cronrc` case depends on real ancestors, and it skips, naming the file, when one exists.
- **Agent Skill:** `skills/cron-person/SKILL.md` is the operating reference for agents; `cron-person skill` prints only its install command and URL, never the skill itself. Preserve the original generated output. `TestSkillDocumentsEveryCommandAndFlag` fails when the skill omits a command, flag, argument or catalog environment variable.
- **Run History:** Record every `exec` and `task run` invocation through `runner.ExecOptions.History`, including refused runs. Task execution must never depend on history, configuration, or pruning succeeding: report those failures after the task finishes. Determine run liveness with the run's OS-held lock (`internal/filelock`), never by probing PIDs. A foreground `task run` delegates recording to a `cron-person exec` child in its own session (`attach.go`), so capture survives detaching; tests re-execute the test binary as the CLI through `TestMain` (`CRON_PERSON_TEST_AS_CLI`).
- **Generated Commands:** Keep the entire task command inside one shell argument, escape cron percent signs, and pass the absolute authorization store and configuration paths explicitly. Test generated entries through the outer shell as in `cmd/cron-person/generated_test.go`.

## Boundaries
- **Always:** Maintain >=90% production line and function coverage per Rust package and >=90% statement coverage in every original Go package. `just coverage` and CI enforce these independent gates.
- **Always:** Run the affected test, lint and package coverage gates before integration; use `just test` and `just vet` when the change reaches every package. Preserve valid receipts for unchanged input closures. Native Linux, macOS and Windows checks cover x64 and ARM64.
- **Always:** Update `skills/cron-person/SKILL.md` and its `last_modified` in the same change as any command, argument, flag, default, environment variable, configuration setting, output, or side-effect change.
- **Always:** Resolve vulnerabilities that `just vuln` reports by upgrading the affected dependency or pinned compiler before releasing. Rerun a scan that fails for network or database reasons; never skip or silence it.
- **Never:** Commit compiled binaries (e.g. `bin/cron-person`) to git.

## Release Acceptance

Before tagging, write `.github/release-notes/<tag>.md` with a `## Summary` and concise verified user-visible changes. Pushing a `v*` tag runs the complete CI gates and builds native Rust release archives on all six hosts. The ordinary `verify` job requires both; the `release` job publishes the twelve qualified versioned/unversioned archive aliases and `checksums.txt` only after verification succeeds. `.goreleaser.yml` remains the archive target/name inventory.

After publication, run `just verify-release <tag>`. It reads GitHub without modifying the release, requires its newest workflow run to succeed and `release` to start after `verify`, rejects drafts, checks the exact asset set and every SHA-256, and inspects each binary's OS/architecture/version without foreign execution. It supports original Go build information and native Rust identity, and starts only the current host's binary to verify `--version`. It reports every independent failure and exits nonzero. `GITHUB_TOKEN` or authenticated `gh` avoids API rate limits.
