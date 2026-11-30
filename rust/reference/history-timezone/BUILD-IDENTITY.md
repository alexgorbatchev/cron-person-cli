---
created_on: 2026-11-30 10:30
last_modified: 2026-11-30 10:34
status: current
---

# History timezone reference build identity

The application controllers use the actual Go reference under the public
[source identity contract](go-source-identity.json). It pins Go 1.26.11 and the
nine reviewed Go source/license hashes. A toolchain upgrade requires reviewing
the translation and updating this contract together with `go.mod`. Hashing a
different installed compiler does not qualify it as the reference.

`history-build.py` requires a pre-provisioned compiler and `GOTOOLCHAIN=local`.
It fails explicitly when the PATH launcher reports another version, even when a
matching compiler exists elsewhere in a cache. It does not select or download
another compiler. All five application/native, coverage, qualification, daemon
and release build paths use this shared capture check before their Go/Rust
builds. Native release qualification also sets local mode before capture.

Capture asks `go env -json` for `GOROOT`, `GOVERSION`, `GOFLAGS`, `GOENV`,
`GOTOOLCHAIN` and `GOEXPERIMENT`. These are effective values, including persisted
Go settings. Nonempty `GOFLAGS` or `GOEXPERIMENT` fail qualification; no flags are
silently removed. This includes `-trimpath`, custom linker flags, build tags and
explicit experiment selections. Support for any such input requires a separate
audit of its effect on the reference build.

Schema 1 records `installed_goroot` separately from `compiled_goroot`. With the
supported empty flags, Go links the installed root as its default GOROOT, and
Rust receives that compiled root through its build environment. `-trimpath`
would clear Go's linked root, so it is rejected before exporting the installed
root to Rust. The optional installed `lib/time/zoneinfo.zip` hash is recorded as
SHA-256 or `null` when absent. Source identity remains mandatory either way.

Release aggregation requires this complete schema, the pinned version and all
nine source hashes, supported flags/local mode, and exactly one successful
capture command with the full argument list. Foreign GOROOT paths are validated
as absolute paths without opening them. GOROOT/GOENV paths and the optional
archive hash may differ between hosts. Old receipts lacking this evidence require
fresh native qualification.

The Linux coverage inventory separately excludes only the audited Windows
timezone implementation and its abbreviation module. Its receipt names and
hashes both omissions, states their cfg reachability, and hashes the two source
files that establish those boundaries. Changes to those audited boundaries fail
until the exclusions are reviewed again. Every other application Rust source
still requires complete compiler mappings and the existing coverage threshold.

Python mock/controller regressions validate these input and receipt boundaries.
They do not establish compilation, runtime parity, application coverage or any
native acceptance gate. The history timezone contract remains exact Go behavior.
