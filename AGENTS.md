# Contributing to serial-mcp

`CLAUDE.md` links here. Start with the [documentation index](docs/README.md)
for user guides and contracts. Read the contributor notes for the area you change:

- [Server, sessions and MCP compatibility](docs/maintenance/runtime.md#server-and-mcp)
- [Profiles and persistence](docs/maintenance/runtime.md#profile-transactions)
- [Serial I/O, framing and capture](docs/maintenance/runtime.md#serial-io)
- [Test selection, xtask and CI maintenance](docs/maintenance/verification.md)

## Work and acceptance

Direct owner requests can proceed without creating a backlog item.
If the work is already tracked, start implementation only when the item
is `Ready`. Follow [the product contract](docs/product/README.md) for
dependencies, definitions, field ownership and status transitions.

- Use Backlog.md (`nix develop -c backlog task list -s Ready --plain`).
  Change status through the CLI, never by hand. Use the `add-product-backlog-item`,
  `refine-product-backlog-item` and `implement-product-backlog-item` skills
  when available for the corresponding work. Keep subtasks inside the item.
- Respect product ownership of title, priority, status, type, product sections
  of the Description and acceptance-criteria text. Record the plan, notes,
  evidence and checkbox results in the item.
- An agent may mark `Done` and run `backlog task complete <id>` only with
  evidence for the criteria, green repository gates and a Final Summary
  covering decisions, commands and results. Commit the transition and move
  to `completed/` with the work in one PR whose title starts with the
  item ID (for example, `PB-006: ...`).
  Acceptance is official on merge to `main`. For rejection or requested
  changes, return the item to `tasks/` (In Progress or Review), fix and resubmit.
- Retain completed and dropped history. Only a human decides to drop an
  item. Record why in Final Summary before `backlog task archive <id>`.

Use conventional commits (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`)
without attribution footers. Keep changelog bullets short and user-facing.
Put shipped workflows in `docs/guides/`, contracts in `docs/reference/`,
decisions in `docs/adr/`, evidence in `docs/reports/` and procedures in
`docs/maintenance/`. Link active designs in `docs/design/` to their items.
Before retiring a design, preserve durable details and the completed summary.
Before retiring a branch, verify integration under any SHA (history and
content) or deliberate abandonment. Park unique unfinished work in an item
and design. Get approval before deleting a design or branch.

## Invariants

- Check the port allowlist **before** `ConnectionManager::open()`.
  Share connections, RX pumps, rings, cursors, budget, stores, port provider
  and event hub across handlers, including stateless HTTP requests.
- Use exact rows in `src/mcp_protocol.rs` for lifecycle, capabilities and
  caching. Preserve preferred `2026-07-28` discovery/stateless and permanent
  `2025-11-25` initialize/session support. Never infer support from SDK
  versions or dates. Follow the [admission and test policy](docs/reference/mcp-version-compatibility-policy.md).
- Keep `read` seek and shared-cursor consumption atomic. Preserve raw bytes
  through hex fallback. `capture_boot` uses a private cursor and a gated
  purge/mark/reset. Serialize line pulses and release lines on cancellation
  and error. Keep profile commits consistent even if the caller cancels.
- Persistent capture is disabled by default. Enforce the configured root,
  portable filenames, file/count/total quotas and atomic no-clobber writes.
- Distinguish malformed requests from operational tool failures (normally
  `is_error: Some(true)`). Give every tool a `title` and `output_schema`.
  For unsigned `JsonSchema` fields use `#[schemars(schema_with = "crate::schema_helpers::uint_schema")]`
  or `option_uint_schema` for `Option<uN>`. Add `#[serde(default)]` when
  skipping `None`. Extend `serial::schema`'s `check_schema!` list to guard
  against nonstandard `uint*` formats and falsely required fields.
- Do not use `unwrap`, `expect`, `println!`, `todo!()` or `unimplemented!()` in
  production. Use `.lock().expect("X mutex poisoned")` for standard mutexes;
  tests may unwrap. Explicit unsafe Rust needs an adjacent `SAFETY` comment
  and linked rationale covering scope, alternatives, invariants, risks,
  verification limits and review triggers. The [PTY rationale](docs/reference/unsafe-code.md)
  covers only that test site.

## Verification

Use the pinned toolchain (`rust-toolchain.toml`, or `nix develop`).
Linux needs libudev development files and pkg-config. No hardware is required.
Match [CI](.github/workflows/ci.yml) from the repository root:

```bash
export RUSTFLAGS="-D warnings"
cargo fmt --all -- --check
cargo build --all-targets --locked
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
nix flake check
```

Linux x86_64 CI also requires these explicit real-PTY runs. Neither broad
`cargo test` nor `xtask test-all` runs the ignored repeat:

```bash
cargo test --locked --test device_fixture -- --test-threads=1
cargo test --locked --test device_command_parity -- --test-threads=1
cargo test --locked --test device_framing_parity -- --test-threads=1
cargo test --locked --test device_protocol_parity -- --test-threads=1
cargo test --locked --test device_parity_repeat public_boundary_repeat_gate -- --ignored --test-threads=1
```

The full MCP gate is `bash scripts/test-mcp-compat.sh` on Linux. It requires
Node.js (CI: 22.19.0), npm, curl and GNU timeout. Obtain authorization for
the install and network access first: it runs `npm ci --ignore-scripts`
in `compat/mcp-validation`, then uses local binaries only (never `npx`).
It covers focused Rust suites, the historical rmcp client over stdio and
HTTP, both official conformance sets and the Inspector smoke.

Focused tests, xtask and direct Python builder tests are diagnostics.
`nix flake check` owns registry builder acceptance.
See [commands and test coverage](docs/maintenance/verification.md).

### Hardening (scheduled)

Weekly fuzz and mutation jobs run separately from PR checks, as does
network schema drift. See [CI maintenance](docs/maintenance/verification.md#ci-maintenance).

### Coverage boundaries

- `tests/protocol_compatibility.rs` — version-indexed compatibility matrix indexed by exact `TestProtocol::{V2026_07_28,V2025_11_25}` (a table-driven coverage lock compares `TestProtocol::ALL` against the raw `server/discover` `supportedVersions` wire output) plus cache wire proofs: typed modern `ttlMs: Some(0)` / `cacheScope: Private` on every cacheable family and typed legacy absence; raw modern `ttlMs: 0` / `cacheScope: "private"` presence and raw legacy absence; `resultType` modern-present/legacy-absent; cursor-page behavior of the manual `tools/list`/`prompts/list` handlers. Raw expectations are fixture-local, never derived from production `src/mcp_protocol.rs`.
- `tests/config_schema_validation.rs` validates Claude Code, Codex and OpenCode V1 offline. It registers the vendored `models.dev` document under its original URI, rejects other network lookups and fails on missing or malformed fixtures. Only the ignored case fetches current upstream schemas. The snapshot predates OpenCode V2: check `example-configs/opencode-v2.json` and the root development config [with the V2 client](docs/guides/agent-configuration.md#check-the-connection).
- Required Linux real-PTY fixture targets are `tests/device_fixture.rs` (7), `tests/device_command_parity.rs` (19), `tests/device_framing_parity.rs` (8), and Linux-only `tests/device_protocol_parity.rs` (15). Linux x86_64 CI runs all four explicitly after ordinary `cargo test`. macOS arm64 runs normal Rust build/test/clippy; these Linux-only targets compile as zero tests there, while controlled-backend coverage remains active. Windows runs normal Rust build/test/clippy plus controlled-backend coverage. Linux x86_64 also runs ignored `device_parity_repeat::public_boundary_repeat_gate` explicitly: 100 fixed-order public MCP lifecycles, seed `0x50484153455f4545`, with bounded real fixture/server/client teardown.

## Release workflow

A trusted push to `main` after successful build/test, Nix and MCP jobs
can publish binaries and the crate. Registry publication runs after a
successful release job **even without a version bump**, including when
the release already exists. PRs cannot invoke these privileged calls.
Keep versions in `Cargo.toml`, the root `Cargo.lock` entry and `server.json`
in sync. Never commit generated `packages` to the metadata template.
See [release and registry controls](docs/maintenance/verification.md#release-and-registry)
and [Actions dependency maintenance](docs/maintenance/actions-dependencies.md).
