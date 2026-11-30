// Copyright 2009 The Go Authors. All rights reserved.
// BSD-3-Clause; see rust/app/NOTICES.md.
// Modified: Rust translation of time/zoneinfo_unix.go and stored ZIP loading.
use super::{Location, decode};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

const MAX_FILE: usize = 10 << 20;
const SOURCES: &[&str] = &[
    "/usr/share/zoneinfo",
    "/usr/share/lib/zoneinfo",
    "/usr/lib/locale/TZ",
    "/etc/zoneinfo",
];

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let n = file.read(&mut buffer).ok()?;
        if n == 0 {
            return Some(data);
        }
        data.extend_from_slice(&buffer[..n]);
        if data.len() > MAX_FILE {
            return None;
        }
    }
}

fn little(data: &[u8], start: usize, width: usize) -> Option<u64> {
    let mut bytes = [0; 8];
    bytes[..width].copy_from_slice(data.get(start..start.checked_add(width)?)?);
    Some(u64::from_le_bytes(bytes))
}

fn read_at(file: &mut File, offset: u64, size: u64) -> Option<Vec<u8>> {
    // Reject impossible ranges before allocating; Go also requires exact reads.
    if offset.checked_add(size)? > file.metadata().ok()?.len() {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = Vec::new();
    file.take(size).read_to_end(&mut data).ok()?;
    (data.len() as u64 == size).then_some(data)
}

fn zip(path: &Path, name: &[u8]) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let tail = read_at(&mut file, len.checked_sub(22)?, 22)?;
    if little(&tail, 0, 4)? != 0x06054b50 {
        return None;
    }
    let count = little(&tail, 10, 2)?;
    let central = read_at(&mut file, little(&tail, 16, 4)?, little(&tail, 12, 4)?)?;
    let mut rest = central.as_slice();
    for _ in 0..count {
        if little(rest, 0, 4)? != 0x02014b50 {
            return None;
        }
        let method = little(rest, 10, 2)?;
        let size = little(rest, 24, 4)?;
        let n = little(rest, 28, 2)? as usize;
        let extra = little(rest, 30, 2)? as usize;
        let comment = little(rest, 32, 2)? as usize;
        let offset = little(rest, 42, 4)?;
        let entry = rest.get(46..46 + n)?;
        rest = rest.get(46 + n + extra + comment..)?;
        if entry != name {
            continue;
        }
        if method != 0 {
            return None;
        }
        let header = read_at(&mut file, offset, 30 + n as u64)?;
        if little(&header, 0, 4)? != 0x04034b50
            || little(&header, 8, 2)? != method
            || little(&header, 26, 2)? != n as u64
            || header.get(30..)? != name
        {
            return None;
        }
        return read_at(
            &mut file,
            offset + 30 + n as u64 + little(&header, 28, 2)?,
            size,
        );
    }
    None
}

fn source(root: &Path, name: &[u8]) -> Option<Location> {
    let data = if root.as_os_str().as_bytes().ends_with(b".zip") && root.as_os_str().len() > 4 {
        zip(root, name)?
    } else {
        // Go concatenates paths: joining would discard root for absolute names.
        let mut path = root.as_os_str().as_bytes().to_vec();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(name);
        read_file(Path::new(OsStr::from_bytes(&path)))?
    };
    decode(&data)
}

fn load_from(name: &[u8], roots: &[&Path], goroot: Option<OsString>) -> Option<Location> {
    for root in roots {
        if let Some(zone) = source(root, name) {
            return Some(zone);
        }
    }
    // The reference application does not import time/tzdata. Do not substitute
    // Jiff's embedded database here: its availability and contents are different.
    let root = goroot.filter(|root| !root.is_empty())?;
    let mut archive = root.into_vec();
    archive.extend_from_slice(b"/lib/time/zoneinfo.zip");
    source(Path::new(OsStr::from_bytes(&archive)), name)
}

fn goroot() -> Option<OsString> {
    std::env::var_os("GOROOT").filter(|root| !root.is_empty())
        // Capture the reference build's GOROOT; runtime override remains first.
        .or_else(|| {
            let root = env!("GOROOT", "Set build GOROOT to the Go reference's effective GOROOT (go env GOROOT); timezone fallback identity is required");
            (!root.is_empty()).then(|| OsString::from(root))
        })
}

pub(super) fn load() -> Location {
    let tz = std::env::var_os("TZ");
    load_with(tz.as_deref(), goroot()).unwrap_or_else(Location::utc)
}

fn load_with(tz: Option<&OsStr>, goroot: Option<OsString>) -> Option<Location> {
    match tz {
        None => load_from(b"localtime", &[Path::new("/etc")], goroot),
        Some(value) => {
            let name = value.as_bytes();
            let name = name.strip_prefix(b":").unwrap_or(name);
            if name.is_empty() || name == b"UTC" {
                return None;
            }
            if name.starts_with(b"/") {
                load_from(name, &[Path::new("")], goroot)
            } else {
                let roots: Vec<PathBuf> = SOURCES.iter().map(PathBuf::from).collect();
                let roots: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
                load_from(name, &roots, goroot)
            }
        }
    }
}
