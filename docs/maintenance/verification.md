# Choosing checks for serial-mcp

Start with the [required checks](../../AGENTS.md#verification). Use the
commands below to isolate failures. A focused pass covers only the named
behavior. All commands start at the repository root.

## Diagnostics

```bash
cargo test --locked --lib
cargo test --locked --test allowlist
cargo test --locked --test http_integration
cargo test --locked --test stdio_integration
cargo test --locked --test resource_subscriptions
cargo test --locked --test protocol_compatibility
cargo test --locked --test config_schema_validation
cargo test --locked --test serial_pty
python3 -m unittest discover -s scripts/tests -v
```

Append a test name to narrow a Cargo run. `serial_pty` requires Linux.
The offline Python command helps debug manifest generation. Acceptance
uses `registry-manifest-builder-tests` in [flake.nix](../../flake.nix)
via `nix flake check`. Keep `scripts/` and `schemas/` in the Nix source
filter so missing fixtures fail hermetic checks.

| Change | Evidence to look for |
| --- | --- |
| Tool schema | `verify_all_tool_schemas`, `serial::schema` in `src/serial/mod.rs` and catalog count. Guard all unsigned formats including `uint8` and `uint16`, plus optional `PortInfo` fields (history: `b12b09fd`, `bc37a0b0`). |
| Opening ports | `tests/allowlist.rs` through HTTP. Inject `ControlledConnectionOpener` from `tests/common/controlled.rs` for portable tests and use real Linux PTYs for `SystemConnectionOpener`. |
| Profiles | Library migration and revision tests plus `tests/http_integration.rs` for real restart, shared sessions, concurrent processes, bad files and Unix write failure. Use `TestServerBuilder` in `tests/common/mod.rs` for custom stores, provider and security. |
| Capture | Controlled HTTP line transitions, immediate bytes, cancellation, release failure, arm-only, wrap and disconnect. Test export snapshots, filename rejection, symlinks, competing writers, quotas across restart and usable connections after failure. Check startup on both transports. |
| Transport | Spawn the binary for stdio and raw HTTP. Exercise `TestProtocol` clients in `tests/common/{mod,spawned}.rs`. Verify resource hints after append, independent listeners, duplicate requests, lag recovery, cancellation and port changes in `tests/resource_subscriptions.rs`. |
| Data handling | `tests/blob_resources.rs` for blobs and templates, `tests/tx_session.rs` for TX integration, `tests/proptest.rs` for boundaries and `tests/protocol_emulator*.rs` for protocol behavior. |

### Local test runner

```bash
cargo run --manifest-path xtask/Cargo.toml -- build-test-assets
cargo run --manifest-path xtask/Cargo.toml -- print-paths
cargo run --manifest-path xtask/Cargo.toml -- test
cargo run --manifest-path xtask/Cargo.toml -- test-all
```

`build-test-assets` builds the binary. `print-paths` resolves its path.
`tests/common/binaries.rs` and `tests/common/spawned.rs` can build missing
assets on first use. `test` prebuilds in a disposable direct child of
`target/` and runs unit, Linux PTY fixture/command/framing/protocol, stdio
and blob suites. `test-all` adds HTTP. Both default to one test thread and
omit the ignored repeat and network drift checks. Failures and interruptions
retain the target. Append `--keep-test-target` to retain it on success too.
The outer `xtask/target/` launcher cache is separate.

For catalog changes run `cargo run --manifest-path xtask/Cargo.toml -- agent-eval`.
The deterministic evaluator writes `report.json` and `report.md` under
`target/agent-interface-eval/`. Options take paths: `--output-dir`, `--baseline`
and `--write-baseline`. Preserve the [historical baseline](../reports/agent-interface-baseline.json)
(26 tools before `capture_boot`). The [evaluation](../reports/agent-interface-evaluation.md)
distinguishes modeled candidates from implemented tools. Keep the 25-tool
`server::tool_catalog()` count, fixture and smoke expectations in sync when
changing the catalog. Teach the same workflow in the README, instructions,
prompts and tool descriptions: `list_ports`, bare `open`, `transact` or
`read`/`write`, then check persistence. Reserve `open_profile` for explicit
selection and `rollback_profile` for recovery.

## MCP compatibility

Use the [shared runner](../../scripts/test-mcp-compat.sh) with the
[prerequisites and install authorization](../../AGENTS.md#verification).
The [compatibility policy](../reference/mcp-version-compatibility-policy.md)
defines the pinned scenarios, report paths and expected failures.
CI delegates to the same runner. Preserve bounded execution, local locked
tools, exact spec versions and nonzero exits. Never add fixture endpoints,
run `--suite all` or mask unexpected failures or stale baseline entries.

For standalone checks of the historical client:

```bash
cargo fmt --manifest-path compat/rmcp-1-client/Cargo.toml --all -- --check
cargo clippy --locked --manifest-path compat/rmcp-1-client/Cargo.toml --all-targets --target-dir target/mcp-compat-rmcp-1 -- -D warnings
```

Keep [the fixture](../../compat/rmcp-1-client/Cargo.toml) independent of
server internals, unpublished and locked to exactly rmcp 1.7.0. Its
[lockfile](../../compat/rmcp-1-client/Cargo.lock) pins the crate checksum.
Check identity, negotiated legacy version, tools, resources, templates,
prompts and `compute_checksum` (`111` / `6F`) over both transports.
The [Inspector smoke](../../scripts/inspector-smoke.mjs) tests modern
interoperability separately. Keep the temporary `protocolEra: "modern"`
config because ad-hoc URLs default to legacy. Require noninteractive JSON,
bounded commands and connection timeouts, unique tools, both resources,
both prompts and the checksum result.

## CI maintenance

Keep `rust-toolchain.toml` and the Rust pins in CI, release, schema drift
and mutation jobs aligned. Nix reads the root pin. Follow the
[Actions update procedure](actions-dependencies.md) for workflow changes.
Regenerate with `gh actions-lock`, review both diffs and run
`gh actions-lock --verify`. Never hand-edit the lock or automate `--accept-moved`.

The ignored `cargo test --locked --test config_schema_validation -- --ignored`
fetches upstream schemas. Run only with network authorization. Scheduled
drift owns this check. Ordinary tests validate Claude Code, Codex and
OpenCode V1 offline. Check OpenCode V2 [with the client](../guides/agent-configuration.md#check-the-connection).

[Hardening](../../.github/workflows/hardening.yml) runs weekly or manually,
outside PR gates. Keep both jobs bounded and retain artifacts on failure:

- Sync the fuzz nightly with `fuzz/rust-toolchain.toml` so the root toolchain
  cannot override sanitizer support. Keep the 300-second fuzz budget inside
  the 600-second timeout to allow a cold build (360 seconds was insufficient).
- Run both mutation shards with identical checksum and parser filters,
  baseline checks, four workers, incremental compilation and locked library
  tests. Preserve the 120-second mutation timeout and 2400-second outer
  timeout. Missed mutants and timeouts fail the job.

Windows uses controlled backends. Do not install privileged virtual COM
drivers on hosted runners. See the [Windows investigation](../reports/windows-serial-e2e-investigation.md)
before reconsidering coverage on a signed-driver runner or approved design.

## Release and registry

[CI](../../.github/workflows/ci.yml) passes the immutable trusted `main`
push SHA into [release](../../.github/workflows/release.yml) and then
[registry publication](../../.github/workflows/publish-mcp-registry.yml).
Preserve both event/ref checks and dependencies. `build.rs` supplies
`GIT_HASH`, `GIT_HASH_AVAILABLE` and `BUILD_TARGET`.

1. Derive the version from `Cargo.toml` and expose it even when the GitHub
   release already exists. Retry leftover drafts. Attach Linux x86_64 and
   aarch64 GNU, macOS arm64 and Windows x86_64 MSVC binaries before publishing
   the draft, which creates the immutable tag. Skip an existing crates.io
   version. Manual [dry runs](../../.github/workflows/release-dry-run.yml)
   have read-only contents access and produce Actions artifacts only.
2. The registry job uses the release version output even on a release skip.
   Validate strict version input before any tag or path use. Run trusted
   code with full history. Read `git show v<version>:server.json` only as
   data. Require a published release and skip an exact existing registry
   version. [Backfill](../../.github/workflows/publish-mcp-registry-backfill.yml)
   uses the dispatch SHA, read-only contents and OIDC without secrets.
3. Require all four downloaded assets and matching GitHub metadata.
   The [offline builder](../../scripts/build_registry_manifest.py) rejects
   mismatched versions, prefilled packages, duplicate or unexpected metadata,
   missing, empty or nonregular assets, size differences and missing or
   mismatched SHA-256 digests before atomic output. Preserve package order.
   Validate via `nix shell .#jsonschema-cli` independently of the server
   build, then publish with `mcp-publisher` via OIDC.
4. On trusted release or registry failure, preserve the single automation
   issue with run URL, SHA and results. The notifier needs only issue write
   access, no checkout, and passes values through environment variables.
