package crontabsyncreference

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestRecordedProductionCalls(t *testing.T) {
	input, err := os.Open(filepath.Join("..", "..", "crontab-sync-rs", "cases.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := input.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(input)
	scanner.Buffer(make([]byte, 65536), 1<<20)
	count := 0
	for scanner.Scan() {
		var recorded struct {
			Args  []string `json:"args"`
			OK    string   `json:"ok"`
			Error string   `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &recorded); err != nil {
			t.Fatal(err)
		}
		actual, err := Scenario(recorded.Args[0])
		if recorded.Error != "" {
			if err == nil || err.Error() != recorded.Error {
				t.Fatalf("case %d error=%v want=%q", count, err, recorded.Error)
			}
		} else if err != nil || actual != recorded.OK {
			t.Fatalf("case %d actual=%s err=%v want=%s", count, actual, err, recorded.OK)
		}
		count++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	if count < 233 {
		t.Fatalf("only %d recorded calls", count)
	}
}

func TestFixtureInputErrors(t *testing.T) {
	for _, input := range []string{
		`{`, `{"bin":"xx"}`, `{"store":"xx"}`, `{"config":"xx"}`,
		`{"directories":[{"dir":"xx"}]}`, `{"directories":[{"path":"xx"}]}`,
		`{"directories":[{"dir":"61","tasks":[{"schedule":"xx"}]}]}`,
		`{"directories":[{"dir":"61","tasks":[{"command":"xx"}]}]}`,
		`{"operation":"sync","directories":[{"dir":"xx"}]}`,
		`{"operation":"sync","directories":[{"dir":"61","content":"xx"}]}`,
		`{"operation":"sync","directories":[{"dir":"61","content":"626164"}]}`,
		`{"operation":"sync","store":"00"}`,
		`{"operation":"sync","directories":[{"dir":"00"}]}`,
		`{"operation":"sync","directories":[{"dir":"612f2e63726f6e7263"},{"dir":"61"}]}`,
		`{"operation":"sync","directories":[{"dir":"61","content":"406461696c7920747275650a","mutation":"unknown"}]}`,
		`{"operation":"sync","store_fault":"unknown"}`,
		`{"operation":"sync","lock_fault":"unknown"}`,
		`{"operation":"sync","existing":"xx"}`, `{"operation":"unknown"}`,
	} {
		if _, err := Scenario(input); err == nil {
			t.Errorf("fixture accepted %s", input)
		}
	}
	if result, err := Scenario(`{"operation":"preview","store_fault":"json"}`); err != nil || !strings.Contains(result, `"error":"6c6f6164696e67`) {
		t.Fatalf("malformed persisted authorization result=%s err=%v", result, err)
	}
	if value, err := decode("6162"); err != nil || value != "ab" {
		t.Fatalf("decode=%q %v", value, err)
	}
	value := "7b524f4f547d2f61"
	if actual, err := pathValue(&value, "", "root"); err != nil || actual != "root/a" {
		t.Fatalf("path=%q %v", actual, err)
	}
	if err := write(filepath.Join(t.TempDir(), "missing", "file"), ""); err == nil || !strings.Contains(err.Error(), "no such file") {
		t.Fatalf("write error=%v", err)
	}
}
