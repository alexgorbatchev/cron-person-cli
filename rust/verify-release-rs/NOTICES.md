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
  YAML, JSON, timestamp and archive decoding use maintained Rust libraries.

Primary upstream sources:

- https://github.com/golang/go/blob/go1.26.11/LICENSE
- https://github.com/golang/go/blob/go1.26.11/src/debug/buildinfo/buildinfo.go
- https://github.com/golang/go/blob/go1.26.11/src/runtime/debug/mod.go
- https://github.com/golang/go/blob/go1.26.11/src/strconv/quote.go
- https://github.com/golang/go/blob/go1.26.11/src/syscall/syscall_windows.go
- https://github.com/golang/go/blob/go1.26.11/src/net/url/url.go
- https://github.com/golang/go/blob/go1.26.11/src/net/http/client.go
- https://github.com/golang/go/blob/go1.26.11/src/net/http/transport.go

The first-party verifier behavior is translated from
`scripts/verify-release/main.go` and `native.go`, under the repository's MIT
license. No Go adapter or Go runtime is part of the native executable.
