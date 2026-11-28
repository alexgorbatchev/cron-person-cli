package runner

import (
	"bytes"
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"syscall"
	"testing"
	"time"

	"golang.org/x/sys/unix"
)

func TestRunnerCancellationEscalatesAfterLeaderExit(t *testing.T) {
	const helper = "CRON_PERSON_TEST_CANCELLED_DESCENDANT"
	if os.Getenv(helper) != "1" {
		cmd := exec.Command(os.Args[0], "-test.run=^TestRunnerCancellationEscalatesAfterLeaderExit$", "-test.timeout=10s")
		cmd.Env = append(os.Environ(), helper+"=1")
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("cancellation helper: %v\n%s", err, output)
		}
		return
	}
	// Isolate subreaping in a subprocess so this test can reap the task's
	// orphaned child without adopting other tests' background processes.
	if err := unix.Prctl(unix.PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0); err != nil {
		t.Fatal(err)
	}
	t.Setenv("SHELL", "/bin/sh")
	st, dir := runnerProject(t, "@daily true\n")
	ctx, cancel := context.WithCancel(t.Context())
	done := make(chan error, 1)
	finished := make(chan struct{})
	go func() {
		defer close(finished)
		done <- NewRunner(st).Exec(ctx, ExecOptions{
			Dir: dir, Grace: testGrace, Stdin: bytes.NewReader(nil),
			Stdout: &bytes.Buffer{}, Stderr: &bytes.Buffer{},
			Command: `echo $$ > leader; trap 'exit 0' TERM; sh -c 'trap "" TERM; echo $$ > child; exec sleep 30' >/dev/null 2>&1 & wait`,
		})
	}()
	var child int
	reaped := false
	t.Cleanup(func() {
		cancel()
		if data, err := os.ReadFile(filepath.Join(dir, "leader")); err == nil {
			if leader, err := strconv.Atoi(string(bytes.TrimSpace(data))); err == nil {
				if err := syscall.Kill(-leader, syscall.SIGKILL); err != nil && !errors.Is(err, syscall.ESRCH) {
					t.Error(err)
				}
			}
		}
		select {
		case <-finished:
		case <-time.After(2 * time.Second):
			t.Error("task execution survived test cleanup")
		}
		if child != 0 && !reaped {
			var status syscall.WaitStatus
			if _, err := syscall.Wait4(child, &status, 0, nil); err != nil {
				t.Errorf("reaping child: %v", err)
			}
		}
	})
	var err error
	child, err = strconv.Atoi(waitForFile(t, filepath.Join(dir, "child")))
	if err != nil {
		t.Fatal(err)
	}
	started := time.Now()
	cancel()
	select {
	case err := <-done:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("cancellation cause: %v", err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("cancelled task never returned")
	}
	if elapsed := time.Since(started); elapsed < testGrace {
		t.Fatalf("returned after %s before pending %s group escalation", elapsed, testGrace)
	}
	deadline := time.Now().Add(time.Second)
	for time.Now().Before(deadline) {
		var status syscall.WaitStatus
		pid, err := syscall.Wait4(child, &status, syscall.WNOHANG, nil)
		if err != nil {
			t.Fatal(err)
		}
		if pid == child {
			reaped = true
			if !status.Signaled() || status.Signal() != syscall.SIGKILL {
				t.Fatalf("child wait status: %v, want SIGKILL", status)
			}
			return
		}
		time.Sleep(time.Millisecond)
	}
	t.Fatal("TERM-ignoring descendant survived the completed escalation")
}
