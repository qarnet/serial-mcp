# Product planning

Use the private **serial-mcp** project in OpenProject, either in the web UI
or through the `planning` MCP connection. Check the project and user before
writing. If access is missing, ask the maintainer. Do not initialize a local
tracker or create a second ticket in another project.

OpenProject assigns new work package numbers. Search within this project
for a legacy ID such as `PB-001` before creating work. Keep that ID in
the subject. Do not allocate new `PB` IDs. Use the work package number
for new items. Qualify cross-project references with the repository name.

The [last file-based backlog](https://github.com/qarnet/serial-mcp/tree/245eab42c3825951bf3bb32930edff8f57fca753/docs/product/backlog)
is historical. Original Markdown is attached to migrated work packages,
including the source revision in the filename. Keep these records and
the Git history intact. Links to old task files are evidence, not current
status. Do not restore them when merging an older branch.

## Status and priority

| Product state | OpenProject Task status |
|---|---|
| Backlog | New |
| Ready | New with `[Ready]` in the subject |
| In Progress | In progress |
| Review | In progress with `[Review]` in the subject |
| Blocked | On hold |
| Done | Closed |
| Dropped by the owner | Rejected |

Change status and the subject marker together. Remove obsolete markers.
New alone does not mean Ready. Record blockers, dependencies, acceptance
criteria and evidence on the work package. Preserve the original attachments
when editing the current description. Use Immediate for P0, High for P1,
Normal for P2 and Low for P3.

### Priority

```text
P0  urgent or actively blocking
P1  intended near-term work
P2  useful planned work; normal default
P3  speculative, conditional, or deliberately deferred
```

### Type

```text
feature     new user-visible or product-visible capability
bug         existing behavior is incorrect
research    investigation needed before an implementation decision
refactor    internal structural change, intentionally unchanged behavior
tech-debt   maintenance, build, infrastructure, or accumulated deficiency
docs        documentation is the primary deliverable
```

### Size and area (labels)

Keep size and area in the work package description:

```text
size:S | size:M | size:L        S localized, M several components, L cross-cutting
area:<subsystem>                mcp runtime platform serial rx tx framing
                                protocol profiles capture schema testing ci
                                release distribution documentation security
```

`size:*` may be absent for an early Backlog item; it must be set before
Ready. An L item normally stays Backlog until refined or split.

### Dependencies

Use predecessor relations only for true sequencing. Link independent
related work in the description. Check legacy dependencies in the attached
Markdown before starting an imported item.

## Lifecycle

Direct owner requests can proceed without a new item. Check for existing
work first. A direct request does not override an existing item's readiness,
dependencies or holds. Start tracked implementation only from Ready.

For tracked work, check the acceptance criteria against evidence, pass the
repository gates and fill Final Summary. Link the work package to one PR
whose title starts with the item ID. Record the closure and PR together.
Acceptance is official only when that PR merges into `main`. If changes are
requested or the PR is rejected, reopen in In Progress or Review and fix it.
Review is optional, and Done does not imply a release. Only a human decides
to drop work. Record why in Final Summary and mark it Rejected. Retain
completed and dropped history permanently.

## Definitions

**Definition of Ready** — problem understandable; desired outcome
explicit; scope bounded; non-goals stated; acceptance criteria
observable; dependencies known; size set; no unresolved product
question blocks implementation; the item does not require the
implementation agent to invent product behavior.

**Definition of Review** (before entering Review) — acceptance criteria
checked from evidence; repository gates run; Final Summary records the
implementation, validation commands, and outcomes; required user docs /
reference docs / ADR updates included; known limitations stay within
stated non-goals.

**Definition of Done** (agent-reachable, PR-gated) — acceptance criteria
checked from real evidence; repository gates green; Final Summary filled
with validation commands and outcomes; the Closed work package linked
to one PR titled with the item ID. Acceptance is
official when that PR merges into `main`.

**Blocked** requires a concrete external or technical obstacle recorded
in Implementation Notes. An underspecified item is not blocked; it stays
Backlog.

**Work in progress**: default soft limit is one In Progress item for
this single-owner project unless parallel work is explicitly intended.

## Section ownership

**Product-owned** (implementation agents may not silently change;
refinement may change only when explicitly requested): title, priority,
status, type, Description (Problem / Desired outcome / Scope / Non-goals
parts), acceptance-criteria text.

**Execution-owned**: Implementation Plan, Implementation Notes, Final
Summary, acceptance-criteria checkbox state, validation evidence.

**Shared metadata** (correctable when repository inspection proves the
initial classification wrong; corrections stay visible in task history):
size/area labels, dependencies.
