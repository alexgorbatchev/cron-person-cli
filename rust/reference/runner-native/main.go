// Native probe calls the actual production runner, without a decision shim.
package main

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"github.com/alexgorbatchev/cron-person-cli/internal/history"
	"github.com/alexgorbatchev/cron-person-cli/internal/runner"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
	"os"
	"path/filepath"
	"time"
)

func run(root, command string, grace time.Duration) error {
	st, err := store.NewStore(filepath.Join(root, "allowed.json"))
	if err != nil {
		return err
	}
	log := history.New(filepath.Join(root, "runs"))
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	stop := make(chan struct{})
	defer close(stop)
	go func() {
		tick := time.NewTicker(time.Millisecond * 5)
		defer tick.Stop()
		for {
			select {
			case <-stop:
				return
			case <-tick.C:
				if _, err := os.Stat(filepath.Join(root, "cancel")); err == nil {
					cancel()
					return
				}
			}
		}
	}()
	var out, stderr bytes.Buffer
	var runID string
	err = runner.NewRunner(st).Exec(ctx, runner.ExecOptions{Dir: root, Command: command, Stdout: &out, Stderr: &stderr, Stdin: bytes.NewReader(nil), History: log, Grace: grace, OnStart: func(id string) { runID = id }})
	result := map[string]any{"out": hex.EncodeToString(out.Bytes()), "err": hex.EncodeToString(stderr.Bytes()), "error": "", "id": runID}
	if err != nil {
		result["error"] = err.Error()
	}
	return json.NewEncoder(os.Stdout).Encode(result)
}
func main() {
	if err := entry(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
func entry(args []string) error {
	if len(args) != 3 {
		return fmt.Errorf("expected directory, command and grace duration")
	}
	grace, err := time.ParseDuration(args[2])
	if err == nil {
		err = run(args[0], args[1], grace)
	}
	return err
}
