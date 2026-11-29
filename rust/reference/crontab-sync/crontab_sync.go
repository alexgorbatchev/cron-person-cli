// Package crontabsyncreference observes the actual production crontab integration.
package crontabsyncreference

import (
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
	"github.com/alexgorbatchev/cron-person-cli/internal/crontab"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
)

type task struct {
	Schedule string `json:"schedule"`
	Command  string `json:"command"`
}
type directory struct {
	Dir      string `json:"dir"`
	Path     string `json:"path"`
	Tasks    []task `json:"tasks"`
	Content  string `json:"content"`
	Mutation string `json:"mutation"`
}
type specification struct {
	Operation   string      `json:"operation"`
	Bin         *string     `json:"bin"`
	Store       *string     `json:"store"`
	Config      *string     `json:"config"`
	Directories []directory `json:"directories"`
	Existing    string      `json:"existing"`
	ReadError   string      `json:"read_error"`
	WriteError  string      `json:"write_error"`
	Missing     bool        `json:"missing"`
	LockFault   string      `json:"lock_fault"`
	StoreFault  string      `json:"store_fault"`
	CwdGone     bool        `json:"cwd_gone"`
}
type skipped struct {
	Dir    string `json:"dir"`
	Status string `json:"status"`
	Error  string `json:"error"`
}
type observation struct {
	Block   string    `json:"block"`
	Count   int       `json:"count"`
	Skipped []skipped `json:"skipped"`
	Error   string    `json:"error"`
	Errno   int       `json:"errno"`
	Content string    `json:"content"`
	Calls   string    `json:"calls"`
	Lock    bool      `json:"lock"`
}

var scenarioMu sync.Mutex

//go:embed crontab.sh
var fixture []byte

func decode(value string) (string, error) {
	data, err := hex.DecodeString(value)
	return string(data), err
}
func pathValue(value *string, fallback, root string) (string, error) {
	if value == nil {
		return fallback, nil
	}
	decoded, err := decode(*value)
	return strings.ReplaceAll(decoded, "{ROOT}", root), err
}
func write(path, content string) error { return os.WriteFile(path, []byte(content), 0o600) }

// Scenario constructs isolated inputs and calls only the production entry points.
// Every path and string field is hexadecimal, retaining invalid UTF-8 in Go strings.
func Scenario(input string) (result string, resultErr error) {
	scenarioMu.Lock()
	defer scenarioMu.Unlock()
	var spec specification
	if err := json.Unmarshal([]byte(input), &spec); err != nil {
		return "", err
	}
	root, err := os.MkdirTemp("", "crontab-sync-reference-")
	if err != nil {
		return "", err
	}
	// Invocation-owned fixture roots are not part of the observed API contract.
	defer func() {
		if resultErr != nil {
			resultErr = errors.New(strings.ReplaceAll(resultErr.Error(), root, "{ROOT}"))
		}
	}()
	defer func() { resultErr = errors.Join(resultErr, os.RemoveAll(root)) }()
	previous, err := os.Getwd()
	if err != nil {
		return "", err
	}
	if err := os.Chdir(root); err != nil {
		return "", err
	}
	defer func() { resultErr = errors.Join(resultErr, os.Chdir(previous)) }()
	bin, err := pathValue(spec.Bin, "/opt/cron-person", root)
	if err != nil {
		return "", err
	}
	state, err := pathValue(spec.Store, filepath.Join(root, "state", "allowed.json"), root)
	if err != nil {
		return "", err
	}
	config, err := pathValue(spec.Config, filepath.Join(root, "config.json"), root)
	if err != nil {
		return "", err
	}
	normalize := func(value string) string {
		value = strings.ReplaceAll(value, root, "{ROOT}")
		if bin == "" {
			if exe, err := os.Executable(); err == nil {
				value = strings.ReplaceAll(value, exe, "{EXE}")
			}
		}
		return hex.EncodeToString([]byte(value))
	}
	obs := observation{Skipped: []skipped{}}
	var callErr error
	if spec.Operation == "generate" || spec.Operation == "" {
		dirs := []store.Directory{}
		for _, value := range spec.Directories {
			dir, err := pathValue(&value.Dir, "", root)
			if err != nil {
				return "", err
			}
			path, err := pathValue(&value.Path, "", root)
			if err != nil {
				return "", err
			}
			parsed := &cronrc.File{Tasks: []cronrc.Task{}}
			for _, value := range value.Tasks {
				schedule, err := decode(value.Schedule)
				if err != nil {
					return "", err
				}
				command, err := decode(value.Command)
				if err != nil {
					return "", err
				}
				parsed.Tasks = append(parsed.Tasks, cronrc.Task{Schedule: schedule, Command: command})
			}
			dirs = append(dirs, store.Directory{Record: store.Record{Dir: dir, Path: path}, File: parsed})
		}
		if spec.CwdGone {
			cwd := filepath.Join(root, "gone")
			if err := os.Mkdir(cwd, 0o700); err != nil {
				return "", err
			}
			if err := os.Chdir(cwd); err != nil {
				return "", err
			}
			if err := os.Remove(cwd); err != nil {
				return "", err
			}
		}
		block, err := crontab.GenerateBlock(dirs, crontab.Invocation{Bin: bin, Store: state, Config: config})
		obs.Block, callErr = normalize(block), err
	} else {
		var scheduled []store.Skipped
		st, err := store.NewStore(state)
		if err != nil {
			return "", err
		}
		for _, value := range spec.Directories {
			name, err := decode(value.Dir)
			if err != nil {
				return "", err
			}
			dir := filepath.Join(root, "projects", name)
			content, err := decode(value.Content)
			if err != nil {
				return "", err
			}
			path := filepath.Join(dir, ".cronrc")
			if err := os.MkdirAll(dir, 0o700); err != nil {
				return "", err
			}
			if err := write(path, content); err != nil {
				return "", err
			}
			if _, err := st.Allow(dir); err != nil {
				return "", err
			}
			switch value.Mutation {
			case "changed":
				err = write(path, content+"# changed\n")
			case "missing":
				err = os.Remove(path)
			case "orphan":
				err = os.RemoveAll(dir)
			case "directory":
				err = errors.Join(os.Remove(path), os.Mkdir(path, 0o700))
			case "denied":
				err = st.Deny(dir)
			case "":
			default:
				err = fmt.Errorf("unknown fixture mutation %q", value.Mutation)
			}
			if err != nil {
				return "", err
			}
		}
		stateDir := filepath.Dir(st.Path())
		if err := os.MkdirAll(stateDir, 0o755); err != nil {
			return "", err
		}
		switch spec.StoreFault {
		case "missing":
			err = os.Remove(st.Path())
		case "directory":
			err = errors.Join(os.Remove(st.Path()), os.Mkdir(st.Path(), 0o700))
		case "json":
			err = write(st.Path(), "{")
		case "":
		default:
			err = fmt.Errorf("unknown fixture store fault %q", spec.StoreFault)
		}
		if err != nil {
			return "", err
		}
		switch spec.LockFault {
		case "directory":
			err = os.Mkdir(filepath.Join(stateDir, "crontab.lock"), 0o700)
		case "parent_file":
			err = errors.Join(os.RemoveAll(stateDir), write(stateDir, "blocked"))
		case "":
		default:
			err = fmt.Errorf("unknown fixture lock fault %q", spec.LockFault)
		}
		if err != nil {
			return "", err
		}
		crontabPath := filepath.Join(root, "table")
		existing, err := decode(spec.Existing)
		if err != nil {
			return "", err
		}
		if !spec.Missing {
			if err := write(crontabPath, existing); err != nil {
				return "", err
			}
		}
		binDir := filepath.Join(root, "bin")
		if err := os.Mkdir(binDir, 0o700); err != nil {
			return "", err
		}
		if err := os.WriteFile(filepath.Join(binDir, "crontab"), fixture, 0o700); err != nil {
			return "", err
		}
		values := map[string]string{"PATH": binDir, "TEST_CRONTAB_FILE": crontabPath, "TEST_CRONTAB_READ_ERROR": spec.ReadError, "TEST_CRONTAB_WRITE_ERROR": spec.WriteError, "TEST_CRONTAB_READ_BARRIER": ""}
		for key, value := range values {
			previous, present := os.LookupEnv(key)
			if err := os.Setenv(key, value); err != nil {
				return "", err
			}
			defer func() {
				var err error
				if present {
					err = os.Setenv(key, previous)
				} else {
					err = os.Unsetenv(key)
				}
				resultErr = errors.Join(resultErr, err)
			}()
		}
		switch spec.Operation {
		case "preview":
			var block string
			block, obs.Count, scheduled, callErr = crontab.Preview(st, bin, config)
			obs.Block = normalize(block)
		case "sync":
			obs.Count, scheduled, callErr = crontab.Sync(st, bin, config)
		case "uninstall":
			callErr = crontab.Uninstall(stateDir)
		default:
			return "", fmt.Errorf("unknown operation %q", spec.Operation)
		}
		for _, skip := range scheduled {
			obs.Skipped = append(obs.Skipped, skipped{normalize(skip.Record.Dir), string(skip.Status), normalize(skip.Problem.Error())})
		}
		content, err := os.ReadFile(crontabPath)
		if err != nil && !os.IsNotExist(err) {
			return "", err
		}
		calls, err := os.ReadFile(crontabPath + ".calls")
		if err != nil && !os.IsNotExist(err) {
			return "", err
		}
		obs.Content, obs.Calls = normalize(string(content)), normalize(string(calls))
		_, err = os.Stat(filepath.Join(stateDir, "crontab.lock"))
		obs.Lock = err == nil
	}
	if callErr != nil {
		obs.Error = normalize(callErr.Error())
		var errno syscall.Errno
		if errors.As(callErr, &errno) {
			obs.Errno = int(errno)
		}
	}
	encoded, err := json.Marshal(obs)
	return string(encoded), err
}
