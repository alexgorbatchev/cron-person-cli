# Native release-verifier source notices

The verifier follows the repository's MIT license. The source-derived Go
portions below retain the Go Authors' BSD license in [LICENSE-GO](LICENSE-GO).
Distributions must retain both licenses and the licenses of resolved Rust
dependencies. This notice does not replace dependency-license collection from
the final lockfile.

## Go 1.26.11 standard library

Copyright The Go Authors. BSD-3-Clause; the complete upstream license is retained
without modification in `LICENSE-GO`.

Translated or adapted behavior:

- `src/buildinfo.rs`: `debug/buildinfo/buildinfo.go` executable-range lookup,
  aligned build-info search, inline/pointer metadata and
  `runtime/debug/mod.go` module/build-setting parsing. Quoted strings follow
  `strconv/quote.go`; executable layout validation uses the maintained `object`
  crate rather than a source port of Go's object parsers.
- `src/compat.rs`: `strconv/quote.go` quoting, `strings` Unicode whitespace and
  byte-string boundaries, plus `syscall/syscall_windows.go` English-first system
  error formatting. Unicode general categories come from the separately
  licensed maintained dependency.
- `src/verifier.rs`: `net/url/url.go` query/path escaping, `net/http/client.go`
  GET redirect limit, sensitive-header trust/stripping and Referer behavior,
  `net/http/transport.go` hostname conversion, and the release verifier's existing
  Go HTTP diagnostic context. HTTP transport, URI reference resolution, IDNA,
  YAML and archive parsing use maintained Rust libraries.
- `src/json_wire.rs` and `src/api_json.rs`: byte scanner, first-value framing,
  invalid UTF-8/surrogate replacement and closed response-schema projection,
  following `encoding/json/scanner.go`, `stream.go`, and `decode.go`.
  The source-derived byte adapter is necessary because serde_json rejects
  strings Go accepts and has different syntax diagnostics. Normalized string
  escape decoding still uses serde_json. Numeric spelling, duplicate members,
  saved field errors and raw timestamp bytes remain explicit.
- `src/config_yaml.rs` and `src/config_yaml/`: ordered schema projection,
  visited-map duplicate detection, scalar resolution, alias limits, merge rules
  and diagnostic adaptation corresponding to `gopkg.in/yaml.v3/decode.go` and
  `resolve.go`. Parsing uses the pinned `unsafe-libyaml-norway` event API;
  its allocations are owned and released inside the isolated parser boundary.
  `src/config_string.rs` retains raw binary scalar bytes and Go-compatible
  replacement behavior when serializing those bytes to JSON.
- `src/timestamp.rs`: Go's RFC3339 parser diagnostic/control-flow boundary,
  accepted fallback forms and local-zone suffix selection, following
  `time/format.go`, `time/format_rfc3339.go`, and `time/zoneinfo_unix.go`.
  Calendar arithmetic uses time. Local offset and raw abbreviation queries use
  the shared `go-timezone-rs` implementation, including Go's Unix fallback and
  Windows initialization rules; its Go BSD license and source attribution live
  in that crate's LICENSE and NOTICES.md. Numeric-offset parsing initializes
  Local at parse time as in `time/format_rfc3339.go`.
- `src/native.rs`: `debug/elf/file.go` and `debug/pe/file.go` header-error
  precedence before maintained `object` validation.
- `src/proxy.rs`: environment proxy selection, CGI refusal order, bypass
  matching and byte-valued credentials from the vendored
  `golang.org/x/net/http/httpproxy/proxy.go` and `net/ip.go`.
- `src/transport.rs`: source-derived SOCKS5 handshake from
  `net/http/socks_bundle.go`, plus typed request/body causes and deadlines around
  maintained Hyper, hyper-util, rustls, Tokio and flate2 implementations.
  Windows loopback initial-RTO selection and raw socket syscall context follow
  `net/fd_windows.go`, `net/fd_unix.go`, `net/fd_posix.go`,
  `net/sock_windows.go`, `net/sys_cloexec.go`, `net/sock_cloexec.go`, `net/error_posix.go`, and
  `internal/syscall/windows/version_windows.go`. HTTP
  CONNECT uses Hyper's public HTTP/1 handshake/upgrade API. Unmapped causes
  retain their actual source; this is not a claim of complete network-error parity.
- `src/gzip_diagnostic.rs`: gzip framing, DEFLATE validation/read ordering and
  corruption positions adapted from `compress/gzip/gunzip.go` and
  `compress/flate/inflate.go`. Payload decompression and CRC calculation use
  maintained flate2 APIs; the source-derived validator never reconstructs bytes.

Primary upstream sources:

- https://github.com/golang/go/blob/go1.26.11/LICENSE
- https://github.com/golang/go/blob/go1.26.11/src/debug/buildinfo/buildinfo.go
- https://github.com/golang/go/blob/go1.26.11/src/runtime/debug/mod.go
- https://github.com/golang/go/blob/go1.26.11/src/strconv/quote.go
- https://github.com/golang/go/blob/go1.26.11/src/syscall/syscall_windows.go
- https://github.com/golang/go/blob/go1.26.11/src/net/url/url.go
- https://github.com/golang/go/blob/go1.26.11/src/net/http/client.go
- https://github.com/golang/go/blob/go1.26.11/src/net/http/transport.go
- https://github.com/golang/go/blob/go1.26.11/src/encoding/json/decode.go
- https://github.com/golang/go/blob/go1.26.11/src/encoding/json/scanner.go
- https://github.com/golang/go/blob/go1.26.11/src/encoding/json/stream.go
- https://github.com/golang/go/blob/go1.26.11/src/vendor/golang.org/x/net/http/httpproxy/proxy.go
- https://github.com/golang/go/blob/go1.26.11/src/net/http/socks_bundle.go
- https://github.com/golang/go/blob/go1.26.11/src/net/fd_windows.go
- https://github.com/golang/go/blob/go1.26.11/src/net/fd_unix.go
- https://github.com/golang/go/blob/go1.26.11/src/net/fd_posix.go
- https://github.com/golang/go/blob/go1.26.11/src/net/sock_windows.go
- https://github.com/golang/go/blob/go1.26.11/src/net/sys_cloexec.go
- https://github.com/golang/go/blob/go1.26.11/src/net/sock_cloexec.go
- https://github.com/golang/go/blob/go1.26.11/src/net/error_posix.go
- https://github.com/golang/go/blob/go1.26.11/src/internal/syscall/windows/version_windows.go
- https://github.com/golang/go/blob/go1.26.11/src/net/ip.go
- https://github.com/golang/go/blob/go1.26.11/src/compress/gzip/gunzip.go
- https://github.com/golang/go/blob/go1.26.11/src/compress/flate/inflate.go
- https://github.com/golang/go/blob/go1.26.11/src/time/format.go
- https://github.com/golang/go/blob/go1.26.11/src/time/format_rfc3339.go
- https://github.com/golang/go/blob/go1.26.11/src/time/zoneinfo_unix.go
- https://github.com/golang/go/blob/go1.26.11/src/debug/elf/file.go
- https://github.com/golang/go/blob/go1.26.11/src/debug/pe/file.go

The YAML adapter follows go-yaml v3.0.1 (`decode.go` and `resolve.go`), copyright
2011–2019 Canonical Ltd., under Apache-2.0. The complete upstream license notice
is retained without modification in `LICENSE-YAML`, with the Apache license
text in `LICENSE-APACHE-2.0`.

The first-party verifier behavior is translated from
`scripts/verify-release/main.go` and `native.go`, under the repository's MIT
license. No Go adapter or Go runtime is part of the native executable.
