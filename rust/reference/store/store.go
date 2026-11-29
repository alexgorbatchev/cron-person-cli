// Package storereference is a data-only characterization boundary around the
// production authorization store. It is never part of the shipped runtime.
package storereference

import (
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/alexgorbatchev/cron-person-cli/internal/cronrc"
	"github.com/alexgorbatchev/cron-person-cli/internal/store"
)

var scenarioMu sync.Mutex

type Step struct {
	Op   string `json:"op"`
	Path string `json:"path"`
	Data string `json:"data"`
	Mode uint32 `json:"mode"`
}
type Spec struct {
	Path  string `json:"path"`
	Steps []Step `json:"steps"`
}

// Scenario executes fixture actions and calls the actual production methods.
func Scenario(input string) (string, error) {
	scenarioMu.Lock()
	defer scenarioMu.Unlock()
	var spec Spec
	if err := json.Unmarshal([]byte(input), &spec); err != nil {
		return "", fmt.Errorf("scenario input: %w", err)
	}
	root, err := os.MkdirTemp("", "rust-store-reference-")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(root)
	root, err = filepath.EvalSymlinks(root)
	if err != nil {
		return "", err
	}
	cwd, err := os.Getwd()
	if err != nil {
		return "", err
	}
	defer os.Chdir(cwd)
	if err := os.Chdir(root); err != nil {
		return "", err
	}
	for _, name := range []string{"HOME", "USERPROFILE", "XDG_STATE_HOME", "PATH"} {
		old, present := os.LookupEnv(name)
		defer func() {
			if present {
				_ = os.Setenv(name, old)
			} else {
				_ = os.Unsetenv(name)
			}
		}()
		if err := os.Setenv(name, root); err != nil {
			return "", err
		}
	}
	expand := func(value string) string { return strings.ReplaceAll(value, "$ROOT", root) }
	quotedRoot, err := json.Marshal(root)
	if err != nil {
		return "", err
	}
	expandJSON := func(value string) string {
		return strings.ReplaceAll(value, "$ROOT", string(quotedRoot[1:len(quotedRoot)-1]))
	}
	path := expand(spec.Path)
	if path == "" {
		path = "state/allowed.json"
	}
	var st *store.Store
	results := []any{}
	var generatedTimes []string
	for _, step := range spec.Steps {
		p, data := expand(step.Path), expand(step.Data)
		mode := os.FileMode(step.Mode)
		if mode == 0 {
			mode = 0o600
		}
		var value any
		var callErr error
		switch step.Op {
		case "new":
			st, callErr = store.NewStore(path)
		case "default":
			value, callErr = store.DefaultStorePath()
		case "env":
			callErr = os.Setenv(step.Path, data)
		case "mkdir":
			callErr = os.MkdirAll(p, mode)
		case "write", "replace":
			var bytes []byte
			bytes, callErr = hex.DecodeString(data)
			if callErr == nil {
				if step.Op == "replace" {
					bytes = []byte(expandJSON(string(bytes)))
					callErr = os.WriteFile(p+".replacement", bytes, mode)
					if callErr == nil {
						callErr = os.Rename(p+".replacement", p)
					}
				} else {
					callErr = os.WriteFile(p, bytes, mode)
				}
			}
		case "text":
			callErr = os.WriteFile(p, []byte(expandJSON(step.Data)), mode)
		case "chmod":
			callErr = os.Chmod(p, os.FileMode(step.Mode))
		case "remove":
			callErr = os.Remove(p)
		case "symlink":
			callErr = os.Symlink(data, p)
		case "chdir":
			callErr = os.Chdir(p)
		case "path", "get", "list", "allow", "deny", "status", "inspect", "all", "schedulable":
			if st == nil {
				callErr = fmt.Errorf("scenario has no store")
				break
			}
			switch step.Op {
			case "path":
				value = st.Path()
			case "get":
				var rec *store.Record
				var found bool
				rec, found, callErr = st.Get(p)
				value = map[string]any{"record": rec, "found": found}
			case "list":
				value, callErr = st.List()
			case "allow":
				var rec *store.Record
				rec, callErr = st.Allow(p)
				if callErr == nil {
					generatedTimes = append(generatedTimes, rec.AllowedAt.Format(time.RFC3339Nano))
				}
				value = rec
			case "deny":
				callErr = st.Deny(p)
			case "status", "inspect":
				var status store.DirStatus
				var rec *store.Record
				var snapshot []byte
				if step.Op == "status" {
					status, rec, callErr = st.Status(p)
				} else {
					status, rec, snapshot, callErr = st.Inspect(p)
				}
				value = map[string]any{"status": status, "record": rec, "snapshot": snapshotValue(snapshot)}
			case "all":
				var inspections []store.Inspection
				inspections, callErr = st.InspectAll()
				if callErr == nil {
					items := []any{}
					for _, in := range inspections {
						items = append(items, map[string]any{"record": in.Record, "status": in.Status, "snapshot": snapshotValue(in.Snapshot), "error": errorValue(in.Err)})
					}
					value = items
				}
			case "schedulable":
				var ready []store.Directory
				var skipped []store.Skipped
				ready, skipped, callErr = st.Schedulable()
				if callErr == nil {
					directories, omissions := []any{}, []any{}
					for _, entry := range ready {
						directories = append(directories, map[string]any{"record": entry.Record, "file": fileValue(entry.File)})
					}
					for _, entry := range skipped {
						omissions = append(omissions, map[string]any{"record": entry.Record, "status": entry.Status, "problem": errorValue(entry.Problem)})
					}
					value = map[string]any{"ready": directories, "skipped": omissions}
				}
			}
		case "disk":
			bytes, e := os.ReadFile(p)
			if e != nil {
				callErr = e
				break
			}
			info, e := os.Stat(p)
			if e != nil {
				callErr = e
				break
			}
			value = map[string]any{"bytes": strings.ReplaceAll(string(bytes), root, "$ROOT"), "mode": info.Mode().Perm()}
		case "entries":
			entries, e := os.ReadDir(p)
			callErr = e
			if e == nil {
				names := []string{}
				for _, entry := range entries {
					names = append(names, entry.Name())
				}
				value = names
			}
		default:
			callErr = fmt.Errorf("unknown scenario action %q", step.Op)
		}
		results = append(results, map[string]any{"op": step.Op, "value": value, "error": errorValue(callErr)})
	}
	encoded, err := json.Marshal(results)
	if err != nil {
		return "", err
	}
	// JSON escaping must be applied before replacing paths in encoded output.
	result := normalizeFixtureRoot(string(encoded), root)
	// Only timestamps returned by successful real Allow calls are variable.
	// Fixture timestamps retain their exact bytes, including in persisted JSON.
	for _, timestamp := range generatedTimes {
		result = strings.ReplaceAll(result, timestamp, "<allowed-at>")
	}
	return regexp.MustCompile(`allowed\.json\.[0-9]+\.tmp`).ReplaceAllString(result, "allowed.json.<random>.tmp"), nil
}

// Roots can appear inside persisted JSON or quoted diagnostics nested in JSON replies.
func normalizeFixtureRoot(value, root string) string {
	forms := []string{root}
	for range 3 {
		quoted, _ := json.Marshal(forms[len(forms)-1])
		forms = append(forms, string(quoted[1:len(quoted)-1]))
	}
	for i := len(forms) - 1; i >= 0; i-- {
		value = strings.ReplaceAll(value, forms[i], "$ROOT")
	}
	return value
}

func snapshotValue(data []byte) any {
	if data == nil {
		return nil
	}
	return map[string]any{"hex": hex.EncodeToString(data), "hash": cronrc.ComputeHash(data)}
}

// Hex preserves Go byte strings instead of conflating invalid UTF-8 with U+FFFD.
func fileValue(file *cronrc.File) any {
	environment := map[string]string{}
	for key, value := range file.Env {
		environment[key] = hex.EncodeToString([]byte(value))
	}
	tasks := []any{}
	for _, task := range file.Tasks {
		tasks = append(tasks, map[string]any{"line_number": task.LineNumber,
			"schedule": hex.EncodeToString([]byte(task.Schedule)),
			"command":  hex.EncodeToString([]byte(task.Command)), "raw": hex.EncodeToString([]byte(task.Raw))})
	}
	return map[string]any{"path": file.Path, "dir": file.Dir, "hash": file.Hash, "env": environment, "tasks": tasks}
}
func errorValue(err error) any {
	if err == nil {
		return nil
	}
	return err.Error()
}
