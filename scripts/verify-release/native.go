package main

import (
	"bytes"
	"debug/elf"
	"debug/macho"
	"debug/pe"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"os"
	"regexp"
	"strings"
)

const (
	maxNativeBinaryBytes   = 256 * 1024 * 1024
	nativeIdentityPrefix   = "\x00cron-person-native-build-v1\x00"
	nativeIdentitySuffix   = "\x00end-cron-person-native-build\x00"
	maxNativeIdentityBytes = 512
	maxNativeVersionBytes  = 128
	goBuildInfoMagic       = "\xff Go buildinf:"
)

var nativeVersionPattern = regexp.MustCompile(`^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$`)

type nativeTarget struct {
	triple    string
	staticELF bool
}

var nativeTargets = map[string]nativeTarget{
	"linux/amd64":   {triple: "x86_64-unknown-linux-gnu"},
	"linux/arm64":   {triple: "aarch64-unknown-linux-musl", staticELF: true},
	"darwin/amd64":  {triple: "x86_64-apple-darwin"},
	"darwin/arm64":  {triple: "aarch64-apple-darwin"},
	"windows/amd64": {triple: "x86_64-pc-windows-msvc"},
	"windows/arm64": {triple: "aarch64-pc-windows-msvc"},
}

// Go exposes no sentinel for missing build information. Its absence error also
// covers malformed blobs, so an error string alone must never authorize fallback.
func checkNativeBinary(path, version, goos, goarch string, goErr error) error {
	leaf := goErr
	for errors.Unwrap(leaf) != nil {
		leaf = errors.Unwrap(leaf)
	}
	if leaf.Error() != "not a Go executable" {
		return fmt.Errorf("reading build info: %w", goErr)
	}
	data, err := readNativeBinary(path)
	if err != nil {
		return fmt.Errorf("reading native build info: %w", err)
	}
	if hasGoMetadata(data) {
		return fmt.Errorf("reading build info: %w", goErr)
	}
	return inspectNativeBinary(data, version, goos, goarch)
}

func readNativeBinary(path string) ([]byte, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	info, err := f.Stat()
	if err != nil {
		return nil, errors.Join(err, f.Close())
	}
	if info.Size() > maxNativeBinaryBytes {
		return nil, errors.Join(errors.New("native executable exceeds the 256 MiB inspection limit"), f.Close())
	}
	data, readErr := io.ReadAll(io.LimitReader(f, maxNativeBinaryBytes+1))
	if err := errors.Join(readErr, f.Close()); err != nil {
		return nil, err
	}
	if len(data) > maxNativeBinaryBytes {
		return nil, errors.New("native executable exceeds the 256 MiB inspection limit")
	}
	return data, nil
}

func hasGoMetadata(data []byte) bool {
	// Besides the blob header, keep Go-specific section/ID and module framing
	// evidence fatal when a damaged header makes debug/buildinfo report absence.
	for _, marker := range []string{goBuildInfoMagic, ".go.buildinfo\x00", "__go_buildinfo\x00",
		".note.go.buildid\x00", "Go build ID:", ".gopclntab\x00", "__gopclntab\x00",
		"\x30\x77\xaf\x0c\x92\x74\x08\x02\x41\xe1\xc1\x07\xe6\xd6\x18\xe6",
		"\xf9\x32\x43\x31\x86\x18\x20\x72\x00\x82\x42\x10\x41\x16\xd8\xf2"} {
		if bytes.Contains(data, []byte(marker)) {
			return true
		}
	}
	return false
}

func inspectNativeBinary(data []byte, version, goos, goarch string) error {
	if len(data) > maxNativeBinaryBytes {
		return errors.New("native executable exceeds the 256 MiB inspection limit")
	}
	target, ok := nativeTargets[goos+"/"+goarch]
	if !ok {
		return fmt.Errorf("unsupported native target %s/%s", goos, goarch)
	}
	object, err := inspectNativeObject(data)
	if err != nil {
		return fmt.Errorf("reading native executable: %w", err)
	}
	if object.goos != goos || object.goarch != goarch {
		return fmt.Errorf("built for %s/%s", object.goos, object.goarch)
	}
	if target.staticELF && object.dynamic {
		return errors.New("Linux ARM64 release must have no PT_INTERP or PT_DYNAMIC segments")
	}
	return checkNativeIdentity(data, version, target.triple)
}

func checkNativeIdentity(data []byte, version, triple string) error {
	match := nativeVersionPattern.FindStringSubmatch(version)
	if match == nil || len(version) > maxNativeVersionBytes {
		return errors.New("native version must be an ASCII semantic version of at most 128 bytes")
	}
	for _, part := range strings.Split(match[4], ".") {
		if len(part) > 1 && part[0] == '0' && strings.Trim(part, "0123456789") == "" {
			return errors.New("native numeric prerelease identifiers must not have leading zeroes")
		}
	}
	if bytes.Count(data, []byte(nativeIdentityPrefix)) != 1 || bytes.Count(data, []byte(nativeIdentitySuffix)) != 1 {
		return errors.New("expected exactly one native build identity marker and terminator")
	}
	start := bytes.Index(data, []byte(nativeIdentityPrefix)) + len(nativeIdentityPrefix)
	end := bytes.Index(data, []byte(nativeIdentitySuffix))
	if end < start || end-start > maxNativeIdentityBytes {
		return errors.New("missing or oversized native build identity terminator")
	}
	identity := data[start:end]
	for _, value := range identity {
		if value > 127 {
			return errors.New("native build identity is not ASCII")
		}
	}
	if !bytes.Equal(identity, []byte(version+"\x00"+triple)) {
		return fmt.Errorf("native build identity %q does not match version %q and target %q", identity, version, triple)
	}
	return nil
}

type nativeObject struct {
	goos, goarch string
	dynamic      bool
}

func inspectNativeObject(data []byte) (nativeObject, error) {
	switch {
	case bytes.HasPrefix(data, []byte(elf.ELFMAG)):
		return inspectNativeELF(data)
	case bytes.HasPrefix(data, []byte("MZ")):
		return inspectNativePE(data)
	case bytes.HasPrefix(data, []byte("\xcf\xfa\xed\xfe")):
		return inspectNativeMachO(data)
	default:
		return nativeObject{}, errors.New("unsupported native executable format or architecture")
	}
}

func inspectNativeELF(data []byte) (nativeObject, error) {
	f, err := elf.NewFile(bytes.NewReader(data))
	if err != nil {
		return nativeObject{}, err
	}
	if f.Class != elf.ELFCLASS64 || f.Data != elf.ELFDATA2LSB || f.Version != elf.EV_CURRENT ||
		(f.OSABI != elf.ELFOSABI_NONE && f.OSABI != elf.ELFOSABI_LINUX) ||
		(f.Type != elf.ET_EXEC && f.Type != elf.ET_DYN) || binary.LittleEndian.Uint16(data[52:54]) != 64 ||
		binary.LittleEndian.Uint16(data[54:56]) != 56 || len(f.Progs) == 0 {
		return nativeObject{}, errors.New("expected a 64-bit little-endian Linux ELF executable with program headers")
	}
	object := nativeObject{goos: "linux"}
	switch f.Machine {
	case elf.EM_X86_64:
		object.goarch = "amd64"
	case elf.EM_AARCH64:
		object.goarch = "arm64"
	default:
		return nativeObject{}, errors.New("unsupported ELF executable architecture")
	}
	for _, program := range f.Progs {
		if program.Type == elf.PT_DYNAMIC || program.Type == elf.PT_INTERP {
			object.dynamic = true
		}
	}
	return object, nil
}

func inspectNativePE(data []byte) (nativeObject, error) {
	f, err := pe.NewFile(bytes.NewReader(data))
	if err != nil {
		return nativeObject{}, err
	}
	if _, ok := f.OptionalHeader.(*pe.OptionalHeader64); !ok ||
		f.Characteristics&pe.IMAGE_FILE_EXECUTABLE_IMAGE == 0 || f.Characteristics&pe.IMAGE_FILE_DLL != 0 {
		return nativeObject{}, errors.New("expected a PE32+ executable application")
	}
	object := nativeObject{goos: "windows"}
	switch f.Machine {
	case pe.IMAGE_FILE_MACHINE_AMD64:
		object.goarch = "amd64"
	case pe.IMAGE_FILE_MACHINE_ARM64:
		object.goarch = "arm64"
	default:
		return nativeObject{}, errors.New("unsupported PE executable architecture")
	}
	return object, nil
}

func inspectNativeMachO(data []byte) (nativeObject, error) {
	f, err := macho.NewFile(bytes.NewReader(data))
	if err != nil {
		return nativeObject{}, err
	}
	if f.Magic != macho.Magic64 || f.ByteOrder != binary.LittleEndian || f.Type != macho.TypeExec {
		return nativeObject{}, errors.New("expected a 64-bit little-endian Mach-O executable application")
	}
	macOS, size := false, uint64(0)
	for _, load := range f.Loads {
		raw := load.Raw()
		size += uint64(len(raw))
		switch binary.LittleEndian.Uint32(raw[:4]) {
		case 0x32: // LC_BUILD_VERSION: platform 1 is macOS.
			if len(raw) < 24 || binary.LittleEndian.Uint32(raw[8:12]) != 1 {
				return nativeObject{}, errors.New("Mach-O build platform is not macOS")
			}
			macOS = true
		case 0x24: // LC_VERSION_MIN_MACOSX.
			if len(raw) < 16 {
				return nativeObject{}, errors.New("truncated macOS minimum-version command")
			}
			macOS = true
		case 0x25, 0x2f, 0x30: // iOS, tvOS, watchOS.
			return nativeObject{}, errors.New("Mach-O minimum-version platform is not macOS")
		}
	}
	if !macOS || size != uint64(f.Cmdsz) {
		return nativeObject{}, errors.New("missing or inconsistent macOS executable platform")
	}
	object := nativeObject{goos: "darwin"}
	switch f.Cpu {
	case macho.CpuAmd64:
		object.goarch = "amd64"
	case macho.CpuArm64:
		object.goarch = "arm64"
	default:
		return nativeObject{}, errors.New("unsupported Mach-O executable architecture")
	}
	return object, nil
}
