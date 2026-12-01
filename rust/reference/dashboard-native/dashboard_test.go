package dashboard

import (
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"
)

func spec(request Request) string {
	data, err := json.Marshal(Spec{Content: "@daily echo ok\n", Requests: []Request{request}})
	if err != nil {
		panic(err)
	}
	return string(data)
}

func TestFixturePathsSurviveJSONAndResponseNormalization(t *testing.T) {
	for _, directory := range []string{`C:\Users\fixture\project`, "/tmp/a\"b", "/tmp/é", "/tmp/a&b"} {
		t.Run(directory, func(t *testing.T) {
			body, err := fixtureBody(`{"dir":"{dir}"}`, directory)
			if err != nil {
				t.Fatal(err)
			}
			var value map[string]string
			if err := json.Unmarshal([]byte(body), &value); err != nil || value["dir"] != directory {
				t.Fatalf("decoded %q: %v", body, err)
			}
			for _, input := range []string{body, directory} {
				got, err := normalizeBody(input, directory)
				want := "[ROOT]"
				if input == body {
					want = `{"dir":"[ROOT]"}`
				}
				if err != nil || got != want {
					t.Fatalf("normalize %q: %q, %v", input, got, err)
				}
			}
			file, err := json.Marshal(filepath.Join(directory, "project", ".cronrc"))
			if err != nil {
				t.Fatal(err)
			}
			got, err := normalizeBody(string(file), directory)
			if err != nil || got != `"[ROOT]/project/.cronrc"` {
				t.Fatalf("normalize file: %q, %v", got, err)
			}
		})
	}
}

func TestProductionRecordings(t *testing.T) {
	if os.Getenv("DASHBOARD_GO_REFERENCE") == "" {
		root := repoRoot()
		scratch, err := os.MkdirTemp(filepath.Join(root, ".tmp"), "dashboard-test-reference-")
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() {
			if err := os.RemoveAll(scratch); err != nil {
				t.Error(err)
			}
		})
		ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
		defer cancel()
		executable := filepath.Join(scratch, "cron-person-reference")
		resolve := exec.CommandContext(ctx, "go", "env", "GOROOT")
		resolve.Dir = root
		resolve.Env = append(os.Environ(), "GOPROXY=off", "GOSUMDB=off", "GOTMPDIR="+scratch)
		goRoot, err := resolve.CombinedOutput()
		if err != nil {
			t.Fatalf("resolve actual Go toolchain: %v\n%s", err, goRoot)
		}
		goTool := filepath.Join(strings.TrimSpace(string(goRoot)), "bin", "go")
		if runtime.GOOS == "windows" {
			goTool += ".exe"
		}
		cmd := exec.CommandContext(ctx, goTool, "build", "-o", executable, "./cmd/cron-person")
		cmd.Dir = root
		cmd.Env = append(os.Environ(), "GOTOOLCHAIN=local", "GOPROXY=off", "GOSUMDB=off", "GOTMPDIR="+scratch)
		if output, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("build actual Go reference: %v\n%s", err, output)
		}
		t.Setenv("DASHBOARD_GO_REFERENCE", executable)
	}
	data, err := os.ReadFile("../dashboard-native-inputs.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	for _, line := range strings.Split(strings.TrimSpace(string(data)), "\n") {
		var input struct {
			Args []string `json:"args"`
		}
		if err := json.Unmarshal([]byte(line), &input); err != nil {
			t.Fatal(err)
		}
		result, err := Scenario(input.Args[0])
		if input.Args[0] == "{" {
			if err == nil || err.Error() != "unexpected end of JSON input" {
				t.Fatalf("malformed fixture: %v", err)
			}
		} else if err != nil || !json.Valid([]byte(result)) {
			t.Fatalf("actual Go: %s: %v", result, err)
		}
	}
}

func TestFixtureFailures(t *testing.T) {
	failure := errors.New("fixture failure")
	oldTemp, oldDir, oldWrite, oldRemove := makeTemp, makeDir, writeFile, removeAll
	t.Cleanup(func() { makeTemp, makeDir, writeFile, removeAll = oldTemp, oldDir, oldWrite, oldRemove })
	makeTemp = func(string, string) (string, error) { return "", failure }
	if _, err := Scenario(`{}`); !errors.Is(err, failure) {
		t.Fatal(err)
	}
	makeTemp = oldTemp
	makeDir = func(string, fs.FileMode) error { return failure }
	if _, err := Scenario(`{}`); !errors.Is(err, failure) {
		t.Fatal(err)
	}
	makeDir = oldDir
	writeFile = func(string, []byte, fs.FileMode) error { return failure }
	if _, err := Scenario(`{}`); !errors.Is(err, failure) {
		t.Fatal(err)
	}
	writeFile = oldWrite
	removeAll = func(path string) error {
		if err := oldRemove(path); err != nil {
			return err
		}
		return failure
	}
	if _, err := Scenario(`{}`); !errors.Is(err, failure) {
		t.Fatal(err)
	}
}

func fake(t *testing.T, text string) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("shell startup failure fixture is Unix-only")
	}
	path := filepath.Join(t.TempDir(), "server")
	if err := os.WriteFile(path, []byte("#!/bin/sh\n"+text), 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("DASHBOARD_GO_REFERENCE", path)
}

func TestStartupAndHTTPFailures(t *testing.T) {
	t.Setenv("DASHBOARD_GO_REFERENCE", filepath.Join(t.TempDir(), "absent"))
	if _, err := Scenario(`{}`); err == nil {
		t.Fatal("missing executable succeeded")
	}
	fake(t, "exit 0\n")
	if _, err := Scenario(`{}`); err == nil || !strings.Contains(err.Error(), "startup:") {
		t.Fatal(err)
	}
	fake(t, "printf 'wrong startup\\n'\n")
	if _, err := Scenario(`{}`); err == nil || !strings.Contains(err.Error(), "unexpected startup") {
		t.Fatal(err)
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", "100")
		_, err := w.Write([]byte("short"))
		if err != nil {
			t.Error(err)
		}
	}))
	defer server.Close()
	fake(t, "printf 'url: "+server.URL+"/#token\\n'\n")
	if _, err := Scenario(spec(Request{Method: "GET", Path: "/"})); err == nil || !strings.Contains(err.Error(), "unexpected EOF") {
		t.Fatal(err)
	}
	if _, err := Scenario(spec(Request{Method: "bad\nmethod", Path: "/"})); err == nil {
		t.Fatal("invalid method succeeded")
	}
	if _, err := Scenario(spec(Request{Method: "GET", Path: "/%xx"})); err == nil {
		t.Fatal("invalid URL succeeded")
	}
	fake(t, "printf 'url: http://127.0.0.1:0/#token\\n'\n")
	if _, err := Scenario(spec(Request{Method: "GET", Path: "/"})); err == nil {
		t.Fatal("closed endpoint succeeded")
	}
}

func TestRepositoryDiscovery(t *testing.T) {
	root := repoRoot()
	if _, err := os.Stat(filepath.Join(root, "go.mod")); err != nil {
		t.Fatal(err)
	}
	t.Run("outside_repository", func(t *testing.T) {
		t.Chdir(t.TempDir())
		if got := repoRoot(); got != "." {
			marker := filepath.Join(got, "go.mod")
			if _, err := os.Stat(marker); err != nil {
				t.Fatal(err)
			}
			t.Skipf("temporary fixture has repository ancestor %s", marker)
		}
	})
	t.Run("deleted_working_directory", func(t *testing.T) {
		if runtime.GOOS == "windows" {
			t.Skip("Windows does not permit removing the working directory")
		}
		dir := t.TempDir()
		t.Chdir(dir)
		if err := os.Remove(dir); err != nil {
			t.Fatal(err)
		}
		if got := repoRoot(); got != "." {
			t.Fatal(got)
		}
	})
}
