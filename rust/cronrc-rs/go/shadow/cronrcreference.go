// Package cronrcreference runs the Go original and the Rust port of `rust/reference/cronrc/cronrc.go` side by side. Generated
// by rust-anything: import it in place of github.com/alexgorbatchev/cron-person-cli/rust/reference/cronrc. RUST_ANYTHING_MODE=old|shadow|new.
package cronrcreference

import (
	"encoding/json"
	"log"
	"os"
	"reflect"
	"sync/atomic"

	orig "github.com/alexgorbatchev/cron-person-cli/rust/reference/cronrc"
	port "rust-anything.local/cronrc_rs"
)

var mode = func() string {
	if os.Getenv("RUST_ANYTHING_UNIT_CRONRC") == "original" {
		return "old"
	}
	if m := os.Getenv("RUST_ANYTHING_MODE"); m != "" {
		return m
	}
	return "shadow"
}()

// Calls and Mismatches count shadowed calls.
var Calls, Mismatches atomic.Int64

// convert moves a value between the original's and the wrapper's identical types.
func convert[T any](v any) T {
	var out T
	if text, err := json.Marshal(v); err == nil {
		_ = json.Unmarshal(text, &out)
	}
	return out
}

func compare(name string, expected, actual []any) {
	Calls.Add(1)
	if !reflect.DeepEqual(expected, actual) {
		if Mismatches.Add(1) <= 10 {
			log.Printf("[rust-anything] mismatch in %s: expected %v, got %v", name, expected, actual)
		}
	}
}

// Describe shadows the original `Describe`.
func Describe(schedule string) (string, error) {
	if mode == "new" {
		n0, n1 := port.Describe(schedule)
		return n0, n1
	}
	o0, o1 := orig.Describe(schedule)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("Describe", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.Describe(schedule)
			compare("Describe", []any{o0, errText(o1)}, []any{n0, errText(n1)})
		}()
	}
	return o0, o1
}

// FileCase shadows the original `FileCase`.
func FileCase(content string, kind string) (string, error) {
	if mode == "new" {
		n0, n1 := port.FileCase(content, kind)
		return n0, n1
	}
	o0, o1 := orig.FileCase(content, kind)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("FileCase", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.FileCase(content, kind)
			compare("FileCase", []any{o0, errText(o1)}, []any{n0, errText(n1)})
		}()
	}
	return o0, o1
}

// Hash shadows the original `Hash`.
func Hash(content string) (string, error) {
	if mode == "new" {
		n0, n1 := port.Hash(content)
		return n0, n1
	}
	o0, o1 := orig.Hash(content)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("Hash", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.Hash(content)
			compare("Hash", []any{o0, errText(o1)}, []any{n0, errText(n1)})
		}()
	}
	return o0, o1
}

// ParseBytes shadows the original `ParseBytes`.
func ParseBytes(content string) (string, error) {
	if mode == "new" {
		n0, n1 := port.ParseBytes(content)
		return n0, n1
	}
	o0, o1 := orig.ParseBytes(content)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("ParseBytes", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.ParseBytes(content)
			compare("ParseBytes", []any{o0, errText(o1)}, []any{n0, errText(n1)})
		}()
	}
	return o0, o1
}

func errText(err error) any {
	if err == nil {
		return nil
	}
	return err.Error()
}
