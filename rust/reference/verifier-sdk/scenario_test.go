package verifiersdk

import (
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strings"
	"testing"
)

// TestMain provides a hermetic child executable for adapter transport tests.
// Actual verifier parity is established by the separate native qualification.
func TestMain(m *testing.M) {
	if os.Getenv("VERIFIER_SDK_TEST_HELPER") == "1" {
		expected := []string{"run", "--offline", "--no-project", "--no-python-downloads", "python", "-B", "fixture.py", "--kind", "go"}
		if !reflect.DeepEqual(os.Args[1:], expected) {
			fmt.Fprintln(os.Stderr, "unexpected fixture arguments")
			os.Exit(2)
		}
		input, err := io.ReadAll(os.Stdin)
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(3)
		}
		if string(input) == "child-failure" {
			fmt.Fprint(os.Stderr, "retained child diagnostic")
			os.Exit(7)
		}
		if _, err := os.Stdout.Write(input); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(4)
		}
		os.Exit(0)
	}
	os.Exit(m.Run())
}

func installTransportFixture(t *testing.T) {
	t.Helper()
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	source, err := os.Open(executable)
	if err != nil {
		t.Fatal(err)
	}
	name := "uv"
	if runtime.GOOS == "windows" {
		name += ".exe"
	}
	directory := t.TempDir()
	target, err := os.OpenFile(filepath.Join(directory, name), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o700)
	if err != nil {
		if closeErr := source.Close(); closeErr != nil {
			t.Error(closeErr)
		}
		t.Fatal(err)
	}
	_, copyErr := io.Copy(target, source)
	sourceErr, targetErr := source.Close(), target.Close()
	for _, err := range []error{copyErr, sourceErr, targetErr} {
		if err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv("PATH", directory+string(os.PathListSeparator)+os.Getenv("PATH"))
	t.Setenv("VERIFIER_SDK_TEST_HELPER", "1")
	t.Setenv("VERIFIER_SDK_FIXTURE", "fixture.py")
	t.Setenv("VERIFIER_GO_REFERENCE", "native-reference")
}

func TestScenarioRequiredInputs(t *testing.T) {
	if result, err := Scenario(""); result != "" || err == nil || err.Error() != "verifier input is required" {
		t.Fatalf("empty input: %q, %v", result, err)
	}
	for _, missing := range []string{"VERIFIER_SDK_FIXTURE", "VERIFIER_GO_REFERENCE"} {
		t.Run(missing, func(t *testing.T) {
			t.Setenv("VERIFIER_SDK_FIXTURE", "fixture.py")
			t.Setenv("VERIFIER_GO_REFERENCE", "reference")
			t.Setenv(missing, "")
			result, err := Scenario("input")
			if result != "" || err == nil || err.Error() != "verifier fixture and managed reference are required" {
				t.Fatalf("missing environment: %q, %v", result, err)
			}
		})
	}
}

func TestScenarioChildTransport(t *testing.T) {
	installTransportFixture(t)
	input := "complete fixture\nwith raw bytes: \x00\xff"
	result, err := Scenario(input)
	if err != nil || result != input {
		t.Fatalf("child transport: %q, %v", result, err)
	}
	result, err = Scenario("child-failure")
	if result != "" || err == nil || !strings.Contains(err.Error(), "exit status 7: retained child diagnostic") {
		t.Fatalf("failed child: %q, %v", result, err)
	}
}
