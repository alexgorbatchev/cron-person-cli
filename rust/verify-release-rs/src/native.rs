//! Native identity checks preserve scripts/verify-release/native.go's contract.
use crate::compat::Diagnostic;
use crate::{archive, buildinfo, compat};
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const LIMIT: usize = 256 * 1024 * 1024;
pub const PREFIX: &[u8] = b"\0cron-person-native-build-v1\0";
pub const SUFFIX: &[u8] = b"\0end-cron-person-native-build\0";

pub fn target(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "amd64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "arm64") => Some("aarch64-unknown-linux-musl"),
        ("darwin", "amd64") => Some("x86_64-apple-darwin"),
        ("darwin", "arm64") => Some("aarch64-apple-darwin"),
        ("windows", "amd64") => Some("x86_64-pc-windows-msvc"),
        ("windows", "arm64") => Some("aarch64-pc-windows-msvc"),
        _ => None,
    }
}

fn positions(data: &[u8], marker: &[u8]) -> Vec<usize> {
    data.windows(marker.len())
        .enumerate()
        .filter_map(|(at, bytes)| (bytes == marker).then_some(at))
        .collect()
}

pub fn has_go_metadata(data: &[u8]) -> bool {
    [
        b"\xff Go buildinf:".as_slice(),
        b".go.buildinfo\0",
        b"__go_buildinfo\0",
        b".note.go.buildid\0",
        b"Go build ID:",
        b".gopclntab\0",
        b"__gopclntab\0",
        b"\x30\x77\xaf\x0c\x92\x74\x08\x02\x41\xe1\xc1\x07\xe6\xd6\x18\xe6",
        b"\xf9\x32\x43\x31\x86\x18\x20\x72\x00\x82\x42\x10\x41\x16\xd8\xf2",
    ]
    .iter()
    .any(|marker| data.windows(marker.len()).any(|bytes| bytes == *marker))
}

fn numeric(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn identity(data: &[u8], version: impl AsRef<[u8]>, triple: &str) -> Result<(), Diagnostic> {
    let version = std::str::from_utf8(version.as_ref()).map_err(|_| {
        Diagnostic::from("native version must be an ASCII semantic version of at most 128 bytes")
    })?;
    let (core, build) = version
        .split_once('+')
        .map_or((version, None), |(core, build)| (core, Some(build)));
    let (core, prerelease) = core
        .split_once('-')
        .map_or((core, None), |(core, pre)| (core, Some(pre)));
    let fields: Vec<_> = core.split('.').collect();
    let identifiers = |text: &str| {
        text.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    };
    if version.len() > 128
        || fields.len() != 3
        || fields
            .iter()
            .any(|field| !numeric(field) || field.len() > 1 && field.starts_with('0'))
        || build.is_some_and(|value| !identifiers(value))
        || prerelease.is_some_and(|value| !identifiers(value))
    {
        return Err("native version must be an ASCII semantic version of at most 128 bytes".into());
    }
    if prerelease.is_some_and(|value| {
        value
            .split('.')
            .any(|part| part.len() > 1 && part.starts_with('0') && numeric(part))
    }) {
        return Err("native numeric prerelease identifiers must not have leading zeroes".into());
    }
    let starts = positions(data, PREFIX);
    let ends = positions(data, SUFFIX);
    if starts.len() != 1 || ends.len() != 1 {
        return Err("expected exactly one native build identity marker and terminator".into());
    }
    let start = starts[0] + PREFIX.len();
    let end = ends[0];
    if end < start || end - start > 512 {
        return Err("missing or oversized native build identity terminator".into());
    }
    let actual = &data[start..end];
    if !actual.is_ascii() {
        return Err("native build identity is not ASCII".into());
    }
    if actual != format!("{version}\0{triple}").as_bytes() {
        return Err(format!(
            "native build identity {} does not match version {} and target {}",
            compat::quote(actual),
            compat::quote(version.as_bytes()),
            compat::quote(triple.as_bytes())
        )
        .into());
    }
    Ok(())
}

fn num(data: &[u8], offset: usize, size: usize) -> Result<u64, Diagnostic> {
    let slice = data
        .get(offset..offset.checked_add(size).ok_or("unexpected EOF")?)
        .ok_or("EOF")?;
    Ok(slice.iter().enumerate().fold(0, |result, (index, byte)| {
        result | (u64::from(*byte) << (index * 8))
    }))
}

fn architecture(
    machine: u64,
    x64: u64,
    arm64: u64,
    format: &str,
) -> Result<&'static str, Diagnostic> {
    if machine == x64 {
        Ok("amd64")
    } else if machine == arm64 {
        Ok("arm64")
    } else {
        Err(format!("unsupported {format} executable architecture").into())
    }
}

fn elf_name(value: u64, names: &[(u64, &str)]) -> String {
    if let Some((_, name)) = names.iter().find(|(n, _)| *n == value) {
        return (*name).into();
    }
    names.iter().rev().find(|(n, _)| *n < value).map_or_else(
        || value.to_string(),
        |(n, name)| format!("{name}+{}", value - n),
    )
}

// Adapt debug/elf's header-error precedence before object validates the full
// executable. This is a diagnostic boundary, not a replacement object decoder.
fn elf_header(data: &[u8]) -> Result<(), Diagnostic> {
    if data.len() < 16 {
        return Err("EOF".into());
    }
    let (header, phoff, phsize, phnum, shoff, shnum, word, minimum) = match data[4] {
        1 => (52, 28, 42, 44, 32, 48, 4, 32),
        2 => (64, 32, 54, 56, 40, 60, 8, 56),
        class => {
            return Err(format!(
                "unknown ELF class '{}' in record at byte 0x0",
                elf_name(
                    u64::from(class),
                    &[(0, "ELFCLASSNONE"), (1, "ELFCLASS32"), (2, "ELFCLASS64")]
                )
            )
            .into());
        }
    };
    if !matches!(data[5], 1 | 2) {
        return Err(format!(
            "unknown ELF data encoding '{}' in record at byte 0x0",
            elf_name(
                u64::from(data[5]),
                &[(0, "ELFDATANONE"), (1, "ELFDATA2LSB"), (2, "ELFDATA2MSB")]
            )
        )
        .into());
    }
    if data[6] != 1 {
        return Err(format!(
            "unknown ELF version '{}' in record at byte 0x0",
            elf_name(u64::from(data[6]), &[(0, "EV_NONE"), (1, "EV_CURRENT")])
        )
        .into());
    }
    if data.len() < header {
        return Err("EOF".into());
    }
    let read = |at: usize, size: usize| -> Result<u64, Diagnostic> {
        let bytes = data
            .get(at..at.checked_add(size).ok_or("EOF")?)
            .ok_or("EOF")?;
        match data[5] {
            1 => num(data, at, size),
            2 => Ok(bytes
                .iter()
                .fold(0, |value, byte| (value << 8) | u64::from(*byte))),
            encoding => {
                Err(format!("unknown ELF data encoding '{encoding}' in record at byte 0x0").into())
            }
        }
    };
    // debug/elf.Version is an eight-bit type, even though e_version is u32.
    let version = u64::from(read(20, 4)? as u8);
    if version != u64::from(data[6]) {
        let version = match version {
            0 => "EV_NONE".into(),
            1 => "EV_CURRENT".into(),
            n => format!("EV_CURRENT+{}", n - 1),
        };
        return Err(format!("mismatched ELF version '{version}' in record at byte 0x0").into());
    }
    let size = read(phsize, 2)?;
    let count = read(phnum, 2)?;
    if count > 0 && size < minimum {
        return Err(format!("invalid ELF phentsize '{size}' in record at byte 0x0").into());
    }
    if count > 0 {
        let end = read(phoff, word)?
            .checked_add(size.checked_mul(count).ok_or("EOF")?)
            .ok_or("EOF")?;
        if end > data.len() as u64 {
            return Err("EOF".into());
        }
    }
    let section = usize::try_from(read(shoff, word)?).map_err(|_| "EOF")?;
    if section > 0 && read(shnum, 2)? == 0 {
        let kind = read(section.checked_add(4).ok_or("EOF")?, 4)?;
        if kind != 0 {
            let name = elf_name(
                kind,
                &[
                    (0, "SHT_NULL"),
                    (1, "SHT_PROGBITS"),
                    (2, "SHT_SYMTAB"),
                    (3, "SHT_STRTAB"),
                    (4, "SHT_RELA"),
                    (5, "SHT_HASH"),
                    (6, "SHT_DYNAMIC"),
                    (7, "SHT_NOTE"),
                    (8, "SHT_NOBITS"),
                    (9, "SHT_REL"),
                    (10, "SHT_SHLIB"),
                    (11, "SHT_DYNSYM"),
                    (14, "SHT_INIT_ARRAY"),
                    (15, "SHT_FINI_ARRAY"),
                    (16, "SHT_PREINIT_ARRAY"),
                    (17, "SHT_GROUP"),
                    (18, "SHT_SYMTAB_SHNDX"),
                    (0x60000000, "SHT_LOOS"),
                    (0x6ffffff5, "SHT_GNU_ATTRIBUTES"),
                    (0x6ffffff6, "SHT_GNU_HASH"),
                    (0x6ffffff7, "SHT_GNU_LIBLIST"),
                    (0x6ffffffd, "SHT_GNU_VERDEF"),
                    (0x6ffffffe, "SHT_GNU_VERNEED"),
                    (0x6fffffff, "SHT_GNU_VERSYM"),
                    (0x70000000, "SHT_LOPROC"),
                    (0x7000002a, "SHT_MIPS_ABIFLAGS"),
                    (0x7fffffff, "SHT_HIPROC"),
                    (0x80000000, "SHT_LOUSER"),
                    (0xffffffff, "SHT_HIUSER"),
                ],
            );
            return Err(format!(
                "invalid type of the initial section '{name}' in record at byte 0x{section:x}"
            )
            .into());
        }
    }
    Ok(())
}

/// Return the actual object platform, architecture and dynamic ELF status.
pub fn object(data: &[u8]) -> Result<(&'static str, &'static str, bool), Diagnostic> {
    if data.starts_with(b"\x7fELF") {
        elf_header(data)?;
        if data[4] != 2
            || data[5] != 1
            || data[6] != 1
            || !matches!(data[7], 0 | 3)
            || !matches!(num(data, 16, 2)?, 2 | 3)
            || num(data, 52, 2)? != 64
            || num(data, 54, 2)? != 56
            || num(data, 56, 2)? == 0
        {
            return Err(
                "expected a 64-bit little-endian Linux ELF executable with program headers".into(),
            );
        }
        object::File::parse(data).map_err(|error| error.to_string())?;
        let arch = architecture(num(data, 18, 2)?, 62, 183, "ELF")?;
        let offset = usize::try_from(num(data, 32, 8)?).map_err(|_| "unexpected EOF")?;
        let mut dynamic = false;
        for index in 0..num(data, 56, 2)? {
            let at = offset
                .checked_add(
                    usize::try_from(index)
                        .map_err(|_| "unexpected EOF")?
                        .checked_mul(56)
                        .ok_or("unexpected EOF")?,
                )
                .ok_or("unexpected EOF")?;
            dynamic |= matches!(num(data, at, 4)?, 2 | 3);
        }
        return Ok(("linux", arch, dynamic));
    }
    if data.starts_with(b"MZ") {
        let pe = usize::try_from(num(data, 60, 4)?).map_err(|_| "unexpected EOF")?;
        if data.len().saturating_sub(pe) < 4 {
            return Err("EOF".into());
        }
        if data.get(pe..pe + 4) != Some(b"PE\0\0") {
            return Err("invalid PE file signature".into());
        }
        let optional = pe + 24;
        let fixed = match num(data, optional, 2)? {
            0x10b => Some(96),
            0x20b => Some(112),
            _ => None,
        };
        if let Some(fixed) = fixed {
            let size = num(data, pe + 20, 2)?;
            if size >= fixed {
                let directories = num(data, optional + fixed as usize - 4, 4)?;
                let remaining = size - fixed;
                if remaining != directories * 8 {
                    return Err(format!("size of data directories({remaining}) is inconsistent with number of data directories({directories})").into());
                }
            }
        }
        object::File::parse(data).map_err(|error| error.to_string())?;
        let flags = num(data, pe + 22, 2)?;
        if num(data, pe + 24, 2)? != 0x20b || flags & 2 == 0 || flags & 0x2000 != 0 {
            return Err("expected a PE32+ executable application".into());
        }
        return Ok((
            "windows",
            architecture(num(data, pe + 4, 2)?, 0x8664, 0xaa64, "PE")?,
            false,
        ));
    }
    if data.starts_with(b"\xcf\xfa\xed\xfe") {
        if data.len() < 32 {
            return Err("unexpected EOF".into());
        }
        object::File::parse(data).map_err(|error| error.to_string())?;
        if num(data, 12, 4)? != 2 {
            return Err("expected a 64-bit little-endian Mach-O executable application".into());
        }
        let (mut at, mut size, mut macos) = (32_usize, 0_u64, false);
        for _ in 0..num(data, 16, 4)? {
            let command = num(data, at, 4)?;
            let length = num(data, at + 4, 4)?;
            if length < 8 {
                return Err("invalid command block size".into());
            }
            match command {
                0x32 => {
                    if length < 24 || num(data, at + 8, 4)? != 1 {
                        return Err("Mach-O build platform is not macOS".into());
                    }
                    macos = true;
                }
                0x24 => {
                    if length < 16 {
                        return Err("truncated macOS minimum-version command".into());
                    }
                    macos = true;
                }
                0x25 | 0x2f | 0x30 => {
                    return Err("Mach-O minimum-version platform is not macOS".into());
                }
                _ => {}
            }
            size = size
                .checked_add(length)
                .ok_or("invalid command block size")?;
            at = at
                .checked_add(usize::try_from(length).map_err(|_| "invalid command block size")?)
                .ok_or("invalid command block size")?;
            if at > data.len() {
                return Err("unexpected EOF".into());
            }
        }
        if !macos || size != num(data, 20, 4)? {
            return Err("missing or inconsistent macOS executable platform".into());
        }
        return Ok((
            "darwin",
            architecture(num(data, 4, 4)?, 0x01000007, 0x0100000c, "Mach-O")?,
            false,
        ));
    }
    Err("unsupported native executable format or architecture".into())
}

pub fn inspect(
    data: &[u8],
    version: impl AsRef<[u8]>,
    os: impl AsRef<[u8]>,
    arch: impl AsRef<[u8]>,
) -> Result<(), Diagnostic> {
    let os = os.as_ref();
    let arch = arch.as_ref();
    if data.len() > LIMIT {
        return Err("native executable exceeds the 256 MiB inspection limit".into());
    }
    let (Ok(os), Ok(arch)) = (std::str::from_utf8(os), std::str::from_utf8(arch)) else {
        return Err(Diagnostic::parts([
            b"unsupported native target ".as_slice(),
            os,
            b"/",
            arch,
        ]));
    };
    let triple =
        target(os, arch).ok_or_else(|| format!("unsupported native target {os}/{arch}"))?;
    let (actual_os, actual_arch, dynamic) =
        object(data).map_err(|error| error.context(b"reading native executable: "))?;
    if actual_os != os || actual_arch != arch {
        return Err(format!("built for {actual_os}/{actual_arch}").into());
    }
    if os == "linux" && arch == "arm64" && dynamic {
        return Err("Linux ARM64 release must have no PT_INTERP or PT_DYNAMIC segments".into());
    }
    identity(data, version, triple)
}

/// Inspect Go metadata first. Any remaining Go evidence makes native fallback fatal.
pub fn check_binary(
    path: &Path,
    version: impl AsRef<[u8]>,
    os: impl AsRef<[u8]>,
    arch: impl AsRef<[u8]>,
) -> Result<(), Diagnostic> {
    let version = version.as_ref();
    let os = os.as_ref();
    let arch = arch.as_ref();
    let mut file = File::open(path).map_err(|error| {
        compat::path_error("open", path, &error)
            .context(b"reading build info: could not read Go build info: ")
    })?;
    // Legacy Go's ReaderAt path has no native 256 MiB cap. Read its tables and
    // requested data ranges without loading an entire executable into memory.
    match buildinfo::settings_reader(&mut file) {
        Ok(settings) => {
            let actual_os = settings
                .get(b"GOOS".as_slice())
                .map_or(b"".as_slice(), Vec::as_slice);
            let actual_arch = settings
                .get(b"GOARCH".as_slice())
                .map_or(b"".as_slice(), Vec::as_slice);
            if actual_os != os || actual_arch != arch {
                return Err(Diagnostic::parts([
                    b"built for ".as_slice(),
                    actual_os,
                    b"/",
                    actual_arch,
                ]));
            }
            let flags = settings
                .get(b"-ldflags".as_slice())
                .map_or(b"".as_slice(), Vec::as_slice);
            let actual = compat::injected_version_bytes(flags);
            if actual != version {
                return Err(Diagnostic::parts([
                    format!(
                        "ldflags {} set version {}, want ",
                        compat::quote(flags),
                        compat::quote(actual)
                    )
                    .as_bytes(),
                    version,
                ]));
            }
            Ok(())
        }
        Err(error) => {
            if error != "not a Go executable" {
                return Err(Diagnostic::parts([
                    b"reading build info: could not read Go build info from ".as_slice(),
                    &compat::os_bytes(path.as_os_str()),
                    b": ",
                    error.as_bytes(),
                ]));
            }
            let data =
                read_native(path).map_err(|error| error.context(b"reading native build info: "))?;
            if has_go_metadata(&data) {
                return Err(Diagnostic::parts([
                    b"reading build info: could not read Go build info from ".as_slice(),
                    &compat::os_bytes(path.as_os_str()),
                    b": ",
                    error.as_bytes(),
                ]));
            }
            inspect(&data, version, os, arch)
        }
    }
}

fn read_native(path: &Path) -> Result<Vec<u8>, Diagnostic> {
    let mut file = File::open(path).map_err(|error| compat::path_error("open", path, &error))?;
    let mut data = Vec::new();
    let read = (|| {
        let size = file
            .metadata()
            .map_err(|error| compat::path_error("stat", path, &error))?
            .len();
        if size > LIMIT as u64 {
            return Err("native executable exceeds the 256 MiB inspection limit".into());
        }
        file.by_ref()
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|error| compat::path_error("read", path, &error))?;
        Ok(())
    })();
    let closed = archive::close(file, path);
    compat::joined(read.err().into_iter().chain(closed.err()).collect())?;
    if data.len() > LIMIT {
        return Err("native executable exceeds the 256 MiB inspection limit".into());
    }
    Ok(data)
}

#[cfg(test)]
#[path = "../tests/support/native.rs"]
mod tests;
