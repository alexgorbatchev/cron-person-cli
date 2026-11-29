package hookexport

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"runtime"
	"strings"
	"testing"
)

func TestProductionRecordings(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("recorded filesystem diagnostics are Linux; native platform acceptance belongs to parent")
	}
	f, err := os.Open("../../hook-export-rs/cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	s := bufio.NewScanner(f)
	for index := 0; s.Scan(); index++ {
		var c struct {
			Args  []string
			Ok    string
			Error *string
		}
		if err := json.Unmarshal(s.Bytes(), &c); err != nil {
			t.Fatal(err)
		}
		t.Run(fmt.Sprint(index), func(t *testing.T) {
			actual, err := Scenario(c.Args[0])
			if strings.Contains(c.Args[0], `"no_file":true`) && err != nil && strings.HasPrefix(err.Error(), "no-file fixture blocked by ancestor ") {
				t.Skip(err.Error())
			}
			if c.Error != nil {
				if err == nil || err.Error() != *c.Error {
					t.Fatalf("%s: error %v", c.Args[0], err)
				}
				return
			}
			if err != nil || actual != c.Ok {
				t.Fatalf("%s: got %s / %v; want %s", c.Args[0], actual, err, c.Ok)
			}
		})
	}
	if err := s.Err(); err != nil {
		t.Fatal(err)
	}
}

func TestInvalidHexFields(t *testing.T) {
	for _, in := range []string{`{"start":"zz"}`, `{"content":"zz"}`} {
		if _, err := Scenario(in); err == nil || err.Error() != "invalid scenario hex" {
			t.Fatalf("%s: %v", in, err)
		}
	}
}

func TestMissingTempParent(t *testing.T) {
	t.Setenv("TMPDIR", t.TempDir()+"/absent")
	if _, err := Scenario("{}"); err == nil {
		t.Fatal("expected temporary-directory failure")
	}
}

func TestSetupFailures(t *testing.T) {
	for _, spec := range []scenario{
		{Start: "616c6c6f7765642e6a736f6e"},
		{Start: "616c6c6f7765642e6a736f6e2e6c6f636b"},
		{Start: "7761726e696e67", Writer: "file"},
		{Start: "7761726e696e67", Writer: "closed"},
		{Path: "62616400"},
		{Approve: true, Entry: "directory"},
		{Approve: true, Entry: "missing"},
		{Entry: "missing", Mutation: "remove"},
		{NoFile: true, Mutation: "store-remove"},
		{NoFile: true, Mutation: "store-directory"},
		{NoFile: true, Mutation: "store-loop"},
	} {
		b, err := json.Marshal(spec)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := Scenario(string(b)); err == nil {
			t.Fatalf("expected setup error: %s", b)
		}
	}
}

func TestSetupErrorNormalizesOnlyOwnedRoot(t *testing.T) {
	_, err := Scenario(`{"path":"00"}`)
	if err == nil || !strings.Contains(err.Error(), "{ROOT}") || !strings.HasPrefix(err.Error(), "mkdir ") {
		t.Fatalf("expected real mkdir failure with normalized fixture root, got %v", err)
	}
}

func TestUnsetHomeRestored(t *testing.T) {
	t.Setenv("HOME", "temporary")
	if err := os.Unsetenv("HOME"); err != nil {
		t.Fatal(err)
	}
	if _, err := Scenario("{}"); err != nil {
		t.Fatal(err)
	}
	if _, present := os.LookupEnv("HOME"); present {
		t.Fatal("fixture leaked HOME")
	}
}
