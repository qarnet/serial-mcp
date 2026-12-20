---
id: PB-043
title: Configure OpenCode V2 and document V1 and V2 serial setup
status: Done
assignee: []
created_date: '2026-12-20 15:04'
updated_date: '2026-12-20 16:13'
labels:
  - 'area:documentation'
  - 'area:mcp'
  - 'size:S'
dependencies: []
priority: p2
type: docs
ordinal: 2390
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
### Problem
The project uses V1 syntax and a shell-only launcher. Its allowlist includes unrelated terminals. The guide does not distinguish consumer and development setups.

### Desired outcome
OpenCode V2 can discover this checkout’s server without an interactive shell. Users of either client version can configure an installed release.

### Scope
Update project configuration, examples, and the agent guide. Verify discovery without hardware.

### Non-goals
No server behavior changes, device I/O, global installation, trust changes, or documentation-service sign-in.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 OpenCode V2 discovers the source-matched serial tools outside the development shell after a documented prebuild.
- [x] #2 Users can choose a labelled V1 or V2 example for installed serial-mcp and verify the connection.
- [x] #3 The effective project configuration limits serial access, excludes shared PTYs, removes Zephyr docs and leaves Nordic disabled.
- [x] #4 The development command fails when its source build is missing instead of using serial-mcp from PATH.
- [x] #5 JSON parses, the vendored V1 schema check passes, and V2 accepts the native configuration. The guide explains the schema coverage and replaces ambiguous source and HTTP examples.
<!-- AC:END -->

## Implementation Plan

<!-- SECTION:PLAN:BEGIN -->
1. Use the existing flake app in native V2 project config. Verify a missing build fails with an older release on PATH, then prebuild with the locked flake.
2. Separate installed V1 and V2 examples from the development setup. Check JSON, guide links, and the offline config_schema_validation suite.
3. Inspect isolated OpenCode configuration and MCP status, then check stdio tools/list without access to host devices. Run nix flake check, backlog doctor and git diff --check.
<!-- SECTION:PLAN:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Before prebuilding, running the project command with --version returned exit 1 and no stdout for the missing derivation, with serial-mcp 0.9.3 available on PATH. The app resolves to the same 0.9.4 package as the dev shell. The command disallows local and remote builds, lock updates and substitution at startup.

The guide JSON matches the two consumer files. Relative links and OpenCode anchors resolve. With private /dev, empty /sys, isolated networking and a temporary home, both example commands returned 25 tools over stdio on installed 0.9.3 (legacy initialize and modern discovery). OpenCode 2.5.1 loaded the V2 permissions, connected, and listed the resource catalog. V1 client unavailable: checked the official V1 documentation and legacy wire protocol separately.

The first cold prebuild hit a rustc 1.97.1 internal error compiling rmcp during blob_resources. The full x86_64-linux nix flake check --max-jobs 1 --cores 4 --no-update-lock-file passed, including both blob tests, the seven offline config_schema_validation tests and registry checks. The build log reports 996 Rust tests passed, 0 failed, 2 intentionally ignored. An offline recheck passed after the flake comment update.

In a private device and network namespace, OpenCode 2.5.1 loaded both ask rules, connected after initial pending status and listed resources. Its child executable matched result/bin/serial-mcp (0.9.4), with exactly /dev/ttyACM0 and /dev/ttyUSB0 allowed. The configured command returned 25 tools via server/discover and tools/list. V2 also connected with the V1 example via compatibility loading and with the documented loopback HTTP configuration. No serial tools or resource reads were invoked.

Automatic startup passed without a connect request. In a fresh isolated OpenCode 2.5.1 service with the shared disabled Nordic entry, opencode mcp list and GET /api/mcp reported serial-mcp connected and Nordic disabled. Zephyr was absent. The prebuilt app reported 0.9.4.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-20 15:04
---
The flake already exports serial-mcp-dev as an app. This bounds the change to client setup and guidance. The vendored OpenCode schema predates V2, so verify V2 with the installed client. No dependency on PB-001.
---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
OpenCode V2 now starts the prebuilt serial-mcp-dev flake app from the checkout. The project asks before serial tool calls and resource reads, limits opens to two exact USB serial paths and leaves documentation services to shared settings. The guide separates installed V1 and V2 examples from the Nix and Cargo development paths.

OpenCode 2.5.1 connected automatically to 0.9.4 outside the shell with Nordic disabled and Zephyr absent. Missing builds failed closed despite 0.9.3 on PATH. Both installed examples and the project command exposed 25 tools in isolated stdio checks. The V1 example passed the vendored schema, legacy handshake and V2 compatibility loader. A native V1 client was unavailable.

On Linux x86_64, nix flake check passed (996 Rust tests, including the offline config suite, plus registry checks). cargo fmt --all -- --check, locked all-target build and Clippy, strict cargo doc, four isolated Linux PTY suites and the 100-iteration repeat gate passed. Guide JSON matched the files. Relative links, backlog doctor and git diff --check passed. Hosted CI covers the platform matrix, Actions lock and installer-based MCP compatibility suite.
<!-- SECTION:FINAL_SUMMARY:END -->
