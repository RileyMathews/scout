# AGENTS.md

Guidance for coding agents working in this repository.

## Project Snapshot

- Language: Rust (edition 2024)
- Crate type: single binary crate (`scout`)
- Main entrypoint: `src/main.rs`
- Core modules:
  - `src/db.rs`: PostgreSQL connection and schema introspection
  - `src/model.rs`: graph/data model and join-path logic
  - `src/commands/dev.rs`: CLI dev outputs (pretty/json)
  - `src/tui/mod.rs`: terminal UI and keyboard handling
- Local DB bootstrap:
  - Docker service in `docker-compose.yml`
  - SQL fixture in `test_data/populate_test_schema.sql`

## Source-of-Truth Agent Rules

Checked for additional agent instruction files:

- `.cursor/rules/`: not present
- `.cursorrules`: not present
- `.github/copilot-instructions.md`: not present

If any of these files are added later, treat them as high-priority guidance and update this file.

## Build, Lint, and Test Commands

Run commands from repository root: `/home/riley/code/scout`.

### Build / Compile

- `cargo check`
  - Fast compile validation without producing release artifacts.
- `cargo build`
  - Standard debug build.
- `cargo build --release`
  - Optimized release build.

### Formatting

- `cargo fmt`
  - Apply Rustfmt formatting.
- `cargo fmt -- --check`
  - CI-style formatting check (fails on diff).

### Linting

- `cargo clippy --all-targets --all-features`
  - Preferred lint command for agents.
- `cargo clippy --all-targets --all-features -- -D warnings`
  - Optional stricter mode when you want lint-clean output.

### Tests

- `cargo test`
  - Run full test suite.
- `cargo test -- --nocapture`
  - Run tests and keep stdout visible.

### Run a Single Test

Use a test name substring or fully-qualified path:

- `cargo test join_path_finds_direct_connection`
- `cargo test model::tests::join_path_finds_direct_connection`
- `cargo test tui::tests::fuzzy_score_prefers_exact_over_subsequence`

Useful single-test variants:

- `cargo test join_path -- --nocapture`
- `cargo test join_path_finds_multi_hop_connection -- --exact`

### Local Environment / DB Setup

- `just setup`
  - Starts PostgreSQL via Docker Compose and executes SQL fixture.
- Equivalent manual steps:
  - `docker compose up -d postgres`
  - `psql -f test_data/populate_test_schema.sql`

## Runtime / Manual Verification Commands

- `cargo run -- --help`
- `cargo run -- --dev-list-tables --schema public`
- `cargo run -- --dev-fk-graph --format json`
- `cargo run -- --dev-table users`
- `cargo run -- --dev-join-path-from organizations --dev-join-path-to users`
- `cargo run -- --tui`

DB connection inputs used by code:

- psql-style flags: `-h/--host`, `-p/--port`, `-U/--username`, `-d/--dbname`, positional `[DBNAME] [USERNAME]`, `-w/--no-password`, `-W/--password`
- psql-style env vars: `PGHOST`, `PGHOSTADDR`, `PGPORT`, `PGUSER`, `PGPASSWORD`, `PGDATABASE`, `PGOPTIONS`, `PGAPPNAME`, `PGCONNECT_TIMEOUT`, `PGSERVICE`, `PGSERVICEFILE`, `PGPASSFILE`
- Service/password files:
  - service file from `PGSERVICEFILE` or `~/.pg_service.conf`
  - password file from `PGPASSFILE` or `~/.pgpass`
- Default fallback values when unset:
  - port: `5432`
  - user: shell user (`$USER`), fallback `postgres`
  - database: same as resolved user

## Code Style Guidelines

These conventions reflect the current codebase style and should be preserved.

### Imports and Module Layout

- Keep `use` statements grouped at file top.
- Prefer stable ordering and minimal imports.
- Import crate modules explicitly with `crate::...`.
- Keep module declarations in `main.rs` concise (`mod ...;` lines).
- Avoid wildcard imports unless there is clear local precedent.

### Formatting and Readability

- Always run `cargo fmt` after edits.
- Favor short, focused functions unless shared state requires larger blocks.
- Break long chained calls across lines as rustfmt formats them.
- Prefer early returns over deep nesting.
- Use clear, descriptive variable names (`target_distance`, `current_table`).

### Types and Data Modeling

- Prefer explicit domain structs/enums over ad hoc tuples in public interfaces.
- Derive traits intentionally (`Debug`, `Clone`, `Serialize`, etc.) to match usage.
- Prefer borrowing (`&str`, slices) for read-only inputs; own `String` only when needed.
- Use `TableRef`/`SchemaGraph` domain types instead of raw string pairs when possible.
- Keep graph/table logic in `model.rs`; avoid scattering domain logic across UI code.

### Naming Conventions

- Types: `UpperCamelCase` (`SchemaGraph`, `ForeignKeyEdge`).
- Functions/methods: `snake_case` (`load_schema_graph`, `join_paths`).
- Variables/fields: `snake_case`.
- Test names: behavior-oriented, descriptive `snake_case`.
- Prefer names that describe role, not implementation detail.

### Error Handling

- Use `anyhow::Result` for fallible top-level flows.
- Add context to external/IO failures with `Context`/`with_context`.
- Use `bail!` for invalid CLI combinations and user-actionable failures.
- Use `ok_or_else` with useful error messages for missing entities.
- Avoid `unwrap()` in non-test code.
- In `main`, keep user-facing failures concise and exit non-zero.

### CLI and Output Behavior

- Maintain dual output modes (`Pretty` and `Json`) where already supported.
- Keep pretty output readable and stable for humans.
- Keep JSON output machine-friendly and structured.
- Validate flag combinations before executing expensive work.

### Database and SQL Conventions

- Keep SQL readable with multiline strings and aligned clauses.
- Preserve explicit ordering in queries where deterministic output matters.
- Use typed extraction from rows for clarity.
- Group related data transforms close to query execution.

### TUI Conventions

- Keep mode transitions explicit via small enums (`Mode`, `FocusPane`, etc.).
- Keep keyboard handling split by mode.
- Preserve existing keybinding patterns unless intentionally changing UX.
- Prefer pure helper functions for scoring/matching logic.

### Testing Expectations

- Add unit tests near modified logic (`#[cfg(test)] mod tests`).
- Test behavior, not internal implementation details.
- For pathfinding/scoring, include positive, negative, and edge-case coverage.
- Keep tests deterministic and independent of live DB when possible.

## Agent Workflow Recommendations

- Before finalizing: run `cargo fmt -- --check`, `cargo clippy --all-targets --all-features`, and `cargo test`.
- If changing only logic in one area, at minimum run the nearest single test plus full `cargo test` before handoff when feasible.
- Do not introduce unrelated refactors in the same change.
- Keep patches focused and easy to review.

## Notes for Future Updates

- If Cursor/Copilot rule files are introduced, add a dedicated section summarizing and linking them.
- If CI is added, mirror CI command truth here.
- If workspace structure changes (multiple crates), split commands per crate.
