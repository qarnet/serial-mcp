# Runtime change guide

Use the [test map](verification.md) to choose a regression test and the
[contributor checks](../../AGENTS.md#verification) for the full gates.
Paths below start at the repository root.

## Server and MCP

`src/main.rs` selects stdio or HTTP (`/mcp`), resolves CLI limits and builds
shared dependencies. Use `SerialHandler::builder()` in `src/server.rs`.
Its defaults are ephemeral profiles and disabled captures. `SerialHandler::new()`
tries the OS profile store and warns on ephemeral fallback. Production startup
instead fails on an unavailable default config directory or invalid profile
file. `--profiles-path` selects an explicit store.

HTTP can construct a handler per request. Inject one `ConnectionManager`,
`ProfileStore`, `CaptureStore`, `PortProvider`, `ResourceEventHub` and
`Arc<RxSessionManager>` per process through the handler factories. Construct
RX sessions with the shared budget and hub. Otherwise two stateless calls can
lose access to the same pump, ring and cursor. Exercise this with
`stateless_requests_share_session_ring_and_cursor`.

Call `SerialHandlerBuilder::build_http_factory` once per HTTP server. Pass
the factory to the HTTP service and keep the supervisor handle. Calling
`build()` per request starts a new polling task each time. Cancel the server
token and await the supervisor to stop polling and drain pending retries.
`tests/http_reconnect.rs` checks task counts and Linux PTY recovery between
clients.

### Wire behavior

Follow the [version policy](../reference/mcp-version-compatibility-policy.md).
Use `SUPPORTED_PROTOCOLS` and exact `policy_for` lookups for version order,
admission and capabilities. Use `ServerConfig` and `ClientConfig`; initialized
test clients request `2025-11-25` explicitly, never SDK `LATEST`.

- Mount `src/http_transport.rs::router` in production and tests. Disable
  legacy session mode on the request's service clone only for an exact
  discovery/stateless header row. Leave SDK header and metadata validation
  intact, including `Mcp-Method`, `Mcp-Name` where applicable and matching
  `MCP-Protocol-Version` and `_meta`.
- `get_info()` must return the modern view because rmcp intersects subscription
  requests with its capabilities. `discover()` uses `DiscoverResult::from_server_info`.
  `initialize()` rejects other versions before peer bookkeeping, then calls
  `context.peer.set_peer_info(request.clone())` for legacy and returns the
  common tools/resources/prompts/completions view without subscriptions.
  Neither view advertises logging, list changes or tasks.
- Modern `initialize` returns HTTP 404 / `-32601` without a session ID.
  Modern `ping`, `logging/setLevel` and `resources/subscribe` or
  `resources/unsubscribe` also return 404 / `-32601`. Legacy `ping` works;
  legacy resource subscribe/unsubscribe and `subscriptions/listen` return
  `-32601` over SSE 200. Distinguish invalid metadata (400) from an unknown
  resource (modern `-32602` over 200/SSE, legacy `-32002`).
- Only `ImmediatePrivate` through `cache_fields_for` grants `ttlMs: 0` and
  `cacheScope: "private"` on tools, resources, resource templates and prompts
  lists and complete resource reads (`read_result_with_cache_fields`).
  Omit both for legacy and unknown versions. Leave discovery to rmcp.
  Don't add fields to calls, prompt retrieval or completion.
- Keep manual `tools/list` and `prompts/list` over the same routers, with
  `paginate` and page size 100. Keep `get_prompt` manual too. Reintroducing
  `#[prompt_handler]` can replace those methods and silently lose cache fields.

### Resource hints

`src/resource_events.rs` uses a bounded broadcast hub (256). Publishers must
never wait for listeners. Accept concrete ports, connections, detail, raw
and log URIs via `is_subscribable_uri`. Strip templates, unknown URIs and
list-change flags. Deduplicate in first-request order in both
`accepted_subscription_filter` and `listen`: rmcp's left-biased intersection
can echo valid duplicates in the acknowledgement. Test the acknowledged set
and order, then prove one hint per URI on lag recovery. Ignore unrelated
events. Hints contain no payload and never move a cursor.

- Publish detail/raw/log only after successful ring append and outside
  `pump_gate`. Open/close publish connections and detail. Successful state,
  line-control, write and transact operations publish detail; clearing logs
  publishes log; input/both flush publishes detail and raw.
- `PortWatcher` compares sorted snapshots every second. Establish the baseline
  on first success, retain it across errors, ignore reordering and call
  `shutdown_and_join` on shutdown.

## Profile transactions

Follow the [device profile guide](../guides/device-profiles.md) for wire
examples. `src/serial/port_info.rs` supplies one `PortProvider` for listing,
identity capture, selection, resources and completions. In `src/tools/port_ops.rs`:

1. Preview with one `list_fresh()` and `compute_profile_matches` per listing.
   Return `profile_matches` in port order, including empty results. Use the
   same map for `serial://ports`. Never mark used during preview. Report
   corrupt stores as tool errors.
2. Use `src/profiles.rs` for identity, selectors and ranking. Automatic reuse
   requires unique live USB VID/PID/nonempty serial identity including
   interface. Duplicate fingerprints disqualify every duplicate. Weak matches
   with nonempty selectors are ineligible. Only a unique maximum last-use
   timestamp wins (`None` oldest, names never break ties). Explicit
   `open_profile` rejects multiple live matches and reports actual confidence.
3. Decide `SessionPlan` before hardware open. `OpenOverlay` resolves explicit
   fields over profile over built-ins (baud 115200); validate profile defaults
   and compute dirty state first. Check the allowlist. After open, obtain the
   connection once, start RX, then mark used or create and bind a profile.
   Every successful open reports `profile`. Metadata failure leaves the
   working port open and reports `last_persistence_error`.
4. Allocate generated names atomically (normalized label up to 32 characters,
   `serial-device` fallback, suffixes `-2`, `-3`, …). Start revision and
   use count at 1. `mark_used` advances use count and monotonic last-use
   time without adding a revision. `save_profile` snapshots connection
   `rx_buffer_size`; new names are user-owned, overwrites keep the target flag.

`src/profile_store.rs` reads schema v1 into v2 in memory and rejects 0 and
future versions. Serialize writes with the local async mutex, then in
`spawn_blocking` lock `<file>.lock`, reload, write a `NamedTempFile`,
`sync_all`, rename and publish the cache **before unlocking**. Cancellation
of the waiter must not leave the cache behind disk. Never publish failed
writes. Conditional no-ops and apply errors refresh from disk without a
write. Return effective defaults from the transaction, not a second lookup.

Hold `learning_lock` across live mutation, `effective_defaults()` snapshot,
revision compare-and-swap and binding update. Cover open overrides,
`reconfigure`, `set_flow_control`, connection `configure` and dirty retries
after clean close. `src/learning.rs` distinguishes transient, unchanged,
persisted and failed results. Hardware failure skips persistence. Persistence
failure after hardware success reports `profile_persistence.state="failed"`
and dirty state without reversing the operation. Only conflicts or missing
profiles make the binding stale; plain I/O failures remain retryable.

Keep five prior snapshots. Rollback checks `expected_revision` and restores
a retained snapshot as a new revision. Mark affected bindings stale and
dirty, report `active_connections_unchanged` and leave hardware alone.
Refuse deletion while locally bound and list the connection IDs.
Logging settings are profile-only. Never learn line pulses, BREAK, cursor,
flush, payloads, encoding, match, per-call framing/parser/protocol overrides,
health, reconnect counters or logs. Obsolete `poll_interval_ms` disappears
on the next durable rewrite.

## Serial I/O

The handler passes its shared RX registry through `port_ops::close_with_rx`.
Once the connection manager removes an ID, its teardown task must stop that
ID's pump and return the ring budget before releasing the port reservation.
Keep this cleanup in the task: the handler can be cancelled, and a close
error still retires the ID.

If `open` or `open_profile` cannot allocate a ring, roll back the registered
port before returning the budget error. A late read or transaction must
not recreate a ring for a closed ID. Each handler's TX worker retires its
entry on close, even if another handler closed the connection.

Capture reconnect settings before locking I/O. Under the I/O lock, recheck
whether another retry succeeded before marking the connection as reconnecting.
This keeps a cancelled waiter from blocking automatic recovery. Hold the lock
through native setup so close cannot release the port while an open is in flight.

See [RX and reading](../guides/rx-and-reading.md) and
[protocol presets](../guides/protocols.md). `src/tools/io_ops.rs` uses
`src/precedence.rs::resolve_field` per field: explicit argument, call
preset, connection default, connection preset. Keep `rx_parser` beside
`rx_framing`. Use tagged objects such as `{"type":"nmea0183"}` and
`{"type":"now"}`. Share TX decoding and framing between `write` and
`transact`; the latter defaults to the live edge to skip pre-write history.

- `src/rx_session.rs` pumps into `src/rx_ring.rs`. Apply `from` to the shared
  cursor before reading. Run history and live bytes through the same pipeline.
  `bytes_returned` is cumulative. `max_buffered_bytes` belongs to connection
  defaults, mutable via `configure`, never a per-read argument.
- Raw matching in `src/match_config.rs` uses `Matcher::push_bounded` for
  history and live bytes. Even on `NoMatch`, retain at most the byte limit
  plus overlap (literal length saturating minus one, regex/glob 256).
  Advance the base by bytes removed so indexes stay global until reset.
  A truncated glob line is partial unless preceded by LF. Cap literal
  context at the byte limit; regex/glob have no shaped context.
- `src/tools/rx_consume.rs` dispatches framed data through `RxFrameSink`.
  Reset matcher base, window and context per frame. Use frame-local indexes
  and full configured context within that frame, never bounded push.
  Auto line ending confirms bare CR on non-LF or stop flush, using
  `no_new_rx_timeout_ms` for silence. Reset the mode per call.
- Reject invalid `FrameDecoder::new` configuration. Dispatch earlier frames
  before surfacing a fatal SLIP/COBS error. Stop with `framing_error`, error
  text and partial data (`is_error: false`), without resuming. Validated NMEA
  or Modbus LRC mismatches drop and count only that frame and decoding continues.
- Use `codec::encode_or_hex` independently for raw bytes and each frame in
  `read`, `transact` and `capture_boot`. Warn on fallback and return exact
  lowercase spaced hex with effective encoding. Never count fallback as a
  drop or use lossy UTF-8. Failure of both encodings is a construction error.

### Boot capture

`src/tools/control_ops.rs` validates framing before touching lines.
`reset=null` arms without pulsing. Use a private cursor at `mark_offset`
in `src/tools/read_loop.rs`; report ring wrap via `bytes_lost`. Bound capture
by hold, settle and read timeout (5000 ms when omitted or null). `capture_boot`
reserves the connection's validated `max_buffered_bytes` from the output
budget before reset and uses the same limit for the private read. Keep
the result in memory without learning defaults.

The pump holds `pump_gate` across read and append. Capture takes the same
gate across input purge, live mark and assertion so stale bytes cannot
appear after the mark. Hold `control_lock` across assertion, hold and
release using `set_dtr_rts_unlocked`, then unlock before settle and read.
Arm `ResetReleaseGuard` before assertion. Disarm only on successful release
(closed or disconnected counts as released). Dropping an armed guard queues
a best-effort release through public `set_dtr_rts` under `control_lock`.

Return a tool error if assertion fails or release fails after the hold
expires. If cancellation interrupts the hold, attempt release first. Log
any release failure and leave the guard armed for retry. Even then, pass
the cancelled token to the private read to preserve the `cancelled` outcome
and offsets. rmcp may discard the response, so also test the release retry
and subsequent access to the lines.

### Log export

Follow the [persistent capture contract](../guides/persistent-capture.md).
Check enabled state, filename, then connection, in that order. Validate CLI
quota relationships and the absolute existing nonsymlink root at startup.
Canonicalize once and prove lock/unlock works on a regular nonsymlink lock.
The operator controls the root and ancestors; locks coordinate cooperating
processes only.

`src/log_buffer.rs::jsonl_snapshot` holds one lock for the bounded snapshot.
Check arithmetic before extending; never truncate. Offload blocking work.
`src/capture_store.rs` serializes writers locally and takes the exclusive
`.serial-mcp-captures.lock` before rescanning direct children. Reject managed
symlinks, ignore temp files and never delete unknown entries. Check count
(including empty exports), total bytes and destination before `sync_all`
and `persist_noclobber` on a same-root temporary file. Pre-commit failure
creates no final file. Unix directory sync failure after commit returns
`durability_warning`; keep and count the file. Windows lacks that directory
sync guarantee. Continuous capture is not implemented.
