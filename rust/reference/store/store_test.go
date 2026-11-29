package storereference

import (
	"bufio"
	"encoding/json"
	"os"
	"runtime"
	"strings"
	"testing"
)

func TestRecordedProductionScenarios(t *testing.T) {
	file, err := os.Open("../../store-rs/cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 4096), 16<<20)
	count := 0
	for scanner.Scan() {
		var item struct {
			Args  []string `json:"args"`
			Ok    string   `json:"ok"`
			Error *string  `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &item); err != nil {
			t.Fatal(err)
		}
		actual, err := Scenario(item.Args[0])
		count++
		if item.Error != nil {
			if err == nil || err.Error() != *item.Error {
				t.Fatalf("recorded error case %d changed: %v", count, err)
			}
			continue
		}
		if err != nil {
			t.Fatal(err)
		}
		if runtime.GOOS == "linux" && actual != item.Ok {
			t.Fatalf("recorded production case %d changed", count)
		}
		var steps []map[string]any
		if err := json.Unmarshal([]byte(actual), &steps); err != nil {
			t.Fatal(err)
		}
		if len(steps) == 0 {
			t.Fatal("scenario did not execute production calls")
		}
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	if count != 93 {
		t.Fatalf("want 58 original and 35 additional scenarios, got %d", count)
	}
}

func TestScenarioSetupAndFixtureFailures(t *testing.T) {
	if _, err := Scenario("{"); err == nil || !strings.HasPrefix(err.Error(), "scenario input:") {
		t.Fatalf("invalid boundary JSON: %v", err)
	}
	t.Setenv("TMPDIR", t.TempDir()+"/absent")
	if _, err := Scenario("{}"); err == nil {
		t.Fatal("missing temporary parent accepted")
	}
}

func TestWindowsFixtureRootsStayValidJSONAndNormalizeNestedQuotes(t *testing.T) {
	root := `C:\Users\runner\state`
	quoted, err := json.Marshal(root)
	if err != nil {
		t.Fatal(err)
	}
	seed := strings.ReplaceAll(`[{"dir":"$ROOT/p"}]`, "$ROOT", string(quoted[1:len(quoted)-1]))
	var records []map[string]string
	if err := json.Unmarshal([]byte(seed), &records); err != nil {
		t.Fatal(err)
	}
	if records[0]["dir"] != root+"/p" {
		t.Fatalf("expanded JSON path: %s", seed)
	}
	for range 3 {
		normalized := normalizeFixtureRoot(seed, root)
		if strings.Contains(normalized, "runner") || !strings.Contains(normalized, "$ROOT") {
			t.Fatalf("nested root was not normalized: %s", normalized)
		}
		encoded, err := json.Marshal(seed)
		if err != nil {
			t.Fatal(err)
		}
		seed = string(encoded)
	}
	actual, err := Scenario(`{"path":"state/allowed.json","steps":[{"op":"mkdir","path":"state","data":"","mode":448},{"op":"text","path":"state/allowed.json","data":"[{\"dir\":\"$ROOT/p\",\"path\":\"$ROOT/p/.cronrc\"}]","mode":384},{"op":"new","path":"","data":"","mode":0},{"op":"get","path":"p","data":"","mode":0}]}`)
	if err != nil {
		t.Fatal(err)
	}
	var replies []struct {
		Error *string `json:"error"`
		Value struct {
			Found bool `json:"found"`
		} `json:"value"`
	}
	if err := json.Unmarshal([]byte(actual), &replies); err != nil {
		t.Fatal(err)
	}
	if replies[2].Error != nil || replies[3].Error != nil || !replies[3].Value.Found {
		t.Fatalf("expanded fixture did not load its actual record: %s", actual)
	}
}

func TestRelativeHomeAndFailedReopen(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("relative Unix HOME and directory-read diagnostics")
	}
	result, err := Scenario(`{"steps":[{"op":"env","path":"XDG_STATE_HOME","data":""},{"op":"env","path":"HOME","data":"../home/../user"},{"op":"default"},{"op":"new"},{"op":"mkdir","path":"state/allowed.json","mode":448},{"op":"new"},{"op":"list"}]}`)
	if err != nil {
		t.Fatal(err)
	}
	var steps []struct {
		Error *string `json:"error"`
		Value any     `json:"value"`
	}
	if err := json.Unmarshal([]byte(result), &steps); err != nil {
		t.Fatal(err)
	}
	if steps[2].Value != "../user/.local/state/cron-person/allowed.json" || steps[5].Error == nil || steps[6].Error == nil || *steps[6].Error != "scenario has no store" {
		t.Fatalf("relative HOME or failed constructor contract changed: %s", result)
	}
}
