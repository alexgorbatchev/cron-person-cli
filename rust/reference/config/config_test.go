package configreference

import (
	"encoding/base64"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	production "github.com/alexgorbatchev/cron-person-cli/internal/config"
)

func TestProductionConfigurationBoundaries(t *testing.T) {
	if !strings.Contains(Defaults(), `"retention_days":30`) {
		t.Fatal("default adapter did not expose production defaults")
	}
	for _, tc := range []struct {
		data, kind string
		fail       bool
	}{
		{"{}", "file", false}, {`{"history":{"max_run_mb":0}}`, "file", false},
		{"", "missing", false}, {"", "directory", true}, {"", "parent-file", true},
		{"", "bad", true}, {"invalid JSON", "file", true},
	} {
		_, err := LoadCase(base64.StdEncoding.EncodeToString([]byte(tc.data)), tc.kind)
		if (err != nil) != tc.fail {
			t.Fatalf("LoadCase(%q,%q): %v", tc.data, tc.kind, err)
		}
	}
	if _, err := LoadCase("!", "file"); err == nil {
		t.Fatal("invalid transport accepted")
	}
}

func TestNativeUnixPathsPreserveBytes(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("Unix filename byte contract")
	}
	path := filepath.Join(t.TempDir(), "config-\xff")
	if err := os.Mkdir(path, 0o700); err != nil {
		t.Fatal(err)
	}
	_, err := production.Load(path)
	if want := "reading config " + path + ": read " + path + ": is a directory"; err == nil || err.Error() != want {
		t.Fatalf("directory diagnostic = %v, want %q", err, want)
	}
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(`{"unknown":1}`), 0o600); err != nil {
		t.Fatal(err)
	}
	_, err = production.Load(path)
	if want := "parsing config " + path + `: json: unknown field "unknown"`; err == nil || err.Error() != want {
		t.Fatalf("parsing diagnostic = %v, want %q", err, want)
	}
	got, err := DefaultPathCase(path, "", false)
	if err != nil || got != filepath.Join(path, "cron-person", "config.json") {
		t.Fatalf("default native path = %q, %v", got, err)
	}
}

func TestProductionPathEnvironmentIsRestored(t *testing.T) {
	key := "HOME"
	if runtime.GOOS == "windows" {
		key = "USERPROFILE"
	}
	home := t.TempDir()
	t.Setenv(key, home)
	t.Setenv("XDG_CONFIG_HOME", "original")
	for _, present := range []bool{true, false} {
		_, err := DefaultPathCase("", home, present)
		if (err != nil) == present {
			t.Fatalf("present=%v: %v", present, err)
		}
		if os.Getenv(key) != home || os.Getenv("XDG_CONFIG_HOME") != "original" {
			t.Fatal("reference changed parent environment")
		}
	}
	if _, err := DefaultPathCase("bad\x00xdg", home, true); err == nil {
		t.Fatal("invalid environment accepted")
	}
}

func TestAbsentEnvironmentIsRestored(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", "restore-on-test-exit")
	if err := os.Unsetenv("XDG_CONFIG_HOME"); err != nil {
		t.Fatal(err)
	}
	if _, err := DefaultPathCase("/explicit", t.TempDir(), true); err != nil {
		t.Fatal(err)
	}
	if _, exists := os.LookupEnv("XDG_CONFIG_HOME"); exists {
		t.Fatal("absent environment became present")
	}
}

func TestTemporaryDirectoryFailureIsReported(t *testing.T) {
	key := "TMPDIR"
	if runtime.GOOS == "windows" {
		key = "TMP"
	}
	t.Setenv(key, filepath.Join(t.TempDir(), "missing-parent"))
	if _, err := LoadCase("", "missing"); err == nil {
		t.Fatal("temporary directory failure was discarded")
	}
}
