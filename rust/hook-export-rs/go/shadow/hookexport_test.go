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

func TestRecordedCorpusThroughShadow(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("recorded filesystem diagnostics are Linux; native platform acceptance belongs to parent")
	}
	knownBytes, err := os.ReadFile("../../known-diffs.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	var known struct {
		Args   []string `json:"args"`
		Actual struct {
			OK string `json:"ok"`
		} `json:"actual"`
	}
	if err := json.Unmarshal(knownBytes, &known); err != nil {
		t.Fatal(err)
	}
	f, err := os.Open("../../cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(f)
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
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			got, err := Scenario(row.Args[0])
			if strings.Contains(row.Args[0], `"no_file":true`) && err != nil && strings.HasPrefix(err.Error(), "no-file fixture blocked by ancestor ") {
				t.Skip(err.Error())
			}
			message := ""
			if err != nil {
				message = err.Error()
			}
			want := row.OK
			if mode == "new" && row.Args[0] == known.Args[0] {
				want = known.Actual.OK
			}
			if got != want || message != row.Error {
				t.Fatalf("case %d: output=%q error=%q", count, got, message)
			}
		})
		count++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	wantCalls, wantMismatches := int64(0), int64(0)
	if mode != "old" && mode != "new" {
		wantCalls, wantMismatches = int64(count), 1
	}
	if count != 104 || Calls.Load() != wantCalls || Mismatches.Load() != wantMismatches {
		t.Fatalf("cases=%d calls=%d mismatches=%d", count, Calls.Load(), Mismatches.Load())
	}
}
