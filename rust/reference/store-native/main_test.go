package main

import (
	"encoding/json"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// These calls run the real helper entry in this test process, so the repository's
// ordinary package coverage gate observes its actual statements.
func invoke(t *testing.T, args []string, input string, closedOutput, entry bool) (string, error) {
	t.Helper()
	savedArgs, savedIn, savedOut := os.Args, os.Stdin, os.Stdout
	defer func() { os.Args, os.Stdin, os.Stdout = savedArgs, savedIn, savedOut }()
	dir := t.TempDir()
	inPath := filepath.Join(dir, "in")
	if err := os.WriteFile(inPath, []byte(input), 0o600); err != nil {
		t.Fatal(err)
	}
	in, err := os.Open(inPath)
	if err != nil {
		t.Fatal(err)
	}
	defer in.Close()
	outPath := filepath.Join(dir, "out")
	out, err := os.Create(outPath)
	if err != nil {
		t.Fatal(err)
	}
	os.Args = append([]string{"store-native"}, args...)
	os.Stdin, os.Stdout = in, out
	if closedOutput {
		if err := out.Close(); err != nil {
			t.Fatal(err)
		}
	}
	if entry {
		main()
	} else {
		err = run()
	}
	if !closedOutput {
		if e := out.Close(); e != nil {
			t.Fatal(e)
		}
	}
	bytes, e := os.ReadFile(outPath)
	if e != nil {
		t.Fatal(e)
	}
	return string(bytes), err
}

func TestRepeatedNativeTransactions(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "allowed.json")
	st, err := store.NewStore(path)
	if err != nil {
		t.Fatal(err)
	}
	if err := repeatDeny(st, dir, 3); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(path); err != nil || string(data) != "[]" {
		t.Fatalf("repeated actual writes: %q, %v", data, err)
	}
}

func TestServerCallsProductionStore(t *testing.T) {
	dir := t.TempDir()
	state := filepath.Join(dir, "allowed.json")
	project := filepath.Join(dir, "p")
	if err := os.Mkdir(project, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(project, ".cronrc"), []byte("@daily true\r\n\xff"), 0o600); err != nil {
		t.Fatal(err)
	}
	output, err := invoke(t, []string{"server", state}, "list\nget "+project+"\nstatus "+project+"\ninspect "+project+"\ndeny "+project+"\nquit\n", false, false)
	if err != nil {
		t.Fatal(err)
	}
	lines := strings.Split(strings.TrimSpace(output), "\n")
	if len(lines) != 6 || lines[0] != "ready" {
		t.Fatalf("server output %q", output)
	}
	for _, line := range lines[1:] {
		var reply map[string]any
		if err := json.Unmarshal([]byte(line), &reply); err != nil {
			t.Fatal(err)
		}
		if reply["error"] != nil {
			t.Fatalf("operation failed: %s", line)
		}
	}
	if !strings.Contains(lines[4], "406461696c7920747275650d0aff") {
		t.Fatalf("raw snapshot lost: %s", lines[4])
	}
	if b, err := os.ReadFile(state); err != nil || string(b) != "[]" {
		t.Fatalf("actual persisted state %q, %v", b, err)
	}
	output, err = invoke(t, []string{"hold", state}, "release\n", false, false)
	if err != nil || output != "ready\n" {
		t.Fatalf("native held lock %q, %v", output, err)
	}
	if _, err = invoke(t, []string{"server", state}, "quit\n", false, true); err != nil {
		t.Fatal(err)
	}
}

func TestServerPropagatesInputOutputAndStoreFailures(t *testing.T) {
	dir := t.TempDir()
	state := filepath.Join(dir, "allowed.json")
	for _, test := range []struct {
		args    []string
		input   string
		closed  bool
		message string
	}{
		{nil, "", false, "mode and path required"},
		{[]string{"server", dir}, "", false, "loading store from"},
		{[]string{"server", state}, "unknown\n", false, "unknown command"},
		{[]string{"server", state}, strings.Repeat("x", 70<<10), false, "token too long"},
		{[]string{"hold", state}, strings.Repeat("x", 70<<10), false, "token too long"},
		{[]string{"server", state}, "list\n", true, "file already closed"},
	} {
		_, err := invoke(t, test.args, test.input, test.closed, false)
		if err == nil || !strings.Contains(err.Error(), test.message) {
			t.Fatalf("want %q, got %v", test.message, err)
		}
	}
	if err := os.Remove(state + ".lock"); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(state+".lock", 0o700); err != nil {
		t.Fatal(err)
	}
	if _, err := invoke(t, []string{"hold", state}, "", false, false); err == nil {
		t.Fatal("invalid lock target accepted")
	}
	if _, err := invoke(t, []string{"server", state}, "loop p\n", false, false); err == nil {
		t.Fatal("loop ignored failing first transaction")
	}
	if _, err := invoke(t, []string{"server", state}, "", false, false); err != nil {
		t.Fatal(err)
	}
}
