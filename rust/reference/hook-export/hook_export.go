// Package hookexport provides test-only filesystem scenarios around the production hook.
package hookexport

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"syscall"

	"github.com/alexgorbatchev/cron-person-cli/internal/hook"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
)

type scenario struct {
	Agent      bool   `json:"agent"`
	Path       string `json:"path"`
	Start      string `json:"start"`
	Content    string `json:"content"`
	Approve    bool   `json:"approve"`
	Entry      string `json:"entry"`
	Mutation   string `json:"mutation"`
	Home       string `json:"home"`
	Writer     string `json:"writer"`
	NoFile     bool   `json:"no_file"`
	Relative   bool   `json:"relative"`
	RemovedCwd bool   `json:"removed_cwd"`
}
type observation struct {
	Output         string `json:"output"`
	Error          string `json:"error"`
	Errno          int    `json:"errno"`
	Calls          int    `json:"calls"`
	StoreUnchanged bool   `json:"store_unchanged"`
	LockUnchanged  bool   `json:"lock_unchanged"`
}

var writerFailure = errors.New("hook writer failed")

type sink struct {
	bytes.Buffer
	mode  string
	calls int
	file  *os.File
}

func (s *sink) Write(p []byte) (int, error) {
	s.calls++
	switch s.mode {
	case "fail":
		return 0, writerFailure
	case "partial":
		n, err := s.Buffer.Write(p[:7])
		if err != nil {
			return n, err
		}
		return n, writerFailure
	case "short":
		return s.Buffer.Write(p[:7])
	case "zero":
		return 0, nil
	case "file", "closed":
		return s.file.Write(p)
	default:
		return s.Buffer.Write(p)
	}
}
func decode(value, fallback string) (string, error) {
	if value == "" {
		return fallback, nil
	}
	b, err := hex.DecodeString(value)
	if err != nil {
		return "", errors.New("invalid scenario hex")
	}
	return string(b), nil
}
func snapshot(path string) []byte {
	b, err := os.ReadFile(path)
	if err != nil {
		return []byte(err.Error())
	}
	return b
}

// Scenario invokes real Store construction/approval and HandleHookExport. The
// input describes effects to perform, never an expected status or warning.
func Scenario(input string) (result string, resultErr error) {
	var in scenario
	if err := json.Unmarshal([]byte(input), &in); err != nil {
		return "", errors.New("invalid scenario")
	}
	rel, err := decode(in.Path, "app")
	if err != nil {
		return "", err
	}
	start, err := decode(in.Start, filepath.Join(rel, "sub", "nested"))
	if err != nil {
		return "", err
	}
	content, err := decode(in.Content, "@hourly echo original\n")
	if err != nil {
		return "", err
	}
	root, err := os.MkdirTemp("", "hook-export-")
	if err != nil {
		return "", err
	}
	defer func() {
		if resultErr != nil {
			resultErr = errors.New(strings.ReplaceAll(resultErr.Error(), root, "{ROOT}"))
		}
	}()
	defer func() { resultErr = errors.Join(resultErr, os.RemoveAll(root)) }()
	cwd, err := os.Getwd()
	if err != nil {
		return "", err
	}
	defer func() { resultErr = errors.Join(resultErr, os.Chdir(cwd)) }()
	homeKey := "HOME"
	if os.PathSeparator == '\\' {
		homeKey = "USERPROFILE"
	}
	oldHome, hadHome := os.LookupEnv(homeKey)
	defer func() {
		var err error
		if hadHome {
			err = os.Setenv(homeKey, oldHome)
		} else {
			err = os.Unsetenv(homeKey)
		}
		resultErr = errors.Join(resultErr, err)
	}()
	home := root
	switch in.Home {
	case "unset":
		home = ""
	case "unclean":
		home = root + "/unused/.."
	case "prefix":
		home = root + "/ap"
	case "foreign":
		home = root + "/elsewhere"
	case "slash":
		home = string(filepath.Separator)
	}
	if err := os.Setenv(homeKey, home); err != nil {
		return "", err
	}
	dir := filepath.Join(root, rel)
	if err := os.MkdirAll(filepath.Join(root, start), 0o755); err != nil && !bytes.Contains([]byte(start), []byte{0}) {
		return "", err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return "", err
	}
	cron := filepath.Join(dir, ".cronrc")
	if !in.NoFile {
		if err := os.WriteFile(filepath.Join(root, ".cronrc"), []byte("@daily echo fence\n"), 0o600); err != nil {
			return "", err
		}
	} else {
		for p := filepath.Dir(root); ; p = filepath.Dir(p) {
			candidate := filepath.Join(p, ".cronrc")
			if _, err := os.Stat(candidate); err == nil {
				return "", fmt.Errorf("no-file fixture blocked by ancestor %s", candidate)
			} else if !os.IsNotExist(err) {
				return "", err
			}
			if filepath.Dir(p) == p {
				break
			}
		}
	}
	if !in.NoFile && in.Entry != "missing" {
		switch in.Entry {
		case "directory":
			err = os.Mkdir(cron, 0o755)
		case "symlink":
			target := filepath.Join(root, "target")
			err = os.WriteFile(target, []byte(content), 0o600)
			if err == nil {
				err = os.Symlink(target, cron)
			}
		case "broken":
			err = os.Symlink(filepath.Join(root, "absent"), cron)
		default:
			err = os.WriteFile(cron, []byte(content), 0o600)
		}
		if err != nil {
			return "", err
		}
	}
	state := filepath.Join(root, "allowed.json")
	st, err := store.NewStore(state)
	if err != nil {
		return "", err
	}
	if !in.NoFile {
		if _, err := st.Allow(root); err != nil {
			return "", err
		}
	}
	if in.Approve {
		if _, err := st.Allow(dir); err != nil {
			return "", err
		}
	}
	switch in.Mutation {
	case "changed":
		err = os.WriteFile(cron, []byte("@daily echo changed\r\n"), 0o600)
	case "remove":
		err = os.Remove(cron)
	case "oversize":
		err = os.WriteFile(cron, bytes.Repeat([]byte{'x'}, (1<<20)+1), 0o600)
	case "store-invalid":
		err = os.WriteFile(state, []byte("not json"), 0o600)
	case "store-remove":
		err = os.Remove(state)
	case "store-directory", "store-loop":
		err = os.Remove(state)
		if err == nil {
			if in.Mutation == "store-directory" {
				err = os.Mkdir(state, 0o755)
			} else {
				err = os.Symlink(state, state)
			}
		}
	}
	if err != nil {
		return "", err
	}
	out := &sink{mode: in.Writer}
	outputFile := filepath.Join(root, "warning")
	if in.Writer == "file" || in.Writer == "closed" {
		out.file, err = os.Create(outputFile)
		if err != nil {
			return "", err
		}
		if in.Writer == "closed" {
			if err := out.file.Close(); err != nil {
				return "", err
			}
		} else {
			defer func() { resultErr = errors.Join(resultErr, out.file.Close()) }()
		}
	}
	if in.Relative {
		if err := os.Chdir(root); err != nil {
			return "", err
		}
	} else {
		start = filepath.Join(root, start)
	}
	if in.RemovedCwd {
		gone := filepath.Join(root, "gone")
		if err := os.Mkdir(gone, 0o755); err != nil {
			return "", err
		}
		if err := os.Chdir(gone); err != nil {
			return "", err
		}
		if err := os.Remove(gone); err != nil {
			return "", err
		}
		start = "."
	}
	before := snapshot(state)
	_, lockBefore := os.Stat(state + ".lock")
	hookErr := hook.HandleHookExport(st, start, in.Agent, out)
	_, lockAfter := os.Stat(state + ".lock")
	output := out.Bytes()
	if out.file != nil {
		output, err = os.ReadFile(outputFile)
		if err != nil {
			return "", err
		}
	}
	normalize := func(b []byte) string { return hex.EncodeToString(bytes.ReplaceAll(b, []byte(root), []byte("{ROOT}"))) }
	obs := observation{Output: normalize(output), Calls: out.calls, StoreUnchanged: bytes.Equal(before, snapshot(state)), LockUnchanged: errors.Is(lockBefore, os.ErrNotExist) == errors.Is(lockAfter, os.ErrNotExist)}
	if hookErr != nil {
		obs.Error = normalize([]byte(hookErr.Error()))
		var errno syscall.Errno
		if errors.As(hookErr, &errno) {
			obs.Errno = int(errno)
		}
	}
	b, err := json.Marshal(obs)
	return string(b), err
}

var _ io.Writer = (*sink)(nil)
