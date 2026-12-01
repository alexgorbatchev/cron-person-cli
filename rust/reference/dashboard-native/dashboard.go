// Package dashboard records the real original dashboard through its executable.
package dashboard

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

type Request struct {
	Method  string            `json:"method"`
	Path    string            `json:"path"`
	Body    string            `json:"body"`
	Token   string            `json:"token"`
	Origin  string            `json:"origin"`
	Headers map[string]string `json:"headers"`
}
type Spec struct {
	Content  string    `json:"content"`
	Requests []Request `json:"requests"`
}
type Response struct {
	Status  int               `json:"status"`
	Headers map[string]string `json:"headers"`
	Body    string            `json:"body"`
}

// Fixture operations remain replaceable so failure cleanup is tested without races.
var makeTemp = os.MkdirTemp
var makeDir = os.Mkdir
var writeFile = os.WriteFile
var removeAll = os.RemoveAll

type logBuffer struct {
	mu   sync.Mutex
	data bytes.Buffer
}

func (b *logBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.data.Write(p)
}
func (b *logBuffer) String() string { b.mu.Lock(); defer b.mu.Unlock(); return b.data.String() }

func jsonStringContents(value string) (string, error) {
	quoted, err := json.Marshal(value)
	if err != nil {
		return "", err
	}
	return string(quoted[1 : len(quoted)-1]), nil
}

func fixtureBody(body, directory string) (string, error) {
	escaped, err := jsonStringContents(directory)
	return strings.ReplaceAll(body, "{dir}", escaped), err
}

func normalizeBody(body, root string) (string, error) {
	for _, suffix := range []string{"/project/.cronrc", "/project", "/allowed.json", ""} {
		path := root + filepath.FromSlash(suffix)
		escaped, err := jsonStringContents(path)
		if err != nil {
			return "", err
		}
		replacement := "[ROOT]" + suffix
		body = strings.ReplaceAll(strings.ReplaceAll(body, escaped, replacement), path, replacement)
	}
	return body, nil
}

// Scenario starts the actual Go CLI; no original handler is reproduced here.
func Scenario(input string) (result string, resultErr error) {
	var spec Spec
	if err := json.Unmarshal([]byte(input), &spec); err != nil {
		return "", err
	}
	root, err := makeTemp("", "dashboard-native-go-")
	if err != nil {
		return "", err
	}
	defer func() { resultErr = errors.Join(resultErr, removeAll(root)) }()
	dir := filepath.Join(root, "project")
	if err := makeDir(dir, 0o700); err != nil {
		return "", err
	}
	if err := writeFile(filepath.Join(dir, ".cronrc"), []byte(spec.Content), 0o600); err != nil {
		return "", err
	}
	executable := os.Getenv("DASHBOARD_GO_REFERENCE")
	if executable == "" {
		executable = filepath.Join(repoRoot(), "bin", "cron-person-go-reference")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, executable, "--store", filepath.Join(root, "allowed.json"), "dashboard", "--port", "0")
	var stderr logBuffer
	cmd.Stderr = &stderr
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return "", err
	}
	if err := cmd.Start(); err != nil {
		return "", err
	}
	defer func() {
		if cmd.Process != nil {
			_ = cmd.Process.Kill()
		}
		_ = cmd.Wait()
	}()
	line, err := bufio.NewReader(stdout).ReadString('\n')
	if err != nil {
		return "", fmt.Errorf("startup: %w: %s", err, stderr.String())
	}
	serverURL, token, found := strings.Cut(strings.TrimSpace(strings.TrimPrefix(line, "url: ")), "#")
	if !found {
		return "", fmt.Errorf("unexpected startup %q", line)
	}
	client := &http.Client{Timeout: 5 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	defer client.CloseIdleConnections()
	responses := make([]Response, 0, len(spec.Requests))
	for _, value := range spec.Requests {
		requestBody, err := fixtureBody(value.Body, dir)
		if err != nil {
			return "", err
		}
		path := strings.ReplaceAll(value.Path, "{dir}", url.QueryEscape(dir))
		r, err := http.NewRequestWithContext(ctx, value.Method, strings.TrimSuffix(serverURL, "/")+path, strings.NewReader(requestBody))
		if err != nil {
			return "", err
		}
		if value.Token == "valid" {
			value.Token = token
		}
		r.Header.Set("X-Dashboard-Token", value.Token)
		if value.Origin == "same" {
			value.Origin = strings.TrimSuffix(serverURL, "/")
		}
		r.Header.Set("Origin", value.Origin)
		for name, value := range value.Headers {
			r.Header.Set(name, value)
		}
		response, err := client.Do(r)
		if err != nil {
			return "", err
		}
		body, readErr := io.ReadAll(response.Body)
		closeErr := response.Body.Close()
		if err := errors.Join(readErr, closeErr); err != nil {
			return "", err
		}
		headers := make(map[string]string)
		for _, name := range []string{"Content-Type", "Cache-Control", "Content-Security-Policy", "Referrer-Policy", "X-Content-Type-Options", "Location", "Accept-Ranges", "Content-Range"} {
			if value := response.Header.Get(name); value != "" {
				headers[strings.ToLower(name)] = value
			}
		}
		normalized, err := normalizeBody(string(body), root)
		if err != nil {
			return "", err
		}
		responses = append(responses, Response{response.StatusCode, headers, normalized})
	}
	data, err := json.Marshal(responses)
	return string(data), err
}

func repoRoot() string {
	dir, err := os.Getwd()
	if err != nil {
		return "."
	}
	for {
		if _, err := os.Stat(filepath.Join(dir, "go.mod")); err == nil {
			return dir
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return "."
		}
		dir = parent
	}
}
