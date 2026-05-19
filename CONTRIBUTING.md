# Contributing to Reflara OSS

Thank you for your interest in contributing. This repo contains the open-source layer of Reflara: the SDK, trace event schemas, and developer tooling.

## What lives here

| Path | What it is |
|------|------------|
| `sdk/reflara/` | Python SDK — `pip install reflara` |
| `sdk/typescript/` | TypeScript SDK — `npm install @reflara/sdk` |
| `sdk/examples/` | Runnable usage examples |
| `packages/execution-types/` | Canonical TypeScript trace event types |
| `packages/fixtures/` | Deterministic mock data for testing |

## What does NOT live here

The hosted product (dashboard, backend, Rust runtime kernel, replay engine, mission validation, commercial billing) lives in a private repository. Bug reports about the hosted platform belong in the hosted issue tracker, not here.

## Development setup

### Python SDK

```bash
cd sdk
pip install -e ".[all,dev]"
ruff check reflara/
pytest tests/ -v
```

### TypeScript SDK

```bash
npm install
npm run typecheck
npm run build --workspace sdk/typescript
```

### Type schemas

```bash
npm run typecheck --workspace packages/execution-types
npm run typecheck --workspace packages/fixtures
```

## Submitting changes

1. Fork and create a branch: `git checkout -b fix/your-change`
2. Make your change. Keep it focused — one concern per PR.
3. Run the relevant checks (`ruff`, `pytest`, `tsc`) locally before pushing.
4. Open a pull request against `main`.
5. Fill in the PR template: what changed and why this approach.

## PR checklist

- [ ] Tests added/updated for SDK changes
- [ ] Examples still run (`python sdk/examples/quickstart.py`)
- [ ] `npm run typecheck` is clean for TypeScript changes
- [ ] `ruff check sdk/reflara` is clean for Python changes
- [ ] Public API changes documented in the relevant `README.md`
- [ ] No private product internals, cloud assumptions, or billing logic introduced

## Code style

**Python:** `ruff` with `line-length = 100`, `target-version = "py310"`.

**TypeScript:** strict TypeScript, `moduleResolution: Bundler`, no `any`.

## Reporting bugs

Open an issue and use the provided template. Include:
- What you tried (minimal repro preferred)
- What you expected
- What actually happened
- Version info (`reflara.__version__` / npm package version)

## License

By contributing you agree that your contributions will be licensed under the MIT License.
