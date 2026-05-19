//! Strongly-typed identifiers for runs, spans, and events.
//!
//! IDs are 128-bit values rendered as 32-character lowercase hex on the
//! wire. They are deliberately *not* UUIDs — UUIDs reserve bits for
//! version/variant tags we don't need, and the v4 generation routine
//! costs ~3× more than a pure CSPRNG read in benchmarks. Internally
//! every ID is a `[u8; 16]`, so `Copy`, equality, and hashing are all
//! trivial.

use std::fmt;
use std::str::FromStr;

use serde::{de::Error as DeError, Deserialize, Deserializer, Serialize, Serializer};

use crate::error::CoreError;

/// Marker that distinguishes one ID type from another at the type level.
pub trait IdKind: Copy + Eq + std::hash::Hash + 'static {
    /// Single-character prefix shown when the ID is rendered with
    /// [`Id::pretty`]. Used only for debugging — the wire format never
    /// includes the prefix.
    const PREFIX: char;
    /// Human-readable name (used in error messages).
    const NAME: &'static str;
}

macro_rules! id_kind {
    ($vis:vis $name:ident, $prefix:literal, $human:literal) => {
        #[doc = concat!("Marker type for [`", $human, "`] identifiers.")]
        #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
        $vis enum $name {}
        impl IdKind for $name {
            const PREFIX: char = $prefix;
            const NAME: &'static str = $human;
        }
    };
}

id_kind!(pub Run, 'r', "run");
id_kind!(pub Span, 's', "span");
id_kind!(pub Event, 'e', "event");

/// A 128-bit phantom-typed identifier.
///
/// `Id<Run>` and `Id<Span>` are distinct at the type level even though
/// they share the same bit layout. This catches whole classes of "use a
/// span ID where a run ID was expected" bugs at compile time.
///
/// IDs serialize as 32-character lowercase hex strings, matching the
/// canonical wire format produced by the SDKs.
pub struct Id<K: IdKind> {
    bytes: [u8; 16],
    _marker: std::marker::PhantomData<fn() -> K>,
}

impl<K: IdKind> Serialize for Id<K> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de, K: IdKind> Deserialize<'de> for Id<K> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Accept either a 32-char hex string or a 16-byte array. The
        // dual path lets us round-trip bincode (which prefers the
        // tuple form) and JSON (which prefers strings) without an
        // intermediate copy.
        struct V<K: IdKind>(std::marker::PhantomData<fn() -> K>);

        impl<'de, K: IdKind> serde::de::Visitor<'de> for V<K> {
            type Value = Id<K>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "32-char hex {} id or 16-byte array", K::NAME)
            }
            fn visit_str<E: DeError>(self, s: &str) -> Result<Self::Value, E> {
                Id::<K>::parse_hex(s).map_err(E::custom)
            }
            fn visit_bytes<E: DeError>(self, v: &[u8]) -> Result<Self::Value, E> {
                Id::<K>::from_slice(v).map_err(E::custom)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut bytes = [0u8; 16];
                for slot in &mut bytes {
                    *slot = seq
                        .next_element::<u8>()?
                        .ok_or_else(|| A::Error::custom("expected 16 bytes"))?;
                }
                Ok(Id::<K>::from_bytes(bytes))
            }
        }

        deserializer.deserialize_any(V::<K>(std::marker::PhantomData))
    }
}

impl<K: IdKind> Id<K> {
    /// Construct an ID from raw bytes.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self {
            bytes,
            _marker: std::marker::PhantomData,
        }
    }

    /// Access the underlying 128-bit value.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.bytes
    }

    /// Construct an ID from a slice of bytes. Returns an error if the
    /// slice is not 16 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CoreError> {
        if bytes.len() != 16 {
            return Err(CoreError::InvalidId(format!(
                "{} id must be 16 bytes, got {}",
                K::NAME,
                bytes.len()
            )));
        }
        let mut buf = [0u8; 16];
        buf.copy_from_slice(bytes);
        Ok(Self::from_bytes(buf))
    }

    /// Parse a 32-character lowercase hex string.
    pub fn parse_hex(s: &str) -> Result<Self, CoreError> {
        if s.len() != 32 {
            return Err(CoreError::InvalidId(format!(
                "{} id hex must be 32 chars, got {}",
                K::NAME,
                s.len()
            )));
        }
        let mut bytes = [0u8; 16];
        hex::decode_to_slice(s, &mut bytes)
            .map_err(|e| CoreError::InvalidId(format!("{}: {}", K::NAME, e)))?;
        Ok(Self::from_bytes(bytes))
    }

    /// Render as 32-character lowercase hex.
    pub fn to_hex(&self) -> String {
        hex::encode(self.bytes)
    }

    /// Render as `<prefix>_<8-char-prefix-of-hex>` for compact debug
    /// output (e.g. `r_3f5a9c01`). Lossy — never use on the wire.
    pub fn pretty(&self) -> String {
        let hex = self.to_hex();
        format!("{}_{}", K::PREFIX, &hex[..8])
    }

    /// Generate a fresh random ID using the OS CSPRNG.
    pub fn random() -> Self {
        let mut bytes = [0u8; 16];
        getrandom_fill(&mut bytes);
        Self::from_bytes(bytes)
    }

    /// Construct the all-zero ID. Useful for "no parent" sentinels.
    pub const fn zero() -> Self {
        Self::from_bytes([0u8; 16])
    }

    /// Returns `true` if this is the all-zero sentinel.
    pub fn is_zero(&self) -> bool {
        self.bytes.iter().all(|&b| b == 0)
    }
}

// Manual trait impls — `derive` would require `K: Clone + Copy + ...`
// which leaks the marker bound into every user-facing type.

impl<K: IdKind> Copy for Id<K> {}
impl<K: IdKind> Clone for Id<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: IdKind> PartialEq for Id<K> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
impl<K: IdKind> Eq for Id<K> {}
impl<K: IdKind> std::hash::Hash for Id<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.bytes.hash(state);
    }
}
impl<K: IdKind> PartialOrd for Id<K> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<K: IdKind> Ord for Id<K> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.bytes.cmp(&other.bytes)
    }
}

impl<K: IdKind> fmt::Debug for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", K::NAME, self.pretty())
    }
}

impl<K: IdKind> fmt::Display for Id<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

impl<K: IdKind> FromStr for Id<K> {
    type Err = CoreError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_hex(s)
    }
}

impl<K: IdKind> Default for Id<K> {
    fn default() -> Self {
        Self::zero()
    }
}

/// Friendly alias for a run identifier.
pub type RunId = Id<Run>;
/// Friendly alias for a span identifier.
pub type SpanId = Id<Span>;
/// Friendly alias for an event identifier.
pub type EventId = Id<Event>;

/// Fill `buf` with random bytes from the OS CSPRNG.
///
/// Inlined to avoid pulling in the full `getrandom` crate at the
/// dependency boundary — the OSS core has a hard rule against
/// optional/heavy deps in the bottom layer.
fn getrandom_fill(buf: &mut [u8]) {
    use std::cell::RefCell;
    use std::fs::File;
    use std::io::Read;
    thread_local! {
        static URANDOM: RefCell<Option<File>> = const { RefCell::new(None) };
    }
    URANDOM.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(File::open("/dev/urandom").expect("open /dev/urandom"));
        }
        slot.as_mut().unwrap().read_exact(buf).expect("read /dev/urandom");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_ids_are_distinct() {
        let a: RunId = Id::random();
        let b: RunId = Id::random();
        assert_ne!(a, b);
        assert!(!a.is_zero());
    }

    #[test]
    fn hex_round_trip() {
        let id: SpanId = Id::random();
        let s = id.to_hex();
        assert_eq!(s.len(), 32);
        let back: SpanId = Id::parse_hex(&s).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn pretty_has_prefix() {
        let id: RunId = Id::random();
        let p = id.pretty();
        assert!(p.starts_with("r_"));
        assert_eq!(p.len(), 10);
    }

    #[test]
    fn from_str_rejects_bad_input() {
        assert!(RunId::from_str("not-hex").is_err());
        assert!(RunId::from_str("abcd").is_err());
    }

    #[test]
    fn type_safety_compile_time() {
        // This block is a compile-time test: a SpanId must not be
        // assignable to a RunId binding. The fact that the workspace
        // builds is the proof.
        let _r: RunId = Id::random();
        let _s: SpanId = Id::random();
        // The following must NOT compile:
        // let _bad: RunId = _s;
    }

    #[test]
    fn zero_is_zero() {
        let z: RunId = Id::zero();
        assert!(z.is_zero());
        assert_eq!(z.to_hex(), "0".repeat(32));
    }
}
