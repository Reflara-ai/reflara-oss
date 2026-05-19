//! Replay artifact writer.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use reflara_core::{CoreError, Result};

use crate::artifact::{hash_events, ReplayArtifact};
use crate::{ARTIFACT_MAGIC, ARTIFACT_TRAILER};

const SCHEMA_VERSION: u16 = reflara_core::SCHEMA_VERSION;
const FLAG_ZSTD: u16 = 0x0001;

/// Knobs for [`ReplayWriter`].
#[derive(Clone, Debug)]
pub struct WriteOptions {
    /// Compress event frames with zstd. Default `true`.
    pub compress: bool,
    /// zstd compression level (1..=22). Default 3 — a good balance
    /// between speed and ratio for trace data.
    pub compression_level: i32,
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self {
            compress: true,
            compression_level: 3,
        }
    }
}

/// Writer that turns a [`ReplayArtifact`] into bytes.
pub struct ReplayWriter {
    options: WriteOptions,
}

impl ReplayWriter {
    /// Construct with default options.
    pub fn new() -> Self {
        Self::with_options(WriteOptions::default())
    }

    /// Construct with explicit options.
    pub fn with_options(options: WriteOptions) -> Self {
        Self { options }
    }

    /// Encode an artifact to a byte vector.
    pub fn encode(&self, artifact: &ReplayArtifact) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(4096 + artifact.events.len() * 256);
        self.write_to(artifact, &mut out)?;
        Ok(out)
    }

    /// Write an artifact to any [`Write`] sink.
    pub fn write_to<W: Write>(&self, artifact: &ReplayArtifact, sink: &mut W) -> Result<u64> {
        // Recompute header so the content hash matches what we'll
        // actually write — defends against callers handing us an
        // artifact whose header is stale.
        let content_hash = hash_events(&artifact.events);
        let mut header = artifact.header.clone();
        header.content_hash = content_hash;
        header.frame_count = artifact.events.len() as u64;
        header.compression = if self.options.compress {
            "zstd".into()
        } else {
            "none".into()
        };

        let header_json = serde_json::to_vec(&header)?;
        if header_json.len() > u32::MAX as usize {
            return Err(CoreError::Capacity("header exceeds u32::MAX".into()));
        }

        // Magic + version + flags + header_len + header
        let mut bytes_written = 0u64;
        sink.write_all(&ARTIFACT_MAGIC)?;
        bytes_written += 4;
        sink.write_all(&SCHEMA_VERSION.to_le_bytes())?;
        bytes_written += 2;
        let flags = if self.options.compress { FLAG_ZSTD } else { 0 };
        sink.write_all(&flags.to_le_bytes())?;
        bytes_written += 2;
        sink.write_all(&(header_json.len() as u32).to_be_bytes())?;
        bytes_written += 4;
        sink.write_all(&header_json)?;
        bytes_written += header_json.len() as u64;

        // Frame region: JSON-encode the entire events vector, then
        // optionally zstd-compress. We use JSON rather than bincode
        // because `#[serde(flatten)]` on `TraceEvent.payload` is
        // incompatible with bincode's serde adapter. The compression
        // ratio of repeated JSON keys is excellent (often >10×), so
        // the space penalty over a hypothetical bincode frame is small
        // in practice, and the artifact remains human-debuggable when
        // decompressed.
        let payload = serde_json::to_vec(&artifact.events)?;
        let frame_bytes = if self.options.compress {
            zstd::stream::encode_all(&payload[..], self.options.compression_level)?
        } else {
            payload
        };
        sink.write_all(&(frame_bytes.len() as u64).to_le_bytes())?;
        bytes_written += 8;
        sink.write_all(&frame_bytes)?;
        bytes_written += frame_bytes.len() as u64;

        // Trailer: magic + content hash + CRC32 of everything above.
        sink.write_all(&ARTIFACT_TRAILER)?;
        bytes_written += 4;
        sink.write_all(content_hash.as_bytes())?;
        bytes_written += 32;
        // We can't compute a single CRC across already-written bytes
        // without buffering, so we recompute over the parts we have in
        // hand. This is a defensive checksum, not a security
        // primitive, so the cost is acceptable.
        let mut crc = crc32fast::Hasher::new();
        crc.update(&ARTIFACT_MAGIC);
        crc.update(&SCHEMA_VERSION.to_le_bytes());
        crc.update(&flags.to_le_bytes());
        crc.update(&(header_json.len() as u32).to_be_bytes());
        crc.update(&header_json);
        crc.update(&(frame_bytes.len() as u64).to_le_bytes());
        crc.update(&frame_bytes);
        crc.update(&ARTIFACT_TRAILER);
        crc.update(content_hash.as_bytes());
        let crc_val = crc.finalize();
        sink.write_all(&crc_val.to_le_bytes())?;
        bytes_written += 4;

        sink.flush()?;
        Ok(bytes_written)
    }

    /// Write an artifact to a file path.
    pub fn write_path(&self, artifact: &ReplayArtifact, path: impl AsRef<Path>) -> Result<u64> {
        let file = File::create(path.as_ref())?;
        let mut writer = BufWriter::new(file);
        self.write_to(artifact, &mut writer)
    }
}

impl Default for ReplayWriter {
    fn default() -> Self {
        Self::new()
    }
}
