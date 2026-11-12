//! Executes a parsed [`super::args::TmuxOp`] against a [`TuicBackend`].
//!
//! `execute` is the only place in this module that talks to anything —
//! everything else (`args`, `format`, `target`) is pure. `execute` itself
//! never calls `println!`/`eprintln!`: it returns an [`Outcome`] the thin
//! `tmux_compat()` wrapper prints, so a test can assert on returned strings
//! instead of captured process output, and a real `std::process::exit` in
//! the wrapper can flush stdout first (`process::exit` skips the runtime's
//! own flush — the pre-refactor `has-session` bypassed this entirely by
//! calling `process::exit` from inside the match arm itself).
//!
//! The four legacy arms that must stay byte-identical for existing `tuic
//! alias` users (`list-sessions`, `kill-server`'s TUIC-session half,
//! `capture-pane`, `attach-session`, bare `tmux`) go through
//! [`crate::dispatch`] — that function does its own printing, same as
//! before this refactor. Every new arm below is pure `Outcome` data.

use super::args::TmuxOp;
use super::format::{FormatCtx, render_format};
use super::target::{parse_target, resolve_pane, resolve_session, resolve_window};
use crate::Command;
use serde_json::Value;

/// The cwd a new pane is created in, in precedence order (Batch 34 review —
/// the env-first order made a mid-tab `cd` into another repo, a lead agent in
/// a subdirectory, and a split from an explicit `-c` pane all resolve to a
/// stale env root):
///
/// 1. an explicit `-c`;
/// 2. `inherited` — the cwd an existing pane in the SAME session/window
///    already resolved. Each `tmux` subcommand is its own OS subprocess, so
///    inheriting from topology (instead of a fresh read per call) keeps every
///    pane of one swarm in the same place, and a split from a `-c` pane lands
///    where that pane is — real tmux's own `split-window`/`new-window`
///    semantics;
/// 3. the calling TUIC session's LIVE cwd — resolved by the server from the
///    lead PTY's own OSC 7 cwd (`cwd_session_id` in the request body). It
///    follows a `cd` typed at that terminal's prompt but not the transient
///    `cd` of a one-off command the agent runs underneath it, which is what
///    corrupted a whole swarm on 2026-09-23 when this read
///    `std::env::current_dir()` first;
/// 4. [`fallback_cwd`] — the stable `TUIC_WORKTREE_PATH`/`TUIC_MAIN_REPO_PATH`
///    spawn-time root, then (for a caller not spawned by TUICommander at all,
///    e.g. a plain `tuic alias` user) this process's own current directory,
///    which is real tmux's default.
///
/// Rungs 1–2 are resolved here; when neither applies `None` goes to the
/// backend, which sends rungs 3–4 to the server. Claude Code's swarm path never
/// passes `-c` (confirmed empirically), and a pane created with no cwd at all
/// would spawn in whatever directory the TUICommander *app process* runs in —
/// confirmed live 2026-09-04: a 4-teammate swarm landed under the repo that
/// happened to be focused in the sidebar — so rung 4 always yields a value.
fn resolve_cwd(cwd: Option<String>, inherited: Option<&str>) -> Option<String> {
    cwd.or_else(|| inherited.map(String::from))
}

/// Rung 4 of [`resolve_cwd`]'s order: the spawn-time env root, else this
/// process's current directory. Sent as `fallback_cwd` when no explicit or
/// inherited cwd exists; the server uses it only when the calling session's
/// live cwd is unknown.
pub(super) fn fallback_cwd() -> Option<String> {
    env_repo_cwd().or_else(|| {
        std::env::current_dir()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    })
}

/// The request-body fields for a pane cwd (see [`resolve_cwd`]): `cwd` when
/// known; otherwise `cwd: null` plus the session whose live cwd the server
/// should use (`cwd_session_id`) and the `fallback_cwd`.
fn cwd_fields(body: &mut Value, cwd: Option<&str>) {
    body["cwd"] = serde_json::json!(cwd);
    if cwd.is_none() {
        body["cwd_session_id"] = serde_json::json!(env_origin_session());
        body["fallback_cwd"] = serde_json::json!(fallback_cwd());
    }
}

/// The calling process's own stable worktree/repo-root env var, injected
/// once at PTY spawn time (`pty.rs::inject_worktree_env`) and never touched
/// again for that PTY's whole life — unlike `std::env::current_dir()`,
/// which tracks the shell's LIVE working directory and silently drifts the
/// moment it `cd`s anywhere else. `tuic-cli`, exec'd as the `tmux` alias by
/// Claude Code's agent-teams feature, is a child process of that same
/// lead-agent shell and inherits this exact environment untouched.
///
/// Prefers `TUIC_WORKTREE_PATH` (a linked worktree's own root) over
/// `TUIC_MAIN_REPO_PATH` (which for a worktree session deliberately points
/// at the *main* checkout instead, not itself — see `script_env.rs`), so a
/// swarm spawned from inside a worktree lands its teammates in that
/// worktree, not the main checkout. Returns `None` (never an empty string)
/// when neither var is set — any process not spawned through TUICommander
/// at all, e.g. a `tuic alias` general-purpose user working outside the app.
fn env_repo_cwd() -> Option<String> {
    std::env::var("TUIC_WORKTREE_PATH")
        .or_else(|_| std::env::var("TUIC_MAIN_REPO_PATH"))
        .ok()
        .filter(|v| !v.is_empty())
}

/// The calling terminal's own `TUIC_SESSION` — the Claude Code lead whose Agent
/// Teams swarm the pane being created belongs to. This shim is exec'd inside
/// the lead's PTY, so the lead's env is inherited. Sent so the server can tie a
/// teammate's terminal back to its lead (a teammate's own hooks carry no parent
/// reference). `None` for any process not spawned through TUICommander.
fn env_origin_session() -> Option<String> {
    std::env::var("TUIC_SESSION").ok().filter(|v| !v.is_empty())
}

/// The first pane's `cwd` found anywhere under the given session, or `None`
/// if the session has no panes with a recorded cwd yet. Used by `new-window`
/// to inherit the swarm's already-established cwd instead of independently
/// re-reading `std::env::current_dir()`.
fn topology_cwd_for_session<'a>(topology: &'a Value, session_id: &str) -> Option<&'a str> {
    topology["sessions"].as_array()?.iter().find_map(|s| {
        if s["id"].as_str() != Some(session_id) {
            return None;
        }
        s["windows"]
            .as_array()?
            .iter()
            .flat_map(|w| w["panes"].as_array().into_iter().flatten())
            .find_map(|p| p["cwd"].as_str())
    })
}

/// The first pane's `cwd` found under the given window, or `None`. Used by
/// `split-window` to inherit the pane it's splitting from, rather than
/// independently re-reading `std::env::current_dir()`.
fn topology_cwd_for_window<'a>(topology: &'a Value, window_id: &str) -> Option<&'a str> {
    topology["sessions"].as_array()?.iter().find_map(|s| {
        s["windows"].as_array()?.iter().find_map(|w| {
            if w["id"].as_str() != Some(window_id) {
                return None;
            }
            w["panes"]
                .as_array()?
                .iter()
                .find_map(|p| p["cwd"].as_str())
        })
    })
}

pub(crate) struct Outcome {
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
    pub exit: i32,
}

impl Outcome {
    fn ok() -> Self {
        Self {
            stdout: vec![],
            stderr: vec![],
            exit: 0,
        }
    }

    fn ok_line(line: impl Into<String>) -> Self {
        Self {
            stdout: vec![line.into()],
            stderr: vec![],
            exit: 0,
        }
    }

    fn err(msg: impl Into<String>) -> Self {
        Self {
            stdout: vec![],
            stderr: vec![format!("tmux: {}", msg.into())],
            exit: 1,
        }
    }

    fn exit_only(code: i32) -> Self {
        Self {
            stdout: vec![],
            stderr: vec![],
            exit: code,
        }
    }

    pub(crate) fn usage_error(e: &super::args::ArgError) -> Self {
        Self {
            stdout: vec![],
            stderr: vec![format!("tmux: {e}")],
            exit: 1,
        }
    }

    /// Wrap a `crate::dispatch(...)` result exactly as the pre-refactor
    /// `tmux_compat()` did: `dispatch` already printed via its own
    /// `println!`/`print!` calls, so this only needs to translate the
    /// error into the historical `tmux: {e}` stderr line and exit code.
    fn from_dispatch(result: Result<(), String>) -> Self {
        match result {
            Ok(()) => Self::ok(),
            Err(e) => Self::err(e),
        }
    }
}

/// Client socket timeout for any call whose server handler runs `materialize()`
/// (`POST /tmux/panes`, `POST /tmux/panes/{id}/materialize`). Must stay above the
/// server's shell-readiness bound (at most 60s) with real margin.
const PANE_MATERIALIZE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(65);

/// Everything `execute` needs from a running TUICommander instance. A trait
/// so tests can supply an in-memory fake instead of a real socket.
pub(crate) trait TuicBackend {
    /// Not `ipc::ensure_running()` — this trait must never auto-launch the
    /// app or block waiting for it (that call can stall a `split-window` for
    /// up to 10s, and on macOS launches the *installed* app, not whatever
    /// dev build a caller has `TUIC_SOCKET` pointed at). Implementations
    /// call this up front to fail fast with a clean message instead of a raw
    /// connection-refused error.
    fn is_running(&self) -> bool;
    fn write(&self, session_id: &str, data: &str) -> Result<(), String>;

    fn get_topology(&self, label: &str) -> Result<Value, String>;
    /// Returns `{session_id, window_id, pane_id}`.
    fn create_tmux_session(
        &self,
        label: &str,
        name: &str,
        window_name: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<Value, String>;
    fn delete_tmux_session(&self, label: &str, session_id: &str) -> Result<(), String>;
    /// Returns `{window_id, pane_id}`.
    fn create_tmux_window(
        &self,
        label: &str,
        session_id: &str,
        name: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<Value, String>;
    /// Returns `{pane_id, tuic_session_id}` — materialises immediately.
    fn create_tmux_pane(
        &self,
        label: &str,
        window_id: &str,
        cwd: Option<&str>,
    ) -> Result<Value, String>;
    /// Idempotent: returns the existing `tuic_session_id` if the pane is
    /// already materialised.
    fn materialize_pane(
        &self,
        label: &str,
        pane_id: &str,
        cwd: Option<&str>,
    ) -> Result<String, String>;
    fn rename_pane(&self, label: &str, pane_id: &str, title: Option<&str>) -> Result<(), String>;
    fn kill_pane(&self, label: &str, pane_id: &str) -> Result<(), String>;
    /// `set-option ... window-style|pane-border-style|pane-active-border-style`.
    /// `value` is the RAW tmux option value (e.g. `bg=default,fg=blue`) —
    /// this crate has no dependency on the main app's color palette, so
    /// resolution happens app-side (`mcp_http::tmux_routes::resolve_tmux_color`).
    fn set_pane_accent_color(&self, label: &str, pane_id: &str, value: &str) -> Result<(), String>;
    /// `select-layout tiled`/`main-vertical`. The app resolves which of the
    /// window's panes are materialized and announces the arrangement
    /// itself — this call carries no pane list, only the target and layout
    /// name.
    fn request_window_layout(
        &self,
        label: &str,
        window_id: &str,
        layout: &str,
    ) -> Result<(), String>;

    /// The byte-identical legacy path: run a plain `tuic` command exactly as
    /// it behaves outside tmux mode (own printing, own error text).
    fn dispatch_legacy(&self, cmd: Command) -> Result<(), String>;
}

/// Talks to the real running instance over `ipc::` — the only
/// [`TuicBackend`] used outside tests.
pub(crate) struct IpcBackend;

impl TuicBackend for IpcBackend {
    fn is_running(&self) -> bool {
        crate::ipc::is_running()
    }

    fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let body = serde_json::json!({ "data": data });
        // The server holds a line over ~1000 bytes back (up to
        // `LINE_EDITOR_WAIT`, 10s) while the pane's shell is still in canonical
        // mode — otherwise the tty truncates it. The default 3s socket timeout
        // would report that wait as a failed write, so long writes get 15s.
        let timeout = if data.len() >= 1000 {
            std::time::Duration::from_secs(15)
        } else {
            std::time::Duration::from_secs(3)
        };
        let resp = crate::ipc::post_with_timeout(
            &format!("/sessions/{session_id}/write"),
            &body.to_string(),
            timeout,
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to send keys: {}", resp.body));
        }
        Ok(())
    }

    fn get_topology(&self, label: &str) -> Result<Value, String> {
        if !self.is_running() {
            return Err("TUICommander is not running".to_string());
        }
        let resp = crate::ipc::get(&format!("/tmux/topology?label={}", crate::urlencod(label)))
            .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Cannot fetch tmux topology: {}", resp.body));
        }
        resp.json().map_err(|e| e.to_string())
    }

    fn create_tmux_session(
        &self,
        label: &str,
        name: &str,
        window_name: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<Value, String> {
        let mut body = serde_json::json!({
            "label": label, "name": name, "window_name": window_name,
        });
        cwd_fields(&mut body, cwd);
        let resp =
            crate::ipc::post("/tmux/sessions", &body.to_string()).map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to create tmux session: {}", resp.body));
        }
        resp.json().map_err(|e| e.to_string())
    }

    fn delete_tmux_session(&self, label: &str, session_id: &str) -> Result<(), String> {
        let resp = crate::ipc::delete(&format!(
            "/tmux/sessions/{session_id}?label={}",
            crate::urlencod(label)
        ))
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to kill tmux session: {}", resp.body));
        }
        Ok(())
    }

    fn create_tmux_window(
        &self,
        label: &str,
        session_id: &str,
        name: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<Value, String> {
        let mut body = serde_json::json!({
            "label": label, "session_id": session_id, "name": name,
        });
        cwd_fields(&mut body, cwd);
        let resp =
            crate::ipc::post("/tmux/windows", &body.to_string()).map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to create tmux window: {}", resp.body));
        }
        resp.json().map_err(|e| e.to_string())
    }

    fn create_tmux_pane(
        &self,
        label: &str,
        window_id: &str,
        cwd: Option<&str>,
    ) -> Result<Value, String> {
        let mut body = serde_json::json!({
            "label": label, "window_id": window_id,
            "origin_session_id": env_origin_session(),
        });
        cwd_fields(&mut body, cwd);
        // The server-side handler runs `materialize()`, which blocks on the new
        // shell's readiness gate (up to 15s for a zsh pane waiting on its prompt
        // marker, clamped at 60s). The default 3s socket timeout fired first on a
        // slow shell start (direnv, sandbox, several panes at once) and surfaced as
        // "Resource temporarily unavailable (os error 35)" while the server still
        // created the pane — leaving an orphan shell the agent command never reached.
        let resp = crate::ipc::post_with_timeout(
            "/tmux/panes",
            &body.to_string(),
            PANE_MATERIALIZE_TIMEOUT,
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to create tmux pane: {}", resp.body));
        }
        resp.json().map_err(|e| e.to_string())
    }

    fn materialize_pane(
        &self,
        label: &str,
        pane_id: &str,
        cwd: Option<&str>,
    ) -> Result<String, String> {
        let body = serde_json::json!({ "cwd": cwd, "origin_session_id": env_origin_session() });
        // The server-side handler blocks for its own shell-readiness gate,
        // bounded at `SHELL_READINESS_TIMEOUT_MS` (5s) or, for a zsh pane that
        // must also print its prompt marker, `shell_prompt_marker_timeout_ms`
        // (15s by default, clamped to at most 60s by the hidden
        // `shell_prompt_marker_timeout_ms` setting) — see `mcp_transport_session_agent.rs`. The
        // default 3s client socket timeout is shorter than that, so a
        // legitimately slow (not hung) shell would otherwise time out
        // client-side and report failure even though the server would have
        // returned `Ok` moments later. Must stay comfortably above the
        // server's own bound, with real margin, per this codebase's own
        // "outer bound strictly larger than every bound inside it" rule.
        let resp = crate::ipc::post_with_timeout(
            &format!(
                "/tmux/panes/{}/materialize?label={}",
                crate::urlencod(pane_id),
                crate::urlencod(label)
            ),
            &body.to_string(),
            PANE_MATERIALIZE_TIMEOUT,
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to materialize pane: {}", resp.body));
        }
        let v = resp.json().map_err(|e| e.to_string())?;
        v["tuic_session_id"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| "Server returned no tuic_session_id".to_string())
    }

    fn rename_pane(&self, label: &str, pane_id: &str, title: Option<&str>) -> Result<(), String> {
        let body = serde_json::json!({ "title": title });
        let resp = crate::ipc::put(
            &format!(
                "/tmux/panes/{}?label={}",
                crate::urlencod(pane_id),
                crate::urlencod(label)
            ),
            &body.to_string(),
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to rename pane: {}", resp.body));
        }
        Ok(())
    }

    fn kill_pane(&self, label: &str, pane_id: &str) -> Result<(), String> {
        let resp = crate::ipc::delete(&format!(
            "/tmux/panes/{}?label={}",
            crate::urlencod(pane_id),
            crate::urlencod(label)
        ))
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to kill pane: {}", resp.body));
        }
        Ok(())
    }

    fn set_pane_accent_color(&self, label: &str, pane_id: &str, value: &str) -> Result<(), String> {
        let body = serde_json::json!({ "value": value });
        let resp = crate::ipc::put(
            &format!(
                "/tmux/panes/{}/accent-color?label={}",
                crate::urlencod(pane_id),
                crate::urlencod(label)
            ),
            &body.to_string(),
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to set pane accent color: {}", resp.body));
        }
        Ok(())
    }

    fn request_window_layout(
        &self,
        label: &str,
        window_id: &str,
        layout: &str,
    ) -> Result<(), String> {
        let body = serde_json::json!({ "label": label, "layout": layout });
        let resp = crate::ipc::post(
            &format!("/tmux/windows/{window_id}/layout"),
            &body.to_string(),
        )
        .map_err(|e| e.to_string())?;
        if !resp.is_success() {
            return Err(format!("Failed to request window layout: {}", resp.body));
        }
        Ok(())
    }

    fn dispatch_legacy(&self, cmd: Command) -> Result<(), String> {
        crate::dispatch(cmd)
    }
}

fn ctx_for(session_name: Option<&str>, window: Option<&Value>, pane: Option<&Value>) -> FormatCtx {
    FormatCtx {
        session_name: session_name.map(String::from),
        window_id: window.and_then(|w| w["id"].as_str()).map(String::from),
        window_name: window.and_then(|w| w["name"].as_str()).map(String::from),
        pane_id: pane.and_then(|p| p["id"].as_str()).map(String::from),
        pane_title: pane.and_then(|p| p["title"].as_str()).map(String::from),
    }
}

/// Resolve `target` (already tmux-topology-space) to a materialised TUIC
/// session id, materialising a still-virtual pane on demand. Returns `None`
/// only when the target doesn't resolve to any pane in this label's
/// topology at all — callers fall back to the legacy name/uuid resolver.
fn resolve_and_materialize(
    backend: &dyn TuicBackend,
    label: &str,
    topology: &Value,
    target_str: &str,
) -> Option<Result<String, String>> {
    let target = parse_target(target_str);
    let pane = resolve_pane(topology, &target)?;
    let pane_id = pane["id"].as_str()?.to_string();
    if let Some(id) = pane["tuic_session_id"].as_str() {
        return Some(Ok(id.to_string()));
    }
    let cwd = pane["cwd"].as_str().map(String::from);
    Some(backend.materialize_pane(label, &pane_id, cwd.as_deref()))
}

/// Fetch topology fresh and resolve `target` down to a pane id, or a
/// ready-to-return `Outcome::err`. Shared by `SelectPane` and `KillPane`,
/// which differ only in what they do once they have the id.
fn resolve_pane_id_or_error(
    backend: &dyn TuicBackend,
    label: &str,
    target: &str,
) -> Result<String, Outcome> {
    let topology = backend.get_topology(label).map_err(Outcome::err)?;
    let parsed = parse_target(target);
    resolve_pane(&topology, &parsed)
        .and_then(|p| p["id"].as_str())
        .map(String::from)
        .ok_or_else(|| Outcome::err(format!("no pane found matching '{target}'")))
}

pub(crate) fn execute(
    op: TmuxOp,
    globals: &super::args::GlobalOpts,
    backend: &dyn TuicBackend,
) -> Outcome {
    let label = globals.label();
    match op {
        TmuxOp::Version => Outcome::ok_line("tmux 3.4"),
        TmuxOp::Bare => Outcome::from_dispatch(backend.dispatch_legacy(Command::New {
            name: None,
            repo: None,
        })),
        TmuxOp::ListSessions => {
            Outcome::from_dispatch(backend.dispatch_legacy(Command::Ls { json: false }))
        }
        TmuxOp::CapturePane { target, lines } => {
            Outcome::from_dispatch(backend.dispatch_legacy(Command::Capture {
                target: target.unwrap_or_default(),
                format: "text".to_string(),
                lines,
            }))
        }
        TmuxOp::AttachSession => {
            let _ = crate::open_deep_link("tuic://focus");
            Outcome::ok()
        }
        TmuxOp::KillServer => {
            // Scoped to THIS server (this `-L`/`-S` label) only — matching
            // real tmux semantics, where `tmux -L a kill-server` never
            // touches a session on `-L b`, let alone the user's own
            // manually-opened tabs. The previous implementation closed
            // EVERY TUIC session app-wide via an unscoped `list_sessions()`
            // and wiped topology for every label: a swarm under one label
            // running routine `kill-server` cleanup could nuke a
            // concurrent swarm's live sessions, or the user's own tabs.
            if let Ok(topology) = backend.get_topology(&label)
                && let Some(sessions) = topology["sessions"].as_array()
            {
                let session_ids: Vec<String> = sessions
                    .iter()
                    .filter_map(|s| s["id"].as_str().map(String::from))
                    .collect();
                for sid in session_ids {
                    let _ = backend.delete_tmux_session(&label, &sid);
                }
            }
            Outcome::ok()
        }
        TmuxOp::ResizePane { target, x, y } => {
            if x.is_none() && y.is_none() {
                // `-Z` alone (or no dimensions at all): a real resize needs
                // real numbers, and layout doesn't apply to TUIC tabs anyway.
                return Outcome::ok();
            }
            let size = format!("{}x{}", x.unwrap_or(80), y.unwrap_or(24));
            Outcome::from_dispatch(backend.dispatch_legacy(Command::Resize {
                target: target.unwrap_or_default(),
                size,
            }))
        }
        TmuxOp::HasSession { target } => {
            let target = target.unwrap_or_default();
            if target.is_empty() {
                return Outcome::exit_only(1);
            }
            if let Ok(topology) = backend.get_topology(&label) {
                let parsed = parse_target(&target);
                if resolve_session(&topology, &parsed).is_some() {
                    return Outcome::exit_only(0);
                }
            }
            match crate::resolve_session_id(&target) {
                Ok(_) => Outcome::exit_only(0),
                Err(_) => Outcome::exit_only(1),
            }
        }
        TmuxOp::KillSession { target } => {
            let target = target.unwrap_or_default();
            if target.is_empty() {
                return Outcome::err("missing -t");
            }
            let topology = backend.get_topology(&label).ok();
            let session_id = topology.as_ref().and_then(|t| {
                let parsed = parse_target(&target);
                resolve_session(t, &parsed)
                    .and_then(|s| s["id"].as_str())
                    .map(String::from)
            });
            if let Some(id) = session_id {
                return match backend.delete_tmux_session(&label, &id) {
                    Ok(()) => Outcome::ok(),
                    Err(e) => Outcome::err(e),
                };
            }
            Outcome::from_dispatch(backend.dispatch_legacy(Command::Kill { target }))
        }
        TmuxOp::SendKeys { target, keys } => {
            let target = target.unwrap_or_default();
            if let Ok(topology) = backend.get_topology(&label)
                && let Some(result) = resolve_and_materialize(backend, &label, &topology, &target)
            {
                return match result.and_then(|id| backend.write(&id, &crate::translate_keys(&keys)))
                {
                    Ok(()) => Outcome::ok(),
                    Err(e) => Outcome::err(e),
                };
            }
            Outcome::from_dispatch(backend.dispatch_legacy(Command::Send { target, keys }))
        }
        TmuxOp::DisplayMessage { target, format } => {
            let topology = backend.get_topology(&label).unwrap_or(Value::Null);
            let parsed = target.as_deref().map(parse_target);
            let (session_name, window, pane) = match &parsed {
                Some(t) => (
                    resolve_session(&topology, t).and_then(|s| s["name"].as_str()),
                    resolve_window(&topology, t),
                    resolve_pane(&topology, t),
                ),
                None => (
                    topology["sessions"]
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|s| s["name"].as_str()),
                    None,
                    None,
                ),
            };
            let ctx = ctx_for(session_name, window, pane);
            Outcome::ok_line(render_format(&format, &ctx))
        }
        TmuxOp::SelectPane { target, title } => {
            let target = target.unwrap_or_default();
            let pane_id = match resolve_pane_id_or_error(backend, &label, &target) {
                Ok(id) => id,
                Err(outcome) => return outcome,
            };
            match backend.rename_pane(&label, &pane_id, title.as_deref()) {
                Ok(()) => Outcome::ok(),
                Err(e) => Outcome::err(e),
            }
        }
        TmuxOp::ListPanes { target, format } => {
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let parsed = target.as_deref().map(parse_target);
            let window = match &parsed {
                Some(t) => resolve_window(&topology, t),
                None => topology["sessions"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|s| s["windows"].as_array())
                    .and_then(|w| w.first()),
            };
            let Some(window) = window else {
                return Outcome::err("no such window");
            };
            let fmt = format.as_deref().unwrap_or("#{pane_id}");
            // Resolve the OWNING session for this window specifically — not
            // just the topology's first session, which is wrong the moment a
            // label has more than one (a latent bug caught by testing this
            // arm directly rather than only through the single-session
            // swarm flow, where it happened to be invisible).
            let session_name = match &parsed {
                Some(t) => resolve_session(&topology, t).and_then(|s| s["name"].as_str()),
                None => topology["sessions"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|s| s["name"].as_str()),
            };
            let lines = window["panes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|pane| render_format(fmt, &ctx_for(session_name, Some(window), Some(pane))))
                .collect();
            Outcome {
                stdout: lines,
                stderr: vec![],
                exit: 0,
            }
        }
        TmuxOp::ListWindows { target, format } => {
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let session = match target.as_deref().map(parse_target) {
                Some(t) => resolve_session(&topology, &t),
                None => topology["sessions"].as_array().and_then(|a| a.first()),
            };
            let Some(session) = session else {
                return Outcome::err("no such session");
            };
            let fmt = format.as_deref().unwrap_or("#{window_name}");
            let session_name = session["name"].as_str();
            let lines = session["windows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|window| render_format(fmt, &ctx_for(session_name, Some(window), None)))
                .collect();
            Outcome {
                stdout: lines,
                stderr: vec![],
                exit: 0,
            }
        }
        TmuxOp::KillPane { target } => {
            let target = target.unwrap_or_default();
            let pane_id = match resolve_pane_id_or_error(backend, &label, &target) {
                Ok(id) => id,
                Err(outcome) => return outcome,
            };
            match backend.kill_pane(&label, &pane_id) {
                Ok(()) => Outcome::ok(),
                Err(e) => Outcome::err(e),
            }
        }
        TmuxOp::NewSession {
            session_name,
            window_name,
            cwd,
            detached: _,
            print,
            format,
            command: _,
        } => {
            if !print {
                // Legacy path: byte-identical to today's behavior for
                // `tuic alias` users who never pass -P (which Claude Code's
                // swarm backend always does). `repo` is this path's cwd.
                // Deliberately NOT resolve_cwd()'d — this path's existing
                // `None`-means-app-default behavior predates the swarm
                // path and must stay byte-identical for it.
                return Outcome::from_dispatch(backend.dispatch_legacy(Command::New {
                    name: session_name,
                    repo: cwd,
                }));
            }
            let name = session_name.unwrap_or_else(|| "0".to_string());
            let cwd = resolve_cwd(cwd, None);
            let created = match backend.create_tmux_session(
                &label,
                &name,
                window_name.as_deref(),
                cwd.as_deref(),
            ) {
                Ok(v) => v,
                Err(e) => return Outcome::err(e),
            };
            let ctx = FormatCtx {
                session_name: Some(name),
                window_id: created["window_id"].as_str().map(String::from),
                window_name,
                pane_id: created["pane_id"].as_str().map(String::from),
                pane_title: None,
            };
            Outcome::ok_line(render_format(
                format.as_deref().unwrap_or("#{session_name}"),
                &ctx,
            ))
        }
        TmuxOp::NewWindow {
            target,
            name,
            cwd,
            print,
            format,
            command: _,
        } => {
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let session_id = target
                .as_deref()
                .map(parse_target)
                .and_then(|t| resolve_session(&topology, &t))
                .and_then(|s| s["id"].as_str());
            let Some(session_id) = session_id else {
                return Outcome::err(format!(
                    "no such session: '{}'",
                    target.as_deref().unwrap_or("")
                ));
            };
            let inherited = topology_cwd_for_session(&topology, session_id);
            let cwd = resolve_cwd(cwd, inherited);
            let created = match backend.create_tmux_window(
                &label,
                session_id,
                name.as_deref(),
                cwd.as_deref(),
            ) {
                Ok(v) => v,
                Err(e) => return Outcome::err(e),
            };
            if !print {
                return Outcome::ok();
            }
            let ctx = FormatCtx {
                session_name: None,
                window_id: created["window_id"].as_str().map(String::from),
                window_name: name,
                pane_id: created["pane_id"].as_str().map(String::from),
                pane_title: None,
            };
            Outcome::ok_line(render_format(
                format.as_deref().unwrap_or("#{window_id}"),
                &ctx,
            ))
        }
        TmuxOp::SplitWindow {
            target,
            cwd,
            print,
            format,
            command: _,
        } => {
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let window_id = target
                .as_deref()
                .map(parse_target)
                .and_then(|t| resolve_window(&topology, &t))
                .and_then(|w| w["id"].as_str());
            let Some(window_id) = window_id else {
                return Outcome::err(format!(
                    "no such window: '{}'",
                    target.as_deref().unwrap_or("")
                ));
            };
            // The trailing command on the swarm path is always the
            // placeholder `cat` — the real command arrives later via
            // respawn-pane, so it is intentionally never written here.
            let inherited = topology_cwd_for_window(&topology, window_id);
            let cwd = resolve_cwd(cwd, inherited);
            let created = match backend.create_tmux_pane(&label, window_id, cwd.as_deref()) {
                Ok(v) => v,
                Err(e) => return Outcome::err(e),
            };
            if !print {
                return Outcome::ok();
            }
            let ctx = FormatCtx {
                session_name: None,
                window_id: Some(window_id.to_string()),
                window_name: None,
                pane_id: created["pane_id"].as_str().map(String::from),
                pane_title: None,
            };
            Outcome::ok_line(render_format(
                format.as_deref().unwrap_or("#{pane_id}"),
                &ctx,
            ))
        }
        TmuxOp::RespawnPane {
            target,
            kill,
            command,
        } => {
            let target = target.unwrap_or_default();
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let parsed = parse_target(&target);
            let Some(pane) = resolve_pane(&topology, &parsed) else {
                return Outcome::err(format!("no pane found matching '{target}'"));
            };
            let pane_id = pane["id"].as_str().unwrap_or_default().to_string();
            let cwd = pane["cwd"].as_str().map(String::from);
            // Whether *this* pane already had a live PTY before this call —
            // e.g. one `split-window` eagerly materialised. Only in that case
            // is there an actual foreground process for `-k` to interrupt.
            let was_already_materialized = pane["tuic_session_id"].as_str().is_some();
            // `Some(true)`: the shell itself owns the foreground, so there is
            // no job for `-k` to interrupt — and a ^C would land on the
            // shell's own startup instead (a slow `.zshrc.d`, or direnv
            // evaluating a slow `.envrc` from its precmd hook, which the
            // ^C kills: `direnv: error signal: killed`, leaving the launched
            // agent with none of the project's env). `None` means the app
            // could not tell (an older app, or no foreground process
            // visible): keep the historical behavior rather than guess.
            let foreground_is_shell = pane["foreground_is_shell"].as_bool();

            // `-k` interrupts whatever job is running (real tmux's respawn-pane
            // always kills the pane's process first) before delivering the
            // command — but only a real foreground job, never the bare shell
            // (see `foreground_is_shell` above). The command line is never
            // sent through `translate_keys`, since it may itself contain a
            // token spelled `Enter`/`Space`/`Tab`.
            //
            // The command text and the submitting Enter are sent as TWO
            // separate writes with a gap between them, matching
            // `cmd_agent`'s `AgentAction::Type` framing (`main.rs`) and the
            // app-side `write_agent_command_to_pty`/`INJECT_ENTER_GAP`
            // contract (`pty.rs`) — a raw-mode Ink TUI (the exact target of
            // this arm: a freshly spawned teammate agent) treats a combined
            // `text\r` in one write as an unsubmitted prefill, not a
            // submitted command. Sending it as one write here would leave
            // every teammate's launch command typed but never launched.
            //
            // Up to two attempts. Confirmed live (2026-09-03, see
            // tmux-shim.html): a pane materialised for the first time by
            // THIS call can have its freshly-spawned PTY die (app log:
            // "Session closed: process exited") within single-digit
            // milliseconds of creation — before this call ever writes to
            // it — so the very first write can fail against a session id
            // that is already gone. `materialize_pane` re-runs the app's
            // `reconcile()` against live sessions before its idempotent
            // early-return, so a dead id from attempt 1 is detected and
            // cleared before attempt 2 — the retry spawns a genuinely fresh
            // PTY rather than handing back the same dead id twice. Never
            // send `-k`'s kill byte on a pane THIS call just (re)materialised
            // — attempt 1 has nothing to interrupt if it was virtual before
            // this call, and attempt 2 is by construction a brand-new PTY
            // either way.
            let mut last_err = String::new();
            let mut delivered: Option<String> = None;
            for attempt in 0..2 {
                let tuic_id = match backend.materialize_pane(&label, &pane_id, cwd.as_deref()) {
                    Ok(id) => id,
                    Err(e) => return Outcome::err(e),
                };
                let mut payload = String::new();
                if kill
                    && was_already_materialized
                    && attempt == 0
                    && foreground_is_shell != Some(true)
                {
                    payload.push('\x03');
                }
                payload.push_str(&command.join(" "));
                match backend.write(&tuic_id, &payload) {
                    Ok(()) => {
                        delivered = Some(tuic_id);
                        break;
                    }
                    Err(e) => last_err = e,
                }
            }
            let Some(tuic_id) = delivered else {
                return Outcome::err(last_err);
            };
            std::thread::sleep(std::time::Duration::from_millis(100));
            match backend.write(&tuic_id, "\r") {
                Ok(()) => Outcome::ok(),
                Err(e) => Outcome::err(e),
            }
        }
        TmuxOp::SetOption {
            target,
            scope_window: _,
            name,
            value,
        } => {
            // Only the three color options carry anything TUIC can act on
            // (see `resolve_tmux_color` app-side) — every other option name
            // (`remain-on-exit`, `pane-border-format`, `pane-border-status`,
            // a general `tuic alias` user's own arbitrary option) stays a
            // pure local no-op with NO backend call at all, exactly as it
            // behaved when this whole subcommand was a blanket `Noop`. This
            // matters, not just for efficiency: it means `set-option` for
            // an irrelevant option name still succeeds even when
            // TUICommander isn't running, same as before this variant
            // existed — only the three real color options now require a
            // live instance.
            const COLOR_OPTIONS: &[&str] = &[
                "window-style",
                "pane-border-style",
                "pane-active-border-style",
            ];
            if !COLOR_OPTIONS.contains(&name.as_str()) {
                return Outcome::ok();
            }
            let Some(target) = target else {
                // No -t on a color option (e.g. a hypothetical `-g` global
                // style): nothing to color. Same "harmless no-op" treatment.
                return Outcome::ok();
            };
            let pane_id = match resolve_pane_id_or_error(backend, &label, &target) {
                Ok(id) => id,
                Err(outcome) => return outcome,
            };
            match backend.set_pane_accent_color(&label, &pane_id, &value) {
                Ok(()) => Outcome::ok(),
                Err(e) => Outcome::err(e),
            }
        }
        TmuxOp::SelectLayout { target, layout } => {
            // Only `tiled` (the sole layout reachable from TUIC's
            // environment — see `tmux-swarm-shim.md`) triggers a real
            // request; `main-vertical` is built alongside for near-zero
            // extra cost even though it's unreachable today. Anything else
            // (or no layout name at all) is a pure local no-op, same
            // reasoning as `SetOption` above — no backend call, no
            // dependency on the app being reachable.
            let is_real_layout = matches!(layout.as_deref(), Some("tiled") | Some("main-vertical"));
            if !is_real_layout {
                return Outcome::ok();
            }
            let layout = layout.unwrap_or_default();
            let topology = match backend.get_topology(&label) {
                Ok(t) => t,
                Err(e) => return Outcome::err(e),
            };
            let window_id = target
                .as_deref()
                .map(parse_target)
                .and_then(|t| resolve_window(&topology, &t))
                .and_then(|w| w["id"].as_str());
            let Some(window_id) = window_id else {
                return Outcome::err(format!(
                    "no such window: '{}'",
                    target.as_deref().unwrap_or("")
                ));
            };
            match backend.request_window_layout(&label, window_id, &layout) {
                Ok(()) => Outcome::ok(),
                Err(e) => Outcome::err(e),
            }
        }
        TmuxOp::Noop(_) => Outcome::ok(),
        TmuxOp::Unknown(name, args) => {
            // Logged by the caller (tmux_compat's wrapper) before this
            // returns — see mod.rs. Still an honest failure: an unhandled
            // subcommand must not look like success to a caller parsing
            // stdout/exit code.
            let _ = args;
            Outcome::err(format!("unknown command '{name}'"))
        }
    }
}

#[cfg(test)]
mod resolve_cwd_tests {
    use super::{fallback_cwd, resolve_cwd, topology_cwd_for_session, topology_cwd_for_window};
    use serde_json::json;

    const ENV_VARS: [&str; 2] = ["TUIC_WORKTREE_PATH", "TUIC_MAIN_REPO_PATH"];

    /// Ensures `TUIC_WORKTREE_PATH`/`TUIC_MAIN_REPO_PATH` are absent for the
    /// duration of a test and restored afterward. This repo's own dev/agent
    /// shells are routinely launched FROM a real TUIC-spawned terminal,
    /// which sets these exact vars ambiently (see this codebase's own agent
    /// memory on ambient TUIC_* env leaking into tests) — without this
    /// guard, `resolve_cwd`'s new env-preferring behavior would make these
    /// tests non-deterministic depending on whatever shell `cargo test`/
    /// `cargo nextest run` happens to be invoked from. Also serializes
    /// mutation of this process-global state across tests, matching this
    /// file's existing `$TUIC_SOCKET` precedent (see
    /// `ipc_backend_pane_id_url_encoding_tests`).
    struct EnvVarGuard {
        saved: Vec<(&'static str, Option<String>)>,
    }

    impl EnvVarGuard {
        fn scrub() -> Self {
            let saved = ENV_VARS
                .iter()
                .map(|&k| (k, std::env::var(k).ok()))
                .collect();
            for &k in &ENV_VARS {
                unsafe { std::env::remove_var(k) };
            }
            Self { saved }
        }
    }

    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            for (k, v) in &self.saved {
                match v {
                    Some(val) => unsafe { std::env::set_var(k, val) },
                    None => unsafe { std::env::remove_var(k) },
                }
            }
        }
    }

    #[test]
    #[serial_test::serial]
    fn explicit_cwd_wins_over_the_fallback() {
        let _guard = EnvVarGuard::scrub();
        assert_eq!(
            resolve_cwd(Some("/explicit/path".to_string()), Some("/inherited/path")),
            Some("/explicit/path".to_string())
        );
    }

    #[test]
    #[serial_test::serial]
    fn inherited_cwd_is_used_when_there_is_no_explicit_value() {
        // Each `tmux` subcommand is its own OS subprocess, so inheriting from
        // topology guarantees every pane in one swarm shares the cwd the first
        // pane resolved.
        let _guard = EnvVarGuard::scrub();
        assert_eq!(
            resolve_cwd(None, Some("/inherited/path")),
            Some("/inherited/path".to_string())
        );
    }

    #[test]
    #[serial_test::serial]
    fn with_neither_explicit_nor_inherited_the_server_decides() {
        // `None` makes the backend send `cwd_session_id` + `fallback_cwd`, so
        // the server can prefer the calling session's live cwd.
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "/from/env") };
        assert_eq!(resolve_cwd(None, None), None);
    }

    // Batch 34 review: a split from a pane created with an explicit `-c`
    // inherits that pane's cwd; the spawn-time env root used to override it.
    #[test]
    #[serial_test::serial]
    fn an_inherited_cwd_wins_over_the_env_repo_root() {
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "/from/env") };
        assert_eq!(
            resolve_cwd(None, Some("/explicit/-c/pane")),
            Some("/explicit/-c/pane".to_string())
        );
    }

    #[test]
    #[serial_test::serial]
    fn explicit_cwd_still_wins_over_env_repo_path() {
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "/from/env") };
        assert_eq!(
            resolve_cwd(Some("/explicit/path".to_string()), None),
            Some("/explicit/path".to_string())
        );
    }

    #[test]
    #[serial_test::serial]
    fn fallback_prefers_the_env_worktree_root_then_the_main_repo() {
        // A linked worktree's own TUIC_MAIN_REPO_PATH deliberately points at
        // the main checkout, not itself (script_env.rs) — TUIC_WORKTREE_PATH
        // is the one that names where this session actually lives.
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "/main/checkout") };
        assert_eq!(fallback_cwd(), Some("/main/checkout".to_string()));
        unsafe { std::env::set_var("TUIC_WORKTREE_PATH", "/worktree/root") };
        assert_eq!(fallback_cwd(), Some("/worktree/root".to_string()));
    }

    #[test]
    #[serial_test::serial]
    fn a_transient_cd_does_not_affect_the_env_fallback() {
        // The live 2026-09-23 bug: the calling agent's shell had `cd`'d to an
        // unrelated directory for a one-off script when `tmux new-session`
        // fired, and current_dir() faithfully reported it. The spawn-time env
        // root must beat the live process cwd in the fallback.
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "/the/real/repo") };
        let live_cwd = std::env::current_dir()
            .expect("current_dir must resolve in a test process")
            .to_string_lossy()
            .into_owned();
        assert_ne!(
            live_cwd, "/the/real/repo",
            "test process cwd must not coincidentally match, or this test proves nothing"
        );
        assert_eq!(fallback_cwd(), Some("/the/real/repo".to_string()));
    }

    #[test]
    #[serial_test::serial]
    fn without_env_the_fallback_is_the_calling_processs_own_current_dir() {
        // Real tmux defaults to the calling client's own directory when -c is
        // absent; a pane with no cwd at all would spawn wherever the app
        // process runs (a live 2026-09-04 swarm landed under an unrelated repo).
        let _guard = EnvVarGuard::scrub();
        let expected = std::env::current_dir()
            .expect("current_dir must resolve in a test process")
            .to_string_lossy()
            .into_owned();
        assert_eq!(fallback_cwd(), Some(expected));
    }

    #[test]
    #[serial_test::serial]
    fn empty_env_var_is_treated_as_absent() {
        let _guard = EnvVarGuard::scrub();
        unsafe { std::env::set_var("TUIC_MAIN_REPO_PATH", "") };
        let expected = std::env::current_dir()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(fallback_cwd(), Some(expected));
    }

    #[test]
    fn topology_cwd_for_session_finds_the_first_panes_cwd_across_windows() {
        let topology = json!({
            "sessions": [{
                "id": "$0",
                "windows": [
                    { "id": "@0", "panes": [{ "id": "%0", "cwd": null }] },
                    { "id": "@1", "panes": [{ "id": "%1", "cwd": "/repo/path" }] }
                ]
            }]
        });
        assert_eq!(
            topology_cwd_for_session(&topology, "$0"),
            Some("/repo/path")
        );
        assert_eq!(topology_cwd_for_session(&topology, "$nonexistent"), None);
    }

    #[test]
    fn topology_cwd_for_window_finds_the_first_panes_cwd() {
        let topology = json!({
            "sessions": [{
                "id": "$0",
                "windows": [
                    { "id": "@0", "panes": [{ "id": "%0", "cwd": "/repo/path" }, { "id": "%1", "cwd": "/other" }] }
                ]
            }]
        });
        assert_eq!(topology_cwd_for_window(&topology, "@0"), Some("/repo/path"));
        assert_eq!(topology_cwd_for_window(&topology, "@nonexistent"), None);
    }
}

/// Regression coverage for the missing-`urlencod(pane_id)` bug (fixed
/// alongside these tests): every `IpcBackend` method that puts a tmux pane
/// id (always `"%<number>"`) into a URL *path* segment must percent-encode
/// it first, or a two-digit id round-trips through axum's path decoder as a
/// single mangled byte and every one of these calls 404s with "pane not
/// found" — which is exactly what made `respawn-pane -k` (the call that
/// actually launches a swarm teammate's real `claude` process) silently
/// never start a single teammate past the 10th pane allocated in a label's
/// lifetime. `tmux::mod`'s `FakeBackend`-driven integration suite cannot
/// catch this class of bug at all: it never builds a URL, so it exercised
/// only `TuicBackend`'s pure dispatch logic, never `IpcBackend`'s actual HTTP
/// wire format. These tests are the only place that does.
///
/// Mirrors `ipc.rs`'s own `round_trip` test helper exactly — same
/// join-the-client-thread-don't-detach-the-server reasoning (see that
/// module's doc comment), same reason every test here needs
/// `#[serial_test::serial]`: `$TUIC_SOCKET` is a process-global env var.
#[cfg(all(test, unix))]
mod ipc_backend_pane_id_url_encoding_tests {
    use super::{IpcBackend, TuicBackend};
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    /// Runs `call` against a real `IpcBackend`, capturing the raw HTTP
    /// request it actually sends over the wire, and answers it with a fixed
    /// 200 response whose body is valid enough for every caller in this
    /// module (`{"ok":true,"tuic_session_id":"s1"}` covers both the
    /// `Result<(), _>` callers, which ignore the body, and
    /// `materialize_pane`, which needs `tuic_session_id`).
    fn capture_request<T: Send + 'static>(
        call: impl FnOnce() -> T + Send + 'static,
    ) -> (String, T) {
        let dir = crate::short_socket_tempdir();
        let sock_path = dir.path().join("mcp.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();
        unsafe {
            std::env::set_var("TUIC_SOCKET", &sock_path);
        }
        let client = std::thread::spawn(call);

        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).into_owned();

        let body = r#"{"ok":true,"tuic_session_id":"s1"}"#;
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .unwrap();
        stream.flush().unwrap();
        drop(stream);

        (request, client.join().unwrap())
    }

    /// The request line only — enough to assert method + exact path, without
    /// coupling the test to header ordering/casing.
    fn request_line(raw: &str) -> &str {
        raw.lines().next().unwrap_or_default()
    }

    #[test]
    #[serial_test::serial]
    fn materialize_pane_percent_encodes_a_two_digit_pane_id() {
        let (raw, result) =
            capture_request(|| IpcBackend.materialize_pane("claude-swarm-1", "%13", None));
        assert_eq!(
            request_line(&raw),
            "POST /tmux/panes/%2513/materialize?label=claude-swarm-1 HTTP/1.1"
        );
        assert_eq!(result, Ok("s1".to_string()));
    }

    /// The JSON body only (everything after the blank line ending the
    /// headers). `capture_request` reads the whole small request in one
    /// `read`, so the body is present in the captured bytes.
    fn request_body(raw: &str) -> &str {
        raw.split_once("\r\n\r\n")
            .map(|(_, b)| b)
            .unwrap_or_default()
    }

    /// Runs `call` with `$TUIC_SESSION` set to a sentinel, restoring it after,
    /// so the body tests below can prove the shim does NOT forward the calling
    /// terminal's own id today (ambient `TUIC_SESSION` is routinely set when
    /// `cargo test` runs from a real TUIC terminal).
    fn with_tuic_session<T>(value: &str, f: impl FnOnce() -> T) -> T {
        let saved = std::env::var("TUIC_SESSION").ok();
        unsafe { std::env::set_var("TUIC_SESSION", value) };
        let out = f();
        match saved {
            Some(v) => unsafe { std::env::set_var("TUIC_SESSION", v) },
            None => unsafe { std::env::remove_var("TUIC_SESSION") },
        }
        out
    }

    /// Runs `f` with `TUIC_SESSION` unset (restoring it afterwards).
    fn without_tuic_session<T>(f: impl FnOnce() -> T) -> T {
        let saved = std::env::var("TUIC_SESSION").ok();
        unsafe { std::env::remove_var("TUIC_SESSION") };
        let out = f();
        if let Some(v) = saved {
            unsafe { std::env::set_var("TUIC_SESSION", v) };
        }
        out
    }

    #[test]
    #[serial_test::serial]
    fn create_tmux_pane_posts_label_window_id_cwd_and_the_callers_origin_session() {
        // The shim runs inside the lead's PTY; its own `TUIC_SESSION` is sent so
        // the server can tie the teammate's terminal back to its lead.
        let (raw, result) = with_tuic_session("sentinel-lead-session", || {
            capture_request(|| IpcBackend.create_tmux_pane("claude-swarm-7", "@0", Some("/repo")))
        });
        assert_eq!(request_line(&raw), "POST /tmux/panes HTTP/1.1");
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "label": "claude-swarm-7", "window_id": "@0", "cwd": "/repo",
                "origin_session_id": "sentinel-lead-session"
            })
        );
        // The mock answers `{"ok":true,"tuic_session_id":"s1"}`; the trait
        // returns the parsed JSON object untouched.
        assert_eq!(result.unwrap()["tuic_session_id"], "s1");
    }

    #[test]
    fn pane_materialize_timeout_exceeds_the_servers_readiness_bound_and_default_timeout() {
        // Regression: create_tmux_pane used the 3s default and timed out (EAGAIN,
        // os error 35) while the server was still waiting on the shell prompt.
        assert!(super::PANE_MATERIALIZE_TIMEOUT > std::time::Duration::from_secs(60));
    }

    #[test]
    #[serial_test::serial]
    fn create_tmux_pane_with_no_cwd_and_no_tuic_session_posts_explicit_nulls() {
        let (raw, _) = without_tuic_session(|| {
            capture_request(|| IpcBackend.create_tmux_pane("default", "@3", None))
        });
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        // No cwd: the server resolves it (the caller's live session cwd, here
        // none, then `fallback_cwd`).
        assert_eq!(
            body,
            serde_json::json!({
                "label": "default", "window_id": "@3", "cwd": null, "origin_session_id": null,
                "cwd_session_id": null, "fallback_cwd": super::fallback_cwd(),
            })
        );
    }

    #[test]
    #[serial_test::serial]
    fn an_empty_tuic_session_is_sent_as_null_not_as_an_empty_string() {
        let (raw, _) = with_tuic_session("", || {
            capture_request(|| IpcBackend.create_tmux_pane("default", "@3", Some("/r")))
        });
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(body["origin_session_id"], serde_json::Value::Null);
    }

    #[test]
    #[serial_test::serial]
    fn materialize_pane_posts_cwd_and_origin_in_the_body_and_the_label_in_the_query() {
        let (raw, _) = with_tuic_session("sentinel-lead-session", || {
            capture_request(|| IpcBackend.materialize_pane("claude-swarm-7", "%2", Some("/repo")))
        });
        assert_eq!(
            request_line(&raw),
            "POST /tmux/panes/%252/materialize?label=claude-swarm-7 HTTP/1.1"
        );
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({ "cwd": "/repo", "origin_session_id": "sentinel-lead-session" })
        );
    }

    #[test]
    #[serial_test::serial]
    fn create_tmux_window_and_session_post_bodies_carry_no_origin_session() {
        let (raw, _) = with_tuic_session("sentinel-lead-session", || {
            capture_request(|| {
                IpcBackend.create_tmux_window("claude-swarm-7", "$0", Some("w"), Some("/repo"))
            })
        });
        assert_eq!(request_line(&raw), "POST /tmux/windows HTTP/1.1");
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "label": "claude-swarm-7", "session_id": "$0", "name": "w", "cwd": "/repo"
            })
        );
        assert!(!raw.contains("sentinel-lead-session"));
    }

    // Batch 34 review: with no `-c` and nothing to inherit, the server must be
    // able to use the calling session's LIVE cwd before the env root.
    #[test]
    #[serial_test::serial]
    fn a_session_or_window_with_no_cwd_names_the_calling_session_and_a_fallback() {
        let (raw, _) = with_tuic_session("sentinel-lead-session", || {
            capture_request(|| IpcBackend.create_tmux_session("claude-swarm-7", "s", None, None))
        });
        assert_eq!(request_line(&raw), "POST /tmux/sessions HTTP/1.1");
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(body["cwd"], serde_json::Value::Null);
        assert_eq!(body["cwd_session_id"], "sentinel-lead-session");
        assert_eq!(
            body["fallback_cwd"],
            serde_json::json!(super::fallback_cwd())
        );

        let (raw, _) = with_tuic_session("sentinel-lead-session", || {
            capture_request(|| IpcBackend.create_tmux_window("claude-swarm-7", "$0", None, None))
        });
        let body: serde_json::Value = serde_json::from_str(request_body(&raw)).unwrap();
        assert_eq!(body["cwd_session_id"], "sentinel-lead-session");
        assert!(body["fallback_cwd"].is_string());
    }

    #[test]
    #[serial_test::serial]
    fn rename_pane_percent_encodes_a_two_digit_pane_id() {
        let (raw, result) =
            capture_request(|| IpcBackend.rename_pane("claude-swarm-1", "%14", Some("title")));
        assert_eq!(
            request_line(&raw),
            "PUT /tmux/panes/%2514?label=claude-swarm-1 HTTP/1.1"
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    #[serial_test::serial]
    fn kill_pane_percent_encodes_a_two_digit_pane_id() {
        let (raw, result) = capture_request(|| IpcBackend.kill_pane("claude-swarm-1", "%15"));
        assert_eq!(
            request_line(&raw),
            "DELETE /tmux/panes/%2515?label=claude-swarm-1 HTTP/1.1"
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    #[serial_test::serial]
    fn set_pane_accent_color_percent_encodes_a_two_digit_pane_id() {
        let (raw, result) = capture_request(|| {
            IpcBackend.set_pane_accent_color("claude-swarm-1", "%16", "fg=yellow")
        });
        assert_eq!(
            request_line(&raw),
            "PUT /tmux/panes/%2516/accent-color?label=claude-swarm-1 HTTP/1.1"
        );
        assert_eq!(result, Ok(()));
    }
}
