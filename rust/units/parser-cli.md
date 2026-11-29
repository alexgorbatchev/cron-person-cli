---
created_on: 2026-11-29 12:38
last_modified: 2026-11-29 12:38
status: current
---

# Native operational parser ledger

This unit prepares the native application's operational argument normalization. It preserves the original parser's accepted flag syntax while supplying the existing typed unit matches. Parent-owned `main.rs` now calls this route after metadata and completion selection; that integration is verified by source inspection. The parent retains executable qualification. No Rust compilation, tests, Clippy, coverage, gate, benchmark or platform execution ran for this delivery.

## Original contract and observed behavior

The source contract is the current Go command constructors in `cmd/cron-person/root.go`, `dir.go`, `task.go`, `history.go`, `crontab.go`, `exec.go`, `hook.go` and `dashboard.go`; the shared metadata is translated in `rust/app/src/help.rs`. Cobra v1.10.2 `command.go`, `args.go` and `cobra.go` define command discovery, help/version precedence and positional diagnostics. pflag v1.0.9 `flag.go` and `errors.go` define flag scanning and errors. Go 1.26.11 `internal/strconv/atoi.go` defines signed base-zero integer syntax, underscore rules, range checks and diagnostic precedence.

Cobra discovers the command before parsing its final flag set. Consequently, a leaf flag can precede its parent command: `--limit=01 task history` and `task --limit=01 history` both select history and mean one result. Flags remain interspersed with positionals until a literal `--`; flags after that delimiter are ordinary positional bytes. String flags consume their next token even when it begins with a hyphen. Repeated flags validate each occurrence and retain the last value: a later valid value does not erase an earlier parse error. Boolean flags accept exactly Go's twelve true/false spellings and a missing boolean option value means true. Short boolean groups apply left to right.

Integer flags accept decimal, legacy octal, binary/octal/hexadecimal prefixes, signs and legal underscores. Values are signed 64-bit integers on the six selected release targets. Unsigned accumulation overflow can precede a later malformed digit; signed overflow is checked after scanning. Negative history limits and log tails parse successfully and are then rejected by their command's existing semantic check. This unit preserves that distinction.

A retained current Go executable supplies 144 fresh original CLI observations in both human and agent modes. Its SHA-256 is `7a453933e6c2220d46d264ff483a45566e1e250b0b01cd06e2bbb9f6c53f2bc9`; its parent-owned receipt records Go 1.26.11, revision `26aab1ebe3225a92dac73fc9715388487813b6eb`, the dirty checkout's exact source hashes and build metadata. The delivery audit verifies the executable hash and every recorded production Go source against the current checkout. The earlier screenshot binary is not used as a parity oracle.

The fresh observations include base-zero limits, parent and root flag placement, every boolean spelling, short groups, repeated overrides, inherited store/config paths, false help values, literal `--`, hyphen-leading string values and error precedence. They exercise finished history records, read-only status/task inspection, generated hook text and an empty bounded cronrc. No tasks, servers, crontab operations or authorization mutations execute. These observations establish original behavior; they establish no Rust parity result.

## Delivered source and effects

| Path | Responsibility |
| --- | --- |
| `rust/app/src/cli.rs` | Shared validation now retains effective values; normalizes original syntax into typed native matches; exposes the completion validation seam; repairs the bridge-disabled quote API path. |
| `rust/app/tests/help_parser.rs` | Preserves prior metadata tests; adds native typed-match contracts and an opt-in fresh Go/native operational comparison. |
| `rust/units/parser-cli.md` | Contract, attribution, API integration, validation boundaries and acceptance requirements. |

The unique ignored delivery checkpoint retains these paths' exact hashes and byte sizes, a patch, executed source-only checks and timings, current Go observations, source/oracle fingerprints, ownership receipts and cleanup evidence. No other production files, manifests, lockfiles, original recordings or known-difference rules change.

`ParsedFlags` and `parse_flags` replace the help-only intermediate result. The same metadata, validation, diagnostics and positional rules serve help, operational parsing and completion. `set_flag` records each validated flag once and replaces its effective value on repetition; every occurrence is still validated. `integer_value` returns the original parser's actual signed value. The typed history count accessor uses that same conversion instead of rejecting nondecimal syntax.

`operational_matches(&[OsString])` resolves the command, validates flags and cardinality, derives the typed route from the actual clap command tree, and converts effective booleans/integers to canonical values. It moves flags to the typed leaf and inserts `--` before adapter names and original positionals. Existing flat adapters keep their command-name positional prefixes; typed history/log/exec/run nodes keep their existing accessors. Raw string values and command tails remain `OsString`. The only unsafe conversion reconstructs string flag slices from this process's existing `OsStr` encoding at the ASCII equals delimiter; it does not decode or replace arbitrary bytes. This follows the standard library's documented `OsStr::from_encoded_bytes_unchecked` boundary contract.

Explicit flags of a still-unported flat adapter derive their names and types from existing help metadata. No second command or flag catalog is introduced. This route does not make an unported command's implementation native; its unit dispatch remains parent-owned. A mapping failure after successful original validation returns a diagnostic instead of silently delegating to Go.

The parser reads no environment, terminal, application file or store. It performs no process execution, mutation, directory change or output. The completion seam returns presence independently of effective value, so an explicitly false help/version flag remains changed. The parent owns all completion generation and protocol behavior.

The no-default-feature quote call is `cronrc_rs::port::native::quote`. This corrects the nonexistent path reported by the parent's hosted application compilation. No dependency, license or notice addition is required: the existing application notices already include Cobra, pflag and Go source adaptation licenses and change statements. No command, default, environment variable or intended output contract changes, so no agent skill contract change is introduced.

## Integration API

The application first selects native metadata and completion through its existing routes. It then calls:

```rust
match cli::operational_matches(&argv[1..]) {
    Ok(Some(matches)) => {
        let (command, sub) = matches.subcommand().unwrap_or((cli::ROOT, &matches));
        if let Some(code) = units::dispatch(command, sub) {
            return code;
        }
    }
    Err(error) => return output::report_error(&error),
    Ok(None) => {}
}
```

The existing migration switch remains only for metadata/version/protocol routing or an implementation still absent from unit dispatch. Valid operational flag forms do not return `None` from the normalization route. Existing Count/get_count help accessors remain zero after effective false help flags. Existing typed `OsString`, `i64` and `bool` accessors retain their IDs and defaults. Parent-level history limit/tail placeholders stay unset because normalization delivers the value to the actual history/log node, satisfying existing native dispatch guards.

Completion uses `completion_validation(path, args) -> Result<CompletionValidation, Vec<u8>>` without positional validation. Its fields are `help`, `version`, `positionals`, `changed` flag names and `no_descriptions`. Changed names include explicit false flags and are independent of their final value. The completion owner requested and consumes this seam; its command-index resolver hook and dispatch remain outside this unit.

Parent owns `main.rs`, help metadata, unit dispatch, all manifests and packaging, final switch removal and the remaining implementations. Source inspection verifies the parent integrated the API above: mapping errors reach native error reporting and valid mapped matches reach existing dispatch. The prior help ledger's operational fallback limitation is superseded by this parser source preparation; parent reconciles its current integration claims when publishing. Executable acceptance remains unrun.

## Prepared validation and limits

The parser test target now has seventeen tests: fifteen default tests on Unix, thirteen default tests on Windows, and two ignored executable matrices. Eight new default tests cover actual typed base-zero values at root/parent/leaf positions, boolean spellings/groups, repeated overrides, inherited globals, flat adapter routes, exact existing accessors, literal delimiters, raw command tails, earlier-value errors, shared diagnostics, completion changed flags, explicit unported metadata flags and arbitrary Unix bytes. These tests are prepared, not executed.

`current_go_native_operational_parser_matrix` runs 72 invocations in each output mode, for 144 fresh Go/native comparisons. It seeds two finished history records in an owned temporary fixture, runs original and native executables against the same read-only state, compares exit code/stdout/stderr exactly and rejects a nonempty native fallback log. It includes the four additional root/inherited-global/directory placement cases from the genuine characterization. Existing help/flag comparison coverage remains intact. Fixture setup errors propagate; commands wait for their children with closed stdin; the fixture root contains a boundary cronrc.

Only rustfmt, whitespace checking, Python syntax/source audits and the retained original executable run locally. No local Cargo execution, Go build, dependency installation, cache edit, coverage instrumentation, source commit, push or workflow dispatch occurs. The delivery remains below its 2 MB source/evidence allocation and creates no build artifacts. Owned Go fixture directories are removed after each characterization. The retained current oracle remains parent-owned for its other consumers.

After parent integration, the hosted runner supplies its actual source-fingerprinted Go executable and runs:

```sh
cargo test --manifest-path rust/app/Cargo.toml --locked --test help_parser
CRON_PERSON_GO_REFERENCE=/absolute/current-go cargo test --manifest-path rust/app/Cargo.toml --locked --test help_parser current_go_native_operational_parser_matrix -- --ignored --exact
CRON_PERSON_GO_REFERENCE=/absolute/current-go cargo test --manifest-path rust/app/Cargo.toml --locked --test help_parser current_go_native_help_flag_matrix -- --ignored --exact
```

The full application suite, strict Clippy, meaningful first-party coverage, actual process/history/inspection routes and six native hosts remain required parent acceptance. No runtime parity, gate pass, speedup, UI acceptance or completed rewrite is claimed. No approved behavior differences are added.
