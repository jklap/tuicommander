use crate::launch_service::description::PtyDescriptionUpdate;
use crate::launch_service::spawn::spawn_with_identity;
use crate::pty::resolve_shell;
use crate::{AppState, MAX_CONCURRENT_SESSIONS};
#[cfg(test)]
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use uuid::Uuid;

use super::mcp_agent_action::AgentAction;
use super::mcp_session_action::SessionAction;
use super::mcp_transport::insert_optional_value;
use super::mcp_transport::to_json_or_error;
use super::mcp_transport_ancillary::resolve_mcp_origin_pty;
use super::mcp_transport_ancillary::resolve_mcp_origin_session;
use super::mcp_transport_peer::PEER_IDENTITY_BIND_LOCK;
use super::mcp_transport_peer::handle_typed_messaging;
use crate::launch_service::identity::TASK_POLL_INTERVAL_MS;
use crate::launch_service::identity::caller_task_identities;
use crate::launch_service::identity::now_unix_ms;
use serde::Deserialize;

/// Translate special key names to terminal escape sequences
pub(super) fn translate_special_key(key: &str) -> Option<&'static str> {
    match key {
        "enter" | "return" => Some("\r"),
        "tab" => Some("\t"),
        "escape" | "esc" => Some("\x1b"),
        "backspace" => Some("\x7f"),
        "delete" => Some("\x1b[3~"),
        "up" => Some("\x1b[A"),
        "down" => Some("\x1b[B"),
        "right" => Some("\x1b[C"),
        "left" => Some("\x1b[D"),
        "home" => Some("\x1b[H"),
        "end" => Some("\x1b[F"),
        "ctrl+c" => Some("\x03"),
        "ctrl+d" => Some("\x04"),
        "ctrl+z" => Some("\x1a"),
        "ctrl+l" => Some("\x0c"),
        "ctrl+a" => Some("\x01"),
        "ctrl+e" => Some("\x05"),
        "ctrl+k" => Some("\x0b"),
        "ctrl+u" => Some("\x15"),
        "ctrl+w" => Some("\x17"),
        "ctrl+r" => Some("\x12"),
        "ctrl+p" => Some("\x10"),
        "ctrl+n" => Some("\x0e"),
        _ => None,
    }
}

pub(super) fn uses_agent_command_injection(
    agent_type: Option<&str>,
    key_seq: Option<&str>,
) -> bool {
    agent_type.is_some_and(crate::agent::prompt_prefill_only) && key_seq == Some("\r")
}

/// Extract action from args, returning a guidance error if missing
pub(crate) fn require_action<'a>(
    args: &'a serde_json::Value,
    tool: &str,
    available: &str,
) -> Result<&'a str, serde_json::Value> {
    args["action"]
        .as_str()
        .ok_or_else(|| serde_json::json!({"error": format!("Missing 'action'. Available actions for '{}': {}", tool, available)}))
}

/// Extract the session reference from args and resolve it to the live PTY key.
///
/// Callers hold whichever name they were given: the PTY key, the `$TUIC_SESSION`
/// a desktop tab persists, or the short repo alias the tab menu shows. All three
/// address one terminal — see [`AppState::resolve_session_ref`].
///
/// A reference that resolves to nothing is handed back unchanged rather than
/// rejected here. An exited session keeps its output buffers as a tombstone while
/// its `sessions` entry is gone, so `action=output` on a dead child must still
/// reach the handler that can answer it — and that handler owns the
/// "Session not found" wording.
fn resolve_session_id(state: &AppState, reference: &str) -> Result<String, serde_json::Value> {
    state
        .resolve_session_ref_checked(reference)
        .map_err(|error| serde_json::json!({"error": error}))
        .map(|resolved| resolved.unwrap_or_else(|| reference.to_string()))
}

fn session_address_required(action: &str) -> serde_json::Value {
    serde_json::json!({"error": format!(
        "Action '{action}' requires 'session_id' — a PTY id, a tuic_session, or an alias such as 'tu-1'. Get valid values with session action='list'"
    )})
}

/// Parse the optional PTY description field. Omitted means unchanged; null or
/// an empty/whitespace-only string clears the current description.
pub(super) fn description_update(text: Option<&str>, provided: bool) -> PtyDescriptionUpdate {
    match text.map(str::trim) {
        Some(text) => PtyDescriptionUpdate::Set((!text.is_empty()).then(|| text.to_owned())),
        None if provided => PtyDescriptionUpdate::Set(None),
        None => PtyDescriptionUpdate::Unchanged,
    }
}

fn apply_pty_description(state: &AppState, session_id: &str, description: PtyDescriptionUpdate) {
    if let PtyDescriptionUpdate::Set(description) = description {
        state.set_pty_description(session_id, description);
    }
}

/// Default `wait` timeout when the caller omits `timeout_ms`.
pub(super) const WAIT_DEFAULT_MS: u64 = 60_000;
/// Advertised cap on a single server-side wait — the number in the tool schema.
pub(super) const WAIT_MAX_MS: u64 = 300_000;
/// Headroom between the advertised cap and the wait we actually run.
///
/// A client aborts its own `tools/call` on a deadline of its own, and at least
/// one shipping client (Codex) uses exactly 300s — the same round number as our
/// cap. A wait that runs the full `WAIT_MAX_MS` therefore answers right on that
/// deadline and loses the race every time, turning the advertised maximum into a
/// guaranteed error instead of `{timed_out:true}`. The bridge already reserves
/// the same margin on its own response deadline. Kept client-agnostic on
/// purpose: a per-client table would have to be maintained against every client
/// release, and a wait that ends 5s early is indistinguishable to the caller.
const WAIT_CLIENT_DEADLINE_MARGIN_MS: u64 = 5_000;
/// The wait actually run for a caller asking for the cap or more.
pub(super) const WAIT_EFFECTIVE_MAX_MS: u64 = WAIT_MAX_MS - WAIT_CLIENT_DEADLINE_MARGIN_MS;

/// Resolve the effective wait timeout: default when absent/zero, capped so the
/// reply beats the caller's own tool-call deadline.
pub(super) fn clamp_wait_timeout(requested: Option<u64>) -> u64 {
    match requested {
        Some(ms) if ms > 0 => ms.min(WAIT_EFFECTIVE_MAX_MS),
        _ => WAIT_DEFAULT_MS,
    }
}

/// Whether a session's blocking-wait condition is currently satisfied.
/// `until` is "idle" (shell idle) or "exited" (process gone / exit code recorded).
pub(super) fn session_wait_met(state: &AppState, session_id: &str, until: &str) -> bool {
    match until {
        // `exit_codes` is recorded by `mark_session_exited` and kept for the
        // tombstone TTL. Using only this signal avoids a false "exited" for a
        // never-created (typo'd) session id, which would otherwise return met
        // immediately because it isn't in `sessions`.
        "exited" => state.session_maps.exit_codes.contains_key(session_id),
        // Default and "idle": shell state reached IDLE.
        _ => state
            .session_maps
            .shell_states
            .get(session_id)
            .map(|a| a.load(std::sync::atomic::Ordering::Relaxed) == crate::pty::SHELL_IDLE)
            .unwrap_or(false),
    }
}

fn session_wait_response(
    state: &AppState,
    session_id: &str,
    until: &str,
    met: bool,
) -> serde_json::Value {
    if !met {
        return serde_json::json!({
            "met": false,
            "timed_out": true,
            "until": until,
        });
    }
    let shell_state = state
        .session_maps
        .shell_states
        .get(session_id)
        .and_then(|value| {
            crate::pty::shell_state_wire(value.load(std::sync::atomic::Ordering::Relaxed))
        });
    let mut response = serde_json::json!({
        "met": true,
        "timed_out": false,
        "until": until,
    });
    let object = response
        .as_object_mut()
        .expect("session wait response is an object");
    insert_optional_value(
        object,
        "shell_state",
        shell_state.map(|value| serde_json::Value::String(value.to_string())),
    );
    insert_optional_value(
        object,
        "exit_code",
        state
            .session_maps
            .exit_codes
            .get(session_id)
            .map(|entry| serde_json::Value::from(*entry.value())),
    );
    insert_optional_value(
        object,
        "exit_reason",
        state
            .session_maps
            .exit_reasons
            .get(session_id)
            .map(|entry| serde_json::Value::from(entry.value().clone())),
    );
    response
}

/// Suspend through the durable Rust owner, including when no UI is attached.
pub(super) async fn handle_session_suspend(
    state: &Arc<AppState>,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    let reference = match parse_session_action(args) {
        Ok(SessionAction::Suspend { session_id }) => session_id,
        Ok(_) => return serde_json::json!({"error":"Expected session action 'suspend'"}),
        Err(error) => return error,
    };
    let resolved = match resolve_session_id(state, &reference) {
        Ok(id) => id,
        Err(e) => return e,
    };
    let session_id = resolved.as_str();
    // Self-suspend guard: mirror close — an agent must not end its own session.
    if let Some(sid) = mcp_session_id
        && let Some(own_pty) = state.mcp.to_session.get(sid)
        && own_pty.value() == session_id
    {
        return serde_json::json!({"error": "Cannot suspend own session."});
    }
    // An exited session keeps its `session_states` entry (and the agent state it died in)
    // until SessionClosed, so that entry alone would let the busy rule pass for a dead PTY.
    if state.session_maps.exit_codes.contains_key(session_id) {
        return serde_json::json!({"error": "Cannot suspend: session has exited"});
    }
    let Some(ss) = state.session_state_with_shell(session_id) else {
        return serde_json::json!({"error": "Session not found"});
    };
    if let Some(reason) = suspend_refusal(&ss) {
        return serde_json::json!({"error": format!("Cannot suspend: {reason}")});
    }
    let state = state.clone();
    let session_id = session_id.to_owned();
    match tokio::task::spawn_blocking(move || {
        crate::suspended_sessions::suspend(&state, &session_id, &serde_json::Value::Null)
    })
    .await
    {
        Ok(Ok(_)) => serde_json::json!({"ok": true}),
        Ok(Err(reason)) => serde_json::json!({"error": format!("Cannot suspend: {reason}")}),
        Err(error) => serde_json::json!({"error": format!("Cannot suspend: {error}")}),
    }
}

/// Block (event-driven, not polling) until `predicate` returns true or
/// `timeout_ms` elapses. Extracted from `handle_session_wait`'s own
/// subscribe/check/re-check/timeout-boundary sequence so a second caller (the
/// pane-materialize shell-readiness gate, `tmux_routes.rs`) gets the exact same
/// no-lost-wake guarantee without duplicating the loop: a transition landing
/// between the fast-path check and the subscription is still visible by
/// re-reading state right after subscribing, and one landing exactly at the
/// timeout boundary is caught by the final re-check rather than reported as a
/// spurious miss.
///
/// Does not check whether `session_id` is a real session — callers that need
/// that guard (to avoid `subscribe_pty_events` minting a channel for a
/// made-up id) do it themselves before calling this, the way
/// `handle_session_wait` still does.
async fn wait_for_session_predicate<F>(
    state: &Arc<AppState>,
    session_id: &str,
    timeout_ms: u64,
    mut predicate: F,
) -> bool
where
    F: FnMut(&AppState) -> bool,
{
    if predicate(state) {
        return true;
    }
    let mut events = state.subscribe_pty_events(session_id);
    if predicate(state) {
        return true;
    }
    let woke = tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), async {
        loop {
            match events.recv().await {
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    if predicate(state) {
                        return true;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return false,
            }
        }
    })
    .await
    .unwrap_or(false);
    woke || predicate(state)
}

/// Shared bound for every shell-readiness gate built on [`wait_for_shell_idle`]
/// — one constant, not a fresh magic number per call site (a code review
/// predicted exactly this: "a future second readiness-gate call site would
/// likely duplicate yet another ad hoc constant instead of reusing one"). Any
/// new gate call site must reuse it. Long enough for a normal `zsh -l`/`bash -l` startup (including
/// Oh My Zsh/Powerlevel10k, which motivated this gate) under real spawn-burst
/// contention, short enough that a shell with no detectable prompt signal
/// doesn't stall the caller for long.
pub(crate) const SHELL_READINESS_TIMEOUT_MS: u64 = 5_000;

/// Block until `session_id`'s shell reaches `SHELL_IDLE`, or `timeout_ms`
/// elapses — the same event-driven mechanism `session action=wait until=idle`
/// uses, shared via `wait_for_session_predicate`. Used by that handler and by
/// the pane-materialize shell-readiness gate (`tmux_routes.rs::materialize`,
/// the one server-side path that spawns a shell and has its caller write a
/// launch command into it right away) so a freshly spawned session's first
/// injected keystrokes never arrive before the shell has actually reached a
/// prompt. See
/// `plans/p10k-wizard-hijack-agent-pane-spawn-race.md` for the race this closes.
///
/// Fail-open by design: returns `false` on timeout rather than erroring. Every
/// caller must decide for itself what "gave up waiting" means in its own
/// context — `handle_session_wait` reports `timed_out: true`, while
/// `materialize` proceeds anyway rather than hanging forever.
// No production caller since the gates moved to `wait_for_shell_prompt`; the primitive stays
// because the gates' docs and tests are phrased in terms of it.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn wait_for_shell_idle(
    state: &Arc<AppState>,
    session_id: &str,
    timeout_ms: u64,
) -> bool {
    wait_for_session_predicate(state, session_id, timeout_ms, |s| {
        session_wait_met(s, session_id, "idle")
    })
    .await
}

/// Bounds for the user-configurable marker wait
/// (`AppConfig::shell_prompt_marker_timeout_ms`, default 15 s).
///
/// The default is longer than [`SHELL_READINESS_TIMEOUT_MS`] on purpose: the
/// silence fallback that satisfies the plain idle gate fires after 500 ms
/// without output, which a slow `.envrc` (direnv + `op inject`/keychain lookups,
/// several seconds with a 1Password confirmation) easily produces before the
/// first prompt exists. A caller of the strict gate must keep its own
/// client-side timeout strictly above [`MAX_PROMPT_MARKER_TIMEOUT_MS`] (see
/// `tuic-cli`'s `materialize_pane`).
pub(crate) const MIN_PROMPT_MARKER_TIMEOUT_MS: u64 = 1_000;
pub(crate) const MAX_PROMPT_MARKER_TIMEOUT_MS: u64 = 60_000;

/// How a readiness gate must treat a freshly spawned `shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PromptGate {
    /// Also require an OSC 133 marker, not just `SHELL_IDLE`.
    pub(crate) require_marker: bool,
    pub(crate) timeout_ms: u64,
}

/// Pure decision behind every prompt gate. `configured_marker_ms` is the raw
/// `shell_prompt_marker_timeout_ms` setting: `0` disables the marker
/// requirement (plain idle gate bounded by `plain_timeout_ms`, the pre-2026-11-11
/// behaviour, for users whose shell integration is broken); anything else is
/// clamped to [`MIN_PROMPT_MARKER_TIMEOUT_MS`]..=[`MAX_PROMPT_MARKER_TIMEOUT_MS`].
/// Shells that do not guarantee markers always get the plain gate.
pub(crate) fn prompt_gate_for_shell(
    shell: &str,
    plain_timeout_ms: u64,
    configured_marker_ms: u64,
) -> PromptGate {
    if !shell_emits_prompt_marker(shell) || configured_marker_ms == 0 {
        return PromptGate {
            require_marker: false,
            timeout_ms: plain_timeout_ms,
        };
    }
    PromptGate {
        require_marker: true,
        timeout_ms: configured_marker_ms
            .clamp(MIN_PROMPT_MARKER_TIMEOUT_MS, MAX_PROMPT_MARKER_TIMEOUT_MS),
    }
}

/// [`prompt_gate_for_shell`] with the live setting.
pub(crate) fn configured_prompt_gate(shell: &str, plain_timeout_ms: u64) -> PromptGate {
    prompt_gate_for_shell(
        shell,
        plain_timeout_ms,
        crate::config::resolve_shell_prompt_marker_timeout_ms(),
    )
}

/// Whether TUIC's injected shell integration is guaranteed to emit OSC 133
/// prompt markers for `shell`. Only zsh qualifies: TUIC owns its `ZDOTDIR`
/// bootstrap, so the markers are always present. bash/fish only get an env var
/// pointing at a script the user must source themselves, so waiting for a
/// marker there could stall for the whole bound with nothing coming.
pub(crate) fn shell_emits_prompt_marker(shell: &str) -> bool {
    let shell = shell.trim();
    let exe = match shell.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(""),
        None => shell.split_whitespace().next().unwrap_or(""),
    };
    exe.rsplit(['/', '\\']).next() == Some("zsh")
}

/// Block until `session_id`'s shell is at a real prompt: `SHELL_IDLE` and, when
/// `require_marker` is set, at least one OSC 133 marker has been seen.
///
/// `SHELL_IDLE` alone is not proof of a prompt. A plain shell flips to idle
/// after 500 ms without output, and a shell that is still running its startup
/// (direnv evaluating a slow `.envrc` in precmd, before zle exists) is silent
/// for exactly that long. Input written then lands in the tty's canonical-mode
/// line buffer, which holds at most 1024 bytes: a longer line (the swarm launch
/// command carries four copies of a sandbox proxy URL) is truncated, its
/// newline dropped, and the pane is left with half a command at the prompt.
/// The integration's marker is printed by the precmd chain, so seeing one means
/// startup output has finished.
///
/// Fail-open like [`wait_for_shell_idle`]: `false` on timeout.
pub(crate) async fn wait_for_shell_prompt(
    state: &Arc<AppState>,
    session_id: &str,
    timeout_ms: u64,
    require_marker: bool,
) -> bool {
    wait_for_session_predicate(state, session_id, timeout_ms, |s| {
        session_wait_met(s, session_id, "idle")
            && (!require_marker
                || s.session_maps
                    .has_osc133_integration
                    .contains_key(session_id))
    })
    .await
}

/// Shell-readiness gate for a freshly created PLAIN SHELL session, run by every
/// create path whose caller is expected to type into the new shell right away:
/// MCP `session action=create`, MCP `repo action=worktree_create
/// spawn_session=true` (`create_session_in_dir`), HTTP `POST /sessions` and
/// `POST /sessions/worktree`. Without it the caller's very first write races
/// `.zshrc`/Oh My Zsh/Powerlevel10k startup exactly like the tmux shim did before
/// `tmux_routes::materialize` got its gate (plans/p10k-wizard-hijack-agent-pane-spawn-race.md).
///
/// Agent spawns (`POST /sessions/agent`, MCP `agent action=spawn`, desktop
/// `spawn_agent`) are deliberately NOT gated: they exec the agent binary
/// directly, so there is no interactive shell startup to wait out.
///
/// Bounded and fail-open: returns `false` after `timeout_ms` with a log line,
/// and the caller returns the session id anyway — nothing hangs.
///
/// Skips (returns `false` immediately, no wait) when the session can never
/// produce a readiness signal: it is not a live session, or it has no shell
/// state atom (no reader thread). A shell WITHOUT OSC 133 integration (bash/fish
/// that never sourced `$TUIC_SHELL_INTEGRATION`, `sh`, any other shell) is NOT
/// skipped: the silence-timer fallback moves it to `SHELL_IDLE` ~500 ms after
/// its startup output goes quiet, so it does not wait out the timeout — see
/// `http_create_session_without_shell_integration_is_ready_well_before_the_timeout`.
/// (`ZDOTDIR` — the one setting that used to silently disable zsh's integration
/// and make every gate wait the full bound — is rejected in `custom_pty_env`.)
pub(crate) async fn gate_new_shell_session(
    state: &Arc<AppState>,
    session_id: &str,
    timeout_ms: u64,
    origin: &str,
) -> bool {
    gate_new_shell_session_with(
        state,
        session_id,
        timeout_ms,
        crate::config::resolve_shell_prompt_marker_timeout_ms(),
        origin,
    )
    .await
}

/// [`gate_new_shell_session`] with the raw `shell_prompt_marker_timeout_ms`
/// setting passed in, so tests need not touch `config.json`. A zsh session is
/// held until it has also printed an OSC 133 marker (see
/// [`wait_for_shell_prompt`]); `timeout_ms` is the bound for every other shell.
pub(crate) async fn gate_new_shell_session_with(
    state: &Arc<AppState>,
    session_id: &str,
    timeout_ms: u64,
    configured_marker_ms: u64,
    origin: &str,
) -> bool {
    if !state.session_maps.sessions.contains_key(session_id)
        || !state.session_maps.shell_states.contains_key(session_id)
    {
        return false;
    }
    // Clone out of the mutex before awaiting: never hold a session lock across a wait.
    let shell = state
        .session_maps
        .sessions
        .get(session_id)
        .map(|entry| entry.lock().shell.clone())
        .unwrap_or_default();
    let gate = prompt_gate_for_shell(&shell, timeout_ms, configured_marker_ms);
    if wait_for_shell_prompt(state, session_id, gate.timeout_ms, gate.require_marker).await {
        return true;
    }
    tracing::warn!(
        session_id,
        origin,
        timeout_ms = gate.timeout_ms,
        require_marker = gate.require_marker,
        "new shell session never reached a ready prompt within the readiness bound — \
         returning the session anyway (fail-open)"
    );
    false
}

/// Run [`gate_new_shell_session`] for a `session action=create` result that
/// carries a `session_id` (an error result has nothing to gate).
pub(super) async fn gate_created_session_response(
    state: &Arc<AppState>,
    result: &serde_json::Value,
    origin: &str,
) {
    if let Some(session_id) = result.get("session_id").and_then(|v| v.as_str()) {
        gate_new_shell_session(state, session_id, SHELL_READINESS_TIMEOUT_MS, origin).await;
    }
}

/// Whether `agent action=spawn` should withhold the prompt from launch argv
/// and deliver it later via the mailbox once this session's MCP identity has
/// bound, instead of embedding it directly in the launch command. See
/// [`wait_for_mcp_identity_bound`]'s doc comment for why. Scoped to Claude,
/// interactive-only spawns: print-mode is one-shot with no later delivery
/// opportunity, and every other agent type's MCP-tool-availability
/// characteristics haven't been verified.
///
/// This flag alone does nothing — it must be threaded into `finalize_spawn_args`
/// (via `McpSpawnArgs::defer_for_mcp_bind`) at EVERY call site that can produce
/// a claude default-template argv, not just the one reached when a caller
/// explicitly passes `binary_path`. A first version of this fix only wired it
/// into that one manual branch and missed the far more common
/// `agent_type: "claude"` + no `binary_path` + no run config path (which
/// resolves `Some(ResolvedRunConfig { args: None, .. })` and takes the
/// `default_prompt_args` template branch instead) — a code review caught that
/// the fix was effectively dead for its own motivating scenario. If you add a
/// FOURTH way to reach the default-template argv shape, check it against this
/// flag too.
///
/// Shared (via [`spawn_deferred_prompt_delivery`]) by all three spawn paths that can
/// produce a claude default-template argv with an embedded prompt: this MCP tool's
/// `"spawn"` action, `agent_routes::spawn_agent_session` (`POST /sessions/agent`), and the
/// desktop `agent::spawn_agent` Tauri command.
///
/// No other spawn path embeds a structured prompt in an interactive Claude argv on this
/// codebase (there is no in-process agent loop or `spawn_session_for_agent`), so these
/// three are the complete set.
pub(crate) fn should_defer_prompt_for_mcp_bind(agent_type: Option<&str>, print_mode: bool) -> bool {
    agent_type == Some("claude") && !print_mode
}

/// Bound for [`wait_for_mcp_identity_bound`] — how long `agent action=spawn`
/// waits for a freshly launched Claude session's own MCP client to complete
/// its `initialize` handshake before delivering the deferred initial prompt
/// anyway. Same 5s default as [`SHELL_READINESS_TIMEOUT_MS`], kept as its own
/// named constant since the two gates wait on unrelated signals (shell prompt
/// readiness vs. this process's own MCP connection) and may need to be tuned
/// independently once real handshake latency is measured.
pub(crate) const MCP_IDENTITY_BIND_TIMEOUT_MS: u64 = 5_000;

/// Block until `tuic_session`'s MCP identity has bound a real MCP protocol
/// session (`PeerAgent.mcp_session_id` non-empty), or `timeout_ms` elapses.
///
/// `agent action=spawn` pre-inserts a `PeerAgent` row for every managed child
/// at spawn time, before the child's own process has even started — with
/// `mcp_session_id: String::new()` — specifically so the peer is addressable
/// immediately (`list_peers`, `send`) independent of whether its own MCP
/// bridge ever connects. That means `state.peer_agents.contains_key(...)` is
/// true from the very first instant and is USELESS as a "has this session's
/// own MCP handshake completed" signal — the real signal is whether
/// `mcp_session_id` has been overwritten by [`apply_initialize_identity`]'s
/// real bind, which only happens once the child's own `claude` process
/// performs its `initialize` request against this server.
///
/// Deliberately a short poll, not event-driven like [`wait_for_shell_idle`]:
/// `apply_initialize_identity`/`bind_peer_identity_locked` are pure map
/// writes with no event-bus notification on a fresh bind, so there is
/// nothing to subscribe to. A 50ms poll against a `DashMap` lookup is cheap.
///
/// Fail-open by design, matching `wait_for_shell_idle`: returns `false` on
/// timeout rather than erroring. The caller (`agent action=spawn`'s deferred
/// prompt delivery) proceeds and delivers the prompt anyway on a timeout —
/// best-effort, never blocks the child forever.
pub(crate) async fn wait_for_mcp_identity_bound(
    state: &Arc<AppState>,
    tuic_session: &str,
    timeout_ms: u64,
) -> bool {
    let is_bound = |s: &Arc<AppState>| {
        s.peer_agents
            .get(tuic_session)
            .is_some_and(|peer| !peer.mcp_session_id.is_empty())
    };
    if is_bound(state) {
        return true;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        if is_bound(state) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
    }
}

/// Deliver a prompt withheld from launch argv by [`should_defer_prompt_for_mcp_bind`]:
/// wait (bounded, fail-open — see [`wait_for_mcp_identity_bound`]) for `tuic_session`'s
/// own MCP identity to bind, then deliver via the same two primitives the general
/// (non-orchestrator) branch of `agent action=send` uses for any managed recipient with
/// no live wait/channel already open — `push_agent_inbox`, then
/// `pty::deliver_notice_to_managed_pty(..., PEER_MAIL_WAKE)` to type the "[TUIC] message
/// available" notice into the terminal, then `pty::settle_terminal_delivery` to record the
/// outcome — so a fast-answering child never gets to look at an incomplete tool list for
/// its very first turn. The `send` handler's optional live-SSE-channel fast path and
/// Waiter/orchestrator-registration branches are not reachable here (nobody has registered
/// a wait or a channel for a session that has not even started yet), so this is
/// behaviorally the same path `send` would take for this exact recipient at this exact
/// moment — INCLUDING its `PEER_IDENTITY_BIND_LOCK` existence check immediately before
/// delivery (below), so a session killed/retired during the up-to-5s wait never gets a
/// message filed under an identity that no longer exists, exactly like `send`'s own "never
/// file under an identity removed a moment later" guarantee.
///
/// Detached via `tokio::spawn` internally rather than awaited — the caller (any spawn path)
/// must keep returning immediately, unaffected by this wait.
///
/// Three hardening steps (fixup batch B2.2, after wip's documented 500+ s hang):
/// - the forced first write waits for `DEFERRED_PROMPT_QUIET_MS` of PTY silence
///   (bounded by `DEFERRED_PROMPT_QUIET_MAX_MS`, fail-open), so the wake notice does not
///   land while the TUI is still painting;
/// - a watchdog: if `DEFERRED_PROMPT_WATCHDOG_MS` after the notice the session's
///   `turn_epoch` has not advanced and the prompt is still UNREAD in the inbox, it is
///   claimed out of the inbox (`take_unread_agent_message`, so it can never be delivered
///   twice) and typed directly (`pty::force_type_deferred_prompt`); refused — and put back
///   in the inbox — when that could clobber a draft or answer an open dialog;
/// - every spawn path pre-registers the peer row (`register_spawned_peer`), so the filing
///   step below can only miss when the session is really gone.
///
/// `pty_session` is the PTY key (writes); `peer_identity` is the child's `$TUIC_SESSION`
/// (peer row, bind wait, inbox) — equal on the MCP and HTTP paths, different on a desktop
/// spawn that restores a persisted identity. The task keeps no per-session state: it ends
/// when the session closes or the watchdog has run.
///
/// `from_tuic_session`: the caller-agent's own identity to attribute the delivered message
/// to, or `None` when there is no caller identity (an HTTP/desktop-IPC-originated spawn has
/// no agent-to-agent caller). `None` becomes an empty-string sentinel on the delivered
/// `AgentMessage`, never `tuic_session` itself — falling back to the recipient's own id
/// would make the message claim to be from itself (this file's own
/// `enqueue_state_change_to_parent` guards against the identical self-referential shape).
///
/// Shared by every spawn path that can defer a Claude prompt this way: the MCP
/// `agent action=spawn` tool (`handle_agent_with_parent_cwd`), `POST /sessions/agent`
/// (`agent_routes::spawn_agent_session`), and the desktop `spawn_agent` Tauri command
/// (`agent::spawn_agent`). Originally implemented inline only in the first of those; kept as
/// exactly one function once the other two needed the identical sequence, rather than
/// widening the visibility of `PEER_IDENTITY_BIND_LOCK`/`push_agent_inbox`/
/// `deliver_notice_to_managed_pty`/`settle_terminal_delivery` piecemeal into other files.
pub(crate) fn spawn_deferred_prompt_delivery(
    state: Arc<AppState>,
    pty_session: String,
    peer_identity: String,
    from_tuic_session: Option<String>,
    prompt: String,
) {
    spawn_deferred_prompt_delivery_with(
        state,
        pty_session,
        peer_identity,
        from_tuic_session,
        prompt,
        DeferredPromptTimings::DEFAULT,
    );
}

/// The bounds [`spawn_deferred_prompt_delivery`] runs with. A parameter (not
/// baked into the body) so a test can drive every branch without waiting out the
/// real 5 s/20 s bounds.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeferredPromptTimings {
    /// [`wait_for_mcp_identity_bound`]'s bound.
    pub(crate) bind_timeout_ms: u64,
    /// How long the PTY must have been silent before the forced first write.
    pub(crate) quiet_ms: u64,
    /// Give up waiting for that silence after this long (fail-open).
    pub(crate) quiet_max_ms: u64,
    /// After the wake notice, how long to wait for the agent to read its inbox
    /// before typing the prompt itself.
    pub(crate) watchdog_ms: u64,
}

impl DeferredPromptTimings {
    pub(crate) const DEFAULT: Self = Self {
        bind_timeout_ms: MCP_IDENTITY_BIND_TIMEOUT_MS,
        quiet_ms: DEFERRED_PROMPT_QUIET_MS,
        quiet_max_ms: DEFERRED_PROMPT_QUIET_MAX_MS,
        watchdog_ms: DEFERRED_PROMPT_WATCHDOG_MS,
    };
}

/// PTY silence required before the deferred prompt's forced first write, so the
/// wake notice is not typed into a TUI still painting its startup screen.
pub(crate) const DEFERRED_PROMPT_QUIET_MS: u64 = 500;
/// Upper bound on waiting for that silence (a chatty startup must not stall
/// delivery forever).
pub(crate) const DEFERRED_PROMPT_QUIET_MAX_MS: u64 = 5_000;
/// How long after the wake notice the agent has to read its inbox before the
/// watchdog types the prompt directly.
pub(crate) const DEFERRED_PROMPT_WATCHDOG_MS: u64 = 20_000;

/// Wait until `session_id` has produced no PTY output for `quiet_ms`, bounded by
/// `max_ms`. Returns `false` when the bound ran out or the session went away.
pub(super) async fn wait_for_pty_quiet(
    state: &Arc<AppState>,
    session_id: &str,
    quiet_ms: u64,
    max_ms: u64,
) -> bool {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(max_ms);
    loop {
        let Some(last_output_ms) = state
            .session_maps
            .last_output_ms
            .get(session_id)
            .map(|at| at.load(std::sync::atomic::Ordering::Acquire))
        else {
            return false;
        };
        if now_unix_ms().saturating_sub(last_output_ms) >= quiet_ms {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(quiet_ms.clamp(10, 50))).await;
    }
}

fn session_turn_epoch(state: &AppState, session_id: &str) -> Option<u64> {
    state
        .session_maps
        .session_states
        .get(session_id)
        .map(|session| session.turn_epoch)
}

pub(crate) fn spawn_deferred_prompt_delivery_with(
    state: Arc<AppState>,
    pty_session: String,
    peer_identity: String,
    from_tuic_session: Option<String>,
    prompt: String,
    timings: DeferredPromptTimings,
) -> tokio::task::JoinHandle<()> {
    let gate_from = from_tuic_session.unwrap_or_default();
    tokio::spawn(async move {
        wait_for_mcp_identity_bound(&state, &peer_identity, timings.bind_timeout_ms).await;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let msg = crate::state::AgentMessage {
            id: uuid::Uuid::new_v4().to_string(),
            from_tuic_session: gate_from,
            from_name: "tuic".to_string(),
            content: prompt.clone(),
            timestamp: now_ms,
            delivered_via_channel: false,
            report: None,
        };
        let msg_id = msg.id.clone();
        let filed = {
            let _bind_guard = PEER_IDENTITY_BIND_LOCK.lock();
            if state.peer_agents.contains_key(&peer_identity) {
                state.push_agent_inbox(&peer_identity, msg);
                true
            } else {
                false
            }
        };
        if !filed {
            // The session was killed/retired during the wait — nothing to deliver
            // into and nothing to wake. Every spawn path pre-registers the peer row
            // (`register_spawned_peer`), so a missing row really means "gone", not
            // "this spawn path never registered it" (which used to silently LOSE the
            // prompt on `POST /sessions/agent` and desktop `spawn_agent`).
            return;
        }
        // Let the TUI finish painting before the forced first write lands.
        if !wait_for_pty_quiet(&state, &pty_session, timings.quiet_ms, timings.quiet_max_ms).await
            && !state.session_maps.sessions.contains_key(&pty_session)
        {
            return;
        }
        // Claim terminal delivery first, like `agent action=send`: a wake for mail
        // that is not `TerminalPending` is judged obsolete by
        // `mail_wake_is_obsolete` and silently dropped, which left this prompt to
        // the watchdog alone. An active waiter owns delivery instead (no wake).
        if state.assign_agent_delivery(&peer_identity, &msg_id, true)
            == crate::state::AgentDeliveryAssignment::Terminal
        {
            let outcome = crate::pty::deliver_notice_to_managed_pty(
                &state,
                &pty_session,
                crate::pty::PEER_MAIL_WAKE,
            );
            crate::pty::settle_terminal_delivery(&state, &peer_identity, &msg_id, outcome);
        }

        // Watchdog. The wake notice only points at the inbox; if it landed before
        // the TUI was ready (or in a dialog) nothing ever reads the prompt — the
        // documented 500+ s hang. Snapshot the epoch AFTER the notice (its own
        // forced write counts as a submission), then give the agent `watchdog_ms`
        // to read the inbox. A new submitted turn (the user typed, or a queued
        // notice flushed) means someone is driving the session: stand down.
        let epoch_after_notice = session_turn_epoch(&state, &pty_session);
        tokio::time::sleep(std::time::Duration::from_millis(timings.watchdog_ms)).await;
        if !state.session_maps.sessions.contains_key(&pty_session)
            || session_turn_epoch(&state, &pty_session) != epoch_after_notice
        {
            return;
        }
        let Some(message) = state.take_unread_agent_message(&peer_identity, &msg_id) else {
            return; // read (or gone): the normal path worked
        };
        // Drop a still-queued wake notice: the prompt is about to be typed itself.
        if let Some(mut queue) = state.pending_injections.get_mut(&pty_session) {
            queue.retain(|entry| entry.text() != crate::pty::PEER_MAIL_WAKE);
        }
        match crate::pty::force_type_deferred_prompt(&state, &pty_session, &message.content) {
            crate::pty::ForcedPromptOutcome::Typed => {
                tracing::warn!(
                    session_id = %pty_session,
                    "deferred initial prompt was still unread {}ms after its wake notice — typed it directly",
                    timings.watchdog_ms
                );
            }
            other => {
                tracing::warn!(
                    session_id = %pty_session,
                    outcome = ?other,
                    "deferred-prompt watchdog could not type the prompt; it stays in the inbox"
                );
                state.store_agent_inbox(&peer_identity, message);
            }
        }
    })
}

/// Register a freshly spawned managed agent as a peer immediately, before its
/// own MCP bridge connects — so it is addressable at once, and so the deferred
/// prompt (`spawn_deferred_prompt_delivery`) always has a row to file under even
/// when the child's own MCP `initialize` never arrives within the bind bound.
/// `apply_initialize_identity` later fills `mcp_session_id` on the same row.
/// The row is retired with the PTY (`remove_live_session_state` /
/// `retire_peer_identity`), so it cannot outlive the session.
pub(crate) fn register_spawned_peer(
    state: &AppState,
    peer_identity: &str,
    name: String,
    project: Option<String>,
) {
    let _bind_guard = PEER_IDENTITY_BIND_LOCK.lock();
    // Overwrite, like the MCP spawn path always did: a row left by an earlier PTY
    // under a reused identity (desktop resume) must not carry its stale
    // `mcp_session_id` into this spawn's bind wait.
    state.peer_agents.insert(
        peer_identity.to_string(),
        crate::state::PeerAgent {
            tuic_session: peer_identity.to_string(),
            mcp_session_id: String::new(), // filled when the child connects via MCP
            name,
            project,
            registered_at: now_unix_ms(),
        },
    );
    state
        .agent_inbox
        .entry(peer_identity.to_string())
        .or_default();
}

/// `session action=wait` — block (server-side) until the session is idle or has
/// exited, or the timeout elapses. Replaces an LLM polling loop (each poll is a
/// full model turn) with one cheap blocking call.
pub(super) async fn handle_session_wait(
    state: &Arc<AppState>,
    args: &serde_json::Value,
) -> serde_json::Value {
    let (reference, until, timeout_ms) = match parse_session_action(args) {
        Ok(SessionAction::Wait {
            session_id,
            until,
            timeout_ms,
        }) => (session_id, until, timeout_ms),
        Ok(_) => return serde_json::json!({"error":"Expected session action 'wait'"}),
        Err(error) => return error,
    };
    let session_id = match resolve_session_id(state, &reference) {
        Ok(id) => id,
        Err(e) => return e,
    };
    let until = until.as_deref().unwrap_or("idle");
    if !matches!(until, "idle" | "exited") {
        return serde_json::json!({"error": "wait 'until' must be 'idle' or 'exited'"});
    }
    let timeout_ms = clamp_wait_timeout(timeout_ms);
    // Answer an already-satisfied wait first, before the liveness guard below.
    // `mark_session_exited` records the exit code and THEN drops the `sessions`
    // entry, so a just-reaped child satisfies `until=exited` from its tombstone
    // while failing that guard — checking liveness first turned the one outcome
    // `until=exited` exists to report into `Unknown session`. This path
    // subscribes to nothing, so it cannot leak a channel either.
    if session_wait_met(state, &session_id, until) {
        return session_wait_response(state, &session_id, until, true);
    }
    // Reject an unknown session BEFORE subscribing. `subscribe_pty_events` uses
    // the DashMap entry API, so it CREATES a 256-slot broadcast channel for
    // whatever id it is handed. Session teardown reaps that entry — but only for
    // ids that were ever real sessions, so a caller passing made-up ids grew
    // `pty_event_channels` with entries nothing will ever remove. It also spared
    // the caller a pointless full-timeout block on a session that cannot exist.
    if !state.session_maps.sessions.contains_key(&session_id) {
        return serde_json::json!({
            "error": format!("Unknown session \"{session_id}\"")
        });
    }
    let met = wait_for_session_predicate(state, &session_id, timeout_ms, |s| {
        session_wait_met(s, &session_id, until)
    })
    .await;
    session_wait_response(state, &session_id, until, met)
}

/// Upper bound of `input` with `wait_ms`.
pub(super) const INPUT_READ_MAX_MS: u64 = 30_000;
/// Output silence that counts as "the command finished printing".
const INPUT_READ_QUIET_MS: u64 = 400;
const INPUT_READ_CHECK_MS: u64 = 50;
/// Bytes of new output `input` with `wait_ms` returns at most.
const INPUT_READ_MAX_BYTES: u64 = 64 * 1024;
const INPUT_READ_ROWS: u16 = 50;
const INPUT_READ_COLS: u16 = 200;

/// `input` with `wait_ms`: type into a shell, wait until it stops printing, and
/// return what it printed. Fuses the observed `input` → `wait` → `output` loop.
/// Quiet output, not shell state, decides: right after the write the shell still
/// reads idle, and a shell without integration never reports busy at all.
pub(super) async fn handle_session_input_and_read(
    state: &Arc<AppState>,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    let action = match parse_session_action(args) {
        Ok(action @ SessionAction::Input { .. }) => action,
        Ok(_) => return serde_json::json!({"error":"Expected session action 'input'"}),
        Err(error) => return error,
    };
    let SessionAction::Input {
        session_id: reference,
        wait_ms,
        ..
    } = &action
    else {
        unreachable!()
    };
    let session_id = match resolve_session_id(state, reference) {
        Ok(id) => id,
        Err(error) => return error,
    };
    let is_agent = state
        .session_maps
        .session_states
        .get(&session_id)
        .is_some_and(|session| session.agent_type.is_some());
    if is_agent {
        return serde_json::json!({
            "error": "wait_ms reads a shell's output; an agent composer takes action=submit",
            "code": "invalid_arguments", "effect": "not_started", "retryable": false
        });
    }
    let wait_ms = wait_ms
        .unwrap_or(INPUT_READ_MAX_MS)
        .clamp(1, INPUT_READ_MAX_MS);
    // Everything the terminal prints after this offset answers the command.
    let start = submission_output_offset(state, &session_id).unwrap_or(0);
    let wire = args.clone();
    let written = {
        let state = state.clone();
        let sid = mcp_session_id.map(str::to_owned);
        crate::pty::run_bounded_pty_input(move || {
            Ok(handle_session_unpaged(
                &state,
                &action,
                &wire,
                sid.as_deref(),
            ))
        })
        .await
        .unwrap_or_else(|error| serde_json::json!({"error": error}))
    };
    if written.get("error").is_some() {
        return written;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
    let quiet = std::time::Duration::from_millis(INPUT_READ_QUIET_MS);
    let mut last = submission_output_offset(state, &session_id);
    let mut last_change = std::time::Instant::now();
    let mut settled = false;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(INPUT_READ_CHECK_MS)).await;
        let now = submission_output_offset(state, &session_id);
        if now != last {
            last = now;
            last_change = std::time::Instant::now();
        } else if last_change.elapsed() >= quiet {
            settled = true;
            break;
        }
    }
    // A short command's output stays on screen and never reaches the scrollback a
    // cursor delta reads, so render the new bytes (secret masking included) in a
    // scratch terminal and return its text.
    let raw = session_output(
        state,
        &serde_json::json!({"action": "output", "session_id": session_id, "format": "raw",
            "from_byte": start, "limit": INPUT_READ_MAX_BYTES}),
    );
    let mut scratch = crate::state::VtLogBuffer::new(INPUT_READ_ROWS, INPUT_READ_COLS, 10_000);
    scratch.process(raw["data"].as_str().unwrap_or_default().as_bytes());
    let mut lines: Vec<String> = scratch.lines().iter().map(|line| line.text()).collect();
    lines.extend(scratch.screen_rows());
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let output = lines
        .iter()
        .map(|line| line.trim_end())
        .collect::<Vec<_>>()
        .join("\n");
    serde_json::json!({
        "ok": true, "settled": settled, "output": output,
        "truncated": raw["has_more"].as_bool().unwrap_or(false),
    })
}

const SUBMIT_ACK_DEFAULT_MS: u64 = 3_000;
pub(super) const SUBMIT_ACK_MIN_MS: u64 = 250;
const SUBMIT_ACK_MAX_MS: u64 = 10_000;
const SUBMIT_ACK_CHECK_MS: u64 = 10;

struct StartedSubmission {
    pub(super) submission_id: String,
    pub(super) session_id: String,
    pub(super) turn_epoch: u64,
    acknowledgement_offset: u64,
    pub(super) timeout_ms: u64,
    pub(super) text: String,
}

enum BeginSubmission {
    Response(serde_json::Value),
    Started(StartedSubmission),
}

fn submission_turn_epoch(state: &AppState, session_id: &str) -> u64 {
    state
        .session_maps
        .session_states
        .get(session_id)
        .map(|session| session.turn_epoch)
        .unwrap_or(0)
}

fn submission_output_offset(state: &AppState, session_id: &str) -> Option<u64> {
    state
        .session_maps
        .output_buffers
        .get(session_id)
        .map(|buffer| buffer.lock().total_written)
}

fn begin_session_submit(
    state: &Arc<AppState>,
    reference: &str,
    text: &str,
    timeout_ms: Option<u64>,
    human_reply: bool,
) -> BeginSubmission {
    let session_id = match resolve_session_id(state, reference) {
        Ok(id) => id,
        Err(error) => return BeginSubmission::Response(error),
    };
    if text.is_empty() {
        return BeginSubmission::Response(
            serde_json::json!({"error":"Action 'submit' requires non-empty 'input'"}),
        );
    }
    let retained = match crate::session_wake::retained(&session_id) {
        Ok(record) => record,
        Err(error) => return BeginSubmission::Response(serde_json::json!({"error": error})),
    };
    if retained.is_some() {
        return BeginSubmission::Response(
            match crate::session_wake::ensure_live(state, &session_id).and_then(|live| {
                crate::pty::enqueue_user_command(state, &live, text, None)
                    .map(|queued| (live, queued))
            }) {
                Ok((live, queued)) => {
                    serde_json::json!({"status": "resuming", "session_id": live, "accepted": queued.accepted})
                }
                Err(error) => serde_json::json!({"status": "resume_failed", "error": error}),
            },
        );
    }
    if state.session_maps.sessions.contains_key(&session_id)
        && let Err(error) = crate::session_wake::ensure_live(state, &session_id)
    {
        return BeginSubmission::Response(serde_json::json!({"error": error}));
    }
    let submission_id = Uuid::new_v4().to_string();
    let turn_epoch = submission_turn_epoch(state, &session_id);
    if !state.session_maps.sessions.contains_key(&session_id) {
        return BeginSubmission::Response(serde_json::json!({
            "status": "rejected",
            "submission_id": submission_id,
            "submitted": false,
            "write_state": "not_started",
            "acknowledged": false,
            "retry_safe": true,
            "reason": "session_not_found",
            "detail": crate::pty::agent_submission_rejection_detail(state, &session_id, "session_not_found"),
            "turn_epoch": turn_epoch,
            "composer_state": "unknown",
        }));
    }
    if submission_output_offset(state, &session_id).is_none() {
        return BeginSubmission::Response(serde_json::json!({
            "status": "rejected",
            "submission_id": submission_id,
            "submitted": false,
            "write_state": "not_started",
            "acknowledged": false,
            "retry_safe": true,
            "reason": "observation_unavailable",
            "detail": crate::pty::agent_submission_rejection_detail(state, &session_id, "observation_unavailable"),
            "turn_epoch": turn_epoch,
            "composer_state": "unknown",
        }));
    }

    let write = if human_reply {
        crate::pty::write_human_reply_to_pty(state, &session_id, text)
    } else {
        crate::pty::write_agent_submission_to_pty(state, &session_id, text)
    };
    match write {
        crate::pty::AgentSubmissionWrite::Rejected {
            reason,
            composer_state,
            pending,
        } => {
            let mut response = serde_json::json!({
            "status": "rejected",
            "submission_id": submission_id,
            "submitted": false,
            "write_state": "not_started",
            "acknowledged": false,
            "retry_safe": true,
            "reason": reason,
            "detail": crate::pty::agent_submission_rejection_detail(state, &session_id, reason),
            "turn_epoch": submission_turn_epoch(state, &session_id),
            "composer_state": composer_state,
            // What is actually parked ahead of this submission, by id and kind.
            // Delete an entry with the queued-commands endpoint to unblock the
            // composer; a bare `queued_commands_pending` against an empty
            // Compose list left a caller retrying with nothing to act on.
            "pending": pending,
            });
            if matches!(reason, "awaiting_input" | "selection_required")
                && let Some(kind) = crate::pty::agent_submission_prompt_kind(state, &session_id)
            {
                response["prompt_kind"] = serde_json::json!(kind);
            }
            BeginSubmission::Response(response)
        }
        crate::pty::AgentSubmissionWrite::Failed(detail) => {
            state.agent_reports.input_failed(state, &session_id);
            BeginSubmission::Response(serde_json::json!({
                "status": "write_failed",
                "submission_id": submission_id,
                "submitted": false,
                "write_state": "not_started",
                "acknowledged": false,
                "retry_safe": true,
                "reason": "pty_write_failed",
                "detail": detail,
                "turn_epoch": submission_turn_epoch(state, &session_id),
                "composer_state": "empty",
            }))
        }
        crate::pty::AgentSubmissionWrite::Uncertain(detail) => {
            state.agent_reports.input_failed(state, &session_id);
            BeginSubmission::Response(serde_json::json!({
                "status": "write_uncertain",
                "submission_id": submission_id,
                "submitted": false,
                "write_state": "uncertain",
                "acknowledged": false,
                "retry_safe": false,
                "reason": "pty_write_uncertain",
                "detail": detail,
                "turn_epoch": submission_turn_epoch(state, &session_id),
                "composer_state": "unknown",
            }))
        }
        crate::pty::AgentSubmissionWrite::Complete {
            acknowledgement_offset,
        } => {
            // Reuse the same FSM path as raw MCP/HTTP input. The text and CR are
            // bookkeeping boundaries only; the framed PTY bytes were written once
            // above. This advances the authoritative turn epoch exactly once.
            crate::pty_capture::record_input(&session_id, text.as_bytes());
            crate::pty_capture::record_input(&session_id, b"\r");
            super::session::apply_input_bookkeeping(state, &session_id, text);
            super::session::apply_input_bookkeeping(state, &session_id, "\r");
            let timeout_ms = timeout_ms
                .unwrap_or(SUBMIT_ACK_DEFAULT_MS)
                .clamp(SUBMIT_ACK_MIN_MS, SUBMIT_ACK_MAX_MS);
            BeginSubmission::Started(StartedSubmission {
                submission_id,
                session_id: session_id.clone(),
                turn_epoch: submission_turn_epoch(state, &session_id),
                acknowledgement_offset,
                timeout_ms,
                text: text.to_string(),
            })
        }
    }
}

pub(super) async fn handle_session_submit(
    state: &Arc<AppState>,
    args: &serde_json::Value,
    human_reply: bool,
) -> serde_json::Value {
    let (reference, input, timeout_ms, description) = match parse_session_action(args) {
        Ok(SessionAction::Submit {
            session_id,
            input,
            timeout_ms,
            pty_description,
        }) => (
            session_id,
            input,
            timeout_ms,
            description_update(
                pty_description.as_deref(),
                args.get("pty_description").is_some(),
            ),
        ),
        Ok(_) => return serde_json::json!({"error":"Expected session action 'submit'"}),
        Err(error) => return error,
    };
    submit_session(
        state,
        reference,
        input,
        timeout_ms,
        description,
        human_reply,
    )
    .await
}

pub(super) async fn submit_session(
    state: &Arc<AppState>,
    reference: String,
    input: String,
    timeout_ms: Option<u64>,
    pty_description: PtyDescriptionUpdate,
    human_reply: bool,
) -> serde_json::Value {
    let blocking_state = Arc::clone(state);
    let begin = match tokio::task::spawn_blocking(move || {
        begin_session_submit(&blocking_state, &reference, &input, timeout_ms, human_reply)
    })
    .await
    {
        Ok(begin) => begin,
        Err(error) => {
            return serde_json::json!({
                "error": format!("tool handler failed to complete: {error}")
            });
        }
    };
    let started = match begin {
        BeginSubmission::Response(response) => return response,
        BeginSubmission::Started(started) => started,
    };
    // The coordinator answers a BLOCKED child through the terminal.
    state.blocked_children.remove(&started.session_id);
    state.reported_children.remove(&started.session_id);
    if state
        .session_maps
        .session_parent
        .contains_key(&started.session_id)
    {
        state.child_obligations.insert(
            started.session_id.clone(),
            crate::agent_health::Obligation::open(&started.submission_id),
        );
    }
    apply_pty_description(state, &started.session_id, pty_description);

    let deadline =
        tokio::time::Instant::now() + std::time::Duration::from_millis(started.timeout_ms);
    loop {
        let current_epoch = submission_turn_epoch(state, &started.session_id);
        if current_epoch != started.turn_epoch {
            return serde_json::json!({
                "status": "superseded",
                "submission_id": started.submission_id,
                "submitted": true,
                "write_state": "complete",
                "acknowledged": false,
                "retry_safe": false,
                "reason": "turn_epoch_changed",
                "turn_epoch": started.turn_epoch,
                "current_turn_epoch": current_epoch,
                "composer_state": "cleared",
            });
        }
        if let Some(output_offset) = submission_output_offset(state, &started.session_id)
            && output_offset > started.acknowledgement_offset
            // A repaint that still shows the text in the composer is not a turn.
            && !crate::pty::composer_retains_text(state, &started.session_id, &started.text)
        {
            return serde_json::json!({
                "status": "acknowledged",
                "submission_id": started.submission_id,
                "submitted": true,
                "write_state": "complete",
                "acknowledged": true,
                "retry_safe": false,
                "turn_epoch": started.turn_epoch,
                "composer_state": "cleared",
                "acknowledgement": {
                    "kind": "terminal_movement",
                    "screen_state": crate::pty::agent_submission_ack_kind(state, &started.session_id),
                    "output_offset": output_offset,
                },
            });
        }
        if !state
            .session_maps
            .sessions
            .contains_key(&started.session_id)
        {
            let mut response = serde_json::json!({
                "status": "session_ended",
                "submission_id": started.submission_id,
                "submitted": true,
                "write_state": "complete",
                "acknowledged": false,
                "retry_safe": false,
                "reason": "session_ended_before_ack",
                "turn_epoch": started.turn_epoch,
                "composer_state": "unknown",
            });
            if let Some(exit_code) = state.session_maps.exit_codes.get(&started.session_id) {
                response["exit_code"] = serde_json::json!(*exit_code.value());
            }
            return response;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return serde_json::json!({
                "status": "ack_timeout",
                "submission_id": started.submission_id,
                "submitted": true,
                "write_state": "complete",
                "acknowledged": false,
                "retry_safe": false,
                "reason": "no_terminal_movement_after_enter",
                "turn_epoch": started.turn_epoch,
                "composer_state": "cleared",
                "timeout_ms": started.timeout_ms,
                "output_offset": submission_output_offset(state, &started.session_id),
            });
        }
        tokio::time::sleep(std::time::Duration::from_millis(
            SUBMIT_ACK_CHECK_MS.min((deadline - now).as_millis().max(1) as u64),
        ))
        .await;
    }
}

/// A read is literal only when the caller asks for it AND the owner granted it
/// for this session through the desktop control (#2643-6b38). The argument
/// alone never disables pattern redaction.
fn literal_read(state: &AppState, session_id: &str, literal: Option<bool>) -> bool {
    literal == Some(true) && state.secrets.literal_reads_granted(session_id)
}

/// Literal text keeps only the registered and session-scoped secret masking.
fn mask_literal(state: &AppState, session_id: &str, text: &str) -> String {
    String::from_utf8_lossy(
        &state
            .secrets
            .mask_session_preserving_offsets(session_id, text.as_bytes()),
    )
    .into_owned()
}

/// Secrets the terminal knows whole, so that a read showing only a fragment of
/// one can still scrub it: the retained log (cached until it changes), and the
/// screen with the history rows that wrap into it.
fn terminal_secrets(buf: &mut crate::state::VtLogBuffer) -> Arc<Vec<String>> {
    let mut secrets = buf.cached_log_secrets(|buf| {
        crate::redaction::secrets_in(&crate::redaction::join_wrapped_rows(
            buf.retained_text_rows(),
        ))
    });
    let screen_secrets = buf.with_screen_rows(|rows| {
        let wraps = buf.screen_row_wraps();
        let screen_rows = rows
            .iter()
            .map(|row| std::borrow::Cow::Borrowed(row.as_str()))
            .zip(wraps.iter().copied());
        let screen = crate::redaction::join_wrapped_rows(screen_rows.clone());
        let screen_context = format!("{}{screen}", buf.screen_head_context());
        let mut screen_secrets = crate::redaction::secrets_in(&screen_context);
        // A PEM footer can still be on screen while its header/body are in history.
        // Join both only for that boundary; ordinary polling keeps the log cache.
        if screen_context.contains("-----END ") && screen_context.contains("PRIVATE KEY-----") {
            screen_secrets.extend(crate::redaction::secrets_in(
                &crate::redaction::join_wrapped_rows(buf.retained_text_rows().chain(screen_rows)),
            ));
        }
        screen_secrets
    });
    if !screen_secrets.is_empty() {
        Arc::make_mut(&mut secrets).extend(screen_secrets);
    }
    secrets
}

/// Redact the raw byte stream of a session. Patterns alone miss a token that
/// the line editor redrew across a wrap (the pieces sit between cursor moves),
/// so every secret found in the whole ring or on the terminal grid is also
/// scrubbed wherever a fragment of it survives in `window`. (#1281-10e6)
fn redact_raw_output(
    state: &Arc<AppState>,
    session_id: &str,
    bytes: &[u8],
    window: std::ops::Range<usize>,
    mut known: Vec<String>,
    paged: bool,
) -> String {
    if let Some(vt) = state.grid.vt_log_buffers.get(session_id) {
        let terminal_known = terminal_secrets(&mut vt.lock());
        known.extend(terminal_known.iter().cloned());
    }
    if !paged {
        return state.secrets.mask(&crate::redaction::redact_secrets(
            &crate::redaction::scrub_fragments(&String::from_utf8_lossy(&bytes[window]), &known),
        ));
    }
    let masked = state.secrets.mask_preserving_offsets(bytes);
    let context = String::from_utf8_lossy(&masked);
    let redacted = crate::redaction::mask_raw_context(&context, &known);
    // Lossy decoding can expand invalid source bytes. Translate source-byte
    // boundaries after registry masking, before the length-preserving redaction.
    let start = String::from_utf8_lossy(&masked[..window.start]).len();
    let end = String::from_utf8_lossy(&masked[..window.end]).len();
    redacted[start..end].to_owned()
}

/// Describe a page of retained output and the existing action that continues it.
fn add_output_page_metadata(
    response: &mut serde_json::Value,
    action: &SessionAction,
    start: u64,
    next: u64,
    total: u64,
    oldest: u64,
) {
    let SessionAction::Output {
        format,
        since_cursor,
        from_byte,
        from_line,
        session_id,
        limit,
        ..
    } = action
    else {
        unreachable!("page metadata is only produced for session output");
    };
    let raw = format.as_deref() == Some("raw");
    let position_key = if raw { "from_byte" } else { "from_line" };
    let requested = since_cursor.or(if raw { *from_byte } else { *from_line });
    let missed = requested.map_or(0, |offset| oldest.saturating_sub(offset));
    let has_more = next < total;
    let omitted_tail_history = requested.is_none() && start > oldest;
    response["start_offset"] = start.into();
    response["oldest_offset"] = oldest.into();
    response["has_more"] = has_more.into();
    response["next_cursor"] = if has_more {
        next.into()
    } else {
        serde_json::Value::Null
    };
    response["truncated"] = (has_more || omitted_tail_history || missed > 0).into();
    if missed > 0 {
        response["missed_count"] = missed.into();
    }
    if has_more || omitted_tail_history {
        let mut request = serde_json::json!({
            "action": "output", "session_id": session_id,
            "limit": limit.unwrap_or(50).max(1),
        });
        if raw {
            request["format"] = "raw".into();
        }
        request[position_key] = if has_more { next.into() } else { oldest.into() };
        response["continuation"] = format!(
            "Output truncated to a retained window. Fetch {} with session {}; do not rerun the command. Positions may expire when the buffer evicts output.",
            if has_more { "the next page" } else { "older output" }, request
        ).into();
    } else if missed > 0 {
        response["continuation"] = "Requested output was evicted; no further retained page is available. The missing output cannot be recovered from this buffer.".into();
    }
}

pub(super) fn session_output(state: &Arc<AppState>, args: &serde_json::Value) -> serde_json::Value {
    handle_session(state, args, None)
}

/// Actions whose `SessionAction` variant requires `session_id`, read from the
/// derived schema so the repair guidance follows the enum.
static ADDRESSED_SESSION_ACTIONS: std::sync::LazyLock<Vec<String>> =
    std::sync::LazyLock::new(|| {
        let schema = super::mcp_input_contract::action_schema::<SessionAction>();
        schema["oneOf"]
            .as_array()
            .expect("tagged session action enum")
            .iter()
            .filter(|variant| {
                variant["required"]
                    .as_array()
                    .is_some_and(|required| required.iter().any(|field| field == "session_id"))
            })
            .filter_map(|variant| variant["properties"]["action"]["const"].as_str())
            .map(str::to_owned)
            .collect()
    });

/// The parts of a rejected session call that select its repair guidance.
#[derive(Deserialize)]
struct RejectedSessionCall {
    action: String,
    #[serde(default)]
    session_id: Option<serde_json::Value>,
}

pub(super) fn parse_session_action(
    args: &serde_json::Value,
) -> Result<SessionAction, serde_json::Value> {
    SessionAction::deserialize(args).map_err(|error| {
        // Preserve session address guidance without relaxing the typed action schema.
        if let Ok(RejectedSessionCall { action, session_id }) =
            RejectedSessionCall::deserialize(args)
            && !matches!(session_id, Some(serde_json::Value::String(_)))
            && ADDRESSED_SESSION_ACTIONS.contains(&action)
        {
            return session_address_required(&action);
        }
        serde_json::json!({"error": error.to_string()})
    })
}

pub(crate) fn handle_session(
    state: &Arc<AppState>,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    let action = match parse_session_action(args) {
        Ok(action) => action,
        Err(error) => return error,
    };
    if let SessionAction::Output {
        session_id,
        literal,
        ..
    } = &action
    {
        let budget = match super::response_pages::budget(args) {
            Ok(budget) => budget,
            Err(error) => return error,
        };
        if let Some(budget) = budget {
            // A literal snapshot must not be continued once the owner revokes it.
            let literal = resolve_session_id(state, session_id)
                .is_ok_and(|id| literal_read(state, &id, *literal));
            let operation = format!(
                "output:{}:{}:{literal}",
                args["connection_id"], args["session_id"]
            );
            return state
                .mcp
                .response_pages
                .lock()
                .page(
                    mcp_session_id.unwrap_or("ipc"),
                    &operation,
                    args,
                    budget,
                    || handle_session_unpaged(state, &action, args, mcp_session_id),
                )
                .0;
        }
    }
    handle_session_unpaged(state, &action, args, mcp_session_id)
}

fn handle_session_unpaged(
    state: &Arc<AppState>,
    action: &SessionAction,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    match action {
        SessionAction::ForceRetry {
            session_id: reference,
        } => {
            let session_id = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(error) => return error,
            };
            match crate::pty::force_retry_provider_recovery(state, &session_id) {
                Ok(()) => serde_json::json!({"submitted": true, "session_id": session_id}),
                Err(error) => serde_json::json!({"error": error}),
            }
        }
        SessionAction::DeclareWorktree {
            session_id,
            worktree_path,
        } => {
            let Some(peer) = resolve_mcp_origin_session(state, mcp_session_id) else {
                return serde_json::json!({"error": "declare_worktree requires an authenticated managed caller"});
            };
            let Some(pty) = resolve_mcp_origin_pty(state, mcp_session_id) else {
                return serde_json::json!({"error": "declare_worktree requires the caller's live terminal"});
            };
            if args.get("session_id").is_some() && session_id.as_deref() != Some(pty.as_str()) {
                return serde_json::json!({"error": "declare_worktree cannot target another session"});
            }
            match super::session_placement::declare_worktree(state, &peer, &pty, worktree_path) {
                Ok(payload) => to_json_or_error(payload),
                Err(error) => serde_json::json!({"error": error}),
            }
        }
        SessionAction::List {
            session_id,
            connection_id,
            compact,
            ..
        } => {
            // Inventory uses the merged mirror snapshot, not the command proxy.
            let mut connection_id = connection_id.clone();
            let scoped_session = if let Some(reference) = session_id.as_deref() {
                match super::remote_mcp_sessions::resolve_address(
                    state,
                    reference,
                    connection_id.as_deref(),
                ) {
                    Some(Ok((host, reference))) => {
                        connection_id = Some(host);
                        Some(reference)
                    }
                    Some(Err(error)) => return error,
                    None => match resolve_session_id(
                        state,
                        reference.strip_prefix("local/").unwrap_or(reference),
                    ) {
                        Ok(id) => Some(id),
                        Err(error) => return error,
                    },
                }
            } else if args.get("session_id").is_some() {
                // Direct adapters historically treat explicit null as a missing address.
                return session_address_required("list");
            } else {
                None
            };
            let caller_tuic = mcp_session_id
                .and_then(|sid| state.mcp.to_session.get(sid))
                .map(|entry| entry.value().clone());
            // Resolve, do not compare. A desktop tab persists its own
            // `$TUIC_SESSION`, which is never the key its PTY was filed under, so
            // `caller_tuic == pty_id` answered false for every tab — the one case
            // the flag exists for, since an orchestrator that cannot recognise its
            // own terminal can close itself.
            let caller_pty = caller_tuic
                .as_deref()
                .and_then(|tuic| state.live_pty_for_peer(tuic));
            // One pass instead of one scan per row: a per-session reverse lookup
            // would be quadratic in the session cap for a list every orientation
            // call reads.
            //
            // A session opened with no caller identity is bound under its own PTY
            // key as a fallback, so a real `$TUIC_SESSION` outranks that entry
            // whichever order the map is walked — otherwise the field would depend
            // on hash order.
            let tuic_by_pty = super::session::live_tuic_sessions_by_pty(state);
            let mut sessions: Vec<serde_json::Value> = state
                .session_maps
                .sessions
                .iter()
                .filter(|entry| scoped_session.as_ref().is_none_or(|id| entry.key() == id))
                .map(|entry| entry.key().clone())
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|id| {
                    let entry = state.session_maps.sessions.get(&id)?;
                    let s = entry.value().lock();
                    #[cfg(not(windows))]
                    let pgid = s.master.process_group_leader();
                    #[cfg(windows)]
                    let pgid = s._child.process_id();
                    #[cfg(not(windows))]
                    let process_name =
                        pgid.and_then(|p| crate::pty::process_name_from_pid(p as u32));
                    #[cfg(windows)]
                    let process_name = pgid.and_then(crate::pty::process_name_from_pid);
                    let display_name = s.display_name.clone();
                    let cwd = s.cwd.clone();
                    let worktree_path = s
                        .worktree
                        .as_ref()
                        .map(|worktree| worktree.path.to_string_lossy().to_string());
                    let worktree_branch = s
                        .worktree
                        .as_ref()
                        .and_then(|worktree| worktree.branch.clone());
                    // Snapshot validation re-reads the PTY's process and cwd.
                    drop(s);
                    drop(entry);
                    let session_state = state.session_state_with_shell(&id);
                    let shell_state = session_state
                        .as_ref()
                        .and_then(|snapshot| snapshot.shell_state.clone());
                    let agent_state = session_state
                        .as_ref()
                        .and_then(|snapshot| snapshot.agent_state.clone());
                    let background_work = session_state
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.background_work);
                    let declared_background_work = session_state
                        .as_ref()
                        .is_some_and(|snapshot| snapshot.declared_background_work);
                    let alias = state
                        .session_maps
                        .term_aliases
                        .get(&id)
                        .map(|e| e.value().clone());
                    #[cfg(unix)]
                    let standby = state
                        .session_maps
                        .standby_sessions
                        .contains_key(id.as_str());
                    #[cfg(not(unix))]
                    let standby = false;
                    let mut session = serde_json::json!({
                        "session_id": id,
                        "is_caller": caller_pty.as_deref() == Some(id.as_str()),
                    });
                    let object = session
                        .as_object_mut()
                        .expect("session list entry is an object");
                    // Both flags are false for nearly every session, and an omitted
                    // field already reads as "not the case" everywhere else in this
                    // payload.
                    insert_optional_value(
                        object,
                        "background_work",
                        background_work.then_some(serde_json::Value::Bool(true)),
                    );
                    insert_optional_value(
                        object,
                        "declared_background_work",
                        declared_background_work.then_some(serde_json::Value::Bool(true)),
                    );
                    insert_optional_value(
                        object,
                        "standby",
                        standby.then_some(serde_json::Value::Bool(true)),
                    );
                    insert_optional_value(
                        object,
                        "provider_recovery",
                        session_state
                            .as_ref()
                            .and_then(|snapshot| snapshot.provider_recovery.as_ref())
                            .and_then(|recovery| serde_json::to_value(recovery).ok()),
                    );
                    insert_optional_value(object, "alias", alias.map(serde_json::Value::String));
                    insert_optional_value(
                        object,
                        "tuic_session",
                        tuic_by_pty.get(&id).cloned().map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "display_name",
                        display_name.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "pty_description",
                        state
                            .session_maps
                            .pty_descriptions
                            .get(&id)
                            .map(|value| serde_json::Value::String(value.value().clone())),
                    );
                    insert_optional_value(object, "cwd", cwd.map(serde_json::Value::String));
                    insert_optional_value(
                        object,
                        "worktree_path",
                        worktree_path.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "worktree_branch",
                        worktree_branch.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "foreground_process",
                        process_name.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "shell_state",
                        shell_state.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "agent_state",
                        agent_state.map(serde_json::Value::String),
                    );
                    let queued = crate::pty::queued_command_count(state, &id);
                    if queued > 0 {
                        session["queued_commands"] = serde_json::json!(queued);
                        if let Some(reason) = crate::pty::queued_submission_blocker(state, &id) {
                            session["queue_blocker"] = serde_json::json!(reason);
                        }
                    }
                    if let Some(snapshot) = session_state
                        .as_ref()
                        .filter(|snapshot| snapshot.last_activity_ms > 0)
                    {
                        session["last_activity_ms"] = serde_json::json!(snapshot.last_activity_ms);
                    }
                    state
                        .agent_reports
                        .view(
                            state,
                            &id,
                            tuic_by_pty.get(&id).map(String::as_str),
                            session_state.as_ref(),
                        )
                        .extend(&mut session);
                    Some(session)
                })
                .collect();
            match crate::suspended_sessions::list() {
                Ok(records) => sessions.extend(records.into_values().map(|record| {
                    serde_json::json!({
                        "session_id": record.session_id, "tuic_session": record.tuic_session,
                        "alias": record.alias, "name": record.name, "cwd": record.cwd,
                        "agent_type": record.agent_type, "state": "hibernated", "is_caller": false,
                    })
                })),
                Err(error) => return serde_json::json!({"error": error}),
            }
            for row in crate::remote_mirror::mirrored_rows(state) {
                let mut value = to_json_or_error(&row);
                value["is_caller"] = serde_json::json!(false);
                if let Some(remote_state) = row.state.as_ref() {
                    if remote_state.last_activity_ms > 0 {
                        value["last_activity_ms"] =
                            serde_json::json!(remote_state.last_activity_ms);
                    }
                    if let Some(shell_state) = remote_state.shell_state.as_ref() {
                        value["shell_state"] = serde_json::json!(shell_state);
                    }
                    if let Some(agent_state) = remote_state.agent_state.as_ref() {
                        value["agent_state"] = serde_json::json!(agent_state);
                    }
                }
                if let Some(host) = row.connection_id.as_deref() {
                    value["address"] = serde_json::json!(format!("{host}/{}", row.session_id));
                }
                sessions.push(value);
            }
            if let Some(host) = connection_id.as_deref() {
                if host != "local" && state.remote.base_url(host).is_none() {
                    return serde_json::json!({"error":format!("Remote connection '{host}' is unavailable"),"connection_id":host});
                }
                sessions.retain(|row| {
                    if host == "local" {
                        row.get("connection_id").is_none()
                    } else {
                        row["connection_id"] == host
                    }
                });
            }
            if let Some(id) = scoped_session {
                sessions.retain(|row| {
                    [
                        "session_id",
                        "tuic_session",
                        "address",
                        "alias",
                        "display_name",
                        "name",
                    ]
                    .iter()
                    .any(|key| row[*key] == id)
                        || row["session_id"]
                            .as_str()
                            .is_some_and(|value| value.starts_with(&id))
                });
                if sessions.len() > 1 {
                    return serde_json::json!({"error":"Session address is ambiguous"});
                }
                if sessions.is_empty() {
                    return serde_json::json!({"error":"Session not found"});
                }
            }
            if *compact == Some(true) {
                sessions = sessions
                    .iter()
                    .map(super::response_pages::compact)
                    .collect();
            }
            serde_json::json!(sessions)
        }
        SessionAction::Create {
            rows,
            cols,
            shell,
            cwd,
        } => {
            if state.session_maps.sessions.len() >= MAX_CONCURRENT_SESSIONS {
                return serde_json::json!({"error": "Max concurrent sessions reached"});
            }
            let rows = rows.unwrap_or(24) as u16;
            let cols = cols.unwrap_or(80) as u16;
            if let Err(msg) = super::validate_terminal_size(rows, cols) {
                return serde_json::json!({"error": msg});
            }
            let shell = resolve_shell(shell.clone());
            let cwd = cwd.clone();

            match super::session::spawn_pty_session(
                state.clone(),
                shell,
                cwd,
                rows,
                cols,
                None,
                super::session::RequestedIdentity::default(),
            ) {
                Ok(session_id) => serde_json::json!({"session_id": session_id}),
                Err((_, body)) => {
                    serde_json::json!({"error": body.0.get("error").and_then(|v| v.as_str()).unwrap_or("spawn failed")})
                }
            }
        }
        SessionAction::Input {
            session_id: reference,
            input,
            special_key,
            pty_description,
            ..
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let text = input.as_deref().unwrap_or("");
            let key_seq: Option<&str> = if let Some(key) = special_key.as_deref() {
                match translate_special_key(key) {
                    Some(seq) => Some(seq),
                    None => {
                        return serde_json::json!({"error": format!("Unknown special key: {}", key)});
                    }
                }
            } else {
                None
            };
            let pty_description = description_update(
                pty_description.as_deref(),
                args.get("pty_description").is_some(),
            );
            if text.is_empty()
                && key_seq.is_none()
                && matches!(&pty_description, PtyDescriptionUpdate::Unchanged)
            {
                return serde_json::json!({"error": "Action 'input' requires 'input' (text), 'special_key', or 'pty_description'"});
            }
            if text.is_empty() && key_seq.is_none() {
                if !state.session_maps.sessions.contains_key(session_id) {
                    return serde_json::json!({"error": "Session not found"});
                }
                apply_pty_description(state, session_id, pty_description);
                return serde_json::json!({"ok": true});
            }
            let agent_type = state
                .session_maps
                .session_states
                .get(session_id)
                .and_then(|s| s.agent_type.clone());

            // Submitting text to a prefill-only agent is not a generic text+key
            // pair. Codex/OpenCode need bracketed paste for multiline prompts and
            // a real scheduling gap before CR (injected text is appended to the
            // composer, never replaces it: no Ctrl-U). Reuse the peer-injection
            // recipe without changing Claude's working input path.
            if !text.is_empty() && uses_agent_command_injection(agent_type.as_deref(), key_seq) {
                if let Err(e) = crate::pty::write_agent_command_to_pty(state, session_id, text) {
                    return serde_json::json!({"error": e});
                }
                crate::pty_capture::record_input(session_id, text.as_bytes());
                crate::pty_capture::record_input(session_id, b"\r");
                super::session::apply_input_bookkeeping(state, session_id, text);
                super::session::apply_input_bookkeeping(state, session_id, "\r");
                apply_pty_description(state, session_id, pty_description);
                return serde_json::json!({"ok": true});
            }

            // Non-agent sessions and non-Enter special keys retain raw pair
            // semantics under one lock so concurrent writers cannot interleave.
            match (text.is_empty(), key_seq) {
                (false, Some(seq)) => {
                    if let Err(e) = super::session::write_pty_input_pair(
                        state,
                        session_id,
                        text,
                        seq,
                        agent_type.as_deref(),
                    ) {
                        return serde_json::json!({"error": e});
                    }
                }
                (false, None) => {
                    if let Err(e) = super::session::write_pty_input(state, session_id, text) {
                        return serde_json::json!({"error": e});
                    }
                }
                (true, Some(seq)) => {
                    if let Err(e) = super::session::write_pty_input(state, session_id, seq) {
                        return serde_json::json!({"error": e});
                    }
                }
                (true, None) => unreachable!("checked above: text.is_empty() && key_seq.is_none()"),
            }
            apply_pty_description(state, session_id, pty_description);
            serde_json::json!({"ok": true})
        }
        SessionAction::Submit { .. } => serde_json::json!({
            "error": "Action 'submit' requires the asynchronous MCP dispatch path"
        }),
        SessionAction::Output {
            session_id: reference,
            format,
            since_cursor,
            from_line,
            from_byte,
            literal,
            limit,
            ..
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let limit = (limit.unwrap_or(50) as usize).max(1);
            let literal = literal_read(state, session_id, *literal);

            // Resolve the session's lifecycle state.
            //
            // A session can be in four observable states here:
            //   1. Live       — present in `state.session_maps.sessions`, child still running
            //   2. Draining   — present in `state.session_maps.sessions`, child already exited
            //   3. Tombstoned — absent from `state.session_maps.sessions` but buffers still present
            //                   (reader thread called `mark_session_exited` on EOF;
            //                   reaped by `spawn_tombstone_sweeper` after TTL)
            //   4. Unknown    — no trace at all; either never existed or already reaped
            //
            // `exited` is only true for (2) and (3) — cases where we have evidence
            // the process actually terminated. (4) returns a structured error.
            let session_entry = state.session_maps.sessions.get(session_id);
            let buffers_present = state.grid.vt_log_buffers.contains_key(session_id)
                || state.session_maps.output_buffers.contains_key(session_id);

            let (exited, exit_code): (bool, Option<i64>) = if let Some(entry) = &session_entry {
                match entry.lock()._child.try_wait() {
                    Ok(Some(status)) => {
                        let code = if let Some(sig) = status.signal() {
                            128 + crate::pty::parse_signal_number(sig) as i64
                        } else {
                            status.exit_code() as i64
                        };
                        (true, Some(code))
                    }
                    _ => (false, None),
                }
            } else if buffers_present {
                // Tombstoned — the reader thread captured the exit code if it could.
                (
                    true,
                    state
                        .session_maps
                        .exit_codes
                        .get(session_id)
                        .map(|e| *e.value() as i64),
                )
            } else {
                // Unknown — no session entry, no buffers, no tombstone.
                (false, None)
            };
            drop(session_entry);
            // Default: serve clean rows from VtLogBuffer (no strip_ansi needed).
            // Pass format="raw" to get the raw ring buffer content with ANSI.
            if format.as_deref() != Some("raw") {
                let vt_log = match state.grid.vt_log_buffers.get(session_id) {
                    Some(b) => b,
                    None => {
                        return serde_json::json!({
                            "error": "Session not found",
                            "reason": "session_not_found_or_reaped"
                        });
                    }
                };
                #[cfg(all(test, not(feature = "heap-profile")))]
                let start = super::output_poll_probe::before_lock();
                let mut buf = vt_log.lock();
                #[cfg(all(test, not(feature = "heap-profile")))]
                let _probe = {
                    if start.is_none() {
                        super::output_poll_probe::after_lock();
                    }
                    start.map(super::output_poll_probe::held)
                };
                let total = buf.total_lines();
                let oldest = buf.oldest_offset();
                let scrollback_lines = total - oldest;

                // Delta read: if since_cursor provided, return only new scrollback lines.
                if let Some(since) = since_cursor.map(|v| v as usize) {
                    let (log_lines, start, new_cursor) = buf.lines_since_logical(since, limit);
                    // Redaction applies to all three reads below — delta, absolute
                    // and raw ring. `format=raw` keeps ANSI; it is not an opt-out
                    // of redaction, and `data_length` reports what was returned.
                    let rows = log_lines.iter().map(|ll| (ll.text(), ll.wrapped));
                    let data = if literal {
                        mask_literal(
                            state,
                            session_id,
                            &crate::redaction::join_wrapped_rows(rows),
                        )
                    } else {
                        let known = terminal_secrets(&mut buf);
                        crate::redaction::redact_wrapped_rows(rows, &known)
                    };
                    let mut response = serde_json::json!({"data": data, "data_length": data.len(), "cursor": new_cursor, "scrollback_lines": scrollback_lines, "oldest_offset": oldest, "exited": exited, "literal": literal});
                    add_output_page_metadata(
                        &mut response,
                        action,
                        start as u64,
                        new_cursor as u64,
                        total as u64,
                        oldest as u64,
                    );
                    insert_optional_value(
                        response
                            .as_object_mut()
                            .expect("output response is an object"),
                        "exit_code",
                        exit_code.map(serde_json::Value::from),
                    );
                    return response;
                }

                // Absolute positioning: from_line overrides the default tail window.
                let offset = if let Some(from) = from_line.map(|v| v as usize) {
                    from.max(oldest)
                } else {
                    total.saturating_sub(limit)
                };
                let (log_lines, start, page_end) = buf.lines_since_logical(offset, limit);
                let mut all_lines: Vec<(String, bool)> =
                    log_lines.iter().map(|ll| (ll.text(), ll.wrapped)).collect();
                // Only append screen rows for an omitted offset. An explicit
                // integer spelling that the legacy decoder ignores still requests history only.
                if args["from_line"].is_null() {
                    buf.with_screen_rows(|rows| {
                        let wraps = buf.screen_row_wraps();
                        // Apply the cutoff to the same rows that have wrap metadata.
                        let rows = &rows[..rows.len().min(wraps.len())];
                        let cutoff =
                            crate::chrome::find_empty_input_box_cutoff(rows).unwrap_or(rows.len());
                        all_lines.extend(
                            rows[..cutoff]
                                .iter()
                                .zip(wraps)
                                .filter(|(row, _)| !row.is_empty())
                                .map(|(row, wrapped)| (row.clone(), wrapped)),
                        );
                    });
                }
                let data = if literal {
                    mask_literal(
                        state,
                        session_id,
                        &crate::redaction::join_wrapped_rows(all_lines),
                    )
                } else {
                    let known = terminal_secrets(&mut buf);
                    crate::redaction::redact_wrapped_rows(all_lines, &known)
                };
                let mut response = serde_json::json!({"data": data, "data_length": data.len(), "cursor": total, "total_written": total, "scrollback_lines": scrollback_lines, "oldest_offset": oldest, "exited": exited, "literal": literal});
                add_output_page_metadata(
                    &mut response,
                    action,
                    start as u64,
                    page_end as u64,
                    total as u64,
                    oldest as u64,
                );
                insert_optional_value(
                    response
                        .as_object_mut()
                        .expect("output response is an object"),
                    "exit_code",
                    exit_code.map(serde_json::Value::from),
                );
                return response;
            }
            let ring = match state.session_maps.output_buffers.get(session_id) {
                Some(r) => r,
                None => {
                    return serde_json::json!({
                        "error": "Session not found",
                        "reason": "session_not_found_or_reaped"
                    });
                }
            };
            // Read the whole ring: the `limit` window may cut a secret in two,
            // and the half left in the window can only be scrubbed if the
            // redaction has seen the other half.
            let (all_bytes, total_written, ring_secrets) = {
                let mut ring = ring.lock();
                let (all_bytes, total_written) = ring.read_last(usize::MAX);
                let secrets = ring.cached_secrets(|| {
                    crate::redaction::secrets_in(&String::from_utf8_lossy(&all_bytes))
                });
                (all_bytes, total_written, secrets)
            };
            let oldest = total_written.saturating_sub(all_bytes.len() as u64);
            let requested = since_cursor.or(*from_byte);
            let offset = requested
                .unwrap_or_else(|| total_written.saturating_sub(limit as u64))
                .clamp(oldest, total_written);
            let mut start = (offset - oldest) as usize;
            let mut end = start.saturating_add(limit).min(all_bytes.len());
            // Source-byte cursors must not split a UTF-8 codepoint across pages.
            // A caller's mid-codepoint start rounds down; our next cursor always
            // points past the whole codepoint. Raw invalid bytes remain lossy text.
            while start > 0 && start < all_bytes.len() && all_bytes[start] & 0xc0 == 0x80 {
                start -= 1;
            }
            while end < all_bytes.len() && all_bytes[end] & 0xc0 == 0x80 {
                end += 1;
            }
            let data = if literal {
                // Mask registered values over the whole ring before slicing, so a
                // page boundary cannot split one into an unmasked fragment.
                let masked = state
                    .secrets
                    .mask_session_preserving_offsets(session_id, &all_bytes);
                String::from_utf8_lossy(&masked[start..end]).into_owned()
            } else {
                redact_raw_output(
                    state,
                    session_id,
                    &all_bytes,
                    start..end,
                    ring_secrets,
                    requested.is_some(),
                )
            };
            let mut response = serde_json::json!({"data": data, "data_length": data.len(), "cursor": oldest + end as u64, "total_written": total_written, "exited": exited, "literal": literal});
            add_output_page_metadata(
                &mut response,
                action,
                oldest + start as u64,
                oldest + end as u64,
                total_written,
                oldest,
            );
            insert_optional_value(
                response
                    .as_object_mut()
                    .expect("output response is an object"),
                "exit_code",
                exit_code.map(serde_json::Value::from),
            );
            response
        }
        SessionAction::Resize {
            rows,
            cols,
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let rows = rows.unwrap_or(24) as u16;
            let cols = cols.unwrap_or(80) as u16;
            if let Err(msg) = super::validate_terminal_size(rows, cols) {
                return serde_json::json!({"error": msg});
            }
            // Same core as HTTP resize_session: grid before SIGWINCH, same-dims no-op.
            match crate::pty::resize_session_core(state, session_id, rows, cols, "mcp", None, None)
            {
                Ok(Some(frame)) => crate::pty::send_grid_frame(state, session_id, frame),
                Ok(None) => {}
                Err(e) if e.starts_with("Session not found") => {
                    return serde_json::json!({"error": "Session not found"});
                }
                Err(e) => return serde_json::json!({"error": format!("Resize failed: {}", e)}),
            }
            serde_json::json!({"ok": true})
        }
        SessionAction::Rename {
            name,
            is_custom,
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let name = match Some(name.trim()) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => {
                    return serde_json::json!({"error": "name (non-empty string) is required for action=rename"});
                }
            };
            if name.chars().count() > 256 || name.chars().any(char::is_control) {
                return serde_json::json!({"error": "name must be one line of at most 256 characters without control characters"});
            }
            let is_custom = is_custom.unwrap_or(true);
            if !state.rename_session_from_backend(session_id, name, is_custom) {
                return serde_json::json!({"error": "Session not found"});
            }
            serde_json::json!({"ok": true})
        }
        SessionAction::Close {
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            // Self-close guard: prevent an agent from closing its own session.
            if let Some(sid) = mcp_session_id
                && let Some(own_pty) = state.mcp.to_session.get(sid)
                && own_pty.value() == session_id
            {
                return serde_json::json!({"error": "Cannot close own session. Use exit to terminate yourself."});
            }
            let reason = if args.get("reason").and_then(|v| v.as_str()) == Some(IDLE_CLOSE_REASON) {
                IDLE_CLOSE_REASON
            } else {
                "close_requested"
            };
            let was_live = state.session_maps.sessions.contains_key(session_id);
            crate::launch_service::session::close(state, session_id, reason);
            // A process that already exited leaves its retained terminal buffer (and the
            // tab showing it) behind, with no live session for the call above to announce:
            // close it for the frontends too, or that tab stays open forever.
            if !was_live && state.grid.vt_log_buffers.contains_key(session_id) {
                crate::pty::emit_session_closed(state, session_id, "closed");
            }
            serde_json::json!({"ok": true})
        }
        SessionAction::KeepOpen {
            enabled,
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(error) => return error,
            };
            let enabled = *enabled;
            if !state.session_maps.session_parent.contains_key(&resolved) {
                return serde_json::json!({"error": "keep_open applies only to managed child sessions"});
            }
            if enabled {
                state.keep_open_sessions.insert(resolved);
            } else {
                state.keep_open_sessions.remove(&resolved);
            }
            serde_json::json!({"ok": true, "keep_open": enabled})
        }
        SessionAction::Kill {
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            // Self-kill guard: mirror the close branch — an agent must not SIGKILL itself.
            if let Some(sid) = mcp_session_id
                && let Some(own_pty) = state.mcp.to_session.get(sid)
                && own_pty.value() == session_id
            {
                return serde_json::json!({"error": "Cannot kill own session. Use exit to terminate yourself."});
            }
            match crate::launch_service::session::stop(state, session_id) {
                Ok(()) => serde_json::json!({"ok": true}),
                Err(error) => serde_json::json!({"error": error}),
            }
        }

        SessionAction::Pause {
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let entry = match state.session_maps.sessions.get(session_id) {
                Some(e) => e,
                None => return serde_json::json!({"error": "Session not found"}),
            };
            entry.lock().paused.store(true, Ordering::Relaxed);
            serde_json::json!({"ok": true})
        }
        SessionAction::Resume {
            session_id: reference,
        } => {
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            let entry = match state.session_maps.sessions.get(session_id) {
                Some(e) => e,
                None => return serde_json::json!({"error": "Session not found"}),
            };
            entry.lock().paused.store(false, Ordering::Relaxed);
            serde_json::json!({"ok": true})
        }
        SessionAction::Status {
            session_id: reference,
        } => {
            match crate::session_wake::retained(reference) {
                Ok(Some(record)) => {
                    return serde_json::json!({"state": "hibernated", "tuic_session": record.tuic_session, "agent_type": record.agent_type});
                }
                Err(error) => return serde_json::json!({"error": error}),
                Ok(None) => {}
            }
            let resolved = match resolve_session_id(state, reference) {
                Ok(id) => id,
                Err(e) => return e,
            };
            let session_id = resolved.as_str();
            match state.session_state_with_shell(session_id) {
                Some(ss) => {
                    let exit_code = state
                        .session_maps
                        .exit_codes
                        .get(session_id)
                        .map(|e| *e.value());
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let since_ms = state
                        .session_maps
                        .shell_state_since_ms
                        .get(session_id)
                        .map(|a| a.load(std::sync::atomic::Ordering::Relaxed))
                        .unwrap_or(0);
                    let elapsed = if since_ms > 0 {
                        now_ms.saturating_sub(since_ms)
                    } else {
                        0
                    };
                    let is_idle = ss.shell_state.as_deref() == Some("idle");
                    let is_busy = ss.shell_state.as_deref() == Some("busy");
                    let delivery_uncertain = state
                        .session_maps
                        .silence_states
                        .get(session_id)
                        .map(|silence| silence.lock().injection_delivery_uncertain)
                        .unwrap_or(false);
                    #[cfg(unix)]
                    let standby = state.session_maps.standby_sessions.contains_key(session_id);
                    #[cfg(not(unix))]
                    let standby = false;
                    let peer = state.peer_agents.iter().find_map(|p| {
                        (state.live_pty_for_peer(p.key()).as_deref() == Some(session_id))
                            .then(|| p.key().clone())
                    });
                    let report_view =
                        state
                            .agent_reports
                            .view(state, session_id, peer.as_deref(), Some(&ss));
                    let mut response = serde_json::json!({
                        "session_id": session_id,
                        "background_work": ss.background_work,
                        "provider_recovery": ss.provider_recovery,
                        "declared_background_work": ss.declared_background_work,
                        "awaiting_input": ss.awaiting_input,
                        "rate_limited": ss.rate_limited,
                        "delivery_uncertain": delivery_uncertain,
                        "last_activity_ms": ss.last_activity_ms,
                        "standby": standby,
                    });
                    let object = response
                        .as_object_mut()
                        .expect("session status response is an object");
                    insert_optional_value(
                        object,
                        "shell_state",
                        ss.shell_state.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "agent_state",
                        ss.agent_state.map(serde_json::Value::String),
                    );
                    insert_optional_value(
                        object,
                        "agent_type",
                        ss.agent_type.as_deref().map(serde_json::Value::from),
                    );
                    insert_optional_value(
                        object,
                        "exit_code",
                        exit_code.map(serde_json::Value::from),
                    );
                    insert_optional_value(
                        object,
                        "idle_since_ms",
                        (is_idle && elapsed > 0).then(|| serde_json::json!(elapsed)),
                    );
                    insert_optional_value(
                        object,
                        "busy_duration_ms",
                        (is_busy && elapsed > 0).then(|| serde_json::json!(elapsed)),
                    );
                    report_view.extend(&mut response);
                    response
                }
                None => serde_json::json!({"error": format!("Session '{}' not found", session_id)}),
            }
        }
        _ => serde_json::json!({"error":"Action requires the async session handler"}),
    }
}

use crate::launch_service::session::suspend_refusal;

/// Use the same close path as `session action=close`, including frontend events.
/// Logged as the close cause when the idle sweep, not a client, closes a session.
const IDLE_CLOSE_REASON: &str = "idle_close";

pub(crate) fn close_idle_managed_session(state: &Arc<AppState>, session_id: &str) {
    let result = handle_session(
        state,
        &serde_json::json!({"action": "close", "session_id": session_id, "reason": IDLE_CLOSE_REASON}),
        None,
    );
    if result.get("error").is_some() {
        tracing::warn!(session_id, %result, "idle-close session close failed");
    }
}

#[cfg(test)]
pub(super) fn handle_agent(
    state: &Arc<AppState>,
    addr: SocketAddr,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    handle_agent_with_parent_cwd(state, addr.into(), args, mcp_session_id, None)
}

#[cfg(test)]
pub(crate) fn handle_agent_with_parent_cwd(
    state: &Arc<AppState>,
    caller: super::guards::CallerAuthority,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
    managed_parent_cwd: Option<&str>,
) -> serde_json::Value {
    handle_agent_unified_with_parent_cwd(state, caller, args, mcp_session_id, managed_parent_cwd)
}

fn execute_spawn_request(
    state: &Arc<AppState>,
    caller: super::guards::CallerAuthority,
    request: crate::launch_service::spawn::SpawnRequest,
    mcp_session_id: Option<&str>,
    managed_parent_cwd: Option<&str>,
) -> serde_json::Value {
    super::spawn_adapter::response(spawn_with_identity(
        state,
        caller.into(),
        &request,
        mcp_session_id,
        managed_parent_cwd,
        None,
    ))
}

/// Poll or cancel a task handle. Non-blocking by design: this is what lifts the
/// 300s ceiling on `agent wait`, so it must never wait on anything itself.
fn handle_task(
    state: &Arc<AppState>,
    caller: super::guards::CallerAuthority,
    task_id: &str,
    cancel: bool,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    let caller_tuic: Option<String> =
        mcp_session_id.and_then(|sid| state.mcp.to_session.get(sid).map(|e| e.value().clone()));
    let identities = caller_task_identities(caller_tuic.as_deref(), mcp_session_id);

    // A task handle is a capability over a spawned agent, so ownership is checked
    // before any state is returned or mutated — one agent must not be able to
    // inspect or cancel another's children.
    let rec = match state.tasks.get(task_id) {
        Some(rec) if identities.contains(&rec.owner) => rec,
        Some(_) => {
            return serde_json::json!({"error": "task_id is not owned by the calling identity"});
        }
        None => return serde_json::json!({"error": "unknown or expired task_id"}),
    };

    if cancel {
        // Same owner authority as `agent spawn`; ownership was checked above.
        if !caller.is_owner() {
            return serde_json::json!({
                "error": "Task cancellation is restricted to localhost or authenticated connections"
            });
        }
        return match state.tasks.cancel(&rec.task_id) {
            Ok(()) => serde_json::json!({
                "task_id": rec.task_id,
                "status": crate::tasks::TaskStatus::Cancelled.as_str(),
                "cancelled": true,
                "note": "The agent process is untouched — use session(action=kill) to stop it.",
            }),
            // Already finished: report the state that stands rather than an error,
            // so a cancel racing the agent's exit is not a failure for the caller.
            Err(crate::tasks::TaskError::Terminal(status)) => serde_json::json!({
                "task_id": rec.task_id,
                "status": status.as_str(),
                "cancelled": false,
                "note": "Task already finished; terminal states are immutable.",
            }),
            Err(crate::tasks::TaskError::NotFound) => {
                serde_json::json!({"error": "unknown or expired task_id"})
            }
        };
    }

    // Absent optional fields are omitted, not null — same convention as session
    // and agent responses.
    let mut response = serde_json::json!({
        "task_id": rec.task_id,
        "status": rec.status.as_str(),
        "poll_interval_ms": TASK_POLL_INTERVAL_MS,
    });
    let obj = response
        .as_object_mut()
        .expect("literal above is an object");
    if let Some(message) = rec.status_message {
        obj.insert("status_message".to_string(), serde_json::json!(message));
    }
    if let Some(result) = rec.result {
        obj.insert("result".to_string(), result);
    }
    if let Some(error) = rec.error {
        obj.insert("error_detail".to_string(), serde_json::json!(error));
    }
    response
}

/// Merged agent tool: original agent actions + messaging actions.
#[cfg(test)]
pub(crate) fn handle_agent_unified(
    state: &Arc<AppState>,
    addr: SocketAddr,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
) -> serde_json::Value {
    handle_agent_unified_with_parent_cwd(state, addr.into(), args, mcp_session_id, None)
}

pub(super) fn handle_agent_unified_with_parent_cwd(
    state: &Arc<AppState>,
    caller: super::guards::CallerAuthority,
    args: &serde_json::Value,
    mcp_session_id: Option<&str>,
    managed_parent_cwd: Option<&str>,
) -> serde_json::Value {
    let action = match AgentAction::deserialize(args) {
        Ok(a) => a,
        Err(error) if args["action"] == "spawn" => {
            return super::spawn_adapter::spawn_decode_error(args, error);
        }
        Err(error) => return serde_json::json!({"error": error.to_string()}),
    };
    match action {
        AgentAction::Question { question } => {
            if !caller.is_owner() {
                return serde_json::json!({"error":"Questions use the same local or authenticated access as normal agent mail"});
            }
            let Some(peer) =
                super::mcp_transport_ancillary::resolve_mcp_origin_session(state, mcp_session_id)
            else {
                return serde_json::json!({"error":"Register the bot MCP connection before asking a question"});
            };
            let result = crate::bots::questions::request_at(
                &crate::db::path(crate::db::TUIC_DB),
                &peer,
                &question,
                crate::db::retention::now_ms(),
            );
            crate::boss_attention::changed(state);
            match result {
                Ok(ticket) => serde_json::json!({"ticket":ticket}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        AgentAction::TaskGet { task_id } => {
            handle_task(state, caller, &task_id, false, mcp_session_id)
        }
        AgentAction::TaskCancel { task_id } => {
            handle_task(state, caller, &task_id, true, mcp_session_id)
        }
        spawn @ AgentAction::Spawn { .. } => {
            if !caller.is_owner() {
                return serde_json::json!({"error":"Agent spawning is restricted to localhost or authenticated connections"});
            }
            let request = match super::spawn_adapter::into_request(spawn, args) {
                Ok(request) => request,
                Err(error) => return error,
            };
            execute_spawn_request(state, caller, request, mcp_session_id, managed_parent_cwd)
        }
        AgentAction::ListRunConfigs {} => {
            super::mcp_transport::to_json_or_error(crate::config::read_agent_run_configs())
        }
        mail @ (AgentAction::Register { .. }
        | AgentAction::ListPeers { .. }
        | AgentAction::Send { .. }
        | AgentAction::Inbox { .. }) => {
            // Inter-agent messaging needs owner authority: a loopback caller or
            // one with verified credentials (Boss decision L03, 2026-11-01). Peer
            // identity still comes from the caller's own MCP binding.
            if !caller.is_owner() {
                return serde_json::json!({
                    "error": "Inter-agent messaging is restricted to localhost or authenticated connections"
                });
            }
            let direct_local_owner =
                matches!(&mail, AgentAction::Send { .. }) && caller.allows_direct_acp_interrupt();
            handle_typed_messaging(state, mail, args, mcp_session_id, direct_local_owner)
        }
        _ => serde_json::json!({"error":"Action requires the agent transport dispatcher"}),
    }
}
