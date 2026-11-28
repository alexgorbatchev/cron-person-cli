// Package configreference exposes the production configuration API to parity checks.
package configreference

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"

	"github.com/alexgorbatchev/cron-person-cli/internal/config"
)

var envMu sync.Mutex

func result(cfg config.Config) string {
	r := cfg.History.Retention()
	data, err := json.Marshal(struct {
		Config config.Config `json:"config"`
		Output int64         `json:"output"`
		Age    int64         `json:"age"`
		Size   int64         `json:"size"`
	}{cfg, cfg.History.MaxOutputBytes(), int64(r.MaxAge), r.MaxBytes})
	if err != nil {
		panic(err) // All fields are concrete integers and structs; JSON encoding cannot fail.
	}
	return string(data)
}

// Defaults returns the actual defaults and their computed limits.
func Defaults() string { return result(config.Default()) }

// LoadCase reads an actual isolated file; only its invocation-dependent filename is normalized.
func LoadCase(data string, kind string) (value string, err error) {
	bytes, err := base64.StdEncoding.DecodeString(data)
	if err != nil {
		return "", errors.New("invalid data base64")
	}
	dir, err := os.MkdirTemp("", "cron-person-config-reference-")
	if err != nil {
		return "", err
	}
	defer func() {
		if cleanupErr := os.RemoveAll(dir); cleanupErr != nil {
			err = errors.Join(err, cleanupErr)
		}
	}()
	path := filepath.Join(dir, "config.json")
	switch kind {
	case "file":
		err = os.WriteFile(path, bytes, 0o600)
	case "directory":
		err = os.Mkdir(path, 0o700)
	case "missing":
	case "parent-file":
		err = os.WriteFile(path, nil, 0o600)
		path = filepath.Join(path, "config.json")
	default:
		return "", errors.New("invalid file kind")
	}
	if err != nil {
		return "", err
	}
	cfg, err := config.Load(path)
	if err != nil {
		return "", errors.New(strings.ReplaceAll(err.Error(), path, "CONFIG"))
	}
	return result(cfg), nil
}

// DefaultPathCase calls DefaultPath with actual environment variables, restoring them afterward.
func DefaultPathCase(xdg string, home string, present bool) (value string, err error) {
	envMu.Lock()
	defer envMu.Unlock()
	homeKey := "HOME"
	if runtime.GOOS == "windows" {
		homeKey = "USERPROFILE"
	}
	for key, val := range map[string]string{"XDG_CONFIG_HOME": xdg, homeKey: home} {
		old, exists := os.LookupEnv(key)
		defer func() {
			var restoreErr error
			if exists {
				restoreErr = os.Setenv(key, old)
			} else {
				restoreErr = os.Unsetenv(key)
			}
			err = errors.Join(err, restoreErr)
		}()
		if key == homeKey && !present {
			err = os.Unsetenv(key)
		} else {
			err = os.Setenv(key, val)
		}
		if err != nil {
			return "", fmt.Errorf("invalid environment %s", key)
		}
	}
	return config.DefaultPath()
}
