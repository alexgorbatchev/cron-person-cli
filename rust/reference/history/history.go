// Package historyreference exposes data-only adapters to production history.
package historyreference

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"time"

	"github.com/alexgorbatchev/cron-person-cli/internal/history"
)

// TaskIDBytes hashes original bytes through the actual production API.
func TaskIDBytes(dir, command string) (string, error) {
	d, e := base64.StdEncoding.DecodeString(dir)
	if e != nil {
		return "", errors.New("invalid dir base64")
	}
	c, e := base64.StdEncoding.DecodeString(command)
	if e != nil {
		return "", errors.New("invalid command base64")
	}
	return history.TaskID(string(d), string(c)), nil
}

// StoreDirBytes retains non-UTF-8 path bytes across the bridge.
func StoreDirBytes(path string) (string, error) {
	b, err := base64.StdEncoding.DecodeString(path)
	if err != nil {
		return "", errors.New("invalid path base64")
	}
	return base64.StdEncoding.EncodeToString([]byte(history.DirForStore(string(b)))), nil
}

// DecodeRun exercises the production type's actual persisted JSON contract.
func DecodeRun(data string) (string, error) {
	b, err := base64.StdEncoding.DecodeString(data)
	if err != nil {
		return "", errors.New("invalid data base64")
	}
	var run history.Run
	if err := json.Unmarshal(b, &run); err != nil {
		return "", err
	}
	out, err := json.MarshalIndent(run, "", "  ")
	if err != nil {
		return "", err
	}
	return string(out), nil
}

// Scenario creates, captures, finalizes and reads a real production recording.
// Only random IDs and observed wall-clock timestamps are normalized.
func Scenario(name string) (string, error) {
	switch name {
	case "success", "failed", "signal", "spawn", "reject", "truncated", "interleave", "partial", "bytes":
	default:
		return "", errors.New("unknown scenario")
	}
	root, err := os.MkdirTemp("", "rust-history-reference-")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(root)
	log := history.New(root)
	opts := history.StartOptions{Dir: "/srv/a<&>", Command: "printf x\x00y", Trigger: history.TriggerManual, Warnings: []string{"initial"}}
	if name == "truncated" {
		opts.MaxOutputBytes = 30
	}
	if name == "bytes" {
		opts.Dir = string([]byte{'/', 0xff, 0xe2, 0x82})
		opts.Command = string([]byte{0, 0xfe})
	}
	rec, err := log.Start(opts)
	if err != nil {
		return "", err
	}
	initial, err := snapshotScenario(root, log, rec.ID())
	if err != nil {
		return "", err
	}
	if name == "interleave" {
		_, err = rec.Stdout().Write([]byte("first"))
		if err != nil {
			return "", err
		}
		_, err = rec.Stderr().Write([]byte("warning\n" + strings.Repeat("e", 65546) + "\n"))
		if err != nil {
			return "", err
		}
		_, err = rec.Stdout().Write([]byte(" done\nlast"))
		if err != nil {
			return "", err
		}
	} else if name == "partial" {
		_, err = rec.Stdout().Write(bytes.Repeat([]byte{'q'}, 65536))
		if err != nil {
			return "", err
		}
		_, err = rec.Stderr().Write([]byte("pending"))
		if err != nil {
			return "", err
		}
	} else if name == "bytes" {
		_, err = rec.Stdout().Write([]byte{0xff, 0, 0xe2, 0x82, '\n', '\n'})
		if err != nil {
			return "", err
		}
	} else {
		for _, line := range []string{"first\n", "second\n", "third\n", "fourth\n"} {
			if _, err = rec.Stdout().Write([]byte(line)); err != nil {
				return "", err
			}
		}
	}
	rec.Warn("later\u2028warning")
	// Windows can otherwise finalize within the same 15.6 ms wall-clock tick.
	if runtime.GOOS == "windows" {
		time.Sleep(20 * time.Millisecond)
	}
	var outcome error
	switch name {
	case "failed":
		outcome = exec.Command("/bin/sh", "-c", "exit 7").Run()
	case "signal":
		outcome = exec.Command("/bin/sh", "-c", "kill -KILL $$").Run()
	case "spawn":
		outcome = errors.New("shell missing")
	case "reject":
		err = rec.Reject(errors.New("unauthorized"))
	}
	if name != "reject" {
		err = rec.Finish(outcome)
	}
	if err != nil {
		return "", err
	}
	return observeScenario(log, initial)
}

// scenarioSnapshot keeps the persisted inputs separate from final observations,
// so filesystem faults can be checked against real records at either phase.
type scenarioSnapshot struct {
	run        history.Run
	runDir     string
	meta, task []byte
}

func snapshotScenario(root string, log *history.Log, id string) (scenarioSnapshot, error) {
	run, err := log.Get(id)
	if err != nil {
		return scenarioSnapshot{}, err
	}
	dir := filepath.Join(root, run.TaskID, id)
	meta, err := os.ReadFile(filepath.Join(dir, "meta.json"))
	if err != nil {
		return scenarioSnapshot{}, err
	}
	task, err := os.ReadFile(filepath.Join(root, run.TaskID, "task.json"))
	if err != nil {
		return scenarioSnapshot{}, err
	}
	return scenarioSnapshot{run: run, runDir: dir, meta: meta, task: task}, nil
}

func observeScenario(log *history.Log, initial scenarioSnapshot) (string, error) {
	id := initial.run.ID
	run, err := log.Get(id)
	if err != nil {
		return "", err
	}
	final, err := os.ReadFile(filepath.Join(initial.runDir, "meta.json"))
	if err != nil {
		return "", err
	}
	output, err := os.ReadFile(filepath.Join(initial.runDir, "output.log"))
	if err != nil {
		return "", err
	}
	var tail bytes.Buffer
	if err := log.WriteOutput(&tail, run, 2); err != nil {
		return "", err
	}
	runs, err := log.List(history.Filter{Dir: run.Dir, Limit: 1})
	if err != nil {
		return "", err
	}
	normalize := func(b []byte) string {
		s := strings.ReplaceAll(string(b), id, "RUN")
		s = strings.ReplaceAll(s, run.StartedAt.Format("2006-01-02T15:04:05.999999999Z07:00"), "START")
		if !run.FinishedAt.IsZero() {
			s = strings.ReplaceAll(s, run.FinishedAt.Format("2006-01-02T15:04:05.999999999Z07:00"), "FINISH")
		}
		return s
	}
	idOK := regexp.MustCompile(`^\d{8}T\d{6}\.\d{6}Z-[0-9a-f]{8}$`).MatchString(id)
	result := map[string]any{"initial": normalize(initial.meta), "final": normalize(final), "task": string(initial.task), "output": base64.StdEncoding.EncodeToString(output), "tail": base64.StdEncoding.EncodeToString(tail.Bytes()), "running": string(initial.run.Status), "id_valid": idOK, "duration_positive": run.Duration() > 0, "listed": len(runs)}
	b, err := json.Marshal(result)
	return string(b), err
}

// DurationRun calls Run.Duration on decoded production metadata.
func DurationRun(data string) (string, error) {
	b, err := base64.StdEncoding.DecodeString(data)
	if err != nil {
		return "", errors.New("invalid data base64")
	}
	var run history.Run
	if err = json.Unmarshal(b, &run); err != nil {
		return "", err
	}
	return fmt.Sprint(int64(run.Duration())), nil
}
