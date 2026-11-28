//go:build unix

package main

import (
	"bufio"
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
	"time"

	"github.com/alexgorbatchev/cron-person-cli/internal/filelock"
	"github.com/alexgorbatchev/cron-person-cli/internal/history"
)

func TestMain(m *testing.M) {
	if os.Getenv("HISTORY_REFERENCE_HELPER") == "1" {
		os.Args = append(os.Args[:1], os.Args[2:]...)
		main()
		return
	}
	os.Exit(m.Run())
}

type holder struct {
	cmd    *exec.Cmd
	in     io.WriteCloser
	out    *os.File
	reader *bufio.Reader
	done   chan error
	stderr bytes.Buffer
}

func startHolder(t *testing.T, root string) *holder {
	t.Helper()
	h := &holder{done: make(chan error, 1)}
	h.cmd = exec.Command(os.Args[0], "--", "hold", root)
	h.cmd.Env = append(os.Environ(), "HISTORY_REFERENCE_HELPER=1")
	h.cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	h.cmd.Stderr = &h.stderr
	var err error
	h.in, err = h.cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := h.in.Close(); err != nil && !errors.Is(err, os.ErrClosed) {
			t.Error(err)
		}
	})
	out, err := h.cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	h.out = out.(*os.File)
	h.reader = bufio.NewReader(h.out)
	t.Cleanup(func() {
		if err := h.out.Close(); err != nil && !errors.Is(err, os.ErrClosed) {
			t.Error(err)
		}
	})
	if err := h.cmd.Start(); err != nil {
		t.Fatal(err)
	}
	go func() { h.done <- h.cmd.Wait() }()
	t.Cleanup(func() {
		// The helper and all descendants share this owned group. Stop them before
		// the test's temporary history directory is removed, even after Fatal.
		if err := syscall.Kill(-h.cmd.Process.Pid, syscall.SIGTERM); err != nil && !errors.Is(err, syscall.ESRCH) {
			t.Error(err)
		}
		select {
		case <-h.done:
		case <-time.After(2 * time.Second):
			if err := syscall.Kill(-h.cmd.Process.Pid, syscall.SIGKILL); err != nil && !errors.Is(err, syscall.ESRCH) {
				t.Error(err)
			}
			select {
			case <-h.done:
			case <-time.After(3 * time.Second):
				t.Error("helper did not exit after SIGKILL")
			}
		}
	})
	return h
}

func (h *holder) response(t *testing.T) json.RawMessage {
	t.Helper()
	if err := h.out.SetReadDeadline(time.Now().Add(5 * time.Second)); err != nil {
		t.Fatal(err)
	}
	line, err := h.reader.ReadBytes('\n')
	if err != nil {
		t.Fatalf("helper response: %v", err)
	}
	return json.RawMessage(line)
}

func (h *holder) send(t *testing.T, command string) {
	t.Helper()
	if _, err := fmt.Fprintln(h.in, command); err != nil {
		t.Fatal(err)
	}
}

func (h *holder) wait(t *testing.T, wantFailure bool) {
	t.Helper()
	select {
	case err := <-h.done:
		// Retain the receipt for the cleanup path, which always joins Wait.
		h.done <- err
		if (err != nil) != wantFailure {
			t.Fatalf("helper exit: %v; stderr: %s", err, h.stderr.String())
		}
	case <-time.After(5 * time.Second):
		t.Fatal("helper exit timeout")
	}
}

func TestSubprocessLockLifecycle(t *testing.T) {
	for _, ending := range []string{"finish", "abandon", "kill", "eof", "invalid json", "invalid base64", "unknown command", "oversized command"} {
		t.Run(ending, func(t *testing.T) {
			root := t.TempDir()
			h := startHolder(t, root)
			first := decode[struct {
				ID string `json:"id"`
			}](t, h.response(t))
			log := history.New(root)
			run, err := log.Get(first.ID)
			if err != nil || run.Status != history.StatusRunning {
				t.Fatalf("live metadata: %+v, %v", run, err)
			}
			path := filepath.Join(root, run.TaskID, run.ID)
			lock, err := os.OpenFile(filepath.Join(path, "run.lock"), os.O_RDWR, 0)
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() {
				if err := lock.Close(); err != nil {
					t.Error(err)
				}
			})
			if err := filelock.TryLock(lock); !errors.Is(err, filelock.ErrLocked) {
				t.Fatalf("OS lock not held: %v", err)
			}
			for _, name := range []string{"meta.json", "output.log", "run.lock"} {
				info, err := os.Stat(filepath.Join(path, name))
				if err != nil || info.Mode().Perm() != 0o600 {
					t.Fatalf("%s permissions: %v, %v", name, info, err)
				}
			}
			h.send(t, `{"Op":"out","Data":"`+base64.StdEncoding.EncodeToString([]byte("live\n"))+`"}`)
			if n := decode[int](t, h.response(t)); n != 5 {
				t.Fatalf("write receipt: %d", n)
			}
			wantFailure := false
			switch ending {
			case "finish":
				h.send(t, `{"Op":"finish"}`)
				if !decode[bool](t, h.response(t)) {
					t.Fatal("finish acknowledgement")
				}
			case "abandon":
				h.send(t, `{"Op":"abandon"}`)
			case "kill":
				wantFailure = true
				if err := syscall.Kill(-h.cmd.Process.Pid, syscall.SIGKILL); err != nil {
					t.Fatal(err)
				}
			case "eof":
				if err := h.in.Close(); err != nil {
					t.Fatal(err)
				}
			case "invalid json":
				wantFailure = true
				h.send(t, "{")
			case "invalid base64":
				wantFailure = true
				h.send(t, `{"Op":"out","Data":"!"}`)
			case "unknown command":
				wantFailure = true
				h.send(t, `{"Op":"unknown"}`)
			case "oversized command":
				wantFailure = true
				// The scanner can exit before the final pipe write, so EPIPE is
				// an expected observation of this deliberate protocol failure.
				if _, err := io.WriteString(h.in, strings.Repeat("x", 4*1024*1024+1)); err != nil && !errors.Is(err, syscall.EPIPE) {
					t.Fatal(err)
				}
			}
			h.wait(t, wantFailure)
			if err := filelock.TryLock(lock); err != nil {
				t.Fatalf("OS lock survived helper: %v", err)
			}
			if err := filelock.Unlock(lock); err != nil {
				t.Fatal(err)
			}
			got, err := log.Get(first.ID)
			want := history.StatusInterrupted
			if ending == "finish" {
				want = history.StatusSucceeded
			}
			if err != nil || got.Status != want {
				t.Fatalf("after %s: %+v, %v", ending, got, err)
			}
			meta, err := os.ReadFile(filepath.Join(path, "meta.json"))
			if err != nil {
				t.Fatal(err)
			}
			persisted := decode[history.Run](t, meta)
			if ending != "finish" && (persisted.Status != history.StatusRunning || !persisted.FinishedAt.IsZero()) {
				t.Fatalf("derived interruption persisted: %+v", persisted)
			}
			data, err := os.ReadFile(filepath.Join(path, "output.log"))
			if err != nil || string(data) != "[out] live\n" {
				t.Fatalf("flushed output %q, %v", data, err)
			}
		})
	}
}

func TestChildProtocolAndCleanup(t *testing.T) {
	var out bytes.Buffer
	// This command intentionally creates a descendant for abrupt-exit tests.
	// Here it is a direct child of this test process and must be reaped here.
	t.Cleanup(func() {
		d := json.NewDecoder(bytes.NewReader(out.Bytes()))
		for {
			var v json.RawMessage
			if err := d.Decode(&v); errors.Is(err, io.EOF) {
				break
			} else if err != nil {
				t.Error(err)
				break
			}
			if len(v) == 0 || v[0] != '{' {
				continue
			}
			var child struct {
				PID int `json:"child"`
			}
			if err := json.Unmarshal(v, &child); err != nil {
				t.Error(err)
				continue
			}
			if child.PID == 0 {
				continue
			}
			p, err := os.FindProcess(child.PID)
			if err != nil {
				t.Error(err)
				continue
			}
			if err := p.Kill(); err != nil {
				t.Error(err)
			}
			if _, err := p.Wait(); err != nil {
				t.Error(err)
			}
		}
	})
	run([]string{"hold", t.TempDir()}, strings.NewReader("{\"Op\":\"child\"}\n{\"Op\":\"finish\"}\n"), &out)
	if !strings.Contains(out.String(), `"child":`) || !strings.HasSuffix(out.String(), "true\n") {
		t.Fatalf("child protocol: %s", out.String())
	}
}

func TestMainUsesProcessStreams(t *testing.T) {
	args, stdin, stdout := os.Args, os.Stdin, os.Stdout
	t.Cleanup(func() { os.Args, os.Stdin, os.Stdout = args, stdin, stdout })
	f, err := os.CreateTemp(t.TempDir(), "protocol")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	os.Args = []string{"history-native", "list", t.TempDir()}
	os.Stdout = f
	main()
	if _, err := f.Seek(0, io.SeekStart); err != nil {
		t.Fatal(err)
	}
	data, err := io.ReadAll(f)
	if err != nil || string(data) != "[]\n" {
		t.Fatalf("main output = %q, %v", data, err)
	}
}
