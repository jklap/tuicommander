//! Native-agent hook command generation (emit side of hook-based agent state).
//!
//! Each supported agent (Claude, Antigravity, …) drives its busy/idle/awaiting state
//! by running a small shell hook that invokes the `tuic-hook` sidecar, which
//! delivers `OSC 7770;state=…` through TUIC's local socket (`POST /sessions/<id>/hook`,
//! #2749-bee7), falling back to its controlling tty — Claude also drives
//! `OSC 7770;toolfail=…` on failure-path hook events (`PostToolUseFailure`/
//! `StopFailure`) to flag the turn-level command block's exit code (see
//! `state.rs::turn_error_flags`), plus free-text metadata verbs
//! (`ccsession`/`cwd`/`transcript`/`tool`/`notify`) extracted from the hook's
//! stdin JSON. This module generates those hook commands and the per-agent
//! event→state maps the installer (see `agent_hook_installer`) writes into
//! the agent's settings file, and that `agent_hook_launch` writes into the
//! launch-scoped `agent-hooks/claude.json`.
//!
//! **The wire contract.** Every registration is a [`HookSpec`] carrying both
//! the argv passed to `tuic-hook` and the exact OSC 7770 sequence that fire
//! must produce (`wire`) — the state vocabulary the receiving side
//! (`pty.rs::handle_tuic_state`) understands: `prompt` on the submit-prompt
//! hooks (busy plus "the user submitted a prompt on this row", #1388 — a
//! tool call's `busy` must never be mistaken for it), `awaiting`/`busy` paired
//! for MCP elicitation, `idle` at turn end, `toolfail` before `state` on the
//! failure paths. `golden_wire_output::every_spec_emits_exactly_its_wire_contract`
//! runs the real binary for every spec and holds it to `wire`.
//!
//! For Claude, most of that behavior is not baked into argv at all:
//! `tuic-hook` derives what to emit from the hook payload's own
//! `hook_event_name` field (see `crates/tuic-hook/src/main.rs`'s
//! `DERIVATIONS` table), so a Claude spec only needs an explicit flag where
//! an entry's meaning diverges from the bare event — e.g. the narrow
//! `PreToolUse` matcher meaning "awaiting" rather than the event's default
//! "busy". Antigravity/Codex still pass `--state` explicitly, since their
//! hooks haven't been verified to send `hook_event_name` in the same shape.
//!
//! **Receipts.** A spec that forwards a raw-stdin receipt (`claude-hook`,
//! `grok-hook`, `codex-tool`, see [`Receipt`]) runs the sidecar with
//! `--receipt <kind>` on desktop builds: it forwards the raw stdin as the
//! receipt frames, then its `wire` (plus the metadata scrapes). Builds without
//! the sidecar generate the self-contained shell receipt command instead.
//!
//! **Builds without the sidecar.** Only desktop builds bundle `tuic-hook`
//! (`tauri.conf.json` `externalBin`, refreshed by `hook_binary`). The
//! headless `tuic-remote` binary ships alone but still spawns Claude with the
//! launch-scoped `--settings agent-hooks/claude.json`, so a non-desktop build
//! generates the equivalent self-contained shell one-liner from each spec's
//! `wire` instead (`ps`-resolved tty, plain `printf`) — the same bytes, minus
//! the metadata scrapes and `is_interrupt` suppression only the binary can do.
//!
//! Every generated command is inert outside TUIC (guarded on `TUIC_SESSION`
//! — in the binary flavour *twice*: once here, so the binary is never even
//! spawned outside a TUIC session, and again inside `tuic-hook` itself),
//! always exits 0, and ends in a trailing shell-comment sentinel so the
//! installer prunes only TUIC's entries and never touches user/wiz hooks.

/// Trailing shell comment marking a hook command as TUIC-owned. The installer
/// keys ownership off this — a valid comment in Claude/Antigravity/Codex command
/// fields alike.
pub(crate) const SENTINEL: &str = "# tuic-managed-hook";

/// The label Codex `/hooks` shows for a TUIC entry (its `statusMessage` field);
/// without it Codex lists the entry as "Unnamed hook" (proved live, codex 0.166.0).
pub(crate) const CODEX_HOOK_LABEL: &str = "TUICommander session";

/// A single hook registration: `(event, matcher, command)`.
/// `matcher == ""` means "all" (no tool-name filter).
pub(crate) type HookEntry = (&'static str, &'static str, String);

/// How a generated hook delivers its frames (#2632-97ef).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HookTransport {
    /// `sh` hooks: the side-channel socket post with the tty fallback.
    Posix,
    /// Native Windows, which has no `sh`, `ps` or Unix socket: the bundled
    /// `tuic.exe agent-state` posts over the named pipe, with `CONOUT$` as the
    /// in-band fallback. Holds the CLI path.
    Cli(String),
}

impl HookTransport {
    /// This host's transport; `None` when generated hooks cannot run here
    /// (native Windows without a usable bundled CLI).
    pub(crate) fn host() -> Option<Self> {
        if !cfg!(windows) {
            return Some(Self::Posix);
        }
        static CLI: std::sync::OnceLock<Option<HookTransport>> = std::sync::OnceLock::new();
        CLI.get_or_init(|| {
            let exe = std::env::current_exe().ok()?;
            let cli = exe.parent()?.join("tuic.exe");
            cli.is_file().then(|| Self::windows_cli(&cli)).flatten()
        })
        .clone()
    }

    /// The Windows transport for the CLI at `cli`, or `None` when its path
    /// cannot be quoted the same way for `cmd`, `sh` and `bash`: inside double
    /// quotes `cmd` expands `%` (and `!`), and `sh` expands `$` and backticks.
    pub(crate) fn windows_cli(cli: &std::path::Path) -> Option<Self> {
        let path = cli.to_str()?;
        (!path.contains(['"', '%', '!', '$', '`'])).then(|| Self::Cli(path.to_owned()))
    }

    /// Generated hooks need a transport; an unsupported host falls back to the
    /// POSIX shape, which nothing installs there.
    fn host_or_posix() -> Self {
        Self::host().unwrap_or(Self::Posix)
    }
}

/// Whether generated agent hooks can run on this host.
pub(crate) fn hooks_supported_on_host() -> bool {
    HookTransport::host().is_some()
}

/// `"<cli>" agent-state <args> "# tuic-managed-hook"`: the quoted path keeps
/// spaces and non-ASCII names intact in `cmd`, `sh` and `bash`; the quoted
/// sentinel is the installer's ownership mark and an argument the CLI ignores.
fn cli_command(cli: &str, args: &[&str]) -> String {
    format!("\"{cli}\" agent-state {} \"{SENTINEL}\"", args.join(" "))
}

fn state_hook(transport: &HookTransport, state: &str) -> String {
    match transport {
        HookTransport::Posix => hook_command(state),
        HookTransport::Cli(cli) => cli_command(cli, &["state", state]),
    }
}

fn claude_hook(transport: &HookTransport, state: Option<&str>) -> String {
    match transport {
        HookTransport::Posix => claude_hook_command(state),
        HookTransport::Cli(cli) => cli_command(cli, &[&["claude"][..], state.as_slice()].concat()),
    }
}

/// The raw-stdin receipt a spec forwards besides its `wire` frames (#2749-bee7):
/// the whole hook payload, base64, decoded on the Rust side for permission
/// ownership (`claude-hook`), Grok lifecycle (`grok-hook`) and Codex tool ids
/// (`codex-tool`). Receipt frames are sent ahead of every `wire` frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Receipt {
    None,
    Claude,
    Grok,
    CodexTool,
}

impl Receipt {
    /// The `tuic-hook --receipt <kind>` argument.
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    const fn kind(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Claude => Some("claude"),
            Self::Grok => Some("grok"),
            Self::CodexTool => Some("codex-tool"),
        }
    }
}

/// One hook registration and its wire contract (see the module doc).
struct HookSpec {
    event: &'static str,
    /// `""` means "all" (no tool-name filter).
    matcher: &'static str,
    /// Flags passed to `tuic-hook`; empty means fully derived from the
    /// payload's `hook_event_name`.
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    args: &'static [&'static str],
    /// The exact `(verb, payload)` sequence this fire emits for a payload
    /// carrying only `hook_event_name` — `toolfail` always first.
    #[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
    wire: &'static [(&'static str, &'static str)],
    /// Codex identity: the fire also forwards its raw stdin as a
    /// `codex-session=<TUIC_SESSION>:<base64>` frame ahead of `wire`
    /// (`tuic-hook --codex-session`, or [`codex_identity_command`]). The
    /// frame's payload is dynamic, so it is not part of `wire`.
    codex_session: bool,
    /// Raw-stdin receipt forwarded ahead of `wire` (see [`Receipt`]).
    receipt: Receipt,
}

const fn spec(
    event: &'static str,
    matcher: &'static str,
    args: &'static [&'static str],
    wire: &'static [(&'static str, &'static str)],
) -> HookSpec {
    HookSpec {
        event,
        matcher,
        args,
        wire,
        codex_session: false,
        receipt: Receipt::None,
    }
}

/// A Codex spec that also forwards the native session identity (see
/// [`HookSpec::codex_session`]).
const fn codex_identity_spec(
    event: &'static str,
    args: &'static [&'static str],
    wire: &'static [(&'static str, &'static str)],
) -> HookSpec {
    HookSpec {
        event,
        matcher: "",
        args,
        wire,
        codex_session: true,
        receipt: Receipt::None,
    }
}

/// A spec that also forwards a raw-stdin receipt (see [`Receipt`]).
const fn receipt_spec(
    event: &'static str,
    matcher: &'static str,
    args: &'static [&'static str],
    wire: &'static [(&'static str, &'static str)],
    receipt: Receipt,
) -> HookSpec {
    HookSpec {
        event,
        matcher,
        args,
        wire,
        codex_session: false,
        receipt,
    }
}

const BUSY: &[(&str, &str)] = &[("state", "busy")];
const PROMPT: &[(&str, &str)] = &[("state", "prompt")];
const AWAITING: &[(&str, &str)] = &[("state", "awaiting")];
const IDLE: &[(&str, &str)] = &[("state", "idle")];
const DERIVED: &[&str] = &[];

const NO_WIRE: &[(&str, &str)] = &[];

/// Claude hooks (tool-level). Array order matters: the broad `PreToolUse` busy
/// entry precedes the `AskUserQuestion|ExitPlanMode` awaiting entry so awaiting
/// wins for those tools.
///
/// `UserPromptSubmit` emits `prompt`, not `busy` (#1388): the scrollbar's
/// user-prompt tick is recorded from `state=prompt` alone, so sharing the
/// tool call's `busy` would tick every tool call too.
///
/// `Elicitation` covers MCP `elicitation/create` — an MCP server asking the user
/// for input mid tool call. It is NOT a tool call, so no `PreToolUse` matcher can
/// reach it, and its dialog matches none of the screen heuristics either: the
/// options render horizontally (`Accept  Decline`) instead of numbered, and the
/// footer is `Esc to cancel · ↑/↓ to navigate · …`, not `Enter to select`. Without
/// this entry the tab stays "busy" while the agent is blocked on the user.
/// `ElicitationResult` fires once the user answers and is the paired retraction —
/// awaiting is sticky, so a set with no clear latches the badge forever.
///
/// `PostToolUseFailure` derives no state — `Stop`/`StopFailure` handle the
/// transition. Deriving it (rather than the old explicit
/// `--toolfail-from-stdin`) means an unparseable payload can't be identified
/// as this event at all, so nothing is emitted; accepted because that JSON is
/// Claude Code's own generated payload, not user input. `StopFailure` emits
/// `toolfail` before `idle`, because the idle transition reads-and-clears the
/// turn's failure flag (`handle_tuic_state`).
///
/// Receipts (#2749-bee7): every event main registers with the `claude-hook`
/// receipt carries it here too — `UserPromptSubmit`, `PreToolUse`,
/// `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `Elicitation`,
/// `ElicitationResult` and the `permission_prompt` `Notification`. Those
/// entries pass `--receipt claude` to the sidecar (see the module doc).
/// Every notification is also registered as a receipt-less spec, so the
/// sidecar scrapes `notify`/`notifytype` ahead of `awaiting` and
/// `pty.rs::notification_awaiting_outcome` classifies it (an idle-timer
/// `idle_prompt` never badges).
const CLAUDE_HOOKS: &[HookSpec] = &[
    spec("SessionStart", "", DERIVED, BUSY),
    receipt_spec("UserPromptSubmit", "", DERIVED, PROMPT, Receipt::Claude),
    receipt_spec("PreToolUse", "", DERIVED, BUSY, Receipt::Claude),
    // The bare `PreToolUse` event derives "busy" (the broad entry above);
    // "awaiting" is what this matcher means specifically — a matcher policy
    // that belongs here, not baked into `tuic-hook`. Its `tool_name` scrape
    // is still derived.
    spec(
        "PreToolUse",
        "AskUserQuestion|ExitPlanMode",
        &["--state", "awaiting"],
        AWAITING,
    ),
    spec("PostToolUse", "AskUserQuestion|ExitPlanMode", DERIVED, BUSY),
    receipt_spec("PermissionRequest", "", DERIVED, NO_WIRE, Receipt::Claude),
    // Receipt only, like main: a tool finishing says nothing the receipt does not,
    // and a derived `busy` would override a permission wait it records.
    receipt_spec("PostToolUse", "", &["--no-state"], NO_WIRE, Receipt::Claude),
    receipt_spec("Elicitation", "", DERIVED, AWAITING, Receipt::Claude),
    receipt_spec("ElicitationResult", "", DERIVED, BUSY, Receipt::Claude),
    receipt_spec(
        "PostToolUseFailure",
        "",
        DERIVED,
        &[("toolfail", "1")],
        Receipt::Claude,
    ),
    // Receipt only, like main: the receipt records the permission wait, so a
    // derived `awaiting` here would duplicate it.
    receipt_spec(
        "Notification",
        "permission_prompt",
        &["--no-state"],
        NO_WIRE,
        Receipt::Claude,
    ),
    spec("Notification", "", DERIVED, AWAITING),
    spec("Stop", "", DERIVED, IDLE),
    spec(
        "StopFailure",
        "",
        DERIVED,
        &[("toolfail", "1"), ("state", "idle")],
    ),
    spec("SessionEnd", "", DERIVED, IDLE),
];

/// Antigravity CLI (`agy`) lifecycle hooks, from the hook contract embedded in
/// agy 1.5.10 (`hooks.json`: SessionStart, PreToolUse, PostToolUse,
/// PreInvocation, PostInvocation, Stop). `PreInvocation` runs before every model
/// call, so it marks the turn busy; `Stop` fires when the execution loop ends
/// (including a user cancel), so it marks idle. agy has no permission or
/// question event, so awaiting stays with the screen adapter.
///
/// agy reads each hook's stdout as a JSON result, so every POSIX command
/// answers `{}` (no steps injected, no decision) after the frame is sent
/// ([`agy_answer`]).
///
/// DEFERRED (2026-11-21) — not yet replayed against a signed-in agy: the
/// installed binary asked for a login, so the empty-result contract is taken
/// from its embedded documentation, not from a recorded turn.
const AGY_HOOKS: &[HookSpec] = &[
    spec("PreInvocation", "", &["--state", "busy"], BUSY),
    spec("Stop", "", &["--state", "idle"], IDLE),
];

/// Grok hooks (Claude-compatible JSON schema, written to our OWN file
/// `~/.grok/hooks/tuic.json`). Events recorded from Grok 1.0.70 (main 2.1.0):
/// every one forwards the `grok-hook` receipt and nothing else — the lifecycle
/// is derived on the Rust side from the native ids. Only permission
/// notifications ask for human input; idle/task notifications are
/// deliberately not registered. Lifecycle events reject a matcher, so the
/// own-file writer omits it.
const GROK_HOOKS: &[HookSpec] = &[
    receipt_spec("SessionStart", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("UserPromptSubmit", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("PreToolUse", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec(
        "Notification",
        "permission_prompt",
        DERIVED,
        NO_WIRE,
        Receipt::Grok,
    ),
    receipt_spec("PostToolUse", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("PostToolUseFailure", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("PermissionDenied", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("Stop", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("StopCancelled", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("StopFailure", "", DERIVED, NO_WIRE, Receipt::Grok),
    receipt_spec("SessionEnd", "", DERIVED, NO_WIRE, Receipt::Grok),
];

/// Codex hooks (Claude-compatible JSON schema, merged into `~/.codex/hooks.json`,
/// gated by a `[features] hooks = true` flag in `config.toml`). Turn-level only:
/// Codex doesn't expose PreToolUse/PostToolUse usefully (Bash-only) and has no
/// SessionEnd — the badge clears via the idle/Stop event. SessionStart fires on
/// the first turn (not session open), so busy appears once the user submits.
/// SessionStart/UserPromptSubmit also carry the native thread identity Chat
/// binds to (`codex_binding.rs`, #1792).
const CODEX_HOOKS: &[HookSpec] = &[
    codex_identity_spec("SessionStart", &["--state", "busy"], BUSY),
    codex_identity_spec("UserPromptSubmit", &["--state", "prompt"], PROMPT),
    // Native session/turn/tool ids, without JSON delimiters on the OSC wire
    // (main 2.1.0; child roster #2635-8052, recorded with Codex 0.166.0).
    receipt_spec("PreToolUse", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    receipt_spec("PostToolUse", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    receipt_spec("Interrupt", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    receipt_spec("SubagentStart", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    receipt_spec("SubagentStop", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    receipt_spec("SessionEnd", "", DERIVED, NO_WIRE, Receipt::CodexTool),
    spec("Stop", "", &["--state", "idle"], IDLE),
];

/// Absolute path to the `tuic-hook` binary to embed in generated commands:
/// the stable, install-location-independent copy `hook_binary` maintains
/// under the config dir.
#[cfg(feature = "desktop")]
fn tuic_hook_binary_path() -> String {
    crate::hook_binary::stable_path()
        .to_string_lossy()
        .to_string()
}

/// Build the guarded shell command: only if a TUIC session is active, assign
/// the binary path and invoke it with `args` when the binary is present and
/// executable — skipping the spawn entirely otherwise, rather than paying
/// for a "command not found" that `|| true` would just as validly swallow.
/// `args` are always fixed literals from the specs above (flag names,
/// fixed enum values), never arbitrary text, so they need no quoting; the
/// binary path is double-quoted because `<config_dir>` on macOS contains a
/// literal space (`Application Support`).
#[cfg(feature = "desktop")]
fn hook_binary_command(codex_session: bool, receipt: Receipt, args: &[&str]) -> String {
    let path = tuic_hook_binary_path();
    let receipt_args = receipt.kind().map(|kind| ["--receipt", kind]);
    let arg_str = codex_session
        .then_some("--codex-session")
        .into_iter()
        .chain(receipt_args.into_iter().flatten())
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        r#"[ -n "${{TUIC_SESSION:-}}" ] && {{ B="{path}"; [ -x "$B" ] && "$B" {arg_str}; }} || true {SENTINEL}"#
    )
}

/// Resolve the controlling tty into `$__t`, even when the caller's stdout is
/// captured (hooks have no controlling tty of their own).
///
/// The parent's LIVE tty (`ps -o tty= -p $PPID`) wins whenever it resolves:
/// it is where the agent actually runs. `$TUIC_PTY_TTY` — the device TUIC
/// stamps on every PTY child — is only the fallback, for when the live one
/// cannot be read: a sandboxed agent that cannot exec the setuid `ps`, or a
/// hook whose immediate parent is detached (Claude Code's hook shell). Trying
/// the variable first would let any process that merely inherited it — a pane
/// of a real tmux started inside a TUIC tab, a command that copies its
/// parent's environment onto another pty — label that other tab's session.
/// A TUIC tmux-shim pane is its own PTY and gets its own `$TUIC_PTY_TTY`, so
/// either order resolves it; this one stays right for the inherited case too.
pub(crate) fn tty_resolve() -> &'static str {
    r#"__t=$(ps -o tty= -p "$PPID" 2>/dev/null|tr -d '[:space:]');case "$__t" in *[0-9]*)__t="/dev/${__t#/dev/}";;*)__t=${TUIC_PTY_TTY:-/dev/tty};;esac"#
}

/// Generate the guarded, self-contained shell command that emits
/// `OSC 7770;state=<state>` through the side channel. `prompt` is busy plus the
/// "user submitted a prompt here" mark; only the submit-prompt hooks use it. Inert outside TUIC, always
/// exits 0, ends with the ownership sentinel.
pub(crate) fn hook_command(state: &str) -> String {
    hook_shell(
        &format!(r"__f=$(printf '\033]7770;state={state}\033\\')"),
        TTY_FRAMES,
    )
}

/// Write the frames in `$__f` to the tty `$__t` (the fallback channel).
pub(crate) const TTY_FRAMES: &str = r#"printf %s "$__f" > "$__t""#;

/// Post the frames in `$__f` to `POST /sessions/$TUIC_SESSION/hook` on the
/// local TUIC socket, so they never share the tty with the agent TUI
/// (#2749-bee7). When no socket answers, `curl` is missing or TUIC refuses the
/// post, run `fallback` with the controlling tty in `$__t`. A timeout (exit
/// 28) does not fall back: TUIC may have processed the frames already.
///
/// Post only when the parent has a controlling tty. A headless agent that a
/// TUIC agent starts from a tool call (`codex exec` from a Claude tab) inherits
/// `TUIC_SESSION` and `TUIC_SOCKET` but has no tty; its hooks must stay inert,
/// as they were on the tty path, or they close the parent tab's turn.
pub(crate) fn post_frames(fallback: &str) -> String {
    format!(
        r#"{tty};__r=1;case "$__t" in /dev/tty);;*)[ -S "${{TUIC_SOCKET:-}}" ]&&{{ printf %s "$__f"|curl -sf -o /dev/null -m 5 -H 'Expect:' --unix-socket "$TUIC_SOCKET" --data-binary @- "http://tuic/sessions/$TUIC_SESSION/hook";__r=$?;}};;esac;[ $__r -eq 0 ]||[ $__r -eq 28 ]||{{ {fallback};}}"#,
        tty = tty_resolve(),
    )
}

/// A guarded hook: `build` sets `$__f` (it may read stdin), then the frames are
/// posted. Inert outside TUIC, always exits 0, ends with the ownership sentinel.
fn hook_shell(build: &str, fallback: &str) -> String {
    format!(
        r#"[ -n "${{TUIC_SESSION:-}}" ] && {{ {build};{post}; }} >/dev/null 2>&1 || true {SENTINEL}"#,
        post = post_frames(fallback),
    )
}

/// Preserve stdin metadata for permission ownership, optionally followed by the
/// existing coarse signal. Questions and elicitation keep their current hooks.
///
/// The side channel carries the whole receipt in one frame
/// `claude-hook=<tab>:<hook pid>:<base64>`, then an empty piece ends it; the
/// hook pid keeps concurrent hooks apart. The reader keeps at most 1 MB of
/// base64 for each receipt.
///
/// The tty fallback shares the tty with the agent redraw. `sh` printf writes in
/// 1024-byte pieces and a redraw escape cut one large frame (#2747-636f), so
/// each fallback frame carries at most 768 base64 bytes. One write is not
/// atomic either: above the output high-water mark a macOS pty writer sleeps
/// mid-write and another writer gets in, so a fallback receipt over 32 KB of
/// base64 is not sent.
#[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
fn claude_hook_command(state: Option<&str>) -> String {
    let coarse = state
        .map(|state| format!("\\033]7770;state={state}\\033\\\\"))
        .unwrap_or_default();
    claude_receipt_command(&coarse)
}

/// The receipt frames of `claude_hook_command` followed by `coarse` (already
/// `printf`-escaped frames, `toolfail` first), for specs that carry a wire.
#[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
fn claude_receipt_command(coarse: &str) -> String {
    hook_shell(
        &format!(
            r#"__p=$(base64 | tr -d '\r\n');__f=$(printf '\033]7770;claude-hook=%s:%s:%s\033\\\033]7770;claude-hook=%s:%s:\033\\{coarse}' "$TUIC_SESSION" "$$" "$__p" "$TUIC_SESSION" "$$")"#
        ),
        &format!(
            r#"[ ${{#__p}} -le 32768 ] && for __c in $(printf %s "$__p" | fold -w 768); do printf '\033]7770;claude-hook=%s:%s:%s\033\\' "$TUIC_SESSION" "$$" "$__c" >> "$__t"; done; printf '\033]7770;claude-hook=%s:%s:\033\\{coarse}' "$TUIC_SESSION" "$$" >> "$__t""#
        ),
    )
}

/// Carry native ids together so delayed cancellation and parallel tools cannot
/// settle another request. Rust decodes only lifecycle metadata for consumers.
#[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
fn grok_hook_command() -> String {
    hook_shell(
        r#"__p=$(base64 | tr -d '\r\n');__f=$(printf '\033]7770;grok-hook=%s:%s\033\\' "$TUIC_SESSION" "$__p")"#,
        TTY_FRAMES,
    )
}

/// Codex native SessionStart/UserPromptSubmit stdin carries the exact thread id,
/// rollout path and cwd (recorded with 0.162.1). Reuse the guarded OSC channel;
/// older/untrusted hooks simply leave Chat unavailable.
#[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
fn codex_identity_command(state: &str) -> String {
    hook_shell(
        &format!(
            r#"__p=$(base64 | tr -d '\r\n');__f=$(printf '\033]7770;codex-session=%s:%s\033\\\033]7770;state={state}\033\\' "$TUIC_SESSION" "$__p")"#
        ),
        TTY_FRAMES,
    )
}

/// Preserve native session/turn/tool ids without putting JSON delimiters on the OSC wire.
#[cfg_attr(all(feature = "desktop", not(test)), allow(dead_code))]
fn codex_tool_command() -> String {
    hook_shell(
        r#"__p=$(base64 | tr -d '\r\n');__f=$(printf '\033]7770;codex-tool=%s:%s\033\\' "$TUIC_SESSION" "$__p")"#,
        TTY_FRAMES,
    )
}

/// The self-contained shell flavour of a spec (builds without the sidecar):
/// the frames of its `wire` (`toolfail` first, because the `state=idle` it may
/// accompany reads-and-clears the turn's failure flag), posted to the local
/// socket with the tty as fallback.
#[cfg(any(test, not(feature = "desktop")))]
fn shell_hook_command(wire: &[(&str, &str)]) -> String {
    hook_shell(
        &format!("__f=$(printf '{}')", wire_frames(wire)),
        TTY_FRAMES,
    )
}

/// `wire` as `printf`-escaped OSC 7770 frames, `toolfail` before everything else.
#[cfg(any(test, not(feature = "desktop")))]
fn wire_frames(wire: &[(&str, &str)]) -> String {
    use std::fmt::Write as _;
    let (toolfail, rest): (Vec<_>, Vec<_>) = wire.iter().partition(|(verb, _)| *verb == "toolfail");
    toolfail
        .into_iter()
        .chain(rest)
        .fold(String::new(), |mut out, (verb, payload)| {
            let _ = write!(out, r"\033]7770;{verb}={payload}\033\\");
            out
        })
}

/// The generated command for one spec. Desktop builds run the `tuic-hook`
/// sidecar (a receipt spec passes `--receipt <kind>`, so the sidecar forwards
/// the raw stdin ahead of the frames); builds without the sidecar use the
/// shell flavour.
///
/// `agent` scopes `tuic-hook`'s `hook_event_name` derivation lookup
/// (`crates/tuic-hook/src/main.rs`'s `DERIVATIONS` + `find_derivation`): every
/// generated binary command passes `--agent <agent>` explicitly, so a
/// same-named event from another agent (agy's `Stop` is spelled like Claude's)
/// can never inherit Claude's scrapes. The binary's absent-`--agent` default
/// (`claude`) exists only for commands installed before the flag. The shell
/// flavour has no derivation at all.
#[cfg_attr(not(feature = "desktop"), allow(unused_variables))]
fn spec_command(agent: &str, spec: &HookSpec) -> String {
    #[cfg(feature = "desktop")]
    {
        let args: Vec<&str> = ["--agent", agent]
            .into_iter()
            .chain(spec.args.iter().copied())
            .collect();
        hook_binary_command(spec.codex_session, spec.receipt, &args)
    }
    #[cfg(not(feature = "desktop"))]
    {
        shell_spec_command(spec)
    }
}

/// The shell flavour of a whole spec: its receipt, then its frames.
#[cfg(any(test, not(feature = "desktop")))]
fn shell_spec_command(spec: &HookSpec) -> String {
    match spec.receipt {
        Receipt::Claude => claude_receipt_command(&wire_frames(spec.wire)),
        Receipt::Grok => grok_hook_command(),
        Receipt::CodexTool => codex_tool_command(),
        Receipt::None if spec.codex_session => {
            let state = spec
                .wire
                .iter()
                .find(|(verb, _)| *verb == "state")
                .map_or("busy", |(_, payload)| *payload);
            codex_identity_command(state)
        }
        Receipt::None => shell_hook_command(spec.wire),
    }
}

fn map_of(agent: &str, specs: &[HookSpec]) -> Vec<HookEntry> {
    specs
        .iter()
        .map(|s| (s.event, s.matcher, spec_command(agent, s)))
        .collect()
}

/// agy reads a hook's stdout as its JSON result: answer `{}` after the guarded
/// command, keeping the ownership sentinel last.
fn agy_answer(command: String) -> String {
    match command.strip_suffix(SENTINEL) {
        Some(body) => format!("{body}; printf '{{}}' {SENTINEL}"),
        None => command,
    }
}

/// Claude's hook map for this host — see [`CLAUDE_HOOKS`].
pub(crate) fn claude_hook_map() -> Vec<HookEntry> {
    claude_hook_map_on(&HookTransport::host_or_posix())
}

/// The POSIX transport maps the specs; the Windows CLI transport keeps main's
/// `tuic.exe agent-state` entries.
///
/// DEFERRED (2026-11-17) — the CLI transport has no `toolfail` verb, no
/// metadata scrapes (`ccsession`/`cwd`/`transcript`/`tool`/`notify`) and
/// `Notification` is registered for `permission_prompt` only. Add them to
/// `tuic-cli agent-state` when a Windows host needs the hook-driven turn error
/// flag or the Claude metadata.
pub(crate) fn claude_hook_map_on(t: &HookTransport) -> Vec<HookEntry> {
    match t {
        HookTransport::Posix => map_of("claude", CLAUDE_HOOKS),
        HookTransport::Cli(_) => vec![
            ("UserPromptSubmit", "", claude_hook(t, Some("prompt"))),
            ("PreToolUse", "", claude_hook(t, Some("busy"))),
            (
                "PreToolUse",
                "AskUserQuestion|ExitPlanMode",
                state_hook(t, "awaiting"),
            ),
            (
                "PostToolUse",
                "AskUserQuestion|ExitPlanMode",
                state_hook(t, "busy"),
            ),
            ("PermissionRequest", "", claude_hook(t, None)),
            ("Notification", "permission_prompt", claude_hook(t, None)),
            ("PostToolUse", "", claude_hook(t, None)),
            ("PostToolUseFailure", "", claude_hook(t, None)),
            ("Elicitation", "", claude_hook(t, Some("awaiting"))),
            ("ElicitationResult", "", claude_hook(t, Some("busy"))),
            ("Stop", "", state_hook(t, "idle")),
            ("StopFailure", "", state_hook(t, "idle")),
            ("SessionEnd", "", state_hook(t, "idle")),
        ],
    }
}

/// Antigravity's hook map for this host — see [`AGY_HOOKS`].
pub(crate) fn agy_hook_map() -> Vec<HookEntry> {
    agy_hook_map_on(&HookTransport::host_or_posix())
}

pub(crate) fn agy_hook_map_on(t: &HookTransport) -> Vec<HookEntry> {
    match t {
        HookTransport::Posix => map_of("agy", AGY_HOOKS)
            .into_iter()
            .map(|(event, matcher, command)| (event, matcher, agy_answer(command)))
            .collect(),
        HookTransport::Cli(_) => vec![
            ("PreInvocation", "", state_hook(t, "busy")),
            ("Stop", "", state_hook(t, "idle")),
        ],
    }
}

/// Grok's hook map for this host — see [`GROK_HOOKS`].
pub(crate) fn grok_hook_map() -> Vec<HookEntry> {
    grok_hook_map_on(&HookTransport::host_or_posix())
}

pub(crate) fn grok_hook_map_on(t: &HookTransport) -> Vec<HookEntry> {
    match t {
        HookTransport::Posix => map_of("grok", GROK_HOOKS),
        HookTransport::Cli(cli) => {
            let command = cli_command(cli, &["grok"]);
            GROK_HOOKS
                .iter()
                .map(|s| (s.event, s.matcher, command.clone()))
                .collect()
        }
    }
}

/// Codex's hook map for this host — see [`CODEX_HOOKS`].
pub(crate) fn codex_hook_map() -> Vec<HookEntry> {
    codex_hook_map_on(&HookTransport::host_or_posix())
}

pub(crate) fn codex_hook_map_on(t: &HookTransport) -> Vec<HookEntry> {
    match t {
        HookTransport::Posix => map_of("codex", CODEX_HOOKS),
        HookTransport::Cli(cli) => {
            let identity = |state: &str| cli_command(cli, &["codex-session", state]);
            let tool = cli_command(cli, &["codex-tool"]);
            vec![
                ("SessionStart", "", identity("busy")),
                ("UserPromptSubmit", "", identity("prompt")),
                ("PreToolUse", "", tool.clone()),
                ("PostToolUse", "", tool.clone()),
                ("Interrupt", "", tool.clone()),
                ("SubagentStart", "", tool.clone()),
                ("SubagentStop", "", tool.clone()),
                ("SessionEnd", "", tool),
                ("Stop", "", state_hook(t, "idle")),
            ]
        }
    }
}

/// The shell flavour of each agent's map — what a build without the sidecar
/// (`tuic-remote`) installs. The channel/receipt tests execute these commands
/// under `sh`, so they pin the shell transport itself; the sidecar's own output
/// is pinned by `tests::golden_wire_output`.
#[cfg(test)]
fn shell_map_of(specs: &[HookSpec]) -> Vec<HookEntry> {
    specs
        .iter()
        .map(|s| (s.event, s.matcher, shell_spec_command(s)))
        .collect()
}

#[cfg(test)]
pub(crate) fn shell_claude_hook_map() -> Vec<HookEntry> {
    shell_map_of(CLAUDE_HOOKS)
}

#[cfg(test)]
pub(crate) fn shell_agy_hook_map() -> Vec<HookEntry> {
    shell_map_of(AGY_HOOKS)
        .into_iter()
        .map(|(event, matcher, command)| (event, matcher, agy_answer(command)))
        .collect()
}

#[cfg(test)]
pub(crate) fn shell_grok_hook_map() -> Vec<HookEntry> {
    shell_map_of(GROK_HOOKS)
}

#[cfg(test)]
pub(crate) fn shell_codex_hook_map() -> Vec<HookEntry> {
    shell_map_of(CODEX_HOOKS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_SPECS: &[(&str, &[HookSpec])] = &[
        ("claude", CLAUDE_HOOKS),
        ("agy", AGY_HOOKS),
        ("grok", GROK_HOOKS),
        ("codex", CODEX_HOOKS),
    ];

    fn all_maps() -> Vec<(&'static str, Vec<HookEntry>)> {
        vec![
            ("claude", claude_hook_map()),
            ("agy", agy_hook_map()),
            ("grok", grok_hook_map()),
            ("codex", codex_hook_map()),
        ]
    }

    fn wire_of(
        specs: &[HookSpec],
        event: &str,
        matcher: &str,
    ) -> Vec<(&'static str, &'static str)> {
        specs
            .iter()
            .find(|s| s.event == event && s.matcher == matcher)
            .unwrap_or_else(|| panic!("no spec for ({event}, {matcher:?})"))
            .wire
            .to_vec()
    }

    /// One `(agent, event, matcher, wire)` row of the expected event table.
    type WireRowLiteral<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, &'a str)]);
    /// The owned-wire form of [`WireRowLiteral`], comparable against `ALL_SPECS`.
    type WireRow<'a> = (&'a str, &'a str, &'a str, Vec<(&'a str, &'a str)>);

    /// The whole event→wire table in one literal, so a reviewer can check it
    /// against the receiving side in one place. Every entry that existed in
    /// the shell-hook era must emit exactly what its one-liner printed; the
    /// Claude addition (`SessionStart`) is marked.
    #[test]
    fn wire_contract_is_the_event_table() {
        let expected: &[WireRowLiteral] = &[
            ("claude", "SessionStart", "", &[("state", "busy")]), // added with tuic-hook
            ("claude", "UserPromptSubmit", "", &[("state", "prompt")]),
            ("claude", "PreToolUse", "", &[("state", "busy")]),
            (
                "claude",
                "PreToolUse",
                "AskUserQuestion|ExitPlanMode",
                &[("state", "awaiting")],
            ),
            (
                "claude",
                "PostToolUse",
                "AskUserQuestion|ExitPlanMode",
                &[("state", "busy")],
            ),
            // Receipt-only (permission ownership is decoded from the receipt).
            ("claude", "PermissionRequest", "", &[]),
            ("claude", "PostToolUse", "", &[]),
            ("claude", "Elicitation", "", &[("state", "awaiting")]),
            ("claude", "ElicitationResult", "", &[("state", "busy")]),
            ("claude", "PostToolUseFailure", "", &[("toolfail", "1")]),
            // Receipt-only (permission ownership), permission prompts only.
            ("claude", "Notification", "permission_prompt", &[]),
            // added with tuic-hook; `notify`/`notifytype` scrapes precede it when the
            // payload carries them, and pty.rs::notification_awaiting_outcome decides
            // whether this awaiting badges (see the real-binary wire test below).
            ("claude", "Notification", "", &[("state", "awaiting")]),
            // `bgtasks` (raw `background_tasks[].status`, comma-joined) then
            // `bgtasksummary` (distinct `type/status` pairs with `*N` counts)
            // precede the state when the payload carries the field; pty.rs decides
            // "still running" (declared_background_work). Same for StopFailure.
            // Pinned on the real binary by
            // `stop_with_background_tasks_writes_bgtasks_and_bgtasksummary_before_state_on_the_actual_wire`.
            ("claude", "Stop", "", &[("state", "idle")]),
            (
                "claude",
                "StopFailure",
                "",
                &[("toolfail", "1"), ("state", "idle")],
            ),
            ("claude", "SessionEnd", "", &[("state", "idle")]),
            ("agy", "PreInvocation", "", &[("state", "busy")]),
            ("agy", "Stop", "", &[("state", "idle")]),
            // Grok is receipt-only: the lifecycle is derived from `grok-hook` on the Rust side.
            ("grok", "SessionStart", "", &[]),
            ("grok", "UserPromptSubmit", "", &[]),
            ("grok", "PreToolUse", "", &[]),
            ("grok", "Notification", "permission_prompt", &[]),
            ("grok", "PostToolUse", "", &[]),
            ("grok", "PostToolUseFailure", "", &[]),
            ("grok", "PermissionDenied", "", &[]),
            ("grok", "Stop", "", &[]),
            ("grok", "StopCancelled", "", &[]),
            ("grok", "StopFailure", "", &[]),
            ("grok", "SessionEnd", "", &[]),
            ("codex", "SessionStart", "", &[("state", "busy")]),
            ("codex", "UserPromptSubmit", "", &[("state", "prompt")]),
            ("codex", "PreToolUse", "", &[]),
            ("codex", "PostToolUse", "", &[]),
            ("codex", "Interrupt", "", &[]),
            ("codex", "SubagentStart", "", &[]),
            ("codex", "SubagentStop", "", &[]),
            ("codex", "SessionEnd", "", &[]),
            ("codex", "Stop", "", &[("state", "idle")]),
        ];
        let actual: Vec<WireRow> = ALL_SPECS
            .iter()
            .flat_map(|(agent, specs)| {
                specs
                    .iter()
                    .map(move |s| (*agent, s.event, s.matcher, s.wire.to_vec()))
            })
            .collect();
        let expected: Vec<WireRow> = expected
            .iter()
            .map(|(a, e, m, w)| (*a, *e, *m, w.to_vec()))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn hook_command_starts_with_tuic_session_guard() {
        for (agent, map) in all_maps() {
            for (event, _, cmd) in map {
                assert!(
                    cmd.starts_with(r#"[ -n "${TUIC_SESSION"#),
                    "{agent} {event}: must guard on TUIC_SESSION first: {cmd}"
                );
            }
        }
    }

    #[test]
    fn every_map_entry_ends_with_sentinel() {
        // The installer's whole prune-only-TUIC's-own-entries scheme depends
        // on every generated command carrying it, regardless of which helper
        // built it.
        for (map_name, map) in all_maps() {
            for (event, matcher, command) in map {
                assert!(
                    command.trim_end().ends_with(SENTINEL),
                    "{map_name} entry ({event}, {matcher:?}) must end with the ownership sentinel: {command}"
                );
            }
        }
    }

    /// Every desktop (binary) command names its agent, so `tuic-hook` never
    /// matches another agent's `DERIVATIONS` row by event name alone.
    #[cfg(feature = "desktop")]
    #[test]
    fn every_binary_command_scopes_derivation_to_its_agent() {
        for (agent, map) in all_maps() {
            for (event, matcher, cmd) in map {
                // `--codex-session` (Codex identity frame) and `--receipt <kind>` may
                // precede it.
                assert!(
                    cmd.contains(&format!(r#" --agent {agent}"#)) && cmd.contains(r#""$B" "#),
                    "{agent} ({event}, {matcher:?}) must pass --agent {agent}: {cmd}"
                );
            }
        }
    }

    #[test]
    fn hook_command_always_exits_zero() {
        for (agent, map) in all_maps() {
            for (event, _, cmd) in map {
                assert!(
                    cmd.contains("|| true"),
                    "{agent} {event}: must never block the agent (exit 0)"
                );
            }
        }
    }

    #[test]
    fn claude_map_has_awaiting_for_askuserquestion_and_stop_idle() {
        assert_eq!(
            wire_of(CLAUDE_HOOKS, "PreToolUse", "AskUserQuestion|ExitPlanMode"),
            [("state", "awaiting")]
        );
        assert_eq!(wire_of(CLAUDE_HOOKS, "Stop", ""), [("state", "idle")]);
        assert_eq!(
            wire_of(CLAUDE_HOOKS, "PreToolUse", ""),
            [("state", "busy")],
            "broad PreToolUse must drive busy"
        );
        let broad = CLAUDE_HOOKS
            .iter()
            .position(|s| s.event == "PreToolUse" && s.matcher.is_empty());
        let narrow = CLAUDE_HOOKS
            .iter()
            .position(|s| s.event == "PreToolUse" && !s.matcher.is_empty());
        assert!(
            broad < narrow,
            "broad busy entry must precede the awaiting one"
        );
    }

    /// Catches #1388: if UserPromptSubmit shared PreToolUse's `state=busy`, the
    /// scrollbar could not tell a prompt from a tool call and ticked both.
    /// (The binary actually emitting it is pinned by
    /// `golden_wire_output::every_spec_emits_exactly_its_wire_contract`.)
    #[test]
    fn submit_prompt_hooks_emit_prompt_not_busy() {
        for (specs, event) in [
            (CLAUDE_HOOKS, "UserPromptSubmit"),
            (CODEX_HOOKS, "UserPromptSubmit"),
        ] {
            assert_eq!(wire_of(specs, event, ""), [("state", "prompt")], "{event}");
        }
    }

    /// MCP elicitation blocks the agent on the user but is not a tool call, so
    /// the awaiting signal can only come from the dedicated `Elicitation` event —
    /// and it must be retracted by `ElicitationResult`, or the badge latches.
    #[test]
    fn claude_map_pairs_elicitation_awaiting_with_a_retraction() {
        assert_eq!(
            wire_of(CLAUDE_HOOKS, "Elicitation", ""),
            [("state", "awaiting")],
            "MCP elicitation must set awaiting"
        );
        assert_eq!(
            wire_of(CLAUDE_HOOKS, "ElicitationResult", ""),
            [("state", "busy")],
            "answered elicitation must clear awaiting"
        );
    }

    #[test]
    fn claude_map_has_stop_failure_driving_idle_and_toolfail() {
        // PostToolUse/PostToolUseFailure and Stop/StopFailure are
        // mutually-exclusive success/failure branches of the same lifecycle
        // point, not sequential hooks — a turn ending via StopFailure would
        // never reach idle without this.
        assert_eq!(
            wire_of(CLAUDE_HOOKS, "StopFailure", ""),
            [("toolfail", "1"), ("state", "idle")]
        );
    }

    /// Ported from wip's Gemini map test (B5: Gemini was replaced by agy):
    /// agy's busy/idle edges, and every POSIX entry answers agy's stdout JSON
    /// contract with `{}` after the ownership-guarded command.
    #[test]
    fn agy_map_marks_busy_before_invocation_and_idle_on_stop_with_an_empty_result() {
        assert_eq!(wire_of(AGY_HOOKS, "PreInvocation", ""), [("state", "busy")]);
        assert_eq!(wire_of(AGY_HOOKS, "Stop", ""), [("state", "idle")]);
        for map in [agy_hook_map_on(&HookTransport::Posix), shell_agy_hook_map()] {
            for (_, matcher, command) in &map {
                assert_eq!(*matcher, "");
                assert!(
                    command.ends_with(&format!("; printf '{{}}' {SENTINEL}")),
                    "{command}"
                );
            }
        }
    }

    #[test]
    fn grok_map_uses_empty_matchers_only() {
        assert!(
            GROK_HOOKS
                .iter()
                .all(|s| s.matcher.is_empty() || s.event == "Notification"),
            "grok lifecycle events reject a matcher — only Notification may carry one"
        );
    }

    #[test]
    fn codex_map_has_no_session_end() {
        // Codex has no SessionEnd state: the badge clears via Stop/idle. The event is
        // registered only to forward the tool receipt.
        assert!(
            CODEX_HOOKS
                .iter()
                .filter(|s| s.event == "SessionEnd")
                .all(|s| s.wire.is_empty() && s.receipt == Receipt::CodexTool),
            "Codex SessionEnd must not drive any state"
        );
    }

    /// Non-Claude agents aren't known to send `hook_event_name`, so their
    /// argv must carry the whole state on its own.
    #[test]
    fn non_claude_specs_pass_their_state_explicitly() {
        for (agent, specs) in &ALL_SPECS[1..] {
            for s in *specs {
                let Some(state) = s.wire.iter().find(|(v, _)| *v == "state").map(|(_, p)| *p)
                else {
                    // Receipt-only: the Rust side derives everything from the receipt.
                    assert!(s.receipt != Receipt::None, "{agent} {}", s.event);
                    assert!(s.args.is_empty(), "{agent} {}", s.event);
                    continue;
                };
                assert_eq!(s.args, ["--state", state], "{agent} {}", s.event);
            }
        }
    }

    // -- shell flavour (builds without the tuic-hook sidecar) ---------------

    #[test]
    fn shell_command_resolves_the_tty_and_prints_every_wire_pair() {
        for (agent, specs) in ALL_SPECS {
            for s in *specs {
                let cmd = shell_hook_command(s.wire);
                assert!(cmd.starts_with(r#"[ -n "${TUIC_SESSION"#), "{cmd}");
                assert!(cmd.contains(r#"ps -o tty= -p "$PPID""#), "{cmd}");
                let pty_tty = cmd.find("TUIC_PTY_TTY").expect("reads TUIC_PTY_TTY");
                let ps = cmd.find("ps -o tty=").expect("reads the live tty");
                assert!(
                    ps < pty_tty,
                    "the live tty is tried before TUIC_PTY_TTY: {cmd}"
                );
                assert!(cmd.contains("|| true"), "{cmd}");
                assert!(cmd.trim_end().ends_with(SENTINEL), "{cmd}");
                for (verb, payload) in s.wire {
                    assert!(
                        cmd.contains(&format!(r"\033]7770;{verb}={payload}\033")),
                        "{agent} {}: {cmd}",
                        s.event
                    );
                }
            }
        }
    }

    #[test]
    fn shell_command_always_orders_toolfail_before_state_regardless_of_input_order() {
        for wire in [
            &[("state", "idle"), ("toolfail", "1")][..],
            &[("toolfail", "1"), ("state", "idle")][..],
        ] {
            let cmd = shell_hook_command(wire);
            let toolfail = cmd.find("toolfail=1").unwrap();
            let state = cmd.find("state=idle").unwrap();
            assert!(toolfail < state, "toolfail must be printed first: {cmd}");
            assert_eq!(
                cmd.matches("ps -o tty=").count(),
                1,
                "tty resolved once: {cmd}"
            );
        }
    }

    /// M3: run a real shell-flavour hook. A stand-in `ps` reports the live tty
    /// (spelled `/dev/..<path>` so it can be a scratch file); the hook must
    /// write there, not to an inherited `$TUIC_PTY_TTY` naming another tab.
    /// When the live lookup yields nothing (`ps` unrunnable, or a detached
    /// parent's `??`), the variable is used.
    #[test]
    #[cfg(unix)]
    fn shell_hook_writes_to_the_live_tty_before_an_inherited_tuic_pty_tty() {
        let dir = tempfile::TempDir::new().unwrap();
        let live = dir.path().join("live-tty7");
        let inherited = dir.path().join("inherited-tty");
        let cmd = shell_hook_command(&[("state", "idle")]);
        let run = |ps_body: &str| {
            std::fs::write(&live, "").unwrap();
            std::fs::write(&inherited, "").unwrap();
            let bin = tempfile::TempDir::new().unwrap();
            let ps = bin.path().join("ps");
            std::fs::write(&ps, format!("#!/bin/sh\n{ps_body}\n")).unwrap();
            std::fs::set_permissions(&ps, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
            let status = tuic_ipc::process::background_command("/bin/sh")
                .arg("-c")
                .arg(&cmd)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.path().display()))
                .env("TUIC_SESSION", "probe")
                .env("TUIC_PTY_TTY", &inherited)
                .status()
                .unwrap();
            assert!(status.success());
            (
                std::fs::read(&live).unwrap(),
                std::fs::read(&inherited).unwrap(),
            )
        };
        let idle = b"\x1b]7770;state=idle\x1b\\".to_vec();

        let (to_live, to_inherited) = run(&format!("printf '%s\\n' '/dev/..{}'", live.display()));
        assert_eq!(to_live, idle, "the live tty gets the OSC");
        assert!(to_inherited.is_empty(), "the inherited tty is left alone");

        for no_live_tty in ["exit 1", "printf '??\\n'"] {
            let (to_live, to_inherited) = run(no_live_tty);
            assert!(to_live.is_empty(), "{no_live_tty}");
            assert_eq!(
                to_inherited, idle,
                "{no_live_tty}: falls back to TUIC_PTY_TTY"
            );
        }
    }

    /// Every command in every map — and every shell-flavour command — must be
    /// syntactically valid POSIX shell. Catches the quoting regressions the
    /// nested `format!` templates invite before they reach a settings file.
    #[test]
    #[cfg(unix)]
    fn every_generated_command_is_syntactically_valid_shell() {
        use std::io::Write;
        use std::process::Stdio;

        let mut all_commands: Vec<String> = all_maps()
            .into_iter()
            .flat_map(|(_, map)| map.into_iter().map(|(_, _, cmd)| cmd))
            .collect();
        all_commands.extend(
            ALL_SPECS
                .iter()
                .flat_map(|(_, specs)| specs.iter().map(shell_spec_command)),
        );
        assert_ne!(all_commands, [] as [std::string::String; 0]);

        for cmd in all_commands {
            let mut child = tuic_ipc::process::background_command("sh")
                .arg("-n")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn sh -n");
            child
                .stdin
                .take()
                .expect("stdin")
                .write_all(cmd.as_bytes())
                .expect("write script to sh -n");
            let out = child.wait_with_output().expect("wait for sh -n");
            assert!(
                out.status.success(),
                "not valid POSIX shell: {cmd}\nstderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    // -- binary flavour argv (desktop builds) -------------------------------

    #[cfg(feature = "desktop")]
    mod binary_argv {
        use super::*;

        fn cmd_of(map: &[HookEntry], event: &str, matcher: &str) -> String {
            map.iter()
                .find(|(e, m, _)| *e == event && *m == matcher)
                .map(|(_, _, c)| c.clone())
                .unwrap_or_else(|| panic!("no entry for ({event}, {matcher:?})"))
        }

        #[test]
        fn every_command_invokes_the_tuic_hook_binary_only_if_executable() {
            for (agent, map) in all_maps() {
                for (event, _, cmd) in map {
                    assert!(
                        cmd.contains(r#"[ -x "$B" ]"#),
                        "{agent} {event}: must not attempt to invoke a missing/non-executable binary: {cmd}"
                    );
                    assert!(
                        !cmd.contains("ps -o tty=") && !cmd.contains("jq"),
                        "{agent} {event}: tty resolution and JSON parsing live in the binary: {cmd}"
                    );
                }
            }
        }

        #[test]
        fn non_claude_commands_carry_their_state_flag() {
            assert!(cmd_of(&agy_hook_map(), "PreInvocation", "").contains("--state busy"));
            assert!(cmd_of(&codex_hook_map(), "UserPromptSubmit", "").contains("--state prompt"));
            assert!(cmd_of(&codex_hook_map(), "SessionStart", "").contains("--state busy"));
        }

        /// Receipt-only specs carry no state: the Rust side derives it from the
        /// forwarded payload, so the argv is just the receipt kind.
        #[test]
        fn receipt_specs_pass_their_receipt_kind() {
            assert!(cmd_of(&grok_hook_map(), "UserPromptSubmit", "").contains("--receipt grok"));
            assert!(cmd_of(&codex_hook_map(), "PreToolUse", "").contains("--receipt codex-tool"));
            assert!(
                cmd_of(&claude_hook_map(), "PermissionRequest", "").contains("--receipt claude")
            );
            assert!(
                !cmd_of(&claude_hook_map(), "SessionStart", "").contains("--receipt"),
                "an event with no receipt must not ask for one"
            );
        }

        #[test]
        fn claude_narrow_pretooluse_is_the_only_explicit_override() {
            let map = claude_hook_map();
            for (event, matcher, cmd) in &map {
                let explicit = cmd.contains("--state") || cmd.contains("--toolfail");
                let is_narrow_pre = *event == "PreToolUse" && !matcher.is_empty();
                assert_eq!(
                    explicit, is_narrow_pre,
                    "({event}, {matcher:?}) must derive from hook_event_name unless it is the narrow PreToolUse override: {cmd}"
                );
            }
            assert!(
                cmd_of(&map, "PreToolUse", "AskUserQuestion|ExitPlanMode")
                    .contains("--state awaiting")
            );
        }
    }

    // -- main's shell helpers (state hooks of the Windows-less POSIX path,
    // receipts) ------------------------------------------------------------

    #[test]
    fn hook_command_contains_tty_resolve() {
        let cmd = hook_command("busy");
        assert!(
            cmd.starts_with(r#"[ -n "${TUIC_SESSION"#),
            "must guard on TUIC_SESSION first: {cmd}"
        );
        assert!(
            cmd.contains(r#"ps -o tty= -p "$PPID""#),
            "must resolve the controlling tty: {cmd}"
        );
    }

    #[test]
    fn hook_command_emits_state_osc() {
        assert!(hook_command("busy").contains(r"\033]7770;state=busy\033"));
        assert!(hook_command("awaiting").contains(r"\033]7770;state=awaiting\033"));
        assert!(hook_command("idle").contains(r"\033]7770;state=idle\033"));
        assert!(hook_command("idle").trim_end().ends_with(SENTINEL));
        assert!(hook_command("busy").contains("|| true"));
    }

    #[test]
    fn claude_map_has_post_tool_use_failure_entry() {
        let spec = CLAUDE_HOOKS
            .iter()
            .find(|s| s.event == "PostToolUseFailure")
            .expect("claude specs must have a PostToolUseFailure entry");
        assert!(
            spec.matcher.is_empty(),
            "must match every tool, not a subset"
        );
        assert_eq!(spec.receipt, Receipt::Claude);
        let map = claude_hook_map_on(&HookTransport::Posix);
        let (_, _, cmd) = map
            .iter()
            .find(|(e, _, _)| *e == "PostToolUseFailure")
            .unwrap();
        // The sidecar derives `toolfail` and forwards the receipt (pinned by the
        // golden wire tests); the command only has to ask it for the receipt.
        assert!(
            spec.wire.contains(&("toolfail", "1")),
            "must emit the toolfail verb: {:?}",
            spec.wire
        );
        assert!(
            cmd.contains("--receipt claude"),
            "must keep the permission-ownership receipt: {cmd}"
        );
    }

    #[test]
    fn claude_failure_hook_command_keeps_the_receipt_and_flags_the_failure() {
        let spec = CLAUDE_HOOKS
            .iter()
            .find(|s| s.event == "PostToolUseFailure")
            .unwrap();
        let cmd = shell_spec_command(spec);
        assert!(
            cmd.contains("base64"),
            "must still read stdin for the receipt: {cmd}"
        );
        assert!(
            cmd.contains(r"\033]7770;toolfail=1\033"),
            "must emit the toolfail flag after the receipt: {cmd}"
        );
        assert!(
            !cmd.contains("jq"),
            "the payload is never parsed, so jq must not gate the flag: {cmd}"
        );
        assert!(cmd.contains("|| true"), "must never block the agent: {cmd}");
        assert!(cmd.trim_end().ends_with(SENTINEL));
    }

    // Catches: a headless agent that another TUIC agent starts from a tool call
    // (`codex exec` from a Claude tab) inherits TUIC_SESSION and TUIC_SOCKET but
    // has no controlling tty. The tty path made its hooks inert (/dev/tty fails);
    // the socket path posts its Stop `state=idle` into the parent tab mid-turn.
    #[cfg(unix)]
    #[test]
    fn a_hook_without_a_controlling_tty_posts_nothing_to_the_parent_session() {
        use std::os::unix::process::CommandExt;
        let dir = crate::test_support::short_socket_tempdir();
        let socket = dir.path().join("t.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        // Keep the detached outer shell alive as the hook's parent. Some
        // shells exec their last command instead of spawning a child.
        let mut command = tuic_ipc::process::background_command("sh");
        command
            .args(["-c", r#"sh -c "$1"; status=$?; exit "$status""#, "agent"])
            .arg(hook_command("idle"))
            .env("TUIC_SESSION", "parent-tab")
            .env("TUIC_SOCKET", &socket)
            .stdin(std::process::Stdio::null());
        // SAFETY: setsid is async-signal-safe; it detaches the child from any
        // controlling tty, as a tool subprocess of an agent is.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let status = command.status().unwrap();
        assert!(status.success());
        listener.set_nonblocking(true).unwrap();
        assert!(
            listener.accept().is_err(),
            "a hook with no controlling tty posted its frames to the parent session"
        );
    }

    // -----------------------------------------------------------------------
    // 0b: golden wire-output tests. These execute the *actual generated
    // command* via `sh -c` against a *real compiled `tuic-hook` binary*
    // (installed into a per-test fake config dir — see `install_binary`
    // below), with the tty-write target redirected via `TUIC_HOOK_TTY`, and
    // assert on the literal bytes that reach the tty, and on the process
    // exit status. Originally written against the pure-shell implementation;
    // after the rewrite to a compiled binary, the same assertions hold
    // against the new command — that is what proves wire compatibility for a
    // user whose settings file still holds an old-format command.
    // -----------------------------------------------------------------------
    #[cfg(all(unix, feature = "desktop"))]
    mod golden_wire_output {
        use super::*;
        use std::io::{Read, Write};
        use std::process::Stdio;
        use tempfile::{NamedTempFile, TempDir};

        /// Locate the `tuic-hook` binary Cargo already built for this
        /// workspace (`cargo build --package tuic-hook`, or `pnpm
        /// build:sidecar`, or CI's dedicated build step — see
        /// `.github/workflows/ci.yml`). Reuses `tuic_cli`'s own dev-fallback
        /// resolution rather than duplicating it; `current_exe` is
        /// deliberately `None` here since the exe-sibling branch is for a
        /// packaged app, not the test harness binary.
        ///
        /// Panics with an actionable message rather than skipping silently:
        /// these are the regression-net tests for the whole conversion, so a
        /// missing binary must fail loudly, not pass by doing nothing.
        fn find_real_binary() -> std::path::PathBuf {
            let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let name = if cfg!(windows) {
                "tuic-hook.exe"
            } else {
                "tuic-hook"
            };
            let path = crate::tuic_cli::resolve_sidecar_path_from(None, manifest, name)
                .unwrap_or_else(|e| {
                    panic!(
                        "{e} (golden wire-output tests need a real tuic-hook build — \
                         run `cargo build --package tuic-hook` first)"
                    )
                });
            std::path::PathBuf::from(path)
        }

        /// Install the real, already-compiled `tuic-hook` binary into a fake
        /// config dir, and override `config::config_dir()` to point at it
        /// for the duration of the returned guard. This is exactly what
        /// `hook_binary::ensure_current` does in production, just skipping
        /// the version-drift check since source and destination are always
        /// in sync here.
        fn install_binary() -> (TempDir, impl Drop) {
            let dir = TempDir::new().expect("temp config dir");
            let bin_dir = dir.path().join("bin");
            std::fs::create_dir_all(&bin_dir).unwrap();
            let dest = bin_dir.join(if cfg!(windows) {
                "tuic-hook.exe"
            } else {
                "tuic-hook"
            });
            std::fs::copy(find_real_binary(), &dest).expect("copy tuic-hook binary");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            let guard = crate::config::set_config_dir_override(dir.path().to_path_buf());
            (dir, guard)
        }

        /// Run `cmd` under `/bin/sh -c`, with the tty-write target redirected
        /// to a temp file via `TUIC_HOOK_TTY` (see `tty::resolve`'s doc
        /// comment in the `tuic-hook` crate). Returns (exit_code,
        /// bytes_written_to_the_tty).
        ///
        /// `session` toggles `TUIC_SESSION` (every hook command is a no-op
        /// without it). `path_override`, when set, replaces `PATH` for the
        /// child. `stdin` is piped verbatim, mirroring how Claude Code feeds
        /// hook payloads. Receipt frames are removed (see
        /// [`strip_receipt_frames`]); [`run_raw`] keeps them.
        fn run(
            cmd: &str,
            session: bool,
            path_override: Option<&str>,
            stdin: Option<&[u8]>,
        ) -> (i32, Vec<u8>) {
            let (code, written) = run_raw(cmd, session, path_override, stdin);
            (code, strip_receipt_frames(written))
        }

        /// [`run`] without removing the receipt frames.
        fn run_raw(
            cmd: &str,
            session: bool,
            path_override: Option<&str>,
            stdin: Option<&[u8]>,
        ) -> (i32, Vec<u8>) {
            let tty_file = NamedTempFile::new().expect("temp tty file");
            // Absolute path: `path_override` below can replace PATH entirely,
            // which must not also break locating the shell binary itself.
            let mut command = tuic_ipc::process::background_command("/bin/sh");
            command
                .arg("-c")
                .arg(cmd)
                .env("TUIC_HOOK_TTY", tty_file.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            if session {
                command.env("TUIC_SESSION", "test-session");
            } else {
                command.env_remove("TUIC_SESSION");
            }
            if let Some(path) = path_override {
                command.env("PATH", path);
            }
            let mut child = command.spawn().expect("spawn sh -c");
            {
                let mut child_stdin = child.stdin.take().expect("stdin");
                // A payload larger than the binary's read cap can make the
                // child finish (and exit) before this write completes,
                // closing its end of the pipe — a `BrokenPipe` here is that
                // legitimate race, not a bug in the write itself, so it's
                // tolerated like a real caller would need to; any other
                // error is still a genuine test-harness failure.
                match child_stdin.write_all(stdin.unwrap_or(b"")) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
                    Err(e) => panic!("write stdin: {e}"),
                }
            }
            let out = child.wait_with_output().expect("wait for sh -c");
            assert!(
                out.status.success(),
                "hook command must always exit 0 (never block the agent): {cmd}\nstderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let mut written = Vec::new();
            std::fs::File::open(tty_file.path())
                .expect("reopen tty file")
                .read_to_end(&mut written)
                .expect("read tty file");
            (out.status.code().unwrap_or(-1), written)
        }

        /// The sidecar command for a fully derived Claude fire, without a
        /// receipt, so the binary's derivation for the receipt events
        /// (`PostToolUseFailure`, …) is exercised directly.
        fn derived_binary_command() -> String {
            hook_binary_command(false, Receipt::None, DERIVED)
        }

        /// The raw-stdin receipt frames (`claude-hook`, `grok-hook`, `codex-tool`)
        /// a receipt spec sends ahead of its wire. They carry the hook's pid and
        /// the whole payload, so the wire contract below is held against the rest
        /// of the output, and the receipts have their own test.
        fn strip_receipt_frames(bytes: Vec<u8>) -> Vec<u8> {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(start) = rest.find("\u{1b}]7770;") {
                out.push_str(&rest[..start]);
                let frame = &rest[start..];
                let end = frame.find("\u{1b}\\").map_or(frame.len(), |e| e + 2);
                let one = &frame[..end];
                let is_receipt = [";claude-hook=", ";grok-hook=", ";codex-tool="]
                    .iter()
                    .any(|verb| one.contains(verb));
                if !is_receipt {
                    out.push_str(one);
                }
                rest = &frame[end..];
            }
            out.push_str(rest);
            out.into_bytes()
        }

        fn osc(verb: &str, payload: &str) -> Vec<u8> {
            format!("\u{1b}]7770;{verb}={payload}\u{1b}\\").into_bytes()
        }

        /// The wire contract (see the module doc), held against the real
        /// binary: every spec of every agent, fired with a payload carrying
        /// only its own `hook_event_name` (what production stdin looks like
        /// minus the scrape fields), must put exactly `spec.wire` on the tty —
        /// no more, no less, `toolfail` first. agy/Codex get the same
        /// payload: their explicit `--state` must win over any derivation an
        /// event-name collision with Claude's table would otherwise apply.
        /// Receipt frames are stripped by [`run`]; they are pinned by
        /// `receipt_specs_forward_the_payload_ahead_of_their_wire`.
        #[test]
        fn every_spec_emits_exactly_its_wire_contract() {
            let _binary = install_binary();
            for (agent, specs) in ALL_SPECS {
                let map = match *agent {
                    "claude" => claude_hook_map(),
                    "agy" => agy_hook_map(),
                    "grok" => grok_hook_map(),
                    "codex" => codex_hook_map(),
                    other => panic!("unhandled agent {other}"),
                };
                assert_eq!(map.len(), specs.len());
                for (spec, (event, matcher, cmd)) in specs.iter().zip(map) {
                    assert_eq!((spec.event, spec.matcher), (event, matcher));
                    let stdin = format!(r#"{{"hook_event_name":"{event}"}}"#);
                    let (_, written) = run(&cmd, true, None, Some(stdin.as_bytes()));
                    let mut expected: Vec<u8> = Vec::new();
                    if spec.codex_session {
                        use base64::Engine;
                        let encoded = base64::engine::general_purpose::STANDARD.encode(&stdin);
                        expected.extend(osc("codex-session", &format!("test-session:{encoded}")));
                    }
                    expected.extend(
                        spec.wire
                            .iter()
                            .flat_map(|(verb, payload)| osc(verb, payload)),
                    );
                    assert_eq!(
                        String::from_utf8_lossy(&written),
                        String::from_utf8_lossy(&expected),
                        "{agent} ({event}, {matcher:?}) did not emit its wire contract"
                    );
                }
            }
        }

        /// A receipt spec sends the whole payload (base64) ahead of its wire, in
        /// the frame shape each Rust consumer decodes; Claude's is closed by an
        /// empty piece carrying the same owner (`<TUIC_SESSION>:<pid>`).
        #[test]
        fn receipt_specs_forward_the_payload_ahead_of_their_wire() {
            use base64::Engine;
            let _binary = install_binary();
            for (agent, specs) in ALL_SPECS {
                let map = match *agent {
                    "claude" => claude_hook_map(),
                    "agy" => agy_hook_map(),
                    "grok" => grok_hook_map(),
                    "codex" => codex_hook_map(),
                    other => panic!("unhandled agent {other}"),
                };
                for (spec, (event, _, cmd)) in specs.iter().zip(map) {
                    if spec.receipt == Receipt::None {
                        continue;
                    }
                    let stdin = format!(r#"{{"hook_event_name":"{event}"}}"#);
                    let encoded = base64::engine::general_purpose::STANDARD.encode(&stdin);
                    let (_, written) = run_raw(&cmd, true, None, Some(stdin.as_bytes()));
                    let text = String::from_utf8_lossy(&written).into_owned();
                    let wire = spec
                        .wire
                        .iter()
                        .fold(String::new(), |mut out, (verb, payload)| {
                            use std::fmt::Write as _;
                            let _ = write!(out, "\u{1b}]7770;{verb}={payload}\u{1b}\\");
                            out
                        });
                    match spec.receipt {
                        Receipt::Claude => {
                            let first = "\u{1b}]7770;claude-hook=test-session:".to_string();
                            assert!(text.starts_with(&first), "{agent} {event}: {text:?}");
                            let body = &text[first.len()..];
                            let (pid, rest) = body.split_once(':').expect("pid");
                            assert!(pid.chars().all(|c| c.is_ascii_digit()), "{text:?}");
                            let payload_frame = format!("{encoded}\u{1b}\\");
                            assert!(
                                rest.starts_with(&payload_frame),
                                "{agent} {event}: {text:?}"
                            );
                            let closer = format!(
                                "\u{1b}]7770;claude-hook=test-session:{pid}:\u{1b}\\{wire}"
                            );
                            assert_eq!(&rest[payload_frame.len()..], closer, "{agent} {event}");
                        }
                        Receipt::Grok => assert_eq!(
                            text,
                            format!("\u{1b}]7770;grok-hook=test-session:{encoded}\u{1b}\\{wire}")
                        ),
                        Receipt::CodexTool => assert_eq!(
                            text,
                            format!("\u{1b}]7770;codex-tool=test-session:{encoded}\u{1b}\\{wire}")
                        ),
                        Receipt::None => unreachable!(),
                    }
                }
            }
        }

        /// The binary's `--codex-session` frame must be byte-identical to the
        /// shell flavour's (`codex_identity_command`) for a recorded native
        /// payload — no Claude-table scrape of Codex's `session_id`/`cwd`.
        #[test]
        fn codex_identity_matches_the_shell_flavour_byte_for_byte() {
            let _binary = install_binary();
            let native = include_bytes!("fixtures/chat_view/codex/session-start.json");
            for (event, state) in [("SessionStart", "busy"), ("UserPromptSubmit", "prompt")] {
                let map = codex_hook_map();
                let cmd = &map.iter().find(|(e, _, _)| *e == event).unwrap().2;
                assert!(cmd.contains("--codex-session"), "{cmd}");
                let (_, written) = run(cmd, true, None, Some(native));
                use base64::Engine;
                let encoded = base64::engine::general_purpose::STANDARD.encode(native);
                assert_eq!(
                    String::from_utf8_lossy(&written),
                    format!(
                        "\x1b]7770;codex-session=test-session:{encoded}\x1b\\\x1b]7770;state={state}\x1b\\"
                    ),
                    "{event}"
                );
            }
        }

        #[test]
        fn every_map_entry_exits_zero_without_tuic_session() {
            let _binary = install_binary();
            for (_, _, cmd) in claude_hook_map()
                .into_iter()
                .chain(agy_hook_map())
                .chain(grok_hook_map())
                .chain(codex_hook_map())
            {
                let (code, written) = run(&cmd, false, None, None);
                assert_eq!(code, 0, "must exit 0 even without TUIC_SESSION: {cmd}");
                assert!(
                    written.is_empty(),
                    "must write nothing without TUIC_SESSION: {cmd}"
                );
            }
        }

        #[test]
        fn every_map_entry_exits_zero_when_the_binary_is_missing() {
            // No install_binary() call — tuic_hook_binary_path() resolves to
            // a stable path with nothing at it. The `[ -x "$B" ]` guard must
            // skip the spawn cleanly rather than surface a "command not
            // found" from the agent's hook runner.
            let dir = TempDir::new().unwrap();
            let _guard = crate::config::set_config_dir_override(dir.path().to_path_buf());
            // Only the sidecar entries (all of them on a desktop build): a
            // shell entry would resolve the test runner's own tty instead of
            // the redirected one.
            for (_, _, cmd) in claude_hook_map()
                .into_iter()
                .filter(|(_, _, cmd)| cmd.contains(r#"[ -x "$B" ]"#))
            {
                let (code, written) = run(&cmd, true, None, None);
                assert_eq!(
                    code, 0,
                    "must exit 0 even if tuic-hook isn't installed yet: {cmd}"
                );
                assert_eq!(written, [] as [u8; 0]);
            }
        }

        #[test]
        fn stop_failure_writes_toolfail_before_state_on_the_actual_wire() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "StopFailure")
                .expect("StopFailure entry present");
            let stdin = br#"{"hook_event_name":"StopFailure"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [osc("toolfail", "1"), osc("state", "idle")].concat();
            assert_eq!(
                written, expected,
                "toolfail must be the first bytes on the wire, before state=idle"
            );
        }

        /// The scrape half of the Stop/StopFailure wire contract: when the
        /// payload carries `background_tasks`, the real binary writes `bgtasks`
        /// (statuses only, for older receivers) and then `bgtasksummary`
        /// (`type/status` pairs with counts, so pty.rs can tell an idle Agent
        /// Teams teammate from real background work), both before `state`
        /// (after `toolfail` on StopFailure). The other spec'd events never
        /// emit either verb, even with the field present.
        #[test]
        fn stop_with_background_tasks_writes_bgtasks_and_bgtasksummary_before_state_on_the_actual_wire()
         {
            let _binary = install_binary();
            let map = claude_hook_map();
            let tasks = r#"[{"type":"teammate","status":"running"},{"type":"shell","status":"completed"},{"type":"teammate","status":"running"}]"#;
            let cmd_for = |event: &str| {
                map.iter()
                    .find(|(e, m, _)| *e == event && m.is_empty())
                    .unwrap_or_else(|| panic!("{event} entry present"))
                    .2
                    .clone()
            };

            let stdin = format!(r#"{{"hook_event_name":"Stop","background_tasks":{tasks}}}"#);
            let (code, written) = run(&cmd_for("Stop"), true, None, Some(stdin.as_bytes()));
            assert_eq!(code, 0);
            let expected = [
                osc("bgtasks", "running%2Ccompleted%2Crunning"),
                osc(
                    "bgtasksummary",
                    "teammate%2Frunning%2A2%2Cshell%2Fcompleted",
                ),
                osc("state", "idle"),
            ]
            .concat();
            assert_eq!(
                String::from_utf8_lossy(&written),
                String::from_utf8_lossy(&expected)
            );

            let stdin =
                format!(r#"{{"hook_event_name":"StopFailure","background_tasks":{tasks}}}"#);
            let (code, written) = run(&cmd_for("StopFailure"), true, None, Some(stdin.as_bytes()));
            assert_eq!(code, 0);
            let expected = [
                osc("toolfail", "1"),
                osc("bgtasks", "running%2Ccompleted%2Crunning"),
                osc(
                    "bgtasksummary",
                    "teammate%2Frunning%2A2%2Cshell%2Fcompleted",
                ),
                osc("state", "idle"),
            ]
            .concat();
            assert_eq!(
                String::from_utf8_lossy(&written),
                String::from_utf8_lossy(&expected)
            );

            // An empty array is a real "nothing outstanding" observation: both
            // verbs still emit, with empty payloads.
            let (_, written) = run(
                &cmd_for("Stop"),
                true,
                None,
                Some(br#"{"hook_event_name":"Stop","background_tasks":[]}"#),
            );
            assert_eq!(
                written,
                [
                    osc("bgtasks", ""),
                    osc("bgtasksummary", ""),
                    osc("state", "idle")
                ]
                .concat()
            );

            for spec in ALL_SPECS
                .iter()
                .filter(|(agent, _)| *agent == "claude")
                .flat_map(|(_, specs)| specs.iter())
                .filter(|s| s.event != "Stop" && s.event != "StopFailure")
            {
                let (_, _, cmd) = map
                    .iter()
                    .find(|(e, m, _)| *e == spec.event && *m == spec.matcher)
                    .expect("map entry for spec");
                let stdin = format!(
                    r#"{{"hook_event_name":"{}","background_tasks":{tasks}}}"#,
                    spec.event
                );
                let (_, written) = run(cmd, true, None, Some(stdin.as_bytes()));
                let written = String::from_utf8_lossy(&written);
                assert!(
                    !written.contains("bgtasks=") && !written.contains("bgtasksummary="),
                    "({}, {:?}) must not scrape background_tasks: {written:?}",
                    spec.event,
                    spec.matcher
                );
            }
        }

        #[test]
        fn post_tool_use_failure_extracts_exit_code_from_stdin_json_natively() {
            let _binary = install_binary();
            let cmd = &derived_binary_command();

            // Claude Code's real PostToolUseFailure schema (v2.1.245) is
            // {tool_name, tool_input, tool_use_id, error, is_interrupt?,
            // duration_ms?} — there is no `exit_code` field. This is the
            // honest shape a real fire sends, not a synthetic one no real
            // build ever produces.
            let (_, written) = run(
                cmd,
                true,
                None,
                Some(br#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"command failed"}"#),
            );
            assert_eq!(
                written,
                [osc("toolfail", "1"), osc("tool", "Bash")].concat(),
                "no exit_code in the real schema — falls back to the sentinel exit code 1; \
                 tool_name still scrapes independently"
            );

            let (_, written) = run(
                cmd,
                true,
                None,
                Some(br#"{"hook_event_name":"PostToolUseFailure"}"#),
            );
            assert_eq!(
                written,
                osc("toolfail", "1"),
                "missing exit_code must fall back to the sentinel exit code 1"
            );

            // Malformed/empty/absent stdin means `hook_event_name` itself
            // can't be read, so this fire can't even be identified as
            // PostToolUseFailure — nothing is derived, matching every other
            // event's behavior on unreadable stdin (see the trade-off note
            // on this map entry in `claude_hook_map`).
            let (_, written) = run(cmd, true, None, Some(b"not json"));
            assert!(written.is_empty(), "malformed stdin must derive nothing");

            let (_, written) = run(cmd, true, None, Some(b""));
            assert!(written.is_empty(), "empty stdin must derive nothing");

            let (_, written) = run(cmd, true, None, None);
            assert!(written.is_empty(), "absent stdin must derive nothing");
        }

        #[test]
        fn post_tool_use_failure_with_is_interrupt_writes_no_toolfail_on_the_real_wire() {
            // A user pressing Esc during a tool call fires PostToolUseFailure
            // with is_interrupt: true — a cancelled call, not a real failure.
            // End-to-end through the real compiled binary + real shell.
            let _binary = install_binary();
            let cmd = &derived_binary_command();

            let (code, written) = run(
                cmd,
                true,
                None,
                Some(br#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"interrupted","is_interrupt":true}"#),
            );
            assert_eq!(code, 0);
            let written_str = String::from_utf8_lossy(&written);
            assert!(
                !written_str.contains("toolfail="),
                "is_interrupt: true must write no toolfail bytes at all, got: {written_str:?}"
            );
            // The tool-name scrape is unaffected — still useful metadata.
            assert!(
                written.ends_with(&osc("tool", "Bash")),
                "got: {written_str:?}"
            );
        }

        #[test]
        fn session_start_extracts_session_metadata_from_stdin() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "SessionStart")
                .expect("SessionStart entry present");
            let stdin = br#"{"hook_event_name":"SessionStart","session_id":"abc123","cwd":"/tmp/proj","transcript_path":"/tmp/t.jsonl"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            // Metadata verbs land before `state` on the wire — build_emissions
            // (tuic-hook) only hoists `toolfail` ahead of `state`; every other
            // verb keeps insertion order, and order carries no meaning here
            // since pty.rs treats each AgentMetadata verb independently.
            let expected = [
                osc("ccsession", "abc123"),
                osc("cwd", "%2Ftmp%2Fproj"),
                osc("transcript", "%2Ftmp%2Ft.jsonl"),
                osc("state", "busy"),
            ]
            .concat();
            assert_eq!(written, expected);
        }

        #[test]
        fn session_end_extracts_session_metadata_title_and_reason_from_stdin() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "SessionEnd")
                .expect("SessionEnd entry present");
            let stdin = br#"{"hook_event_name":"SessionEnd","session_id":"abc123","cwd":"/tmp/proj","transcript_path":"/tmp/t.jsonl","session_title":"file-locations","reason":"exit"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [
                osc("ccsession", "abc123"),
                osc("cwd", "%2Ftmp%2Fproj"),
                osc("transcript", "%2Ftmp%2Ft.jsonl"),
                osc("cctitle", "file-locations"),
                osc("ccend", "exit"),
                osc("state", "idle"),
            ]
            .concat();
            assert_eq!(written, expected);
        }

        #[test]
        fn pre_tool_use_extracts_tool_name_from_stdin() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, m, _)| *e == "PreToolUse" && m.contains("AskUserQuestion"))
                .expect("PreToolUse entry present");
            let stdin = br#"{"hook_event_name":"PreToolUse","tool_name":"AskUserQuestion"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [osc("tool", "AskUserQuestion"), osc("state", "awaiting")].concat();
            assert_eq!(written, expected);
        }

        #[test]
        fn post_tool_use_extracts_tool_name_from_stdin_via_derivation() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "PostToolUse")
                .expect("PostToolUse entry present");
            let stdin = br#"{"hook_event_name":"PostToolUse","tool_name":"Bash"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [osc("tool", "Bash"), osc("state", "busy")].concat();
            assert_eq!(written, expected);
        }

        #[test]
        fn notification_extracts_message_from_stdin_and_percent_encodes_it() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, m, _)| *e == "Notification" && m.is_empty())
                .expect("all-notifications Notification entry present");
            let stdin = br#"{"hook_event_name":"Notification","message":"needs input; now"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [
                osc("notify", "needs%20input%3B%20now"),
                osc("state", "awaiting"),
            ]
            .concat();
            assert_eq!(written, expected);
        }

        /// Real-binary wire for the `notification_type` scrape (e256f8cfe):
        /// `notify`, then `notifytype`, then `state=awaiting`, all in one
        /// write — the order `pty.rs`'s `pending_notify_message`/
        /// `pending_notification_type` stash relies on to classify the
        /// awaiting fire (`notification_awaiting_outcome`).
        #[test]
        fn notification_scrapes_notification_type_before_state_on_the_actual_wire() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, m, _)| *e == "Notification" && m.is_empty())
                .expect("all-notifications Notification entry present");
            let stdin = br#"{"hook_event_name":"Notification","message":"Claude is waiting for your input","notification_type":"idle_prompt"}"#;
            let (code, written) = run(cmd, true, None, Some(stdin));
            assert_eq!(code, 0);
            let expected = [
                osc("notify", "Claude%20is%20waiting%20for%20your%20input"),
                osc("notifytype", "idle_prompt"),
                osc("state", "awaiting"),
            ]
            .concat();
            assert_eq!(
                String::from_utf8_lossy(&written),
                String::from_utf8_lossy(&expected)
            );
        }

        #[test]
        fn help_flag_prints_something_and_exits_zero_without_tuic_session() {
            let _binary = install_binary();
            let bin = find_real_binary();
            let out = tuic_ipc::process::background_command(bin)
                .arg("--help")
                .env_remove("TUIC_SESSION")
                .output()
                .expect("run tuic-hook --help");
            assert!(out.status.success());
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(!text.is_empty());
            assert!(text.contains("--state"));
        }

        /// A failed tool call's `tool_response` can legitimately carry a
        /// large stdout/stderr capture ahead of `exit_code` in the JSON —
        /// this is the realistic version of "PostToolUseFailure's payload is
        /// larger than the old 64 KiB cap", which would previously have lost
        /// the entire fire's derivation (not just `toolfail`, see the
        /// module-doc trade-off note). Confirms the raised
        /// `MAX_STDIN_BYTES` (1 MiB) actually covers a realistic large
        /// payload rather than only a synthetic small one.
        #[test]
        fn post_tool_use_failure_still_derives_correctly_with_a_large_but_under_cap_payload() {
            let _binary = install_binary();
            let cmd = &derived_binary_command();
            let filler = "x".repeat(500 * 1024);
            let stdin = format!(
                r#"{{"hook_event_name":"PostToolUseFailure","tool_response":{{"stdout":"","stderr":"{filler}"}},"exit_code":42}}"#
            );
            let (code, written) = run(cmd, true, None, Some(stdin.as_bytes()));
            assert_eq!(code, 0);
            assert_eq!(written, osc("toolfail", "42"));
        }

        /// The other side of the same trade-off: a payload that genuinely
        /// exceeds `MAX_STDIN_BYTES` must still degrade gracefully — no
        /// panic, no hang, exit 0, and (since `hook_event_name` itself is
        /// pushed past the truncation point here) nothing derived, exactly
        /// like any other unparseable stdin.
        #[test]
        fn oversized_stdin_past_the_cap_degrades_to_no_derivation_not_a_crash() {
            let _binary = install_binary();
            let map = claude_hook_map();
            let (_, _, cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "Stop")
                .expect("Stop entry present");
            // Filler before hook_event_name guarantees truncation cuts the
            // JSON off before that field is ever read.
            let filler = "x".repeat(2 * 1024 * 1024);
            let stdin = format!(r#"{{"padding":"{filler}","hook_event_name":"Stop"}}"#);
            let (code, written) = run(cmd, true, None, Some(stdin.as_bytes()));
            assert_eq!(code, 0, "must still exit 0 on a too-large payload");
            assert!(
                written.is_empty(),
                "truncated-past-the-cap stdin must derive nothing, not panic or hang"
            );
        }

        /// agy/Codex's hook-invocation stdin-closing behavior has
        /// never been verified — before derivation, their entries never
        /// called `read_stdin_json()` at all (bare `--state`, no
        /// `--emit-*`/`--toolfail-from-stdin`), so this path was previously
        /// unreachable for them. Now every fire reads stdin unconditionally.
        /// If a caller spawns the hook with stdin inherited from an open tty
        /// rather than piped-then-closed, this proves the read still can't
        /// hang the process past its bounded timeout (`STDIN_READ_TIMEOUT`
        /// in `crates/tuic-hook/src/main.rs`) — the never-block invariant
        /// this whole binary exists to guarantee.
        #[test]
        fn stdin_read_has_a_bounded_timeout_when_the_caller_never_closes_it() {
            let _binary = install_binary();
            let bin = find_real_binary();
            let tty_file = NamedTempFile::new().expect("temp tty file");
            let mut child = tuic_ipc::process::background_command(bin)
                .arg("--state")
                .arg("busy")
                .env("TUIC_SESSION", "test-session")
                .env("TUIC_HOOK_TTY", tty_file.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn tuic-hook");
            // Deliberately keep the write end of the stdin pipe open — never
            // written to, never dropped — simulating a caller whose hook
            // invocation never sends EOF.
            let _stdin_handle = child.stdin.take().expect("stdin");

            let start = std::time::Instant::now();
            let mut exited = false;
            for _ in 0..40 {
                if child.try_wait().expect("try_wait").is_some() {
                    exited = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let elapsed = start.elapsed();
            if !exited {
                let _ = child.kill();
            }
            assert!(exited, "tuic-hook must exit even if stdin is never closed");
            assert!(
                elapsed < std::time::Duration::from_secs(2),
                "must not block on stdin beyond its read timeout: took {elapsed:?}"
            );
        }

        /// FIXED (wip 2026-09-15, ported from wip's Gemini collision test, B5):
        /// `tuic-hook`'s `DERIVATIONS` table used to be matched purely on the
        /// `hook_event_name` string, with no per-agent scoping, and agy's
        /// `Stop` is spelled like Claude's. A leaked `message`/
        /// `notification_type` scrape would feed
        /// `pty.rs::notification_awaiting_outcome`'s confidence classifier, not
        /// just inert metadata.
        ///
        /// Every generated binary hook command now carries an explicit
        /// `--agent` (`agy_hook_map()`'s entries pass `--agent agy`), and
        /// `find_derivation` (`crates/tuic-hook/src/main.rs`) filters on
        /// `event == name && agent == agent` — so `DERIVATIONS`' Claude-only
        /// rows can never match an agy-tagged invocation, whatever
        /// `hook_event_name` its payload carries. This test pins it: a
        /// same-named agy event produces ONLY what `agy_hook_map()` asked for
        /// (`--state`), never a Claude-shaped scrape.
        #[test]
        fn agy_stop_name_collision_with_claude_derivations_is_scoped_away() {
            let _binary = install_binary();
            let map = agy_hook_map();
            for (event, state) in [("Stop", "idle"), ("PreInvocation", "busy")] {
                let (_, _, cmd) = map
                    .iter()
                    .find(|(e, _, _)| *e == event)
                    .expect("agy entry present");
                let stdin = format!(
                    r#"{{"hook_event_name":"{event}","session_id":"agy-1","cwd":"/tmp","message":"m"}}"#
                );
                let (_, written) = run(cmd, true, None, Some(stdin.as_bytes()));
                assert_eq!(written, osc("state", state), "{event}");
            }

            // A payload naming itself after Claude's scraping `Notification` row
            // must not inherit its `message`/`notification_type` scrapes either.
            let (_, _, stop_cmd) = map
                .iter()
                .find(|(e, _, _)| *e == "Stop")
                .expect("agy entry present");
            for stdin in [
                br#"{"hook_event_name":"Notification","message":"unexpected but present"}"#
                    .as_slice(),
                br#"{"hook_event_name":"Notification","notification_type":"idle_prompt"}"#
                    .as_slice(),
            ] {
                let (_, written) = run(stop_cmd, true, None, Some(stdin));
                assert_eq!(
                    written,
                    osc("state", "idle"),
                    "agy's --agent tag keeps DERIVATIONS' Claude-only Notification row from matching"
                );
            }
        }

        /// Companion to the collision-scoping test above: a REAL Claude
        /// invocation (the common, intended case) must still get its
        /// derivation-driven scrapes — proves the `--agent` scoping fix
        /// didn't accidentally break Claude's own matching in the process of
        /// fixing Gemini's.
        #[test]
        fn claude_notification_still_scrapes_message_and_notification_type() {
            let _binary = install_binary();
            let map = claude_hook_map();
            // The bare-matcher row: `permission_prompt` is receipt-only (`--no-state`).
            let (_, _, notification_cmd) = map
                .iter()
                .find(|(e, m, _)| *e == "Notification" && m.is_empty())
                .expect("claude map must have a bare Notification entry");

            let stdin = br#"{"hook_event_name":"Notification","message":"hello","notification_type":"idle_prompt"}"#;
            let (_, written) = run(notification_cmd, true, None, Some(stdin));
            assert_eq!(
                written,
                [
                    osc("notify", "hello"),
                    osc("notifytype", "idle_prompt"),
                    osc("state", "awaiting"),
                ]
                .concat(),
                "Claude's own Notification derivation must still scrape both \
                 fields — only cross-agent matching was scoped away, not \
                 Claude's own"
            );
        }
    }
}

#[cfg(test)]
#[path = "agent_hook_codex_tests.rs"]
mod codex_tests;

#[cfg(test)]
#[path = "agent_hook_claude_tests.rs"]
mod claude_tests;

#[cfg(test)]
#[path = "agent_hook_channel_tests.rs"]
mod channel_tests;

#[cfg(test)]
#[path = "agent_hook_windows_tests.rs"]
mod windows_tests;
