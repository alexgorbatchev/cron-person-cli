package main

import (
	"encoding/json"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func fixture(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, ".cronrc"), []byte("SHELL=/bin/sh\n@daily true\n"), 0600); err != nil {
		t.Fatal(err)
	}
	st, err := store.NewStore(filepath.Join(root, "allowed.json"))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := st.Allow(root); err != nil {
		t.Fatal(err)
	}
	return root
}
func capture(t *testing.T, closed bool, call func() error) (string, error) {
	t.Helper()
	saved := os.Stdout
	defer func() { os.Stdout = saved }()
	path := filepath.Join(t.TempDir(), "stdout")
	out, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	os.Stdout = out
	if closed {
		if err := out.Close(); err != nil {
			t.Fatal(err)
		}
	}
	result := call()
	if !closed {
		if err := out.Close(); err != nil {
			t.Fatal(err)
		}
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return string(data), result
}
func TestNativeEntryAndExecution(t *testing.T) {
	root := fixture(t)
	for _, command := range []string{"printf output", "exit 7"} {
		output, err := capture(t, false, func() error { return entry([]string{root, command, "20ms"}) })
		if err != nil {
			t.Fatal(err)
		}
		var result map[string]string
		if err := json.Unmarshal([]byte(output), &result); err != nil {
			t.Fatal(err)
		}
		if result["id"] == "" {
			t.Fatal(result)
		}
		if command == "exit 7" && !strings.Contains(result["error"], "exit status 7") {
			t.Fatal(result)
		}
	}
	args := os.Args
	defer func() { os.Args = args }()
	os.Args = []string{"runner-native", root, "true", "20ms"}
	if _, err := capture(t, false, func() error { main(); return nil }); err != nil {
		t.Fatal(err)
	}
	if _, err := capture(t, true, func() error { return entry([]string{root, "true", "20ms"}) }); err == nil {
		t.Fatal("closed output accepted")
	}
	for _, args := range [][]string{nil, {root, "true", "invalid"}} {
		if err := entry(args); err == nil {
			t.Fatal(args)
		}
	}
	if err := os.WriteFile(filepath.Join(root, "allowed.json"), []byte("{"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := entry([]string{root, "true", "20ms"}); err == nil {
		t.Fatal("corrupt store accepted")
	}
}
func TestCancellationPollStopsTheRealTask(t *testing.T) {
	root := fixture(t)
	if err := os.WriteFile(filepath.Join(root, "cancel"), []byte("cancel"), 0600); err != nil {
		t.Fatal(err)
	}
	output, err := capture(t, false, func() error { return run(root, "while :; do :; done", 20*time.Millisecond) })
	if err != nil || !strings.Contains(output, "task failed") {
		t.Fatalf("%s %v", output, err)
	}
}
