package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/alexgorbatchev/cron-person-cli/internal/history"
)

func query(t *testing.T, args ...string) json.RawMessage {
	t.Helper()
	var out bytes.Buffer
	run(args, strings.NewReader(""), &out)
	var result json.RawMessage
	if err := json.Unmarshal(out.Bytes(), &result); err != nil {
		t.Fatalf("protocol output %q: %v", out.String(), err)
	}
	return result
}

func decode[T any](t *testing.T, data json.RawMessage) T {
	t.Helper()
	var value T
	if err := json.Unmarshal(data, &value); err != nil {
		t.Fatalf("decode %s: %v", data, err)
	}
	return value
}

func assertError(t *testing.T, data json.RawMessage, message string, missing bool) {
	t.Helper()
	v := decode[struct {
		Error   string `json:"error"`
		Encoded string `json:"error_b64"`
		Missing bool   `json:"not_found"`
	}](t, data)
	if !strings.Contains(v.Error, message) || v.Encoded != base64.StdEncoding.EncodeToString([]byte(v.Error)) || v.Missing != missing {
		t.Fatalf("error response: %s", data)
	}
}

func recording(t *testing.T, root string) *history.Recording {
	t.Helper()
	r, err := history.New(root).Start(history.StartOptions{Dir: "/srv/a", Command: "one", Trigger: history.TriggerCron})
	if err != nil {
		t.Fatal(err)
	}
	// Cleanup is registered before any assertion or filesystem fault.
	t.Cleanup(func() {
		if err := r.Finish(nil); err != nil {
			t.Errorf("recording cleanup: %v", err)
		}
	})
	return r
}

func TestHolderOutcomes(t *testing.T) {
	for _, tc := range []struct {
		name, command string
		status        history.Status
		exit          *int
		message       string
	}{
		{"success", `{"Op":"finish"}`, history.StatusSucceeded, new(0), ""},
		{"failed", `{"Op":"finish","Code":7}`, history.StatusFailed, new(7), "exit status 7"},
		{"signal", `{"Op":"signal"}`, history.StatusFailed, nil, "signal: killed"},
		{"spawn", `{"Op":"spawn","Message":"shell missing"}`, history.StatusFailed, nil, "shell missing"},
		{"reject", `{"Op":"reject","Message":"unauthorized"}`, history.StatusBlocked, nil, "unauthorized"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			input := "{\"Op\":\"out\",\"Data\":\"" + base64.StdEncoding.EncodeToString([]byte("first")) + "\"}\n" +
				"{\"Op\":\"err\",\"Data\":\"" + base64.StdEncoding.EncodeToString([]byte("warning\n")) + "\"}\n" +
				"{\"Op\":\"out\",\"Data\":\"" + base64.StdEncoding.EncodeToString([]byte(" done\n\xff\x00\xe2\x82\nlast")) + "\"}\n" +
				"{\"Op\":\"warn\",\"Message\":\"native warning\"}\n" + tc.command + "\n"
			var out bytes.Buffer
			run([]string{"hold", root, `{"Dir":"/srv/a","Command":"one","Trigger":"manual"}`}, strings.NewReader(input), &out)
			d := json.NewDecoder(&out)
			var first struct {
				ID string `json:"id"`
			}
			if err := d.Decode(&first); err != nil || first.ID == "" {
				t.Fatalf("start response: %+v %v", first, err)
			}
			for _, want := range []any{float64(5), float64(8), float64(15), true, true} {
				var got any
				if err := d.Decode(&got); err != nil || got != want {
					t.Fatalf("ack = %v, %v; want %v", got, err, want)
				}
			}
			if _, err := d.Token(); !errors.Is(err, io.EOF) {
				t.Fatalf("extra response: %v", err)
			}
			got := decode[history.Run](t, query(t, "get", root, first.ID))
			if got.Status != tc.status || got.Error != tc.message || got.Trigger != history.TriggerManual || len(got.Warnings) != 1 || got.Warnings[0] != "native warning" || got.FinishedAt.IsZero() {
				t.Fatalf("finished record: %+v", got)
			}
			if (got.ExitCode == nil) != (tc.exit == nil) || got.ExitCode != nil && *got.ExitCode != *tc.exit {
				t.Fatalf("exit code: %v, want %v", got.ExitCode, tc.exit)
			}
			path := filepath.Join(root, got.TaskID, got.ID)
			data, err := os.ReadFile(filepath.Join(path, "output.log"))
			if err != nil || string(data) != "[err] warning\n[out] first done\n[out] \xff\x00\xe2\x82\n[out] last\n" {
				t.Fatalf("persisted raw output: %q, %v", data, err)
			}
			for _, op := range []string{"tail", "follow"} {
				v := decode[struct {
					Output string      `json:"output"`
					Run    history.Run `json:"run"`
				}](t, query(t, op, root, got.ID, "1"))
				if v.Output != base64.StdEncoding.EncodeToString([]byte("[out] last\n")) || v.Run.Status != tc.status {
					t.Fatalf("%s: %+v", op, v)
				}
			}
			for _, filter := range []string{"", `{"Dir":"/srv/a","Limit":1}`} {
				args := []string{"list", root}
				if filter != "" {
					args = append(args, filter)
				}
				if rows := decode[[]history.Run](t, query(t, args...)); len(rows) != 1 || rows[0].ID != got.ID {
					t.Fatalf("list response: %+v", rows)
				}
			}
			for _, tail := range []string{"0", "1"} {
				for _, mode := range []string{"zero", "short", "error"} {
					if mode == "error" {
						assertError(t, query(t, "writer", root, got.ID, tail, mode), "writer failed", false)
					} else if tail == "0" {
						assertError(t, query(t, "writer", root, got.ID, tail, mode), "short write", false)
					} else if !decode[bool](t, query(t, "writer", root, got.ID, tail, mode)) {
						t.Fatal("short writer acknowledgement")
					}
				}
			}
			if !decode[bool](t, query(t, "prune", root, "1", "1", "9999-01-01T00:00:00Z")) {
				t.Fatal("prune acknowledgement")
			}
		})
	}
}

func TestReadAndStartFailures(t *testing.T) {
	root := t.TempDir()
	for _, op := range []string{"get", "writer", "tail", "follow"} {
		assertError(t, query(t, op, root, "../unsafe", "0", "zero"), "run not found", true)
	}
	for _, path := range []string{"", filepath.Join(root, "missing"), "bad\x00root", filepath.Join(root, "\xff")} {
		result := query(t, "root64", base64.StdEncoding.EncodeToString([]byte(path)))
		if strings.ContainsRune(path, '\x00') {
			assertError(t, result, "invalid argument", false)
		} else if rows := decode[[]history.Run](t, result); len(rows) != 0 {
			t.Fatalf("missing root: %s", result)
		}
	}
	file := filepath.Join(root, "file")
	if err := os.WriteFile(file, []byte("x"), 0o600); err != nil {
		t.Fatal(err)
	}
	assertError(t, query(t, "hold", filepath.Join(file, "nested")), "not a directory", false)
	assertError(t, query(t, "list", file), "not a directory", false)
}

func TestFollowCancellationAndOutputFault(t *testing.T) {
	root := t.TempDir()
	r := recording(t, root)
	assertError(t, query(t, "follow", root, r.ID(), "0", "2"), "context deadline exceeded", false)
	run := decode[history.Run](t, query(t, "get", root, r.ID()))
	if run.Status != history.StatusRunning {
		t.Fatalf("live lock: %+v", run)
	}
	path := filepath.Join(root, run.TaskID, r.ID(), "output.log")
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	assertError(t, query(t, "tail", root, r.ID(), "0"), "opening run output", false)
}

func TestPruneRemovesOlderFinishedRun(t *testing.T) {
	root := t.TempDir()
	var ids []string
	for range 2 {
		rec, err := history.New(root).Start(history.StartOptions{Dir: "/srv/a", Command: "one"})
		if err != nil {
			t.Fatal(err)
		}
		if err := rec.Finish(nil); err != nil {
			t.Fatal(err)
		}
		ids = append(ids, rec.ID())
	}
	if rows := decode[[]history.Run](t, query(t, "list", root)); len(rows) != len(ids) {
		t.Fatalf("before prune: %+v", rows)
	}
	if !decode[bool](t, query(t, "prune", root, "1", "1", "9999-01-01T00:00:00Z")) {
		t.Fatal("prune acknowledgement")
	}
	rows := decode[[]history.Run](t, query(t, "list", root))
	if len(rows) != 1 || rows[0].ID != ids[1] {
		t.Fatalf("prune must retain newest run: %+v", rows)
	}
	assertError(t, query(t, "get", root, ids[0]), "run not found", true)
	path := filepath.Join(root, rows[0].TaskID, ids[0])
	if _, err := os.Stat(path); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("old run directory remains: %v", err)
	}
}

func TestInvalidArguments(t *testing.T) {
	root := t.TempDir()
	r := recording(t, root)
	for _, args := range [][]string{
		{}, {"unknown", root}, {"root64", "!"}, {"list", root, "{"},
		{"prune", root, "x", "0", "2020-01-01T00:00:00Z"},
		{"prune", root, "0", "x", "2020-01-01T00:00:00Z"},
		{"prune", root, "0", "0", "bad"},
		{"writer", root, r.ID(), "x", "zero"},
		{"tail", root, r.ID(), "x"},
		{"follow", root, r.ID(), "0", "x"},
		{"hold", root, "{"},
	} {
		t.Run(strings.Join(args, ":"), func(t *testing.T) {
			defer func() {
				if recover() == nil {
					t.Fatal("invalid protocol arguments accepted")
				}
			}()
			query(t, args...)
		})
	}
}

func TestEmitAndWriterContracts(t *testing.T) {
	for _, tc := range []struct {
		mode string
		n    int
		err  bool
	}{{"zero", 0, false}, {"short", 2, false}, {"error", 0, true}} {
		n, err := (shortWriter{mode: tc.mode}).Write([]byte("data"))
		if n != tc.n || (err != nil) != tc.err {
			t.Fatalf("%s = %d, %v", tc.mode, n, err)
		}
	}
	t.Run("unknown writer", func(t *testing.T) {
		defer func() {
			if recover() == nil {
				t.Fatal("unknown writer accepted")
			}
		}()
		_, err := (shortWriter{mode: "unknown"}).Write([]byte("x"))
		if err != nil {
			t.Fatal(err)
		}
	})
	t.Run("closed protocol pipe", func(t *testing.T) {
		f, err := os.CreateTemp(t.TempDir(), "output")
		if err != nil {
			t.Fatal(err)
		}
		if err := f.Close(); err != nil {
			t.Fatal(err)
		}
		defer func() {
			if recover() == nil {
				t.Fatal("closed protocol output accepted")
			}
		}()
		emit(f, true, nil)
	})
}
