//! Replay artifact reader.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use reflara_core::{ContentHash, CoreError, Result, SCHEMA_VERSION};
use reflara_events::TraceEvent;

use crate::artifact::{hash_events, ReplayArtifact, ReplayHeader};
use crate::{ARTIFACT_MAGIC, ARTIFACT_TRAILER};

const FLAG_ZSTD: u16 = 0x0001;
const TRAILER_BYTES: usize = 4 + 32 + 4; // magic + hash + crc

/// Reader for the binary artifact format. The reader verifies the
/// magic, version, content hash, and CRC before returning the
/// artifact, so any data that passes through this code path has been
/// integrity-checked end to end.
pub struct ReplayReader;

impl ReplayReader {
    /// Decode an artifact from a byte slice.
    pub fn decode(bytes: &[u8]) -> Result<ReplayArtifact> {
        if bytes.len() < 4 + 2 + 2 + 4 + TRAILER_BYTES {
            return Err(CoreError::Deserialize(format!(
                "artifact too small: {} bytes",
                bytes.len()
            )));
        }

        // Verify CRC over [start .. trailer_magic + content_hash].
        let crc_offset = bytes.len() - 4;
        let expected_crc = u32::from_le_bytes([
            bytes[crc_offset],
            bytes[crc_offset + 1],
            bytes[crc_offset + 2],
            bytes[crc_offset + 3],
        ]);
        let actual_crc = crc32fast::hash(&bytes[..crc_offset]);
        if actual_crc != expected_crc {
            return Err(CoreError::Integrity(format!(
                "artifact CRC mismatch: header {:#010x}, computed {:#010x}",
                expected_crc, actual_crc
            )));
        }

        let mut cursor = 0usize;
        if &bytes[cursor..cursor + 4] != ARTIFACT_MAGIC {
            return Err(CoreError::Integrity("bad replay magic".into()));
        }
        cursor += 4;

        let version = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        cursor += 2;
        if version != SCHEMA_VERSION {
            return Err(CoreError::UnsupportedVersion {
                expected: SCHEMA_VERSION,
                actual: version,
            });
        }
        let flags = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        cursor += 2;

        let header_len = u32::from_be_bytes([
            bytes[cursor],
            bytes[cursor + 1],
            bytes[cursor + 2],
            bytes[cursor + 3],
        ]) as usize;
        cursor += 4;
        if cursor + header_len > bytes.len() {
            return Err(CoreError::Deserialize("header length overflows file".into()));
        }
        let header: ReplayHeader =
            serde_json::from_slice(&bytes[cursor..cursor + header_len])?;
        cursor += header_len;

        // Frame region length + bytes.
        if cursor + 8 > bytes.len() {
            return Err(CoreError::Deserialize("frame length truncated".into()));
        }
        let frame_len = u64::from_le_bytes([
            bytes[cursor],
            bytes[cursor + 1],
            bytes[cursor + 2],
            bytes[cursor + 3],
            bytes[cursor + 4],
            bytes[cursor + 5],
            bytes[cursor + 6],
            bytes[cursor + 7],
        ]) as usize;
        cursor += 8;
        if cursor + frame_len > bytes.len() - TRAILER_BYTES {
            return Err(CoreError::Deserialize(format!(
                "frame region of {} bytes overflows file",
                frame_len
            )));
        }
        let frame_bytes = &bytes[cursor..cursor + frame_len];

        // Decompress + decode. Frames are JSON (see writer.rs for the
        // rationale).
        let payload = if flags & FLAG_ZSTD != 0 {
            zstd::stream::decode_all(frame_bytes)?
        } else {
            frame_bytes.to_vec()
        };
        let events: Vec<TraceEvent> = serde_json::from_slice(&payload)?;
        cursor += frame_len;

        // Trailer.
        if &bytes[cursor..cursor + 4] != ARTIFACT_TRAILER {
            return Err(CoreError::Integrity("bad replay trailer".into()));
        }
        cursor += 4;
        let trailer_hash = ContentHash::from_bytes(
            <[u8; 32]>::try_from(&bytes[cursor..cursor + 32])
                .map_err(|_| CoreError::Integrity("trailer hash truncated".into()))?,
        );
        let computed_hash = hash_events(&events);
        if trailer_hash != computed_hash {
            return Err(CoreError::Integrity(format!(
                "replay content hash mismatch: trailer {}, computed {}",
                trailer_hash.short(),
                computed_hash.short()
            )));
        }
        if computed_hash != header.content_hash {
            return Err(CoreError::Integrity(format!(
                "header content hash {} disagrees with computed {}",
                header.content_hash.short(),
                computed_hash.short()
            )));
        }
        if header.frame_count != events.len() as u64 {
            return Err(CoreError::Integrity(format!(
                "header claims {} frames, found {}",
                header.frame_count,
                events.len()
            )));
        }

        Ok(ReplayArtifact { header, events })
    }

    /// Read an artifact from a [`Read`] source.
    pub fn read_from<R: Read>(mut reader: R) -> Result<ReplayArtifact> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Self::decode(&bytes)
    }

    /// Read an artifact from a file path.
    pub fn read_path(path: impl AsRef<Path>) -> Result<ReplayArtifact> {
        let file = File::open(path.as_ref())?;
        Self::read_from(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact::ReplayArtifact;
    use crate::writer::{ReplayWriter, WriteOptions};
    use reflara_core::{Id, RunId};
    use reflara_events::builder::{EventBuilder, EventContext};

    fn sample_artifact() -> ReplayArtifact {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut events = Vec::new();
        events.push(b.agent_start("agent", None));
        events.push(b.llm_start(
            reflara_events::ProviderKind::parse("openai"),
            "gpt-4",
        ));
        events.push(b.llm_end(
            reflara_events::ProviderKind::parse("openai"),
            "gpt-4",
            "prompt",
            "response",
            100,
            200,
            0.01,
            reflara_events::FinishReason::Stop,
            events[1].timestamp_ns,
        ));
        events.push(b.agent_end(reflara_events::RunStatus::Success, None));
        ReplayArtifact::from_events(trace_id, "agent", events, serde_json::Value::Null)
    }

    #[test]
    fn round_trip_uncompressed() {
        let artifact = sample_artifact();
        let writer = ReplayWriter::with_options(WriteOptions {
            compress: false,
            compression_level: 0,
        });
        let bytes = writer.encode(&artifact).unwrap();
        let back = ReplayReader::decode(&bytes).unwrap();
        assert_eq!(back.events.len(), artifact.events.len());
        assert_eq!(back.header.trace_id, artifact.header.trace_id);
        assert_eq!(back.header.content_hash, artifact.header.content_hash);
    }

    #[test]
    fn round_trip_compressed() {
        let artifact = sample_artifact();
        let writer = ReplayWriter::new();
        let bytes = writer.encode(&artifact).unwrap();
        let back = ReplayReader::decode(&bytes).unwrap();
        assert_eq!(back.events.len(), artifact.events.len());
        assert_eq!(back.header.content_hash, artifact.header.content_hash);
    }

    #[test]
    fn corruption_is_detected() {
        let artifact = sample_artifact();
        let writer = ReplayWriter::new();
        let mut bytes = writer.encode(&artifact).unwrap();
        // Flip a bit in the frames region (after the header).
        let n = bytes.len() / 2;
        bytes[n] ^= 0x01;
        let result = ReplayReader::decode(&bytes);
        assert!(matches!(result, Err(CoreError::Integrity(_))));
    }

    #[test]
    fn truncation_is_detected() {
        let artifact = sample_artifact();
        let writer = ReplayWriter::new();
        let bytes = writer.encode(&artifact).unwrap();
        let truncated = &bytes[..bytes.len() - 8];
        assert!(ReplayReader::decode(truncated).is_err());
    }

    #[test]
    fn write_then_read_path() {
        let artifact = sample_artifact();
        let dir = tempdir();
        let path = dir.join("trace.nrt");
        let writer = ReplayWriter::new();
        writer.write_path(&artifact, &path).unwrap();
        let back = ReplayReader::read_path(&path).unwrap();
        assert_eq!(back.events.len(), artifact.events.len());
    }

    fn tempdir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "reflara-replay-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
