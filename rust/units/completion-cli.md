---
created_on: 2026-11-29 12:28
last_modified: 2026-11-29 13:48
status: current
---

# Native version and completion CLI

Purpose: implementation and source-only handoff for the standalone application's version and shell-completion boundary.

## Scope

Changed paths: new `rust/app/src/completion.rs`, new `rust/app/tests/completion.rs`, and this ledger. Existing metadata, parser, main dispatch, manifests, notices, licenses, controllers, corpora and gates are integrated separately.

## Execution limits

Source preparation only. No local Rust build, tests, Clippy or coverage; no Go compilation. Maximum new source/evidence allocation 3 MB within the existing aggregate 5,000,000,000-byte ceiling. No commits, pushes, dispatches, default-build cutover or runtime original invocation in the implementation. Genuine characterization may execute the retained current-source Go oracle at `.state/help-cli-4657-20261129/cron-person-current`.

## Delivered source and behavior

The three owned paths above are the complete delivery. `completion.rs` implements native root `--version`/`-v` output, the bash/zsh/fish/PowerShell script generators, and the hidden `__complete`/`__completeNoDesc` protocol. Production never invokes Go or reads recorded output. Version is supplied by the caller rather than duplicated as a build constant.

Script templates are mechanically extracted from the pinned Cobra source, including PowerShell's concatenated Go string literal. Rust expands their fixed indexed arguments and escaped percent signs. Both description modes retain the original shell code, all six shell directive constants and active-help environment/marker references. Existing Clap does not supply Cobra's exact templates or dynamic protocol; the authorized source-derived port preserves that interface without adding a runtime dependency.

Protocol behavior uses the shared command/flag catalog and shared pflag-compatible parser. It covers command discovery, inherited-before-local flag order, hidden flags being parsed but not suggested, already-changed flags, help/version presence even when false, incomplete flag values, `--`, root lookup errors, parse-error precedence, the built-in help-topic completer, built-in completion commands and cobra-help-tree's skill argument callback. The application's Go source declares no custom argument/flag completers, required-flag annotations or default directive overrides. The skill framework installs `cobra.NoFileCompletions`, which also applies when completed positional arguments or `--` precede the current token. Flag-value completion remains a separate path with directive 0. Dynamic requests return directive 0 or 4; the copied shell scripts still implement all upstream directive bits.

Description controls preserve program-specific environment precedence over `COBRA_COMPLETION_DESCRIPTIONS`; `__completeNoDesc` always strips descriptions. Errors go to stderr with Cobra's debug prefix, optional `BASH_COMP_DEBUG_FILE` is opened append/create with mode 0644 subject to umask on Unix, and debug-file failures are ignored. Every protocol response ends with its directive and stderr explanation. Ordinary protocol output failures remain ignored, while broken stdout/stderr pipes retain Go's signal behavior. Script/version writes use the shared checked output boundary. No authorization/config/history files are read or changed; the optional debug log is the sole protocol filesystem side effect.

## Integration interface and ownership

Parent adds `mod completion;` and calls `completion::dispatch(&argv[1..], VERSION)` after the shared help request and before ordinary typed dispatch. The return type is `Option<std::process::ExitCode>`: `None` means this module does not own the invocation. Help, unknown ordinary commands and positional validation remain in the existing shared front door. Existing app build/version policy, fallback/lift policy and default-build cutover are parent-owned.

Parent-owned hooks now present in source:

- `help::completion_commands(path) -> Vec<(&'static str, &'static str)>`, sorted names and actual Go Short descriptions, including help and excluding hidden hook export.
- `help::completion_flags(path) -> Vec<CompletionFlag>` with name, shorthand, kind, description, inherited and hidden fields; hidden exec flags remain parseable.
- `help::ResolvedCommand::unknown_root_index: Option<usize>` identifies the actual protocol token without confusing preceding flag values.
- `cli::completion_validation(path, args)` returns effective help/version/no-descriptions, positional arguments and changed flag names from the existing parser. No second flag parser was introduced.

No manifests, lockfiles, main/help/CLI files, controllers, licenses, corpora, gate thresholds or known-difference approvals were edited by this worker. Parent added the metadata hooks and existing application notice updates separately. The new source carries the upstream authors, Apache-2.0 attribution and prominent adaptation notice. Parent must retain Cobra's complete Apache license in app notices and list the source files below, including `args.go` and `active_help.go`.

The skill callback adaptation additionally carries cobra-help-tree's MIT attribution. Retain its complete MIT license in the existing app notice and include `skill.go` in the adapted-source inventory.

## Original surface and provenance

Reference binary SHA256: `7a453933e6c2220d46d264ff483a45566e1e250b0b01cd06e2bbb9f6c53f2bc9`. Its retained provenance identifies revision `26aab1ebe3225a92dac73fc9715388487813b6eb`. Binary checksum and every recorded existing source checksum matched before characterization. This is execution of the retained current-source oracle, not a new Go build.

First-party source:

| Source | SHA256 |
| --- | --- |
| `cmd/cron-person/root.go` | `37150eaf1924c61260904fd76621c100300f56e61c38f07e58215bddfc4a4c8c` |
| `cmd/cron-person/help.go` | `569acbb8bfa1a0e8918998af4ed20631c6d44c42f5a94fdb42fedf5bf2e995d5` |

Pinned upstream `github.com/spf13/cobra@v1.10.2`, Copyright 2013-2023 The Cobra Authors, Apache-2.0:

| Source | SHA256 |
| --- | --- |
| `command.go` | `f79613721ad04c9b438dfb30fe0ac3deca85c487658b0aa04a1ae6e4395bfd90` |
| `args.go` | `db24bf6cce3df231100f6b79387e8b4f96b994b438a05d653b0c0a869f605660` |
| `completions.go` | `7d94de34c9ebf37da817a1dec576e672c41c4bf7d1e42140f39e7ad36bee9eee` |
| `active_help.go` | `92bde33086d33e413b9ac945ddb38f7487f9ce91067453a7ce97fd62fa59cdc5` |
| `bash_completionsV2.go` | `1a90ae94435505c55c315c5e40a64ee3fbcf4aa790f741ecbeff5ee37116f149` |
| `zsh_completions.go` | `a80998389020b259308582d539cb3ae0979f83b55e8ffa68b20c46b015feae24` |
| `fish_completions.go` | `86ee8a7c124ab4034290ec156f32ac0c051038fd560bb8d3c95214bdaf2e858a` |
| `powershell_completions.go` | `6357a6d1adc9e798f21731cded574fc3e6e95240c92ee471541d61478b63351a` |
| `LICENSE.txt` | `5e3400b93bbb099e83e52bab885e7441750673c21f97988ca3f1240639b63283` |

Source references are the locally installed module above; equivalent primary sources are under `https://github.com/spf13/cobra/tree/v1.10.2`. No dependency version was changed.

Pinned upstream `github.com/alexgorbatchev/cobra-help-tree/v4@v4.0.0`, Copyright (c) 2026 Alex Gorbatchev, MIT:

| Source | SHA256 |
| --- | --- |
| `skill.go` | `277925f1a2413ca3387afa5dacdb9b4d3623cda2eac909dac99e172cba31c677` |
| `LICENSE` | `edfe7810aad9be553c7d628cf6f0480330376b5444a4447c77df9a51e6bb3875` |

`newSkillCommand` assigns `cobra.NoFileCompletions` at line 117. A production-source scan of the application and this framework found no other custom argument/flag completion callback; Cobra's built-in help and completion commands are separately covered above.

## Executed source-only checks

- `rustfmt --edition 2024 --check rust/app/src/completion.rs rust/app/tests/completion.rs` passed in 0.023 s at the measured checkpoint; formatting was rerun after final test additions.
- `git diff --no-index --check /dev/null <new-source-file>` emitted no whitespace diagnostics for either Rust file, in 0.006/0.005 s. Exit 1 identifies new content in this no-index comparison, not a claimed exit-0 check.
- A Python implementation of the same fixed placeholder expansion read the actual Rust source constants and compared them to two fresh Go executions per shell/mode. All eight source expansions matched both originals byte-for-byte. This verifies extraction/expansion, **not execution of the Rust implementation**.
- Two fresh Go passes of 498 protocol inputs were byte-identical in 2.810 s total. Both aggregate JSON SHA256 values were `4591b11b859335b2b79a699f470921650a96da51dfe1482d376986a9b8e6a543`. Inputs cover all 29 catalog paths, both protocol aliases, eight partial-token forms and additional error/value/delimiter cases. Raw characterization replies were not retained or substituted into production, and no migration recording was changed. The prepared process tests reproduce the contract against a current original and the integrated Rust binary.

Script characterization:

| Shell | Descriptions | Bytes | SHA256 |
| --- | --- | ---: | --- |
| bash | yes | 16453 | `da66623269a59ad79a9eaa2656677f62029083f074f1949fcf3d3fa04594fd16` |
| bash | no | 16459 | `103f16d88b861ba0768ccc410a3098ecdf96c65d25e8726269c49d6887865cc7` |
| zsh | yes | 7928 | `e3b6d04aea91f721898e9b1aea5f97cae1807f5da77990a6df7139a88d39eb45` |
| zsh | no | 7934 | `fcb2cd991e8600e44192ba0cb8279f1537d095e6c06f0ab1c84fe2ab2f6845a2` |
| fish | yes | 10153 | `b0be8f7d412d525d113d620ac1986a332f236568ca8d3a88b15cd246e4c7cde5` |
| fish | no | 10159 | `268acd62abdd418494aac212d01672938290e271b4ceb4d800856ec59bbb944a` |
| PowerShell | yes | 10960 | `a1dfb3ce6ba6ab44e906b7525e7b1824258529e0acb1abe54e1efb5bfce6731c` |
| PowerShell | no | 10966 | `1329c4cc897b8e54532cf6f6193175482d129d4fdcf0bd66c396a0683657677d` |

## Prepared runtime checks and acceptance limits

Nine integration tests are prepared: three native process tests and six opt-in fresh-Go comparisons. Windows has six applicable tests; macOS eight; Linux nine. They cover version/script native ownership and absent fallback, description modes, directive/error channels, debug-file creation/append/failure, complete dynamic matrices, version/help/flag precedence, environment precedence, Linux `/dev/full`, Unix raw argument bytes and Unix broken-pipe process status. Fixtures use owned `tempfile` directories and every direct child is reaped with `Command::output`; commands perform bounded metadata work, not task execution or shell launching.

After parent integration, use the hosted build's existing cache/target reservations and execute:

```sh
cargo test --manifest-path rust/app/Cargo.toml --locked --test completion
CRON_PERSON_GO_REFERENCE=/absolute/current/source-fingerprinted/cron-person cargo test --manifest-path rust/app/Cargo.toml --locked --test completion -- --ignored
cargo clippy --manifest-path rust/app/Cargo.toml --locked --all-targets -- -D warnings
```

Parent still owns actual Rust compilation, fresh Go/Rust parity, the unchanged migration gate and source-accounting check, coverage, benchmark, replay/shadow, all six native hosts and full standalone-application acceptance. No Rust executable, native parity, coverage, gate or speed claim is made here. The production file's shell text must remain included in source accounting; no helper/source exclusion or threshold change is requested.

Required CLI before/after captures, inspection and independent blind review remain parent-owned because this slice permits source preparation only. Capture version output, representative generated-shell output, root/flag/help-topic completion and protocol error/directive channels using the retained original and final integrated app. Existing historical screenshots alone do not qualify this new boundary.

## Hosted integration repair

The first assembled Linux application qualification compiled the module and passed five of six fresh-Go integration tests. The dynamic matrix stopped at `__complete skill ''`: Rust returned `:0\n`, whereas the actual original returned `:4\n`. The source-derived framework callback classification omitted the skill command. The repair includes it alongside built-in completion commands and preserves the earlier flag-value branch. The private shell enum is now `CompletionShell`, addressing the reported `enum_variant_names` Clippy diagnostic without suppressing the lint.

Prepared native regression coverage now checks 50 callback/value combinations across both request aliases and all five framework leaves: empty current arguments, preceding positional arguments, `--`, and unfinished persistent flag values. The genuine dynamic comparison adds five skill-specific positional/delimiter/persistent-value cases per alias. The complete resulting comparison matrix has 551 invocations.

Source-only verification executed the retained Go binary for all 551 matrix inputs plus the 50 callback contracts twice. All 1,202 replies were byte-identical between passes; the 50 callback stdout, stderr and exit contracts passed on each pass. Aggregate observation SHA256 was `f1d9e85535437dcba29e8ecf668b6b67bb5e83dd9a7266b41d33fc4a0cd67cad`; elapsed time was 3.457 s. Raw replies stayed in memory. These checks establish the actual original's contract, not execution or acceptance of the repaired Rust source. Rust compilation, all nine process tests, strict Clippy and coverage require the next hosted qualification.

### Delimiter and unfinished flag values

The next assembled Linux qualification passed the skill callback case and stopped later at `__complete -- --store ''`: Rust suggested root commands with directive 4; the actual original returned no candidates with directive 0. Pinned Cobra's `checkIfFlagCompletion` recognizes and removes the unfinished value flag before detecting that `--` disables flag completion. The recognized flag remains non-nil: Cobra suppresses command-name suggestions independently of whether flag completion is enabled. Positional callbacks, including help and framework no-file callbacks, can still run.

The repair requires the absence of a recognized value flag before generating command-name suggestions. It preserves existing flag parsing, error precedence, command discovery and positional callbacks. Twenty-four prepared native regressions cover root and command groups with separate/inline values and a boolean value after `--`. The genuine matrix adds eight delimiter/value forms across all 29 paths and both aliases, including unknown flags and completed values: 1,015 total invocations.

The retained current Go oracle executed that entire matrix plus 94 exact callback/delimiter contracts twice, producing 2,218 byte-identical replies in 6.326 s. Every exact exit/stdout/stderr contract passed in each pass; aggregate observation SHA256 was `84d1084e9eda5fbc4e5649489c1612c867f70698ed8c9d6de6b52952b6e980b3`. The repair was formatted and reviewed from source; no Rust executable was built or run locally. Repaired Rust parity, strict Clippy and coverage remain pending hosted qualification.

## Hidden completion request follow-up

Assembled Linux run 46311969863 passes the delimiter repair, build, formatting and strict Clippy, but fresh completion reaches `__complete __complete --`: Rust omits Go's initialized `--help` suggestion. The source-derived repair preserves that local flag even with flag parsing disabled, lists inherited config/store flags before help and resolves nested aliases before selecting descriptions. A nested `__completeNoDesc` suppresses descriptions; a nested `__complete` restores them regardless of the outer request alias.

The frozen source adds 252 exact native process contracts and expands the fresh-Go matrix to 1,867 inputs across all 31 command paths. Two actual Go passes produce 4,238 byte-identical replies in 11.921 seconds, aggregate SHA256 `5f14d0aae76e00aa6c17c064a0c4412ffbf55e989c59e75e364763991e667df6`. Scoped formatting and whitespace pass. These are original observations and source checks; the repaired Rust process contracts, matrix, strict Clippy and coverage remain pending hosted qualification. No known difference or original corpus was changed. The completed Go oracle was retired after all consumers released it, with its provenance and cleanup receipt retained.

## Cleanup and handoff

No local Cargo command, Go compilation, dependency installation, cache operation, commit, push or workflow dispatch ran. Original execution created no task fixtures or background processes; raw replies stayed in memory. New retained material is only the three owned source/ledger files, below the 3 MB reservation. Normal incrementals, shared caches, other workers' files and all existing corpora remain untouched.

Final source hashes:

| Path | Bytes | Physical lines | SHA256 |
| --- | ---: | ---: | --- |
| `rust/app/src/completion.rs` | 58809 | 1594 | `f4920de8e1f41e37710288e827af58664ed8e30f7d96e82f2c448bacca03936a` |
| `rust/app/tests/completion.rs` | 20938 | 556 | `88aab7d943d1e482d0dc5e1c1058c9d831cb6c0a22c163dbc4a2fc74f204ac4d` |

The repair's format and whitespace checks pass. Its source and evidence remain below the additional 150 KB allocation, with no dependency or cache operation. Physical lines are reported without claiming the migration tool's effective-count result. Required hosted acceptance remains outstanding; delivery of source preparation does not complete the migration unit.
