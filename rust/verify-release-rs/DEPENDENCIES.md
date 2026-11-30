---
created_on: 2026-11-29 15:31
last_modified: 2026-11-29 16:11
status: current
---

# Release-verifier dependency selection

This source inventory explains dependency choices for reviewers and the hosted
qualification owner. Exact direct versions are pinned in `Cargo.toml`; dependency
resolution, a lockfile, transitive-license collection and native linking remain
unexecuted. The manifest's Rust 1.100 declaration follows the migration toolchain;
it is not a measured minimum supported compiler version.

| Dependency | Version | Purpose | Registry license |
| --- | --- | --- | --- |
| base64 | 0.22.1 | Test transport and raw-byte fixtures | MIT OR Apache-2.0 |
| clap | 4.6.10 | Literal positional CLI with native `OsString` values | MIT OR Apache-2.0 |
| flate2 | 1.1.11 | Gzip reader, pure Rust backend, concatenated streams | MIT OR Apache-2.0 |
| fluent-uri | 0.4.1 | Public RFC URI/IRI reference resolver, preserving original escaped octets through an adapter | MIT |
| idna | 1.1.0 | Non-ASCII redirect hostname conversion; ASCII host spelling remains unchanged | MIT OR Apache-2.0 |
| object | 0.41.0 | ELF/Mach-O/PE/XCOFF and lazy reader-backed object validation | Apache-2.0 OR MIT |
| serde | 1.0.229 | Typed configuration and API models | MIT OR Apache-2.0 |
| serde_json | 1.0.154 | Streaming first-value JSON decode | MIT OR Apache-2.0 |
| serde_norway | 0.9.42 | Maintained YAML decoder and first-document iteration | MIT OR Apache-2.0 |
| sha2 | 0.10.9 | Streamed SHA-256 | MIT OR Apache-2.0 |
| tar | 0.4.46 | Sequential first exact member | MIT OR Apache-2.0 |
| tempfile | 3.27.0 | Invocation-owned download/extraction scratch | MIT OR Apache-2.0 |
| time | 0.3.55 | RFC3339 job timestamps | MIT OR Apache-2.0 |
| ureq | 3.5.2 | Blocking HTTPS, platform certificate verification, gzip and request timeout | MIT OR Apache-2.0 |
| unicode-general-category | 0.6.0 | Unicode 15.0 categories matching Go 1.26 quoting | Apache-2.0 |
| zip | 9.9.0 | Central-directory iteration retaining duplicate names/order | MIT |
| libc | 0.2.191 | Checked close on Unix | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | Checked `CloseHandle` and English-first `FormatMessageW` on Windows | MIT OR Apache-2.0 |

Each version and license is checked against the primary crates.io version API,
`https://crates.io/api/v1/crates/<name>/<version>`. Registry checksums and upstream
repositories are retained with the private handoff. No crates were downloaded or
built locally for this unit.

## Compatibility-sensitive APIs

ZIP's indexed `ZipArchive` cannot retain duplicate filenames. The pinned public
`zip::unstable::read::ZipIterable` API returns every central-directory entry in
order. The implementation reads all entry metadata before opening the first
exact raw-name match, preserving Go's first-entry selection and complete
central-directory validation. The upstream API is explicitly unstable, so the
exact version pin is required; changing it requires rerunning duplicate-entry
and malformed-directory comparisons.

Primary versioned API sources:

- https://github.com/zip-rs/zip2/blob/v9.9.0/src/read/zip_iterable.rs
- https://github.com/zip-rs/zip2/blob/v9.9.0/src/read/zipfile.rs
- https://github.com/zip-rs/zip2/blob/v9.9.0/src/unstable.rs

Unicode general category 0.6.0 declares Unicode 15.0.0. The newer 1.1.0 tables
describe Unicode 16 and would print newly assigned characters that Go 1.26
escapes. A native test pins both the table version and a distinguishing character.
Source: https://github.com/yeslogic/unicode-general-category/blob/0.6.0/src/lib.rs.

The gzip reader is `MultiGzDecoder`, preserving Go's default multistream behavior.
Source: https://docs.rs/flate2/1.1.11/flate2/read/struct.MultiGzDecoder.html.

GET redirects use ureq's public per-request `max_redirects(0)` and remaining
global timeout, rather than either automatic authorization policy. The explicit
loop preserves the ten-request limit, original-host/subdomain trust and sticky
sensitive-header stripping. `IriRef::resolve_against` supplies reference
resolution. Original escaped octets are protected during resolution because the
resolver otherwise treats percent-encoded dots as navigation, unlike Go. A final
literal `..` base segment is discarded before merging a nonempty relative path,
matching Go rather than the resolver's normalization-first extension. Native
tests and appended actual-Go inputs cover these adaptations; none has run yet.

Primary versioned API sources:

- https://docs.rs/ureq/3.5.2/ureq/config/struct.ConfigBuilder.html#method.max_redirects
- https://docs.rs/fluent-uri/0.4.1/fluent_uri/struct.IriRef.html#method.resolve_against
- https://docs.rs/idna/1.1.0/idna/fn.domain_to_ascii.html

The new exact versions and licenses were checked against their existing cached
crate manifests and versioned public API sources. No dependency was fetched.
Uncommon URL/IDNA decoding and malformed redirect diagnostics still require
genuine executable qualification; selecting a maintained resolver grants no
behavior exception.

`object::read::ReadCache` implements lazy range access for legacy Go executable
metadata. Legacy Go inputs retain the original unlimited file-size contract;
only native fallback has the 256 MiB bound. Source:
https://docs.rs/object/0.41.0/object/read/struct.ReadCache.html.

## Unresolved decoder boundary

The maintained YAML, JSON, timestamp, object and archive libraries have their own
schema/error behavior. They have not been approved as verifier compatibility
exceptions. Exact malformed-input diagnostics and schema/phase differences remain
unaccepted. Valid multiple-document YAML is handled through first-document
iteration; valid ZIP duplicates and concatenated gzip are preserved through the
libraries' public APIs rather than changing accepted input behavior.

No source-derived YAML/object/JSON/time decoder port is included. Common format
support alone does not establish equal accepted inputs. Fresh executable replay,
actual release archives and six-host native checks are still required.
