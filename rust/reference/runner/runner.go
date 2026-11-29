// Package runnerreference exposes only data around the production runner.
package runnerreference

import (
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"time"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
	"github.com/alexgorbatchev/cron-person-cli/internal/history"
	"github.com/alexgorbatchev/cron-person-cli/internal/runner"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
)

type input struct {
	Content string            `json:"content"`
	Command string            `json:"command"`
	Mode    string            `json:"mode"`
	History string            `json:"history"`
	Stdin   string            `json:"stdin"`
	Extra   map[string]string `json:"extra"`
	Cancel  bool              `json:"cancel"`
	Max     int64             `json:"max"`
	Broken  bool              `json:"broken"`
}
type sink struct {
	buffer bytes.Buffer
	broken bool
}

// fixtureFS isolates fixture failures; it never replaces a runner dependency.
type fixtureFS struct {
	temp    func(string, string) (string, error)
	mkdir   func(string, os.FileMode) error
	write   func(string, []byte, os.FileMode) error
	remove  func(string) error
	symlink func(string, string) error
}

var localFixture = fixtureFS{os.MkdirTemp, os.Mkdir, os.WriteFile, os.Remove, os.Symlink}

type fixtureError struct {
	error
	text string
}

func (e fixtureError) Error() string { return e.text }
func (e fixtureError) Unwrap() error { return e.error }

func (s *sink) Write(p []byte) (int, error) {
	if s.broken {
		return 0, errors.New("writer failed")
	}
	return s.buffer.Write(p)
}

// Scenario executes the real Runner.Exec against invocation-owned fixtures.
func Scenario(data string) (string, error) {
	return scenario(data, localFixture)
}
func scenario(data string, fs fixtureFS) (answer string, resultErr error) {
	var in input
	if err := json.Unmarshal([]byte(data), &in); err != nil {
		return "", errors.New("invalid scenario input")
	}
	content, err := hex.DecodeString(in.Content)
	if err != nil {
		return "", errors.New("invalid scenario input")
	}
	command, err := hex.DecodeString(in.Command)
	if err != nil {
		return "", errors.New("invalid scenario input")
	}
	stdin, err := hex.DecodeString(in.Stdin)
	if err != nil {
		return "", errors.New("invalid scenario input")
	}
	root, err := fs.temp("", "runner-reference-")
	if err != nil {
		return "", err
	}
	defer func() {
		resultErr = errors.Join(resultErr, os.RemoveAll(root))
		if resultErr != nil {
			resultErr = fixtureError{resultErr, strings.ReplaceAll(resultErr.Error(), root, "$ROOT")}
		}
	}()
	dir := filepath.Join(root, "project")
	if err := fs.mkdir(dir, 0700); err != nil {
		return "", err
	}
	path := filepath.Join(dir, ".cronrc")
	if err := fs.write(path, content, 0600); err != nil {
		return "", err
	}
	state := filepath.Join(root, "allowed.json")
	// Persist the raw snapshot hash directly, including corrupt-but-approved
	// cronrc fixtures. Runner still performs every actual authorization decision.
	records := []store.Record{}
	if in.Mode != "unauthorized" && in.Mode != "missing" {
		records = append(records, store.Record{Dir: dir, Path: path, Hash: cronrc.ComputeHash(content)})
	}
	b, err := json.Marshal(records)
	if err != nil {
		return "", err
	}
	if err := fs.write(state, b, 0600); err != nil {
		return "", err
	}
	st, err := store.NewStore(state)
	if err != nil {
		return "", err
	}
	switch in.Mode {
	case "changed":
		if err := fs.write(path, append(content, '\n'), 0600); err != nil {
			return "", err
		}
	case "missing", "orphan":
		if err := fs.remove(path); err != nil {
			return "", err
		}
	case "loop":
		if err := fs.remove(path); err != nil {
			return "", err
		}
		if err := fs.symlink(".cronrc", path); err != nil {
			return "", err
		}
	case "corruptstore":
		if err := fs.write(state, []byte("{"), 0600); err != nil {
			return "", err
		}
	}
	var log *history.Log
	logRoot := filepath.Join(root, "runs")
	if in.History != "" {
		log = history.New(logRoot)
		if in.History == "broken" {
			if err := fs.write(logRoot, nil, 0600); err != nil {
				return "", err
			}
		}
	}
	var out = sink{broken: in.Broken}
	var stderr bytes.Buffer
	started := false
	startedID := ""
	var callbackErr error
	opts := runner.ExecOptions{Dir: dir, Command: string(command), Stdin: bytes.NewReader(stdin), Stdout: &out, Stderr: &stderr, History: log, Trigger: history.TriggerManual, ExtraEnv: in.Extra, MaxOutputBytes: in.Max, Grace: 100 * time.Millisecond}
	opts.OnStart = func(id string) {
		started = true
		startedID = id
		switch in.History {
		case "finish-fail":
			meta := filepath.Join(logRoot, history.TaskID(dir, string(command)), id, "meta.json")
			if callbackErr = os.Remove(meta); callbackErr == nil {
				callbackErr = os.Mkdir(meta, 0700)
			}
		case "prune-fail":
			if callbackErr = os.Rename(logRoot, logRoot+"-moved"); callbackErr == nil {
				callbackErr = os.WriteFile(logRoot, nil, 0600)
			}
		}
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	if in.Cancel {
		cancel()
	}
	runErr := runner.NewRunner(st).Exec(ctx, opts)
	if callbackErr != nil {
		return "", callbackErr
	}
	var code any
	var exit *exec.ExitError
	if errors.As(runErr, &exit) {
		code = exit.ExitCode()
	}
	normalize := func(b []byte) string {
		b = bytes.ReplaceAll(b, []byte(root), []byte("$ROOT"))
		b = bytes.ReplaceAll(b, []byte(history.TaskID(dir, string(command))), []byte("$TASK"))
		if startedID != "" {
			b = bytes.ReplaceAll(b, []byte(startedID), []byte("$RUN"))
		}
		b = regexp.MustCompile(`meta\.json\.[0-9]+\.tmp`).ReplaceAll(b, []byte("meta.json.$RANDOM.tmp"))
		return hex.EncodeToString(b)
	}
	var errorBytes []byte
	if runErr != nil {
		errorBytes = []byte(runErr.Error())
	}
	runs := []any{}
	if log != nil && in.History != "broken" && in.History != "finish-fail" && in.History != "prune-fail" {
		entries, e := log.List(history.Filter{})
		if e != nil {
			return "", e
		}
		for _, r := range entries {
			var output bytes.Buffer
			if e := log.WriteOutput(&output, r, 0); e != nil {
				return "", e
			}
			runs = append(runs, map[string]any{"status": r.Status, "exit_code": r.ExitCode, "error": normalize([]byte(r.Error)), "warnings": r.Warnings, "truncated": r.Truncated, "output": normalize(output.Bytes())})
		}
	}
	result := map[string]any{"out": normalize(out.buffer.Bytes()), "err": normalize(stderr.Bytes()), "error": normalize(errorBytes), "exit_code": code, "cancelled": errors.Is(runErr, context.Canceled), "started": started, "runs": runs}
	encoded, e := json.Marshal(result)
	if e != nil {
		return "", e
	}
	return strings.TrimSpace(string(encoded)), nil
}

var _ io.Writer = (*sink)(nil)
