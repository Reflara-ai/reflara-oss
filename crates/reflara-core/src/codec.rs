//! Binary and JSON codecs.
//!
//! The binary codec is `bincode` with a small framing header
//! (`[magic; 4][version: u16][payload_len: u32]`) so corrupt files are
//! detected at the first frame rather than producing a misleading
//! decode error two megabytes in. JSON is the canonical interchange
//! format for SDKs and the CLI; binary is what we write to disk and
//! over IPC.

use std::io::{Read, Write};

use serde::{de::DeserializeOwned, Serialize};

use crate::error::{CoreError, Result};
use crate::version::SCHEMA_VERSION;

/// 16-byte framing header that prefixes every binary payload.
const FRAME_MAGIC: [u8; 4] = *b"NRF1";
const HEADER_SIZE: usize = 4 + 2 + 2 + 4 + 4; // magic + version + flags + payload_len + crc32

/// Flags packed into the frame header. We use raw `u16` rather than
/// the `bitflags` crate to keep core's dependency footprint small.
const FLAG_ZSTD: u16 = 0x0001;

/// Encode a serializable value to bincode + framing header.
pub fn encode_to_vec<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    encode_with_flags(value, 0)
}

/// Encode and zstd-compress the payload.
pub fn encode_compressed<T: Serialize>(value: &T, level: i32) -> Result<Vec<u8>> {
    let payload = bincode::serde::encode_to_vec(value, bincode_config())?;
    let compressed = zstd::stream::encode_all(&payload[..], level)?;
    finish_frame(&compressed, FLAG_ZSTD)
}

fn encode_with_flags<T: Serialize>(value: &T, flags: u16) -> Result<Vec<u8>> {
    let payload = bincode::serde::encode_to_vec(value, bincode_config())?;
    finish_frame(&payload, flags)
}

fn finish_frame(payload: &[u8], flags: u16) -> Result<Vec<u8>> {
    if payload.len() > u32::MAX as usize {
        return Err(CoreError::Capacity(format!(
            "payload {} bytes exceeds u32::MAX",
            payload.len()
        )));
    }
    let crc = crc32fast::hash(payload);
    let mut out = Vec::with_capacity(HEADER_SIZE + payload.len());
    out.extend_from_slice(&FRAME_MAGIC);
    out.extend_from_slice(&SCHEMA_VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Decode a single framed value from a byte slice. Returns the decoded
/// value and the number of bytes consumed.
pub fn decode_from_slice<T: DeserializeOwned>(input: &[u8]) -> Result<(T, usize)> {
    if input.len() < HEADER_SIZE {
        return Err(CoreError::Deserialize(format!(
            "frame too short: {} < {}",
            input.len(),
            HEADER_SIZE
        )));
    }
    let mut cursor = 0usize;
    let magic = &input[cursor..cursor + 4];
    cursor += 4;
    if magic != FRAME_MAGIC {
        return Err(CoreError::Integrity(format!(
            "bad magic: expected {:?}, got {:?}",
            FRAME_MAGIC, magic
        )));
    }
    let version = u16::from_le_bytes([input[cursor], input[cursor + 1]]);
    cursor += 2;
    if version != SCHEMA_VERSION {
        return Err(CoreError::UnsupportedVersion {
            expected: SCHEMA_VERSION,
            actual: version,
        });
    }
    let flags = u16::from_le_bytes([input[cursor], input[cursor + 1]]);
    cursor += 2;
    let payload_len = u32::from_le_bytes([
        input[cursor],
        input[cursor + 1],
        input[cursor + 2],
        input[cursor + 3],
    ]) as usize;
    cursor += 4;
    let expected_crc = u32::from_le_bytes([
        input[cursor],
        input[cursor + 1],
        input[cursor + 2],
        input[cursor + 3],
    ]);
    cursor += 4;

    if input.len() < cursor + payload_len {
        return Err(CoreError::Deserialize(format!(
            "frame truncated: header says {} payload bytes, only {} available",
            payload_len,
            input.len() - cursor
        )));
    }
    let payload = &input[cursor..cursor + payload_len];
    let actual_crc = crc32fast::hash(payload);
    if actual_crc != expected_crc {
        return Err(CoreError::Integrity(format!(
            "crc32 mismatch: header {:#010x}, computed {:#010x}",
            expected_crc, actual_crc
        )));
    }

    let bytes = if flags & FLAG_ZSTD != 0 {
        zstd::stream::decode_all(payload)?
    } else {
        payload.to_vec()
    };

    let (value, _consumed): (T, usize) =
        bincode::serde::decode_from_slice(&bytes, bincode_config())?;
    Ok((value, cursor + payload_len))
}

/// Streaming encode of an iterator of values, one frame each.
pub fn encode_stream<T, I, W>(values: I, mut writer: W) -> Result<usize>
where
    T: Serialize,
    I: IntoIterator<Item = T>,
    W: Write,
{
    let mut total = 0usize;
    for v in values {
        let bytes = encode_to_vec(&v)?;
        writer.write_all(&bytes)?;
        total += bytes.len();
    }
    Ok(total)
}

/// Streaming decode. Returns frames one at a time.
pub struct FrameReader<R: Read> {
    inner: R,
    scratch: Vec<u8>,
}

impl<R: Read> FrameReader<R> {
    /// Wrap a reader.
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            scratch: Vec::with_capacity(4096),
        }
    }

    /// Read the next frame, or `Ok(None)` at clean EOF.
    pub fn next_frame<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        let mut header = [0u8; HEADER_SIZE];
        match self.inner.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(CoreError::Io(e.to_string())),
        }
        let payload_len = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        self.scratch.clear();
        self.scratch.resize(payload_len, 0);
        self.inner.read_exact(&mut self.scratch)?;
        let mut combined = Vec::with_capacity(HEADER_SIZE + payload_len);
        combined.extend_from_slice(&header);
        combined.extend_from_slice(&self.scratch);
        let (value, _consumed) = decode_from_slice::<T>(&combined)?;
        Ok(Some(value))
    }
}

/// JSON helpers ─ thin re-exports so consumers don't depend on
/// `serde_json` directly for the common case.
pub mod json {
    use super::*;

    /// Pretty-print a value to JSON.
    pub fn to_string_pretty<T: Serialize>(value: &T) -> Result<String> {
        Ok(serde_json::to_string_pretty(value)?)
    }

    /// Compact-encode a value to JSON.
    pub fn to_string<T: Serialize>(value: &T) -> Result<String> {
        Ok(serde_json::to_string(value)?)
    }

    /// Parse a value from a JSON string.
    pub fn from_str<T: DeserializeOwned>(s: &str) -> Result<T> {
        Ok(serde_json::from_str(s)?)
    }
}

const fn bincode_config() -> bincode::config::Configuration {
    bincode::config::standard()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Sample {
        a: u32,
        b: String,
        c: Vec<u8>,
    }

    fn sample() -> Sample {
        Sample {
            a: 42,
            b: "hello".into(),
            c: vec![1, 2, 3, 4, 5],
        }
    }

    #[test]
    fn round_trip_basic() {
        let s = sample();
        let bytes = encode_to_vec(&s).unwrap();
        let (back, consumed): (Sample, usize) = decode_from_slice(&bytes).unwrap();
        assert_eq!(s, back);
        assert_eq!(consumed, bytes.len());
    }

    #[test]
    fn round_trip_compressed() {
        let s = sample();
        let bytes = encode_compressed(&s, 3).unwrap();
        let (back, _): (Sample, usize) = decode_from_slice(&bytes).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn corrupt_magic_is_detected() {
        let mut bytes = encode_to_vec(&sample()).unwrap();
        bytes[0] = b'X';
        let err = decode_from_slice::<Sample>(&bytes).unwrap_err();
        assert!(matches!(err, CoreError::Integrity(_)));
    }

    #[test]
    fn corrupt_payload_is_detected_by_crc() {
        let mut bytes = encode_to_vec(&sample()).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        let err = decode_from_slice::<Sample>(&bytes).unwrap_err();
        assert!(matches!(err, CoreError::Integrity(_)));
    }

    #[test]
    fn truncated_payload_is_rejected() {
        let bytes = encode_to_vec(&sample()).unwrap();
        let truncated = &bytes[..bytes.len() - 4];
        assert!(decode_from_slice::<Sample>(truncated).is_err());
    }

    #[test]
    fn stream_round_trip() {
        let items: Vec<Sample> = (0..16)
            .map(|i| Sample {
                a: i,
                b: format!("item-{i}"),
                c: vec![i as u8; 4],
            })
            .collect();
        let mut buf = Vec::new();
        encode_stream(items.iter().cloned(), &mut buf).unwrap();

        let mut reader = FrameReader::new(&buf[..]);
        let mut decoded = Vec::new();
        while let Some(item) = reader.next_frame::<Sample>().unwrap() {
            decoded.push(item);
        }
        assert_eq!(items, decoded);
    }
}
