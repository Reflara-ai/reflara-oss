//! Content-addressed hashing.
//!
//! We use BLAKE3 for everything: replay fingerprints, event content
//! hashes, index segment checksums. BLAKE3 is faster than SHA-2 by an
//! order of magnitude, supports streaming, and produces a 32-byte digest
//! that we render as 64-char lowercase hex.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A 32-byte BLAKE3 content hash.
///
/// `ContentHash` is value-equal across processes — the same bytes
/// always hash to the same value — which is what makes it usable as a
/// stable replay fingerprint.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContentHash([u8; 32]);

impl ContentHash {
    /// Hash a byte slice in one shot.
    pub fn of(bytes: &[u8]) -> Self {
        let h = blake3::hash(bytes);
        Self(*h.as_bytes())
    }

    /// Hash the JSON serialization of a value. The JSON is produced in
    /// a canonical (sorted-key) form so that two semantically-equal
    /// values always hash identically.
    pub fn of_json<T: Serialize>(value: &T) -> crate::Result<Self> {
        let v: serde_json::Value = serde_json::to_value(value)?;
        let canon = canonical_json(&v);
        Ok(Self::of(canon.as_bytes()))
    }

    /// Construct from raw bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Underlying 32-byte buffer.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Render as a 64-character lowercase hex string.
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// Compact 16-char prefix, for logs and display only.
    pub fn short(&self) -> String {
        hex::encode(&self.0[..8])
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({})", self.short())
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

/// Incremental hasher for streaming inputs.
///
/// Equivalent to building a `Vec<u8>` and calling [`ContentHash::of`],
/// but with no intermediate allocation. Used when serializing large
/// replay artifacts a frame at a time.
#[derive(Debug, Default)]
pub struct Hasher(blake3::Hasher);

impl Hasher {
    /// Construct a fresh hasher.
    pub fn new() -> Self {
        Self(blake3::Hasher::new())
    }

    /// Append bytes.
    pub fn update(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.update(bytes);
        self
    }

    /// Finalize and return the digest.
    pub fn finalize(self) -> ContentHash {
        let h = self.0.finalize();
        ContentHash(*h.as_bytes())
    }
}

/// Canonical JSON: keys sorted lexicographically, no whitespace, no
/// trailing zeros on numbers. Produces a byte-stable form suitable for
/// content addressing.
fn canonical_json(value: &serde_json::Value) -> String {
    let mut out = String::new();
    write_canonical(&mut out, value);
    out
}

fn write_canonical(out: &mut String, value: &serde_json::Value) {
    use serde_json::Value::*;
    match value {
        Null => out.push_str("null"),
        Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Number(n) => out.push_str(&n.to_string()),
        String(s) => {
            // serde_json's string encoder is canonical (escapes \u00xx
            // consistently), so we delegate.
            let encoded =
                serde_json::to_string(s).expect("string is always JSON-encodable");
            out.push_str(&encoded);
        }
        Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(out, item);
            }
            out.push(']');
        }
        Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let k_encoded =
                    serde_json::to_string(k).expect("string is always JSON-encodable");
                out.push_str(&k_encoded);
                out.push(':');
                write_canonical(out, v);
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_is_stable() {
        assert_eq!(ContentHash::of(b""), ContentHash::of(b""));
    }

    #[test]
    fn different_inputs_differ() {
        assert_ne!(ContentHash::of(b"a"), ContentHash::of(b"b"));
    }

    #[test]
    fn canonical_json_is_key_order_independent() {
        let a: serde_json::Value = serde_json::from_str(r#"{"a":1,"b":2}"#).unwrap();
        let b: serde_json::Value = serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap();
        let h_a = ContentHash::of_json(&a).unwrap();
        let h_b = ContentHash::of_json(&b).unwrap();
        assert_eq!(h_a, h_b);
    }

    #[test]
    fn streaming_matches_oneshot() {
        let data = b"the quick brown fox jumps over the lazy dog";
        let oneshot = ContentHash::of(data);
        let mut h = Hasher::new();
        h.update(&data[..10]);
        h.update(&data[10..20]);
        h.update(&data[20..]);
        let streamed = h.finalize();
        assert_eq!(oneshot, streamed);
    }

    #[test]
    fn short_is_16_chars() {
        let h = ContentHash::of(b"x");
        assert_eq!(h.short().len(), 16);
    }
}
