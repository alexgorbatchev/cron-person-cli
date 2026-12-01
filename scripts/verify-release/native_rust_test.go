package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func testNativeRustReleaseAssets(t *testing.T, cfg goreleaserConfig, version string, assets []asset, want string) {
	t.Helper()
	path := os.Getenv("CRON_PERSON_RUST_RELEASE_VERIFIER")
	if path == "" {
		if os.Getenv("CRON_PERSON_REQUIRE_RUST_RELEASE_VERIFIER") == "1" {
			t.Fatal("native archive proof requires the Cargo-attributed Rust release verifier")
		}
		return
	}
	request, err := json.Marshal(map[string]any{
		"op": "assets", "version": version, "config": cfg, "assets": assets, "timeout_ms": 30000,
	})
	if err != nil {
		t.Fatal(err)
	}
	request = append(request, '\n')
	ctx, cancel := context.WithTimeout(t.Context(), 120*time.Second)
	defer cancel()
	command := exec.CommandContext(ctx, path)
	command.WaitDelay = 2 * time.Second
	command.Stdin = bytes.NewReader(request)
	var stdout, stderr bytes.Buffer
	command.Stdout, command.Stderr = &stdout, &stderr
	if directory := os.Getenv("CRON_PERSON_RUST_RELEASE_EVIDENCE"); directory != "" {
		if err := os.WriteFile(filepath.Join(directory, "rust-verifier-request.json"), request, 0o600); err != nil {
			t.Fatal(err)
		}
		for name, buffer := range map[string]*bytes.Buffer{"stdout": &stdout, "stderr": &stderr} {
			file, err := os.OpenFile(filepath.Join(directory, "rust-verifier."+name+".raw"), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(func() {
				if err := file.Close(); err != nil {
					t.Errorf("close native Rust verifier evidence: %v", err)
				}
			})
			writer := io.MultiWriter(file, buffer)
			if name == "stdout" {
				command.Stdout = writer
			} else {
				command.Stderr = writer
			}
		}
	}
	// The aggregate controller owns this test's session and every descendant.
	// Its bounded TERM/KILL cleanup also runs after successful verification.
	runErr := command.Run()
	output := stdout.Bytes()
	if runErr != nil || stderr.Len() != 0 {
		t.Fatalf("actual Rust release verifier: %v\nstdout: %q\nstderr: %q", runErr, output, &stderr)
	}
	if err := validateNativeRustReply(output, want); err != nil {
		t.Fatalf("actual Rust release verifier: %v\nraw reply: %q", err, output)
	}
	t.Logf("native-rust-release-assets: 13 actual assets, 12 archive aliases, 6 targets; exact Go output: %q", want)
}

func validateNativeRustReply(data []byte, want string) error {
	var reply struct {
		Error  *string         `json:"error"`
		Stdout *string         `json:"stdout"`
		Value  json.RawMessage `json:"value"`
	}
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&reply); err != nil {
		return fmt.Errorf("decode native verifier reply: %w", err)
	}
	if err := decoder.Decode(new(any)); err != io.EOF {
		return fmt.Errorf("native verifier returned trailing data: %v", err)
	}
	if reply.Error == nil || reply.Stdout == nil || string(reply.Value) != "null" {
		return fmt.Errorf("native verifier reply is missing required fields or has an unexpected value")
	}
	if *reply.Error != "" || *reply.Stdout != want {
		return fmt.Errorf("native verifier differs from the actual Go result: error=%q stdout=%q want=%q", *reply.Error, *reply.Stdout, want)
	}
	return nil
}

func TestNativeRustReply(t *testing.T) {
	for _, test := range []struct {
		name, data string
		valid      bool
	}{
		{"actual transport", "{\"error\":\"\",\"stdout\":\"checked\\n\",\"value\":null}\n", true},
		{"native diagnostic", `{"error":"archive corrupt","stdout":"checked\n","value":null}`, false},
		{"different output", `{"error":"","stdout":"other","value":null}`, false},
		{"missing diagnostic", `{"stdout":"checked\n","value":null}`, false},
		{"missing output", `{"error":"","value":null}`, false},
		{"missing value", `{"error":"","stdout":"checked\n"}`, false},
		{"unexpected value", `{"error":"","stdout":"checked\n","value":0}`, false},
		{"extra field", `{"error":"","stdout":"checked\n","value":null,"extra":true}`, false},
		{"second reply", "{\"error\":\"\",\"stdout\":\"checked\\n\",\"value\":null}\n{}", false},
		{"malformed", "{", false},
	} {
		t.Run(test.name, func(t *testing.T) {
			if err := validateNativeRustReply([]byte(test.data), "checked\n"); (err == nil) != test.valid {
				t.Fatalf("reply validation: %v; want valid=%v", err, test.valid)
			}
		})
	}
}
