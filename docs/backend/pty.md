# PTY Management

Claude restore and terminal launch preparation reuse the structured launch status-settings builder (`agent_hook_launch::augment_launch`). `session_resume::prepare_shell_launch_args` decodes retained Claude shell words for option detection, preserves their original shell spelling, and quotes only appended hook argv, including the generated settings path; both resume and the terminal-preparation IPC/HTTP command use this boundary. Absolute discovered executables therefore do not depend on the interactive shell function for state hooks. Explicit settings, `--bare`, administrative verbs and the native-status opt-out remain authoritative (#2858-2b1c).

Codex trusted native tool receipts use `codex-tool` OSC frames scoped to the existing exact session binding and current turn. Tool activity preserves open human waits; native user-input questions use the shared parsed-question accumulator and both existing desktop and HTTP/WS event paths. Matching results and terminal lifecycle events retract native question waits. Permission ownership remains outside this adapter until the CLI exposes it (#2695-41da).

Question text recovery (#2633-cbd3): `agent_question::enrich` runs in `session_state_with_shell` only while `awaiting_input` is already set for a Claude or Codex terminal. The PTY reader publishes the hook owner's open request id as `SessionState.wait_request` (never serialized). A hook question that carried text keeps it. Otherwise `chat_view::transcript_question` tails the exact transcript (Claude `<config>/sessions/<pid>.json`, Codex validated hook binding; never the newest-file heuristic) into a bounded ledger. Claude counts only `user`/`assistant` rows of its own `sessionId`, because the `api-request-blob` row replays an answered call. Codex reads `request_user_input` `function_call` and `function_call_output` rows and the `task_started`/`task_complete`/`turn_aborted` markers. Settled ids never reopen; two open calls without a request id give nothing. `ChatViews::invalidate` (binding revocation, exit) drops the ledger. The source adds no awaiting signal and no retraction path.

Structured question cards (#2634-ea5b): the hook owners keep the normalized payload of the request they hold open (`agent_hook_payload::QuestionCard`): `ClaudeHooks` for `AskUserQuestion`/`ExitPlanMode`, `CodexTools` for `request_user_input`, and `pty/ego_events.rs` for ego `OSC 7770;agent-event=<base64>` `modal_open` frames (version 1, 16 KiB cap, current native session only; ego coarse `state=` frames stay the wait authority). `ChunkProcessor::publish_wait` writes `wait_request` and `wait_card` (both serde skip) on change. `agent_hook_payload::apply` in `session_state_with_shell` copies the card to the serialized `question_card` only while `awaiting_input` and `wait_request == card.request_id`; it sets `question_text` from the card when no screen dialog exists and otherwise adds `header`, `question_index`, `question_count` and missing option hints to `choice_prompt`. Native keys stay screen-derived. Retraction: PostToolUse, the decline screen (now also `User rejected Claude's plan`, which calls `ClaudeHooks::settle_question`), Claude `state=idle`, ego `modal_end`/`turn_end`/`session_end`, OSC 133 `A` (shell return) and the existing awaiting clears, which also drop `wait_card`. Retired ids never reopen. Fixtures: `fixtures/agent_hook_payload/` (native hook stdin) and `fixtures/agent_prompts/*-2634.tcap`.

Tool readout (#2636-5551): each native owner keeps an `agent_tool_readout::ToolReadout` of its live calls by native id — `ClaudeHooks` (PreToolUse `tool_name`; PostToolUse/PostToolUseFailure end), `CodexTools` (bound turn only), `GrokHooks` (camelCase `toolName`; post/failure/permission_denied end), `EgoEvents` (`tool_start` `data.label`; `tool_end`). Pi and OpenCode write `OSC 7770;agent-tool=<TUIC_SESSION>:<base64 {"event":"start"|"end","id","name"}>` from the managed extension/plugin; `ChunkProcessor.agent_tools` takes it only for agent type `pi`/`opencode` and the matching owner. An end removes only its own id and retires it, so a late end or a repeated start cannot change a newer call. Coarse `state=idle|prompt` (`retire_tools`), turn/session end, interrupt and OSC 133 `A` clear all. Labels drop control characters, collapse whitespace and keep 64 characters; at most 16 live calls per owner. `ChunkProcessor::publish_tool` emits `tool-activity {name}` only on change; the accumulator sets `SessionState.current_tool`, which `PtyExit` clears and `session_state_with_shell` hides while the shell is idle. Metadata only: it never changes shell or agent state. Fixtures: `fixtures/agent_tool_readout/` (ego 0.4.3 frames).

Pi event channel (#2994-a1d0): the managed Pi extension also writes `OSC 7770;pi-event=<TUIC_SESSION>:<base64 JSON {"kind":…}>`. It is a generic typed channel: each kind is one kind of pi data, and TUIC ignores a kind it does not know. `ChunkProcessor` passes it to `provider_quota::pi::receive_event` only for agent type `pi` and the matching owner; frames above 8 KiB are dropped. The first kind, `provider_response`, carries `provider` (`ctx.model.provider`), `status`, `headers` and the `agent_dir`/`home` that name the pi credential. Both sides keep only `provider_quota::pi::QUOTA_HEADERS` (an allow-list; the extension source is generated from it) with values of at most 64 characters, so no auth header can cross. The frame binds the session to `pi:<provider>:<agent dir>` and stores the windows as a passive quota. Metadata only: it never changes shell or agent state. Fixture: `fixtures/agent_prompts/pi-provider-response-2994.osc`.

## Terminal protocol replies

The backend answers terminal queries through the session's shared PTY writer.
On Unix it checks live `ICANON` on the PTY master before writing: canonical
input would echo the reply and hold it until a newline. Replies seen in that
mode stay in a session FIFO instead of being discarded. While replies remain
queued, the frame ticker retries them every 16 ms before its dirty-frame and
subscriber checks, so a child that silently switches to raw mode can receive
them in a hidden terminal. With no pending reply or other work, it parks.
The interval is a scheduling target, not a wall-clock guarantee. New replies
drain behind older replies under the same queue lock. Closing the session
discards its queue. Cbreak mode remains readable even with `ECHO` set.

This retry starts after query parsing. A query held by secret-prefix masking
has not reached this queue; that separate delay is tracked in story 2681-9810.

Stable `TUIC_SESSION` identities are attached at spawn. If the live association
is missing when a bridge reconnects, MCP identity attachment repairs it from
one uniquely matching foreground process environment. Session-list consumers
use the repaired association for parent-child routing; they do not infer it
from terminal names or working directories.

On Unix, spawn binding also sets `TUIC_SOCKET` to the socket recorded after
this server binds its IPC listener. Named instances, the default instance, and
collision fallback sockets use this same path, so child agent bridges reach
the spawning server even when the parent environment names another socket.
Before the listener binds, no socket override is injected. Windows continues
to use the shared named-pipe transport.

**Module:** `src-tauri/src/pty.rs`

Manages pseudo-terminal sessions for all terminal tabs in the application.

## Hibernated agent startup

A resumed agent keeps its configured identity while the launch shell is still starting. A foreground probe of that shell does not discard the identity or strand queued input. Delivery still waits for the existing composer readiness check. After the agent has been observed in the foreground, a return to the shell revokes its identity as usual.

## Agent input framing

Rust injection and browser/desktop input bundle `agent_submit_profile.json` from
`src-tauri/src/pty/`. The table owns the clear and Enter gaps, agent groups, and
single-line paste limits. Codex counts Unicode scalar values; Claude counts
UTF-8 bytes. Mobile draft syncing and dictation use the same local profile as
other frontend submissions: no profile request sits on the input path.

## Final provider failures

`ApiError` accumulates in `SessionState.last_error`, independent of question/awaiting state. Idle and completion output do not retract it. Both desktop and browser snapshot consumers render this value as Error. Native ego final-failure notifications are lifecycle receipts and bypass startup/resize history suppression; provider recovery snapshots remain presentation-only. See [Output parser](output-parser.md#final-failures-and-native-retries-2335-9c03) for source-backed formats and retry policy.

## Frame receipts and shared IPC delays

Each session has its own frame ticker and desktop receipt gate. A closed gate
stops ordinary desktop frames for that session, not another session's input or
frames. Browser grid watchers have independent delivery even when the desktop
gate is closed. The visible frontend acknowledges receipt before decoding and
schedules canvas painting separately; an acknowledgement is not a paint receipt.
When both transports receive a grid frame, the watch retains the producer
buffer and desktop raw IPC receives a separate owned copy. Untagged WebSocket
clients share the watch buffer; dual delivery is not a single allocation.

The 500 ms gate warning reports a missing receipt, not its cause. Delayed
WebView callbacks, IPC dispatch or acknowledgement delivery can all leave the
gate closed. Native IPC dispatch is shared across sessions: blocking filesystem
work there can delay their input dispatch and frame receipts together. Agent
session discovery therefore uses the blocking pool on both IPC and HTTP. See
[Command threading](command-threading.md#agent-session-discovery-2026-10-19) for the
retained sample and regression evidence. This does not establish native
keyboard-to-paint timing or attribute every historical stall.

## Bounded input and teardown

Raw desktop, HTTP, WebSocket and MCP input runs on the blocking pool. The caller
waits at most two seconds, then receives an uncertain-delivery error (WebSocket
input closes its connection). A kernel write already in progress can still
complete; do not retry it automatically. Closing the session remains available.

Close never takes the PTY writer mutex or writes Ctrl-C into a potentially full
terminal. On Unix it signals the owned foreground process group with SIGINT,
then retains the 100ms grace and 100ms force-kill wait. On Windows it terminates
the owned child because ConPTY has no portable out-of-band Ctrl-C operation.
All three exit waits share the same bounded poller. If the OS cannot supply the
child status, the poller logs the error and returns instead of retrying forever.
For example, `ECHILD` after another waiter reaps a child cannot block the
sequential desktop quit cleanup. Teardown does not invent an exit code when the
status is unavailable.

## Identity loss during replacement

A restored tab reuses its saved `tuicSession`. If reconnect falls back to a
fresh PTY while the original remains alive, `bind_pty_identity` assigns that
identity to the replacement. Closing the replacement removes the sole binding;
the original process still carries `TUIC_SESSION`, but its session row has none.
The next MCP attachment repairs this association from the surviving process.
`replacement_pty_cleanup_reconnect_restores_surviving_parent_identity` reproduces
this lifecycle through spawn binding, cleanup, reconnect and session publication.
It fails on the pre-repair revision `1137eeb6f`. This proves a reachable removal
path, not that this sequence caused the historical incident in story 1673.

## Agent return to the shell

The backend foreground observation transition owns exit cleanup for desktop,
browser and headless clients. When an observed agent identity is revoked, it
clears `agent_intent` and `current_task`. If the agent left the alternate screen
active, the same transition flushes buffered synchronized output and restores the
primary grid with display-only exit sequences. It marks the frame ticker dirty;
HTTP terminal-line reads use the restored grid without a mounted desktop view.
No recovery sequence is written to PTY stdin. A stale foreground observation,
an unobserved startup preset, or a temporary helper does not trigger cleanup.

HTTP log snapshots and log-WebSocket polls apply agent screen trimming and
`input_line` extraction only while the shared session state has an active agent
identity. After confirmed shell return, retained agent rows are history: they
cannot hide newer shell output or populate the mobile composer. Both transports
use the same screen projection; no second terminal emulator is involved.

## Session Lifecycle

When PTY teardown removes a registered peer, `/events` publishes
`peer-unregistered` with its `tuic_session`. A suspended peer keeps its registration.

```
create_pty() / create_pty_with_worktree()
    │
    ├── Resolve shell (platform default or user override)
    ├── Build shell command via portable-pty CommandBuilder
    ├── Spawn PTY pair (master + child process)
    ├── Store PtySession in AppState.sessions (DashMap)
    ├── Create OutputRingBuffer for MCP access
    ├── Spawn reader thread (background, non-blocking)
    │
    ▼
Session Active: write_pty() / resize_pty() / pause_pty() / resume_pty()
    │
    ▼
close_pty(cleanup_worktree)
    ├── Remove session from DashMap
    ├── Kill child process
    ├── Remove output buffer
    └── Optionally remove associated git worktree
```

The lossless session-state queue captures whether each PTY event belongs to a
parented session before live teardown removes `session_parent`. Question and
exit Web Push use that captured ancestry and the current host notification
setting. Muted events do not reserve the per-session push budget. This metadata
is internal to the queue; IPC, SSE and WebSocket event payloads stay unchanged.

Each session may also carry an orchestrator-owned `pty_description`, separate
from the last user prompt captured by input-line bookkeeping. MCP spawn and
input actions update it through `pty-description-changed`; desktop and browser
clients render it together with the last prompt above the terminal.

The idle-close task considers only managed child PTYs with an idle or completed
agent state. After the configured per-agent delay it sends the parent an
`idle_timeout` lifecycle notice and closes through the normal session-close
path without removing the worktree. Activity restarts the window; unread mail,
background work, a live detached runner, a failed background wake, and keep-open
disable closure while they remain present.
The five-second idle sweep reads in-memory state first and requests a process
inventory only when an eligible child's delay has expired. A failed inventory
defers closure; a panicking sweep logs the error and restarts its timer state on
the next tick.

## Tauri Commands

### Session Creation

| Command | Description |
|---------|-------------|
| `create_pty(config: PtyConfig)` | Spawn a new PTY session. Returns session ID. |
| `create_pty_with_worktree(pty_config, worktree_config)` | Create worktree + spawn PTY in it. Returns `WorktreeResult`. |

Production spawn sites share `pty::spawn_pty_pair_with_retry` and its async
wrapper. Only explicitly classified PTY allocation failures (for example OS
resource exhaustion or an interrupted/would-block allocation) receive the
bounded three-attempt, 100/200 ms backoff. Once a PTY pair exists, command spawn
runs exactly once: invalid binaries, cwd, and permission failures return
immediately. Async Tauri and HTTP entry points run allocation and backoff on
Tokio's blocking pool; synchronous internal callers retain the same bounded
policy. Each site still owns its justified command/env/dimension assembly.
The HTTP session spawn checks a supplied `cwd` before PTY allocation: on some
platforms the PTY library returns a session even when the child later fails to
enter the directory, leaving a blank terminal. A missing or non-directory cwd
returns `400` and does not enter the session map.

### Session Control

Session removal polls the child once and releases the PTY handles immediately.
If the child has not terminated yet, a separate waiter owns its child handle
until `wait()` reaps it, without holding session or map locks. Reader EOF does
not settle a managed task before that wait returns: the waiter publishes the
actual exit code (or `128 + signal`) to the task and parent exit notification.
Only an observed zero exit completes a task; an unavailable status fails it.
The task and parent link are registered before its reader starts.

Ordinary post-mortem buffers expire through the five-minute tombstone sweeper.
The raw PTY flight recorder is registered when its reader starts. Its HTTP
endpoint returns not found until the first append. A late read cannot restore
a raw ring after the sweeper removes it.
A pending exit wait or an unexpired managed task keeps its diagnostics readable
through `session action=output`. Managed diagnostics use the existing 24-hour,
process-local task collection window, even if the parent reads them earlier.

On Linux with glibc, releasing terminal payloads also calls `malloc_trim(0)`
after the owners and map guards are dropped. The expiry sweeper trims once per
batch that actually releases payloads. This returns unused scrollback pages
that glibc thread arenas otherwise keep resident, without changing live grids
or the process-wide arena limit. Other platforms and libcs keep their allocator
behavior.

| Command | Description |
|---------|-------------|
| `write_pty(session_id, data)` | Write data (user input) to the PTY. Raises the calling thread to `QOS_CLASS_USER_INTERACTIVE` on macOS for the duration of the write and restores the previous class on the way out, so a keystroke is not scheduled behind background work on a pool thread TUIC only borrowed. |
| `resize_pty(session_id, rows, cols)` | Resize the PTY terminal dimensions. `async`: the reflow it triggers is proportional to scrollback and runs on the blocking pool (`resize_session_off_thread`), never on the IPC thread. The HTTP route takes the same path. Several viewers share one PTY and the last resize wins. Each change is logged at debug level as `PTY resize applied` with `origin` (`ipc`, `http`, `mcp`), the previous size and `child_rows`/`child_cols` (TIOCGWINSZ on the master, the size the child reads; on Windows ConPTY it is the cached size that was just set). A same-size request logs `PTY resize no-op`. The frontend logs every request as the diagnostic entry `resize_pty request <caller> <rows>x<cols>` with the viewer and the measured box, only while `perfDebug` is on. |
| `pause_pty(session_id)` | Pause the reader thread (stops output emission). |
| `resume_pty(session_id)` | Resume the reader thread. |
| `close_pty(session_id, cleanup_worktree)` | Close PTY and optionally remove worktree. |

### Monitoring

Foreground-agent exit or an observed agent-type change also retires the terminal's volatile Telegram registration
lifetime synchronously. A restarted agent using the same terminal and MCP identity
must opt in again, even if the Telegram worker was busy during the transition. Unrecognized
non-shell probes retain the previous identity and do not revoke registration.

| Command | Description |
|---------|-------------|
| `get_orchestrator_stats()` | Active/max/available session counts. |
| `get_session_metrics()` | Total spawned, failed, bytes emitted, pauses. |
| `can_spawn_session()` | Check if under MAX_CONCURRENT_SESSIONS (50). |
| `list_active_sessions()` | List all sessions with cwd and worktree info. |
| `list_worktrees()` | List all managed worktrees. |
| `get_process_stats()` | CPU% and RSS for TUIC + all child process trees (desktop Tauri command). |
| `collect_process_stats(state)` | Same logic, callable from HTTP routes and MCP tools. |

## Reader Thread

Each session spawns a dedicated reader thread that reads from the PTY master fd:

```rust
spawn_reader_thread(reader, paused, session_id, state, tuic_session)
```

Readers without an explicit identity resolve it from the live PTY binding before
processing output. This includes HTTP agent spawns, MCP agent spawns and generic
HTTP shell sessions. The identity matches the inherited `TUIC_SESSION` and the
`session-created` event, including a restored identity that differs from the PTY
key. Native Codex hook ownership checks remain exact; an unbound reader does not
accept a self-announced owner.

**Processing pipeline per read:**

1. Read raw bytes from PTY master (up to 64KB buffer for natural burst batching)
2. Push through `Utf8ReadBuffer` — accumulates bytes until valid UTF-8 boundary, returns safe string
3. Push through `EscapeAwareBuffer` — holds incomplete ANSI escape sequences (CSI, OSC, etc.)
4. Feed into `VtLogBuffer` for VT100-aware changed-row parsing and primary-screen log extraction (mobile/MCP consumers). Kitty keyboard sequences reach it unchanged: the VT owns the flag stack, answers `CSI ? u`, and publishes the active flags in the frame `keyboard_flags` byte. The same byte carries the xterm modifyOtherKeys level (bits 6-7); the cursor byte carries DECCKM (bit 1) and the DECSCUSR steady (non-blinking) flag (bit 2)
5. Write to `OutputRingBuffer` (2 MB circular buffer for MCP access — `OUTPUT_RING_BUFFER_CAPACITY`)
6. Serialize parsed events once with `serde_json::to_value` — reused for both Tauri IPC and event bus (avoids double serialization)
7. Broadcast to WebSocket clients (if any connected)
8. Assemble the lines of the chunk and match them against the compiled plugin OutputWatchers (`crates/tuic-terminal/src/output_watchers.rs`), then emit `pty-watcher-lines-{session_id}` with the batch — see [Plugin OutputWatcher matching](#plugin-outputwatcher-matching) below. No raw-output Tauri event is emitted any more: the desktop canvas renders from grid frames, and the assembled lines are the only text the WebView needs. (The raw `output` frame of step 7 is unaffected — it is fed from the output ring buffer to raw-mode WebSocket clients.)

Ego's parser cutoff and readiness adapter share the native status/composer
recognizer. An output insertion can overwrite that pair before ego repaints it;
no historical submitted prompt or transcript separator substitutes for it.
This keeps a second soft-wrapped intent in the same existing Intent event path.

The intent path reconstructs soft-wrapped grid rows up to the parser's
character budget, then reads hard-wrap continuations only above the input-box
chrome cutoff. A capped history scroll keeps the open intent's anchor stable;
repainting its unchanged anchor does not close it as replaced prose.

For a managed Claude child with workspace trust acceptance enabled, the rendered screen is also checked for its exact startup safety question, both choices, and **No, exit** selected above **Yes, I trust this folder**, as recorded in the Claude startup capture. Only then does the reader send Down followed by Enter under the PTY writer lock, once for that session. Other dialogs and user-opened terminals are never answered by this path; session cleanup removes an unused allowance.

The same per-session policy (`managed_first_run`) covers every managed child: an `agent spawn` child and a workflow-launched agent use one spawn path. A managed Claude child also answers the external `CLAUDE.md` imports dialog with its default **No, disable external imports** (Enter), once, with the `Esc to cancel` footer or the `Esc to disable` footer of Claude Code 2.1.339 (`claude-startup-3428.tcap`). With workspace-trust acceptance on it also answers Claude's **Adding a new directory** question (`Esc to exit` footer; Down then Enter, from the default **No, exit** above **Yes, add it**), once, but only when the path in the dialog is exactly this session's own attachment directory (`attachments/pty-<session id>`, compared with whitespace removed because the path wraps and may contain spaces, against both the lexical and canonical data-directory spelling). The question for any other directory stays an unanswered wait. Recorded in `claude-add-dir-trust.tcap` (Claude Code 2.1.328). All three answers (trust, imports, add-dir) are sent only inside the startup window: before the session's first submitted turn (`turn_epoch == 0`) and within `STARTUP_GRACE_MAX` (120 s) of the policy being registered (`ManagedFirstRun::registered_at`). Outside it a dialog-shaped screen is reported as an `awaiting_input` wait and never answered, because any process in the child can draw one; a missing session state fails closed. A trust or imports dialog painted before the foreground agent is detected is answered when the identity arrives, without a new screen change (`startup_dialog::recover_after_identity`). A first-run dialog that TUIC does not answer (its `Enter to confirm · Esc to cancel` footer is the last row, and it is not a known dialog with its default selection, or trust acceptance is off) sets `awaiting_input` with the dialog text. The parent receives the usual `awaiting_input` notice with that text, and a workflow run shows its awaiting-input incident. Recorded in `claude-first-run-3017.tcap` (Claude Code 2.1.322).

**Cursor-up clamping** — there is no reader-thread-level clamp on `ESC[nA` (cursor up) / `ESC[nF` (cursor previous line) sequences; a `clamp_cursor_up()` function used to fill that role but no longer exists. Cursor bounds are enforced by the terminal grid itself (`alacritty_terminal`'s `Term::move_up`/`move_up_and_cr`, driven from `terminal_grid.rs`), which clamps to the screen's top line.

**Pause behavior:** When `paused` flag is set (`AtomicBool`), the reader thread sleeps in 10 ms slices instead of reading. This prevents output flooding during background operations.

**Exit detection:** When the read returns 0 bytes or an error, the thread:
1. Flushes remaining buffered data
2. Emits `pty-exit` event with exit code
3. Removes session from `AppState.sessions`
4. Updates metrics (decrement `active_sessions`)

### Plugin OutputWatcher matching

Plugin `OutputWatcher` patterns are matched on the reader thread instead of the WebView
main thread. Each frontend pushes its whole watcher set through
`set_plugin_output_watchers` (HTTP: `POST /api/plugins/output-watchers`) with its
`client_id` and a monotonic `seq`; `plugins.rs` compiles it into
`AppState.plugin_output_watchers` (`OutputWatcherRegistry`, one set per client, at most
8, least recently synced evicted). A stale `seq` answers `applied: false` and changes
nothing — including for a client whose current set is empty, whose record is *parked*
rather than removed so that a delayed older sync cannot resurrect a disposed set.
Tauri IPC registrations also carry their WebView label. A document navigation or
window destruction removes that WebView's sets before a replacement document
registers; browser clients remain independent and use the bounded eviction path.

**The frontend re-syncs every 30 s while it holds any watcher.** Rust is the only source
of lines, so a client the backend does not know about is blind with no local symptom, and
two paths lead there without raising an event: the sync failed, or the client bound
evicted a live set (reloading a browser tab leaves its old id behind — no disconnect
reaches the PTY reader). The heartbeat is both the recovery and the liveness signal
eviction ranks by. It stops when the last watcher is disposed.

**Rust is the only line assembler.** The WebView reassembles nothing. Per chunk,
`assemble_watcher_lines()`:

1. Takes one read lock for the whole chunk, so the compiled set and its "I still need every line" answer come from the same snapshot.
2. When no watcher is registered at all (`is_idle`), feeds the chunk to `StreamLines::push_discarding` and returns. The pending partial line still has to be tracked: a watcher that registers mid-line must see that line whole.
3. Otherwise reassembles complete lines with `StreamLines` (trailing `\r` trimmed, the partial line held until the newline arrives). A pending line that passes `MAX_PENDING_LINE` (256 KB) without a newline is **dropped whole**, with one warning per physical line, and so is the rest of it up to its closing newline. Continuation bytes are discarded without buffering or warning again, including while no watcher is registered. Cursor-addressed TUI animations can exceed this cap across many small PTY reads without any LF; screen rows and read boundaries are not stream line boundaries: a producer that never emits `\n` (a redrawing progress bar) must not grow the buffer without bound, and keeping the tail instead was worse than dropping — `/^x+$/` fires on a truncated `yxxx…`, a line that was never on the wire. Both engines would agree on that fabricated text, so the frontend filter cannot catch it.
4. Cleans each line with `clean_line()`, a port of `src/utils/stripAnsi.ts` plus a backtick strip. Both sides must match on exactly the same text.
5. Keeps a line when a compiled pattern matched it. While some registered pattern could not be compiled (`needs_all_lines`), every assembled line is kept instead, because the WebView has to scan them itself.
6. Batches the kept lines in `WatcherLineBatcher` and emits `pty-watcher-lines-{session_id}` (desktop) plus the `PluginWatcherLines` bus event (browser: `watcher-lines` WS frame on `/sessions/:id/stream` in both `?format=grid` and raw mode — `?format=log|text` delegates to a separate handler that does not carry it — plus `plugin-watcher-lines` SSE) with `{session_id, lines}`. Each line is `{text, matched_ids}`, where `matched_ids` are qualified `client_id/watcher_id`. The frontend runs the real JS `RegExp` on `text` to build the `RegExpExecArray` the plugin API promises.

**Batching is throttled but lossless.** One event per `WATCHER_LINE_WINDOW` (100 ms),
because each event is deserialized and dispatched on the WebView main thread and
per-chunk emission starved keydown under an output flood. Lines inside a window are
concatenated in order, never dropped — dropping was the original bug: with an assembler
on each side, a dropped chunk spliced the tail of one chunk onto the head of a later one
and reported a line that was never on the wire. A batch that reaches
`WATCHER_BATCH_CAP` (256 KB of text) is emitted early rather than growing. The frame
ticker drains a due tail, because `read()` blocks and the last line of a burst would
otherwise wait for output that may never arrive. Teardown has exactly one drain, the
reader's EOF path, which assembles the `flush_eof` remainder and then takes the batch
unconditionally; both the ticker and the reader emit while holding the batcher lock, so
an older tail can never overtake a newer batch. The EOF drain also flushes the
assembler's unterminated tail (`StreamLines::flush`) — a command that exits without a
final newline (`printf DONE`) still put that line on the wire.

Losslessness is a property of the assembler and the batcher, **not of delivery**. The
Tauri event and the per-session WS frame are live-only and never replayed: output a
session produces before its terminal installs the listener (or during a WS reconnect
gap) reaches no watcher, and a browser client whose socket stalls past the broadcast
capacity gets `Lagged` and skips those batches. Every live event on this bus behaves the
same way; the 100 ms window keeps the rate at ~10 events/s, which is what makes the lag
case remote rather than routine.

`OutputWatcherRegistry::sync` returns the ids of the patterns the `regex` crate cannot
express — lookaround, backreferences, and a negated class escape inside a character
class (`[\D.]`). Those are **not** compiled to something different: they are reported
back and stay on the frontend path. `to_portable_pattern` rewrites the escapes whose
Rust meaning is narrower than the ECMAScript one (`\d \D \w \W \s \S` to explicit ASCII
sets wrapped in `(?-i:…)` so an `i` flag cannot case-fold a negated set and exclude what
the fold pulled in, `\b`/`\B` to `(?-u:\b)`/`(?-u:\B)`), because the invariant is **Rust
may over-match, never under-match**: the frontend re-runs the real `RegExp` and filters a
false positive, while a false negative is invisible and permanent. The same invariant
covers the `m` flag from the other side: ECMAScript anchors `^`/`$` at every
LineTerminator, CR and U+2028/U+2029 included, so an `m`-flagged pattern is also tried
against each of those segments of the line. `RegexBuilder::multi_line` knows LF only, and
a cleaned line can carry a bare CR.

### Frame Emission Pipeline

Frame emission is decoupled from PTY reading via a per-session **frame ticker** thread (display-link style pacing):

1. **Reader thread**: processes PTY data into the alacritty VT grid, sets a `grid_frame_dirty` AtomicBool flag
2. **Ticker thread**: while work is pending, on its 16ms maintenance tick or a bounded input wake, checks the dirty flag → if set, serializes dirty rows via `serialize_dirty_rows()` → sends frame via `send_grid_frame()` (respects the `GridGate` backpressure). With no dirty frame, buffered synchronized update, queued reply, watcher-line tail, or priority retry, it parks without a timer. The PTY reader and other dirty-frame producers unpark it; the first ordinary frame retains the 16ms coalescing interval.
3. **Frontend**: coalesces paint triggers via `requestAnimationFrame` (~60fps)
4. **Ack handler**: credits the gate; the ticker sends any dirty rows accumulated while the prior frame was in flight

**Bounded input priority.** Desktop and HTTP/PWA input arm a 100ms window before
writing to the PTY. Only output applied by the reader after that input can wake
the same ticker early. A priority frame waits at least 8ms after the previous
frame; at most four priority bypasses are allowed in any rolling 100ms, even if
input continues. If newer reader output arrives during a send, send accounting
retains its retry on this same ticker, with the same spacing, quota and expiry.
Other output retains the sustained-animation 33ms floor and
the typing-under-saturation 50ms floor. The desktop receipt gate, synchronized
output buffering and frame ordering remain in force. Receipts only release the
gate; they do not mark the terminal dirty. Real damage and repair debt remain
pending while the desktop is paused. Recovery sends one private full frame to
desktop and publishes the matching delta only to browsers. It does not offer that delta to desktop again or recreate
the debt. Browsers retain their ordinary delta stream. These changes
remove idle frame feedback, not the deliberate input budget or rate floors; native
echo measurements still exceed one frame at p95 (story 2040-16b2).
A generic PTY stream does not identify application echo: the second credit can
serve later output if unrelated post-input output used the first. This is not a
guarantee that every transient glyph survives viewport scrolling or that native
compositor presentation meets a deadline.

**Cell text fidelity.** Text extraction and binary serialization retain each
cell's base scalar plus its zero-width scalars. A separately received combining
mark damages the cell it modifies, for both parse-side row snapshots and render
frames. Live/full frames and styled-row fetches share the optional sparse
`TCX1` trailer. The fixed cell core stays 11 bytes.
The terminal retains up to nine marks per cell.
Search matches exact stored codepoints; buffer-search results use UTF-16 string
offsets, while terminal highlight coordinates remain grid columns.

**Delivery gate (`grid_gate.rs` and `grid_watch.rs`).** A frame is a *delta*, so a dropped one strands
rows that exist nowhere else. Both transports are guarded, and both count rather
than flag:

- **Desktop.** `GridGate` holds `sent` and `acked` counters; the frontend echoes
  its total receipt count in `ack_terminal_frame { received }`. The gate is open
  only when the echo has caught up. The counters exist because a bare boolean
  could not tell a fresh ack from a late one: after the ticker gave a frame up
  for lost (`MAX_IN_FLIGHT_MS` = 500 ms, `abandon()`) and sent the next, the late
  ack reopened the gate and a third frame went out at once — a burst at exactly
  the moment the frontend was proven to be behind.
  Each gate also carries an `epoch`, returned by `subscribe_terminal_grid` and
  echoed on `ack_terminal_frame` / `unsubscribe_terminal_grid`. A remount
  subscribes before the outgoing instance tears down, so the backend receives the
  dead instance's calls against the new gate: without the epoch its late ack
  credits frames the new terminal never received, and its late unsubscribe
  deletes the live channel and leaves a mounted terminal blank.
  Each channel records the subscribing WebView label and epoch. On navigation or
  window destruction, only that WebView's channels and matching gates are
  removed. A main-window reload therefore leaves a floating terminal's channel
  live. The frame ticker sees no desktop subscriber for an unmounted terminal;
  a newly mounted terminal installs a fresh channel and gate.
- **Browser/WS.** The `watch` channel keeps only the newest value, so a slow
  client silently skips frames. Frames carry a Rust-internal `seq`
  (`GridWatchFrame`); when the reader sees a gap it re-serializes the whole grid
  instead of forwarding a delta onto a row map with holes in it. The sequence
  never reaches the wire — the frame format is unchanged. The watch stores its
  payload in `Bytes`; uncompressed clients share that allocation. Negotiated
  framing still builds a separate payload, and the desktop channel retains its
  owned buffer.
- **A dead desktop channel is invisible to Rust.** `Channel::send` does not fail
  when the JS callback it targets no longer exists in the webview (found
  2026-10-06: Tauri logged `Couldn't find callback id N` every ~540 ms and one tab
  stayed blank for good — the ticker kept sending, the gate timed out after 500 ms
  and was abandoned, repeat). Only the receiver can notice, so
  `CanvasTerminal`'s frame-starvation watchdog (`createFrameStarvationWatchdog`)
  resubscribes a visible terminal that got no frame within 2 s of requesting one.
  A fresh `subscribe_terminal_grid` installs a new gate and channel, which is what
  heals it.
- **Hidden terminals** decode each frame (the bell rides in the header) but ack
  on a 400 ms trailing timer, below the ticker's deadline: a background tab drops
  to ~2 frames/s without making the ticker's stuck-frontend warning fire.

**Coalesced scroll (`pending_scroll`).** The wheel and the scrollbar drag do not
take the vt lock: the frontend calls `terminal_scroll_to_anchor` (an all-time row,
so output arriving meanwhile cannot move the target; HTTP
`POST /sessions/{id}/terminal/scroll-to-anchor`), and `terminal_scroll_to_offset`
(`POST /sessions/{id}/terminal/scroll-to-offset`) remains for display-offset
callers. Both store the target in the per-session pending-scroll slot and mark the
grid dirty. The ticker
consumes it (`take_pending_scroll`) under the lock it already holds, so a burst of
wheel events costs one grid move, latest wins, and scrolling never contends with
the PTY output processor.

The entry is created by `spawn_reader_thread` — the one funnel every session
creation path shares — and dropped by `release_live_state`. It belongs to
the **session**, not to a subscriber: when `subscribe_terminal_grid` owned it, a
session only a browser had ever rendered had nowhere to record a scroll, and
closing the desktop terminal disabled scrolling for an attached browser. For the
same reason the ticker applies a pending target even when nobody is subscribed —
`/terminal/scroll-info` and the row reads answer from the display offset, so a
target dropped there would disagree with every later read of the session.

Frames and styled-row chunks cross the desktop IPC as **raw bytes**
(`tauri::ipc::Channel<tauri::ipc::Response>`, `tauri::ipc::Response`). A bare
`Vec<u8>` takes Tauri's blanket `IpcResponse` impl and is serialized as a JSON
array of decimal numbers — ~250 KB of string per 110 KB frame, plus an extra IPC
round trip. The HTTP twin (`/sessions/{id}/terminal/styled-rows`) answers
`application/octet-stream` for the same reason.

This coalesces rapid writes (e.g. spinner CR+erase+rewrite within 16ms) into a single frame, eliminating flicker from intermediate erase states. The ticker exits when the reader's `running` flag clears, with a final flush to avoid losing the last frame. The reader clears it only after `flush_eof` has applied the bytes held at EOF, so that final frame carries them.

**Synchronized output (DEC mode 2026).** TUIC advertises `Sy` in the spoofed `TERM_FEATURES`, so agents — Codex in particular — wrap each repaint in `ESC[?2026h` … `ESC[?2026l`. The vendored VTE buffers those bytes and applies them atomically on ESU, but its 150ms `SYNC_UPDATE_TIMEOUT` is **passive**: it records a deadline and never fires. The embedder must enforce it, and the ticker is the only wakeup that can — by definition no further PTY bytes are coming.

The ticker therefore checks the deadline **before** the non-dirty early return, via `flush_sync_timeout_if_needed()` on `VtLogBuffer`. Three details are load-bearing:

- A per-session `sync_update_active` AtomicBool, published by the reader after each `process()` and by the ticker after a timeout probe, both under the vt lock, keeps the 16ms maintenance tick active until the update ends or expires. It mirrors real parser state, so a nested BSU (which re-arms the deadline rather than closing the update) keeps it set.
- A timeout flush **bypasses** `grid_send_min_interval_ms()`. A protocol deadline is not animation; throttling it back a tick defeats the purpose.
- Teardown calls `force_stop_sync_if_buffered()` before the final serialize — session exit is the other "no more bytes arrive" case, and without it buffered output dies with the session.

Without this enforcement a single BSU whose ESU is delayed or lost freezes the tab **indefinitely**: content buffers invisibly and only a later ESU releases it. That was the cause of Codex streaming appearing to eat text and then dump it all at once, and it made any binary containing the BSU bytes a permanent tab wedge.

### Headless Reader Thread

Foreground agent detection is shared by the desktop command, HTTP foreground endpoint and backend silence timer. Spawn records the root role explicitly: shell PTYs use `Shell`; direct IPC, HTTP and MCP agent spawns use `DirectProgram`. On macOS and Linux, the retained child PID and PTY foreground process group identify the owning root without a shell-name list. In a shell PTY, returning to that root revokes an observed identity only when its current image is not a supported agent. A shell can exec into an agent without changing its PID: detection classifies the current root image rather than assuming its spawn role still describes the executable. An agent exec at the root ends the session when it exits; it does not return to an owning shell. A script wrapper named bash is a different foreground group and counts as observed. Unknown wrappers can retain a run-config preset; a startup helper such as direnv/nvm may therefore disarm the preset early, an intentional fail-closed trade-off. Before any child is observed, the startup preset remains armed.

A direct agent has no shell to return to. Its identity remains valid while its root lives; a foreground child (including a nested shell, git or an editor) holds unattended submit and mail wake until the root regains the foreground. Missing root role, PID or foreground evidence also holds input. Mirrors without the owning daemon's answer never infer a role. A different discovered agent drops preset provenance. Creation seeds provenance synchronously; delayed lifecycle events cannot re-arm an observed identity.

OS samples receive a generation under the session lock. Older samples cannot overwrite a newer identity or foreground-input hold; screen reclassification also verifies ownership of its generation. Pending shell-exit recovery can finish after a newer observation if both observations still identify no agent; it remains pinned against a newly discovered live agent. Identity changes reclassify the existing terminal screen so a quiet composer does not retain a shell-era cache. The refresh return value is the effective foreground detection, which can differ from the retained startup preset; lifecycle consumers read stored state.

The output reader checks the grid's alternate-screen state for agent sessions. On the first entry per session, it logs a warning with the agent type and detected CLI version. This catches agent versions or launch paths that bypass the native-scrollback launch defaults without spamming on repaints.

PTY identity applies Claude's primary-screen environment control only while that agent's `prevent_alt_screen` setting is enabled. `apply_agent_screen_env` covers IPC, HTTP and MCP spawns before explicit caller environment values are installed. Rust also probes Codex, Grok and OpenCode when creating a shell PTY and exports supported flags and Codex’s `exec` exclusion into its environment. OpenCode wrappers apply `--mini` only to the interactive TUI: recorded subcommands and aliases bypass it, including after root options. Option values and project paths retain the interactive policy. Goose wrappers omit TUIC session naming for `--no-session`, `--name NAME`, `--name=NAME`, `-n NAME`, `-nNAME`, `--path PATH`, `--path=PATH`, `--resume` or `-r`. The zsh, bash and fish wrappers apply those values to manually typed agent commands; `command <agent>` bypasses them. The same Rust policy builds structured launch arguments, with a bounded CLI help probe that retries inconclusive checks.

Grid WebSocket attachment sends the existing viewport as a full frame, including history metadata, without waiting for new PTY output. If a live grid watch has no available frame, the server sends `{"type":"grid-replay-empty"}` so an idle empty session completes replay explicitly. The client bounds initial replay to 15 seconds and reconnects with a persistent error toast when replay stalls or decoding fails. Healthy idle sessions have no subsequent-output deadline.

`spawn_headless_reader_thread()` — used for HTTP-created sessions (no Tauri app handle). Same pipeline but skips Tauri event emission; only writes to ring buffer and WebSocket. Includes `extract_question_line()` for silence-based question detection, session lifecycle events (`session-created`, `session-closed`), and full output parser integration.

Generic HTTP sessions (`POST /sessions`) and native MCP/HTTP agent spawns publish
the backend-bound `tuic_session` in `session-created`, matching SSE and session-list
rows. Generic sessions without a requested identity use their bound PTY key. Live tabs use that identity
to match worktree declarations without changing the process cwd. Unbound sessions
publish a null identity. All three native producers share the emission boundary.

Named agent sessions propagate their stable `display_name` through the
`session-created` event. That launch label is a replaceable base title: OSC and
structured intent titles may update it. An independent
`display_name_is_custom` flag protects only an explicit user rename and survives
frontend reconnection. `display_name_from_spawn` records that `agent action=spawn`
named the session, so a reloaded tab still refuses the agent's OSC 0/2 title; a
non-custom `set_session_name` (an OSC or intent title synced back) keeps it, and
only a user rename clears it. Session snapshots also carry `is_remote`, so reconnecting
an HTTP/MCP-created PTY does not lose orchestration-only notification muting.

`is_remote` means "created by an agent" (MCP, tmux shim, or a raw HTTP caller),
not network locality. `PtyConfig.user_initiated` (desktop IPC) and
`CreateSessionRequest.user_initiated` / `SpawnAgentRequest.user_initiated` (HTTP) are how a human's
own client — the desktop app or our browser UI — opts a session into
`is_remote: false`; omitting the field defaults to `is_remote: true`, so a raw
`curl` caller or an MCP/tmux-shim spawn need no changes to stay agent-created.

## Shell Resolution

```rust
pub(crate) fn resolve_shell(override_shell: Option<String>) -> String
```

Priority:
1. User override from settings (`override_shell`)
2. Platform default via `default_shell()`

Platform defaults:
- macOS: `/bin/zsh`
- Linux: `$SHELL` environment variable, fallback `/bin/bash`
- Windows: `powershell.exe`

The shell string may carry arguments. `windows_launch::split_shell_command` takes the executable as a quoted path, or as the text up to the first `.exe`/`.cmd`/`.bat`/`.com` followed by whitespace, so `C:\Program Files\Git\bin\bash.exe -l` is one program plus one argument. Without such an extension the first whitespace token is the program.

### Agent launch through an npm `.cmd` shim (Windows)

`CreateProcessW` runs a `.cmd` through `cmd.exe /c`, and `cmd` ends the command line at the first newline, so a multi-line prompt would drop every later argument (`--settings`, hooks). Every agent launch site passes the program through `windows_launch::resolve_launch_program`, which reads the npm shim and launches the `.exe` it forwards to. A shim that forwards to a node script, or whose target is missing, is launched unchanged.

## Buffer Types

### Utf8ReadBuffer

Handles the case where a multi-byte UTF-8 character (e.g., emoji, CJK) is split across two reads:

```rust
impl Utf8ReadBuffer {
    fn push(&mut self, new_bytes: &[u8]) -> String  // Returns valid UTF-8, keeps remainder
    fn flush(&mut self) -> String                     // Force-flush (lossy conversion)
}
```

#### A hook's OSC 7770 inside a character (`osc_interleave.rs`)

The agent and its `tuic-hook` both write to the same PTY, and the kernel can cut a large agent
write at any byte. When the hook's `ESC ] 7770 ; … ESC \` lands inside a multi-byte character
(`E2 | OSC… | 94 80`), the lossy conversion used to turn it into three U+FFFD: one for `E2 ESC`,
one for each orphan continuation byte. One cell became three, a full-width row overflowed by two,
the overflow wrapped, and every row below slid down by one. Agents that repaint with relative
cursor moves (Claude Code) then drew every later frame one row off. It reproduces with no resize at
all.

`Utf8ReadBuffer::push` now runs its input through `OscInterleaveGuard` first. A complete OSC 7770
that arrives while a character still owes continuation bytes is held and released right after the
character, so the converter sees it contiguous. Details worth knowing:

- Only OSC 7770 is reordered — it is the one sequence TUIC injects into a PTY it does not own.
  Any other sequence after a truncated character keeps its original order (and its U+FFFD).
- A prefix cut by a read boundary (`ESC ] 77`) is carried to the next read like the OSC itself.
- If the character never finishes (the next byte is not a continuation byte), or the held bytes
  pass 16 KiB, or the stream ends, everything is released in its original order: nothing is lost.
  16 KiB covers the largest write `tuic-hook` can make (ten free-text verbs, each cut at 512 bytes
  and percent-encoded to up to 1536, about 15.6 KB); a test pins that it stays under the cap.
- `tuic-hook` already emits all of its sequences in one `write_all`, so there is nothing to change
  there: the split is inside the agent's write, not the hook's.
- The raw ring, `.tcap` captures and the pre-conversion byte stream keep the original order.

### EscapeAwareBuffer

Prevents ANSI escape sequences from being split between two emissions. Detects incomplete CSI (`\x1b[...`), OSC (`\x1b]...`), and other escape sequences:

```rust
impl EscapeAwareBuffer {
    fn push(&mut self, input: &str) -> String  // Returns safe-to-emit portion
    fn flush(&mut self) -> String              // Force-flush buffered escapes
}
```

### OutputRingBuffer

Fixed-capacity circular buffer (2 MB, `OUTPUT_RING_BUFFER_CAPACITY`) that stores recent output for MCP access:

```rust
impl OutputRingBuffer {
    fn write(&mut self, data: &[u8])                    // Append data
    fn read_last(&self, limit: usize) -> (Vec<u8>, u64) // Read last N bytes
}
```

### VtLogBuffer

**Module:** `src-tauri/crates/tuic-terminal/src/vt_log.rs`

VT100-aware extractor that captures clean log lines from PTY output. Designed for mobile/browser clients that need readable text without ANSI noise or TUI screen garbage.

An open Claude Ink choice dialog is retained in the mobile screen payload;
its highlighted `❯ N. option` row must not act as a composer cutoff. The
agent-specific choice parser publishes its navigation contract through
`SessionState.choice_prompt.selection_mode`.

The HTTP and log-WebSocket screen trim also retains an active Claude `/resume`
modal, including populated and no-match search states. Its title, search field,
and final search/cancel footer identify the presentation boundary. Search-box
borders and the selected session are not composer chrome. This exception does
not change the shared bottom-zone cutoff used by output and state parsers.
A retained modal above a later ready composer does not disable normal trimming.

```rust
impl VtLogBuffer {
    fn new(rows: u16, cols: u16, capacity: usize) -> Self  // Create with terminal size
    fn process(&mut self, data: &[u8]) -> Vec<ChangedRow>   // Feed raw PTY bytes, return changed rows
    fn resize(&mut self, rows: u16, cols: u16)              // Update terminal dimensions
    fn screen_rows(&self) -> Vec<String>                    // Current VT100 screen content (for slash menu detection)
    fn screen_log_lines(&self) -> Vec<LogLine>              // Styled screen rows for mobile/REST (structural tokens stripped)
    fn lines_since_owned(&self, offset: usize, limit: usize) -> (Vec<LogLine>, usize) // Paginated reads (absolute offset, structural tokens stripped, chrome lines skipped)
    fn total_lines(&self) -> usize                          // Monotonic counter (never decreases on eviction)
    fn oldest_offset(&self) -> usize                        // Absolute offset of oldest retained line
}
```

**`ChangedRow`** — describes a row that changed between two `process()` calls:

```rust
struct ChangedRow {
    row_index: usize,   // 0-based row in the VT100 screen
    text: String,        // Clean text content (no ANSI)
}
```

**How it works:**

1. Owns the session's `TerminalGrid`, backed by Alacritty (initialized at the PTY spawn rows and columns); the same grid supplies rendered frames, scrollback, copy and search
2. On each `process()` call, compares current screen rows against previous snapshot
3. Newly scrolled primary-history rows are extracted into the separate `LogLine` log. The extraction cursor uses the primary grid origin (`total_scrolled`), including evicted rows; bounded history length stops at 10,000 and would otherwise freeze this log while the live screen keeps changing
4. **Separate alternate-screen contracts:** changed rows are still returned while a TUI app owns the alternate screen, so status/intent/question parsers keep working. Durable log extraction reads only primary-screen history, so fullscreen repaint noise never reaches mobile/MCP logs
5. The grid retains 10,000 history rows per screen; the separate log is bounded by `VT_LOG_BUFFER_CAPACITY` (10,000 lines). Oldest entries are dropped when each buffer is full. The grid history cannot be reduced as an independent log scratch buffer
6. **Monotonic cursor:** `total_lines()` returns a monotonically increasing count of all lines ever pushed (not the current buffer length). Clients use this as a stable cursor for paginated reads via `lines_since_owned(offset, limit)`. If a client's saved offset falls in the evicted range, it is clamped to `oldest_offset()`

**Resize:** The first resize seeds its no-op guard from `master.get_size()`, not the grid, so a grid-only match cannot suppress a required kernel resize. When the PTY is resized, `VtLogBuffer.resize()` keeps the parser in sync and clears the previous-row snapshot (avoids false scroll detection after resize). If an alternate-screen app is active, the durable-log cursor is synchronized against the inactive primary grid, not the unrelated alternate history; normal shell capture therefore resumes on the first line after exit.

Each session gets its own `VtLogBuffer` stored in `AppState.vt_log_buffers: DashMap<String, Mutex<VtLogBuffer>>`.

### Selection extraction

`TerminalGrid::get_selection_text()` reads grid-relative scrollback coordinates, skips wide-character spacer cells, removes row padding, and joins rows carrying Alacritty's `WRAPLINE` flag so a visual wrap does not become a newline. Before returning clipboard text, it removes only contiguous multi-line Claude visual gutters with the exact `NBSP NBSP ▎` prefix. A lone marker, ASCII-indented block character, and non-breaking spaces inside the selected content remain unchanged.

Desktop and HTTP selection requests may carry the displayed frame's
`historyBase` alongside those row coordinates. The shared backend read rebases
them under the grid lock, preventing output-driven history eviction between
frame delivery and copying from silently selecting another row. Requests whose
endpoints have been evicted are rejected. The frontend retains selection in
eviction-stable coordinates (`historyBase + grid-relative row`); legacy callers
without a history snapshot continue to address the current retained grid.

### Scrollback restore

**Module:** `src-tauri/src/scrollback_store.rs`. Opt-in via `AppConfig::restore_scrollback` (default off) — persists a terminal's recent output to disk so it can be replayed above a fresh prompt after an app restart. Off by default because output routed through a terminal can contain secrets, and this is stored as plaintext JSON.

**Format:** one file per tab at `<config dir>/scrollback/<tuic_session>.json` — `StoredScrollback { version, saved_at_ms, cols, lines: Vec<LogLine> }`, keyed by the tab's stable `tuic_session` UUID (the same identity `SavedTerminal.tuicSession` carries through the existing terminal-tab restore in `repositories.ts`), not the ephemeral PTY `session_id`.

**Capture** (`capture_session`): reads a session's `VtLogBuffer` — the durable log tail plus unflushed on-screen rows, capped at `AppConfig::restore_scrollback_lines` (default 1000) — and writes it via `AppState.scrollback_capture_marks: DashMap<String, usize>` deduplication, so an unchanged buffer is never rewritten. Three call sites, all no-ops when the setting is off:

1. **Periodic sweep** (`sweep_all`) — a 30s `tauri::async_runtime` interval over every entry in `AppState.live_pty_by_tuic_session`.
2. **On exit** — inside `tombstone_transient_cleanup()`, before `remove_live_session_state()` unbinds the `tuic_session` mapping. This is the single hook point for all three exit paths (`close_pty_core`, `kill_pty_core`, and a PTY exiting on its own — `mark_session_exited`), since all three call `tombstone_transient_cleanup()`.
3. **`RunEvent::Exit`** — a final `sweep_all()` in case the 30s interval hasn't ticked since the last change.

**Replay** (`log_lines_to_ansi` in `state.rs` + `replay_bytes`): renders saved `LogLine`s back into SGR-escaped ANSI bytes (full reset before each span's own attributes — colors use the short `3x`/`4x`/`9x`/`10x` SGR forms below index 16, `38;5;n`/`48;5;n` above), appends a dim `───── restored from previous session ─────` separator, then feeds the result through `VtLogBuffer::process()` in `create_pty` — the same entry point live PTY output uses, so canvas rendering, search, selection, and `ai_terminal_read_screen` all see restored content with no separate code path. `PtyConfig.restore_scrollback` is the per-call flag the frontend passes; it no-ops when nothing was saved for that `tuic_session`.

**Cleanup:** `prune(max_age)` runs once at startup, deleting files untouched for 7 days — the backstop against the directory growing forever from tabs closed without an explicit clear. `clear`/`clear_all` back the `clear_saved_scrollback` Tauri command and `DELETE /scrollback` HTTP route (`mcp_http/config_routes.rs`).

## OSC 7 CWD Tracking

Shells that emit OSC 7 (`\x1b]7;file://hostname/path\x07`) report the current working directory after each command. TUICommander uses this to keep the Rust-side `PtySession.cwd` in sync:

1. **Backend handler:** the VT parser surfaces `TermEvent::Osc7(url)`, and `parse_osc7_cwd()` decodes the `file://` URL (`pty.rs`).
2. **Session update:** `PtySession.cwd` is written on the Rust side directly — the frontend is not in this path and has no IPC command to call.
3. **Push to clients:** the new cwd is dual-emitted as `pty-cwd-{session_id}` (desktop) and `AppEvent::PtyCwd` (bus → SSE/WS), both carrying `{ cwd }` so `CanvasTerminal` needs no per-transport branch. The frontend updates `terminalsStore` from that event and re-runs `reconcileTerminalOwnership`.
4. **Restart recovery:** The persisted cwd is used during session restore so reopened terminals start in the correct directory.
5. **Worktree reassignment:** When the cwd changes to a path inside a different worktree, the terminal tab is reassigned to the corresponding branch in the sidebar.

## Terminal Pixel-Size Reporting

Prerequisite plumbing for inline-image protocol support (OSC 1337,
Kitty graphics — see the color-tools implementation plan). Several
image-preview tools (mpv, blackcat, broot, image.nvim, snacks.nvim) need a
real cell pixel size before they'll attempt to display anything:

- **`resize_pty`** accepts optional `cell_width_px`/`cell_height_px` —
  the frontend's real **device-pixel** (CSS × `devicePixelRatio`) cell size,
  computed from `CellMetrics.scaledCellWidth`/`scaledCellHeight`
  (`canvasTerminalUtils.ts`). These become `PtySize`'s `pixel_width`/
  `pixel_height` (`rows`/`cols` × cell size) on the next `TIOCSWINSZ`, so
  `TIOCGWINSZ`'s `ws_xpixel`/`ws_ypixel` are never zero once a frontend has
  attached. A non-zero spawn-time default (`DEFAULT_CELL_{WIDTH,HEIGHT}_PX`,
  `terminal_grid.rs`) covers the brief window before the first resize — on
  every spawn path (desktop `create_pty`/`create_pty_with_worktree`,
  `agent::spawn_agent`, HTTP `POST /sessions` and `POST /sessions/agent`),
  all through `pty::initial_pty_size`.
- **`CSI 14 t`** (`text_area_size_pixels`) and **`CSI 16 t`** (cell size in
  pixels, new) both reply from the same shared `WindowSize` the resize above
  updates — `terminal_grid.rs`'s `TerminalGrid::set_cell_pixel_size`/
  `cell_pixel_size`, read by `TermEventCollector::send_event` when it
  receives `Event::TextAreaSizeRequest`/`Event::CellSizeRequest`.
- **XTVERSION** (`CSI > q`) replies `ghostty` — the same identity
  `inject_unix_terminal_env` already advertises via `TERM_PROGRAM`/
  `KITTY_WINDOW_ID` for the kitty keyboard protocol allow-list. timg and
  snacks.nvim both gate Kitty-graphics support on this exact string.

## iTerm2 Inline Images (OSC 1337)

`patches/alacritty_terminal/src/term/iterm2.rs` (pure parsing/geometry —
`parse_file_args`, `resolve_footprint`, `sniff_image_dimensions`) plus
`term/mod.rs`'s `osc_1337_file`/`osc_1337_multipart_file`/
`osc_1337_file_part`/`osc_1337_file_end` `Handler` methods implement
`File=`/`MultipartFile=`/`FilePart=`/`FileEnd`:

- **Dispatch**: `vte/src/ansi.rs`'s `osc_dispatch` rejoins vte's `;`-split
  OSC params back into iTerm2's own `;`-delimited argument syntax before
  parsing — vte has no notion of iTerm2 semantics and would otherwise split
  `File=name;size;width;...:<base64>` apart incorrectly.
- **Sizing**: `width=`/`height=` accept cells, `Npx`, `N%`, or `auto`
  (resolved from the image's own intrinsic size via a minimal PNG/GIF header
  sniff — no pixel decode, ever). One `auto` side with the other explicit
  preserves aspect ratio against the image's real proportions, not just its
  raw intrinsic size.
- **Storage**: `Cell.extra.image: Option<ImageCellRef>` holds a direct
  `Arc<ImageData>` (both in `term/cell.rs`, alongside `Hyperlink`). The
  app-level `terminal_images::ImageStore` also holds its own **strong**
  reference (not `Weak`) so images persist for the session's lifetime
  independent of which cells currently display them — required for Kitty's
  transmit-without-display + later-placement pattern (Phase 3); freed only
  by an explicit forget (Kitty `a=d`) or the session ending. See that
  module's own doc comment for the full reasoning, including the bug this
  avoids.
- **`inline=0`** (the default when omitted) is a display no-op, not a
  write-to-disk — the download path is out of scope for now.
- **Diagnostics-ring elision** (Phase 8, `image_payload_elision.rs`): an OSC
  1337/Kitty APC payload is replaced with a short `<image N bytes elided>`
  placeholder before it reaches the PTY flight-recorder ring (`pty_raw_rings`)
  or a `.tcap` capture (`pty_capture::record`) — both are pure debugging aids
  (src-tauri/AGENTS.md's "capture before you theorise"), and a single large
  transmission would otherwise evict most of the ring's 2 MB cap or overflow
  a capture's 512 KB one outright. The real parser downstream is never
  touched by this — it always sees the original, unelided bytes.
  **Deliberately NOT applied to `output_buffers`/`broadcast_to_ws_clients`**
  (`state.rs`) — unlike the two sinks above, that ring is a real client's
  live raw-stream + reconnect-replay source, not a debugging aid; eliding
  there would visibly break image display for whatever consumes it. Scope
  is also deliberately narrow: only a sequence fully contained within one
  `read()`'s bytes is elided — one split across a read boundary (a large
  image straddling a 64 KB read) passes through unelided, same as before
  this change, so there is no new failure mode, only a strict improvement.
- **Frontend renderer** (Phase 5): `src/components/Terminal/imageLayer.ts` +
  a dedicated canvas layer in `CanvasTerminal.tsx`, between the glyph canvas
  and the cursor/selection overlay. See `docs/frontend/terminal-features.md`
  for the transport/paint design and its documented z-index/raw-pixel-format
  scope.

## Kitty Graphics Protocol

`patches/vte/src/lib.rs` splits APC (`ESC _ ... ST`) out of the shared
`SosPmApcString` state into its own `State::ApcString`, accumulating and
dispatching it via a new `Perform::apc_dispatch` (PM/SOS remain fully
discarded, unaffected). `patches/alacritty_terminal/src/term/kitty.rs` (pure
parsing, mirroring `iterm2.rs`'s split) plus `term/mod.rs`'s
`kitty_graphics`/`kitty_graphics_dispatch`/`kitty_process`/`kitty_display`
implement the protocol itself.

- **Scope**: `a=t/T/p/d/q`, `f=24/32/100`, all four transmission mediums
  (`t=d/f/t/s`), `o=z` zlib compression, `m=` chunking,
  `i=`/`p=`/`c=`/`r=`/`z=`/`C=`/`q=`, and the capability-probe response —
  see `kitty.rs`'s own module doc comment for exactly what's implemented.
- **Decode runs off the `vt_log` lock** (2026-09-11): cell reservation
  (footprint sizing, cursor advance) still happens synchronously inside
  `Term::process`, exactly as before — every real target tool (mpv, timg,
  blackcat: raw `f=24`/`f=32` with explicit `c=`/`r=`/`s=`/`v=`) can compute
  its footprint from control fields alone, never decoded bytes. Only the
  actual decode (base64, zlib inflate, file/shared-memory reads) is deferred:
  `kitty_process` queues a `PendingKittyDecodeJob` against a placeholder
  `ImageData` (its `bytes` field is `OnceLock`-backed — `pending()`/
  `complete_bytes()`/`mark_failed()`) instead of decoding inline, and
  `pty.rs::process_chunk` resolves queued jobs in its existing lock-free
  interlude (right where `PtyWrite` replies are already flushed), writing the
  deferred OK/error reply and firing a new `image-decoded` event so the
  frontend can retry a fetch that raced the still-in-flight decode. This is
  what makes a sustained video stream (`mpv --vo=kitty`, `timg`, sending a
  new frame every 16-33ms) not hold `vt_log` for the decode itself — the
  original design goal a 2026-09-11 security review found was never actually
  built (only the *worst-case cost* of decode was bounded, not its lock-hold
  location). PNG format without explicit `c=`/`r=` (auto-sizing, the one
  case that genuinely needs decoded bytes before it can reserve) stays on
  the old fully-synchronous path — see `kitty::finish_decode`, shared
  between both paths so there's one decode implementation, not two. One
  disclosed behavior change: a transmission's eventual decode failure no
  longer prevents its footprint from being reserved (reservation happens
  before anyone knows whether decode will succeed) — cells just never get
  real bytes.
- **Transmission mediums** (Phase 6): `t=f`/`t=t` (file/temp-file) and `t=s`
  (POSIX/Windows shared memory) are implemented by delegating the actual
  OS I/O to the embedding app (`EventListener::read_file_medium`/
  `read_shm_medium`, implemented in `terminal_image_transmission.rs`) —
  the vendored crate only base64-decodes the wire payload into a path/name
  string and hands it off, never touching the filesystem or a shared-memory
  API itself. Policy (`terminal_image_transmission.rs`): a file is read
  only from an absolute path, opened non-blocking and checked with `fstat`
  on the opened handle (a non-empty regular file no larger than
  `MAX_SESSION_IMAGE_BYTES`, read through `take(len)`; FIFOs, devices,
  directories and zero-length `/proc`-style files are refused). `t=t`'s
  delete-after-read follows the Kitty spec's guard: the file NAME must
  contain `tty-graphics-protocol`, the path must be a regular file (never
  a symlink, which is neither followed nor removed), and its canonicalized
  parent must lie inside `std::env::temp_dir()`, `/tmp` or `/dev/shm`;
  otherwise the image still displays and nothing is deleted. Reading itself
  isn't access-restricted beyond that, since the process driving these
  sequences already runs as this user in this PTY. **Replies don't reveal
  local files:** every failure on a local medium (missing path, wrong
  shape for `s=`/`v=`, bad zlib, an `f=100` payload that isn't a real
  PNG/GIF, over the session byte cap) answers the single
  `ENOENT:could not load the image from the requested medium`
  (`kitty::MEDIUM_ERROR`), because remote SSH output names paths on this
  machine. Residual (same as real Kitty): a successful `OK` still tells the
  sender a decodable image of that shape exists at the path. `t=s` never
  trusts the client's claimed `S=`/`v=` size over the OS-reported segment
  size (`fstat`/`VirtualQuery`) and only opens an existing segment. On
  Linux/BSD the segment is copied out with `read(2)` (a segment shrunk
  mid-copy just comes up short, no SIGBUS); macOS can only `mmap` shm, which
  is safe there because a macOS segment's size can't change once set. After
  reading, a segment whose name contains `tty-graphics-protocol` is
  unlinked (the Kitty spec's terminal-side unlink); any other name is left
  alone so escape-sequence output can't remove another program's segment.
  Windows only closes its handle (per spec). **The
  Windows `t=s` path is written against documented Win32 semantics but
  has not been compiled or run on Windows** (this repo is developed on
  macOS/Linux).
- **Raw pixel formats and length**: `f=24`/`f=32` payloads are trimmed to
  exactly `width_px * height_px * channels` bytes regardless of medium — a
  page-rounded `t=s` segment (observed on macOS: `fstat` can report a
  larger size than what was actually written) must never leak trailing
  garbage into the stored image, and a payload shorter than expected is a
  real transmission error (`EINVAL`), not something to zero-pad.
- **Client-chosen image ids**: unlike iTerm2, Kitty's `i=` is chosen by the
  client and referenced by later `a=p`/`a=d` — `terminal_images::ImageStore`
  accepts an optional `client_id` for exactly this (iTerm2 passes `None` and
  gets an auto-allocated id).
- **Responses**: `\x1b_Gi=<id>[,p=<placement>];OK\x1b\\` on success,
  `\x1b_Gi=<id>;<CODE>:<message>\x1b\\` on failure, gated by `q=`
  (0 = both, 1 = errors only, 2 = neither) — `Term::kitty_respond_ok`/
  `kitty_respond_error`.
- **Chunking**: `m=1` on all but the last sequence; only the *first* chunk
  carries real control data (continuation chunks are `m=`/`q=` only per
  spec), tracked via `pending_kitty_transmission`. Accumulated size across
  all chunks of one transfer is capped at `kitty::MAX_CHUNKED_B64_BYTES`
  (96 MiB, mirroring `iterm2::MAX_MULTIPART_B64_BYTES`'s "fail closed, abort
  the whole transfer" pattern) — each individual chunk is already bounded by
  vte's own `MAX_OSC_RAW_STD` (2 MiB), but nothing previously stopped a
  client from streaming an unbounded *number* of `m=1` chunks and growing
  the pending buffer without limit before the app-level
  `MAX_SESSION_IMAGE_BYTES` cap ever ran (found by a 2026-09-11 security
  review).
- **Reservation and decompression size caps** (also from that review):
  `reserve_image_footprint` clamps requested rows to a hard
  `MAX_FOOTPRINT_ROWS = 10_000` — a crafted `r=`/iTerm2 `height=` with no
  clamp of its own could otherwise attempt up to `u32::MAX` `linefeed()`
  calls under the session's `vt_log` lock, a real hang. `o=z` zlib
  decompression is bounded via `Read::take` at 64 MiB before the inflated
  buffer is fully built, closing a classic decompression-bomb path a plain
  unbounded `read_to_end` would otherwise allow.
- **`U=1` Unicode virtual placeholders** (Phase 7): fully implemented —
  `Term::input` recognizes an app-printed `U+10EEEE` placeholder character
  (with diacritics encoding tile row/column/most-significant-id-byte, image
  id in the foreground color, placement id in the underline color) and
  attaches an `ImageCellRef` instead of storing it as a glyph, via
  `try_resolve_unicode_placeholder`. The diacritic table
  (`kitty::ROWCOL_DIACRITICS`) is transcribed verbatim from Kitty's own
  authoritative `rowcolumn-diacritics.txt` and verified against the
  protocol docs' own worked examples (2x2 grid, most-significant-byte,
  left-neighbor diacritic-omission inheritance) via real end-to-end tests
  in `terminal_grid.rs`, not just unit-tested in isolation — this is the
  path image.nvim, snacks.nvim, and yazi's modern driver all actually use.
  Because `z=` is only ever carried on the `a=p,U=1`/`a=T,U=1` registration
  command and never on the placeholder text itself, `Term` remembers it in
  a `unicode_placeholder_z: HashMap<(image_id, placement_id), i32>` (cleared
  on `d=a`/`d=A`, filtered by image id on `d=i`/`d=I`) so
  `try_resolve_unicode_placeholder` can recover the real `z_index` — including
  image.nvim's `z=-1` — instead of hardcoding `0`.
- The Phase 5 frontend renderer covers Kitty placements too, including full
  z-order compositing, raw `f=24`/`f=32` pixel decoding, and heuristic
  overwrite detection — see `docs/frontend/terminal-features.md`'s renderer
  section for the current (no longer gapped) state. Diagnostics-ring elision
  (above) covers Kitty APC payloads the same way it covers OSC 1337.

## Shell Environment Variables

`build_shell_command()` sets these environment variables for spawned PTY sessions:

| Variable | Value | Purpose |
|----------|-------|---------|
| `COLORTERM` | `truecolor` | Advertise 24-bit color support |
| `KITTY_WINDOW_ID` | `1` | Signal kitty keyboard protocol support for heuristic detection by Ink-based agents |
| `TERM_PROGRAM` | `ghostty` | Satisfy Claude Code's terminal allow-list for kitty protocol; also prevents macOS `/etc/zshrc` from sourcing `zshrc_Apple_Terminal` |
| `TERM_PROGRAM_VERSION` | `3.0.0` | Passes Claude Code's version gate (rejects `^[0-2]\.`) |

Additionally, `CLAUDECODE` is removed from the environment (`env_remove`) to prevent nested-session detection when TUICommander itself runs inside a Claude Code session. `NO_COLOR` is also removed from every PTY command immediately after construction because it may belong to a Codex parent that launched TUICommander, not to the independent child session. This does not force application color or override explicit command flags; a deliberate per-agent environment may restore `NO_COLOR` after sanitization.

The same PTY command sanitizer removes Cargo package and executable metadata (`CARGO`, `CARGO_MANIFEST_*`, `CARGO_PKG_*`, `CARGO_BIN_NAME`, `CARGO_BIN_EXE_*`, `CARGO_CRATE_NAME`, `CARGO_PRIMARY_PACKAGE`, `CARGO_FEATURE_*`, `CARGO_CFG_*`), build paths and jobserver state (`CARGO_TARGET_DIR`, `CARGO_TARGET_TMPDIR`, `OUT_DIR`, `CARGO_MAKEFLAGS`), build settings (`CARGO_INCREMENTAL`, `CARGO_ENCODED_RUSTFLAGS`, `RUSTFLAGS`, `RUSTC`, `RUSTC_LINKER`, `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`, `RUSTDOC`, `HOST_CC`, `HOST_CXX`, `HOST`, `TARGET`, `PROFILE`, `NUM_JOBS`, `OPT_LEVEL`, `DEBUG`), build-script dependency metadata (`DEP_*`), and all `MBX_*` keys inherited from TUICommander's Cargo/mbx development launch. It also removes rustup proxy state (`RUSTUP_TOOLCHAIN`, `RUSTUP_TOOLCHAIN_SOURCE`, `RUST_RECURSION_COUNT`) so the next repository can select its own toolchain. Those values describe the TUIC build, not the repository opened in the PTY. User preferences such as `RUSTUP_HOME`, `CARGO_HOME`, `RUST_LOG`, `RUST_BACKTRACE`, `CARGO_TERM_COLOR`, `CARGO_TERM_PROGRESS_WHEN` and `CARGO_TERM_PROGRESS_WIDTH` remain inherited; explicit per-agent or run-config environment values applied after sanitization can restore any removed key when requested.

### Custom PTY environment variables

`AppConfig::custom_pty_env` (Settings) lets the user configure arbitrary `KEY=value` pairs applied to **every** spawned PTY — every production spawn site (`pty/commands.rs` ×2, `mcp_http/session.rs`, the MCP agent spawn in `mcp_http/mcp_transport.rs`, `agent.rs`, `mcp_http/agent_routes.rs`), not just the three that go through `build_shell_command()` above. Applied by `pty::apply_custom_pty_env`, called from `spawn_pty_pair_with_retry`/`_async` (the one function every spawn site funnels through to actually open its PTY) immediately before the `TUIC_PTY_TTY` stamp.

Full env-injection precedence, consolidated (three previously-undocumented overlapping channels):

1. Per-site injections: identity (`bind_pty_identity`), worktree context (`inject_worktree_env`), terminal env (`inject_unix_terminal_env`), shell integration (`shell_integration::inject`) — varies by spawn site (read each site's spawn closure for which it calls).
2. Caller-supplied `PtyConfig::env` (e.g. `AgentRunConfig::env`, edited per run-config in Settings → Agents) and `AgentSettings::env_flags` (currently hardcoded to the `"claude"` agent, injected by `Terminal.tsx` on every session).
3. **`custom_pty_env`** (this setting) — global, user-configured, applied last among the above, so it is a real override rather than a fallback default.
4. `TUIC_PTY_TTY` — always last, unconditional, never overridable by any of the above. Internal plumbing (`tuic-hook` uses it to find its controlling terminal without walking process ancestry).

**Global only, deliberately** — no `.tuic.json`/per-repo tier, the same structural opt-out `copy_paths` uses (see `src-tauri/AGENTS.md`'s Worktree File Sync section), because a committed repo file must never be able to inject shell environment for anyone who opens that repo. Validation (`config::valid_custom_env_key`/`valid_custom_env_value`): a legal env var name, no NUL byte in the value, and not a reserved name (`config::reserved_custom_env_key`, case-insensitive): `TUIC_*` (identity/integration env — an override could rebind a tab's `TUIC_SESSION`), `ZDOTDIR` (overriding it silently kills OSC 133 shell integration, so every tmux `materialize` waits out its whole readiness gate) and the dynamic loader (`LD_PRELOAD`, `LD_LIBRARY_PATH`, `LD_AUDIT`, `DYLD_*`). `config::sanitize_custom_pty_env` applies the same rules plus case-insensitive dedup on every `config.json` load and every save, so the cache, `GET /config`, the Settings UI and the file only hold what is applied; `apply_custom_pty_env` re-checks at spawn anyway. `PATH` stays allowed (see below). This is reachable the same way every other `AppConfig` field already is (a local caller, or an authenticated remote one through the same `require_local_or_auth` gate `save_config`'s route uses) — not purely "local machine only" — but `AgentRunConfig::env`/`AgentSettings::env_flags` already grant an equal or broader capability (zero validation at all) through that identical gate, so this doesn't cross any new trust boundary. Confirmed by an independent security review of the commit that added this setting.

Key-name duplicate detection (frontend list editor and the backend sanitizer) is case-insensitive — Windows environment variable names collide case-insensitively at the OS level, so `PATH` and `Path` as two separate entries would otherwise silently let one clobber the other at spawn time with no indication which.

**`PATH` is not special-cased — setting it here replaces it entirely, it does not prepend.** `inject_unix_terminal_env` (above) prepends the image-CLI shim dir to `PATH` earlier in the injection order; since `custom_pty_env` runs after that and calls a flat `cmd.env(key, value)`, a user-added `PATH` entry silently drops that prepend (and anything else already on `PATH`) rather than augmenting it. The Settings UI hint warns about this explicitly.

Motivating case: `POWERLEVEL9K_DISABLE_CONFIGURATION_WIZARD=true`, set by a user whose `~/.p10k.zsh` has `instant_prompt=verbose` — see the shell-readiness gate below for the actual race this pairs with.

## Pane Shell-Readiness Gate (tmux shim)

`mcp_http/tmux_routes.rs::materialize` (backing `POST /tmux/panes/{id}/materialize`, the tmux compatibility shim's pane-creation path Claude Code's agent-teams feature uses via `respawn-pane`) blocks — after spawning the PTY, before returning — until the shell reaches `SHELL_IDLE`, via `apply_pane_readiness_gate` → `mcp_transport::wait_for_shell_idle` (the same event-driven, non-polling primitive `session action=wait until=idle` uses, extracted into a shared `wait_for_session_predicate`). Bounded at `mcp_transport::SHELL_READINESS_TIMEOUT_MS` (5s), fail-open: a shell with no detectable idle signal within the bound logs a warning and pane creation proceeds anyway rather than hanging.

This closes a real race (`plans/p10k-wizard-hijack-agent-pane-spawn-race.md`): the tmux shim's `respawn-pane` used to write the launch command one HTTP round-trip after `materialize` returned, with no gate at all — a shell still sourcing `.zshrc`/Oh My Zsh/Powerlevel10k could have the raw keystrokes land mid-startup and get consumed by an interactive remediation prompt (p10k's instant-prompt config wizard, in the reported incident) instead of reaching the shell. `SHELL_IDLE` already unifies both readiness signals that exist elsewhere in this file: OSC 133 `'A'` (see "OSC 133 Semantic Prompts" above) sets it immediately for shell-integrated shells (zsh, via TUICommander's own injected integration — reliably present); the silence-timer fallback (see "Shell State (Busy/Idle) Detection") reaches the same state once real prompt output goes quiet, covering bash/fish without shell integration.

**The "already materialized" fast path must also run the gate, not just the fresh-spawn path.** `materialize()` records `pane.tuic_session_id` in topology *before* the gate runs (so a second concurrent caller for the same pane can find it and reuse the session instead of double-spawning) — a code review caught that this meant a second concurrent `materialize` call landing while the first call's gate was still waiting hit the fast-path `return Ok(existing)` immediately, with no wait at all, reproducing the exact race this feature exists to close for that caller. Fixed by calling `apply_pane_readiness_gate` on the fast path too, before returning — cheap when the shell is already idle (`wait_for_shell_idle`'s own fast path returns immediately), correct when it isn't. Regression test: `materialize_fast_path_still_waits_for_a_not_yet_idle_shell`.

**The `tuic-cli` HTTP client's socket timeout for `materialize_pane` must exceed `SHELL_READINESS_TIMEOUT_MS` with real margin.** `ipc.rs`'s default per-request timeout (3s) is shorter than the server's 5s gate bound — without an override, a legitimately slow (not hung) shell startup would make the *client* time out and report failure before the server's own fail-open path had a chance to return `Ok`, turning "slow but working" into an apparent error that didn't exist before this gate. Fixed via `ipc::post_with_timeout`, used by `materialize_pane`'s `IpcBackend` impl with an 8s timeout (originally 5s + 3s margin; now 20s against the 15s marker-gate bound, matching this codebase's "outer bound strictly larger than every bound inside it" rule — see "Which timing assertions are load-bearing" in `src-tauri/AGENTS.md`).

**Scope: every plain-shell create path whose caller types into the shell right away; never an agent spawn.** The gate lives in `tmux_routes::materialize` — the path Claude Code's agent-teams `respawn-pane` uses, and the one implicated in the reported incident — and, since 2026-10-08, in `mcp_transport::gate_new_shell_session`, which MCP `session action=create`, MCP `repo worktree_create spawn_session=true` (`create_session_in_dir`), HTTP `POST /sessions` and `POST /sessions/worktree` await before returning the session id (same primitive, same constant, fail-open with a warning log; it skips a session that is not live or has no shell-state atom, since that can never signal readiness). A shell without OSC 133 integration (`sh`, bash/fish that never sourced `$TUIC_SHELL_INTEGRATION`) is not skipped: the silence fallback reaches `SHELL_IDLE` ~500 ms after its startup output settles, so it does not wait out the bound. `SessionCreated` is unaffected — it is emitted by `register_pty_session` before the gate starts waiting. The pre-rebase branch also gated a shared `pty::spawn_session_for_agent` (used there by the `ai_terminal_*` MCP tools, the cron scheduler and the PR-review watcher); none of those exist on this codebase — the `ai_terminal_*` tools, the scheduler and the watcher engine were removed, and today's agent spawns (MCP `agent action=spawn`, HTTP `POST /sessions/agent`, the desktop `spawn_agent` command) exec the agent binary directly instead of typing a launch command into a shell, so they have no prompt to race. The timeout bound is one shared constant, `mcp_transport::SHELL_READINESS_TIMEOUT_MS`, which any future gate call site must reuse rather than adding a second ad hoc `5_000`.

**The gate is not the only thing that can break a pane's environment: the `respawn-pane -k` interrupt (found 2026-10-19).** direnv exports on the shell's first prompt cycle, from its precmd hook, which runs *after* OSC 133 `'A'` has already marked the shell idle. A slow `.envrc` (secret-manager lookups) is therefore still evaluating when the shim's `respawn-pane -k` arrives, and `tuic-cli` used to send a Ctrl+C ahead of the launch command whenever the pane had been materialized eagerly by `split-window`. That ^C killed direnv (`direnv: error signal: killed`) and the agent started with none of the project's variables (squad panes in commerce-journal lost `ATLASSIAN_API_TOKEN` and `~/.local/bin`). The ^C exists to emulate tmux's "kill the pane's process"; a bare shell has nothing to kill, so `GET /tmux/topology` now reports `foreground_is_shell` per materialized pane (`pty::session_foreground_is_root_shell`: the PTY foreground process group is the shell's own and its image is not an agent) and the CLI sends the interrupt only when that is not `true`. Typed input needs no extra wait *for an ordinary command*: it sits in the tty buffer until direnv's precmd returns, and the command then runs with the env loaded. **That stops being true above 1024 bytes** (see the next paragraph). Unknown (an older app, a failed lookup) keeps the historical ^C. Tests: `topology_reports_whether_a_panes_shell_or_a_job_owns_the_foreground` (app), `respawn_pane_never_interrupts_a_shell_that_still_owns_the_foreground`, `respawn_pane_still_interrupts_a_real_foreground_job`, `respawn_pane_keeps_the_interrupt_when_the_app_cannot_tell` (tuic-cli).

**A long launch line typed before zle exists is truncated, and `SHELL_IDLE` alone does not prove zle exists (found 2026-11-11).** Until zsh reaches its line editor the tty is in canonical mode, whose line buffer holds `MAX_CANON` (1024) bytes on macOS. Further bytes are dropped, the tty rings the bell (`\x07` in the PTY output), and the trailing newline is lost with them, so the pane ends up with half a command sitting unexecuted at the prompt (unterminated quote: Enter would give `quote>`). Claude Code's swarm launch line (`cd … && env CLAUDECODE=1 … HTTPS_PROXY='http://srt.…' https_proxy=… HTTP_PROXY=… http_proxy=… claude …`) carries four copies of the sandbox proxy URL and is well over that limit when the lead runs under srtmon. The plain idle gate released too early because a plain shell is flipped to `SHELL_IDLE` by the 500 ms silence fallback, and a shell whose `.envrc` is slow (direnv + `op inject`, several seconds) is silent for that long right after `direnv: loading`, before its first prompt. Observed in the raw PTY output of two stalled teammate panes: the echoed command stops mid-token followed by `\x07`, `direnv: export …` prints afterwards, and only then the OSC 133 `A`/`B` prompt markers.

The gate for a **zsh** pane (`mcp_transport::shell_emits_prompt_marker`; TUIC owns the `ZDOTDIR` bootstrap, so its markers are guaranteed — bash/fish are not, and keep the plain idle gate) therefore also requires that the session has emitted at least one OSC 133 marker (`has_osc133_integration`) via `mcp_transport::wait_for_shell_prompt`, bounded at the user-configurable `shell_prompt_marker_timeout_ms` (hidden `AppConfig` field, default 15 s, clamped to 1–60 s, fail-open as before; `0` switches the marker requirement off and restores the plain 5 s idle-only gate for someone whose shell integration is broken). `mcp_transport_session_agent::prompt_gate_for_shell` is the one decision function; both `tmux_routes::materialize` and `gate_new_shell_session` (MCP `session create`, `worktree_create spawn_session`, HTTP `POST /sessions`, `POST /sessions/worktree`) use it, reading the session's own `PtySession.shell`. The `tuic-cli` client timeout for `materialize_pane` is 65 s to stay above the 60 s ceiling. This does not cover the other ordering from the paragraph above (direnv's precmd running *after* `A`): a long line written in that window can still be truncated, which is why the launch line itself should not be a 1 KB+ one-liner typed into a shell.

**Long-line write guard (the part the gate cannot cover).** The gate cannot know whether direnv's precmd hook runs before or after OSC 133 `A`, so a long line can still reach a shell that has not yet reached zle. `pty::wait_for_line_editor_before_long_write` closes that: the HTTP write routes (`POST /sessions/{id}/write`, `/write-parts`) hold back any write containing a line of 1000+ bytes (`CANONICAL_LINE_GUARD_BYTES`) while the PTY's line discipline is still canonical (`MasterPty::get_termios()`, `ICANON` set). zle, readline and any raw-mode reader clear that flag, which is exactly the moment typed input stops being subject to `MAX_CANON`. The wait is async (no thread blocked), runs *before* `run_bounded_pty_input` so its 2 s "uncertain delivery, do not resend" bound never turns a deferred write into an apparent failure, is bounded at `LINE_EDITOR_WAIT` (10 s) and fails open with a warning, because a foreground program that stays canonical on purpose (`cat`, a `read` loop) must not wedge the caller. Short writes cost nothing (the length check comes first). `tuic-cli`'s `IpcBackend::write` raises its socket timeout from 3 s to 15 s for writes of 1000+ bytes so the wait is not reported as a failed `send-keys`. **Not covered (deferred, 2026-11-11):** the WebSocket input path and the MCP `session action=input` handler still write immediately; the tmux shim and every HTTP client go through the guarded routes. Tests: `long_write_waits_for_the_line_editor_and_fails_open` (a real PTY whose child leaves canonical mode after 0.6 s).

**Known limitation:** other spawn-then-immediately-write shapes driven by a client (e.g. an MCP client's `session action=create` followed at once by raw `session action=input`, or HTTP `POST /sessions` followed at once by `POST /sessions/{id}/write`) are not gated — they could in principle hit the same p10k-instant-prompt-hijack race under the right timing, just via a different caller. Whether to gate them is an open decision; a client can already avoid it with `session action=wait until=idle` before its first write.

## Child Process Priority

Each spawned shell is given a lower scheduling priority right after spawn
(`lower_pty_child_priority()`), so heavy workloads run inside a pane (`cargo
build`, bundlers, test runners) yield CPU to TUIC's own render loop and the rest
of the system. A child inherits the parent's priority **at fork time**, so every
process the shell later spawns is deprioritized too. The effect only bites under
contention — an idle machine still runs the build at full speed.

| Platform | Mechanism | Default |
|----------|-----------|---------|
| macOS / Linux | `setpriority(PRIO_PROCESS, …)` | nice **+10**, override via `TUIC_PTY_NICE` |
| Windows | `SetPriorityClass(BELOW_NORMAL_PRIORITY_CLASS)` | fixed |

Validated on an M4 Max under 14-core saturation: TUIC's UI goes from frozen
(nice 0) to responsive (nice +10). `BELOW_NORMAL` (not `IDLE_PRIORITY_CLASS`) is
the Windows analog — `IDLE` only runs when the whole system is idle, the
equivalent of macOS QoS-background, which would make builds crawl.

### macOS Thread QoS Elevation

On macOS, the PTY **reader thread**, the **frame ticker**, and the **keystroke-write thread** are all raised to `QOS_CLASS_USER_INTERACTIVE` via `pthread_set_qos_class_self_np` (`raise_thread_for_interactive_io()` in `src-tauri/src/pty.rs`, `thread_qos` module). This is complementary to the child-process renice: on Apple Silicon the scheduler is QoS-band driven — `nice` only reorders threads within a band. Without this elevation, TUIC's interactive-path threads ran in the default QoS band alongside compiler worker threads, causing input latency under heavy builds. Raising to `USER_INTERACTIVE` puts the interactive path in a higher scheduler band. macOS-only; a no-op on Linux/Windows.

## Session Conflict Messages

When an agent reports a session conflict (session already in use or not found)
while the terminal is in shell mode, the output parser emits
`ParsedEvent::AgentSessionConflict` and `ChunkProcessor` drops it: it is the
agent's own exit message, not output to forward. TUICommander writes nothing to
the PTY or to disk in response. (The former `no-session-inject.<TUIC_SESSION>`
flag files were removed on 2026-11-21: no shell wrapper read them any more.)

## No Ctrl-U Prefix (Injected Text Is Appended)

TUICommander never sends a Ctrl-U (`\x15`) before injected text — not from the frontend helpers, not from the backend's `write_agent_command_with_boundary` (MCP/HTTP `session submit`, inbox wakes, deferred prompts, queued commands, dictation). Injected text is **appended** to whatever the input line already holds; it never replaces it (user decision, dropped-items #16). Automated submits that must not merge into a half-typed line are refused up front instead (`partial_composer` in `agent_composer_rejection`; dictation's `Draft` hold; the deferred-prompt watchdog's half-typed-line refusal). Main used to clear the line with a Ctrl-U in its own write; never reintroduce one bundled into the text — Claude Code strips a Ctrl-U inside a long chunk as an invisible character and then refuses the Enter. `ShellFamily`/`get_session_shell_family` remain as an informational classification (it only ever decided whether to skip that prefix on cmd/PowerShell).

The one place a Ctrl-U is still written is an explicit user operation, not an injection: the mobile
composer's draft-to-queue transfer (`enqueue_owned_draft`, see "Mobile Queue" below) clears the live draft after
moving it into the queue, and only when the caller's `expectedDraft` matches what the composer holds.

Frontend input helpers route through `src/utils/sendCommand.ts`:
- `sendCommand(fn, text)` — full command: text + `\r` (the `shellFamily` argument is accepted but no longer changes the bytes). Enter follows text by 200 ms for Codex and 50 ms for other known agents. If the type is unknown but a non-shell process owns the foreground, the frontend uses agent framing and the 200 ms gap; a failed foreground probe keeps shell framing and delays Enter. Codex suppresses Enter for 120 ms after a paste burst.
- `sendPtyKey(fn, key)` — pass-through single key/escape sequence. No prefix, no trailing CR. Use for `ChoicePrompt` option keys, TUI app navigation, and any raw-stdin interaction.

`agentInputPayload` and Rust's agent submission profile frame Claude text above
500 UTF-8 bytes as bracketed paste. This prevents Claude Code 2.1.311 from
losing the first read of a long plain input burst. Review-only dictation uses
the same encoding without Ctrl-U or Enter, so it appends without clearing a
draft. Codex keeps its existing 500-character threshold; short dialog replies
and unverified agents keep their existing input semantics.

Never write `text + "\r"` directly to a PTY — see `src/AGENTS.md`.

## OSC 133 Semantic Prompts

When the shell emits OSC 133 markers (modern bash/zsh/fish with the integration enabled), the reader updates shell activity and terminal command blocks:

| Marker | Meaning |
|--------|---------|
| `OSC 133;A` | Prompt start — delimits a new prompt line |
| `OSC 133;B` | Command start — the user has pressed Enter, command is about to run |
| `OSC 133;C` | Command output start |
| `OSC 133;D[;exit_code]` | Command completed with the given exit code |

`ChunkProcessor.handle_osc133_event` applies prompt-start (idle) and output-start (busy) activity transitions. Command completion still supplies block exit status; it does not close activity before the next prompt. `has_osc133_integration` records whether shell markers have been observed.

The former command knowledge store had no reader and was removed in #2115-1333, including inferred outcomes and the periodic disk flush. Existing history files remain untouched.

## TUI Application Detection

`src-tauri/src/ai_agent/tui_detect.rs` tracks alternate-screen enter (`ESC[?1049h`) and leave (`ESC[?1049l`) to classify the terminal as:

```rust
enum TerminalMode {
    Shell,
    FullscreenTui { app_hint: Option<String>, depth: u8 },
}
```

`depth` is a counter for nested alt-screen pushes (e.g. `less` invoked from inside `vim`). Known app hints — matched heuristically from nearby screen rows — include `vim`, `nvim`, `htop`, `btop`, `lazygit`, `less`, `tmux`, `claude`, and others. The mode is surfaced on `SessionState.terminal_mode`. The PTY processor uses it to distinguish a shell-level agent-session conflict from text displayed inside a TUI. Primary-screen mouse reporting also classifies inline TUIs without overriding alternate-screen nesting.

Output watchers receive the original cleaned stream. The removed xterm-era cursor-home/cursor-up clear injection never fed the canvas grid and is no longer applied to watcher input.

## Silence-Based Question Detection

The reader thread tracks output silence to detect unanswered agent prompts. When the terminal stops producing output for 10 seconds after a line ending with `?` is detected, the session is treated as waiting for input. This complements the instant pattern-based detection in the output parser and catches generic questions that would cause too many false positives if detected immediately (e.g., streaming fragments like "ad?", "swap?").

**Question extraction:** `extract_question_line()` scans changed rows for a candidate, excluding `suggest: [ … ]` protocol rows and their wrapped continuations even when an item ends in `?`. A visible input-box anchor makes chat order authoritative: only the latest chat content above the current prompt may become a question. The changed-row fallback is used only when no prompt anchor is available. This prevents scroll/repaint from resurrecting a question retained above a later answer or completion. Question events carry the input `turn_epoch`, and the state accumulator rejects an event produced by an older turn.

**Codex approval cancellation:** An `Action Required` title raises a confident question. If Codex then paints `You canceled the request` after that approval, shows its ready or interrupted composer, and drops the title, the PTY reader clears the matching question. The clear carries the originating question text and turn epoch; an older cancellation in scrollback or a newer, different question cannot clear the current wait.

**Echo suppression:** When the user submits a line — including bare Enter — the shared desktop/HTTP bookkeeping advances the turn, clears the current wait, and activates a 500ms suppression window (`suppress_user_input`). During this window, matching PTY echo is ignored for question detection.

**Single threshold:** All silence-based questions use a uniform 10-second timeout regardless of whether new output has arrived since the question was detected.

## Shell State (Busy/Idle) Detection

The backend combines explicit lifecycle markers, agent-specific screen evidence,
real output, and silence to emit `ShellState` events (`busy`/`idle`). Rust is the
single source of truth — the frontend does not derive activity from raw PTY data.
Before the first lifecycle observation, shell state is absent and detected-agent
state is `starting`; the internal null sentinel is never serialized as `idle`.

PTY lifecycle events update the authoritative `SessionState` through a lossless
single-consumer lane. The global broadcast bus remains the live SSE/WS transport,
where slow consumers may reconnect after lag, but a dropped broadcast copy cannot
strand the sticky awaiting/idle state.

**Transitions:**
- **Completed turns:** A protocol idle marker survives ordinary output, decorative animation, and subsequent ready-screen timer ticks. Activity metadata must not clear idle evidence before `record_busy` compares ranks. New submitted input or accepted semantic working evidence can reopen the turn.
- **Explicit markers:** OSC 133 shell markers and OSC 7770 agent hooks transition immediately. Output silence cannot override an observed hook `busy`; it ends on hook `idle`, a confirmed interruption, process exit, or a stable ready composer after the submitted turn produced real activity. The last path recovers safely when an idle hook is missed without letting the previous turn's composer cancel a fresh submission. A Claude submission following a hook idle also returns to idle after five minutes with no output or subsequent busy hook when a transcript view hides the composer.
- **→ busy:** A submitted agent prompt, real output, an animated spinner, or an agent-specific `Working` screen transitions via atomic CAS (`try_shell_transition`). Every successful CAS writes a `Shell state →` trace, including injection claims and rollbacks. Positive screen evidence is evaluated even while the stored state is idle, so false-idle is self-healing.
- **→ idle:** The 1s silence timer is the sole heuristic idle path. Plain shells use 500ms; agents use 2.5s and must have no active sub-tasks. Agents with ready-screen adapters require the ready prompt to remain stable for 1.5s.
- **Interrupts:** Ctrl-C and bare Escape record `interrupt pending` but never force idle. Idle follows only after an interrupted/ready screen, explicit Stop, or process exit.
- **Nested prompts (plain shells only):** an interactive subshell — `sh`, `bash -l`, `su`, `sudo su` — is one OSC 133 command that never ends, because the inner shell has no integration of its own and so never emits the closing marker. The outer shell stayed latched `busy` for the subshell's whole life while the user looked at an idle prompt. A plain shell (no `agent_type`) that has been silent for 3s therefore has its foreground process group inspected: if that group and everything under it are shells and privilege wrappers, the explicit busy marker is overruled and the silence path may idle it. Any non-shell descendant (`dd` under `sudo`, a `-c` script) keeps it busy, and the reader still relatches busy on the next byte of output, so this only ever moves an idle prompt. Agents are excluded — their ready-screen adapters already own this. The probe reads the app-wide process snapshot, whose 1s refresher now counts these sessions as demand.

Goose appends its reply below the submitted `> prompt`, so the reader does not apply the fixed input-area chrome cutoff to Goose. Its reply supplies the real activity required to release `user-submit` busy at a stable Ready composer. Protocol ranks and hook-held turns keep their existing rules (#1812-022d).


**Movement is the default busy signal (#446-596f):** "if the text above the input area moves, the agent is active." Post-cutoff `changed_rows` are text-equality diffed (`TerminalGrid::process`), so a byte-identical repaint produces no ChangedRow. Static completed summaries, hints, HUD bars, and banner art are inert. Spinner rows among the changed rows additionally refresh `last_output_ms` while they animate. Claude and Codex have narrowly scoped semantic presence exceptions described below because current versions can freeze a valid active status while a child or blocking hook runs.

**Agent screen adapters:** agy remains prompt-based (`Ready` or `Unknown`; UNVERIFIED until captures exist). agy and Codex accept composers only in the current bottom chrome zone (or the final three rows when no input box can be identified), so a historical submitted prompt or markdown quote cannot report `Ready`. Codex detects `Working`/`Ready`/`Interrupted` from its semantic status near that current composer; both `›` and the newer `»` composer glyph are accepted. Claude treats only a spinner-prefixed phase containing an ellipsis and parenthesized progress as `Working`; this outranks the empty `❯` composer that current Claude versions leave visible during long tools. Completed summaries such as `✻ Sautéed for 1m 25s` remain `Ready`. If Claude emits a premature Stop/suggest before a blocking Stop hook, a live phase marker reopens that turn and clears the stale completion suggestions. Grok similarly keeps its `❯` composer visible during a turn: a leading Braille spinner in its bottom status row is `Working`, and the stable composer becomes `Ready` only after that row disappears. These adapters repair the shell's long-lived OSC 133 busy marker even when native hooks are unavailable or disabled.

**Signal precedence and confirmation:** Explicit hook busy > current Claude/Codex/Grok semantic Working marker > movement (real output / animated spinner) > silence. A ready prompt visible from the previous turn cannot cancel a newly submitted prompt until real activity has been observed; after activity, a stable ready composer can repair a missed hook idle. A current-turn completion marker prevents a stale static Codex Working row from relatching BUSY; movement of that exact semantic row can reopen a Codex internal continuation that starts without PTY input. Claude's current live phase marker can supersede a premature completion from a blocking Stop hook. That reopen is provisional when TUIC's own Stop hook was the last protocol fact (#2837-df6a): Claude keeps its spinner row (`running Stop hooks… n/7`) on screen until its last Stop hook returns, so every Claude turn end reopens. For Claude only, once the timer sees no Working row and no newer hook, submitted line or busy evidence, it restores the Protocol `hook-idle`. Codex internal continuations do not use this recovery: their semantic Working movement can reopen a completed turn, but an Unknown screen must not restore its previous completion. Confirmation then does not depend on a composer the Ready adapter can read, and status-line repaints cannot demote it to Silence rank. A tool-using continuation still reports `state=busy` from PreToolUse; a text-only one ends with another Stop hook. A pending process probe or confirmed meaningful descendant still owns the task lifecycle. Hook-based question suppression activates only after an OSC 7770 state marker is actually received.

**Native v2 plugin lifecycle:** OpenCode 2.2.3 uses the managed default `{id, setup}` plugin and `context.event.subscribe()`. Only a TUIC private `--standalone` launch (native server `--stdio`) may emit to its controlling tty; a shared service stays inactive. Native session/request sets keep a form or permission wait across unrelated activity and duplicate replies. Matching answer/cancel/reject restores current execution activity. Execution settlement, session deletion and location/plugin shutdown retire the owned waits. The existing OSC 7770 consumer and state accumulator remain unchanged.

**Ego native approval lifecycle:** Each empty-title OSC 7770 awaiting marker is authoritative independently of selector repaint bookkeeping. A hard-wrapped MCP approval may not yet have a parsed title when its marker arrives. Screen-text dedup must not swallow the next marker after protocol busy clears the prior wait. The full-screen approval parser joins contiguous hard title rows before `Risk:` and publishes the native controls through the shared session-state accumulator.

**Question lifetime on agent exit:** when an accepted foreground observation revokes an observed agent identity on confirmed shell return, it queues `protocol-question-cleared` through the lossless session-state reducer. This clears confident awaiting state, question text, choice controls and ranked awaiting evidence before any new shell input. The clear carries the current turn epoch so delayed exit processing cannot clear a later submitted turn. Reader admission of agent-owned Question/ChoicePrompt events holds the same session identity lock through enqueue and rejects a revoked or replaced cached identity. Thus an in-flight final repaint cannot enqueue a new wait after exit withdrawal. Unknown helpers, stale observations and startup presets do not trigger this withdrawal. `claude-await-exit-before-input-1985.tcap` covers the real question and exit with no subsequent input.

**Post-exit dialog history:** full-screen Ink dialog recovery and silence-timer chat-question heuristics require an active agent identity. A shell can retain the old footer above its prompt after an agent exits; shell output must not turn those historical rows into a new confident question. `claude-question-exit-2091.tcap` and its accumulator replay cover the real question, exit and successful shell command.

**OSC 777 notification classification:** OSC 777 `notify` is a desktop-notification transport, not an awaiting-state protocol. Raw-stream parsing promotes only unambiguous permission or approval wording (`needs your permission`, `approval required`) to a confident question. Claude's `is waiting for your input` body also arrives after a normal reply at the ready composer; promoting it flashed Waiting input until the silence timer retracted it. Ink pickers use their visible footer and full-screen presence recovery, including hook-instrumented sessions. A debug trace at the session-state setter records the confidence, turn epoch, hook configuration and whether a generic Claude notification reached it, without logging the question text.

**State-regression capture:** Enable `POST /diagnostics/capture` before reproducing (`{"enabled":true,"session_id":"<id>"}`), stop it afterward, and copy the exact `<config dir>/captures/<id>.tcap` file into `src-tauri/src/fixtures/agent_prompts/`. Set `TUIC_CAPTURE_DIR` to an absolute path before launch when captures must go elsewhere; a relative value rejects activation. `GET /diagnostics/capture` reports the selected directory and bytes written. The desktop equivalents are the `get_pty_capture` / `set_pty_capture` commands, surfaced as **Capture Session** in the tab context menu and as the **Toggle diagnostics capture (active tab)** Command Palette action, both whenever `isPerfDebug()` is on (dev by default). `pty_capture::set_enabled_in_config_dir` — the single app-side mutation point every entry point funnels through (the capture engine itself lives in `tuic_terminal::pty_capture`) — dual-emits `AppEvent::PtyCaptureChanged { enabled, session_filter }` (`pty-capture-changed`) so any open tab's "recording" badge updates live regardless of which entry point (or a raw curl POST from outside the app) flipped it; `session_filter: None` means every session is being recorded, so the frontend evaluates "is this session captured" per tab from that pair rather than the event carrying a session id. TUICCAP3 records the initial terminal rows/columns and preserves output/input/reply ordering (reply = bytes the emulator answered to a query, written by `drain_terminal_replies`), original chunk boundaries, and monotonic timestamps. The decoder still accepts TUICCAP2 (same layout, no reply records), geometry-less TUICCAP1 and legacy output-only `.raw` fixtures; replay code must provide independently observed dimensions for those files. Do not build fixtures from `/sessions/:id/output`: the bounded ring can overwrite the signal and its JSON string is lossy UTF-8.

**Reading a corpus back:** `detection_over_capture_corpus` (ignored test in `pty.rs`) replays every capture in a directory through the production composition and reports, per file, the event kinds produced, whether an awaiting badge was left set at the end, and how often `find_chrome_cutoff` found no anchor — the fail-open branch, where no trim happens and every status-line row reaches every parser.

```text
TUIC_CAPTURE_CORPUS="$HOME/Library/Application Support/com.tuic.commander/captures" \
  cargo test -p tuicommander detection_over_capture_corpus -- --ignored --nocapture
```

Captures hold real session content and are not committed; the harness measures them in place. Replay fidelity is bounded by the fixed 41×128 grid it reconstructs — a session recorded at another width wraps differently, which moves chrome detection.

Ego startup readiness uses the same native-composer locator as chrome trimming.
It accepts the legacy context/trust status and the current ten-cell context bar
with a trust field. An empty column-zero composer must remain stable for the
existing readiness debounce before queued initial prompts or mail can be typed;
a draft, working status, or modal content does not grant startup readiness.
The recorded ego 0.4.7 startup boundary is `ego-startup-2948.tcap`.

**Safety consumers:** For agents with a verified screen adapter, peer-message injection and Unix auto-standby require confirmed idle (explicit Stop/OSC or stable ready screen). A silence-only idle can update the cosmetic state but cannot type into or `SIGSTOP` a potentially working agent. Agents without an adapter retain the legacy heuristic behavior until their UI is characterized.

**Standby stops two process groups, not one.** `standby_session` SIGSTOPs the terminal's foreground group and, when it differs, the PTY shell's own group (`pty.rs` `standby_groups`). Stopping only the foreground group freezes the agent but not its parent: an interactive job-control shell is told its child stopped, prints `suspended`, and takes the terminal back, so a parked Claude tab shows a bare prompt where the agent was, and a later SIGCONT resumes the agent as a *background* job (it errors out or stops on its next terminal read) — it looks killed. Measured with a throwaway zsh and `cat -u`: foreground-only STOP left `tpgid` at the shell and the CONT made `cat` die with `Interrupted system call`; stopping the shell group first and waking the foreground group first left `cat` the foreground job throughout. So the shell is stopped FIRST (it cannot react) and the foreground group second, with a rollback that continues the shell if the second stop fails; `wake_session` continues the foreground group first and the shell second, and continues the shell even when the first fails. A session whose foreground group is the shell (an idle prompt, or an agent exec'd in place of the shell) has one group and is signalled once, as before. **The checker is `standby_tick(state, now_ms)`**, one pass with the clock injected (`spawn_standby_checker` only runs it every 30 s), so the whole decision — hidden, settled, idle shell, confirmed agent idle, no background work, idle for the full timeout, timeout 0 wakes everything, orphan visibility entries pruned — is covered end to end in `pty/tests.rs` (and once through the real timer loop). Every wake caller is covered too: focus (`apply_session_visibility`), `resume_pty` (`resume_pty_core`), the MCP `send` handler, the orchestrator mail wake and `wake_all_standby`. Regression test: `standby_and_wake_keep_a_foreground_job_in_the_foreground_under_an_interactive_shell` (a real interactive bash; `ForegroundIdentityProbe` cannot show this because its `bash -c` parent never takes the terminal back).

**Task lifecycle is separate from shell activity:** `shell_state=idle` means the
PTY is quiet; it does not prove that the assigned task finished. An agent's
`suggest: [ ... ]` marker explicitly closes the current task epoch and produces
`agent_state=completed` plus a `state_change: completed` parent notification.
A refused turn (OSC 7770 `state=error`) produces `agent_state=error` and a
`state_change: error` parent notification that carries the agent's `error`
message, never `idle`. A refused child holds no running turn: owned close may
stop it.
Likewise, a visible ready composer may coexist with an autonomous background
command. While a meaningful descendant of the agent is alive, session state
reports `background_work=true` and keeps `agent_state=working`; `shell_state`
remains `idle` because terminal input readiness is a separate fact.

Ego is turn-scoped: once its shell state is `idle`, a descendant or pending
process probe does not promote `agent_state` to `working`. Its OSC 7770 idle
signal ends the active turn even while a background job waits. The shared
snapshot keeps `background_work` and probe metadata for suspend and standby
safety. Desktop, mobile, and `agent ls` read this same derived lifecycle state.

A descendant is excluded from that judgement two ways. By name: the persistent
integration helpers (`mdkb`, `tuic-bridge`, and `node_repl`) and Claude's
standalone timed `caffeinate -i -t <seconds>` assertion. Unix classification
checks both the process name and the authoritative argv path from the shared
process snapshot; a `caffeinate` invocation that wraps a command remains meaningful
background work. And by age: a descendant that started within
`AGENT_STARTUP_WINDOW_SECS` (60s) of the agent itself is session plumbing
whatever it is called.

The startup window exists because the name list cannot be completed.
`codex-code-mode-host` arrived with Codex 0.149.0, and an MCP server started
through `npm exec` reports as `npm` — a name that must keep meaning work,
because a turn also runs npm. Measured on a live 14-session instance on
2026-08-23, every agent owned at least one such daemon, so `background_work` was
a constant `true` and no session could ever leave `working`. In the same
snapshot every daemon appeared within 18s of its agent while work spawned by a
turn was hundreds of seconds younger, which is the gap the window sits in.
Ages come from each process's start time in the shared process snapshot. Where the
platform cannot supply one — Windows `PROCESSENTRY32` carries no creation
time — the window is skipped and the name list is the only rule, which errs
toward reporting work rather than hiding it. Parent `idle` lifecycle mail is
deferred until the real descendant exits, while confirmed-ready message
delivery keeps using the terminal-readiness gate. The first confirmed-ready
observation and every explicit agent IDLE marker arm a generation boundary:
idle/completed lifecycle output waits until a process snapshot newer than that
observation or marker has been reconciled. Fresh working evidence starts a new
readiness episode even within the same task epoch: it invalidates only the
satisfied or pending snapshot boundary, so the next ready observation must
reconcile a newer snapshot while preserving tracked background work and the
snapshot generation. That reconciliation is also an authoritative idle edge for
the session itself: if a registered orchestrator accumulated inbox mail while
the probe still reported it as working, settling the probe reevaluates the
pending payload-free inbox wake immediately. It does not wait for a later child
lifecycle event, and the child payload remains in the inbox. A new idle edge or
first confirmed Ready observation grants a fresh mail-wake attempt budget.
Later stable Ready ticks may chase outstanding mail within that budget, but do
not reset it. A wake blocked before writing any bytes, such as by a retained
user draft, exhausts the budget until new idle evidence arrives. Queued user
commands still use the stable Ready level to retry their existing guarded flush. One app-wide process snapshot is collected at most once
per second on Tokio's
blocking pool and shared by every session. The refresher runs only while a
ready probe or tracked background process needs it, skips missed interval ticks,
and stops scanning stable idle sessions. Enumeration or parse failures preserve
the prior `background_work` value. On Windows, where Toolhelp does not provide
command lines, generic `node.exe` processes are kept as meaningful work rather
than guessed to be `node_repl` helpers.
**`declared_background_work` — a second, hook-authoritative source, deliberately not merged into `background_work` above:**
Claude Code's own `Stop`/`StopFailure` hook payload can include a `background_tasks`
array naming outstanding work still running as the turn ends — not just a
backgrounded tool call (`run_in_background` Bash, `type: "shell"`), but also a
still-running Agent-Teams teammate (`type: "teammate"`; confirmed live 2026-09-16).
`tuic-hook`'s scraper (`background_task_statuses`) doesn't discriminate by `type` at
all, only by `status`, so both shapes flow through the same path — `tuic-hook` scrapes
it and emits the `bgtasks` OSC 7770 verb (see
[Alacritty Integration → OSC 7770](./alacritty-integration.md#osc-7770--tuic-protocol)).
This can't feed the process-tree `background_work` field above: that field's
refresher is demand-gated on `background_work` itself being `true` and runs every
second, so a hook-set value would be overwritten (and its clear path would spuriously
publish a completion) on the refresher's very next tick. Instead it's stored as
`SilenceState::declared_background_work`, shaped exactly like `completion_declared`
just above — single writer, epoch-stamped, self-expiring on the next submitted
turn, untouched by any polling loop — and folded into the `agent_state` ladder
(`state.rs::session_state_with_shell`) as an additional term alongside
`background_work`. Wire-exposed as its own `declared_background_work` field
specifically so the frontend can bypass `background_work`'s idle-preserving carve-out
for this authoritative, Claude-self-reported case (see `activitySnapshot.ts`'s
`effectiveActivityState`). Classified fail-safe, not by an exact `"running"` match:
`background_tasks[].status` is not a documented closed set anywhere (unlike
`notification_type`'s enumerated values) — only `completed`/`failed` are confirmed
terminal from real production captures, so any other status (including a future or
unrecognized one) counts as still active, the same "unanswered evidence counts as
work" philosophy `has_pending_background_probe` already applies to the OS-heuristic
path.

**An idle Agent-Teams teammate does not count as work (2026-10-01).** Claude Code keeps a
teammate in every `Stop` payload's `background_tasks` as `status: "running"` for as long as
it exists, idle and `available` included (measured: the lead's `Stop` at +5 min, +10 min,
+12 min all still listed both finished teammates as running). `declared_background_work`
built from statuses alone therefore stayed `true` forever for any lead that had a teammate —
the lead never went idle, and completion/suggest publication, the parent-idle notification
and standby were all held with it. A teammate's completion also fires **no hook in the lead**:
a teammate is its own Claude session with its own `Stop`, not a `SubagentStop`.

The fix has three parts, all additive and fail-safe:

1. `tuic-hook` also emits `bgtasksummary`: the same array as distinct `type/status` pairs with
   counts (`teammate/running*2,shell/completed`) — bounded by distinct pairs, so it cannot lose
   a late `running` to the 512-byte payload cap the way the joined-status `bgtasks` can.
2. `pty/lifecycle.rs` stores it as `SilenceState::declared_task_summary` (`DeclaredTaskSummary {
   non_teammate_running, teammate_running }`), written right after the `bgtasks` declaration
   in the same hook fire and under the same turn epoch. It is authoritative for that fire —
   it sets or clears the declaration itself, repairing a `bgtasks` whose joined statuses were
   cut at the OSC payload cap and lost a late `running` — but only when a `bgtasks` observation
   for the SAME turn epoch is already recorded (even one that said "nothing running"). The two
   arms read the live epoch separately, so a new prompt landing between the two verbs of one
   fire would otherwise let the late summary stamp the new turn with the previous turn's data.
   A fresh `bgtasks` drops it, and `reset_declared_background_work` clears it. Known limit: the
   summary goes through the same 512-byte payload cap, so an unrealistically wide set of
   distinct `type/status` pairs could still truncate it. **No
   summary (an older hook) means every running task counts, as before.**
3. `SilenceState::declared_background_work_for_epoch_with(epoch, teammates_may_be_working)` is
   the teammate-aware read every consumer uses (`AppState::declared_background_work_for`, the
   parent-idle notification gate, the suggest-drain gate, the standby gate). Non-teammate
   running work always counts; declared teammates count only if
   `AppState::lead_teammates_may_be_working(lead, declared)` says so. The closure is lazy and
   must not take a `SilenceState` lock (the caller holds the lead's own); it reads only the
   tmux topology and the teammates' shell-state atomics.

**Fail-safe: an unaccounted-for teammate counts as working.** `lead_teammates_may_be_working`
answers "yes" when the hook declared more running teammates than there are linked panes, and
otherwise only if a linked teammate's terminal is busy. So a missing link (old `tuic` binary,
plain `tuic alias`, an in-process teammate, a pane made before the link existed) degrades to
exactly the pre-change behavior (lead stays working) rather than the opposite error of
calling a working lead idle. The teammate's busy signal is its own terminal's `shell_states`
atomic, which for a hook-instrumented Claude session comes from its `UserPromptSubmit`/`Stop`
hooks (a teammate's `Stop` reported `background_tasks: []` and flipped it idle in the live
captures); a teammate pane with no hook state would read idle, which is the residual risk.

**Known limitations, deliberately not fixed (2026-10-01):**
- `TmuxPane::lead_session_id` is first-write-wins and validated only as "names a live session". A
  caller that can already drive the tmux shim could materialize a virtual pane first with a wrong
  but live origin, so the real lead would not count that teammate (and could read idle while it
  works). Needs local IPC access, which can already write to any session; binding the link to the
  caller's own `$TUIC_SESSION` identity would close it.
- A teammate's busy signal is its own terminal's `shell_states` atomic. A teammate pane with no
  hook/OSC state would read idle even while working (hook-instrumented Claude teammates report
  correctly in live captures).
- `bgtasksummary` goes through the same 512-byte payload cap as `bgtasks`; an unrealistically wide
  set of distinct `type/status` pairs could still truncate it.
- `read_stdin_bounded` in `tuic-hook` reads the real process stdin and is not unit-testable
  in-process; only its constants are pinned.

**A closed teammate terminal is not a linked teammate.** `tmux_routes::teammate_session_ids` only
returns teammates whose `shell_states` entry still exists; the topology is reconciled lazily, inside
route handlers, so a dead pane otherwise keeps its `tuic_session_id` and would satisfy the fail-safe's
"declared <= linked" check after Claude had already dropped that teammate — masking a genuinely
unaccounted-for one. The trade-off: until the lead's next `Stop` refreshes its list, a teammate that
just closed still counts as declared-but-unlinked, so the lead keeps reading working (the pre-change
behavior; it self-corrects). `lead_of_teammate` deliberately still resolves a closed teammate so the
lead is republished when the teammate's row disappears.

**Lead ↔ teammate linkage** comes from the tmux shim, because a teammate's own hooks carry no
parent reference (payload and hook env hold only its own `session_id`/`TUIC_SESSION`). `tuic-cli`
runs inside the lead's PTY and sends its own `TUIC_SESSION` as `origin_session_id` on
`POST /tmux/panes` and `/tmux/panes/:id/materialize`; the server validates it against live
sessions and stores it as `TmuxPane::lead_session_id` (first valid value wins, never
overwritten). `tmux_routes::teammate_session_ids` / `lead_of_teammate` are the lookups. An
older cli, a plain `tuic alias` user, or an unknown id leaves the link unset, in which case a
teammate-only declaration is not working (nothing can be busy on its behalf).

**The lead is republished when a teammate's state moves.** Nothing fires in the lead when a
teammate finishes, so `AppState::publish_session_state_change` (the accumulator's only
publisher) also publishes the lead's current state whenever a teammate's own published state
changes or its row disappears, reusing the same baseline dedup so the lead emits only if its
derived state really changed.

**The clear path is a separate method from `completion_declared`'s, not folded into
it (fixed 2026-09-16).** It originally was: `reset_suggest_memory()` cleared
`completion_declared` and `declared_background_work` together, on the reasoning "a
new turn invalidates any prior declaration." But `reset_suggest_memory()` is also
called from `apply_working_evidence`'s unrelated "reopen a stale completed/idle turn
on renewed screen evidence" path (`can_reopen_completed` is unconditionally true for
`agent_type == "claude"`) — which is not a new turn at all. An orchestrator polling
its still-running teammates produces exactly this kind of renewed screen activity,
and each poll was silently erasing an still-accurate `declared_background_work=true`
claim until the next real `Stop` hook happened to re-assert it — observed live on an
Agent-Teams parent session ("ai-usage") whose declared-background badge flickered
false between polls despite its teammates still running. Fixed by splitting the clear
into its own `SilenceState::reset_declared_background_work()`, called only from the
genuine new-turn-submission sites (`note_submitted_input_with_hook`'s two branches,
and the desktop keystroke line-submit path in `apply_desktop_input_bookkeeping`) —
`apply_working_evidence`'s reopening no longer touches it.

Submitting new user or PTY-injected peer input starts a new task epoch immediately,
clearing the prior completion marker and its stale suggested actions before new output arrives.
Claude channel and inbox delivery do not claim a submitted turn; the channel is used only
inside an already working turn. Idle or completed managed composers take the PTY submission
path, and lifecycle changes only after that input or normal activity evidence. Idle
CAS and parent lifecycle notification share the same per-session lifecycle lock;
submitted epoch mutation and its IDLE-to-BUSY transition hold that lock as one
critical section, so a new turn cannot inherit a stale idle notification. The
authoritative parent inbox enqueue occurs under the child lock; parent terminal
wake/dispatch runs only after release, avoiding cross-session lock ordering. A
queued BUSY-to-IDLE transition also carries the task epoch observed before it
waited for the lock and is discarded if a new submitted turn won first.
Without a fresh marker the new task epoch returns to `idle`, not `completed`.

**Transactional peer injection:** Reserving an idle composer creates an ownership token before the PTY write. A failure proven to occur before any byte was written rolls the synthetic BUSY state back to the prior confirmed IDLE state and keeps the message queued. Once any byte may have escaped, failure is `delivery_uncertain`: the session remains conservatively BUSY, the authoritative inbox remains readable, and TUIC does not automatically retry into the terminal. A queued injection waits up to six seconds for Codex and Claude and one second for other agents after Enter for child output plus an agent hook, a new Working screen, or (for agy) the ready prompt disappearing. Codex's stop hook delayed its accepted turn's Working repaint by four seconds; a live Claude notice took 3.8 seconds to leave Claude's internal queue after Enter. A Working screen already present before Enter cannot confirm the new turn: the rb-tool capture showed cursor updates while the queued wake remained in a Codex composer until a manual Enter. A Ready-to-Working transition in output *after* Enter does confirm it, even if the pre-write screen classification was stale. A silent or unrecognised composer reports `delivery_uncertain` and emits an error toast to desktop and browser clients. The toast tells the user to inspect the transcript and composer, and to press Enter once only if the text remains. Further queued entries wait until a human submission or later activity resolves the uncertainty. Enter alone never proves submission. Real output, a Working screen, or an explicit state marker invalidates rollback ownership so a late error cannot erase genuine activity. Amp, Cursor, and Droid retain the previous PTY-write result because they have neither verified screen adapters nor hook support; they need live captures before semantic confirmation can be enabled. `session status` exposes the additive `delivery_uncertain` flag.

Queued confirmation waits run per session so a silent agent does not block other sessions or ordered lifecycle notices on the global injection worker. Each idle edge with a nonempty queue can start a worker; there is no global thread cap. A blocked claim returns promptly, and an active acknowledgement wait lasts at most six seconds for Codex or Claude or one second for other agents. The HTTP queue handler runs the blocking delivery on Tokio's blocking pool. If an agent remains silent with no human input after uncertain delivery, the uncertainty flag and later queued entries remain held until activity or a human submission supplies new evidence.

**Atomic MCP submission reuses the same claim:** `session action=submit` first
requires a confirmed-idle managed agent, an empty composer, no confident
dialog, and an empty shared injection FIFO. It never adds itself to that FIFO.
The claim marks the session BUSY before any bytes; one PTY writer guard then
spans the text in optional bracketed paste (no Ctrl-U: it is appended), a
gap (200 ms for Codex or an undetected agent type, 50 ms for known other agents), and CR, so
neither raw input nor a peer can splice the command. A peer arriving after the
claim queues; a peer that claims first makes submission reject.


Short plain prompt bursts also need the 200 ms submit gap; separate PTY writes
alone are insufficient. Native CLI 0.174.0 evidence recorded an 18-byte prompt
followed by CR at 50.568 ms remaining in the composer, while CR at 204.459 ms
started a turn. Both frontend suggestion clicks and backend guarded submissions
retain this longer gap, without converting short overlay replies into paste events.

### Ego composer recovery state map

| Input or event | Composer state and authority |
| --- | --- |
| Desktop raw input, HTTP/WebSocket/MCP input, paste and native answer keys | Input bookkeeping stamps monotonic input time and feeds `InputLineBuffer`. Unsubmitted text blocks managed input. |
| Direct submit, queued user command, automated notice/wake and keepalive | The shared claim checks idle, foreground ownership, dialogs, uncertainty and draft state before writing. Accepted payload plus CR advances the submitted turn. |
| Explicit draft-to-queue transfer | Requires the expected draft and input transaction; only this explicit user operation may clear that retained draft with Ctrl-U. |
| Reader-originated child output | Only a change to the visible native composer row counts as composer paint. Status/output rows alone do not prove the draft was consumed. |
| Cursor-only bytes, OSC title-only bytes, local cursor restoration and local screen repair | Not composer paint. They cannot authorize recovery, even after an idle clock repair. |
| Resize, sleep/wake repair or wall-clock step | Not child paint. Resize invalidates paint evidence; repaired clocks are rejection gates only. |

For ego, recovery may reset stale write-side text only after a reader-originated
change to the current visible native composer row, ordered strictly after the
last input in one monotonic clock domain. The native adapter must still report
an empty Ready composer, and output must remain quiet for 1.5 seconds. The editor
resets only if its input stamp is unchanged under its mutex; the claim rechecks
this gate. Retained/wrapped drafts, modal controls, unknown screens and old
empty screens fail closed. Other agents keep their tracked-editor gate.

Dropping phantom tracking without Ctrl-U is not a safe substitute: the next
payload could append to an unpainted real draft. Recovery therefore does not
write anything without composer paint evidence. The normal managed submission
waits for the shared empty-composer claim; neither it nor recovery sends a Ctrl-U
(injected text is appended). In the worst case, one unpainted character
plus any number of cursor/title updates still blocks all managed payload bytes.
A genuine discard that produces no visible composer-row change also stays
blocked rather than risking a real draft.

Already accepted commands and wakes retry on confirmed idle, including stable
Ready observations after the idle edge. A rejected `submit` is not queued and
must be retried by its caller only when `retry_safe` is true.

Foreground detection warns once per session when a non-shell process has no
recognized agent type or run-config fallback. Such a session retains the safe
200 ms Enter gap during managed injection.

After a complete write, the existing input bookkeeping records the original
text and CR, clears slash mode, and advances `turn_epoch` once. The MCP handler
waits up to a bounded deadline for `OutputRingBuffer.total_written` to move past
the pre-Enter offset and labels the existing agent screen state when available.
Local composer clearing, epoch mutation, and the PTY write itself cannot satisfy
that acknowledgement. Movement proves the child terminal reacted, not that the
application understood the command. A complete or uncertain write is never
automatically retryable; only rejection/no-byte failure is.

Direct submit and queued user commands can answer an idle `progress-blocked`
conversational wait. A direct answer does not flush automated notices into that
wait. Ranked native dialog ownership still wins over a later progress report;
selectors, approvals and free-text modal questions remain protected.

Mobile Queue supplies `expectedDraft` to validate the live InputLineBuffer before a server-side Ctrl-U and enqueue on this same FIFO. Preflight rejections leave the draft untouched. A write failure may have cleared it already; the caller reports uncertainty and does not retry automatically. Concurrent producers are not transactionally isolated.

An automatic completion held for Codex is listed as a `notice` with
`held_reason: "codex_verified_thread_unavailable"` and no `send_now` in both
IPC and HTTP. The hold stays with the entry when the foreground agent changes;
it does not delay explicit user input or trigger the overdue-wake diagnostic. If
all parked entries are held, MCP `session action=list` reports the same reason
as `queue_blocker`. When an explicit input is also parked, the listing reports
its current composer blocker, if any.

Session Chat busy Send uses this FIFO, not the native CLI queue. Its Pending bubbles use the backend entry id. Chat Send now and Compose Steer call `send_queued_agent_command_now` / `POST /sessions/:id/queue/:command_id/send-now`. They transfer the selected entry out of the FIFO and reserve the next ready composer, so neither an older queued notice nor a mail wake can take it. The shared forced-steer flow sends Escape to a working Claude Code, Codex or ego, waits up to ten seconds for independently confirmed idle, then submits the full owner text with a separate Enter. It never sends Ctrl+B or plain Enter into a busy composer. This also interrupts a running Stop hook instead of waiting for its next natural tool boundary. An idle agent needs no Escape. An absent id returns false without typing. A concurrent steer is refused; raw human input remains available during the wait. Dialogs, drafts, unsupported agents and uncertain writes fail closed. An unwritten queued prompt is restored on refusal; ambiguous payload writes are never requeued. `send_now` is `interrupt` for every supported harness and absent otherwise.

**User-composed commands share that gate:** the Compose panel's enqueue action
(`enqueue_agent_command` / `POST /sessions/:id/queue`) appends to the same
typed `pending_injections` FIFO as peer delivery rather than writing to the PTY,
so a command typed by the user cannot steer a turn in progress. It is appended
and then flushed, never handed straight to `deliver_message_to_pty`: injecting
ahead of any accepted peer message or user command would reorder delivery. Each
flush pops one entry and leaves the session BUSY, so the queue drains one item per
idle window in global acceptance order. `state.queued_commands`,
`list_queued_agent_commands`, `remove_queued_agent_command` and
`clear_queued_agent_commands` cover every parked entry, including server wakes;
clear removes the whole pending queue. Each user command
carries a process-unique id so the Compose panel can delete a single entry —
a queue position would shift under the caller as the FIFO drains.

A queued user command at the FIFO head can answer an idle session's
`progress-blocked` wait. The gate reads the ranked awaiting source; native
questions and approval dialogs still block delivery. The accumulator does not
let a late blocked progress report replace a native dialog's awaiting source.
Server-authored notices
and initial prompts cannot use this exception or be overtaken. Confirmed idle,
foreground ownership, an empty composer and certain delivery remain required.
Successful submission emits `progress-superseded`, which retracts only a
progress-owned wait, not a native dialog that replaced it.

Queue requests may include `idempotencyKey`. A per-PTY bounded recent-key set
reserves acceptance atomically with FIFO append, before the blocking flush. The
last 128 keys survive drain and cancellation and are removed with the PTY;
backend restart also clears them. Duplicate requests do not flush or append.
Both HTTP and desktop IPC return `accepted`, `typed` and current `queued`;
a recognized retry can be accepted even with an empty queue and no new typing.

Each nonempty flush attempt emits one `queue delivery attempt` tracing record with
the session id, agent and shell states at the attempt, queued counts before and
after, whether text reached the composer, whether submission was confirmed, and
whether Enter was sent separately. An uncertain delivery reports uncertain fields
rather than claiming a completed submission; command text is never logged.
Deferred attempts include `defer_reason` (unavailable agent, shell busy,
unconfirmed idle, confident question, partial composer, or a lost claim). If a
Ready screen becomes confirmed after silence already marked the shell idle, the
timer retries this same guarded flush without waiting for another shell
transition; a debug record names that ordering and the pending queue depth.

**Status line ticks:** Animated spinner repaint evidence refreshes both shell activity and `SilenceState`, preventing low-confidence question/tool-error events from contradicting a busy tab. Static mode/footer rows remain chrome only and do not prove activity.

**Status line dedup is per turn:** `ChunkProcessor.last_status_task` keys its dedup on `(turn_epoch, task_name)`, so a spinner rotation inside one turn stays suppressed while the first status line of a *new* turn always re-emits. The epoch must stay in the key because an agent may name every turn identically — Codex always reports `Working`. A session-lifetime dedup swallowed every turn after the first, and since the `status-line` event is the only thing that clears the previous turn's `suggested_actions` (which `session_state_with_shell` reads as a completion marker), the session reported a busy agent as `completed`/`idle` permanently.

**Agent detection:** `detectAgentForTerminal()` fires on shell-state transitions (immediate on idle, 500ms debounce on busy). A 30s fallback poll catches cold starts. This replaces the previous 3s polling interval, reducing syscalls ~30x.

### Process snapshot: native first, `ps` only as a fallback

The shared process snapshot (`pty/screen.rs` `process_tree_snapshot`, refreshed at
most once a second while a probe or tracked child demands it; also the
idle-close guard's `live_bg_runner_commands`) is read natively through
`tuic_core::process_info`: macOS `proc_listallpids` + `PROC_PIDT_SHORTBSDINFO`
(identity, every uid), `sysctl KERN_PROC_PID` (start time, every uid) and
`KERN_PROCARGS2` (argv, same uid only); Linux `/proc`. It no longer execs
`ps -ww -axo pid=,ppid=,etime=,comm=,args=`, which sandboxed hosts refuse to
run (`/bin/ps` is setuid root). The entry's `name` is `argv[0]` when readable
(what macOS `ps -o comm` printed, `-zsh` for a login shell), else the
executable path, else the kernel short name; `command` is argv joined with
spaces; zombies are not listed.

`ps` remains a **fallback**, never the primary path. It is taken only when the
native enumeration fails, or when a process inside TUIC's own subtree (where
every PTY session lives) was listed but its argv or start time could not be
read — in practice a root process under `sudo`, whose argv setuid `ps` can read
and an unprivileged caller cannot. Unreadable processes outside that subtree
(other users' daemons, present on every Mac) do not trigger it. The first
fallback per reason logs one `process_snapshot` warning; if `ps` can never be
spawned here — the exec is denied (a sandbox) or there is no `ps` — it is latched
off for the process lifetime and the native entries are used with `argv_unknown`
set. A transient spawn failure (EAGAIN under a process limit, EINTR) skips only
that snapshot, and a `ps` that started but exited unsuccessfully arms a 60 s cooldown instead of
latching (it may recover; a persistently failing one is not exec'd every second)
(`run_ps_fallback`, test `ps_fallback_latches_only_when_ps_can_never_run`). A shell whose argv is unknown never counts as
"at a prompt" for the nested-prompt override, so `sudo bash -c 'job'` cannot
clear BUSY; such a subtree simply keeps its OSC 133 BUSY latch.

**Removal:** keep the fallback for this release (decided 2026-10-09). Once the
native path has soaked and the warning has not been seen in the field, delete
`ps_process_tree_snapshot` and its allow-list entry in
`scripts/check-no-process-exec.mjs` (which fails `make check` on any other
`ps`/`pgrep`/`pkill` exec, production or test).

## Session State Explain

A troubleshooting dump for "why is this session's status badge what it is" — a session
regularly shows `idle` while genuinely working, or `working` after it already finished, because
the causes shift over time (an agent changes what it prints, a hook stops firing, a screen
adapter's glyph disappears), and until this feature there was no way to ask the running app why
it reached its conclusion.

The visible badge is the product of a **four-layer chain**, and the single most valuable thing
the dump does is say which layer produced the visible answer:

1. **Ranked evidence** — `EvidenceRank`/`Evidence`/`TurnEvidence`, arbitrated by `decide()`
   (pty.rs). Decides busy vs. idle vs. awaiting for the current turn.
2. **Session bookkeeping** — `SilenceState` (pty.rs): the hook latch (`hook_state_seen`), the
   cached screen classification, epoch-scoped `completion_declared`/`declared_background_work`,
   the silence timer. Decides what evidence is even allowed to be recorded.
3. **The `agent_state` ladder** — `resolve_agent_state` (state.rs), called by
   `session_state_with_shell_detailed` and shared verbatim with the explain assembler so the two
   can never disagree. The eight-rung if/else that yields `agent_state`, tagged with which rung
   won (`agent_state_rung`, e.g. `"shell_busy"`, `"background_work"`, `"no_agent_type"`,
   `"foreground_input_blocked"` — a direct program's child owns the terminal, which outranks
   every other rung after `no_agent_type`).
4. **The frontend badge** — `effectiveActivityState` (`src/utils/activitySnapshot.ts`). What the
   sidebar dot / Activity Dashboard actually render — and it can deliberately disagree with layer
   3 (e.g. `shellState==="idle" && backgroundWork` renders `"idle"` for a ready composer even
   though `agent_state` is `"working"`).

TUICommander has **no rule-manifest concept** — no versioned rule set, no remote manifest, no
local-override shadowing. The equivalents reported instead: `hook_state_seen`/`hook_instrumented`
for "lifecycle authority", `Evidence.source` for "matched rule", `has_ready_screen_adapter` for
a structural coverage gap (false for `amp`/`cursor`/`droid` — those agents can never reach idle
from a screen adapter alone).

**The decision trail** (`DecisionTrail`/`TrailEntry`, pty.rs) is the part that doesn't exist
anywhere else: an always-on, bounded (64-entry) ring on `SilenceState` recording every
evidence-recorder call, **including rejected attempts** — `record_busy`/`record_idle` return a
`bool` that every pre-existing call site discarded, so a rejection (weaker evidence arriving
while stronger opposite-verdict evidence is already held) was previously invisible. Each trail
entry has `outranked_by: Option<(rank, source)>` naming exactly what blocked it — this is usually
the actual answer to "why didn't the badge update." Lives as a sibling field of
`SilenceState::evidence`, not inside `TurnEvidence` itself: `TurnEvidence` is `Clone`d to escape
the lock on the PTY reader's hot path (once per chunk), and a ring inside it would deep-copy
several KB per chunk. A `TrailKind::UserSubmit` marker entry at the real turn boundary
(`note_user_submission`) lets a reader segment the trail into turns; the trail deliberately
carries no epoch of its own.

**All three axes are covered, not just busy/idle.** `record_awaiting`/`clear_awaiting` push
`TrailKind::Awaiting`/`ClearAwaiting` entries the same way `record_busy`/`record_idle` do — a
rejected low-confidence screen-scraped question blocked by an already-held confident one is
exactly the kind of fact this trail exists to surface, and the awaiting axis is the one this
repo's own AGENTS.md calls out repeatedly as the hardest to debug.

**`DecisionTrail::push` collapses an exact repeat of the immediately-previous entry** (same
kind/rank/source/accepted/forced/outranked_by — `at` excluded from the comparison) into that
same entry instead of pushing a new one. Without this, the bounded ring floods with duplicate
no-op noise on the PTY reader's hot path: `note_busy_evidence()`'s `clear_idle()` call fires on
essentially every "working"/"real activity" chunk of a busy streaming turn regardless of whether
there was idle evidence to clear, and `record_busy` re-affirms identical evidence on every such
chunk too. Either alone can evict the entire 64-entry ring within under a second of active
output — wiping out the one rejected-evidence entry someone opened the dump specifically to
find. A collapsed repeat keeps the *first* occurrence's timestamp, so its reported age answers
"how long has this been true," not "when was it last redundantly re-recorded" (the same
"preserve `at` across repeats" behavior `TurnEvidence::record_idle`/`force_idle` already have,
for the identical reason). A genuinely different outcome right after a repeat still pushes a new
entry — dedup only ever collapses an exact repeat, never a real transition.

**Assembly** (`pty/explain.rs`, a child module of `pty` so it inherits `SilenceState`/
`TurnEvidence`'s field privacy instead of needing its own accessor set): `explain_session_state_impl(state, session_id) -> Option<SessionStateExplain>`
is read-only — it never mutates `session_states` as a side effect. Three functions that look
like the obvious calls are deliberately NOT used: `get_session_foreground_process_impl` (mirrors
`agent_type` as a side effect), `detect_agent_screen_activity` (bumps a counter a test asserts
on, and a fresh classification isn't the one that produced the current state — `cached_screen_activity`
is reported instead), and nothing re-derives the `agent_state` ladder (the shared
`resolve_agent_state` is called instead). `decide()` IS re-run on the snapshotted evidence to
produce `decide_now` — it's pure, so this is genuinely side-effect free, and `decide_now`
disagreeing with `visible.shell_state` localizes a bug to a missed transition rather than bad
evidence.

**Payload shape** (`SessionStateExplain`, snake_case): `agent` (agent_type, the foreground-
ownership fields agent_type_from_run_config, agent_foreground_observed, spawn_root_role
(`shell`/`direct_program`/`unknown`) and foreground_input_blocked, hook_instrumented,
hook_state_seen, has_ready_screen_adapter, agent_session_id — the agent's own hook-reported
session id, for joining a snapshot to `hook-debug.log`), `visible` (shell_state,
agent_state, agent_state_rung, awaiting_input, background_work, declared_background_work, …),
`evidence` (busy/idle/awaiting snapshots, activity_seen, idle_confirmed, decide_now),
`epoch_flags` (`completion_declared`, and `declared_background_work` — the raw
`declared`/`declared_turn_epoch`/`applies_now` triple plus `age_ms`, `breakdown_source`
(`summary`/`statuses_only`/`none`), `non_teammate_running`, `teammate_running`,
`teammates_busy`, `counts_now` (the value the ladder actually used, equal to
`visible.declared_background_work`), and `consistent_with_visible` — `false` means a teammate changed
state between the payload's own teammate sample and the ladder's independent read, so the capture is
torn and should be re-run; the sample is taken immediately before the ladder read to keep that window
small, and it cannot be closed because the atomics belong to other sessions), `swarm` (present only for a lead with teammates or a
teammate itself: `lead_session_id` and each owned teammate's `session_id`/`shell_state`/`busy`),
also `epoch_flags.declared_background_work.unlinked_teammates` (declared running teammates no
linked pane accounts for; any surplus makes `counts_now` true),
`screen`
(cached_activity, skipped_by_protocol_authority, no_adapter_for_agent), `silence` (last_output,
threshold, remaining_before_fire), `notification` (the last `NotificationClassification`, if
any), `trail` (the ring, oldest first).

**Surfaces** (IPC/HTTP parity, all sharing the one assembler): desktop `#[tauri::command]
explain_session_state` (`pty/commands.rs`); `GET /sessions/{id}/explain-state`
(`mcp_http/session.rs`); MCP `debug action=explain_state` (`mcp_http/mcp_transport.rs` — wired
into **both** `handle_debug` and `handle_debug_unified`, since the unified dispatcher is what a
real MCP client actually reaches); frontend `explain_session_state` `COMMAND_TABLE` entry
(`src/transport.ts`) — a real route, not `INTENTIONALLY_UNMAPPED`, since "the badge on my phone
says idle and it's working" is a browser/remote scenario.

**Frontend**: `src/components/StateExplainModal/StateExplainModal.tsx` renders the payload
section by section, calls the real `effectiveActivityState` on it (never reimplemented in Rust)
and shows an explicit banner when the frontend badge disagrees with the backend `agent_state` in
a way that isn't one of `effectiveActivityState`'s own documented carve-outs. Copy-as-JSON uses
`writeClipboard`, never `navigator.clipboard` directly (a WKWebView-inside-a-modal bug, issue
#101). `StateExplainHost.tsx` is mounted once in `ApplicationOverlays.tsx`, the same
"no UI of its own, reads a shared signal" shape as `PtyOpenUrlHost`/`McpConfirmHost`; both
triggers — the Activity Dashboard row's icon button and the terminal tab context menu's
"Explain State…" item — just call `stateExplainStore.open(termId)` (`src/stores/stateExplain.ts`).

**Live check** (no UI needed): `curl -s localhost:9877/sessions/<id>/explain-state | jq` against
a worktree debug instance's HTTP port — see `src-tauri/AGENTS.md`'s "Test instance vs
orchestrator instance" section for why `:9877`, not the orchestrator's `:14319`/`:9876`.

## Amber Tab Styling

Sessions created via HTTP/MCP (remote sessions) are flagged with `isRemote`. The tab bar applies an amber gradient background and amber bottom border (`rgba(251, 191, 36, ...)`) to visually distinguish remote-created sessions from locally spawned ones.

## Concurrency

- Sessions stored in `DashMap<String, Mutex<PtySession>>` for lock-free concurrent access
- Each session's writer has its own shared `Mutex`, independent from the
  `PtySession` metadata lock. User input, HTTP/WebSocket input, agent injection,
  and terminal-generated protocol replies all serialize through that writer.
  A reader may therefore wait for an in-flight write without blocking PTY
  draining, and mandatory device/kitty query replies are never dropped merely
  because session metadata is contended.
- Reader thread holds `Arc<AtomicBool>` for pause signaling
- Metrics use `AtomicUsize` for zero-overhead counting

Claude transcript discovery, session verification, project-directory lookup and subagent paths share the Claude project-path encoder. It replaces every non-ASCII-alphanumeric character with `-`, including Windows drive colons, spaces, Unix dots and underscores. Claude's hashed suffix for paths whose encoded slug exceeds 200 characters remains unsupported.

### Stored terminal marker coordinates

OSC 133 command boundaries and OSC 7770 prompt rows are eviction-stable all-time rows. The PTY reader forwards these coordinates unchanged on IPC and HTTP/WS; it must not add the end-of-chunk history base.

Claude launch settings apply to prompt and option-first launches. Shell wrappers use backend-captured installed CLI help to recognise subcommands and aliases, without probing again at launch. Help is unavailable unless its `Commands:` section has parseable command rows; empty, whitespace-only or truncated help therefore uses the complete recorded Claude help, including `auth` and advertised aliases. Rust publishes this fallback to the shell environment; generated wrappers also embed it for an unusable cached value. No separate fallback verb list is maintained. The exact hidden `remote-control` command also bypasses settings because its reported CLI refusal confirms that requirement. Hyphenated prompts retain settings. Explicit settings and bare mode remain authoritative.

Headless PTY registration uses the requested terminal geometry without a minimum VT width. A same-size resize preserves that width.

MCP retained-output pages use `VtLogBuffer::lines_since_logical` source-row
start/end positions, including omitted chrome slots. The end is a page boundary,
not the total scrollback size. Logical wrap lines stay whole; raw pages use the
existing output ring and original-byte cursors. See [MCP output paging](mcp-http.md#mcp-tool-session-output).

### Grok transcript Chat view

A Grok terminal is tailed through the same `chat_view::View`, with `GrokAdapter`
(`chat_view/grok.rs`) reading `~/.grok/sessions/<cwd>/<id>/chat_history.jsonl`.
`updates.jsonl` is not read: it carries no user turns. A human prompt is a
`user` row with `prompt_index` and no `synthetic_reason`, unwrapped from
`<user_query>`; context, reminders, hook feedback and task notices are dropped,
`compaction_meta` becomes a notice card. Reasoning summaries become thoughts,
tool calls and results become folded cards (orphan results dropped), and
server-side `backend_tool_call` rows become finished cards. The binding is
`agent_session::grok_chat_history_for_pid`: a unique `active_sessions.json`
entry must match the terminal's cwd and PID. On Unix, a live native child in the
terminal's foreground process group also matches: the supported npm Node
launcher owns that group but Grok registers the native child's PID. Multiple
matching registrations fail closed. The session directory must exist. The newest-session fallback of `discover_grok_session` never feeds
Chat; without an exact entry the snapshot answers `not_bound`. A tab whose agent
changes between Claude and Grok restarts the view. Fixture:
`fixtures/chat_view/grok_chat_history.jsonl` (real rows, payloads replaced).

### Claude transcript Chat view

Claude `Edit` inputs with string `file_path`, `old_string` and `new_string`
project to ACP diff content. Old/new excerpts use the redacted 20,000-character
text budget rather than the 1,000-character raw-input budget. The adapter keeps
that bounded content with the pending tool ID and includes it again with the
result, because ACP tool content updates replace the previous content. Missing
fields and non-Edit calls retain their existing projection. Tool status remains
authoritative: diff content alone does not mean that the edit succeeded.


`chat_view::View::advance` reads complete JSONL rows through `transcript_tail`,
projects them with `ClaudeAdapter`, and retains a bounded ACP update log. Each
view retains an open file-identity handle: replacing a JSONL at the same path
resets the conversation even when the replacement is as large as the old file.
The existing one-second ticker emits wake events; snapshot reads keep it alive.
Binding discovery and its ten-second recheck require the parent JSONL, without
requiring a subagents directory. Each frontend watch owns its cursor; delayed
listener cleanup and snapshot replies from an earlier mount cannot clear or
replace the current Chat conversation.
Ticker stops log a WARN with the terminal ID and reason, and failed frontend
refreshes log a WARN before retrying on the next wake or existing keepalive. It
recognizes older prompt-ID rows without `origin`, excludes harness command echoes
and sidechains, and preserves image/PDF result markers and model fallback cards.
Recorded sanitized cases and the last-30-days schema counts are in
[`fixtures/chat_view/recorded`](../../src-tauri/src/fixtures/chat_view/recorded/README.md).
The opt-in `disk_ticker_http_store_browser_follow_proof` test runs the real
snapshot/SSE routes against two fixture-bound disk transcripts, and renders the
production store and Chat component through worktree Vite. It covers appends,
same-path replacement, a new JSONL binding and a CLI/Chat remount. Set
`TUIC_CHAT_FOLLOW_PROOF_DIR` to a directory under the worktree and run it with
`--run-ignored all`; the installed stealth browser wrapper is required. Binding
discovery itself is outside this fixture. Screenshots and `proof.json` stay in
the specified evidence directory.

The opt-in `view_real_transcript_throughput` measurement reads an authorized local
file at runtime through the same path, reporting both the 2 MiB attach and full
parse times plus process peak RSS. Raw transcripts are never committed.

The recorded chunk-path parity gate covers all `.tcap` captures under `src-tauri/`,
including captures in terminal crates. See [Recorded replay oracle](output-parser.md#recorded-replay-oracle)
for scope, first-difference diagnostics and the explicit regeneration command.

### Bound Telegram interruption

The Telegram daemon arms a draft ownership token in `SessionState` under the
session writer mutex. Raw desktop/HTTP input, atomic input pairs, managed agent
submissions, trust answers and retained-composer Enter retries retire that token
before writing bytes. Retirement records the current epoch, so a delayed draft
cannot rearm it before native submission bookkeeping establishes a new turn.
Terminal protocol replies leave it intact. Stop consumes
the current draft, then checks the token, peer mapping and turn epoch under the
same writer mutex. It writes one Escape without feeding the input line editor.
`SilenceState` is released before the native write; synchronous captured output
can therefore traverse the normal chunk processor. Input bookkeeping remains
post-write and keeps its existing per-request boundaries.

## Remote terminal metadata

Desktop terminals owned by a remote connection subscribe to that daemon's
`/sessions/{id}/stream` WebSocket for parsed events, activity, renames and exit.
Local desktop terminals retain IPC subscriptions. OSC 0/2 titles are applied by
the backend that owns the PTY (`osc_title.rs`: cleaning, the custom/spawn-name
and agent-intent guards, the captured base restored on reset and on exit) and
reach clients as `session-renamed` (desktop event, `/events` SSE, the
per-session socket's `{"type":"renamed",...}` frame, and the remote mirror's
window allowlist). The exit-time restore is emitted before `PtyExit`, so a tab
hears it before it drops its session id. Renames do not change semantic session
activity and bypass the lossless state queue. Authoritative lifecycle snapshots and pushes
apply `agent_type` immediately, including removal when the shell returns; the
30-second foreground probe remains a recovery/discovery path.

The session-state accumulator compares each derived snapshot with the last one
it published. On a change, the baseline and bus readers share one immutable
snapshot. Desktop and SSE still serialize the same payload. This does not skip
snapshot reads or change rate-limit expiry.

### History-anchored viewport scrolling

Coalesced scrolling uses one atomic latest-wins slot for both transports. `terminal_scroll_to_anchor` encodes an all-time row anchor in that slot; the ticker resolves it under the VT lock after pending output. Null follows output. Evicted anchors clamp to the oldest retained row. Offset commands share the slot, so mixed clients retain request order.

### Codex rollout discovery

Heuristic Codex session discovery shares a watched candidate index per `CODEX_HOME`
(up to 16 stores). It scans only today's and yesterday's rollout directories on
initialization. Later lookups use the index; file events refresh changed rollout
paths. Date changes, directory creation/removal/rename events and lost-event
notifications rebuild the recent-day snapshot. A `Modify(Any)` notification
for an existing directory does not invalidate file candidates; Windows reports
these notifications for directory metadata too. Missing directory paths still
trigger recovery. Watches cover only the recent day trees and their shallow
parent boundaries, not the lifetime session tree. Watch failure falls back to
fresh recent-day scans rather than serving stale entries. A replaced watched day or parent directory invalidates the index so the next lookup re-arms its watches, even when the date paths do not change.

Candidates still require a readable recorded cwd, an age of at most five minutes
and an unclaimed session ID. Age and claimed IDs are checked for each lookup.
Replacement and deletion events revoke prior candidates. This optimization does
not make heuristic discovery an exact PID binding or change native Chat binding.

### Codex Chat: exact native hook binding

The Rust `chat_view::codex::CodexAdapter` maps Codex 0.162.1
`event_msg.item_completed` records to the same ACP updates as the Claude adapter.
It retains completed user/assistant text, reasoning summaries, command executions
and MCP tool calls. Tool cards include a main-argument title, bounded `rawInput`,
final status and bounded output. Shared Claude redaction and truncation rules apply.
`response_item` duplicates, unfinished tools and hook instructions are ignored.
Unknown row/item kinds and malformed JSON are counted without stopping later rows.

The shared tail/log has an adapter dispatch seam and preserves its parser on reset.
Codex Chat accepts only native `SessionStart`/`UserPromptSubmit` evidence. The
existing managed Codex hook base64-encodes its JSON stdin on OSC 7770 as
`codex-session=<TUIC_SESSION>:<payload>`. The terminal reader checks its own
inherited TUIC UUID and stores the thread id, rollout path, cwd and foreground
PID in live session state. Every Chat read validates that PID is still live,
the hook/terminal/rollout cwd agree, and the first `session_meta.payload.id`
exactly matches the native thread id. Header reads are bounded to 64 KiB.
No directory scan or newest-file fallback participates in this binding.

Thread replacement discards the cached conversation. Shell return, foreground
agent change and PTY exit revoke identity; a changed/dead PID also fails each
read and lifecycle snapshot immediately. IPC and HTTP/SSE publish only validated
`codex_binding: { session_id }`; absence retracts frontend exactness. Native
evidence is live state, not a persisted proof that can survive process exit.
The normal persisted `agentSessionId` remains available for resume.

Codex 0.162.1 was verified with an isolated CODEX_HOME, inherited TUIC_SESSION
and a native SessionStart hook that cancelled before inference: no model request
was made. Native hooks must be installed/updated through the existing global
hook installer, enabled and trusted by Codex. Launch-scoped turn-complete notify
alone does not establish identity. Unsupported versions, missing/untrusted hooks,
Windows (the existing tty hook transport is Unix-only), and remote terminals
keep Codex Chat unavailable. TUIC never bypasses native hook trust.

Session attachments live in the app data directory, keyed by the runtime PTY id.
`bind_pty_identity` provisions the directory and shell grant environment; structured
launches pass the same directory through `agent_hook_launch::launch_args`.
`release_live_state` removes it at the existing close,
kill and exit boundaries. `AppState::new` sweeps session directories only when their recorded
owner PID is provably dead. Live, reused and unknown PIDs are preserved across
concurrent instances. The owner marker sits outside the granted directory. No cleanup visits a repository directory. Resumed tabs use
new runtime PTY ids, so their read grants point to fresh storage.

Claude asks to trust each new `--add-dir` folder, once per session. `attachments::trust` (`get_attachment_trust_status`,
`GET /attachments/trust`) reads each Claude profile's `.claude.json` (profile discovery shared with the MCP migration,
`agent_mcp::claude_profile_configs`) and reports whether the canonical attachments root or an ancestor has
`projects[<path>].hasTrustDialogAccepted == true`. It is read-only by design: TUIC never writes Claude's trust store, and
a user-opened terminal is never answered, and a managed child (`agent spawn`, workflow) is answered by `managed_first_run`
only for its own session directory (see the first-run paragraph above). Trusting the parent silences the prompt without
widening access; the read grant stays the per-session `--add-dir` (a sibling `pty-*` folder is still unreadable). A managed
child gets its own new folder, so a parent's grant or trust never covers it; the parent's trust only means the child never
sees the question. With trust acceptance off, or for any other directory, the child stops at the dialog and reports
`awaiting_input`.

Suggest choices are published once when the agent is ready, including while background descendants keep the shell busy. The completion lifecycle event still waits for an idle shell and settled background work; publishing choices does not release that gate.

Pending follow-up choices survive a working spinner until they are published, including a Stop-hook repaint after Claude has already emitted its idle hook. Reopening working state retracts completion but retains undelivered choices for the same input epoch; published choices and choices from a submitted previous turn are discarded. While the shell is busy, public Claude session snapshots use that same settled-completion predicate, so a retained final marker does not report completed/idle during active Claude Stop hooks. A final `suggest:` marker may share a Claude redraw with its spinner; this is not a new turn. Working evidence can still reopen an idle or delivered completion (including a blocking Stop hook or a Codex internal continuation).

### Background desktop visibility and remote observers

Background mode saves desktop visibility, then clears it while the windows are
hidden. All terminal WebSocket formats hold a session observation guard; SSE
holds an all-session guard because its event stream is not session-scoped.
The standby final eligibility check shares the visibility lock with observer
attach: a client either prevents SIGSTOP or wakes the already parked process.
The final check also reads current session visibility under that lock, so Show
invalidates a standby tick selected while the desktop was hidden.
Disconnect releases only that observer and starts a full standby-timeout grace
window. HTTP output reads and input also reset remote activity and wake a parked
session under the same visibility lock. Desktop raw input uses that same activity
and wake path before writing bytes, so an already parked shell can recover even
without another tab-visibility transition. Recent user input blocks standby even if
the parsed shell idle timestamp is older. These activity clocks do not change the
agent's semantic busy/idle state. Showing the desktop restores saved visibility
and SIGCONTs only terminals that are visible again.

Standby only stops a foreground group whose pgid equals the PTY child's PID.
An agent launched as a separate foreground job under an interactive shell stays
running: SIGSTOP would let the shell reclaim the terminal, and SIGCONT cannot
restore the job's foreground ownership. Eligible groups are recorded by exact
pgid in `standby_sessions`; wake never recomputes the current foreground group.
A failed SIGCONT retains the record for retry.


### Rust-owned suspended tabs

Rust owns tab suspension in `suspended_sessions.rs`. It checks the current parsed/shell state, persists a record keyed by stable TUIC identity before closing the PTY, and dual-emits `session-suspended` before EOF. `session_resume.rs` verifies the agent store using the saved launch environment. Its host-shell decoder preserves Windows path backslashes and decodes the same quotes and cmd escapes that the launch writer emits, so a quoted profile directory selects the original session store. Resume creates the replacement PTY in Rust and the frontend attaches its returned id. No WebView response is needed; working agents, busy shells, unanswered input and queued commands remain refused. A current-turn pending descendant probe also refuses suspension directly, even when an ego turn is displayed as idle and `background_work` is false.

Each Resume allocates a fresh PTY key and binds the saved TUIC identity before spawning the child. Exit tombstones and delayed cleanup belong to the previous PTY. Suspended-session RPC callers supply top-level session/repository/cwd ownership context, so remote operations stay on the owning daemon even after suspension clears the live session id.


### Shared session wake

`session_wake::ensure_live` checks the live identity map under the suspend lock. Live standby sessions receive SIGCONT; retained sessions resume from the durable record with the same TUIC identity. Concurrent callers receive the same PTY. Creation or storage failure returns a reason and retains the record. Submit uses the existing pending-injection ready gate; mail remains in the inbox and queues only a payload-free wake notice.

Backend wake creation events include `tuic_session` alongside the fresh PTY id. Clients reattach the existing suspended tab by that identity; cwd never identifies a tab. Retained aliases resolve to the saved peer identity before mail validation.

### Guarded plugin submissions

`send_agent_input_if_empty_blocking` reserves a per-session reentrant input transaction across readiness/draft checks, the existing agent submission writer, and input bookkeeping. Desktop raw input and HTTP/WS raw input hold the same transaction through bookkeeping, so typing before a guarded send prevents it; typing during either scheduling gap waits until after Enter and remains a draft. The lock is reentrant because bookkeeping can synchronously enter another input helper. The ordinary explicit plugin reply path is unchanged.

### Automatic idle-agent hibernation

The backend checks unattended top-level agent tabs every five seconds. `agents.hibernate_idle_minutes` defaults to 60 awake minutes; zero disables the sweep. `agents.hibernate_scope` defaults to `background_only`; `always` also permits foreground hibernation. Both machine-owned controls are in Settings → Agents (Expert Mode).

Hibernation requires an idle agent and a verified resume session in its saved profile. Plain shells and agents without a verifiable resume session stay live. Unread peer mail, pending commands or background work, awaiting input, attached readers, keep-open tabs (whether addressed by their live PTY or durable peer identity) and open automation runs prevent hibernation. Managed children retain their separate idle-close policy. Sleep gaps longer than 30 seconds do not advance the idle clock.

The normal Rust suspension path persists `reason: "idle_hibernate"` before ending the PTY. Opening the tab, submitting input or sending peer mail uses the shared wake path. Storage or resume-verification failures leave the live session intact.

### Desktop visibility and frame timeout recovery

Hidden desktop subscriptions receive no grid frames. The backend retains the authoritative grid and scroll position; showing a viewport requests a full frame. The desktop transport serializes epoch-scoped visibility publications so a delayed hide cannot overwrite a newer show. It requests the show frame only after publishing visibility; the canvas owns that request only for WebSocket transports. Bell events are emitted by the PTY reader through desktop session events and HTTP SSE/WebSocket events, independently of grid serialization. Repeated BEL bytes in one processed chunk coalesce into one session bell. History-base metadata refreshes with the show frame. Browser/PWA grid watchers remain independent, and backend activity/question parsing keeps running.

For a visible desktop, three abandoned frames without real receipt progress pause ordinary delivery until a new receipt or explicit full-frame request. Synthetic abandonment does not count as receipt progress. A frame timeout alone does not prove a frontend heartbeat failure.

Native ego OSC 7770 `ego-recovery` snapshots are validated at the PTY boundary
and accumulated as `SessionState.provider_recovery`. The existing desktop and
SSE `session-state-changed` snapshot carries the same object on both transports.
The parent lifecycle inbox receives entry/exit notices. MCP session `force_retry`,
desktop `force_retry_provider_recovery_command`, and HTTP `POST /sessions/{id}/force-retry`
share one backend transaction. It
requires an ego recovery snapshot and an empty tracked composer, holds the input
transaction, and uses the normal agent-aware command writer to submit `/retry`
once (no automatic retry or queue). See output-parser.md for the wire contract.

### Native ego `agent-event` verbs

ego 0.4.3 writes `ESC ] 7770 ; agent-event=<base64 JSON> ESC \` beside its coarse
`state` frames (contract: ego `docs/internals/terminal-agent-events.md`). The
single consumer is `pty/ego_events.rs` (`EgoEvents`). It runs for `agent_type ==
"ego"` and also while `agent_type` is still unknown, because a plain shell tab
learns it only on the 1 s silence tick. It accepts version 1 envelopes for agent
`ego`, at most 16 KiB decoded, and ignores anything else without touching state.
Frames before `session_start` are ignored: the contract makes it the header of
every stream and describes no mid-stream attach.

| Event | Effect on the accumulator |
| --- | --- |
| `session_start` / `session_end` | Settle the modal, end all tools, forget turn, children and outcome. |
| `turn_start` | Opens the turn; forgets its children and the last outcome. |
| `tool_start` / `tool_end` | Tool readout (`tool-activity`, see above). |
| `child_start` / `child_activity` / `child_end` | Adds / relabels / removes a child of the current turn by `id` (duplicates ignored, at most 64). |
| `modal_open` / `modal_end` | Names the open wait; only the matching `id` settles it; a settled id never opens again. |
| `turn_end` | Records `data.outcome` and ends the turn, its children, tools and modal. Late frames of that turn are ignored. |

`ChunkProcessor::publish_ego_turn` emits `child-activity {children}` and
`turn-outcome {outcome}` only on change; the accumulator stores them as
`SessionState.native_children` and `native_turn_outcome`, which `PtyExit`
clears. They are descriptive only: busy, idle and awaiting still come from the
coarse `state` frames, so a `modal_open` alone never raises awaiting. Replay
evidence: six real 0.4.3 captures under
`src/fixtures/agent_prompts/ego-native-0.4.3-*.pty`.

### ego transcript Chat view

The export reader checks the child exit status before reporting an absent header.
An incompatible executable that refuses `--after` returns an export failure with
its configured path and status, not a misleading transcript-format error. A
successful empty export still reports the missing v1 header.

The foreground ego PID first resolves through the process-owned
`EGO_HOME/pids/<pid>.json`. The indexed UUID must have a held writer lease
with the same PID under `EGO_HOME/sessions`. A corrupt, mismatched or unlocked
index target fails closed; only an absent index uses the legacy lease scan.
The root/PID cache still validates held leases for older ego versions.
No newest-file fallback is used. A failed environment read
fails closed rather than selecting the host's default ego store. The configured
absolute ego executable reads the bound session through the published local
transcript v1 command, `ego export SESSION --format transcript --after SEQ`.
No private event-log layout is consumed. Missing binding or an unreadable export
is returned as `not_bound` so both frontend hosts retain the reason.

`chat_view::View::advance` invokes this incremental source from the existing
ticker. It checks the header version/session before accepting records, bounds
each record to one MiB and each export to ten seconds, and keeps the existing
2000-entry/four-MiB view log. Session-local sequence gaps are valid. Completed
messages are authoritative; preview deltas are omitted to avoid duplicate full
answers. Tool starts/results share their item ID. Goal continuations and
compaction checkpoints are notices rather than human input. Rebinding after
compaction resets the shared epoch and adapter cursor. No separate follow
process, channel, ACP connection or browser event stream is added.

The real CLI loopback recording and provenance are in
`fixtures/chat_view/ego/README.md`. This requires an ego version with the published
transcript v1 contract; older executables return an unavailable reason.

### Exact soft-wrap text boundaries

Grid text and styled log extraction preserve trailing cells on WRAPLINE rows. Those spaces are source content, not padding. MCP text output concatenates these rows without inserting a separator. Styled HTTP, WebSocket and IPC log rows include `wrapped: boolean`; a finalized row can still continue into the current screen. Only non-wrapped row tails are trimmed.

### Slash-menu replacement and retraction

The chunk processor parses the current screen while the input FSM is in slash
mode. A single filtered command is a valid menu. A previously published menu
gets one empty `SlashMenu` event when the menu disappears or slash mode ends,
so the shared session state cannot retain an older list. Empty-menu retraction
is not emitted repeatedly during busy output. No mobile-only filter is used.

### Overdue background wake evidence

The process snapshot refresher checks queued BG DONE user-command entries once
per second on its blocking worker. After 60 seconds in the queue, each entry
claims one diagnostic report. The report uses source `bg-wake` in the normal
bounded application log ring. It snapshots all injection gates, the cached
screen activity, background-work/probe state, and a fresh OS process inventory.
No extra enumeration occurs when no BG DONE entry is overdue. An overdue batch
shares one fresh enumeration. Relevant foreground and detached-runner trees
are limited to 128 rows per session, with a total and truncation flag. Process
rows contain only PID, parent PID, executable basename (64 characters), age and
a matching-runner flag. Queue text, argv and environment are not logged.

This observer is independent of busy/idle edges. It does not change queue order,
claims, retry rules or process reconciliation. A `queued` CLI receipt remains
an acceptance receipt even after delivery. Missing inventory is reported as
unavailable, never as proof that work stopped.

### Abandoned shells

Desktop sidebar session rows and mobile session cards mark a parentless plain shell as **Abandoned** after one idle hour and show its idle age. The five-second backend sweep requires a fresh OS process inventory: the PTY child must be an interactive shell with no child processes. An unknown inventory, script, foreground command, background child, detached TUIC job, managed identity, live child session, pending input or keep-open hold prevents closure. Unsupported or incomplete OS process observations fail closed.

Settings → Agents → Idle agent hibernation (Expert Mode) includes **Close abandoned shells after (hours)** (`agents.abandoned_shell_hours`). The machine-owned value defaults to **0 (off)**; whole hours from 1 to 65535 enable closure. Idle age is measured from the most recent input, output or semantic activity, including elapsed time while the machine sleeps. Closure rechecks the process inventory and activity at the destructive boundary, and uses the normal session close/tombstone path. The sweep can lag the threshold by one five-second tick. A remote daemon applies its own setting, not the desktop host's value.

### Session usage identity

The mobile overflow uses `session_usage.rs`, not parsed warning percentages or
user-configured terminal chrome. Claude reuses the live profile resolver and
cache with primary OAuth GET only. Codex reads live process HOME/CODEX_HOME
and profile flags, rejecting unbound configuration overrides and local-provider
modes. Codex root profile flags precede the App Server subcommand. ego requires
the existing exact PID/session binding, the terminal executable (or normal agent
binary discovery), the manifest workspace and the actual store. AI Chat ACP
executable configuration is not required. Explicit CLI store
overrides remain unavailable rather than guessed. Its `usage --json` output is
capped at 4 MiB and 25 seconds. The status-bar badge and session details share
one identity-bound raw report cached for 30 seconds; formatting remains separate.
Both consumers recheck the live binding after every read, including cache hits,
and the 30-second deadline includes the single-flight lock and reader queue. Codex snapshots are cached for five minutes. Cache entries are
bounded to 32, with per-identity single flight and two concurrent CLI reads.
Cached fallback after a transient failure is limited to 30 minutes; session details
mark it stale. The compact ego badge retains its existing text format.
Claude cache fallback retains its existing age policy and is explicitly stale.

### Secret output ingestion

`ChunkProcessor` masks known values and spawn-bound task secrets before feeding
bytes to the grid, output ring, WS broadcast or tcap recorder. The reader uses
the same sanitized chunk for output watchers and scoped diagnostic byte rings;
ordinary sessions keep their pre-transform flight recorder. A zeroizing stream
carry withholds possible split-value prefixes. Terminal queries end the current token:
a complete known value is masked, while an unresolved prefix is released before
the query so cursor replies include preceding text. This assumes producers query
between tokens, never inside a secret. Non-query controls (including SGR and OSC
metadata) and plain read boundaries remain transparent to secret matching.
Teardown removes the session's mask material, while retained terminal output is already sanitized. Task TTL
revokes new environment injection, not an active session's masks.

EOF escape-buffer residue goes through the same `ChunkProcessor` sanitizer before
ring, WS, history, capture and watcher publication. Embedded base64 credentials
use bounded aligned representations, including shared boundary-character bits,
so arbitrary read splits do not lose decoding context. Retained overlap bytes
keep their existing redaction marks while remaining available for future matches.

### Pi managed extension lifecycle

`agent_hook_pi` owns a first-line-marked `extensions/tuic.ts` under the Pi agent directory. Lifecycle callbacks and paired extension UI promises emit ordinary OSC 7770 state frames to the controlling terminal. A modal owner survives tool callbacks; a finally path returns to current activity, and shutdown invalidates old owners. Both desktop and HTTP/SSE render the normal session accumulator. The native `pi-extension-modals-2629.tcap` fixture records geometry, input/output directions and original chunks from Pi 0.84.2. Replay tests include adjacent immediate-failure records coalesced into one read.

## Grok native hook receipts

`ChunkProcessor` correlates owner-scoped `OSC 7770;grok-hook=<TUIC_SESSION>:<base64 JSON>` receipts by native session, prompt and tool request. Once native receipts are active, imported coarse Grok state hooks cannot settle or rearm a permission wait. The shared parsed events and desktop/HTTP event paths remain the transport contract. PTY and ACP routing remain separate; this decoder handles only Grok PTY output.

Codex global hook trust is setup state, not a parsed terminal wait. Native
`hooks/list` verification can report `reviewRequired` in Settings without
emitting awaiting/busy/idle. Launch-scoped status notifications, PTY event
accumulation and ego PTY/ACP request ownership are unchanged.


### Native Windows hook availability

Native Windows does not install or inject POSIX status hooks. When the owning backend has a usable bundled `tuic.exe`, generated Windows hooks call `tuic.exe agent-state`, which uses the named pipe with a `CONOUT$` fallback. Without that CLI, hook state returns `unsupported` and hook/status setters reject changes without writing preferences or user hook files. Settings follows the owning backend response, including for remote machines. External agents retain heuristic detection. ego keeps its native PTY OSC signals and its separate ACP path.

### Claude permission hook ownership

Claude launch and installed hooks carry native stdin as base64 JSON: `OSC 7770;claude-hook=<TUIC_SESSION>:<hook pid>:<base64> ST`, then `OSC 7770;claude-hook=<TUIC_SESSION>:<hook pid>: ST` ends the receipt; the hook pid keeps concurrent hooks apart. Like every generated hook (Claude, agy, Codex and its notify script, Grok), the hook posts its frames to `POST /sessions/$TUIC_SESSION/hook` on the local socket `$TUIC_SOCKET` (#2749-bee7). The route feeds them to the session's PTY reader between two reads, so they never share the tty with the agent redraw and never reach the grid. The reader keeps at most 1 MB of base64 for each receipt and drops a `tool_input` over 16 KB. When the socket is missing, the HTTP client is missing or TUIC refuses the post, the hook falls back to the tty: frames of at most 768 base64 bytes, each a separate printf, because `sh` printf writes in 1024-byte pieces and a redraw escape cut one large frame (#2747-636f). A fallback receipt over 32 KB of base64 is not sent, because a macOS pty writer sleeps mid-write under backpressure and another writer gets in. A client timeout does not fall back, because TUIC may have processed the frames already. The reader accepts the frames only for the owning Claude terminal. `UserPromptSubmit` scopes pending tools by native session and prompt; `PermissionRequest` matches tool name/input to an unresolved `PreToolUse`, because the recorded CLI omits the request's tool id. Only `Notification(permission_prompt)` can create this wait. Broad tool success/failure clears its matching owner. Other tool activity cannot clear an open permission, question, plan or elicitation dialog.

On POSIX hosts the generated `claude.json` also sets `statusLine` to `agent-hooks/claude-statusline.sh`, with only `type` and `command`, so the user's `padding` and `refreshInterval` still apply (Claude merges the object field by field; spike S5 in `quota-source-spikes.md`). The relay posts the status line stdin, with `CLAUDE_CONFIG_DIR` and `HOME` as `x-claude-config-dir` / `x-home`, to `POST /sessions/$TUIC_SESSION/claude-status-line` on the local socket. TUIC stores the `rate_limits.five_hour` / `seven_day` windows for that credential, which the `claude-code` quota owner returns from `observed()`, and answers with the user's own command: the first `statusLine.command` of `<project>/.claude/settings.local.json`, `<project>/.claude/settings.json`, `<config dir>/settings.json`. The relay runs it under `/bin/sh` with the same stdin and prints its output. A repeated identical payload keeps its first arrival time. Without a socket answer the relay prints nothing. Windows does not get the relay.

The Claude permission adapter joins wrapped option labels beneath the exact permission heading and footer. The normal native choice-input path then clears accepted, refused and cancelled permissions even when the CLI emits no post-tool hook. Prompt submission, Stop, StopFailure, SessionEnd and confirmed foreground exit retain their existing retraction paths. Duplicate completed tools cannot recreate a request. Bookkeeping retains at most 64 pending and 64 retired tool ids; stored tool input is capped at 16 KiB. The lifecycle envelope is capped at 1 MiB encoded. Invalid/oversized receipts leave screen recovery available. Both desktop and HTTP/SSE clients consume the existing session-state accumulator; no transport fields change. Native ego PTY OSC and AI Chat ACP owners remain separate and unchanged.

A resolved native choice hands its answer from input bookkeeping to the reader through `SilenceState`. The reader retires the permission owner before another native request, even when the accepted tool is still running; partial wizard answers keep their question owner.

Silent managed PTYs receive an additive `stalled` inventory flag and one parent mail per silence episode; the same sweep nudges the worker once and never stops the PTY: the stop is an explicit parent decision. A BLOCKED hold is exempt; the notice reports running background work. See [silence policy](../user-guide/agent-teams.md#silent-managed-workers). Detached CLI job deadlines stop only their own command group/tree; see [CLI deadlines](../user-guide/cli.md#background-command-deadline).

AI Chat busy, awaiting and idle state is not parsed from terminal output. It is derived in Rust from the ACP turn, open seats, tool calls and ego child frames (`src-tauri/src/acp/activity.rs`) and never enters `ParsedEvent` or the PTY session-state accumulator (#2637-c6d3).

## Forced-kill exit status

When a session is removed for an immediate kill, teardown records an exit-code
fallback before the reader can publish the exit event. Unix uses `128 + SIGKILL`
(137). Windows uses 1, the termination code passed by portable-pty to
`TerminateProcess`. The reaped child status replaces this fallback when available.
