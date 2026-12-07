---
created_on: 2026-11-29 15:31
last_modified: 2026-11-30 13:30
status: current
---

# Release-verifier dependency selection

This source inventory explains dependency choices for reviewers and the hosted
qualification owner. Exact direct versions are pinned in `Cargo.toml`; dependency
resolution of the new transport graph, transitive-license collection and native
linking remain hosted work. The retained lockfile describes the earlier ureq
graph and must be regenerated on the host before any locked build.
The manifest's Rust 1.100 declaration follows the migration toolchain;
it is not a measured minimum supported compiler version.

| Dependency | Version | Purpose | Registry license |
| --- | --- | --- | --- |
| base64 | 0.22.1 | Test transport and raw-byte fixtures | MIT OR Apache-2.0 |
| bytes | 1.12.2 | Owned streamed HTTP body buffers | MIT |
| clap | 4.6.10 | Literal positional CLI with native `OsString` values | MIT OR Apache-2.0 |
| flate2 | 1.1.11 | Maintained DEFLATE byte reconstruction behind the gzip compatibility reader | MIT OR Apache-2.0 |
| miniz_oxide | 0.9.1 | Pin the streaming backend whose error-prefix boundaries are reviewed | MIT OR Zlib OR Apache-2.0 |
| fluent-uri | 0.4.1 | Public RFC URI/IRI reference resolver, preserving original escaped octets through an adapter | MIT |
| idna | 1.1.0 | Non-ASCII redirect hostname conversion; ASCII host spelling remains unchanged | MIT OR Apache-2.0 |
| http | 1.5.0 | Raw URI paths and non-ASCII header bytes | MIT OR Apache-2.0 |
| http-body-util | 0.1.5 | Streaming Hyper body frames | MIT |
| hyper | 1.12.0 | HTTP/1 transport preserving header octets | MIT |
| hyper-util | 0.1.21 | Client, DNS and maintained I/O/runtime adapters | MIT |
| hyper-rustls | 0.27.10 | TLS and platform certificate verification | Apache-2.0 OR ISC OR MIT |
| go-timezone-rs | local | Shared Go 1.26.11 Local/TZif/POSIX and Windows timezone behavior | BSD-3-Clause |
| object | 0.41.0 | ELF/Mach-O/PE/XCOFF and lazy reader-backed object validation | Apache-2.0 OR MIT |
| serde | 1.0.229 | Typed configuration and API models | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | Normalized JSON string decoding and test transport | MIT OR Apache-2.0 |
| unsafe-libyaml-norway | 0.2.15 | Maintained YAML event parser retaining tags, styles, anchors and diagnostics | MIT |
| sha2 | 0.10.9 | Streamed SHA-256 | MIT OR Apache-2.0 |
| tar | 0.4.46 | Sequential first exact member | MIT OR Apache-2.0 |
| tempfile | 3.27.0 | Invocation-owned download/extraction scratch | MIT OR Apache-2.0 |
| time | 0.3.55 | Calendar arithmetic and timestamp values behind the Go parser adapter | MIT OR Apache-2.0 |
| tokio | 1.54.1 | Invocation-owned blocking adapter runtime and total deadline | MIT |
| tower-service | 0.3.3 | Maintained connector/resolver service interface | MIT |
| unicode-general-category | 0.6.0 | Unicode 15.0 categories matching Go 1.26 quoting | Apache-2.0 |
| zip | 9.9.0 | Central-directory iteration retaining duplicate names/order | MIT |
| libc | 0.2.191 | Checked close on Unix | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | Checked `CloseHandle` and English-first `FormatMessageW` on Windows | MIT OR Apache-2.0 |

The original dependency versions and licenses were checked against the primary crates.io version API,
`https://crates.io/api/v1/crates/<name>/<version>`. Registry checksums and upstream
repositories are retained with the private handoff. No crates were downloaded or
built locally for this unit. The transport pins and licenses were
checked against existing cached upstream manifests and their source APIs;
no new lockfile checksums have been synthesized.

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

The gzip reader wraps `flate2::Decompress` with a bounded source-derived gzip
framing and DEFLATE validation sidecar. flate2 supplies all reconstructed bytes;
the sidecar tracks Go's actual Huffman lookup/read order and member-relative
corruption offsets. Errors retain their maintained backend or original I/O cause.
The direct dependency enables only `rust_backend` and pins miniz 0.9.1. The hosted
controller checks the actual resolved dependency features before acceptance;
enabling another backend through feature unification fails qualification.
The output slice ends at the next 32768-byte cumulative-output boundary, preserving
bytes that miniz would otherwise strand when a failing call spans two dictionary
segments. Twenty native contracts and a separate genuine-Go HTTP capture include
the reviewed 33283-byte partial-output reproducer. These remain unexecuted Rust
tests until hosted qualification. Sources:

- https://docs.rs/flate2/1.1.11/flate2/struct.Decompress.html
- https://github.com/golang/go/blob/go1.26.11/src/compress/gzip/gunzip.go
- https://github.com/golang/go/blob/go1.26.11/src/compress/flate/inflate.go

GET redirects use Hyper without an automatic redirect layer and a remaining
total deadline. The explicit
loop preserves the ten-request limit, original-host/subdomain trust and sticky
sensitive-header stripping. `IriRef::resolve_against` supplies reference
resolution. Original escaped octets are protected during resolution because the
resolver otherwise treats percent-encoded dots as navigation, unlike Go. A final
literal `..` base segment is discarded before merging a nonempty relative path,
matching Go rather than the resolver's normalization-first extension. Native
tests and actual-Go inputs cover these adaptations. The earlier transport passed
the retained redirect corpus; the replacement transport must repeat that evidence.

Primary versioned API sources:

- https://docs.rs/http/1.5.0/http/header/struct.HeaderValue.html#method.from_bytes
- https://docs.rs/hyper/1.12.0/hyper/client/conn/http1/index.html
- https://docs.rs/hyper/1.12.0/hyper/upgrade/index.html
- https://docs.rs/hyper-rustls/0.27.10/hyper_rustls/struct.HttpsConnectorBuilder.html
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
iteration; ZIP duplicate selection uses the library's public iterator API.
Concatenated gzip members use the shared compatibility reader and maintained
DEFLATE decoder. Both require executable comparison of malformed-input behavior.

The JSON byte scanner isolates Go's malformed-byte acceptance, syntax errors,
first-value framing and raw timestamp tokens; serde_json decodes normalized
string tokens. YAML parsing uses the pinned public libyaml event API, with a
small isolated unsafe boundary that owns and deletes parser/event allocations.
The source-derived yaml.v3 adapter retains node identity, scalar tags/styles,
ordered merges, duplicate checks and alias limits. Byte-valued configuration
strings preserve arbitrary decoded binary scalars. Timestamp parsing follows Go's source-derived diagnostic control flow
before time performs calendar arithmetic. Local offset and raw abbreviation
queries use the shared source-derived Go timezone implementation. Both the Go
reference and Cargo builds receive the captured, pinned reference GOROOT; every
corpus retains and validates that same build identity. The public libyaml parser/event types,
allocation lifecycle and error marks were checked against the pinned source:

- https://docs.rs/unsafe-libyaml-norway/0.2.15/unsafe_libyaml_norway/
- https://docs.rs/unsafe-libyaml-norway/latest/src/unsafe_libyaml_norway/yaml.rs.html
- https://docs.rs/unsafe-libyaml-norway/latest/src/unsafe_libyaml_norway/api.rs.html

The YAML implementation remains uncompiled. Its 94 additional frozen inputs
cover explicit tags, aliases, merges, malformed encodings and parser failures;
they do not supply expected replies or waive any comparison. The shared timezone
implementation retains Go's Windows initialization, Unix fallback order and
permissive TZif behavior. This extraction and its verifier integration still
require hosted compilation and fresh native comparisons.
Common format support alone does not establish equal accepted inputs. Fresh executable replay,
actual release archives and six-host native checks are still required.
