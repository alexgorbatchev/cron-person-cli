// Package verifiersdk supplies input-only fixtures to the migration bridge.
package verifiersdk

import (
	"bytes"
	"fmt"
	"os"
	"os/exec"
)

// Scenario runs the actual managed Go probe through the real fixture controller.
func Scenario(input string) (string, error) {
	if input == "" {
		return "", fmt.Errorf("verifier input is required")
	}
	helper := os.Getenv("VERIFIER_SDK_FIXTURE")
	if helper == "" || os.Getenv("VERIFIER_GO_REFERENCE") == "" {
		return "", fmt.Errorf("verifier fixture and managed reference are required")
	}
	command := exec.Command("uv", "run", "--offline", "--no-project", "--no-python-downloads",
		"python", "-B", helper, "--kind", "go")
	command.Stdin = bytes.NewBufferString(input)
	var stderr bytes.Buffer
	command.Stderr = &stderr
	output, err := command.Output()
	if err != nil {
		return "", fmt.Errorf("verifier fixture: %w: %s", err, stderr.Bytes())
	}
	return string(output), nil
}
