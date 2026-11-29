//! Byte-oriented filepath Dir/Join/Clean semantics from the installed Go source.
//! Windows lexical rules are testable on any host; native I/O stays platform-bound.
use crate::{history::GoString, platform};
use std::path::{Path, PathBuf};

pub(crate) fn join(parts: &[&Path]) -> PathBuf {
    platform::path(&GoString(join_bytes(
        &parts.iter().map(|p| platform::bytes(p)).collect::<Vec<_>>(),
        cfg!(windows),
    )))
}
pub(crate) fn dir_for_store(path: &Path) -> PathBuf {
    platform::path(&GoString(store_bytes(
        &platform::bytes(path),
        cfg!(windows),
    )))
}
fn separator(b: u8, windows: bool) -> bool {
    b == b'/' || (windows && b == b'\\')
}
fn volume(path: &[u8], windows: bool) -> usize {
    if !windows {
        return 0;
    }
    if path.get(1) == Some(&b':') {
        return 2;
    }
    if path.first().is_none_or(|b| !separator(*b, true)) {
        return 0;
    }
    let prefix = |prefix: &[u8]| {
        path.len() >= prefix.len()
            && path.iter().zip(prefix).all(|(a, b)| {
                if separator(*b, true) {
                    separator(*a, true)
                } else {
                    a.eq_ignore_ascii_case(b)
                }
            })
            && (path.len() == prefix.len() || separator(path[prefix.len()], true))
    };
    let unc = |start| {
        path.iter()
            .enumerate()
            .skip(start)
            .filter(|(_, b)| separator(**b, true))
            .nth(1)
            .map_or(path.len(), |(i, _)| i)
    };
    if prefix(br"\\.\UNC") {
        return unc(8);
    }
    if prefix(br"\\.") || prefix(br"\\?") || prefix(br"\??") {
        return if path.len() == 3 {
            3
        } else {
            path.iter()
                .enumerate()
                .skip(4)
                .find(|(_, b)| separator(**b, true))
                .map_or(path.len(), |(i, _)| i)
        };
    }
    if path.get(1).is_some_and(|b| separator(*b, true)) {
        return unc(2);
    }
    0
}
fn clean(path: &[u8], windows: bool) -> Vec<u8> {
    let vol = volume(path, windows);
    let rest = &path[vol..];
    let slash = if windows { b'\\' } else { b'/' };
    let translate = |b| if windows && b == b'/' { b'\\' } else { b };
    if rest.is_empty() {
        let mut out: Vec<_> = path.iter().copied().map(translate).collect();
        if !(vol > 1 && separator(path[0], windows) && separator(path[1], windows)) {
            out.push(b'.');
        }
        return out;
    }
    let rooted = separator(rest[0], windows);
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in rest.split(|b| separator(*b, windows)) {
        match part {
            b"" | b"." => (),
            b".." if parts.last().is_some_and(|p| *p != b"..") => {
                parts.pop();
            }
            b".." if rooted => (),
            _ => parts.push(part),
        }
    }
    let mut out = if rooted { vec![slash] } else { Vec::new() };
    out.extend(parts.join(&slash));
    if out.is_empty() {
        out.push(b'.');
    }
    // Go's postClean only acts when cleaning changed the original path.
    if windows && vol == 0 && out != rest {
        if out
            .split(|b| separator(*b, true))
            .next()
            .is_some_and(|p| p.contains(&b':'))
        {
            out.splice(..0, [b'.', slash]);
        } else if out.starts_with(br"\??") {
            out.splice(..0, [slash, b'.']);
        }
    }
    let mut result: Vec<_> = path[..vol].iter().copied().map(translate).collect();
    result.extend(out);
    result
}
fn join_bytes(parts: &[Vec<u8>], windows: bool) -> Vec<u8> {
    let mut result = Vec::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        let mut part = part.as_slice();
        if !result.is_empty() {
            if windows && separator(*result.last().unwrap(), true) {
                while part.first().is_some_and(|b| separator(*b, true)) {
                    part = &part[1..];
                }
                if result.len() == 1
                    && part.starts_with(b"??")
                    && (part.len() == 2 || separator(part[2], true))
                {
                    result.extend(br".\");
                }
            } else if !(windows && result.last() == Some(&b':')) {
                result.push(if windows { b'\\' } else { b'/' });
            }
        }
        result.extend(part);
    }
    if result.is_empty() {
        result
    } else {
        clean(&result, windows)
    }
}
pub(crate) fn store_bytes(path: &[u8], windows: bool) -> Vec<u8> {
    let vol = volume(path, windows);
    let end = path[vol..]
        .iter()
        .rposition(|b| separator(*b, windows))
        .map_or(vol, |i| vol + i + 1);
    let dir = clean(&path[vol..end], windows);
    let mut parent: Vec<_> = path[..vol]
        .iter()
        .map(|b| if windows && *b == b'/' { b'\\' } else { *b })
        .collect();
    if !(dir == b"." && vol > 2) {
        parent.extend(dir);
    }
    join_bytes(&[parent, b"runs".to_vec()], windows)
}

#[cfg(test)]
#[path = "../tests/support/paths_internals.rs"]
mod tests;
