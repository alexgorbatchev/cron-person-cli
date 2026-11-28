package runnerreference

import (
	"bufio"
	"encoding/json"
	"errors"
	"os"
	"strings"
	"testing"
)

func TestRecordedOriginal(t *testing.T) {
	f, err := os.Open("../../runner-rs/cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(f)
	scanner.Buffer(make([]byte, 65536), 4<<20)
	count := 0
	for scanner.Scan() {
		var row struct {
			Args  []string `json:"args"`
			OK    string   `json:"ok"`
			Error string   `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &row); err != nil {
			t.Fatal(err)
		}
		result, err := Scenario(row.Args[0])
		if row.Error != "" {
			if err == nil || err.Error() != row.Error {
				t.Fatalf("row%d: %v, want %s", count, err, row.Error)
			}
		} else if err != nil || result != row.OK {
			t.Fatalf("row%d: %s, %v; want %s", count, result, err, row.OK)
		}
		count++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	if count != 318 {
		t.Fatal(count)
	}
}

func TestRejectedTransportAndUnavailableFixtureDirectory(t *testing.T) {
	for _, data := range []string{`{"content":"x"}`, `{"command":"x"}`, `{"stdin":"x"}`} {
		if _, err := Scenario(data); err == nil || err.Error() != "invalid scenario input" {
			t.Fatalf("%s: %v", data, err)
		}
	}
	t.Setenv("TMPDIR", t.TempDir()+"/missing")
	if _, err := Scenario(`{}`); err == nil || !strings.Contains(err.Error(), "no such file or directory") {
		t.Fatal(err)
	}
}

func TestFixtureFailuresAreReturned(t *testing.T) {
	sentinel := errors.New("fixture failed")
	for _, mode := range []string{"allowed", "changed", "missing", "orphan", "loop", "corruptstore", "broken"} {
		for fail := 1; fail <= 5; fail++ {
			fs := localFixture
			count := 0
			shouldFail := func() bool { count++; return count == fail }
			fs.mkdir = func(p string, m os.FileMode) error {
				if shouldFail() {
					return sentinel
				}
				return os.Mkdir(p, m)
			}
			fs.write = func(p string, b []byte, m os.FileMode) error {
				if shouldFail() {
					return sentinel
				}
				return os.WriteFile(p, b, m)
			}
			fs.remove = func(p string) error {
				if shouldFail() {
					return sentinel
				}
				return os.Remove(p)
			}
			fs.symlink = func(a, b string) error {
				if shouldFail() {
					return sentinel
				}
				return os.Symlink(a, b)
			}
			data := `{"mode":"` + mode + `","content":"5348454c4c3d2f62696e2f73680a406461696c7920747275650a","command":"74727565"}`
			if mode == "broken" {
				data = strings.TrimSuffix(data, "}") + `,"history":"broken"}`
			}
			_, err := scenario(data, fs)
			if fail <= count && !errors.Is(err, sentinel) {
				t.Fatalf("%s fail %d: %v", mode, fail, err)
			}
		}
	}
}
