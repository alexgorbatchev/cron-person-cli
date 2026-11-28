// Package cronrcreference exposes data-only boundaries around production cronrc APIs.
package cronrcreference

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
)

// Describe calls the complete production normalization/description pipeline.
func Describe(schedule string) (string, error) {
	return cronrc.DescribeSchedule(schedule)
}

// FileCase invokes actual raw read, ParseFile and discovery against an owned fixture.
func FileCase(content, kind string) (string, error) {
	data, err := base64.StdEncoding.DecodeString(content)
	if err != nil {
		return "", fmt.Errorf("invalid content base64")
	}
	root, err := os.MkdirTemp("", "cronrc-reference-")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(root)
	if err := os.WriteFile(filepath.Join(root, ".cronrc"), []byte("@daily true\n"), 0600); err != nil {
		return "", err
	}
	nested := filepath.Join(root, "nested")
	if err := os.Mkdir(nested, 0700); err != nil {
		return "", err
	}
	path := filepath.Join(nested, ".cronrc")
	switch kind {
	case "file":
		err = os.WriteFile(path, data, 0600)
	case "directory":
		err = os.Mkdir(path, 0700)
	case "symlink":
		err = os.WriteFile(filepath.Join(root, "target"), data, 0600)
		if err == nil {
			err = os.Symlink(filepath.Join(root, "target"), path)
		}
	case "missing":
	default:
		return "", fmt.Errorf("invalid fixture kind")
	}
	if err != nil {
		return "", err
	}
	normalize := func(err error) string {
		if err == nil {
			return ""
		}
		return strings.ReplaceAll(err.Error(), root, "<fixture>")
	}
	read, readErr := cronrc.ReadFile(path)
	f, parseErr := cronrc.ParseFile(path)
	hash := ""
	if f != nil {
		hash = f.Hash
	}
	found, findErr := cronrc.FindCronrc(nested)
	if findErr != nil {
		return "", findErr
	}
	value := struct {
		Data       string `json:"data"`
		ReadError  string `json:"read_error"`
		ParseError string `json:"parse_error"`
		Hash       string `json:"hash"`
		Found      string `json:"found"`
	}{base64.StdEncoding.EncodeToString(read), normalize(readErr), normalize(parseErr), hash, strings.ReplaceAll(found, root, "<fixture>")}
	out, err := json.Marshal(value)
	return string(out), err
}

// Hash hashes original bytes; base64 preserves invalid UTF-8 in Go strings.
func Hash(content string) (string, error) {
	data, err := base64.StdEncoding.DecodeString(content)
	if err != nil {
		return "", fmt.Errorf("invalid content base64")
	}
	return cronrc.ComputeHash(data), nil
}

// ParseBytes calls the real reader parser and returns a lossless JSON document.
func ParseBytes(content string) (string, error) {
	data, err := base64.StdEncoding.DecodeString(content)
	if err != nil {
		return "", fmt.Errorf("invalid content base64")
	}
	f, err := cronrc.Parse(bytes.NewReader(data), "/cronrc-reference/.cronrc")
	if err != nil {
		return "", err
	}
	// Paths are fixed fixture identity; task/env byte values are losslessly encoded.
	type task struct {
		Line     int    `json:"line"`
		Schedule string `json:"schedule"`
		Command  string `json:"command"`
		Raw      string `json:"raw"`
	}
	tasks := make([]task, 0, len(f.Tasks))
	enc := func(s string) string { return base64.StdEncoding.EncodeToString([]byte(s)) }
	env := make(map[string]string)
	for k, v := range f.Env {
		env[k] = enc(v)
	}
	for _, t := range f.Tasks {
		tasks = append(tasks, task{t.LineNumber, enc(t.Schedule), enc(t.Command), enc(t.Raw)})
	}
	value := struct {
		Hash  string            `json:"hash"`
		Env   map[string]string `json:"env"`
		Tasks []task            `json:"tasks"`
	}{f.Hash, env, tasks}
	out, err := json.Marshal(value)
	return string(out), err
}
