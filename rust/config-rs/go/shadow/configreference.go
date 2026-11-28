// Package configreference runs the Go original and the Rust port of `rust/reference/config/config.go` side by side. Generated
// by rust-anything: import it in place of github.com/alexgorbatchev/cron-person-cli/rust/reference/config. RUST_ANYTHING_MODE=old|shadow|new.
package configreference

import (
	"encoding/json"
	"log"
	"os"
	"reflect"
	"sync/atomic"

	orig "github.com/alexgorbatchev/cron-person-cli/rust/reference/config"
	port "rust-anything.local/config_rs"
)

var mode = func() string {
	if os.Getenv("RUST_ANYTHING_UNIT_CONFIG") == "original" {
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

// Defaults shadows the original `Defaults`.
func Defaults() string {
	if mode == "new" {
		n0 := port.Defaults()
		return n0
	}
	o0 := orig.Defaults()
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("Defaults", []any{"no panic"}, []any{r})
				}
			}()
			n0 := port.Defaults()
			compare("Defaults", []any{o0}, []any{n0})
		}()
	}
	return o0
}

// LoadCase shadows the original `LoadCase`.
func LoadCase(data string, kind string) (string, error) {
	if mode == "new" {
		n0, n1 := port.LoadCase(data, kind)
		return n0, n1
	}
	o0, o1 := orig.LoadCase(data, kind)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("LoadCase", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.LoadCase(data, kind)
			compare("LoadCase", []any{o0, errText(o1)}, []any{n0, errText(n1)})
		}()
	}
	return o0, o1
}

// DefaultPathCase shadows the original `DefaultPathCase`.
func DefaultPathCase(xdg string, home string, present bool) (string, error) {
	if mode == "new" {
		n0, n1 := port.DefaultPathCase(xdg, home, present)
		return n0, n1
	}
	o0, o1 := orig.DefaultPathCase(xdg, home, present)
	if mode != "old" {
		func() {
			defer func() {
				if r := recover(); r != nil {
					compare("DefaultPathCase", []any{"no panic"}, []any{r})
				}
			}()
			n0, n1 := port.DefaultPathCase(xdg, home, present)
			compare("DefaultPathCase", []any{o0, errText(o1)}, []any{n0, errText(n1)})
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
