package cronrcreference

import (
	"bufio"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"testing"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
)

type recordedCall struct {
	Fn    string   `json:"fn"`
	Args  []string `json:"args"`
	OK    *string  `json:"ok"`
	Error *string  `json:"error"`
	Panic *string  `json:"panic"`
}

type failingTailReader struct{ data []byte }

func (r *failingTailReader) Read(p []byte) (int, error) {
	if len(r.data) == 0 {
		return 0, fmt.Errorf("fixture final read failure")
	}
	n := copy(p, r.data)
	r.data = r.data[n:]
	return n, nil
}

func TestOriginalScannerPartialReadErrorOrder(t *testing.T) {
	for _, data := range []string{"@daily true", "# comment", "KEY=value"} {
		_, err := cronrc.Parse(&failingTailReader{data: []byte(data)}, ".cronrc")
		if err == nil || err.Error() != "scanning cronrc: fixture final read failure" {
			t.Fatalf("%q: %v", data, err)
		}
	}
	_, err := cronrc.Parse(&failingTailReader{data: []byte("invalid")}, ".cronrc")
	if err == nil || err.Error() != "line 1: invalid crontab line format: expected at least 5 schedule fields and a command" {
		t.Fatal(err)
	}
}

var _ io.Reader = (*failingTailReader)(nil)

func TestOriginalIntegerOverflowPrecedence(t *testing.T) {
	for expr, reason := range map[string]string{
		"9223372036854775808":        "value out of range",
		"9223372036854775808x":       "invalid syntax",
		"18446744073709551615x":      "invalid syntax",
		"18446744073709551616x":      "value out of range",
		"9999999999999999999999999x": "value out of range",
		"x9999999999999999999999999": "invalid syntax",
	} {
		_, err := Describe(expr + " 0 * * *")
		want := fmt.Sprintf("parsing schedule for description: failed to parse int from %s: strconv.Atoi: parsing %q: %s", expr, expr, reason)
		if err == nil || err.Error() != want {
			t.Fatalf("%q: %v; want %s", expr, err, want)
		}
	}
}

// Recovery belongs only to this characterization test: the reference and the
// production description pipeline retain their recorded panic behavior.
func observeCall(call recordedCall) (value string, err error, panicValue any) {
	defer func() { panicValue = recover() }()
	switch call.Fn {
	case "Describe":
		value, err = Describe(call.Args[0])
	case "FileCase":
		value, err = FileCase(call.Args[0], call.Args[1])
	case "Hash":
		value, err = Hash(call.Args[0])
	case "ParseBytes":
		value, err = ParseBytes(call.Args[0])
	}
	return
}

func tempEnvironmentKey() string {
	if runtime.GOOS == "windows" {
		return "TMP"
	}
	return "TMPDIR"
}

func TestRecordedCorpus(t *testing.T) {
	t.Setenv("ZONEINFO", "")
	// Every FileCase still creates its real filesystem fixture. Give those
	// fixtures an isolated system-temp parent so cleanup is directly observable.
	fixtures := t.TempDir()
	t.Setenv(tempEnvironmentKey(), fixtures)
	assertClean := func() {
		t.Helper()
		entries, err := os.ReadDir(fixtures)
		if err != nil {
			t.Fatal(err)
		}
		if len(entries) != 0 {
			t.Fatalf("FileCase retained fixtures: %v", entries)
		}
	}
	t.Cleanup(assertClean)

	f, err := os.Open("../../cronrc-rs/cases.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := f.Close(); err != nil {
			t.Error(err)
		}
	})
	scanner := bufio.NewScanner(f)
	scanner.Buffer(make([]byte, 64*1024), 16*1024*1024)
	counts := make(map[string]int)
	outcomes := make(map[string]int)
	rows := 0
	original := sha256.New()
	for scanner.Scan() {
		rows++
		if rows <= 777 {
			if _, err := fmt.Fprintln(original, scanner.Text()); err != nil {
				t.Fatal(err)
			}
		}
		var call recordedCall
		if err := json.Unmarshal(scanner.Bytes(), &call); err != nil {
			t.Fatalf("row %d: %v", rows, err)
		}
		arity := 1
		switch call.Fn {
		case "Describe", "Hash", "ParseBytes":
		case "FileCase":
			arity = 2
		default:
			t.Fatalf("row %d: unknown export %q", rows, call.Fn)
		}
		if len(call.Args) != arity {
			t.Fatalf("row %d: %s has %d arguments, want %d", rows, call.Fn, len(call.Args), arity)
		}
		expectedOutcomes := 0
		for _, expected := range []*string{call.OK, call.Error, call.Panic} {
			if expected != nil {
				expectedOutcomes++
			}
		}
		if expectedOutcomes != 1 {
			t.Fatalf("row %d: expected exactly one recorded outcome", rows)
		}

		value, err, panicValue := observeCall(call)
		if call.Fn == "FileCase" {
			assertClean()
		}
		switch {
		case call.Panic != nil:
			if panicValue == nil || fmt.Sprint(panicValue) != *call.Panic {
				t.Fatalf("row %d %s: panic = %v, want %q", rows, call.Fn, panicValue, *call.Panic)
			}
			outcomes["panic"]++
		case panicValue != nil:
			t.Fatalf("row %d %s: unexpected panic: %v", rows, call.Fn, panicValue)
		case call.Error != nil:
			if err == nil || err.Error() != *call.Error {
				t.Fatalf("row %d %s: error = %v, want %q", rows, call.Fn, err, *call.Error)
			}
			outcomes["error"]++
		default:
			if err != nil || value != *call.OK {
				t.Fatalf("row %d %s: result = %q, %v; want %q", rows, call.Fn, value, err, *call.OK)
			}
			outcomes["ok"]++
		}
		counts[call.Fn]++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	if got := fmt.Sprintf("%x", original.Sum(nil)); got != "bfddbdd0d1dc52125494d73864ee2a645cb60a25fedefc268677eaeeb757bc55" {
		t.Fatalf("original 777 observations changed: SHA-256 %s", got)
	}
	if rows != 878 {
		t.Fatalf("replayed %d recorded calls, want 878", rows)
	}
	for fn, want := range map[string]int{"Describe": 385, "FileCase": 93, "Hash": 62, "ParseBytes": 338} {
		if counts[fn] != want {
			t.Errorf("%s calls = %d, want %d", fn, counts[fn], want)
		}
	}
	for outcome, want := range map[string]int{"ok": 386, "error": 491, "panic": 1} {
		if outcomes[outcome] != want {
			t.Errorf("%s outcomes = %d, want %d", outcome, outcomes[outcome], want)
		}
	}
	t.Logf("exact recorded Go observations: calls=%v, outcomes=%v", counts, outcomes)
}

func TestFileCaseMissingTemporaryParent(t *testing.T) {
	parent := t.TempDir()
	t.Setenv(tempEnvironmentKey(), filepath.Join(parent, "missing"))
	value, err := FileCase("", "file")
	if value != "" || !os.IsNotExist(err) {
		t.Fatalf("FileCase with absent temporary parent = %q, %v; want missing-path error", value, err)
	}
	entries, err := os.ReadDir(parent)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("failed fixture creation retained entries: %v", entries)
	}
}
