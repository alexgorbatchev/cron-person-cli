package main

import (
	"bytes"
	"debug/elf"
	"debug/macho"
	"debug/pe"
	"encoding/binary"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"
	"time"
)

// These synthetic objects exercise the parser contract, not release executability.
// Hosted qualification must additionally inspect and run actual linked artifacts.
func nativeFixture(t *testing.T, goos, goarch string) []byte {
	t.Helper()
	var data []byte
	switch goos {
	case "linux":
		data = make([]byte, 128)
		copy(data, elf.ELFMAG)
		data[4], data[5], data[6] = 2, 1, 1
		binary.LittleEndian.PutUint16(data[16:], uint16(elf.ET_EXEC))
		machine := elf.EM_X86_64
		if goarch == "arm64" {
			machine = elf.EM_AARCH64
		}
		binary.LittleEndian.PutUint16(data[18:], uint16(machine))
		binary.LittleEndian.PutUint32(data[20:], 1)
		binary.LittleEndian.PutUint64(data[24:], 0x400078)
		binary.LittleEndian.PutUint64(data[32:], 64)
		binary.LittleEndian.PutUint16(data[52:], 64)
		binary.LittleEndian.PutUint16(data[54:], 56)
		binary.LittleEndian.PutUint16(data[56:], 1)
		binary.LittleEndian.PutUint32(data[64:], uint32(elf.PT_LOAD))
		binary.LittleEndian.PutUint32(data[68:], uint32(elf.PF_R|elf.PF_X))
		binary.LittleEndian.PutUint64(data[80:], 0x400000)
		binary.LittleEndian.PutUint64(data[96:], uint64(len(data)))
		binary.LittleEndian.PutUint64(data[104:], uint64(len(data)))
	case "darwin":
		cpu := macho.CpuAmd64
		if goarch == "arm64" {
			cpu = macho.CpuArm64
		}
		data = make([]byte, 56)
		binary.LittleEndian.PutUint32(data, macho.Magic64)
		binary.LittleEndian.PutUint32(data[4:], uint32(cpu))
		binary.LittleEndian.PutUint32(data[12:], uint32(macho.TypeExec))
		binary.LittleEndian.PutUint32(data[16:], 1)
		binary.LittleEndian.PutUint32(data[20:], 24)
		binary.LittleEndian.PutUint32(data[32:], 0x32)
		binary.LittleEndian.PutUint32(data[36:], 24)
		binary.LittleEndian.PutUint32(data[40:], 1)
	case "windows":
		var buffer bytes.Buffer
		dos := make([]byte, 128)
		copy(dos, "MZ")
		binary.LittleEndian.PutUint32(dos[60:], uint32(len(dos)))
		buffer.Write(dos)
		buffer.WriteString("PE\x00\x00")
		machine := uint16(pe.IMAGE_FILE_MACHINE_AMD64)
		if goarch == "arm64" {
			machine = pe.IMAGE_FILE_MACHINE_ARM64
		}
		for _, value := range []any{
			pe.FileHeader{Machine: machine, SizeOfOptionalHeader: 240, Characteristics: pe.IMAGE_FILE_EXECUTABLE_IMAGE},
			pe.OptionalHeader64{Magic: 0x20b, Subsystem: pe.IMAGE_SUBSYSTEM_WINDOWS_CUI, NumberOfRvaAndSizes: 16},
		} {
			if err := binary.Write(&buffer, binary.LittleEndian, value); err != nil {
				t.Fatal(err)
			}
		}
		data = buffer.Bytes()
	default:
		t.Fatalf("unknown fixture OS %s", goos)
	}
	return append(data, nativeRecord(fixtureVersion, nativeTargets[goos+"/"+goarch].triple)...)
}

func nativeRecord(version, triple string) []byte {
	return []byte(nativeIdentityPrefix + version + "\x00" + triple + nativeIdentitySuffix)
}

func writeNativeFixture(t *testing.T, data []byte) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "cron-person")
	if err := os.WriteFile(path, data, 0o700); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestNativeSixTargets(t *testing.T) {
	for key := range nativeTargets {
		t.Run(key, func(t *testing.T) {
			goos, goarch, ok := strings.Cut(key, "/")
			if !ok {
				t.Fatal("target lacks separator")
			}
			path := writeNativeFixture(t, nativeFixture(t, goos, goarch))
			if err := checkBinary(path, fixtureVersion, goos, goarch); err != nil {
				t.Fatal(err)
			}
			if err := checkBinary(path, "9.9.9", goos, goarch); err == nil || !strings.Contains(err.Error(), "does not match version") {
				t.Fatalf("wrong version: %v", err)
			}
			otherArch := "arm64"
			if goarch == otherArch {
				otherArch = "amd64"
			}
			if err := checkBinary(path, fixtureVersion, goos, otherArch); err == nil || !strings.Contains(err.Error(), "built for "+key) {
				t.Fatalf("wrong object target: %v", err)
			}
		})
	}
}

func TestNativeIdentityRejections(t *testing.T) {
	triple := nativeTargets["linux/amd64"].triple
	valid := nativeRecord(fixtureVersion, triple)
	tests := []struct {
		name    string
		data    []byte
		version string
	}{
		{"missing", nil, fixtureVersion},
		{"duplicate", bytes.Repeat(valid, 2), fixtureVersion},
		{"missing terminator", []byte(nativeIdentityPrefix + fixtureVersion + "\x00" + triple), fixtureVersion},
		{"duplicate terminator", append(bytes.Clone(valid), []byte(nativeIdentitySuffix)...), fixtureVersion},
		{"early terminator", append([]byte(nativeIdentitySuffix), []byte(nativeIdentityPrefix)...), fixtureVersion},
		{"oversized", nativeRecord(strings.Repeat("x", maxNativeIdentityBytes), triple), fixtureVersion},
		{"non ASCII", nativeRecord("\xff", triple), fixtureVersion},
		{"extra field", nativeRecord(fixtureVersion, triple+"\x00extra"), fixtureVersion},
		{"wrong triple", nativeRecord(fixtureVersion, "aarch64-unknown-linux-musl"), fixtureVersion},
		{"empty version", valid, ""},
		{"leading zero version", nativeRecord("01.2.3", triple), "01.2.3"},
		{"leading zero prerelease", nativeRecord("1.2.3-01", triple), "1.2.3-01"},
		{"long version", valid, strings.Repeat("1", maxNativeVersionBytes) + ".0.0"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			if err := checkNativeIdentity(test.data, test.version, triple); err == nil {
				t.Fatal("invalid native identity accepted")
			}
		})
	}
	for _, version := range []string{"0.0.1", "1.2.3-rc.1+build.1", "999.0.0-dev--1.0.0+abc"} {
		if err := checkNativeIdentity(nativeRecord(version, triple), version, triple); err != nil {
			t.Fatalf("valid version %s: %v", version, err)
		}
	}
}

func TestNativeMalformedObjects(t *testing.T) {
	tests := []struct {
		name, goos string
		mutate     func([]byte) []byte
	}{
		{"ELF truncated", "linux", func(data []byte) []byte { return data[:30] }},
		{"ELF 32-bit", "linux", func(data []byte) []byte { data[4] = 1; return data }},
		{"ELF big endian", "linux", func(data []byte) []byte { data[5] = 2; return data }},
		{"ELF other OS", "linux", func(data []byte) []byte { data[7] = byte(elf.ELFOSABI_FREEBSD); return data }},
		{"ELF relocatable", "linux", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[16:], uint16(elf.ET_REL)); return data }},
		{"ELF machine", "linux", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[18:], uint16(elf.EM_ARM)); return data }},
		{"ELF header size", "linux", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[52:], 63); return data }},
		{"ELF missing program table", "linux", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[56:], 0); return data }},
		{"ELF program size", "linux", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[54:], 55); return data }},
		{"PE truncated", "windows", func(data []byte) []byte { return data[:64] }},
		{"PE DLL", "windows", func(data []byte) []byte {
			binary.LittleEndian.PutUint16(data[150:], pe.IMAGE_FILE_EXECUTABLE_IMAGE|pe.IMAGE_FILE_DLL)
			return data
		}},
		{"PE non executable", "windows", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[150:], 0); return data }},
		{"PE32", "windows", func(data []byte) []byte { binary.LittleEndian.PutUint16(data[152:], 0x10b); return data }},
		{"PE machine", "windows", func(data []byte) []byte {
			binary.LittleEndian.PutUint16(data[132:], pe.IMAGE_FILE_MACHINE_ARMNT)
			return data
		}},
		{"Mach-O truncated", "darwin", func(data []byte) []byte { return data[:20] }},
		{"Mach-O dylib", "darwin", func(data []byte) []byte {
			binary.LittleEndian.PutUint32(data[12:], uint32(macho.TypeDylib))
			return data
		}},
		{"Mach-O machine", "darwin", func(data []byte) []byte { binary.LittleEndian.PutUint32(data[4:], uint32(macho.CpuArm)); return data }},
		{"Mach-O iOS", "darwin", func(data []byte) []byte { binary.LittleEndian.PutUint32(data[40:], 2); return data }},
		{"Mach-O missing platform", "darwin", func(data []byte) []byte { binary.LittleEndian.PutUint32(data[32:], 0x99); return data }},
		{"Mach-O other minimum platform", "darwin", func(data []byte) []byte { binary.LittleEndian.PutUint32(data[32:], 0x25); return data }},
		{"Mach-O short build command", "darwin", func(data []byte) []byte {
			binary.LittleEndian.PutUint32(data[36:], 16)
			binary.LittleEndian.PutUint32(data[20:], 16)
			return data
		}},
		{"Mach-O unconsumed command bytes", "darwin", func(data []byte) []byte { binary.LittleEndian.PutUint32(data[20:], 25); return data }},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			data := test.mutate(nativeFixture(t, test.goos, "amd64"))
			if err := inspectNativeBinary(data, fixtureVersion, test.goos, "amd64"); err == nil {
				t.Fatal("invalid executable accepted")
			}
		})
	}
	if err := inspectNativeBinary([]byte("not an object"), fixtureVersion, "linux", "amd64"); err == nil {
		t.Fatal("text accepted")
	}
	if err := inspectNativeBinary(nativeFixture(t, "linux", "amd64"), fixtureVersion, "linux", "386"); err == nil {
		t.Fatal("unsupported target accepted")
	}
}

func TestNativeARM64MustBeStatic(t *testing.T) {
	for _, kind := range []elf.ProgType{elf.PT_DYNAMIC, elf.PT_INTERP} {
		data := nativeFixture(t, "linux", "arm64")
		binary.LittleEndian.PutUint32(data[64:], uint32(kind))
		if err := inspectNativeBinary(data, fixtureVersion, "linux", "arm64"); err == nil || !strings.Contains(err.Error(), "no PT_INTERP or PT_DYNAMIC") {
			t.Fatalf("segment %s: %v", kind, err)
		}
	}
}

func TestNativeFallbackNeverDowngradesGo(t *testing.T) {
	key := runtime.GOOS + "/" + runtime.GOARCH
	original := binaries[key+"/"+fixtureVersion]
	if len(original) == 0 {
		t.Fatal("actual Go fixture missing")
	}
	magic := bytes.Index(original, []byte(goBuildInfoMagic))
	if magic < 0 {
		t.Fatal("actual Go fixture lacks build information")
	}
	tests := []struct {
		name          string
		mutate        func([]byte)
		version, goos string
		want          string
	}{
		{"wrong Go version", func([]byte) {}, "9.9.9", runtime.GOOS, "ldflags"},
		{"wrong Go target", func([]byte) {}, fixtureVersion, "other", "built for"},
		{"corrupt Go pointer size", func(data []byte) { data[magic+14], data[magic+15] = 0, 0 }, fixtureVersion, runtime.GOOS, "reading build info"},
		{"corrupt Go magic", func(data []byte) { data[magic] ^= 1 }, fixtureVersion, runtime.GOOS, "reading build info"},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			data := bytes.Clone(original)
			test.mutate(data)
			data = append(data, nativeRecord(test.version, nativeTargets[key].triple)...)
			if err := checkBinary(writeNativeFixture(t, data), test.version, test.goos, runtime.GOARCH); err == nil || !strings.Contains(err.Error(), test.want) {
				t.Fatalf("Go identity downgraded: %v", err)
			}
		})
	}
}

func TestNativeReadLimitAndMetadata(t *testing.T) {
	path := writeNativeFixture(t, nil)
	if err := os.Truncate(path, maxNativeBinaryBytes+1); err != nil {
		t.Fatal(err)
	}
	if _, err := readNativeBinary(path); err == nil || !strings.Contains(err.Error(), "256 MiB") {
		t.Fatalf("oversized sparse executable: %v", err)
	}
	if _, err := readNativeBinary(filepath.Join(t.TempDir(), "missing")); err == nil {
		t.Fatal("missing input accepted")
	}
	if hasGoMetadata([]byte(nativeIdentityPrefix)) {
		t.Fatal("native identity mistaken for Go")
	}
	for _, marker := range []string{goBuildInfoMagic, ".go.buildinfo\x00", "__go_buildinfo\x00", "Go build ID:",
		"\x30\x77\xaf\x0c\x92\x74\x08\x02\x41\xe1\xc1\x07\xe6\xd6\x18\xe6"} {
		if !hasGoMetadata([]byte(marker)) {
			t.Fatalf("Go evidence %q ignored", marker)
		}
	}
}

// Ordinary package tests have no release assets. The hosted aggregate requires
// this same existing-verifier path against every actual downloaded archive.
func TestNativeReleaseAssets(t *testing.T) {
	directory, version := os.Getenv("CRON_PERSON_NATIVE_RELEASE_ASSETS"), os.Getenv("CRON_PERSON_NATIVE_RELEASE_VERSION")
	if directory == "" && version == "" && os.Getenv("CRON_PERSON_REQUIRE_NATIVE_RELEASE_ASSETS") != "1" {
		t.Skip("no actual native release assets supplied; parser fixtures do not establish archive acceptance")
	}
	if directory == "" || version == "" {
		t.Fatal("native archive proof requires CRON_PERSON_NATIVE_RELEASE_ASSETS and CRON_PERSON_NATIVE_RELEASE_VERSION")
	}
	var err error
	directory, err = filepath.Abs(directory)
	if err != nil {
		t.Fatal(err)
	}
	cfg, err := loadConfig(filepath.Join("..", "..", ".goreleaser.yml"))
	if err != nil {
		t.Fatal(err)
	}
	targets := map[string]bool{}
	for _, goos := range cfg.Builds[0].Goos {
		for _, goarch := range cfg.Builds[0].Goarch {
			key := goos + "/" + goarch
			if _, ok := nativeTargets[key]; !ok {
				t.Fatalf("configured release target has no native verifier: %s", key)
			}
			targets[key] = true
		}
	}
	if len(targets) != len(nativeTargets) {
		t.Fatalf("configured release inventory has %d targets, want all %d", len(targets), len(nativeTargets))
	}
	entries, err := os.ReadDir(directory)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 2*len(targets)+1 {
		t.Fatalf("native archive proof needs twelve aliases and checksums.txt, found %d entries", len(entries))
	}
	for _, entry := range entries {
		info, err := entry.Info()
		if err != nil || !info.Mode().IsRegular() {
			t.Fatalf("release asset must be a regular file: %s (%v)", entry.Name(), err)
		}
	}
	projectTmp := filepath.Join("..", "..", ".tmp")
	beforeSystem, beforeProject := nativeAssetNames(t, os.TempDir()), nativeAssetNames(t, projectTmp)
	beforeChildren := nativeAssetChildren(t)
	scratch, err := os.MkdirTemp("", "verify-native-assets-")
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if err := os.RemoveAll(scratch); err != nil {
			t.Errorf("remove owned native archive scratch: %v", err)
		}
		_, statErr := os.Stat(scratch)
		removed := os.IsNotExist(statErr)
		if !removed {
			t.Errorf("owned native archive scratch remains: %s (%v)", scratch, statErr)
		}
		children := nativeAssetAdded(beforeChildren, nativeAssetChildren(t))
		if len(children) != 0 {
			t.Errorf("native archive proof left child processes: %v", children)
		}
		audit, err := json.Marshal(map[string]any{
			"assets_directory": directory, "version": version, "assets": len(entries), "targets": len(targets),
			"owned_scratch_removed": removed, "new_child_pids": children,
			"new_system_tmp":        nativeAssetAdded(beforeSystem, nativeAssetNames(t, os.TempDir())),
			"new_project_tmp":       nativeAssetAdded(beforeProject, nativeAssetNames(t, projectTmp)),
			"child_audit_available": runtime.GOOS == "linux",
		})
		if err != nil {
			t.Errorf("encode native archive cleanup audit: %v", err)
		}
		t.Logf("native-release-assets-cleanup: %s", audit)
	}()
	server := httptest.NewServer(http.FileServer(http.Dir(directory)))
	defer server.Close()
	client := server.Client()
	client.Timeout = 30 * time.Second
	assets := make([]asset, 0, len(entries))
	for _, entry := range entries {
		assets = append(assets, asset{Name: entry.Name(), URL: server.URL + "/" + url.PathEscape(entry.Name())})
	}
	fallback := filepath.Join(scratch, "fallback.log")
	t.Setenv("CRON_PERSON_GO_REFERENCE", filepath.Join(scratch, "missing-go"))
	t.Setenv("RUST_ANYTHING_FALLBACK_LOG", fallback)
	t.Setenv("RUST_ANYTHING_UNIT_HELP", "")
	var output bytes.Buffer
	v := verifier{client: client, out: &output}
	if err := v.checkAssets(cfg, version, assets, scratch); err != nil {
		t.Fatalf("actual native release assets: %v\n%s", err, &output)
	}
	for _, want := range []string{"inventory: 13 assets for 6 targets", "checksums: 12 archives match checksums.txt", "binaries: every archive holds"} {
		if !strings.Contains(output.String(), want) {
			t.Errorf("missing actual verifier receipt %q in %s", want, &output)
		}
	}
	testNativeRustReleaseAssets(t, cfg, version, assets, output.String())
	if data, err := os.ReadFile(fallback); err != nil && !os.IsNotExist(err) || len(data) != 0 {
		t.Errorf("native archive startup reached Go or could not audit fallback: %q (%v)", data, err)
	}
	t.Log(output.String())
}

func nativeAssetNames(t *testing.T, directory string) map[string]bool {
	t.Helper()
	entries, err := os.ReadDir(directory)
	if os.IsNotExist(err) {
		return map[string]bool{}
	}
	if err != nil {
		t.Fatalf("snapshot native archive temporary paths: %v", err)
	}
	names := map[string]bool{}
	for _, entry := range entries {
		names[entry.Name()] = true
	}
	return names
}

func nativeAssetChildren(t *testing.T) map[string]bool {
	t.Helper()
	children := map[string]bool{}
	if runtime.GOOS != "linux" {
		return children
	}
	tasks, err := os.ReadDir("/proc/self/task")
	if err != nil {
		t.Fatalf("snapshot native archive child processes: %v", err)
	}
	for _, task := range tasks {
		data, err := os.ReadFile(filepath.Join("/proc/self/task", task.Name(), "children"))
		if os.IsNotExist(err) { // A runtime thread may exit between the two reads.
			continue
		}
		if err != nil {
			t.Fatalf("snapshot native archive task children: %v", err)
		}
		for _, pid := range strings.Fields(string(data)) {
			children[pid] = true
		}
	}
	return children
}

func nativeAssetAdded(before, after map[string]bool) []string {
	added := []string{}
	for name := range after {
		if !before[name] {
			added = append(added, name)
		}
	}
	slices.Sort(added)
	return added
}
