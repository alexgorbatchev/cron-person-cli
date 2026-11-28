// The native helper exposes production store operations to separate processes.
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"strings"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
	"github.com/alexgorbatchev/cron-person-cli/internal/filelock"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
)

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
func run() error {
	if len(os.Args) < 3 {
		return fmt.Errorf("mode and path required")
	}
	if os.Args[1] == "hold" {
		release, err := filelock.LockPath(os.Args[2] + ".lock")
		if err != nil {
			return err
		}
		defer release()
		fmt.Println("ready")
		scanner := bufio.NewScanner(os.Stdin)
		scanner.Scan()
		return scanner.Err()
	}
	st, err := store.NewStore(os.Args[2])
	if err != nil {
		return err
	}
	fmt.Println("ready")
	scanner := bufio.NewScanner(os.Stdin)
	for scanner.Scan() {
		op, arg, _ := strings.Cut(scanner.Text(), " ")
		var value any
		var err error
		switch op {
		case "deny":
			err = st.Deny(arg)
		case "list":
			value, err = st.List()
		case "get":
			value, _, err = st.Get(arg)
		case "status":
			var status store.DirStatus
			var rec *store.Record
			status, rec, err = st.Status(arg)
			value = []any{status, rec}
		case "inspect":
			var status store.DirStatus
			var rec *store.Record
			var snapshot []byte
			status, rec, snapshot, err = st.Inspect(arg)
			value = map[string]any{"status": status, "record": rec, "hex": hex.EncodeToString(snapshot), "hash": cronrc.ComputeHash(snapshot)}
		case "loop":
			return repeatDeny(st, arg, 0)
		case "quit":
			return nil
		default:
			return fmt.Errorf("unknown command")
		}
		var problem any
		if err != nil {
			problem = err.Error()
		}
		if err := json.NewEncoder(os.Stdout).Encode(map[string]any{"value": value, "error": problem}); err != nil {
			return err
		}
	}
	return scanner.Err()
}

// A zero count runs until the native harness kills the writer. Finite runs let
// the helper's own tests verify repeated real transactions without killing them.
func repeatDeny(st *store.Store, dir string, count int) error {
	if err := st.Deny(dir); err != nil {
		return err
	}
	fmt.Println("committed")
	for attempt := 1; count == 0 || attempt < count; attempt++ {
		if err := st.Deny(dir); err != nil {
			return err
		}
	}
	return nil
}
