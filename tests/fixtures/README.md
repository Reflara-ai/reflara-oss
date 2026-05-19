# Golden fixtures

Known-good replay artifacts used as conformance checks across builds
and SDK languages.

Each fixture is:

- A `.nrt` file with a deterministic content hash.
- A `.expected.json` companion describing the expected
  `ReplayMetadata` (run ID, frame count, schema version, content
  hash, etc.).

## Regenerating

```bash
cargo run --release --example regen_fixtures -p reflara-examples
```

The script writes new `.nrt` files with the *current* build's
content hashes, then updates the `.expected.json` companions. After
running it, eyeball the diff to make sure the changes are intentional
and update [CHANGELOG.md](../../CHANGELOG.md).

## Cross-language conformance

The same fixtures are used by:

- The Rust integration tests (`tests/golden_conformance.rs`)
- The Python SDK tests (planned: `sdk/tests/test_golden.py`)
- The TypeScript SDK tests (planned: `sdk/typescript/test/golden.test.ts`)

All three implementations must agree on `decode → validate → encode
→ decode` cycle invariants for every fixture.
