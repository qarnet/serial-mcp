# Serial MCP maintenance checkpoint

Paused on 2026-12-12. Resume only after further instructions. This branch
contains the handoff on top of release candidate `659ba8a1`. Keep the handoff
out of the release and main.

## Objective and progress

Review compatibility, integrate the approved dependency PRs, investigate
scheduled hardening failures and prepare the 0.9.4 draft. The checkout was
clean before this checkpoint. All product and CI changes were already pushed.

- `main` and `origin/main` were at `96831977` after merging #102–#105 in order.
  Each PR passed checks against the current base. Dependabot advanced
  jsonschema to 0.65.0 during review. The final set includes rmcp 3.12.0,
  nix 0.32.0 and rmodbus 0.13.0.
- `fix/hardening-mutation-shards` at `e9350386` splits mutation tests across
  two runners. Rebuilding mutations exhausted the time budget on one runner.
  Both shards retain the baseline, filters, four workers and time limits.
- `fix/nix-store-restore` at `c216d12d` is [PR #106](https://github.com/qarnet/serial-mcp/pull/106).
  The [main run](https://github.com/qarnet/serial-mcp/actions/runs/49018018378)
  failed on a same-version cache hit after #105. Versioned keys alone failed
  because the [cache action](https://github.com/nix-community/cache-nix-action/issues/372)
  expects nine ValidPaths columns and receives ten. #106 removes the cache
  steps and regenerates actions.lock. The full flake check runs uncached.
- `chore/next-patch-release` at `659ba8a1` is [draft #101](https://github.com/qarnet/serial-mcp/pull/101).
  It includes both fixes, refreshed release notes, patched cross-spawn and ws
  validation dependencies, and replacements for yanked Rust dependencies.

## Verification

- The combined dependency build passed 996 Rust tests with two ignored.
  The [final draft CI](https://github.com/qarnet/serial-mcp/actions/runs/49018405046)
  passed all platforms, Linux PTY including the 100-cycle gate, Nix,
  formatting, Clippy, Actions verification, historical rmcp 1.7.0 over
  stdio and HTTP, both protocol conformance sets against the expected
  baseline, and Inspector. The validation install reported zero vulnerabilities.
  Local `cargo package --locked` passed without warnings. The binary reported
  0.9.4. No release was published.
- [Hardening](https://github.com/qarnet/serial-mcp/actions/runs/49013578429)
  passed on the hardening branch. Both shards finished in 20–21 minutes,
  with 59 caught and seven unviable mutations. All three fuzz targets passed.
- [#106 CI](https://github.com/qarnet/serial-mcp/actions/runs/49018378047)
  passed. The main failure remains until the fix lands.

## Outstanding decisions and resume

The merge exception covered #102–#105. Leave #106 for human review and
keep #101 in draft. Publication requires a separate decision because the
version bump triggers the release pipeline. The hardening and validation
updates are pending in #101. Four validation-tool alerts were still open on
main at the last check. Recheck branch protection and CI after any base
change. Preserve older unmerged branches and all existing checks.

After the pause is lifted, use the approved direnv shell and authenticated
GitHub CLI for qarnet/serial-mcp. Review the shared and repository instructions
first. Run these commands from the repository root with a clean working tree.

```bash
cat /srv/org/home/AGENTS.md AGENTS.md
git status --short --branch
git fetch --no-tags origin main chore/next-patch-release
git switch chore/next-patch-release
direnv exec "$PWD" gh pr view 106 --json state,mergeStateStatus,headRefOid,statusCheckRollup
direnv exec "$PWD" gh pr view 101 --json state,isDraft,mergeStateStatus,headRefOid,statusCheckRollup
direnv exec "$PWD" gh run list --branch main --limit 5
git log --oneline -5 origin/main
```

If GitHub has advanced the draft, compare it with the local branch before
making changes. Follow AGENTS.md for the locked Rust, Nix and MCP gates.
