//! Golden fixture conformance.
//!
//! Asserts that every `.nrt` file under `tests/fixtures/` decodes
//! cleanly, validates without errors, and produces the metadata
//! recorded in its `.expected.json` companion.
//!
//! If you change the on-disk format, regenerate the fixtures with:
//!
//! ```bash
//! cargo run --release --example regen_fixtures -p reflara-examples
//! ```

use std::path::PathBuf;

use serde::Deserialize;

use reflara_replay::ReplayReader;

#[derive(Debug, Deserialize)]
struct ExpectedFixture {
    trace_id: String,
    agent_name: String,
    frame_count: u64,
    schema_version: u16,
    content_hash: String,
}

fn fixture_dir() -> PathBuf {
    // crates/reflara-replay → workspace root → tests/fixtures
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.pop();
    path.pop();
    path.push("tests");
    path.push("fixtures");
    path
}

fn check_one(name: &str) {
    let dir = fixture_dir();
    let nrt_path = dir.join(format!("{name}.nrt"));
    let expected_path = dir.join(format!("{name}.expected.json"));
    if !nrt_path.exists() {
        eprintln!("skipping {nrt_path:?} (not present — run regen_fixtures)");
        return;
    }
    let bytes = std::fs::read(&nrt_path).expect("read fixture bytes");
    let artifact = ReplayReader::decode(&bytes).expect("decode fixture");
    let expected: ExpectedFixture = serde_json::from_slice(
        &std::fs::read(&expected_path).expect("read expected.json"),
    )
    .expect("parse expected.json");

    assert_eq!(
        artifact.header.trace_id.to_string(),
        expected.trace_id,
        "{name}: trace_id mismatch"
    );
    assert_eq!(
        artifact.header.agent_name, expected.agent_name,
        "{name}: agent_name mismatch"
    );
    assert_eq!(
        artifact.header.frame_count, expected.frame_count,
        "{name}: frame_count mismatch"
    );
    assert_eq!(
        artifact.header.schema_version, expected.schema_version,
        "{name}: schema_version mismatch"
    );
    assert_eq!(
        artifact.header.content_hash.to_string(),
        expected.content_hash,
        "{name}: content_hash mismatch"
    );

    let report = reflara_validate::validate(&artifact);
    assert!(
        report.is_ok(),
        "{name}: validation failed — {report:?}"
    );
}

#[test]
fn minimal_fixture_matches_expected() {
    check_one("minimal");
}

#[test]
fn llm_only_fixture_matches_expected() {
    check_one("llm_only");
}

#[test]
fn tool_chain_fixture_matches_expected() {
    check_one("tool_chain");
}
