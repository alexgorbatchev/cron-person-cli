The byte-oriented JSON scanner, lexical filepath rules, RFC3339 behavior and
Unix rename precheck, recursive removal algorithm and Linux file-copy boundary are derived from the Go
standard library source shipped with Go 1.26.11. The translated implementation preserves its
behavior so existing run history remains readable. Go's copyright notice and
BSD license are retained in LICENSE-GO.

The generated bridge is produced by rust-anything. Native history logic is in
history.rs, recording.rs, metadata.rs, json.rs, time.rs, paths.rs, platform.rs and
removal.rs; the optional bridge adapters are in port.rs.
