//! Native source-derived contracts. These inputs are not recorded Go replies.
//! Path import keeps this isolated target runnable before root exports the module.
#[path = "../src/gzip_diagnostic.rs"]
mod gzip_diagnostic;

use gzip_diagnostic::{Diagnostic, GzipError, GzipReader};
use std::cell::Cell;
use std::error::Error;
use std::io::{self, Read};

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    length: usize,
}
impl Bits {
    fn push(&mut self, value: u32, width: usize) {
        for index in 0..width {
            if self.length.is_multiple_of(8) {
                self.bytes.push(0);
            }
            let last = self.bytes.len() - 1;
            self.bytes[last] |= (((value >> index) & 1) as u8) << (self.length % 8);
            self.length += 1;
        }
    }
    fn symbol(&mut self, symbol: usize, lengths: &[u8]) {
        assert!(lengths[symbol] != 0);
        let mut counts = [0u32; 16];
        for &length in lengths {
            if length != 0 {
                counts[usize::from(length)] += 1;
            }
        }
        let width = usize::from(lengths[symbol]);
        let mut code = 0;
        for index in 1..=width {
            code = (code + counts[index - 1]) << 1;
        }
        code += lengths[..symbol]
            .iter()
            .filter(|&&n| usize::from(n) == width)
            .count() as u32;
        self.push(code.reverse_bits() >> (32 - width), width);
    }
    fn fixed() -> Self {
        let mut bits = Self::default();
        bits.push(3, 3); // final, fixed Huffman
        bits
    }
    fn literal(&mut self, symbol: usize) {
        let mut lengths = [8; 288];
        lengths[144..256].fill(9);
        lengths[256..280].fill(7);
        self.symbol(symbol, &lengths);
    }
    fn distance(&mut self, symbol: u32) {
        self.push(symbol.reverse_bits() >> 27, 5);
    }
}

// Independent bitwise IEEE CRC for raw fixture framing (no gzip encoder).
fn crc(bytes: &[u8]) -> u32 {
    let mut value = !0u32;
    for &byte in bytes {
        value ^= u32::from(byte);
        for _ in 0..8 {
            value = (value >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(value & 1));
        }
    }
    !value
}
fn member(raw: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    bytes.extend_from_slice(raw);
    bytes.extend_from_slice(&crc(plain).to_le_bytes());
    bytes.extend_from_slice(&(plain.len() as u32).to_le_bytes());
    bytes
}
fn stored(plain: &[u8]) -> Vec<u8> {
    let length = u16::try_from(plain.len()).expect("fixture fits one stored block");
    let mut raw = vec![1];
    raw.extend_from_slice(&length.to_le_bytes());
    raw.extend_from_slice(&(!length).to_le_bytes());
    raw.extend_from_slice(plain);
    member(&raw, plain)
}
fn decode(bytes: &[u8]) -> (Vec<u8>, Option<io::Error>) {
    let mut reader = GzipReader::new(bytes);
    let mut output = Vec::new();
    let result = reader.read_to_end(&mut output);
    (output, result.err())
}
fn diagnostic(error: &io::Error) -> Option<Diagnostic> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<GzipError>())
        .and_then(GzipError::diagnostic)
}
fn fails(bytes: &[u8], plain: &[u8], expected: Diagnostic) {
    let (output, error) = decode(bytes);
    assert_eq!(output, plain);
    let error = error.expect("source-derived input must fail");
    assert_eq!(diagnostic(&error), Some(expected));
    assert_eq!(error.to_string(), expected.to_string());
}
fn corrupt(bytes: &[u8], plain: &[u8], offset: u64) {
    fails(bytes, plain, Diagnostic::CorruptInput { offset });
}

#[test]
fn fixed_reserved_symbols_and_history_use_member_relative_offsets() {
    corrupt(&member(&[7], b""), b"", 1); // reserved block type
    for symbol in [286, 287] {
        let mut raw = Bits::fixed();
        raw.literal(symbol);
        corrupt(&member(&raw.bytes, b""), b"", 2);
    }
    for distance in [0, 30, 31] {
        let mut raw = Bits::fixed();
        raw.literal(257); // length 3, but no history (or reserved distance)
        raw.distance(distance);
        corrupt(&member(&raw.bytes, b""), b"", 2);
    }
    let mut raw = Bits::fixed();
    raw.literal(65);
    raw.literal(286);
    let broken = member(&raw.bytes, b"A");
    corrupt(&broken, b"A", 3);
    let mut stream = stored(b"first");
    stream.extend_from_slice(&broken);
    corrupt(&stream, b"firstA", 3); // reset offset AND history at every member
    let mut no_history = stored(b"history must not leak");
    let mut raw = Bits::fixed();
    raw.literal(257);
    raw.distance(0);
    no_history.extend_from_slice(&member(&raw.bytes, b""));
    corrupt(&no_history, b"history must not leak", 2);
}

#[test]
fn fixed_corruption_keeps_real_flate2_source_and_partial_output() {
    let mut raw = Bits::fixed();
    raw.literal(65);
    raw.literal(287);
    let (output, error) = decode(&member(&raw.bytes, b"A"));
    assert_eq!(output, b"A");
    let error = error.expect("corruption");
    let typed = error
        .get_ref()
        .expect("payload")
        .downcast_ref::<GzipError>()
        .expect("typed diagnostic");
    assert_eq!(
        typed.diagnostic(),
        Some(Diagnostic::CorruptInput { offset: 3 })
    );
    assert!(
        typed
            .source()
            .expect("real backend error")
            .downcast_ref::<flate2::DecompressError>()
            .is_some()
    );
}

#[test]
fn stored_lengths_and_partial_data_keep_the_first_error() {
    corrupt(&member(&[1, 1, 0, 0, 0], b""), b"", 5);
    // A malformed LEN/NLEN wins over the invalid checksum and following header.
    let mut bytes = member(&[1, 1, 0, 0, 0], b"");
    let checksum = bytes.len() - 8;
    bytes[checksum] ^= 1;
    bytes.extend_from_slice(b"0123456789");
    corrupt(&bytes, b"", 5);
    for raw in [&[1][..], &[1, 1, 0][..], &[1, 3, 0, 0xfc, 0xff, b'A'][..]] {
        let plain = if raw.len() == 6 { &b"A"[..] } else { &b""[..] };
        let mut bytes = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        bytes.extend_from_slice(raw);
        fails(&bytes, plain, Diagnostic::UnexpectedEof);
    }
}

fn meta(code_lengths: &[u8; 19], nlit: usize, ndist: usize) -> Bits {
    let mut bits = Bits::default();
    bits.push(5, 3); // final dynamic block
    bits.push((nlit - 257) as u32, 5);
    bits.push((ndist - 1) as u32, 5);
    bits.push(15, 4); // all 19 code lengths, unambiguous fixture
    for index in [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ] {
        bits.push(u32::from(code_lengths[index]), 3);
    }
    bits
}
fn dynamic(literals: &[u8], distances: &[u8]) -> Bits {
    let mut codes = [0; 19];
    codes[..16].fill(4); // complete meta tree: literal lengths 0..15
    let mut bits = meta(&codes, literals.len(), distances.len());
    for &length in literals.iter().chain(distances) {
        bits.symbol(usize::from(length), &codes);
    }
    bits
}

#[test]
fn dynamic_count_checks_fill_fourteen_bits_before_rejecting() {
    for (nlit, ndist) in [(287, 1), (288, 1), (257, 31), (257, 32)] {
        let raw = meta(&[0; 19], nlit, ndist);
        corrupt(&member(&raw.bytes[..3], b""), b"", 3);
        // Without byte three, count validation has not occurred yet.
        let mut truncated = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        truncated.extend_from_slice(&raw.bytes[..2]);
        fails(&truncated, b"", Diagnostic::UnexpectedEof);
    }
}

#[test]
fn dynamic_empty_incomplete_and_oversubscribed_meta_trees() {
    for codes in [
        [0; 19],
        {
            let mut codes = [0; 19];
            codes[0] = 2;
            codes
        },
        {
            let mut codes = [0; 19];
            codes[..3].fill(1);
            codes
        },
    ] {
        let raw = meta(&codes, 257, 1);
        // 3 + 14 + 19*3 = 74 bits; an empty tree fails on first use.
        corrupt(&member(&raw.bytes, b""), b"", 10);
    }
}

#[test]
fn dynamic_repeats_reject_missing_predecessor_and_overflow() {
    let mut codes = [0; 19];
    codes[16] = 1;
    let mut raw = meta(&codes, 257, 1);
    raw.symbol(16, &codes);
    // Missing predecessor is checked before fetching repeat's extra two bits.
    corrupt(&member(&raw.bytes, b""), b"", 10);
    codes[16] = 0;
    codes[18] = 1;
    let mut raw = meta(&codes, 257, 1);
    for _ in 0..2 {
        raw.symbol(18, &codes);
        raw.push(127, 7); // 138 zero lengths, twice, exceeds 258
    }
    corrupt(&member(&raw.bytes, b""), b"", 12);
}

#[test]
fn dynamic_literal_distance_tree_and_empty_tree_failures() {
    let mut literals = [0; 257];
    literals[0] = 2; // incomplete, not a permitted single length-1 code
    let raw = dynamic(&literals, &[0]);
    corrupt(&member(&raw.bytes, b""), b"", 139);
    literals[0] = 0;
    literals[256] = 1;
    let raw = dynamic(&literals, &[2]); // incomplete distance tree
    corrupt(&member(&raw.bytes, b""), b"", 139);
    let raw = dynamic(&[0; 257], &[0]); // empty literal tree fails on use
    corrupt(&member(&raw.bytes, b""), b"", 139);
    let mut raw = dynamic(&literals, &[0]);
    raw.push(1, 1); // unused half of the degenerate EOB-only tree
    corrupt(&member(&raw.bytes, b""), b"", 139);
    let mut literals = [0; 258];
    literals[256] = 1;
    literals[257] = 1;
    let mut raw = dynamic(&literals, &[0]);
    raw.symbol(257, &literals); // length 3; distance tree empty
    let offset = raw.bytes.len() as u64;
    corrupt(&member(&raw.bytes, b""), b"", offset);
}

#[test]
fn dynamic_eob_minimum_and_long_huffman_lookup_do_not_use_bit_position_as_offset() {
    // Complete chain: A:1, symbols 0..12:2..14, EOB:15, length257:15.
    let mut literals = [0; 258];
    literals[65] = 1;
    for (index, width) in (2..=14).enumerate() {
        literals[index] = width;
    }
    literals[256] = 15;
    literals[257] = 15;
    let mut raw = dynamic(&literals, &[0]);
    let header_bytes = raw.bytes.len();
    // Two bits remain in the last header byte. Go raises h.min to 15 BEFORE
    // decoding A's one-bit code. EOF must win even though A's bit is present.
    let mut truncated = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    truncated.extend_from_slice(&raw.bytes[..header_bytes]);
    fails(&truncated, b"", Diagnostic::UnexpectedEof);
    raw.symbol(65, &literals);
    raw.symbol(257, &literals);
    // Empty distance fails at the Huffman lookup's read offset, after the
    // 15-bit length. No distance bits need be read for an empty tree.
    corrupt(&member(&raw.bytes, b"A"), b"A", raw.bytes.len() as u64);
    let mut valid = dynamic(&literals, &[0]);
    valid.symbol(65, &literals);
    valid.symbol(256, &literals);
    let (output, error) = decode(&member(&valid.bytes, b"A"));
    assert!(error.is_none(), "{error:?}");
    assert_eq!(output, b"A");
}

#[test]
fn fixed_and_trailer_truncation_preserve_actual_prefix() {
    let mut raw = Bits::fixed();
    raw.literal(65);
    // Zero padding has only five EOB bits left; do not append a fake trailer.
    let mut bytes = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    bytes.extend_from_slice(&raw.bytes);
    fails(&bytes, b"A", Diagnostic::UnexpectedEof);
    let complete = stored(b"payload");
    for missing in 1..=8 {
        fails(
            &complete[..complete.len() - missing],
            b"payload",
            Diagnostic::UnexpectedEof,
        );
    }
}

#[test]
fn multistream_crc_size_header_and_deflate_first_error_order() {
    let valid = stored(b"payload");
    let mut truncated_bad_crc = valid.clone();
    let checksum = truncated_bad_crc.len() - 8;
    truncated_bad_crc[checksum] ^= 1;
    assert!(truncated_bad_crc.pop().is_some());
    fails(&truncated_bad_crc, b"payload", Diagnostic::UnexpectedEof);
    for trailer_index in [valid.len() - 8, valid.len() - 4] {
        let mut bytes = valid.clone();
        bytes[trailer_index] ^= 1;
        bytes.extend_from_slice(b"0123456789");
        fails(&bytes, b"payload", Diagnostic::InvalidChecksum);
    }
    let mut bytes = valid.clone();
    bytes.extend_from_slice(b"short");
    fails(&bytes, b"payload", Diagnostic::UnexpectedEof);
    let mut bytes = valid.clone();
    bytes.extend_from_slice(b"0123456789");
    fails(&bytes, b"payload", Diagnostic::InvalidHeader);
    let mut bytes = valid.clone();
    let mut bad = member(&[7], b"");
    bad[3] = 2; // header CRC precedes even the reserved block type
    bad.splice(10..10, [0, 0]);
    bytes.extend_from_slice(&bad);
    fails(&bytes, b"payload", Diagnostic::InvalidHeader);
    let (output, error) = decode(&[valid.clone(), stored(b"second"), stored(b"")].concat());
    assert!(error.is_none(), "{error:?}");
    assert_eq!(output, b"payloadsecond");
}

#[test]
fn header_readfull_limits_optional_fields_and_ignored_flags_match_go() {
    let (output, error) = decode(b"");
    assert!(error.is_none());
    assert!(output.is_empty());
    for length in 1..10 {
        fails(&b"0123456789"[..length], b"", Diagnostic::UnexpectedEof);
    }
    fails(b"0123456789", b"", Diagnostic::InvalidHeader);
    for flag in [8, 16] {
        let mut bytes = stored(b"A");
        bytes[3] = flag;
        bytes.splice(10..10, [vec![b'x'; 511], vec![0]].concat());
        assert_eq!(decode(&bytes).0, b"A");
        let mut invalid = stored(b"A");
        invalid[3] = flag;
        invalid.splice(10..10, vec![b'x'; 512]);
        fails(&invalid, b"", Diagnostic::InvalidHeader);
        let mut truncated = invalid[..10 + 511].to_vec();
        fails(&truncated, b"", Diagnostic::UnexpectedEof);
        truncated.push(b'x');
        fails(&truncated, b"", Diagnostic::InvalidHeader);
    }
    let mut optional = stored(b"A");
    optional[3] = 0xfe; // ignored reserved flags + extra + name + comment + FHCRC
    let extension = [2, 0, 0xff, 0x80, 0xff, 0, b'c', 0];
    optional.splice(10..10, extension);
    let digest = (crc(&optional[..18]) as u16).to_le_bytes();
    optional.splice(18..18, digest);
    let (output, error) = decode(&optional);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(output, b"A");
    for end in 10..20 {
        fails(&optional[..end], b"", Diagnostic::UnexpectedEof);
    }
}

struct Fragmented<'a> {
    bytes: &'a [u8],
    size: usize,
}

struct Metered<'a> {
    bytes: &'a [u8],
    consumed: &'a Cell<usize>,
}
impl Read for Metered<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.bytes.read(into)?;
        self.consumed.set(self.consumed.get() + count);
        Ok(count)
    }
}
impl Read for Fragmented<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = into.len().min(self.size).min(self.bytes.len());
        into[..count].copy_from_slice(&self.bytes[..count]);
        self.bytes = &self.bytes[count..];
        Ok(count)
    }
}

#[test]
fn read_boundaries_do_not_change_prefix_offsets_or_sticky_error() {
    let mut raw = Bits::fixed();
    raw.literal(65);
    raw.literal(286);
    let bytes = [stored(b"first"), member(&raw.bytes, b"A")].concat();
    for fragment in [1, 2, 7, 8192] {
        for output_size in [1, 3, 32768] {
            let mut reader = GzipReader::new(Fragmented {
                bytes: &bytes,
                size: fragment,
            });
            let mut output = Vec::new();
            let mut buffer = vec![0; output_size];
            let error = loop {
                assert_eq!(reader.read(&mut []).expect("empty read"), 0);
                match reader.read(&mut buffer) {
                    Ok(0) => panic!("corruption became clean EOF"),
                    Ok(count) => output.extend_from_slice(&buffer[..count]),
                    Err(error) => break error,
                }
            };
            assert_eq!(output, b"firstA");
            assert_eq!(
                diagnostic(&error),
                Some(Diagnostic::CorruptInput { offset: 3 })
            );
            assert_eq!(
                reader.read(&mut buffer).expect_err("sticky").to_string(),
                error.to_string()
            );
        }
    }
}

#[test]
fn bounded_batches_preserve_dictionary_and_decoder_lookahead() {
    let mut raw = Bits::fixed();
    raw.literal(65);
    for _ in 0..400 {
        raw.literal(285); // 258 copies, distance 1, across several windows
        raw.distance(0);
    }
    raw.literal(256);
    let plain = vec![b'A'; 1 + 400 * 258];
    let bytes = member(&raw.bytes, &plain);
    let (output, error) = decode(&bytes);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(output, plain);
    // Stored data exercises partial block batches independently of token batches.
    let plain = vec![0xab; 65535];
    let (output, error) = decode(&stored(&plain));
    assert!(error.is_none(), "{error:?}");
    assert_eq!(output, plain);
    // Empty nonfinal stored blocks spend input without producing output. A
    // subsequent large stored block must still respect the raw batch budget.
    let mut raw = Vec::new();
    for _ in 0..6552 {
        raw.extend_from_slice(&[0, 0, 0, 0xff, 0xff]);
    }
    let last = stored(&plain);
    raw.extend_from_slice(&last[10..last.len() - 8]);
    let bytes = member(&raw, &plain);
    let consumed = Cell::new(0);
    let mut reader = GzipReader::new(Metered {
        bytes: &bytes,
        consumed: &consumed,
    });
    let mut first = [0];
    assert_eq!(reader.read(&mut first).expect("first byte"), 1);
    assert_eq!(first[0], plain[0]);
    // Ten header bytes, one raw batch and at most one bufio-sized prefetch.
    assert!(consumed.get() <= 10 + 32768 + 4096);
    let mut output = vec![first[0]];
    reader
        .read_to_end(&mut output)
        .expect("remaining stored data");
    assert_eq!(output, plain);
}

#[test]
fn codec_lookahead_rejection_waits_for_go_position_after_a_full_batch() {
    let mut literals = [0; 258];
    literals[65] = 1;
    for (index, width) in (2..=14).enumerate() {
        literals[index] = width;
    }
    literals[256] = 15;
    literals[257] = 15;
    let mut raw = dynamic(&literals, &[0]);
    for _ in 0..32768 {
        raw.symbol(65, &literals);
    }
    raw.symbol(257, &literals);
    corrupt(
        &member(&raw.bytes, &[]),
        &vec![b'A'; 32768],
        raw.bytes.len() as u64,
    );
}

#[test]
fn every_length_and_distance_extra_bit_class_preserves_cross_block_history() {
    // RFC 1951 tables, independent of the validator's arithmetic formulas.
    const LENGTH: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LENGTH_BITS: [usize; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DISTANCE: [usize; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    let prefix: Vec<_> = (0..32768).map(|index| (index % 251) as u8).collect();
    for (index, base) in DISTANCE.into_iter().enumerate() {
        let mut bytes = vec![0, 0, 0x80, 0xff, 0x7f]; // nonfinal stored block
        bytes.extend_from_slice(&prefix);
        let mut raw = Bits {
            length: bytes.len() * 8,
            bytes,
        };
        raw.push(3, 3); // final fixed block
        let length_code = index % LENGTH.len();
        let length_extra = (1 << LENGTH_BITS[length_code]) - 1;
        raw.literal(257 + length_code);
        raw.push(length_extra as u32, LENGTH_BITS[length_code]);
        raw.distance(index as u32);
        let distance_bits = if index < 4 { 0 } else { (index - 2) / 2 };
        let distance_extra = (1 << distance_bits) - 1;
        raw.push(distance_extra as u32, distance_bits);
        raw.literal(256);
        let mut plain = prefix.clone();
        for _ in 0..LENGTH[length_code] + length_extra {
            plain.push(plain[plain.len() - base - distance_extra]);
        }
        let (output, error) = decode(&member(&raw.bytes, &plain));
        assert!(error.is_none(), "class {index}: {error:?}");
        assert_eq!(output, plain, "class {index}");
    }
}

#[derive(Debug)]
struct InputFailure;
impl std::fmt::Display for InputFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("owned input failure")
    }
}
impl Error for InputFailure {}
struct Failing<'a>(&'a [u8], io::ErrorKind);
impl Read for Failing<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.0.is_empty() {
            return Err(io::Error::new(self.1, InputFailure));
        }
        self.0.read(into)
    }
}

#[test]
fn underlying_input_failure_is_never_reclassified_as_truncation_or_corruption() {
    let mut bytes = stored(b"A");
    bytes.truncate(bytes.len() - 8);
    for kind in [
        io::ErrorKind::Other,
        io::ErrorKind::UnexpectedEof,
        io::ErrorKind::TimedOut,
    ] {
        let mut reader = GzipReader::new(Failing(&bytes, kind));
        let mut output = Vec::new();
        let error = reader
            .read_to_end(&mut output)
            .expect_err("owned reader failure");
        assert_eq!(output, b"A");
        assert_eq!(error.kind(), kind);
        assert_eq!(diagnostic(&error), None);
        let translated = error
            .get_ref()
            .expect("payload")
            .downcast_ref::<GzipError>()
            .expect("typed error");
        let original = translated
            .source()
            .expect("original io error")
            .downcast_ref::<io::Error>()
            .expect("io source");
        assert!(
            original
                .get_ref()
                .expect("original payload")
                .is::<InputFailure>()
        );
        assert_eq!(error.to_string(), "owned input failure");
    }
}

fn wrapping_literals() -> [u8; 286] {
    // Complete tree: short match codes, with Go's literal minimum raised to 15.
    let mut literals = [0; 286];
    literals[285] = 1;
    literals[65] = 2;
    for (index, width) in (3..=14).enumerate() {
        literals[index] = width;
    }
    literals[256] = 15;
    literals[257] = 15;
    literals
}

fn wrapping_match_corruption(seeds: usize, matches: usize) -> (Vec<u8>, Vec<u8>, u64) {
    let literals = wrapping_literals();
    let mut raw = dynamic(&literals, &[1]);
    for _ in 0..seeds {
        raw.symbol(65, &literals);
    }
    for _ in 0..matches {
        raw.symbol(285, &literals);
        raw.push(0, 1); // distance 1
    }
    raw.symbol(285, &literals);
    raw.push(1, 1); // unused half of the degenerate distance tree
    let plain = vec![b'A'; seeds + matches * 258];
    // The dynamic header is 1222 bits; A occupies two bits and each match
    // occupies two. Go refills to 15 bits BEFORE the final one-bit length
    // lookup, then rejects the distance without another refill. This is a
    // source-derived read offset, not the number of compressed fixture bytes.
    let offset = (1222 + seeds * 2 + matches * 2 + 15).div_ceil(8) as u64;
    (member(&raw.bytes, &plain), plain, offset)
}

fn corruption_after_input_limited_prefix(prefix_len: usize) -> (Vec<u8>, Vec<u8>, u64) {
    let (broken, suffix, offset) = wrapping_match_corruption(1, 129);
    let prefix: Vec<_> = (0..prefix_len).map(|index| (index % 251) as u8).collect();
    let stored_prefix = stored(&prefix);
    let mut raw = stored_prefix[10..stored_prefix.len() - 8].to_vec();
    raw[0] = 0; // nonfinal stored block
    // Spend exactly one validator raw-input batch while emitting fewer than a
    // dictionary's worth of bytes. The next backend call starts at prefix_len,
    // so a repair using a constant WINDOW output slice loses valid bytes too.
    assert!(prefix_len < 32768);
    assert_eq!((32768 - raw.len()) % 5, 0);
    for _ in 0..(32768 - raw.len()) / 5 {
        raw.extend_from_slice(&[0, 0, 0, 0xff, 0xff]);
    }
    assert_eq!(raw.len(), 32768);
    raw.extend_from_slice(&broken[10..broken.len() - 8]);
    let plain = [prefix, suffix].concat();
    (member(&raw, &plain), plain, 32768 + offset)
}

#[test]
fn corruption_after_wrapping_match_retains_the_entire_real_prefix() {
    // Independent review's exact reproducer: Go retains 33283 A bytes. The old
    // WINDOW + 258 slab returned only 33026, stranding 257 inside miniz.
    let (bytes, plain, offset) = wrapping_match_corruption(1, 129);
    assert_eq!(plain.len(), 33283);
    assert_eq!(bytes.len() - 18, 186);
    assert_eq!(offset, 188);
    corrupt(&bytes, &plain, 188);
}

#[test]
fn corruption_preserves_prefix_after_nonzero_dictionary_offsets() {
    for prefix_len in [3, 128, 16383, 32763] {
        let (bytes, plain, offset) = corruption_after_input_limited_prefix(prefix_len);
        corrupt(&bytes, &plain, offset);
    }
}

#[test]
fn corruption_immediately_before_at_and_after_dictionary_wrap_keeps_all_bytes() {
    for (seeds, matches, length) in [
        (1, 127, 32767),
        (2, 127, 32768),
        (3, 127, 32769),
        (3, 254, 65535),
        (4, 254, 65536),
        (5, 254, 65537),
    ] {
        let (bytes, plain, offset) = wrapping_match_corruption(seeds, matches);
        assert_eq!(plain.len(), length);
        corrupt(&bytes, &plain, offset);
    }
}

#[test]
fn wrapping_error_prefix_survives_fragmented_input_and_small_caller_buffers() {
    for (bytes, plain, offset) in [
        wrapping_match_corruption(1, 129),
        corruption_after_input_limited_prefix(16383),
    ] {
        for fragment in [1, 7, 4096] {
            for output_size in [1, 17, 32768] {
                let mut reader = GzipReader::new(Fragmented {
                    bytes: &bytes,
                    size: fragment,
                });
                let mut output = Vec::new();
                let mut buffer = vec![0; output_size];
                let error = loop {
                    assert_eq!(reader.read(&mut []).expect("empty read"), 0);
                    match reader.read(&mut buffer) {
                        Ok(0) => panic!("wrapping corruption became clean EOF"),
                        Ok(count) => output.extend_from_slice(&buffer[..count]),
                        Err(error) => break error,
                    }
                };
                assert_eq!(output, plain, "fragment {fragment}, buffer {output_size}");
                assert_eq!(error.kind(), io::ErrorKind::InvalidData);
                assert_eq!(
                    diagnostic(&error),
                    Some(Diagnostic::CorruptInput { offset })
                );
                let translated = error
                    .get_ref()
                    .expect("error payload")
                    .downcast_ref::<GzipError>()
                    .expect("typed diagnostic");
                assert!(
                    translated
                        .source()
                        .expect("real backend error")
                        .is::<flate2::DecompressError>()
                );
                assert_eq!(reader.read(&mut []).expect("empty read after failure"), 0);
                let sticky = reader.read(&mut buffer).expect_err("sticky error");
                assert_eq!(diagnostic(&sticky), diagnostic(&error));
                assert_eq!(sticky.to_string(), error.to_string());
            }
        }
    }
}
