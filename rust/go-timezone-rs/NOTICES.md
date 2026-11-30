# Go timezone compatibility sources

This crate extracts the accepted history timezone implementation from cron-person.
It translates only UTC-instant lookup, permissive TZif/POSIX decoding and platform
Local loading from Go 1.26.11. No timezone database is embedded.

Upstream: https://github.com/golang/go/tree/go1.26.11/src/time
Files: zoneinfo.go, zoneinfo_read.go, zoneinfo_unix.go, zoneinfo_windows.go,
zoneinfo_abbrs_windows.go. Registry resolution also translates key.go and value.go
from https://github.com/golang/go/tree/go1.26.11/src/internal/syscall/windows/registry.
History's presentation wrapper retains its separately attributed format.go translation.
The complete upstream BSD license is retained in LICENSE. Source hashes and the
reviewed Go version are pinned in rust/reference/history-timezone/go-source-identity.json.

Changes: Rust storage and checked byte/count arithmetic, reference-counted raw labels,
narrow public offset/designation queries, and Rust/Win32 resource ownership. The
decoder, source selection, POSIX rules and Windows current-rule semantics preserve
the accepted Go behavior. No scheduler or reverse civil-time conversion is exposed.

Unix compilation captures the Go reference's linked GOROOT without invoking Go.
Qualification must first audit the pinned compiler, source bytes and effective flags.
Nonempty runtime GOROOT overrides the captured root; empty/unset uses the linked root.
Windows Local ignores TZ and GOROOT and uses the current OS rules.
