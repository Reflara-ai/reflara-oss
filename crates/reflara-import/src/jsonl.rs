//! JSONL importer: one [`TraceEvent`] JSON object per line.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use reflara_core::RunId;
use reflara_events::TraceEvent;
use reflara_replay::ReplayArtifact;

use crate::{ImportError, Result};

/// Options for JSONL import.
#[derive(Clone, Debug)]
pub struct JsonlOptions {
    /// Skip blank lines silently.
    pub skip_blank: bool,
    /// Skip lines starting with `#` (used as a comment marker by some
    /// loggers).
    pub skip_comments: bool,
    /// If true, sort events by `timestamp_ns` after loading.
    pub sort_by_timestamp: bool,
    /// Override the trace ID. If `None`, the first event's `trace_id`
    /// is used; if no events exist, a random ID is generated.
    pub trace_id_override: Option<RunId>,
    /// Override the agent name in the artifact header.
    pub agent_name_override: Option<String>,
}

impl Default for JsonlOptions {
    fn default() -> Self {
        Self {
            skip_blank: true,
            skip_comments: true,
            sort_by_timestamp: true,
            trace_id_override: None,
            agent_name_override: None,
        }
    }
}

/// Import a JSONL stream into a [`ReplayArtifact`].
pub fn import<R: Read>(reader: R, options: &JsonlOptions) -> Result<ReplayArtifact> {
    let mut events: Vec<TraceEvent> = Vec::new();
    let mut buf = BufReader::new(reader);
    let mut line = String::new();
    let mut line_no = 0u64;
    loop {
        line.clear();
        let read = buf.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        line_no += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() && options.skip_blank {
            continue;
        }
        if options.skip_comments && trimmed.starts_with('#') {
            continue;
        }
        let event: TraceEvent = serde_json::from_str(trimmed).map_err(|e| {
            ImportError::Invalid(format!("line {}: {}", line_no, e))
        })?;
        events.push(event);
    }
    if options.sort_by_timestamp {
        events.sort_by_key(|e| e.timestamp_ns);
    }

    let trace_id = options
        .trace_id_override
        .or_else(|| events.first().map(|e| e.trace_id))
        .unwrap_or_else(RunId::random);
    let agent_name = options
        .agent_name_override
        .clone()
        .unwrap_or_else(|| String::new());

    let artifact = ReplayArtifact::from_events(
        trace_id,
        agent_name,
        events,
        serde_json::json!({"imported_from": "jsonl"}),
    );
    Ok(artifact)
}

/// Import from a file path.
pub fn import_path(path: impl AsRef<Path>, options: &JsonlOptions) -> Result<ReplayArtifact> {
    let file = std::fs::File::open(path.as_ref())?;
    import(file, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflara_core::Id;
    use reflara_events::builder::{EventBuilder, EventContext};

    fn sample_jsonl() -> String {
        let trace_id = RunId::random();
        let ctx = EventContext::new(trace_id, Id::random());
        let b = EventBuilder::new(&ctx);
        let mut lines = Vec::new();
        for _ in 0..3 {
            let evt = b.agent_start("test", None);
            lines.push(serde_json::to_string(&evt).unwrap());
        }
        lines.join("\n")
    }

    #[test]
    fn imports_jsonl_round_trip() {
        let s = sample_jsonl();
        let artifact = import(s.as_bytes(), &JsonlOptions::default()).unwrap();
        assert_eq!(artifact.events.len(), 3);
    }

    #[test]
    fn skips_blanks_and_comments() {
        let s = sample_jsonl();
        let with_extras = format!("# hello\n\n{}\n# trailing\n", s);
        let artifact = import(with_extras.as_bytes(), &JsonlOptions::default()).unwrap();
        assert_eq!(artifact.events.len(), 3);
    }

    #[test]
    fn invalid_line_surfaces_with_line_number() {
        let s = "not json at all\n";
        let err = import(s.as_bytes(), &JsonlOptions::default()).unwrap_err();
        match err {
            ImportError::Invalid(msg) => assert!(msg.contains("line 1"), "{msg}"),
            _ => panic!("wrong error variant"),
        }
    }
}
