package crontabsyncreference

import (
	"bufio"
	"encoding/json"
	"os"
	"testing"
)

func TestGenuineRecordings(t *testing.T) {
	file, err := os.Open("../../cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := file.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 4096), 1024*1024)
	count := 0
	for scanner.Scan() {
		var recorded struct {
			Args  []string `json:"args"`
			OK    string   `json:"ok"`
			Error *string  `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &recorded); err != nil {
			t.Fatal(err)
		}
		actual, callErr := Scenario(recorded.Args[0])
		if recorded.Error != nil {
			if callErr == nil || callErr.Error() != *recorded.Error {
				t.Fatalf("case %d: error %v", count, callErr)
			}
		} else if callErr != nil || actual != recorded.OK {
			t.Fatalf("case %d: observation differs, error %v", count, callErr)
		}
		count++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	wantCalls := int64(0)
	if mode == "shadow" {
		wantCalls = int64(count)
	}
	if count != 234 || Calls.Load() != wantCalls || Mismatches.Load() != 0 {
		t.Fatalf("cases=%d calls=%d mismatches=%d", count, Calls.Load(), Mismatches.Load())
	}
	t.Logf("mode=%s cases=%d calls=%d mismatches=%d", mode, count, Calls.Load(), Mismatches.Load())
}
