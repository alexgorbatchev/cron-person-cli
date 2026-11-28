package historyreference

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"github.com/alexgorbatchev/cron-person-cli/internal/history"
)

// Replaying the recorded corpus calls the reference exports themselves, including
// real history recordings. The expected observations are never regenerated here.
func TestRecordedCorpus(t *testing.T) {
	f, err := os.Open("../../history-rs/cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(f)
	scanner.Buffer(make([]byte, 65536), 4*1024*1024)
	counts := map[string]int{}
	for scanner.Scan() {
		var row struct {
			Fn     string   `json:"fn"`
			Args   []string `json:"args"`
			Result string   `json:"ok"`
			Error  string   `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &row); err != nil {
			t.Fatal(err)
		}
		var got string
		switch row.Fn {
		case "TaskIDBytes":
			got, err = TaskIDBytes(row.Args[0], row.Args[1])
		case "StoreDirBytes":
			got, err = StoreDirBytes(row.Args[0])
		case "DecodeRun":
			got, err = DecodeRun(row.Args[0])
		case "DurationRun":
			got, err = DurationRun(row.Args[0])
		case "Scenario":
			got, err = Scenario(row.Args[0])
		default:
			t.Fatalf("unrecognized corpus export %q", row.Fn)
		}
		if row.Error != "" {
			if err == nil || err.Error() != row.Error {
				t.Fatalf("%s row %d: error = %v, want %q", row.Fn, counts[row.Fn], err, row.Error)
			}
		} else if err != nil || got != row.Result {
			t.Fatalf("%s row %d: result = %q, %v; want %q", row.Fn, counts[row.Fn], got, err, row.Result)
		}
		counts[row.Fn]++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	for _, fn := range []string{"TaskIDBytes", "StoreDirBytes", "DecodeRun", "DurationRun", "Scenario"} {
		if counts[fn] == 0 {
			t.Fatalf("corpus did not call %s", fn)
		}
	}
	t.Logf("replayed actual Go exports: %v", counts)
}

func TestScenarioFilesystemFaults(t *testing.T) {
	for _, tc := range []struct{ name, phase, want string }{
		{"missing metadata", "snapshot", "run not found"},
		{"mismatched task", "snapshot", "no such file"},
		{"missing task", "snapshot", "no such file"},
		{"missing metadata", "observe", "run not found"},
		{"output directory", "observe", "is a directory"},
		{"oversized output", "observe", "token too long"},
		{"corrupt task", "observe", "unexpected end of JSON input"},
	} {
		t.Run(tc.phase+"/"+tc.name, func(t *testing.T) {
			root := t.TempDir()
			log := history.New(root)
			rec, err := log.Start(history.StartOptions{Dir: "/srv/a", Command: "one"})
			if err != nil {
				t.Fatal(err)
			}
			// Close descriptors before applying faults, so even a failing assertion
			// cannot retain a live recording or its lock.
			if err := rec.Finish(nil); err != nil {
				t.Fatal(err)
			}
			initial, err := snapshotScenario(root, log, rec.ID())
			if err != nil {
				t.Fatal(err)
			}
			meta := filepath.Join(initial.runDir, "meta.json")
			task := filepath.Join(root, initial.run.TaskID, "task.json")
			output := filepath.Join(initial.runDir, "output.log")
			switch tc.name {
			case "missing metadata":
				err = os.Remove(meta)
			case "mismatched task":
				run := initial.run
				run.TaskID = "missing-task"
				var data []byte
				data, err = json.Marshal(run)
				if err == nil {
					err = os.WriteFile(meta, data, 0o600)
				}
			case "missing task":
				err = os.Remove(task)
			case "output directory":
				err = os.Remove(output)
				if err == nil {
					err = os.Mkdir(output, 0o700)
				}
			case "oversized output":
				err = os.WriteFile(output, []byte(strings.Repeat("x", 100000)), 0o600)
			case "corrupt task":
				err = os.WriteFile(task, []byte("{"), 0o600)
			}
			if err != nil {
				t.Fatal(err)
			}
			if tc.phase == "snapshot" {
				_, err = snapshotScenario(root, log, rec.ID())
			} else {
				_, err = observeScenario(log, initial)
			}
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("error = %v; want %s", err, tc.want)
			}
		})
	}
}

func TestScenarioRejectsInvalidInput(t *testing.T) {
	if _, err := Scenario("unknown"); err == nil || err.Error() != "unknown scenario" {
		t.Fatalf("invalid scenario: %v", err)
	}
	key := "TMPDIR"
	if runtime.GOOS == "windows" {
		key = "TMP"
	}
	t.Setenv(key, filepath.Join(t.TempDir(), "missing"))
	if _, err := Scenario("success"); err == nil {
		t.Fatal("missing temporary parent accepted")
	}
}
