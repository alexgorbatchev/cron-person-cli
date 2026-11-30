//! Byte fixtures; no timezone library is involved in producing them.
pub fn fixed(offset: i32, name: &[u8], indicators: u32) -> Vec<u8> {
    block(0, &[], &[(offset, 0, 0)], name, indicators, 0)
}
pub fn block(
    version: u8,
    transitions: &[(i64, u8)],
    zones: &[(i32, u8, u8)],
    names: &[u8],
    utc: u32,
    std: u32,
) -> Vec<u8> {
    let mut out = b"TZif".to_vec();
    out.push(version);
    out.extend_from_slice(&[0; 15]);
    for n in [
        utc,
        std,
        0,
        transitions.len() as u32,
        zones.len() as u32,
        names.len() as u32,
    ] {
        out.extend_from_slice(&n.to_be_bytes());
    }
    for &(seconds, _) in transitions {
        if version == 0 {
            out.extend_from_slice(&(seconds as i32).to_be_bytes());
        } else {
            out.extend_from_slice(&seconds.to_be_bytes());
        }
    }
    for &(_, index) in transitions {
        out.push(index);
    }
    for &(offset, dst, index) in zones {
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&[dst, index]);
    }
    out.extend_from_slice(names);
    out.extend(std::iter::repeat_n(2, (std + utc) as usize));
    out
}
fn extended(version: u8, tail: &[u8]) -> Vec<u8> {
    let mut first = fixed(0, b"IGNORED\0", 0);
    first[4] = version;
    first.extend_from_slice(&block(
        version,
        &[(0, 0)],
        &[(3600, 0, 0)],
        b"TABLE\0",
        0,
        0,
    ));
    first.extend_from_slice(tail);
    first
}
pub fn dates() -> Vec<&'static str> {
    vec![
        "0000-01-01T00:00:00Z",
        "0001-01-01T00:00:00+24:60",
        "1800-01-01T00:00:01Z",
        "1969-12-31T23:58:19Z",
        "1969-12-31T23:58:20Z",
        "1969-12-31T23:59:59Z",
        "1970-01-01T00:00:00Z",
        "1970-01-01T00:01:39Z",
        "1970-01-01T00:01:40Z",
        "2020-01-01T00:00:00Z",
        "2020-02-29T12:00:00Z",
        "2020-03-08T06:59:59Z",
        "2020-03-08T07:00:00Z",
        "2020-07-01T00:00:00Z",
        "2020-11-01T05:59:59Z",
        "2020-11-01T06:00:00Z",
        "9999-12-31T23:59:59-24:60",
    ]
}
pub fn cases() -> Vec<(String, Vec<u8>)> {
    let mut cases = Vec::new();
    for (offset, name) in [
        (3600, b"ONE\0".as_slice()),
        (3601, b"unterminated"),
        (-59, b"\0"),
        (i32::MAX, b"MAX\0"),
        (i32::MIN, b"MIN\0"),
        (0, b"raw-\xff\x80\0"),
        (0, b"\0"),
    ] {
        for n in [0, 1, 2] {
            cases.push((
                format!("fixed-{offset}-{name:?}-{n}"),
                fixed(offset, name, n),
            ));
        }
    }
    let transitions = [(-100, 2), (0, 0), (100, 1)];
    for (name, zones, times) in [
        (
            "unused-first",
            vec![(1, 2, 0), (2, 0, 2), (3, 1, 4)],
            vec![(-100, 2), (100, 1)],
        ),
        (
            "dst-preceding",
            vec![(1, 2, 0), (2, 0, 2), (3, 1, 4)],
            transitions.to_vec(),
        ),
        (
            "first-standard",
            vec![(1, 2, 0), (2, 0, 2), (3, 0, 4)],
            vec![(-100, 0), (100, 1)],
        ),
        (
            "all-dst",
            vec![(1, 2, 0), (2, 9, 2), (3, 1, 4)],
            transitions.to_vec(),
        ),
        (
            "unordered",
            vec![(1, 0, 0), (2, 1, 2), (3, 0, 4)],
            vec![(-100, 0), (100, 1), (0, 2)],
        ),
    ] {
        cases.push((name.into(), block(0, &times, &zones, b"A\0B\0C\0", 4, 5)));
    }
    for version in [0, b'2', b'3'] {
        for tail in [
            b"".as_slice(),
            b"\n\n",
            b"\ninvalid\n",
            b"\nSTD-2\n",
            b"\nSTD5DST\n",
            b"\nSTD5DST4,M3.2.0,M11.1.0\n",
            b"\nSTD-10DST-11,M10.1.0,M4.1.0/3\n",
            b"\n<>-1,garbage\n",
            b"\nSTD0DST,J60/-168,J300/168:59:59\n",
            b"\nSTD0DST,59,300\n",
            b"\nSTD0DST;M3.5.0/0,M10.5.0/0\n",
            b"\nSTD0DST-1;M3.5.0/0,M10.5.0/0\n",
            b"\nSTD0DST,366,0\n",
            b"\nSTD0DST,M0.1.0,M11.1.0\n",
            b"\nSTD0DST,M3.1.0/169,M11.1.0\n",
            b"\n<raw-\xff>0\n",
        ] {
            let bytes = if version == 0 {
                let mut b = fixed(3600, b"TABLE\0", 0);
                b.extend_from_slice(tail);
                b
            } else {
                extended(version, tail)
            };
            cases.push((format!("tail-{version}-{tail:?}"), bytes));
        }
    }
    let valid = fixed(3600, b"ONE\0", 2);
    for end in [0, 4, 19, 43, 44, 48, 50, valid.len() - 1] {
        cases.push((format!("truncated-{end}"), valid[..end].to_vec()));
    }
    let mut invalid = valid.clone();
    invalid[4] = b'4';
    cases.push(("version4".into(), invalid));
    let mut huge = valid.clone();
    huge[36..40].copy_from_slice(&u32::MAX.to_be_bytes());
    cases.push(("oversized-count".into(), huge));
    let mut second = extended(b'2', b"\nSTD-2\n");
    let start = fixed(0, b"IGNORED\0", 0).len();
    second[start..start + 5].copy_from_slice(b"oops4");
    cases.push(("unvalidated-second-header".into(), second));
    cases.push(("no-types".into(), block(0, &[], &[], b"A\0", 0, 0)));
    cases.push((
        "bad-label".into(),
        block(0, &[], &[(0, 0, 2)], b"A\0", 0, 0),
    ));
    cases.push((
        "bad-index".into(),
        block(0, &[(0, 1)], &[(0, 0, 0)], b"A\0", 0, 0),
    ));
    cases
}
#[cfg(unix)]
pub fn zip(name: &[u8], data: &[u8], method: u16) -> Vec<u8> {
    let mut local = vec![0; 30];
    local[..4].copy_from_slice(&0x04034b50u32.to_le_bytes());
    local[8..10].copy_from_slice(&method.to_le_bytes());
    local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
    local.extend_from_slice(name);
    local.extend_from_slice(data);
    let offset = local.len() as u32;
    let mut central = vec![0; 46];
    central[..4].copy_from_slice(&0x02014b50u32.to_le_bytes());
    central[10..12].copy_from_slice(&method.to_le_bytes());
    central[24..28].copy_from_slice(&(data.len() as u32).to_le_bytes());
    central[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
    central.extend_from_slice(name);
    let size = central.len() as u32;
    local.extend_from_slice(&central);
    let mut end = vec![0; 22];
    end[..4].copy_from_slice(&0x06054b50u32.to_le_bytes());
    end[10..12].copy_from_slice(&1u16.to_le_bytes());
    end[12..16].copy_from_slice(&size.to_le_bytes());
    end[16..20].copy_from_slice(&offset.to_le_bytes());
    local.extend_from_slice(&end);
    local
}
