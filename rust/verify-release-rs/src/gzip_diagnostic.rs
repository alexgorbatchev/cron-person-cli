//! Go 1.26.11 gzip diagnostics over maintained flate2 decompression.
//!
//! The sidecar validates tokens and counts history; it never reconstructs bytes.
//! Its bit-reader reproduces inflate.go's read order, including the HLIT EOB
//! minimum and zero-filled Huffman lookups. Decoder totals are NOT Go offsets.
//! Gzip framing follows gunzip.go (including its ignored reserved flag bits).
//! Memory is bounded by Huffman tables and one ~32 KiB decoding batch, independent
//! of member size. Construction is lazy; reads never consume the entire body.
//
// Validation/position logic adapted from Go 1.26.11 compress/flate/inflate.go
// and compress/gzip/gunzip.go. Copyright 2009 The Go Authors.
// BSD-3-Clause; see ../LICENSE-GO. Payload decompression uses flate2's API.

use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::error::Error;
use std::fmt;
use std::io::{self, BufReader, Read};
use std::sync::Arc;

const WINDOW: usize = 32768;
const CODE_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// A position belongs to the current member's raw DEFLATE stream, not gzip.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Diagnostic {
    InvalidHeader,
    InvalidChecksum,
    CorruptInput { offset: u64 },
    UnexpectedEof,
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader => f.write_str("gzip: invalid header"),
            Self::InvalidChecksum => f.write_str("gzip: invalid checksum"),
            Self::CorruptInput { offset } => {
                write!(f, "flate: corrupt input before offset {offset}")
            }
            Self::UnexpectedEof => f.write_str("unexpected EOF"),
        }
    }
}
impl Error for Diagnostic {}

/// Translation plus the actual flate2 or input error, when one occurred.
/// Callers rendering an error chain must inspect this type before its source.
#[derive(Clone, Debug)]
pub struct GzipError {
    diagnostic: Option<Diagnostic>,
    source: Option<Arc<dyn Error + Send + Sync>>,
    kind: io::ErrorKind,
}
impl GzipError {
    pub fn diagnostic(&self) -> Option<Diagnostic> {
        self.diagnostic
    }
    fn validation(diagnostic: Diagnostic) -> Self {
        Self {
            diagnostic: Some(diagnostic),
            source: None,
            kind: if diagnostic == Diagnostic::UnexpectedEof {
                io::ErrorKind::UnexpectedEof
            } else {
                io::ErrorKind::InvalidData
            },
        }
    }
    fn input(error: io::Error) -> Self {
        Self {
            diagnostic: None,
            kind: error.kind(),
            source: Some(Arc::new(error)),
        }
    }
}
impl fmt::Display for GzipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(diagnostic) = self.diagnostic {
            fmt::Display::fmt(&diagnostic, f)
        } else if let Some(source) = &self.source {
            fmt::Display::fmt(source, f)
        } else {
            f.write_str("gzip decoder made no progress")
        }
    }
}
impl Error for GzipError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source.as_deref().map(|error| error as &dyn Error)
    }
}

/// Streaming, multistream gzip reader. Returned bytes always come from flate2.
/// On a terminal error, already decoded bytes are returned before the sticky
/// error. Empty reads do not initialize the stream or consume input.
pub struct GzipReader<R> {
    input: BufReader<R>,
    member: Option<Member>,
    output: Vec<u8>,
    position: usize,
    failure: Option<GzipError>,
    ended: bool,
}
struct Member {
    validator: Validator,
    decoder: Decompress,
    crc: Crc,
    pending_input: Vec<u8>,
    pending_output: Vec<u8>,
    decoder_ended: bool,
    codec_failure: Option<Arc<flate2::DecompressError>>,
}
impl<R: Read> GzipReader<R> {
    pub fn new(input: R) -> Self {
        Self {
            // gzip.NewReader wraps a non-ByteReader in Go's 4096-byte bufio.Reader.
            input: BufReader::with_capacity(4096, input),
            member: None,
            output: Vec::new(),
            position: 0,
            failure: None,
            ended: false,
        }
    }

    fn advance(&mut self) -> Result<(), GzipError> {
        if self.member.is_none() {
            if !read_header(&mut self.input)? {
                self.ended = true;
                return Ok(());
            }
            self.member = Some(Member {
                validator: Validator::new(),
                decoder: Decompress::new(false),
                crc: Crc::new(),
                pending_input: Vec::new(),
                pending_output: Vec::new(),
                decoder_ended: false,
                codec_failure: None,
            });
        }
        // INFALLIBLE: the member was established above; use a structural match.
        let Some(member) = self.member.as_mut() else {
            return Ok(());
        };
        let mut raw = Vec::new();
        let result = member.validator.advance(&mut self.input, &mut raw);
        let expected = member.validator.produced;
        member.pending_input.extend_from_slice(&raw);
        let mut decoded = [0; WINDOW];
        let mut consumed = 0;
        while !member.decoder_ended && member.codec_failure.is_none() {
            let before_in = member.decoder.total_in();
            let before_out = member.decoder.total_out();
            // flate2 1.1.11 rust_backend must select miniz_oxide 0.9.1 (no
            // any_zlib feature). Its streaming decoder writes into a wrapping
            // WINDOW-byte dictionary, copies to the caller, then reports an
            // error before any leftover dictionary bytes can be recovered.
            // End this slice at that dictionary boundary so every core segment
            // fits, including after an input-limited call at a nonzero offset.
            // A constant WINDOW-sized slice can still strand an error prefix.
            let capacity = WINDOW - (before_out % WINDOW as u64) as usize;
            let step = member.decoder.decompress(
                &member.pending_input[consumed..],
                &mut decoded[..capacity],
                FlushDecompress::None,
            );
            consumed += (member.decoder.total_in() - before_in) as usize;
            let written = (member.decoder.total_out() - before_out) as usize;
            member.pending_output.extend_from_slice(&decoded[..written]);
            match step {
                Err(error) => {
                    member.codec_failure = Some(Arc::new(error));
                    break;
                }
                Ok(next) => member.decoder_ended = next == Status::StreamEnd,
            }
            if (consumed == member.pending_input.len() && member.pending_output.len() >= expected)
                || (member.decoder.total_in() == before_in
                    && member.decoder.total_out() == before_out)
            {
                break;
            }
        }
        member.pending_input.drain(..consumed);
        // A backend may decode past a Go rejection (e.g. distance-table limits).
        // Only its real bytes within the validated prefix may escape.
        let produced = expected.min(member.pending_output.len());
        self.output = member.pending_output.drain(..produced).collect();
        member.crc.update(&self.output);
        self.position = 0;
        if let Err(mut error) = result {
            // Preserve an earlier input failure as its source. A later codec
            // failure must not displace the first cause in the input stream.
            if error.source.is_none() {
                error.source = member
                    .codec_failure
                    .clone()
                    .map(|error| error as Arc<dyn Error + Send + Sync>);
            }
            return Err(error);
        }
        if let Some(error) = &member.codec_failure {
            // Codec lookahead can encounter a rejection in the bits following
            // a full output batch. Return its valid prefix, then let Go's state
            // establish the first error and offset on the next advance.
            if produced == expected && !member.validator.ended {
                return Ok(());
            }
            return Err(GzipError {
                diagnostic: None,
                kind: io::ErrorKind::InvalidData,
                source: Some(error.clone()),
            });
        }
        if produced != expected {
            // Do not invent missing bytes or claim parity if a backend disagrees.
            return Err(GzipError::input(io::Error::other(
                "flate2 and gzip validation disagree on decoded length",
            )));
        }
        if member.validator.ended {
            if !member.decoder_ended
                || !member.pending_input.is_empty()
                || !member.pending_output.is_empty()
            {
                return Err(GzipError::input(io::Error::other(
                    "flate2 did not finish the validated DEFLATE stream",
                )));
            }
            let mut trailer = [0; 8];
            full(&mut self.input, &mut trailer, false)?;
            let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
            let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
            if crc != member.crc.sum() || size != member.crc.amount() {
                return Err(GzipError::validation(Diagnostic::InvalidChecksum));
            }
            self.member = None;
        }
        Ok(())
    }
}
impl<R: Read> Read for GzipReader<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if into.is_empty() {
            return Ok(0);
        }
        loop {
            if self.position < self.output.len() {
                let count = into.len().min(self.output.len() - self.position);
                into[..count].copy_from_slice(&self.output[self.position..self.position + count]);
                self.position += count;
                return Ok(count);
            }
            if let Some(error) = &self.failure {
                return Err(io::Error::new(error.kind, error.clone()));
            }
            if self.ended {
                return Ok(0);
            }
            self.output.clear();
            if let Err(error) = self.advance() {
                self.failure = Some(error);
            }
        }
    }
}

// Unlike Read::read_exact, this distinguishes clean EOF before a fixed header.
fn full(input: &mut impl Read, into: &mut [u8], allow_eof: bool) -> Result<bool, GzipError> {
    let mut position = 0;
    while position < into.len() {
        match input.read(&mut into[position..]) {
            Ok(0) if allow_eof && position == 0 => return Ok(false),
            Ok(0) => return Err(GzipError::validation(Diagnostic::UnexpectedEof)),
            Ok(count) => position += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(GzipError::input(error)),
        }
    }
    Ok(true)
}
fn read_header(input: &mut impl Read) -> Result<bool, GzipError> {
    let mut header = [0; 10];
    if !full(input, &mut header, true)? {
        return Ok(false);
    }
    if header[..3] != [0x1f, 0x8b, 8] {
        return Err(GzipError::validation(Diagnostic::InvalidHeader));
    }
    let flags = header[3];
    let mut crc = Crc::new();
    crc.update(&header);
    if flags & 4 != 0 {
        let mut length = [0; 2];
        full(input, &mut length, false)?;
        crc.update(&length);
        // No allocation proportional to the optional extra field.
        for _ in 0..u16::from_le_bytes(length) {
            let mut byte = [0];
            full(input, &mut byte, false)?;
            crc.update(&byte);
        }
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            let mut terminated = false;
            for _ in 0..512 {
                let mut byte = [0];
                full(input, &mut byte, false)?;
                crc.update(&byte);
                if byte[0] == 0 {
                    terminated = true;
                    break;
                }
            }
            if !terminated {
                return Err(GzipError::validation(Diagnostic::InvalidHeader));
            }
        }
    }
    if flags & 2 != 0 {
        let mut digest = [0; 2];
        full(input, &mut digest, false)?;
        if u16::from_le_bytes(digest) != crc.sum() as u16 {
            return Err(GzipError::validation(Diagnostic::InvalidHeader));
        }
    }
    Ok(true)
}

#[derive(Clone, Copy, Default)]
struct Entry {
    symbol: u16,
    width: u8,
}
struct Huffman {
    min: u8,
    mask: usize,
    entries: Vec<Entry>,
}
impl Huffman {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0usize; 16];
        for &width in lengths {
            counts[usize::from(width)] += 1;
        }
        let min = (1..16).find(|&width| counts[width] != 0).unwrap_or(0);
        let max = (1..16).rfind(|&width| counts[width] != 0).unwrap_or(0);
        let mut next = [0usize; 16];
        let mut code = 0;
        for width in 1..=max {
            code <<= 1;
            next[width] = code;
            code += counts[width];
        }
        if max != 0 && code != 1 << max && !(code == 1 && max == 1) {
            return None;
        }
        // Expanding Go's two-level 9-bit lookup gives the same zero-filled
        // estimate without retaining link tables. Empty/degenerate holes stay 0.
        let mut entries = vec![Entry::default(); 1 << max];
        for (symbol, &width) in lengths.iter().enumerate() {
            if width != 0 {
                let code = next[usize::from(width)];
                next[usize::from(width)] += 1;
                let reversed = (code as u16).reverse_bits() >> (16 - width);
                for index in (usize::from(reversed)..entries.len()).step_by(1 << width) {
                    entries[index] = Entry {
                        symbol: symbol as u16,
                        width,
                    };
                }
            }
        }
        Some(Self {
            min: min as u8,
            mask: entries.len() - 1,
            entries,
        })
    }
}

enum Block {
    Header,
    Stored(usize),
    Huffman {
        literals: Huffman,
        distances: Option<Huffman>,
    },
}
struct Validator {
    bits: u32,
    available: u8,
    offset: u64,
    history: usize,
    produced: usize,
    final_block: bool,
    ended: bool,
    block: Block,
}
impl Validator {
    fn new() -> Self {
        Self {
            bits: 0,
            available: 0,
            offset: 0,
            history: 0,
            produced: 0,
            final_block: false,
            ended: false,
            block: Block::Header,
        }
    }
    fn corrupt(&self) -> GzipError {
        GzipError::validation(Diagnostic::CorruptInput {
            offset: self.offset,
        })
    }
    fn ensure(
        &mut self,
        count: u8,
        input: &mut impl Read,
        raw: &mut Vec<u8>,
    ) -> Result<(), GzipError> {
        while self.available < count {
            let mut byte = [0];
            full(input, &mut byte, false)?;
            raw.push(byte[0]);
            self.offset += 1;
            self.bits |= u32::from(byte[0]) << self.available;
            self.available += 8;
        }
        Ok(())
    }
    fn take(
        &mut self,
        count: u8,
        input: &mut impl Read,
        raw: &mut Vec<u8>,
    ) -> Result<u32, GzipError> {
        self.ensure(count, input, raw)?;
        let value = self.bits & ((1 << count) - 1);
        self.bits >>= count;
        self.available -= count;
        Ok(value)
    }
    fn symbol(
        &mut self,
        tree: &Huffman,
        input: &mut impl Read,
        raw: &mut Vec<u8>,
    ) -> Result<u16, GzipError> {
        let mut need = tree.min;
        loop {
            self.ensure(need, input, raw)?;
            let entry = tree.entries[self.bits as usize & tree.mask];
            need = entry.width;
            if need <= self.available {
                if need == 0 {
                    return Err(self.corrupt());
                }
                self.bits >>= need;
                self.available -= need;
                return Ok(entry.symbol);
            }
        }
    }
    fn dynamic(&mut self, input: &mut impl Read, raw: &mut Vec<u8>) -> Result<Block, GzipError> {
        // Go fills all 14 bits BEFORE checking either count.
        self.ensure(14, input, raw)?;
        let nlit = self.take(5, input, raw)? as usize + 257;
        if nlit > 286 {
            return Err(self.corrupt());
        }
        let ndist = self.take(5, input, raw)? as usize + 1;
        if ndist > 30 {
            return Err(self.corrupt());
        }
        let ncode = self.take(4, input, raw)? as usize + 4;
        let mut codes = [0; 19];
        for &index in &CODE_ORDER[..ncode] {
            codes[index] = self.take(3, input, raw)? as u8;
        }
        let codes = Huffman::new(&codes).ok_or_else(|| self.corrupt())?;
        let mut lengths = Vec::with_capacity(nlit + ndist);
        while lengths.len() < nlit + ndist {
            let symbol = self.symbol(&codes, input, raw)?;
            if symbol < 16 {
                lengths.push(symbol as u8);
                continue;
            }
            let (base, extra, value) = match symbol {
                16 => (3, 2, *lengths.last().ok_or_else(|| self.corrupt())?),
                17 => (3, 3, 0),
                18 => (11, 7, 0),
                _ => return Err(self.corrupt()),
            };
            let count = base + self.take(extra, input, raw)? as usize;
            if lengths.len() + count > nlit + ndist {
                return Err(self.corrupt());
            }
            lengths.resize(lengths.len() + count, value);
        }
        let mut literals = Huffman::new(&lengths[..nlit]).ok_or_else(|| self.corrupt())?;
        let distances = Huffman::new(&lengths[nlit..]).ok_or_else(|| self.corrupt())?;
        literals.min = literals.min.max(lengths[256]);
        Ok(Block::Huffman {
            literals,
            distances: Some(distances),
        })
    }
    fn emit(&mut self, count: usize) {
        self.produced += count;
        self.history = (self.history + count).min(WINDOW);
    }
    fn finish_block(&mut self) {
        self.ended = self.final_block;
        self.block = Block::Header;
    }
    fn advance(&mut self, input: &mut impl Read, raw: &mut Vec<u8>) -> Result<(), GzipError> {
        self.produced = 0;
        while !self.ended && self.produced < WINDOW && raw.len() < WINDOW {
            // Move the tables out while using the mutable bit-reader.
            match std::mem::replace(&mut self.block, Block::Header) {
                Block::Header => {
                    let header = self.take(3, input, raw)?;
                    self.final_block = header & 1 != 0;
                    match header >> 1 {
                        0 => {
                            self.bits = 0;
                            self.available = 0;
                            let mut lengths = [0; 4];
                            // Account for partial ReadFull consumption before failure.
                            for byte in &mut lengths {
                                full(input, std::slice::from_mut(byte), false)?;
                                raw.push(*byte);
                                self.offset += 1;
                            }
                            let size = u16::from_le_bytes([lengths[0], lengths[1]]);
                            if u16::from_le_bytes([lengths[2], lengths[3]]) != !size {
                                return Err(self.corrupt());
                            }
                            self.block = Block::Stored(usize::from(size));
                        }
                        1 => {
                            let mut lengths = [8; 288];
                            lengths[144..256].fill(9);
                            lengths[256..280].fill(7);
                            let literals = Huffman::new(&lengths).ok_or_else(|| self.corrupt())?;
                            self.block = Block::Huffman {
                                literals,
                                distances: None,
                            };
                        }
                        2 => self.block = self.dynamic(input, raw)?,
                        _ => return Err(self.corrupt()),
                    }
                }
                Block::Stored(mut remaining) => {
                    let mut bytes = [0; WINDOW];
                    while remaining != 0 && self.produced < WINDOW && raw.len() < WINDOW {
                        let length = remaining
                            .min(WINDOW - self.produced)
                            .min(WINDOW - raw.len());
                        match input.read(&mut bytes[..length]) {
                            Ok(0) => return Err(GzipError::validation(Diagnostic::UnexpectedEof)),
                            Ok(count) => {
                                raw.extend_from_slice(&bytes[..count]);
                                self.offset += count as u64;
                                remaining -= count;
                                self.emit(count);
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(error) => return Err(GzipError::input(error)),
                        }
                    }
                    if remaining == 0 {
                        self.finish_block();
                    } else {
                        self.block = Block::Stored(remaining);
                    }
                }
                Block::Huffman {
                    literals,
                    distances,
                } => {
                    let symbol = self.symbol(&literals, input, raw)?;
                    match symbol {
                        0..=255 => self.emit(1),
                        256 => {
                            self.finish_block();
                            continue;
                        }
                        257..=285 => {
                            let (base, extra) = match symbol {
                                257..=264 => (usize::from(symbol - 254), 0),
                                265..=268 => (usize::from(symbol * 2 - 519), 1),
                                269..=272 => (usize::from(symbol * 4 - 1057), 2),
                                273..=276 => (usize::from(symbol * 8 - 2149), 3),
                                277..=280 => (usize::from(symbol * 16 - 4365), 4),
                                281..=284 => (usize::from(symbol * 32 - 8861), 5),
                                _ => (258, 0),
                            };
                            let length = base + self.take(extra, input, raw)? as usize;
                            let distance = if let Some(tree) = &distances {
                                self.symbol(tree, input, raw)?
                            } else {
                                (self.take(5, input, raw)? as u8).reverse_bits() as u16 >> 3
                            };
                            let distance = match distance {
                                0..=3 => usize::from(distance) + 1,
                                4..=29 => {
                                    let extra = ((distance - 2) >> 1) as u8;
                                    (1 << (extra + 1))
                                        + 1
                                        + (usize::from(distance & 1) << extra)
                                        + self.take(extra, input, raw)? as usize
                                }
                                _ => return Err(self.corrupt()),
                            };
                            if distance > self.history {
                                return Err(self.corrupt());
                            }
                            self.emit(length);
                        }
                        _ => return Err(self.corrupt()),
                    }
                    self.block = Block::Huffman {
                        literals,
                        distances,
                    };
                }
            }
        }
        Ok(())
    }
}
