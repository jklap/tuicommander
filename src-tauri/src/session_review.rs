//! Session Diff Review — reconstructs a step-by-step, per-file edit review
//! from a Claude Code session transcript.
//!
//! See `docs/backend/session-review.md` for the full format reference: the
//! transcript record shapes, the two format traps (an empty `structuredPatch`
//! on file creation, and a bare-string `toolUseResult` for Bash calls), the
//! base-resolution strategy, and the two revert mechanisms.
//!
//! # Design notes (deviations from the original design doc, made during
//! implementation for simplicity/robustness — the wire contract is unchanged)
//!
//! - **Base resolution does not key off `file-history-delta`'s `backupFileName`
//!   being present/absent.** The transcript itself already carries an
//!   unambiguous, always-available signal: a `Write` tool result's own `type`
//!   field is `"create"` only when the file did not exist before that write.
//!   So the *first* recorded edit for a path having [`StepKind::Create`] is
//!   both necessary and sufficient to know the file did not exist at session
//!   start — no `file-history` lookup required. `file-history` backups are
//!   still read (best-effort, since Claude Code prunes them) and used for two
//!   things: (a) the byte-exact `restore_backup` revert method, and (b) as
//!   tier 1 of base resolution when a plain-text diff base is wanted for a
//!   file that existed before the session (an `Edit` was the first touch).
//! - **A cache is a simple `(len, mtime)`-validated full-review cache**, not
//!   an incremental byte-offset-resume cache. Transcripts are re-scanned in
//!   full on a cache miss. Given the byte-level pre-filter in
//!   [`line_is_interesting`] (which rejects the vast majority of a
//!   transcript's lines — `attachment`/`assistant`/`system` records — before
//!   any JSON parsing), a full re-scan is fast enough that incremental resume
//!   was not worth the added complexity and failure surface for a first
//!   version. The cache still avoids re-parsing on every poll of a session
//!   that hasn't changed.

use crate::diff_options::DiffOptions;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tuic_ipc::paths::CanonicalPath as _;

// ─────────────────────────── Wire types ─────────────────────────────────────

/// One Claude Code session available for review in a given repo.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionSummary {
    pub session_id: String,
    pub transcript_path: String,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub title: Option<String>,
    pub last_prompt: Option<String>,
    pub size_bytes: u64,
    pub edit_count: Option<u32>,
    pub file_count: Option<u32>,
    pub has_subagents: bool,
    /// The TUIC PTY session currently running this Claude session, if any —
    /// resolved from `AppState::tuic_session_for_claude_session`, which this
    /// disk-reading module has no access to. Always `None` from
    /// `list_review_sessions_impl` itself; populated by each transport-layer
    /// caller that does have `AppState` — the `list_review_sessions` Tauri
    /// command and the `list_sessions_http` HTTP route both do this today, by
    /// calling `*_impl` and then filling this field in per session.
    pub tuic_session_id: Option<String>,
}

/// What one tool call did to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum StepKind {
    /// `Write` with `toolUseResult.type == "create"` — the file did not exist.
    Create,
    /// `Write` with `toolUseResult.type == "update"` — a whole-file overwrite.
    Overwrite,
    /// `Edit` — a single `old_string` → `new_string` substitution.
    Edit,
}

/// One file mutation, in transcript order.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct EditStep {
    /// 0-based position in the session-wide chronological order. Display
    /// only — `tool_use_id` is the stable handle used for revert.
    pub step_index: u32,
    pub tool_use_id: String,
    pub timestamp: Option<String>,
    pub kind: StepKind,
    pub abs_path: String,
    pub rel_path: Option<String>,
    pub in_repo: bool,
    /// A `git apply`-able unified diff for this step alone. Empty when the
    /// step was a no-op (e.g. an Edit whose `old_string`/`new_string` were
    /// identical).
    pub patch: String,
    pub additions: u32,
    pub deletions: u32,
    pub is_sidechain: bool,
    pub agent_name: Option<String>,
    pub user_modified: bool,
    pub replace_all: bool,
    /// Which turn (one user prompt, or the equivalent for a subagent — see
    /// `assign_turns`) this step belongs to. Turn indices increase
    /// monotonically in chronological order across the whole session,
    /// main and subagent steps interleaved.
    pub turn_index: u32,
    /// The turn's own start time, when known — either the real prompt
    /// record's timestamp, or (fallback) this step's own timestamp.
    pub turn_started_at: Option<String>,
    /// First line of the turn's prompt text, truncated to 160 chars.
    /// `None` for a turn whose prompt record couldn't be resolved (a
    /// subagent's own turn, or a promptId-missing fallback bucket).
    pub prompt_preview: Option<String>,
    /// The raw hex subagent id (same value as `agent_name` above — kept as
    /// a second, more clearly-named field for the frontend rather than
    /// repurposing `agent_name`, which predates this and is read elsewhere
    /// by that name already). `None` for a main-session step.
    pub agent_id: Option<String>,
    /// A human-readable name for whichever agent made this edit: the
    /// subagent's own `meta.json` name/description/agentType (falling back
    /// to its raw hex id) for a sidechain step, or the session's own title
    /// (falling back to the literal `"main"`) for a main-session step —
    /// either way, never the bare UUID a caller would otherwise have to
    /// show.
    pub agent_display_name: Option<String>,
}

/// Where the session-start content of a file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BaseSource {
    /// A byte-exact `~/.claude/file-history/<session>/<name>@v1` backup.
    Backup,
    /// The first recorded edit for this path was a [`StepKind::Create`].
    CreatedInSession,
    /// The first edit's `toolUseResult.originalFile` was present.
    ToolResult,
    /// Reverse-folded from the current on-disk content.
    Reconstructed,
    /// None of the above worked — no cumulative diff is offered.
    Unknown,
}

/// Net effect of the whole session on one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NetChange {
    Added,
    Modified,
    /// Base == final. Every step cancelled out. Steps are still listed.
    Unchanged,
    /// The file is gone from disk now.
    Deleted,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct FileReview {
    pub abs_path: String,
    pub rel_path: Option<String>,
    pub in_repo: bool,
    pub display_path: String,
    pub net_change: NetChange,
    pub base_source: BaseSource,
    pub cumulative_patch: String,
    pub additions: u32,
    pub deletions: u32,
    pub step_indices: Vec<u32>,
    /// True when the file's current on-disk content doesn't match what
    /// folding the transcript forward from `base` would produce — i.e.
    /// something outside this session touched it since.
    pub drifted_from_disk: bool,
    /// True when a `@v1` backup exists on disk right now.
    pub backup_available: bool,
    pub is_binary: bool,
    /// A short, stable fingerprint of this file's current review state — a
    /// hash of `cumulative_patch` plus the last touching step's
    /// `tool_use_id`. Lets a caller detect "did this file's content
    /// actually change" between two reviews without diffing the patch text
    /// itself (used for the live-refresh flash/highlight feature).
    pub revision: String,
}

/// One user prompt's worth of edits — see `assign_turns` for how a step is
/// assigned to a turn.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct TurnSummary {
    pub turn_index: u32,
    pub started_at: Option<String>,
    pub prompt_preview: Option<String>,
    pub step_indices: Vec<u32>,
    pub additions: u32,
    pub deletions: u32,
    /// Display/rel path of every file touched in this turn, first-touch order.
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionReview {
    pub session_id: String,
    pub transcript_path: String,
    pub repo_path: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub title: Option<String>,
    pub steps: Vec<EditStep>,
    pub files: Vec<FileReview>,
    /// Non-fatal parse problems — render as a dismissible banner, never swallow.
    pub warnings: Vec<String>,
    pub included_subagents: bool,
    /// See `SessionSummary::tuic_session_id` — same "populated by the
    /// transport-layer caller, not by the `_impl` function" note.
    pub tuic_session_id: Option<String>,
    /// One entry per distinct turn, in the same order turns first appear in
    /// `steps` (which is itself chronological, so this is turn_index order).
    pub turns: Vec<TurnSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RevertResult {
    pub applied: bool,
    /// `"git_apply_reverse"` | `"string_substitution"` | `"restore_backup"`
    /// | `"write_base"` | `"delete_file"`.
    pub method: String,
    pub abs_path: String,
    pub message: Option<String>,
}

// ─────────────────────────── Discovery helpers ──────────────────────────────

/// Reject anything that isn't a bare UUID before it's used as a path
/// component. `session_id` is caller-supplied on every public command in this
/// module and is joined directly into a filesystem path
/// (`project_dir.join(format!("{session_id}.jsonl"))`,
/// `project_dir.join(session_id).join("subagents")`) — without this check a
/// crafted `session_id` like `"../../other-project/other-uuid"` reads a
/// completely different project's session transcript instead of one under
/// the caller's own `repo_path`. Every command that accepts a `session_id`
/// directly from the transport (not one this module derived itself by
/// listing a directory) must call this before using it in any path join.
pub(crate) fn validate_session_id(session_id: &str) -> Result<(), String> {
    let bytes = session_id.as_bytes();
    let valid = bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes.iter().enumerate().all(|(i, &b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        });
    if valid {
        Ok(())
    } else {
        Err(format!("Invalid session id: {session_id:?}"))
    }
}

/// `<projects>/<slug>/` for a repo path, honoring `CLAUDE_CONFIG_DIR`.
pub(crate) fn project_dir_for(repo_path: &str, cfg: Option<&str>) -> Option<PathBuf> {
    let path =
        crate::agent_session::claude_project_dir(repo_path.to_string(), cfg.map(String::from))
            .ok()?;
    Some(PathBuf::from(path))
}

/// `<projects>/<slug>/<session_id>/subagents/*.jsonl`, sorted; empty when absent.
fn subagent_transcripts(project_dir: &Path, session_id: &str) -> Vec<PathBuf> {
    let dir = project_dir.join(session_id).join("subagents");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
        .collect();
    files.sort();
    files
}

/// A subagent transcript's display name, derived from its filename
/// (`agent-<id>.jsonl` → `<id>`) — a bare filename stem would read as
/// "agent-worker1" instead of the friendlier "worker1".
fn subagent_name_from_path(p: &Path) -> Option<String> {
    let stem = p.file_stem()?.to_str()?;
    Some(stem.strip_prefix("agent-").unwrap_or(stem).to_string())
}

/// Fields read from a subagent's sibling `agent-<id>.meta.json`, when
/// present. Both fields are independently optional: a meta.json can exist
/// with no useful name (falls back to the hex id at the call site), and
/// `tool_use_id` can be missing on an older format.
#[derive(Debug, Clone, Default)]
struct SubagentMetaInfo {
    /// `name` -> `description` -> `agentType`, first one present.
    display_name: Option<String>,
    /// The id of the parent transcript's Agent/Task tool_use call that
    /// spawned this subagent — used to look up that call's own `promptId`
    /// in the parent's `TranscriptScan::tool_result_prompt_ids`.
    tool_use_id: Option<String>,
}

/// `<subagent>.jsonl` -> its sibling `<subagent>.meta.json`, if present and
/// parseable. Never fails loudly — a missing or malformed meta.json just
/// means the caller falls back to the raw hex id and an unresolved turn.
fn read_subagent_meta(transcript: &Path) -> SubagentMetaInfo {
    let meta_path = transcript.with_extension("meta.json");
    let Some(bytes) = read_file_capped(&meta_path, MAX_SUBAGENT_META_BYTES) else {
        return SubagentMetaInfo::default();
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return SubagentMetaInfo::default();
    };
    let display_name = v
        .get("name")
        .and_then(|s| s.as_str())
        .or_else(|| v.get("description").and_then(|s| s.as_str()))
        .or_else(|| v.get("agentType").and_then(|s| s.as_str()))
        .map(String::from);
    let tool_use_id = v
        .get("toolUseId")
        .and_then(|s| s.as_str())
        .map(String::from);
    SubagentMetaInfo {
        display_name,
        tool_use_id,
    }
}

/// Largest `agent-<id>.meta.json` read. A real one is a few hundred bytes;
/// anything bigger is not a meta file and is ignored rather than loaded.
const MAX_SUBAGENT_META_BYTES: u64 = 64 * 1024;

/// Largest `@v1` session-start backup read. Claude Code backs up source files
/// it is about to edit; one past this is treated as "no backup" (the base
/// falls back to the next resolution tier) instead of being pulled into memory
/// — the backup's name comes from transcript content, and the review is built
/// on every open of the Session Diff tab.
const MAX_BACKUP_BYTES: u64 = 16 * 1024 * 1024;

/// Read a regular file of at most `cap` bytes: `None` for a missing file, a
/// non-regular file, or one larger than `cap` (checked on the opened handle
/// before reading, and the read itself is bounded by `take`, so a file that
/// grows in between still can't exceed it).
fn read_file_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > cap {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(cap).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// A transcript-supplied `backupFileName` is only ever a bare file name
/// inside `file-history/<session_id>/` (Claude Code writes `<hash>@v<n>`).
/// Anything with a separator, a `.`/`..` component, a drive prefix, or a NUL
/// is refused, so a crafted transcript can't make the review read (and a
/// revert then write back) an arbitrary file's bytes.
fn is_bare_backup_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0', ':'])
}

/// `~/.claude/file-history/<session_id>/<backup_file_name>` (or the
/// `CLAUDE_CONFIG_DIR` equivalent). `None` for a `backup_file_name` that
/// isn't a bare file name (see `is_bare_backup_file_name`).
fn backup_path(session_id: &str, backup_file_name: &str, cfg: Option<&str>) -> Option<PathBuf> {
    if !is_bare_backup_file_name(backup_file_name) {
        return None;
    }
    let base = claude_config_base(cfg)?;
    Some(
        base.join("file-history")
            .join(session_id)
            .join(backup_file_name),
    )
}

/// `CLAUDE_CONFIG_DIR` when given, else `~/.claude`.
fn claude_config_base(cfg: Option<&str>) -> Option<PathBuf> {
    match cfg {
        Some(dir) => Some(PathBuf::from(dir)),
        None => Some(dirs::home_dir()?.join(".claude")),
    }
}

/// The directories a revert may write into or delete from, canonicalized:
/// the git repo/worktree containing `repo_path` (and, for a linked worktree,
/// its main checkout), every registered repository, and Claude's own
/// `plans/` directory (the out-of-repo file a session most often edits).
fn revert_roots(repo_path: &str, cfg: Option<&str>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(repo) = Path::new(repo_path).canonicalize_verbatim()
        && let Some(git_root) = tuic_git::git::find_repo_root(&repo)
    {
        roots.push(tuic_git::git::canonical_repo_root(&git_root));
        roots.push(git_root);
    }
    roots.extend(
        crate::config::registered_repo_paths()
            .into_iter()
            .filter_map(|p| PathBuf::from(p).canonicalize_verbatim().ok()),
    );
    if let Some(plans) =
        claude_config_base(cfg).and_then(|b| b.join("plans").canonicalize_verbatim().ok())
    {
        roots.push(plans);
    }
    roots.retain(|r| r.parent().is_some()); // never `/` itself
    roots.sort();
    roots.dedup();
    roots
}

/// Resolve the file a revert is about to write or delete, refusing anything
/// outside `revert_roots` — the transcript names the path, so this is the
/// line between "undo this session's edit" and "write/delete any file the
/// user can". The caller has already checked that the path is one the
/// transcript touched. Refuses a relative path, any `.`/`..` component, a
/// symlink at the leaf (never written or deleted through), and a parent that
/// resolves (through symlinks) outside every root. Returns the resolved
/// `canonical_parent/name` the caller must operate on.
pub(crate) fn resolve_revert_target(
    repo_path: &str,
    abs_path: &str,
    cfg: Option<&str>,
) -> Result<PathBuf, String> {
    use std::path::Component;
    let refused =
        || format!("Refusing to modify {abs_path}: outside the repository and allowed directories");
    let path = Path::new(abs_path);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(refused());
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(refused());
    };
    let canonical_parent = parent.canonicalize_verbatim().map_err(|_| refused())?;
    if !revert_roots(repo_path, cfg)
        .iter()
        .any(|root| canonical_parent.starts_with(root))
    {
        return Err(refused());
    }
    let target = canonical_parent.join(name);
    if let Ok(meta) = std::fs::symlink_metadata(&target)
        && !meta.file_type().is_file()
    {
        return Err(format!("Refusing to modify {abs_path}: not a regular file"));
    }
    Ok(target)
}

// ─────────────────────────── Parsing ────────────────────────────────────────

/// Cheap byte pre-filter. A transcript line is worth JSON-parsing only if it
/// could carry an edit or a backup delta — rejects the vast majority of a
/// multi-megabyte transcript (attachment/assistant/system records) without
/// allocating.
#[inline]
fn line_is_interesting(line: &str) -> bool {
    line.contains("\"toolUseResult\"")
        || line.contains("\"file-history-delta\"")
        || line.contains("\"custom-title\"")
        || line.contains("\"last-prompt\"")
        // Real user-prompt records (no toolUseResult) — needed for turn
        // start times/previews. Real Claude Code transcripts write compact
        // JSON with no space after the colon, so this is exact, not a
        // loose guess; it also matches most toolUseResult-bearing "user"
        // records too (already let through above), so this only adds the
        // ones that were previously rejected: real human prompts.
        || line.contains("\"type\":\"user\"")
        // An assistant record that issues a tool_use call — needed so a
        // background-shaped Agent/Task call's spawning turn can be recovered
        // from `tool_call_prompt_ids` instead of only the (possibly much
        // later) turn its result happened to land in. Checking for both
        // substrings keeps the cheap pre-filter from admitting every
        // assistant text/thinking-only record too.
        || (line.contains("\"type\":\"assistant\"") && line.contains("\"tool_use\""))
}

/// Raw per-step facts lifted straight out of one `toolUseResult`.
#[derive(Debug, Clone)]
struct RawEdit {
    tool_use_id: String,
    timestamp: Option<String>,
    file_path: String,
    kind: StepKind,
    old_string: Option<String>,
    new_string: Option<String>,
    /// The full post-write content, for Create/Overwrite.
    content: Option<String>,
    original_file: Option<String>,
    replace_all: bool,
    user_modified: bool,
    is_sidechain: bool,
    agent_name: Option<String>,
    /// The record's own `structuredPatch` hunks, when present and non-empty.
    /// Only consulted today by the Edit fallback path (see
    /// `patch_from_structured_hunks`) — a Create/Overwrite always has its
    /// full post-content available and never needs it. Real Claude Code
    /// write results carry an empty `structuredPatch` (a known format trap,
    /// see the module doc comment), which is why an empty array is treated
    /// the same as absent rather than as "zero real hunks."
    structured_patch: Option<Vec<StructuredHunk>>,
    /// The transcript's `promptId` for this record, when present. Not
    /// consumed anywhere yet — parsed here so a later turn-grouping feature
    /// doesn't need a second pass over the transcript.
    #[allow(dead_code)]
    prompt_id: Option<String>,
}

/// One hunk from a transcript record's own `structuredPatch` array (the same
/// shape Claude Code's diff library emits): real file line numbers, plus
/// already-prefixed (`+`/`-`/` `) line text.
#[derive(Debug, Clone)]
struct StructuredHunk {
    old_start: i64,
    old_lines: i64,
    new_start: i64,
    new_lines: i64,
    lines: Vec<String>,
}

/// Parse a `toolUseResult.structuredPatch` array, if present and non-empty.
/// An absent or empty array (the normal case for Create/Overwrite, and for
/// any Edit whose hunks were resolvable through the disk-fold-based patch)
/// is treated as "no structured patch," not as a zero-hunk one.
fn parse_structured_patch(
    tur: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<StructuredHunk>> {
    let arr = tur.get("structuredPatch")?.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let mut hunks = Vec::with_capacity(arr.len());
    for h in arr {
        let old_start = h.get("oldStart")?.as_i64()?;
        let old_lines = h.get("oldLines")?.as_i64()?;
        let new_start = h.get("newStart")?.as_i64()?;
        let new_lines = h.get("newLines")?.as_i64()?;
        let lines: Vec<String> = h
            .get("lines")?
            .as_array()?
            .iter()
            .filter_map(|l| l.as_str().map(String::from))
            .collect();
        hunks.push(StructuredHunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines,
        });
    }
    Some(hunks)
}

/// Render a step's `structuredPatch` hunks directly as a unified diff body,
/// preserving their real file line numbers — used by the Edit fallback path
/// when fold/replay couldn't establish a session-start base, instead of
/// resynthesizing a from-scratch diff of the bare `old_string`/`new_string`
/// (which always starts at line 1, see `fallback_step_patch_uses_structured_patch_line_numbers`).
fn patch_from_structured_hunks(hunks: &[StructuredHunk], display_path: &str) -> (String, u32, u32) {
    let mut body = String::new();
    let mut additions = 0u32;
    let mut deletions = 0u32;
    for h in hunks {
        body.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            h.old_start, h.old_lines, h.new_start, h.new_lines
        ));
        for line in &h.lines {
            if let Some(rest) = line.strip_prefix('+') {
                additions += 1;
                body.push('+');
                body.push_str(rest);
            } else if let Some(rest) = line.strip_prefix('-') {
                deletions += 1;
                body.push('-');
                body.push_str(rest);
            } else {
                body.push(' ');
                body.push_str(line.strip_prefix(' ').unwrap_or(line));
            }
            body.push('\n');
        }
    }
    if additions == 0 && deletions == 0 {
        return (String::new(), 0, 0);
    }
    let mut patch = String::new();
    patch.push_str(&format!("diff --git a/{display_path} b/{display_path}\n"));
    patch.push_str(&format!("--- a/{display_path}\n"));
    patch.push_str(&format!("+++ b/{display_path}\n"));
    patch.push_str(&body);
    (patch, additions, deletions)
}

/// A `file-history-delta` record's backup pointer for one tracked path.
#[derive(Debug, Clone)]
struct BackupRef {
    /// `None` means the file did not exist at the time of this delta.
    backup_file_name: Option<String>,
}

/// Extract a [`RawEdit`] from a decoded transcript record, or `None` if it
/// isn't one. Tolerates `toolUseResult` being a bare string (Bash results).
fn raw_edit_from_record(
    v: &serde_json::Value,
    is_sidechain: bool,
    agent_name: Option<&str>,
) -> Option<RawEdit> {
    if v.get("type").and_then(|t| t.as_str()) != Some("user") {
        return None;
    }
    let tur = v.get("toolUseResult")?;
    let tur = tur.as_object()?;

    let tool_use_id = v
        .get("message")?
        .get("content")?
        .get(0)?
        .get("tool_use_id")?
        .as_str()?
        .to_string();
    let timestamp = v
        .get("timestamp")
        .and_then(|t| t.as_str())
        .map(String::from);
    let file_path = tur.get("filePath").and_then(|s| s.as_str())?.to_string();
    let replace_all = tur
        .get("replaceAll")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let user_modified = tur
        .get("userModified")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let original_file = tur
        .get("originalFile")
        .and_then(|s| s.as_str())
        .map(String::from);
    let agent_name = agent_name.map(String::from);
    let prompt_id = v.get("promptId").and_then(|s| s.as_str()).map(String::from);

    // Write result: has its own "type" field, "create" or "update".
    if let Some(write_kind) = tur.get("type").and_then(|s| s.as_str()) {
        let kind = if write_kind == "create" {
            StepKind::Create
        } else {
            StepKind::Overwrite
        };
        let content = tur
            .get("content")
            .and_then(|s| s.as_str())
            .map(String::from);
        return Some(RawEdit {
            tool_use_id,
            timestamp,
            file_path,
            kind,
            old_string: None,
            new_string: None,
            content,
            original_file,
            replace_all,
            user_modified,
            is_sidechain,
            agent_name,
            structured_patch: parse_structured_patch(tur),
            prompt_id,
        });
    }

    // Edit result: oldString/newString. Anything else (e.g. ExitPlanMode's
    // {filePath, plan, ...}) is not an edit we can replay — skip it.
    let old_string = tur
        .get("oldString")
        .and_then(|s| s.as_str())
        .map(String::from);
    let new_string = tur
        .get("newString")
        .and_then(|s| s.as_str())
        .map(String::from);
    if old_string.is_none() && new_string.is_none() {
        return None;
    }
    Some(RawEdit {
        tool_use_id,
        timestamp,
        file_path,
        kind: StepKind::Edit,
        old_string,
        new_string,
        content: None,
        original_file,
        replace_all,
        user_modified,
        is_sidechain,
        agent_name,
        structured_patch: parse_structured_patch(tur),
        prompt_id,
    })
}

/// Extract a `file-history-delta` record's backup pointer, keyed by the
/// tracked path exactly as `toolUseResult.filePath` would report it — i.e.
/// resolved to an absolute path via `realParentDir`.
fn backup_ref_from_record(v: &serde_json::Value) -> Option<(String, BackupRef)> {
    if v.get("type").and_then(|t| t.as_str()) != Some("file-history-delta") {
        return None;
    }
    let tracking_path = v.get("trackingPath").and_then(|s| s.as_str())?;
    let backup = v.get("backup")?;
    let backup_file_name = backup
        .get("backupFileName")
        .and_then(|s| s.as_str())
        .map(String::from);
    let real_parent_dir = backup.get("realParentDir").and_then(|s| s.as_str());

    // trackingPath is cwd-relative for in-project files, absolute otherwise.
    let abs_path = if Path::new(tracking_path).is_absolute() {
        tracking_path.to_string()
    } else if let Some(parent) = real_parent_dir {
        // realParentDir is the directory the tracked file's basename lives
        // in; trackingPath may include leading path components already
        // relative to the project root, but joining the basename onto
        // realParentDir is the one thing guaranteed correct in both cases.
        let name = Path::new(tracking_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string());
        match name {
            Some(n) => PathBuf::from(parent).join(n).to_string_lossy().to_string(),
            None => tracking_path.to_string(),
        }
    } else {
        tracking_path.to_string()
    };

    Some((abs_path, BackupRef { backup_file_name }))
}

/// Accumulated results of scanning one or more transcripts.
#[derive(Debug, Default)]
struct TranscriptScan {
    edits: Vec<RawEdit>,
    /// path -> first-seen backup ref (the earliest delta for a path is the
    /// one describing session-start state; later deltas for the same path
    /// describe later per-turn snapshots we don't need).
    backups: HashMap<String, BackupRef>,
    title: Option<String>,
    last_prompt: Option<String>,
    first_ts: Option<String>,
    last_ts: Option<String>,
    /// `promptId -> (timestamp, first-line preview)` for every real
    /// (non-meta) human prompt record seen — the turn-start info `EditStep`
    /// and `TurnSummary` display. Keyed by promptId so a later tool-call
    /// record sharing that same promptId can look its turn's start info up.
    prompts: HashMap<String, (String, String)>,
    /// `tool_use_id -> promptId` for every "user"+toolUseResult record seen
    /// (main or subagent scan, not just ones that became a `RawEdit`) — a
    /// subagent-spawning Agent/Task tool call has no file to edit, so it's
    /// otherwise invisible to this scan, but its promptId is exactly what a
    /// subagent's steps need to inherit (see `assign_turns`). Resolved via
    /// each subagent's own `meta.json.toolUseId`, matched back against this
    /// map — always built from the MAIN transcript's own scan (a subagent
    /// spawning a further nested subagent is not resolved by this; it falls
    /// through to `assign_turns`'s "attach to whichever turn is open"
    /// fallback instead).
    ///
    /// This is a **fallback**, consulted only when `tool_call_prompt_ids` has
    /// no entry for the tool_use_id — see that field's doc comment for why a
    /// background-shaped Agent/Task call needs `tool_call_prompt_ids`
    /// specifically, not this map, as the primary source.
    tool_result_prompt_ids: HashMap<String, String>,
    /// `tool_use_id -> promptId` captured from the **assistant** record that
    /// *issues* a tool_use call — i.e. the turn the call was made in, not the
    /// turn its result happened to land in. For an ordinary synchronous tool
    /// call these are the same turn, so `tool_result_prompt_ids` would give
    /// an identical answer — but a background-shaped Agent/Task call
    /// (`meta.json`'s `requestShape: "background"`) can report its result
    /// several turns later, after the conversation has moved on. Using the
    /// result's own `promptId` in that case would misattribute the whole
    /// subagent's edits (which actually happened during the ORIGINAL
    /// spawning turn) to whatever later turn merely observed the result.
    /// This map is checked first in `build_session_review_full`; falling
    /// through to `tool_result_prompt_ids` only covers a transcript shape
    /// where the spawning assistant record was, for some reason, never seen.
    tool_call_prompt_ids: HashMap<String, String>,
}

/// One streaming pass over one transcript, appending into `out`.
fn scan_transcript(
    path: &Path,
    is_sidechain: bool,
    agent_name: Option<&str>,
    out: &mut TranscriptScan,
    warnings: &mut Vec<String>,
) -> std::io::Result<()> {
    use std::io::BufRead;
    let file = std::fs::File::open(path)?;
    let reader = std::io::BufReader::new(file);
    for (lineno, line) in reader.lines().enumerate() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                warnings.push(format!(
                    "{}: line {} could not be read ({e})",
                    path.display(),
                    lineno + 1
                ));
                continue;
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() || !line_is_interesting(trimmed) {
            continue;
        }
        let v: serde_json::Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                // A malformed or truncated line (e.g. a live session's final,
                // not-yet-flushed line) — skip, don't abort the whole scan.
                warnings.push(format!(
                    "{}: line {} could not be parsed as JSON (skipped)",
                    path.display(),
                    lineno + 1
                ));
                continue;
            }
        };

        if let Some(ts) = v.get("timestamp").and_then(|t| t.as_str()) {
            if out.first_ts.is_none() {
                out.first_ts = Some(ts.to_string());
            }
            out.last_ts = Some(ts.to_string());
        }

        match v.get("type").and_then(|t| t.as_str()) {
            Some("custom-title") => {
                if let Some(t) = v.get("customTitle").and_then(|s| s.as_str()) {
                    out.title = Some(t.to_string());
                }
                continue;
            }
            Some("last-prompt") => {
                if let Some(p) = v.get("lastPrompt").and_then(|s| s.as_str()) {
                    out.last_prompt = Some(p.to_string());
                }
                continue;
            }
            _ => {}
        }

        if let Some((abs_path, backup_ref)) = backup_ref_from_record(&v) {
            out.backups.entry(abs_path).or_insert(backup_ref);
            continue;
        }

        capture_turn_info(&v, out);

        if let Some(edit) = raw_edit_from_record(&v, is_sidechain, agent_name) {
            out.edits.push(edit);
        }
    }
    Ok(())
}

/// Populates `TranscriptScan::prompts`, `::tool_result_prompt_ids`, and
/// `::tool_call_prompt_ids` from one already-parsed transcript record. Runs
/// for every "user" or "assistant" record (whether or not it also becomes a
/// `RawEdit`) — see `assign_turns` for how the maps this builds are consumed.
fn capture_turn_info(v: &serde_json::Value, out: &mut TranscriptScan) {
    let record_type = v.get("type").and_then(|t| t.as_str());
    if record_type == Some("assistant") {
        capture_tool_call_prompt_ids(v, out);
        return;
    }
    if record_type != Some("user") {
        return;
    }
    let prompt_id = v.get("promptId").and_then(|p| p.as_str());
    let content = v.get("message").and_then(|m| m.get("content"));

    // Any tool_result record's own tool_use_id -> promptId, regardless of
    // whether it's a file edit — this is what lets a subagent-spawning
    // Agent/Task call's promptId be recovered later from just its
    // tool_use_id (the id every subagent's meta.json names).
    if let (Some(tool_use_id), Some(pid)) = (
        content
            .and_then(|c| c.get(0))
            .and_then(|c0| c0.get("tool_use_id"))
            .and_then(|t| t.as_str()),
        prompt_id,
    ) {
        out.tool_result_prompt_ids
            .entry(tool_use_id.to_string())
            .or_insert_with(|| pid.to_string());
    }

    // A real human prompt: no toolUseResult, text-shaped content, not a
    // system-injected `isMeta` re-injection (command output, caveats, etc).
    if v.get("toolUseResult").is_some() {
        return;
    }
    if v.get("isMeta").and_then(|m| m.as_bool()).unwrap_or(false) {
        return;
    }
    let Some(pid) = prompt_id else { return };
    let text = content.and_then(|c| {
        if let Some(s) = c.as_str() {
            Some(s.to_string())
        } else {
            c.as_array()?
                .first()?
                .get("text")?
                .as_str()
                .map(String::from)
        }
    });
    let Some(text) = text else { return };
    let ts = v
        .get("timestamp")
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .to_string();
    let preview = first_line_truncated(&text, 160);
    out.prompts.entry(pid.to_string()).or_insert((ts, preview));
}

/// Populates `TranscriptScan::tool_call_prompt_ids` from one already-parsed
/// "assistant"-type record: every `tool_use` block in its content names the
/// call's own `id` (a tool_use_id), which we pair with the record's own
/// `promptId` — the turn the call was actually issued in.
fn capture_tool_call_prompt_ids(v: &serde_json::Value, out: &mut TranscriptScan) {
    let Some(pid) = v.get("promptId").and_then(|p| p.as_str()) else {
        return;
    };
    let Some(content) = v
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_array())
    else {
        return;
    };
    for block in content {
        if block.get("type").and_then(|t| t.as_str()) != Some("tool_use") {
            continue;
        }
        let Some(tool_use_id) = block.get("id").and_then(|i| i.as_str()) else {
            continue;
        };
        out.tool_call_prompt_ids
            .entry(tool_use_id.to_string())
            .or_insert_with(|| pid.to_string());
    }
}

/// First line of `s`, trimmed and truncated to `max_chars` (char-boundary
/// safe — unlike a byte slice, this never panics on multi-byte UTF-8).
fn first_line_truncated(s: &str, max_chars: usize) -> String {
    s.lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(max_chars)
        .collect()
}

// ─────────────────────────── Replay / diffing ───────────────────────────────

/// Locate `needle` in `haystack` for a single (non-`replace_all`)
/// substitution. `str::find` treats an empty needle as matching at *every*
/// position — concretely, always "found" at offset 0 — which would silently
/// substitute at the wrong location for a pure-deletion edit (`new_string ==
/// ""`, the common case) or a hypothetical pure-insertion edit (`old_string
/// == ""`). Neither direction can be located unambiguously from content
/// alone without hunk context, so treat an empty needle as unlocatable
/// rather than guessing an offset and corrupting the file.
fn find_single_occurrence(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        None
    } else {
        haystack.find(needle)
    }
}

/// Apply one step forward against `content`. `Err` names the mismatch.
fn apply_forward(content: &str, e: &RawEdit) -> Result<String, String> {
    match e.kind {
        StepKind::Create | StepKind::Overwrite => Ok(e.content.clone().unwrap_or_default()),
        StepKind::Edit => {
            let old = e.old_string.as_deref().unwrap_or("");
            let new = e.new_string.as_deref().unwrap_or("");
            if e.replace_all {
                if !content.contains(old) {
                    return Err("substitution text not found".into());
                }
                Ok(content.replace(old, new))
            } else {
                match find_single_occurrence(content, old) {
                    Some(idx) => {
                        let mut s = String::with_capacity(content.len());
                        s.push_str(&content[..idx]);
                        s.push_str(new);
                        s.push_str(&content[idx + old.len()..]);
                        Ok(s)
                    }
                    None => Err("substitution text not found".into()),
                }
            }
        }
    }
}

/// Undo one step against `content` (the inverse of [`apply_forward`]).
/// [`StepKind::Overwrite`] can never be reversed without already knowing its
/// prior content — this is the deliberate stop condition that makes
/// reverse-folding bottom out at [`BaseSource::Unknown`] for a file whose
/// history includes an overwrite with no earlier anchor.
fn apply_reverse(content: &str, e: &RawEdit) -> Result<String, String> {
    match e.kind {
        StepKind::Create => {
            if e.content.as_deref() == Some(content) {
                Ok(String::new())
            } else {
                Err("content diverged; cannot reverse create".into())
            }
        }
        StepKind::Overwrite => {
            Err("cannot reverse an overwrite without a known prior state".into())
        }
        StepKind::Edit => {
            let old = e.old_string.as_deref().unwrap_or("");
            let new = e.new_string.as_deref().unwrap_or("");
            if e.replace_all {
                if !content.contains(new) {
                    return Err("substitution text not found (reverse)".into());
                }
                Ok(content.replace(new, old))
            } else {
                match find_single_occurrence(content, new) {
                    Some(idx) => {
                        let mut s = String::with_capacity(content.len());
                        s.push_str(&content[..idx]);
                        s.push_str(old);
                        s.push_str(&content[idx + new.len()..]);
                        Ok(s)
                    }
                    None => Err("substitution text not found (reverse)".into()),
                }
            }
        }
    }
}

fn backward_fold(disk: &str, edits: &[RawEdit]) -> Result<String, String> {
    let mut cur = disk.to_string();
    for e in edits.iter().rev() {
        cur = apply_reverse(&cur, e)?;
    }
    Ok(cur)
}

/// git's own binary heuristic: a NUL byte within the first 8000 bytes.
fn is_binary_str(data: &str) -> bool {
    data.as_bytes().iter().take(8000).any(|&b| b == 0)
}

fn is_binary_bytes(data: &[u8]) -> bool {
    data.iter().take(8000).any(|&b| b == 0)
}

/// A short, stable fingerprint of a file's current review state — lets a
/// caller detect "did this file's content actually change" between two
/// reviews (the live-refresh flash/highlight feature) without diffing the
/// patch text itself. Not cryptographic; sha2 is already a dependency and
/// this reuses it purely for a cheap, collision-resistant-enough digest.
fn compute_file_revision(cumulative_patch: &str, last_tool_use_id: &str) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(cumulative_patch.as_bytes());
    hasher.update(b"\0");
    hasher.update(last_tool_use_id.as_bytes());
    hex::encode(hasher.finalize())[..16].to_string()
}

/// Per-edit turn assignment, aligned 1:1 with the globally time-sorted
/// `edits` slice `assign_turns` is called with — `out[i]` describes
/// `edits[i]`.
struct TurnAssignment {
    turn_index: u32,
    started_at: Option<String>,
    prompt_preview: Option<String>,
}

/// Assigns each edit (main-session or subagent, already globally
/// chronologically sorted) to a turn.
///
/// A turn is one `promptId`. A main-session edit's own `promptId` (already
/// parsed onto `RawEdit` from its `toolUseResult` record) identifies its
/// turn directly. A subagent edit has no `promptId` of its own that means
/// anything at the session level — every one of a given subagent
/// invocation's edits instead inherits the turn of whichever prompt spawned
/// that subagent, resolved via `subagent_parent_prompt_id` (built by the
/// caller from each subagent's own `meta.json.toolUseId`, looked up against
/// the main transcript's `tool_use_id -> promptId` map).
///
/// When neither source resolves to a promptId (an older transcript format,
/// or a resolution miss — a missing/malformed meta.json, or a nested
/// subagent this module doesn't chase), the edit attaches to whichever turn
/// is currently open, i.e. the most recently assigned turn in this same
/// chronological pass. This is a better guess than leaving it unassigned,
/// and keeps `turn_index` monotonically non-decreasing across the pass
/// exactly like every resolvable edit already is.
fn assign_turns(
    edits: &[RawEdit],
    prompts: &HashMap<String, (String, String)>,
    subagent_parent_prompt_id: &HashMap<String, Option<String>>,
) -> Vec<TurnAssignment> {
    let mut out = Vec::with_capacity(edits.len());
    let mut turn_for_prompt: HashMap<String, u32> = HashMap::new();
    let mut next_turn_index: u32 = 0;
    let mut current = TurnAssignment {
        turn_index: 0,
        started_at: None,
        prompt_preview: None,
    };
    let mut opened_any = false;

    for e in edits {
        let effective_prompt_id: Option<&str> = if e.is_sidechain {
            e.agent_name
                .as_deref()
                .and_then(|hex_id| subagent_parent_prompt_id.get(hex_id))
                .and_then(|opt| opt.as_deref())
        } else {
            e.prompt_id.as_deref()
        };

        if let Some(pid) = effective_prompt_id {
            let is_new = !turn_for_prompt.contains_key(pid);
            let turn_index = *turn_for_prompt.entry(pid.to_string()).or_insert_with(|| {
                let idx = next_turn_index;
                next_turn_index += 1;
                idx
            });
            if is_new {
                let (started_at, prompt_preview) = match prompts.get(pid) {
                    Some((ts, preview)) => (Some(ts.clone()), Some(preview.clone())),
                    None => (e.timestamp.clone(), None),
                };
                current = TurnAssignment {
                    turn_index,
                    started_at,
                    prompt_preview,
                };
            } else {
                current.turn_index = turn_index;
            }
            opened_any = true;
        } else if !opened_any {
            // The very first edit(s) in the session carry no resolvable
            // promptId at all — open turn 0 with this edit's own timestamp
            // as a best-effort start time.
            current = TurnAssignment {
                turn_index: 0,
                started_at: e.timestamp.clone(),
                prompt_preview: None,
            };
            next_turn_index = next_turn_index.max(1);
            opened_any = true;
        }
        // else: no promptId resolved and a turn is already open — attach
        // this edit to `current` unchanged.

        out.push(TurnAssignment {
            turn_index: current.turn_index,
            started_at: current.started_at.clone(),
            prompt_preview: current.prompt_preview.clone(),
        });
    }
    out
}

/// Build a `git apply`-able unified diff between `old` and `new`, plus
/// (additions, deletions). Returns an empty patch (and zero counts) when the
/// two are identical.
///
/// `options` is threaded through as an internal building block — every
/// current call site passes `DiffOptions::default()` (the ordinary
/// byte-exact diff, unchanged behavior); a future caller that exposes the
/// whitespace/case settings through `get_session_review` will pass real
/// options through here without needing to touch this function again.
fn unified_patch(
    old: &str,
    new: &str,
    old_exists: bool,
    new_exists: bool,
    display_path: &str,
    options: crate::diff_options::DiffOptions,
) -> (String, u32, u32) {
    if old == new {
        return (String::new(), 0, 0);
    }
    if is_binary_str(old) || is_binary_str(new) {
        return (
            format!("Binary files a/{display_path} and b/{display_path} differ\n"),
            0,
            0,
        );
    }

    let (body, additions, deletions) = crate::diff_options::unified_diff(old, new, 3, options);
    if additions == 0 && deletions == 0 {
        return (String::new(), 0, 0);
    }

    let mut patch = String::new();
    patch.push_str(&format!("diff --git a/{display_path} b/{display_path}\n"));
    if !old_exists {
        patch.push_str("new file mode 100644\n");
    } else if !new_exists {
        patch.push_str("deleted file mode 100644\n");
    }
    let a_label = if old_exists {
        format!("a/{display_path}")
    } else {
        "/dev/null".to_string()
    };
    let b_label = if new_exists {
        format!("b/{display_path}")
    } else {
        "/dev/null".to_string()
    };
    patch.push_str(&format!("--- {a_label}\n"));
    patch.push_str(&format!("+++ {b_label}\n"));
    patch.push_str(&body);
    (patch, additions, deletions)
}

/// Canonicalize `path`, falling back to canonicalizing its parent (and
/// rejoining the file name) when the path itself doesn't exist — e.g. a
/// file this session created and later deleted. Comparing a non-canonical
/// path against a canonicalized repo root (the naive fallback) misclassifies
/// a genuinely in-repo file whenever the repo root sits behind a symlink
/// (common for worktrees), since only the *file* component failed to
/// resolve, not the directory tree above it. Falls back to the raw path
/// only when no ancestor resolves either.
fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(c) = path.canonicalize_verbatim() {
        return c;
    }
    if let Some(parent) = path.parent()
        && let Some(name) = path.file_name()
        && let Ok(c) = parent.canonicalize_verbatim()
    {
        return c.join(name);
    }
    path.to_path_buf()
}

/// Classify an absolute path against the (canonicalized) repo root.
fn classify_path(canonical_repo: &Option<PathBuf>, abs: &Path) -> (Option<String>, bool) {
    let Some(repo) = canonical_repo else {
        return (None, false);
    };
    let target = canonicalize_best_effort(abs);
    match target.strip_prefix(repo) {
        Ok(rel) => (Some(rel.to_string_lossy().replace('\\', "/")), true),
        Err(_) => (None, false),
    }
}

// ─────────────────────────── Per-file base resolution ───────────────────────

/// Session-start content resolution + per-step before/after fold for one file.
struct FileFold {
    base: Option<String>,
    base_source: BaseSource,
    /// One entry per edit in `edits`, in order.
    steps: Vec<StepFold>,
}

struct StepFold {
    before: Option<String>,
    after: Option<String>,
}

/// Resolve the session-start content of a file and fold every edit forward
/// from it, re-anchoring on any Create/Overwrite step (whose post-content is
/// always fully known) so a run of unresolvable Edits doesn't poison steps
/// that come after a later whole-file write.
fn fold_file(
    edits: &[RawEdit],
    backup_content: Option<&str>,
    disk_content: Option<&str>,
) -> FileFold {
    let (base, base_source) = if let Some(b) = backup_content {
        (Some(b.to_string()), BaseSource::Backup)
    } else if edits.first().map(|e| e.kind) == Some(StepKind::Create) {
        (Some(String::new()), BaseSource::CreatedInSession)
    } else if let Some(orig) = edits.first().and_then(|e| e.original_file.clone()) {
        (Some(orig), BaseSource::ToolResult)
    } else if let Some(disk) = disk_content {
        match backward_fold(disk, edits) {
            Ok(reconstructed) => (Some(reconstructed), BaseSource::Reconstructed),
            Err(_) => (None, BaseSource::Unknown),
        }
    } else {
        (None, BaseSource::Unknown)
    };

    let mut cur = base.clone();
    let mut steps = Vec::with_capacity(edits.len());
    for e in edits {
        let before = cur.clone();
        let after = match (cur.as_ref(), e.kind) {
            (_, StepKind::Create | StepKind::Overwrite) => {
                let c = e.content.clone().unwrap_or_default();
                cur = Some(c.clone());
                Some(c)
            }
            (Some(content), StepKind::Edit) => match apply_forward(content, e) {
                Ok(new_content) => {
                    cur = Some(new_content.clone());
                    Some(new_content)
                }
                Err(_) => {
                    cur = None;
                    None
                }
            },
            (None, StepKind::Edit) => None,
        };
        steps.push(StepFold { before, after });
    }

    FileFold {
        base,
        base_source,
        steps,
    }
}

// ─────────────────────────── Assembly ───────────────────────────────────────

/// Everything the revert commands need beyond the wire `SessionReview`.
pub(crate) struct BuildResult {
    pub review: SessionReview,
    /// abs_path -> reconstructed session-start text (only for paths where a
    /// text base was resolved — i.e. `base_source != Unknown`).
    file_bases: HashMap<String, String>,
    /// abs_path -> raw `@v1` backup bytes (only when one was found on disk).
    backup_bytes: HashMap<String, Vec<u8>>,
}

fn build_session_review_full(
    repo_path: &Path,
    transcript: &Path,
    subagents: &[PathBuf],
    session_id: &str,
    claude_config_dir: Option<&str>,
    options: DiffOptions,
) -> Result<BuildResult, String> {
    let mut warnings = Vec::new();
    let mut scan = TranscriptScan::default();
    scan_transcript(transcript, false, None, &mut scan, &mut warnings)
        .map_err(|e| format!("Failed to read transcript: {e}"))?;

    let mut included_subagents = false;
    // Resolved once per subagent, after all scanning (main transcript first,
    // so `scan.tool_result_prompt_ids` already has every candidate
    // tool_use_id -> promptId pair a meta.json could reference) — see
    // `assign_turns`'s doc comment for how these two maps are consumed.
    let mut subagent_parent_prompt_id: HashMap<String, Option<String>> = HashMap::new();
    let mut subagent_display_names: HashMap<String, String> = HashMap::new();
    for sub in subagents {
        included_subagents = true;
        let agent_name = subagent_name_from_path(sub);
        if let Err(e) = scan_transcript(sub, true, agent_name.as_deref(), &mut scan, &mut warnings)
        {
            warnings.push(format!(
                "Failed to read subagent transcript {}: {e}",
                sub.display()
            ));
        }
        let Some(hex_id) = agent_name else { continue };
        let meta = read_subagent_meta(sub);
        // Prefer the CALL-time promptId (the turn the Agent/Task call was
        // actually issued in) over the result-time one — a background-shaped
        // call's result can land several turns later, which would otherwise
        // misattribute every one of this subagent's edits to that later
        // turn. See `TranscriptScan::tool_call_prompt_ids`'s doc comment.
        let parent_prompt_id = meta.tool_use_id.as_deref().and_then(|tuid| {
            scan.tool_call_prompt_ids
                .get(tuid)
                .or_else(|| scan.tool_result_prompt_ids.get(tuid))
                .cloned()
        });
        subagent_parent_prompt_id.insert(hex_id.clone(), parent_prompt_id);
        subagent_display_names.insert(hex_id.clone(), meta.display_name.unwrap_or(hex_id));
    }

    // Stable chronological order: transcript append-order is already
    // chronological within one file; interleave main + subagent by
    // timestamp (falling back to keeping relative order for ties/missing
    // timestamps via a stable sort).
    let mut indexed: Vec<(usize, RawEdit)> = scan.edits.into_iter().enumerate().collect();
    indexed.sort_by(|a, b| a.1.timestamp.cmp(&b.1.timestamp).then(a.0.cmp(&b.0)));
    let edits: Vec<RawEdit> = indexed.into_iter().map(|(_, e)| e).collect();

    let turn_assignments = assign_turns(&edits, &scan.prompts, &subagent_parent_prompt_id);
    let main_display_name = scan.title.clone().unwrap_or_else(|| "main".to_string());

    let canonical_repo = repo_path.canonicalize_verbatim().ok();

    // Group edit indices by path, preserving first-touch order.
    let mut path_order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, e) in edits.iter().enumerate() {
        groups
            .entry(e.file_path.clone())
            .or_insert_with(|| {
                path_order.push(e.file_path.clone());
                Vec::new()
            })
            .push(i);
    }

    let mut wire_steps: Vec<Option<EditStep>> = (0..edits.len()).map(|_| None).collect();
    let mut files = Vec::with_capacity(path_order.len());
    let mut file_bases = HashMap::new();
    let mut backup_bytes = HashMap::new();

    for path in path_order {
        let idxs = groups.remove(&path).unwrap_or_default();
        let edits_for_file: Vec<RawEdit> = idxs.iter().map(|&i| edits[i].clone()).collect();

        let abs = PathBuf::from(&path);
        let (rel_path, in_repo) = classify_path(&canonical_repo, &abs);
        let display_path = rel_path.clone().unwrap_or_else(|| path.clone());

        let raw_backup_bytes = scan
            .backups
            .get(&path)
            .and_then(|b| b.backup_file_name.as_ref())
            .and_then(|name| backup_path(session_id, name, claude_config_dir))
            .and_then(|p| read_file_capped(&p, MAX_BACKUP_BYTES));
        let backup_available = raw_backup_bytes.is_some();
        let backup_content = raw_backup_bytes.as_ref().and_then(|bytes| {
            (!is_binary_bytes(bytes)).then(|| String::from_utf8_lossy(bytes).into_owned())
        });
        if let Some(bytes) = raw_backup_bytes {
            backup_bytes.insert(path.clone(), bytes);
        }

        let disk_exists = abs.exists();
        let disk_bytes = std::fs::read(&abs).ok();
        let disk_is_binary = disk_bytes.as_deref().map(is_binary_bytes).unwrap_or(false);
        let disk_content = disk_bytes
            .as_ref()
            .filter(|b| !is_binary_bytes(b))
            .map(|b| String::from_utf8_lossy(b).into_owned());

        let fold = fold_file(
            &edits_for_file,
            backup_content.as_deref(),
            disk_content.as_deref(),
        );
        if let Some(base) = &fold.base {
            file_bases.insert(path.clone(), base.clone());
        }

        for (local_i, e) in edits_for_file.iter().enumerate() {
            let sf = &fold.steps[local_i];
            let (patch, additions, deletions) = match (&sf.before, &sf.after) {
                (Some(b), Some(a)) => {
                    let old_exists = !matches!(e.kind, StepKind::Create);
                    unified_patch(b, a, old_exists, true, &display_path, options)
                }
                _ => match e.kind {
                    StepKind::Edit => match e.structured_patch.as_ref() {
                        Some(hunks) => patch_from_structured_hunks(hunks, &display_path),
                        None => {
                            let old = e.old_string.as_deref().unwrap_or("");
                            let new = e.new_string.as_deref().unwrap_or("");
                            unified_patch(old, new, true, true, &display_path, options)
                        }
                    },
                    StepKind::Create | StepKind::Overwrite => {
                        let content = e.content.as_deref().unwrap_or("");
                        unified_patch("", content, false, true, &display_path, options)
                    }
                },
            };

            let overall_index = idxs[local_i];
            let ta = &turn_assignments[overall_index];
            let agent_display_name = if e.is_sidechain {
                e.agent_name
                    .as_deref()
                    .and_then(|hex_id| subagent_display_names.get(hex_id))
                    .cloned()
            } else {
                Some(main_display_name.clone())
            };
            wire_steps[overall_index] = Some(EditStep {
                step_index: overall_index as u32,
                tool_use_id: e.tool_use_id.clone(),
                timestamp: e.timestamp.clone(),
                kind: e.kind,
                abs_path: path.clone(),
                rel_path: rel_path.clone(),
                in_repo,
                patch,
                additions,
                deletions,
                is_sidechain: e.is_sidechain,
                agent_name: e.agent_name.clone(),
                user_modified: e.user_modified,
                replace_all: e.replace_all,
                turn_index: ta.turn_index,
                turn_started_at: ta.started_at.clone(),
                prompt_preview: ta.prompt_preview.clone(),
                agent_id: e.agent_name.clone(),
                agent_display_name,
            });
        }

        let final_content = fold
            .steps
            .last()
            .and_then(|s| s.after.clone())
            .or_else(|| fold.base.clone());
        let (cumulative_patch, additions, deletions) = match (&fold.base, &final_content) {
            (Some(b), Some(f)) => {
                let old_exists = fold.base_source != BaseSource::CreatedInSession;
                unified_patch(b, f, old_exists, disk_exists, &display_path, options)
            }
            _ => (String::new(), 0, 0),
        };

        let net_change = if !disk_exists {
            NetChange::Deleted
        } else if fold.base_source == BaseSource::CreatedInSession {
            NetChange::Added
        } else if fold.base.as_deref() == final_content.as_deref() {
            NetChange::Unchanged
        } else if !options.is_noop() && additions == 0 && deletions == 0 {
            // With non-default whitespace/case options, `additions`/
            // `deletions` (computed above through the same options-aware
            // `unified_patch`) is the more accurate signal than raw string
            // equality — a change the active options ignore shouldn't show
            // up as "Modified" with an empty diff.
            NetChange::Unchanged
        } else {
            NetChange::Modified
        };

        // Drift: does folding forward from base reproduce the current disk
        // content? Only meaningful when both sides are known; otherwise we
        // can't tell and default to "no drift" rather than a false alarm.
        let drifted_from_disk = match (&final_content, &disk_content) {
            (Some(f), Some(d)) => f != d,
            _ => false,
        };

        let last_tool_use_id = edits_for_file
            .last()
            .map(|e| e.tool_use_id.as_str())
            .unwrap_or("");
        let revision = compute_file_revision(&cumulative_patch, last_tool_use_id);
        files.push(FileReview {
            abs_path: path.clone(),
            rel_path: rel_path.clone(),
            in_repo,
            display_path,
            net_change,
            base_source: fold.base_source,
            cumulative_patch,
            additions,
            deletions,
            step_indices: idxs.iter().map(|&i| i as u32).collect(),
            drifted_from_disk,
            backup_available,
            is_binary: disk_is_binary,
            revision,
        });
    }

    let steps: Vec<EditStep> = wire_steps.into_iter().flatten().collect();
    let turns = build_turn_summaries(&steps);

    Ok(BuildResult {
        review: SessionReview {
            session_id: session_id.to_string(),
            transcript_path: transcript.to_string_lossy().to_string(),
            repo_path: repo_path.to_string_lossy().to_string(),
            started_at: scan.first_ts,
            ended_at: scan.last_ts,
            title: scan.title,
            steps,
            files,
            warnings,
            included_subagents,
            tuic_session_id: None,
            turns,
        },
        file_bases,
        backup_bytes,
    })
}

/// Groups `steps` (already in chronological/step_index order, with
/// `turn_index` monotonically non-decreasing — see `assign_turns`) into one
/// `TurnSummary` per distinct turn, in the order each turn first appears.
fn build_turn_summaries(steps: &[EditStep]) -> Vec<TurnSummary> {
    let mut turns: Vec<TurnSummary> = Vec::new();
    let mut turn_pos: HashMap<u32, usize> = HashMap::new();
    for step in steps {
        let file_entry = step
            .rel_path
            .clone()
            .unwrap_or_else(|| step.abs_path.clone());
        let pos = *turn_pos.entry(step.turn_index).or_insert_with(|| {
            turns.push(TurnSummary {
                turn_index: step.turn_index,
                started_at: step.turn_started_at.clone(),
                prompt_preview: step.prompt_preview.clone(),
                step_indices: Vec::new(),
                additions: 0,
                deletions: 0,
                files: Vec::new(),
            });
            turns.len() - 1
        });
        let t = &mut turns[pos];
        t.step_indices.push(step.step_index);
        t.additions += step.additions;
        t.deletions += step.deletions;
        if !t.files.contains(&file_entry) {
            t.files.push(file_entry);
        }
    }
    turns
}

/// The whole pipeline, with no Tauri/HTTP in sight — the unit-test entry
/// point and what [`get_session_review`] calls (through the cache).
pub(crate) fn build_session_review(
    repo_path: &Path,
    transcript: &Path,
    subagents: &[PathBuf],
    session_id: &str,
    claude_config_dir: Option<&str>,
) -> Result<SessionReview, String> {
    build_session_review_with_options(
        repo_path,
        transcript,
        subagents,
        session_id,
        claude_config_dir,
        DiffOptions::default(),
    )
}

/// Same as [`build_session_review`], with caller-supplied whitespace/case
/// diff options threaded through every computed patch — what
/// [`get_session_review`] actually calls. Kept as a separate function
/// (rather than adding a 6th parameter to `build_session_review` itself) so
/// every existing test call site of the no-options version keeps compiling
/// unchanged.
pub(crate) fn build_session_review_with_options(
    repo_path: &Path,
    transcript: &Path,
    subagents: &[PathBuf],
    session_id: &str,
    claude_config_dir: Option<&str>,
    options: DiffOptions,
) -> Result<SessionReview, String> {
    build_session_review_full(
        repo_path,
        transcript,
        subagents,
        session_id,
        claude_config_dir,
        options,
    )
    .map(|r| r.review)
}

/// Find one edit anywhere in the session (main thread or subagents) by its
/// `tool_use_id`, without building the whole review. Used by
/// [`revert_session_step`]'s out-of-repo fallback, which only needs this one
/// record's raw substitution, not the full assembled timeline.
fn find_raw_edit_by_tool_use_id(
    transcript: &Path,
    subagents: &[PathBuf],
    tool_use_id: &str,
) -> Option<RawEdit> {
    find_in_one(transcript, false, None, tool_use_id).or_else(|| {
        subagents.iter().find_map(|s| {
            let agent_name = subagent_name_from_path(s);
            find_in_one(s, true, agent_name.as_deref(), tool_use_id)
        })
    })
}

fn find_in_one(
    path: &Path,
    is_sidechain: bool,
    agent_name: Option<&str>,
    tool_use_id: &str,
) -> Option<RawEdit> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);
    for line in reader.lines() {
        let line = line.ok()?;
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.contains(tool_use_id) || !line_is_interesting(trimmed) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            continue;
        };
        if let Some(e) = raw_edit_from_record(&v, is_sidechain, agent_name)
            && e.tool_use_id == tool_use_id
        {
            return Some(e);
        }
    }
    None
}

// ─────────────────────────── Session listing ────────────────────────────────

#[derive(Default)]
struct HeadInfo {
    cwd: Option<String>,
    git_branch: Option<String>,
    started_at: Option<String>,
}

#[derive(Default)]
struct TailInfo {
    title: Option<String>,
    last_prompt: Option<String>,
    ended_at: Option<String>,
}

/// Read the first 8 KB of a transcript for cheap session metadata.
fn read_session_head(path: &Path) -> HeadInfo {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return HeadInfo::default();
    };
    let mut buf = vec![0u8; 8192];
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);
    let text = String::from_utf8_lossy(&buf);
    let mut out = HeadInfo::default();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if out.cwd.is_none() {
            out.cwd = v.get("cwd").and_then(|s| s.as_str()).map(String::from);
        }
        if out.git_branch.is_none() {
            out.git_branch = v
                .get("gitBranch")
                .and_then(|s| s.as_str())
                .map(String::from);
        }
        if out.started_at.is_none() {
            out.started_at = v
                .get("timestamp")
                .and_then(|s| s.as_str())
                .map(String::from);
        }
        if out.cwd.is_some() && out.git_branch.is_some() && out.started_at.is_some() {
            break;
        }
    }
    out
}

/// Read the last 64 KB of a transcript for cheap session metadata —
/// `custom-title`/`last-prompt` records recur every turn, so the last copy
/// is always near EOF.
fn read_session_tail(path: &Path) -> TailInfo {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(meta) = std::fs::metadata(path) else {
        return TailInfo::default();
    };
    const WINDOW: u64 = 64 * 1024;
    let start = meta.len().saturating_sub(WINDOW);
    let Ok(mut f) = std::fs::File::open(path) else {
        return TailInfo::default();
    };
    if f.seek(SeekFrom::Start(start)).is_err() {
        return TailInfo::default();
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return TailInfo::default();
    }
    let text = String::from_utf8_lossy(&buf);
    let mut out = TailInfo::default();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match v.get("type").and_then(|t| t.as_str()) {
            Some("custom-title") => {
                if let Some(t) = v.get("customTitle").and_then(|s| s.as_str()) {
                    out.title = Some(t.to_string());
                }
            }
            Some("last-prompt") => {
                if let Some(p) = v.get("lastPrompt").and_then(|s| s.as_str()) {
                    out.last_prompt = Some(p.to_string());
                }
            }
            _ => {}
        }
        if let Some(ts) = v.get("timestamp").and_then(|t| t.as_str()) {
            out.ended_at = Some(ts.to_string());
        }
    }
    out
}

/// Full-scan edit/file counts — only run for the first `limit` sessions when
/// `include_counts` is requested.
fn count_edits_and_files(transcript: &Path, subagents: &[PathBuf]) -> (u32, u32) {
    let mut warnings = Vec::new();
    let mut scan = TranscriptScan::default();
    if scan_transcript(transcript, false, None, &mut scan, &mut warnings).is_err() {
        return (0, 0);
    }
    for sub in subagents {
        let agent_name = subagent_name_from_path(sub);
        let _ = scan_transcript(sub, true, agent_name.as_deref(), &mut scan, &mut warnings);
    }
    let mut paths: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for e in &scan.edits {
        paths.insert(&e.file_path);
    }
    (scan.edits.len() as u32, paths.len() as u32)
}

/// Desktop IPC wrapper: identical HTTP/IPC parity treatment as `list_sessions_http`
/// (`mcp_http/session_review_routes.rs`) — `list_review_sessions_impl` is a pure
/// disk reader with no `AppState` access (see `SessionSummary::tuic_session_id`'s
/// doc comment), so each transport populates that one field itself afterward.
#[cfg(feature = "desktop")]
#[tauri::command]
pub(crate) async fn list_review_sessions(
    repo_path: String,
    limit: Option<u32>,
    include_counts: Option<bool>,
    claude_config_dir: Option<String>,
    state: tauri::State<'_, std::sync::Arc<crate::AppState>>,
) -> Result<Vec<SessionSummary>, String> {
    let mut sessions =
        list_review_sessions_impl(repo_path, limit, include_counts, claude_config_dir).await?;
    for s in &mut sessions {
        s.tuic_session_id = state.tuic_session_for_claude_session(&s.session_id);
    }
    Ok(sessions)
}

/// List recent Claude Code sessions whose transcripts live under the
/// project slug for `repo_path`. Newest first.
pub(crate) async fn list_review_sessions_impl(
    repo_path: String,
    limit: Option<u32>,
    include_counts: Option<bool>,
    claude_config_dir: Option<String>,
) -> Result<Vec<SessionSummary>, String> {
    let limit = limit.unwrap_or(20).min(50) as usize;
    let include_counts = include_counts.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        let Some(project_dir) = project_dir_for(&repo_path, claude_config_dir.as_deref()) else {
            return Vec::new();
        };
        if !project_dir.is_dir() {
            return Vec::new();
        }
        let Ok(entries) = std::fs::read_dir(&project_dir) else {
            return Vec::new();
        };
        let mut files: Vec<(PathBuf, std::fs::Metadata)> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("jsonl"))
            .filter_map(|e| e.metadata().ok().map(|m| (e.path(), m)))
            .collect();
        files.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));

        // (path, metadata, session_id) for the entries we'll actually return
        // — an invalid-stem file (shouldn't happen for a real
        // `<uuid>.jsonl`, but guarded the same way the prior sequential loop
        // was) is dropped up front, before the parallel count scan below,
        // so that scan only ever runs for entries we'll actually emit.
        let selected: Vec<(PathBuf, std::fs::Metadata, String)> = files
            .into_iter()
            .take(limit)
            .filter_map(|(path, meta)| {
                let session_id = path.file_stem()?.to_str()?.to_string();
                Some((path, meta, session_id))
            })
            .collect();

        // Each session's edit/file counts require a full line-by-line scan
        // of its transcript (plus every subagent transcript) — for up to
        // `limit` (capped at 50) sessions, running this one after another
        // inside this single blocking call made the picker's load/refresh
        // time scale linearly with session count. Fan the scans out across
        // real OS threads instead (sound here: this closure already runs on
        // a dedicated blocking-pool thread, off the async reactor) and join
        // before assembling the summaries below.
        let counts: Vec<Option<(u32, u32)>> = if include_counts {
            std::thread::scope(|scope| {
                let handles: Vec<_> = selected
                    .iter()
                    .map(|(path, _, session_id)| {
                        scope.spawn(|| {
                            let subs = subagent_transcripts(&project_dir, session_id);
                            count_edits_and_files(path, &subs)
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().ok()).collect()
            })
        } else {
            vec![None; selected.len()]
        };

        selected
            .into_iter()
            .zip(counts)
            .map(|((path, meta, session_id), count)| {
                let head = read_session_head(&path);
                let tail = read_session_tail(&path);
                let has_subagents = project_dir.join(&session_id).join("subagents").is_dir();
                let (edit_count, file_count) = match count {
                    Some((e, f)) => (Some(e), Some(f)),
                    None => (None, None),
                };
                SessionSummary {
                    session_id,
                    transcript_path: path.to_string_lossy().to_string(),
                    cwd: head.cwd,
                    git_branch: head.git_branch,
                    started_at: head.started_at,
                    ended_at: tail.ended_at,
                    title: tail.title,
                    last_prompt: tail.last_prompt,
                    size_bytes: meta.len(),
                    edit_count,
                    file_count,
                    has_subagents,
                    tuic_session_id: None,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| format!("spawn_blocking join error: {e}"))
}

// ─────────────────────────── Cache ──────────────────────────────────────────

/// `(transcript path, include_subagents, options)` — the full cache key.
/// `include_subagents` and `options` are part of the MAP KEY, not just a
/// freshness check on a single per-path slot: distinct combinations for the
/// same session must be able to coexist in the cache (up to
/// `MAX_CACHED_REVIEWS`), or toggling the "subagent edits" checkbox / a
/// whitespace-diff option back and forth thrashes a single slot instead of
/// caching each variant.
type ReviewCacheKey = (PathBuf, bool, DiffOptions);

struct CachedReview {
    len: u64,
    mtime: std::time::SystemTime,
    /// Also part of freshness, though not part of the map key: a
    /// revert/growth of a *subagent* transcript never touches the main
    /// transcript's own (len, mtime), so without this a session with
    /// subagent edits could keep serving a stale review indefinitely after a
    /// subagent transcript grew.
    subagent_fp: SubagentFingerprint,
    /// Monotonic use counter for LRU eviction — see `next_use_tick`. Not a
    /// wall-clock timestamp: two entries touched within the same instant
    /// must still have a well-defined "least recently used" answer.
    last_used: u64,
    review: SessionReview,
}

/// A cheap fingerprint of a transcript's subagent transcripts, used as part
/// of the review cache key. `transcript`'s session id and project directory
/// are re-derived from its own path, so no caller needs to pass them
/// separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SubagentFingerprint {
    count: usize,
    max_mtime: Option<std::time::SystemTime>,
    total_len: u64,
}

fn subagent_fingerprint_for_transcript(transcript: &Path) -> SubagentFingerprint {
    let (Some(session_id), Some(project_dir)) = (
        transcript.file_stem().and_then(|s| s.to_str()),
        transcript.parent(),
    ) else {
        return SubagentFingerprint {
            count: 0,
            max_mtime: None,
            total_len: 0,
        };
    };
    let files = subagent_transcripts(project_dir, session_id);
    let mut max_mtime = None;
    let mut total_len = 0u64;
    for f in &files {
        let Ok(meta) = std::fs::metadata(f) else {
            continue;
        };
        total_len += meta.len();
        if let Ok(mtime) = meta.modified() {
            max_mtime = Some(match max_mtime {
                Some(m) if m >= mtime => m,
                _ => mtime,
            });
        }
    }
    SubagentFingerprint {
        count: files.len(),
        max_mtime,
        total_len,
    }
}

/// Monotonic tick for LRU bookkeeping — cheaper and unambiguous compared to
/// re-reading the wall clock on every cache touch.
fn next_use_tick() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

const MAX_CACHED_REVIEWS: usize = 4;

fn review_cache() -> &'static Mutex<HashMap<ReviewCacheKey, CachedReview>> {
    static CACHE: OnceLock<Mutex<HashMap<ReviewCacheKey, CachedReview>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_cached_review(
    transcript: &Path,
    include_subagents: bool,
    options: DiffOptions,
) -> Option<SessionReview> {
    let meta = std::fs::metadata(transcript).ok()?;
    let mtime = meta.modified().ok()?;
    let subagent_fp = subagent_fingerprint_for_transcript(transcript);
    let key = (transcript.to_path_buf(), include_subagents, options);
    let mut map = review_cache().lock().ok()?;
    let entry = map.get_mut(&key)?;
    if entry.len == meta.len() && entry.mtime == mtime && entry.subagent_fp == subagent_fp {
        entry.last_used = next_use_tick();
        Some(entry.review.clone())
    } else {
        None
    }
}

fn put_cached_review(
    transcript: &Path,
    include_subagents: bool,
    options: DiffOptions,
    review: &SessionReview,
) {
    let Ok(meta) = std::fs::metadata(transcript) else {
        return;
    };
    let Ok(mtime) = meta.modified() else {
        return;
    };
    let subagent_fp = subagent_fingerprint_for_transcript(transcript);
    let key = (transcript.to_path_buf(), include_subagents, options);
    let Ok(mut map) = review_cache().lock() else {
        return;
    };
    if map.len() >= MAX_CACHED_REVIEWS
        && !map.contains_key(&key)
        && let Some(k) = map
            .iter()
            .min_by_key(|(_, v)| v.last_used)
            .map(|(k, _)| k.clone())
    {
        map.remove(&k);
    }
    map.insert(
        key,
        CachedReview {
            len: meta.len(),
            mtime,
            subagent_fp,
            last_used: next_use_tick(),
            review: review.clone(),
        },
    );
}

/// Evict every cached review for `transcript`, regardless of the
/// `include_subagents`/`options` variant it was cached under. Must be called
/// after any revert mutates the working tree — a revert changes files on
/// disk, not the transcript itself, so the `(len, mtime)` cache key would
/// otherwise keep serving the stale pre-revert review indefinitely.
pub(crate) fn invalidate_cached_review(transcript: &Path) {
    if let Ok(mut map) = review_cache().lock() {
        map.retain(|(path, _, _), _| path != transcript);
    }
}

// ─────────────────────────── Commands ───────────────────────────────────────

/// Desktop IPC wrapper — see `list_review_sessions`'s doc comment for why this
/// override lives at the transport boundary rather than inside `_impl`.
#[cfg(feature = "desktop")]
#[tauri::command]
pub(crate) async fn get_session_review(
    repo_path: String,
    session_id: String,
    include_subagents: Option<bool>,
    claude_config_dir: Option<String>,
    options: Option<DiffOptions>,
    state: tauri::State<'_, std::sync::Arc<crate::AppState>>,
) -> Result<SessionReview, String> {
    let claude_session_id = session_id.clone();
    let mut review = get_session_review_impl(
        repo_path,
        session_id,
        include_subagents,
        claude_config_dir,
        options,
    )
    .await?;
    review.tuic_session_id = state.tuic_session_for_claude_session(&claude_session_id);
    Ok(review)
}

/// Parse a session transcript into the full step timeline + per-file rollups.
pub(crate) async fn get_session_review_impl(
    repo_path: String,
    session_id: String,
    include_subagents: Option<bool>,
    claude_config_dir: Option<String>,
    options: Option<DiffOptions>,
) -> Result<SessionReview, String> {
    let include_subagents = include_subagents.unwrap_or(true);
    let options = options.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        validate_session_id(&session_id)?;
        let project_dir = project_dir_for(&repo_path, claude_config_dir.as_deref())
            .ok_or_else(|| "Could not determine Claude project directory".to_string())?;
        let transcript = project_dir.join(format!("{session_id}.jsonl"));
        if !transcript.is_file() {
            return Err(format!(
                "Session transcript not found: {}",
                transcript.display()
            ));
        }
        if let Some(cached) = get_cached_review(&transcript, include_subagents, options) {
            return Ok(cached);
        }
        let repo = PathBuf::from(&repo_path);
        let subs = if include_subagents {
            subagent_transcripts(&project_dir, &session_id)
        } else {
            Vec::new()
        };
        let review = build_session_review_with_options(
            &repo,
            &transcript,
            &subs,
            &session_id,
            claude_config_dir.as_deref(),
            options,
        )?;
        put_cached_review(&transcript, include_subagents, options, &review);
        Ok(review)
    })
    .await
    .map_err(|e| format!("spawn_blocking join error: {e}"))?
}

fn no_match_result(abs_path: &str) -> RevertResult {
    RevertResult {
        applied: false,
        method: "string_substitution".into(),
        abs_path: abs_path.to_string(),
        message: Some("The edited text was not found — a later change may have already altered or reverted it".into()),
    }
}

fn drifted_result(abs_path: &str) -> RevertResult {
    RevertResult {
        applied: false,
        method: "string_substitution".into(),
        abs_path: abs_path.to_string(),
        message: Some("The file has changed since this step; cannot safely revert".into()),
    }
}

/// Out-of-repo fallback for [`revert_session_step`]: run the edit's own
/// substitution backwards against the file's *current* content, so a later,
/// unrelated edit to the same file doesn't block this one — mirroring what
/// `git apply --reverse`'s hunk-context matching gives the in-repo path.
///
/// `path` is the already-authorized target (`resolve_revert_target`).
fn revert_step_via_substitution(
    edit: &RawEdit,
    path: &Path,
    dry_run: bool,
) -> Result<RevertResult, String> {
    let current = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;

    match edit.kind {
        // Delegates to `apply_reverse` rather than re-deriving the
        // find/replace-backward logic here — this used to be a second,
        // independently maintained copy of that function's Edit arm, so a
        // future correctness fix (e.g. anchoring on more than the first
        // occurrence of duplicated text) could land in one copy and not the
        // other. `apply_reverse`'s only failure mode for `StepKind::Edit` is
        // "substitution text not found", which this path treats as a soft
        // no-match rather than a hard error — the file may have already
        // been reverted, or a later edit may have overwritten the region.
        StepKind::Edit => {
            let new_content = match apply_reverse(&current, edit) {
                Ok(c) => c,
                Err(_) => return Ok(no_match_result(&edit.file_path)),
            };
            if !dry_run {
                std::fs::write(path, &new_content)
                    .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
            }
            Ok(RevertResult {
                applied: !dry_run,
                method: "string_substitution".into(),
                abs_path: edit.file_path.clone(),
                message: dry_run.then(|| "This step can be reverted".into()),
            })
        }
        StepKind::Create => {
            let after = edit.content.as_deref().unwrap_or("");
            if current != after {
                return Ok(drifted_result(&edit.file_path));
            }
            if !dry_run {
                std::fs::remove_file(path)
                    .map_err(|e| format!("Failed to delete {}: {e}", path.display()))?;
            }
            Ok(RevertResult {
                applied: !dry_run,
                method: "delete_file".into(),
                abs_path: edit.file_path.clone(),
                message: dry_run.then(|| "File would be deleted".into()),
            })
        }
        StepKind::Overwrite => {
            let after = edit.content.as_deref().unwrap_or("");
            if current != after {
                return Ok(drifted_result(&edit.file_path));
            }
            Ok(RevertResult {
                applied: false,
                method: "string_substitution".into(),
                abs_path: edit.file_path.clone(),
                message: Some(
                    "Cannot revert an overwrite step in isolation for a file outside the repository".into(),
                ),
            })
        }
    }
}

/// Undo one step, keeping every later step. `dry_run` reports feasibility
/// without touching the working tree.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) async fn revert_session_step(
    repo_path: String,
    session_id: String,
    tool_use_id: String,
    dry_run: Option<bool>,
    claude_config_dir: Option<String>,
) -> Result<RevertResult, String> {
    let dry_run = dry_run.unwrap_or(false);
    let repo_for_bump = repo_path.clone();
    let (result, transcript) =
        tokio::task::spawn_blocking(move || -> Result<(RevertResult, PathBuf), String> {
            validate_session_id(&session_id)?;
            let project_dir = project_dir_for(&repo_path, claude_config_dir.as_deref())
                .ok_or_else(|| "Could not determine Claude project directory".to_string())?;
            let transcript = project_dir.join(format!("{session_id}.jsonl"));
            if !transcript.is_file() {
                return Err(format!(
                    "Session transcript not found: {}",
                    transcript.display()
                ));
            }
            let repo = PathBuf::from(&repo_path);
            let subs = subagent_transcripts(&project_dir, &session_id);
            let review = build_session_review(
                &repo,
                &transcript,
                &subs,
                &session_id,
                claude_config_dir.as_deref(),
            )?;

            let Some(step) = review.steps.iter().find(|s| s.tool_use_id == tool_use_id) else {
                return Err(format!(
                    "No step with tool_use_id {tool_use_id} in this session"
                ));
            };

            // Authorize the step's file before either revert mechanism runs —
            // the path comes from the transcript.
            let target =
                resolve_revert_target(&repo_path, &step.abs_path, claude_config_dir.as_deref())?;

            let result = if step.in_repo {
                if step.patch.trim().is_empty() {
                    RevertResult {
                        applied: false,
                        method: "git_apply_reverse".into(),
                        abs_path: step.abs_path.clone(),
                        message: Some("Nothing to revert — this step made no change".into()),
                    }
                } else {
                    match tuic_git::git::apply_reverse_patch_impl(
                        &repo_path,
                        &step.patch,
                        None,
                        dry_run,
                    ) {
                        Ok(()) => RevertResult {
                            applied: !dry_run,
                            method: "git_apply_reverse".into(),
                            abs_path: step.abs_path.clone(),
                            message: dry_run.then(|| "This step can be reverted".into()),
                        },
                        Err(e) => RevertResult {
                            applied: false,
                            method: "git_apply_reverse".into(),
                            abs_path: step.abs_path.clone(),
                            message: Some(e),
                        },
                    }
                }
            } else {
                let Some(edit) = find_raw_edit_by_tool_use_id(&transcript, &subs, &tool_use_id)
                else {
                    return Err(format!(
                        "Could not re-locate step {tool_use_id} in the transcript"
                    ));
                };
                revert_step_via_substitution(&edit, &target, dry_run)?
            };
            Ok((result, transcript))
        })
        .await
        .map_err(|e| format!("spawn_blocking join error: {e}"))??;

    if result.applied {
        tuic_git::git::bump_working_tree_epoch(&repo_for_bump);
        invalidate_cached_review(&transcript);
    }
    Ok(result)
}

/// Restore one file to its pre-session content (or delete it if the session
/// created it). `force` overrides the `drifted_from_disk` guard.
#[cfg_attr(feature = "desktop", tauri::command)]
pub(crate) async fn revert_file_to_session_start(
    repo_path: String,
    session_id: String,
    abs_path: String,
    force: Option<bool>,
    dry_run: Option<bool>,
    claude_config_dir: Option<String>,
) -> Result<RevertResult, String> {
    let force = force.unwrap_or(false);
    let dry_run = dry_run.unwrap_or(false);
    let repo_for_bump = repo_path.clone();
    let (result, transcript) = tokio::task::spawn_blocking(
        move || -> Result<(RevertResult, PathBuf), String> {
            validate_session_id(&session_id)?;
            let project_dir = project_dir_for(&repo_path, claude_config_dir.as_deref())
                .ok_or_else(|| "Could not determine Claude project directory".to_string())?;
            let transcript = project_dir.join(format!("{session_id}.jsonl"));
            if !transcript.is_file() {
                return Err(format!("Session transcript not found: {}", transcript.display()));
            }
            let repo = PathBuf::from(&repo_path);
            let subs = subagent_transcripts(&project_dir, &session_id);
            let built = build_session_review_full(
                &repo,
                &transcript,
                &subs,
                &session_id,
                claude_config_dir.as_deref(),
                DiffOptions::default(),
            )?;

            let Some(file) = built.review.files.iter().find(|f| f.abs_path == abs_path) else {
                return Err(format!("No file review entry for {abs_path} in this session"));
            };
            // The transcript touched it; it must also be somewhere a revert
            // may write. Every write/delete below goes to `target`.
            let target =
                resolve_revert_target(&repo_path, &abs_path, claude_config_dir.as_deref())?;

            if file.drifted_from_disk && !force {
                return Ok((
                    RevertResult {
                        applied: false,
                        method: "write_base".into(),
                        abs_path: abs_path.clone(),
                        message: Some(
                            "This file has changed outside the session since it was last touched; pass force to overwrite anyway"
                                .into(),
                        ),
                    },
                    transcript,
                ));
            }

            let result = match file.base_source {
                BaseSource::Unknown => RevertResult {
                    applied: false,
                    method: "write_base".into(),
                    abs_path: abs_path.clone(),
                    message: Some("Could not determine this file's content at session start".into()),
                },
                BaseSource::CreatedInSession => {
                    if !dry_run {
                        let _ = std::fs::remove_file(&target);
                    }
                    RevertResult {
                        applied: !dry_run,
                        method: "delete_file".into(),
                        abs_path: abs_path.clone(),
                        message: dry_run.then(|| "File would be deleted (created this session)".into()),
                    }
                }
                BaseSource::Backup if built.backup_bytes.contains_key(&abs_path) => {
                    let bytes = &built.backup_bytes[&abs_path];
                    if !dry_run {
                        std::fs::write(&target, bytes).map_err(|e| format!("Failed to write {abs_path}: {e}"))?;
                    }
                    RevertResult {
                        applied: !dry_run,
                        method: "restore_backup".into(),
                        abs_path: abs_path.clone(),
                        message: dry_run.then(|| "File would be restored from its session-start backup".into()),
                    }
                }
                _ => match built.file_bases.get(&abs_path) {
                    Some(base_text) => {
                        if !dry_run {
                            std::fs::write(&target, base_text).map_err(|e| format!("Failed to write {abs_path}: {e}"))?;
                        }
                        RevertResult {
                            applied: !dry_run,
                            method: "write_base".into(),
                            abs_path: abs_path.clone(),
                            message: dry_run.then(|| "File would be restored to its reconstructed session-start content".into()),
                        }
                    }
                    None => RevertResult {
                        applied: false,
                        method: "write_base".into(),
                        abs_path: abs_path.clone(),
                        message: Some("Could not determine this file's content at session start".into()),
                    },
                },
            };
            Ok((result, transcript))
        },
    )
    .await
    .map_err(|e| format!("spawn_blocking join error: {e}"))??;

    if result.applied {
        tuic_git::git::bump_working_tree_epoch(&repo_for_bump);
        invalidate_cached_review(&transcript);
    }
    Ok(result)
}

// ─────────────────────────── Tests ──────────────────────────────────────────

#[cfg(test)]
pub(crate) mod test_fixtures {
    use super::*;
    use tempfile::TempDir;

    /// Builder for a synthetic Claude environment: a temp `CLAUDE_CONFIG_DIR`
    /// with `projects/<slug>/<uuid>.jsonl`, optional `subagents/`, and a
    /// matching `file-history/<uuid>/` backup dir.
    pub(crate) struct TranscriptBuilder {
        config_dir: TempDir,
        repo_cwd: String,
        session_id: String,
        lines: Vec<String>,
        subagent_lines: HashMap<String, Vec<String>>,
        seq: u64,
        /// Every `tool_use_id` generated so far, in call order — so a test
        /// can chain builder calls (which must return `Self`) and still get
        /// back the ids it needs for revert-style assertions.
        tool_use_ids: Vec<String>,
        /// Set by `.prompt(...)`, applied to every subsequent tool-result
        /// record's `promptId` field until the next `.prompt(...)` call —
        /// mirrors a real transcript, where every tool call within one
        /// turn shares that turn's promptId.
        current_prompt_id: Option<String>,
        /// agent hex id -> its `meta.json` contents, written by `build()`
        /// next to that agent's own `subagents/agent-<id>.jsonl`.
        subagent_meta: HashMap<String, serde_json::Value>,
    }

    fn ts(seq: u64) -> String {
        format!("2026-09-14T21:{:02}:{:02}.000Z", seq / 60, seq % 60)
    }

    impl TranscriptBuilder {
        pub(crate) fn new(repo_cwd: &str) -> Self {
            TranscriptBuilder {
                config_dir: tempfile::tempdir().expect("tempdir"),
                repo_cwd: repo_cwd.to_string(),
                session_id: uuid::Uuid::new_v4().to_string(),
                lines: Vec::new(),
                subagent_lines: HashMap::new(),
                seq: 0,
                tool_use_ids: Vec::new(),
                current_prompt_id: None,
                subagent_meta: HashMap::new(),
            }
        }

        /// The `tool_use_id` generated by the Nth (0-based) edit/write call.
        /// A file under this fixture's `CLAUDE_CONFIG_DIR/plans/` (created) —
        /// the out-of-repo location a revert is allowed to write.
        pub(crate) fn plans_file(&self, name: &str) -> String {
            let dir = self.config_dir.path().join("plans");
            std::fs::create_dir_all(&dir).unwrap();
            dir.join(name).to_string_lossy().to_string()
        }

        pub(crate) fn tool_use_id(&self, n: usize) -> String {
            self.tool_use_ids[n].clone()
        }

        /// The `tool_use_id` generated by the most recent edit/write call.
        pub(crate) fn last_tool_use_id(&self) -> String {
            self.tool_use_ids
                .last()
                .cloned()
                .expect("no edit/write recorded yet")
        }

        fn next_ts(&mut self) -> String {
            self.seq += 1;
            ts(self.seq)
        }

        fn push_tool_result(&mut self, tool_use_id: &str, tur: serde_json::Value) {
            let timestamp = self.next_ts();
            let record = serde_json::json!({
                "type": "user",
                "timestamp": timestamp,
                "cwd": self.repo_cwd,
                "gitBranch": "main",
                "isSidechain": false,
                "promptId": self.current_prompt_id,
                "message": {"content": [{"type": "tool_result", "tool_use_id": tool_use_id}]},
                "toolUseResult": tur,
            });
            self.lines.push(record.to_string());
        }

        /// A real human prompt record: `promptId` on this record, and on
        /// every tool-result record pushed after it up to the next
        /// `.prompt(...)` call — matching a real transcript's shape (see
        /// `capture_turn_info`/`assign_turns`).
        pub(crate) fn prompt(mut self, prompt_id: &str, text: &str) -> Self {
            let timestamp = self.next_ts();
            let record = serde_json::json!({
                "type": "user",
                "timestamp": timestamp,
                "promptId": prompt_id,
                "isMeta": false,
                "message": {"role": "user", "content": text},
            });
            self.lines.push(record.to_string());
            self.current_prompt_id = Some(prompt_id.to_string());
            self
        }

        /// Spawns a subagent from the MAIN transcript: pushes a generic
        /// (non-file) tool-result record under the current prompt — giving
        /// that call its own `promptId`, exactly like a real Agent/Task
        /// tool call — and writes a sibling `agent-<agent>.meta.json`
        /// naming this call's `tool_use_id`, so `read_subagent_meta` can
        /// resolve the subagent's parent turn and display name.
        pub(crate) fn spawn_subagent(
            mut self,
            agent: &str,
            name: Option<&str>,
            description: Option<&str>,
            agent_type: Option<&str>,
        ) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            self.push_tool_result(&tool_use_id, serde_json::json!({"content": []}));
            let mut meta = serde_json::Map::new();
            meta.insert("toolUseId".into(), tool_use_id.into());
            if let Some(n) = name {
                meta.insert("name".into(), n.into());
            }
            if let Some(d) = description {
                meta.insert("description".into(), d.into());
            }
            if let Some(t) = agent_type {
                meta.insert("agentType".into(), t.into());
            }
            self.subagent_meta
                .insert(agent.to_string(), serde_json::Value::Object(meta));
            self
        }

        /// Issues a background-shaped Agent/Task call: writes the assistant
        /// record's own `tool_use` block under the CURRENT prompt id, and a
        /// sibling `agent-<agent>.meta.json` naming its `tool_use_id` — but
        /// does NOT push the tool_result yet. Pair with
        /// `.report_background_result(agent)` once the test has advanced
        /// past further `.prompt(...)` calls, to reproduce a background
        /// call's result landing several turns after it was actually
        /// spawned (unlike `spawn_subagent`, whose result is always pushed
        /// immediately under the same prompt id as the call).
        pub(crate) fn spawn_background_subagent(mut self, agent: &str) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            let timestamp = self.next_ts();
            let record = serde_json::json!({
                "type": "assistant",
                "timestamp": timestamp,
                "promptId": self.current_prompt_id,
                "message": {"role": "assistant", "content": [
                    {"type": "tool_use", "id": tool_use_id, "name": "Task", "input": {}}
                ]},
            });
            self.lines.push(record.to_string());
            let mut meta = serde_json::Map::new();
            meta.insert("toolUseId".into(), tool_use_id.into());
            meta.insert("requestShape".into(), "background".into());
            self.subagent_meta
                .insert(agent.to_string(), serde_json::Value::Object(meta));
            self
        }

        /// Pushes the tool_result for `agent`'s background call under
        /// whatever prompt id is current RIGHT NOW — see
        /// `spawn_background_subagent`.
        pub(crate) fn report_background_result(mut self, agent: &str) -> Self {
            let tool_use_id = self
                .subagent_meta
                .get(agent)
                .and_then(|m| m.get("toolUseId"))
                .and_then(|t| t.as_str())
                .expect("spawn_background_subagent must run first")
                .to_string();
            self.push_tool_result(&tool_use_id, serde_json::json!({"content": []}));
            self
        }

        /// Register a `file-history-delta` naming a `@v1` backup, and write
        /// that backup file's bytes to disk.
        pub(crate) fn backup(mut self, tracking_path: &str, pristine: &str) -> Self {
            let name = format!("{:x}@v1", md5_stub(tracking_path));
            let history_dir = self
                .config_dir
                .path()
                .join("file-history")
                .join(&self.session_id);
            std::fs::create_dir_all(&history_dir).unwrap();
            std::fs::write(history_dir.join(&name), pristine).unwrap();
            let ts = self.next_ts();
            let real_parent_dir = Path::new(tracking_path)
                .parent()
                .map(|p| p.to_string_lossy().to_string());
            let record = serde_json::json!({
                "type": "file-history-delta",
                "messageId": uuid::Uuid::new_v4().to_string(),
                "snapshotMessageId": uuid::Uuid::new_v4().to_string(),
                "trackingPath": tracking_path,
                "backup": {"backupFileName": name, "version": 1, "backupTime": ts, "realParentDir": real_parent_dir},
                "timestamp": ts,
            });
            self.lines.push(record.to_string());
            self
        }

        /// Register a delta with `backupFileName: null` (file absent at
        /// session start).
        pub(crate) fn absent_at_start(mut self, tracking_path: &str) -> Self {
            let ts = self.next_ts();
            let real_parent_dir = Path::new(tracking_path)
                .parent()
                .map(|p| p.to_string_lossy().to_string());
            let record = serde_json::json!({
                "type": "file-history-delta",
                "messageId": uuid::Uuid::new_v4().to_string(),
                "snapshotMessageId": uuid::Uuid::new_v4().to_string(),
                "trackingPath": tracking_path,
                "backup": {"backupFileName": serde_json::Value::Null, "version": 1, "backupTime": ts, "realParentDir": real_parent_dir},
                "timestamp": ts,
            });
            self.lines.push(record.to_string());
            self
        }

        pub(crate) fn edit(mut self, abs: &str, old: &str, new: &str, replace_all: bool) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            self.push_tool_result(
                &tool_use_id,
                serde_json::json!({
                    "filePath": abs, "oldString": old, "newString": new,
                    "originalFile": serde_json::Value::Null, "replaceAll": replace_all,
                    "structuredPatch": [], "userModified": false,
                }),
            );
            self.tool_use_ids.push(tool_use_id);
            self
        }

        pub(crate) fn edit_with_original(
            mut self,
            abs: &str,
            old: &str,
            new: &str,
            original_file: &str,
        ) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            self.push_tool_result(
                &tool_use_id,
                serde_json::json!({
                    "filePath": abs, "oldString": old, "newString": new,
                    "originalFile": original_file, "replaceAll": false,
                    "structuredPatch": [], "userModified": false,
                }),
            );
            self.tool_use_ids.push(tool_use_id);
            self
        }

        pub(crate) fn write_create(mut self, abs: &str, content: &str) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            self.push_tool_result(
                &tool_use_id,
                serde_json::json!({
                    "type": "create", "filePath": abs, "content": content,
                    "originalFile": serde_json::Value::Null, "structuredPatch": [], "userModified": false,
                }),
            );
            self.tool_use_ids.push(tool_use_id);
            self
        }

        pub(crate) fn write_update(mut self, abs: &str, content: &str) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            self.push_tool_result(
                &tool_use_id,
                serde_json::json!({
                    "type": "update", "filePath": abs, "content": content,
                    "originalFile": serde_json::Value::Null, "structuredPatch": [{"dummy": true}], "userModified": false,
                }),
            );
            self.tool_use_ids.push(tool_use_id);
            self
        }

        /// A Bash-shaped record whose `toolUseResult` is a bare string.
        pub(crate) fn bash_result(mut self, output: &str) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            let timestamp = self.next_ts();
            let record = serde_json::json!({
                "type": "user", "timestamp": timestamp,
                "message": {"content": [{"type": "tool_result", "tool_use_id": tool_use_id}]},
                "toolUseResult": output,
            });
            self.lines.push(record.to_string());
            self
        }

        /// Append an arbitrary raw line — for malformed/truncated cases.
        pub(crate) fn raw_line(mut self, line: &str) -> Self {
            self.lines.push(line.to_string());
            self
        }

        pub(crate) fn custom_title(mut self, title: &str) -> Self {
            let record = serde_json::json!({"type": "custom-title", "customTitle": title, "sessionId": self.session_id});
            self.lines.push(record.to_string());
            self
        }

        /// Append a record into `subagents/agent-<id>.jsonl` with isSidechain.
        pub(crate) fn subagent_edit(
            mut self,
            agent: &str,
            abs: &str,
            old: &str,
            new: &str,
        ) -> Self {
            let tool_use_id = format!("toolu_{}", uuid::Uuid::new_v4().simple());
            let timestamp = self.next_ts();
            let record = serde_json::json!({
                "type": "user", "timestamp": timestamp, "isSidechain": true,
                "message": {"content": [{"type": "tool_result", "tool_use_id": tool_use_id}]},
                "toolUseResult": {
                    "filePath": abs, "oldString": old, "newString": new,
                    "originalFile": serde_json::Value::Null, "replaceAll": false,
                    "structuredPatch": [], "userModified": false,
                },
            });
            self.subagent_lines
                .entry(agent.to_string())
                .or_default()
                .push(record.to_string());
            self.tool_use_ids.push(tool_use_id);
            self
        }

        pub(crate) fn build(self) -> (TempDir, PathBuf) {
            let project_dir_str = crate::agent_session::claude_project_dir(
                self.repo_cwd.clone(),
                Some(self.config_dir.path().to_string_lossy().to_string()),
            )
            .expect("claude_project_dir");
            let project_dir = PathBuf::from(project_dir_str);
            std::fs::create_dir_all(&project_dir).unwrap();
            let transcript = project_dir.join(format!("{}.jsonl", self.session_id));
            std::fs::write(&transcript, self.lines.join("\n") + "\n").unwrap();

            if !self.subagent_lines.is_empty() || !self.subagent_meta.is_empty() {
                let sub_dir = project_dir.join(&self.session_id).join("subagents");
                std::fs::create_dir_all(&sub_dir).unwrap();
                for (agent, lines) in &self.subagent_lines {
                    std::fs::write(
                        sub_dir.join(format!("agent-{agent}.jsonl")),
                        lines.join("\n") + "\n",
                    )
                    .unwrap();
                }
                for (agent, meta) in &self.subagent_meta {
                    std::fs::write(
                        sub_dir.join(format!("agent-{agent}.meta.json")),
                        meta.to_string(),
                    )
                    .unwrap();
                }
            }
            (self.config_dir, transcript)
        }
    }

    /// Tiny non-cryptographic stand-in for a stable backup filename — real
    /// uniqueness doesn't matter in tests, only determinism per input.
    fn md5_stub(s: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.hash(&mut h);
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::test_fixtures::TranscriptBuilder;
    use super::*;
    use crate::git_reads::test_fixtures::fixture_repo;

    fn build(repo: &Path, transcript: &Path, session_id: &str, config_dir: &str) -> SessionReview {
        build_session_review(repo, transcript, &[], session_id, Some(config_dir))
            .expect("build should succeed")
    }

    // ── Parser correctness ──────────────────────────────────────────────

    #[test]
    fn edit_step_has_exact_patch_and_counts() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "line1\nline2\nline3\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "line2\n", "line2-changed\n", false).build();
        // session id is embedded in the transcript path; recover it.
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.steps.len(), 1);
        let step = &review.steps[0];
        assert!(step.patch.contains("-line2\n") || step.patch.contains("-line2"));
        assert!(step.patch.contains("+line2-changed"));
        assert_eq!(step.additions, 1);
        assert_eq!(step.deletions, 1);
        assert_eq!(step.kind, StepKind::Edit);
    }

    #[test]
    fn replace_all_true_replaces_every_occurrence() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("dup.txt").to_string_lossy().to_string();
        // Disk reflects post-edit state (all "x" replaced) — base is
        // reverse-folded from here since there's no backup/originalFile.
        std::fs::write(&abs, "y\ny\ny\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "x\n", "y\n", true).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.additions, 3);
        assert_eq!(file.deletions, 3);
    }

    #[test]
    fn replace_all_false_replaces_only_first() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("dup2.txt").to_string_lossy().to_string();
        // Disk reflects post-edit state (only the first "x" replaced).
        std::fs::write(&abs, "y\nx\nx\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "x\n", "y\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.additions, 1);
        assert_eq!(file.deletions, 1);
    }

    #[test]
    fn write_create_synthesizes_all_added_hunk() {
        // The single biggest trap in the format: structuredPatch is empty on
        // create, so the new content must come from `content` alone.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("new_file.txt").to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.write_create(&abs, "hello\nworld\n").build();
        // The builder only records the transcript; simulate the real file the
        // create actually produced on disk.
        std::fs::write(&abs, "hello\nworld\n").unwrap();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.steps.len(), 1);
        let step = &review.steps[0];
        assert_eq!(step.kind, StepKind::Create);
        assert!(step.patch.contains("+hello"));
        assert!(step.patch.contains("+world"));
        assert_eq!(step.additions, 2);
        assert_eq!(step.deletions, 0);
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.net_change, NetChange::Added);
        assert_eq!(file.base_source, BaseSource::CreatedInSession);
    }

    #[test]
    fn absent_at_start_delta_parses_without_affecting_base_resolution() {
        // A `file-history-delta` with `backupFileName: null` is real transcript
        // shape (the file didn't exist yet) — base resolution doesn't depend
        // on it (the first edit's own StepKind::Create is authoritative), but
        // the record must still parse cleanly and not raise a warning.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("new_file2.txt").to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).absent_at_start(&abs);
        let (cfg, transcript) = tb.write_create(&abs, "content\n").build();
        std::fs::write(&abs, "content\n").unwrap();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.warnings, [] as [std::string::String; 0]);
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.base_source, BaseSource::CreatedInSession);
    }

    #[test]
    fn write_update_overwrites_whole_file() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "brand new content\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.write_update(&abs, "brand new content\n").build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.steps[0].kind, StepKind::Overwrite);
    }

    #[test]
    fn string_tool_use_result_is_skipped_not_fatal() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "line1\nline2\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).bash_result("some shell output\n");
        let (cfg, transcript) = tb.edit(&abs, "line1\n", "line1-changed\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.steps.len(), 1);
        assert_eq!(review.warnings, [] as [std::string::String; 0]);
    }

    #[test]
    fn malformed_json_line_does_not_abort_scan() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "line1\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .raw_line("{\"type\":\"user\",\"toolUseResult\":{ this is not valid json");
        let (cfg, transcript) = tb.edit(&abs, "line1\n", "line1-changed\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(review.steps.len(), 1);
        assert_ne!(review.warnings, [] as [std::string::String; 0]);
    }

    #[test]
    fn non_edit_records_are_pre_filtered() {
        assert!(!line_is_interesting(r#"{"type":"assistant","message":{}}"#));
        assert!(!line_is_interesting(
            r#"{"type":"attachment","attachment":{}}"#
        ));
        assert!(line_is_interesting(r#"{"type":"user","toolUseResult":{}}"#));
        assert!(line_is_interesting(r#"{"type":"file-history-delta"}"#));
    }

    #[test]
    fn steps_from_subagent_are_flagged_and_named() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("sub.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "orig\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).subagent_edit(
            "worker1",
            &abs,
            "orig\n",
            "changed\n",
        );
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        assert_eq!(subs.len(), 1);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();
        assert_eq!(review.steps.len(), 1);
        assert!(review.steps[0].is_sidechain);
        assert_eq!(review.steps[0].agent_name.as_deref(), Some("worker1"));
        assert!(review.included_subagents);
    }

    #[test]
    fn include_subagents_false_omits_them() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("sub2.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "orig\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).subagent_edit(
            "worker1",
            &abs,
            "orig\n",
            "changed\n",
        );
        let (_cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build_session_review(&repo, &transcript, &[], session_id, None).unwrap();
        assert_eq!(review.steps.len(), 0);
        assert!(!review.included_subagents);
    }

    // ── Base resolution ──────────────────────────────────────────────────

    #[test]
    fn base_from_v1_backup_is_byte_exact() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2\na3\na2-changed\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).backup(&abs, "a1\na2\na3\n");
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2-changed\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.base_source, BaseSource::Backup);
        assert_eq!(file.net_change, NetChange::Modified);
        assert!(file.backup_available);
    }

    #[test]
    fn missing_backup_falls_back_to_original_file() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2-changed\na3\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb
            .edit_with_original(&abs, "a2\n", "a2-changed\n", "a1\na2\na3\n")
            .build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.base_source, BaseSource::ToolResult);
    }

    #[test]
    fn no_backup_no_original_file_reverse_folds_from_disk() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2-changed\na3\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2-changed\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.base_source, BaseSource::Reconstructed);
        assert!(!file.drifted_from_disk);
    }

    #[test]
    fn net_zero_edits_report_unchanged() {
        // Edit a line, then edit it right back — the cumulative diff must be
        // empty and NetChange::Unchanged, even though two real steps happened.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2\na3\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .edit(&abs, "a2\n", "a2-tmp\n", false)
            .edit(&abs, "a2-tmp\n", "a2\n", false);
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.net_change, NetChange::Unchanged);
        assert_eq!(file.cumulative_patch, "");
        assert_eq!(file.step_indices.len(), 2);
    }

    #[test]
    fn drift_detected_when_file_hand_edited_after_session() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        // Disk content reflects the session's edit PLUS an extra hand edit.
        std::fs::write(&abs, "a1\na2-changed\na3\nextra hand-edited line\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).backup(&abs, "a1\na2\na3\n");
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2-changed\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert!(file.drifted_from_disk);
    }

    #[test]
    fn deleted_file_reports_net_change_deleted() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("gone.txt").to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.write_create(&abs, "temp content\n").build();
        // Simulate the file the create produced, then its later deletion
        // (e.g. by a Bash `rm` the transcript doesn't otherwise record).
        std::fs::write(&abs, "temp content\n").unwrap();
        std::fs::remove_file(&abs).unwrap();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file.net_change, NetChange::Deleted);
    }

    #[test]
    fn binary_content_is_flagged_not_diffed() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("bin.dat").to_string_lossy().to_string();
        std::fs::write(&abs, [0u8, 1, 2, 3, 0, 4]).unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.write_create(&abs, "irrelevant text content").build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert!(file.is_binary);
    }

    // ── Path classification ──────────────────────────────────────────────

    #[test]
    fn in_repo_file_gets_rel_path() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2\na3\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2b\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert!(file.in_repo);
        assert_eq!(file.rel_path.as_deref(), Some("a.txt"));
    }

    #[test]
    fn outside_repo_file_has_no_rel_path() {
        let (_dir, repo) = fixture_repo();
        let outside_dir = tempfile::tempdir().unwrap();
        let abs = outside_dir
            .path()
            .join("notes.md")
            .to_string_lossy()
            .to_string();
        std::fs::write(&abs, "note v1\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "note v1\n", "note v2\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        let file = review.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert!(!file.in_repo);
        assert!(file.rel_path.is_none());
        assert_eq!(file.display_path, abs);
    }

    // ── Session listing ──────────────────────────────────────────────────

    #[tokio::test]
    async fn lists_sessions_newest_first_and_honors_config_dir_override() {
        let (_dir, repo) = fixture_repo();
        let cwd = repo.to_string_lossy().to_string();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\n").unwrap();

        let tb1 = TranscriptBuilder::new(&cwd).custom_title("First session");
        let (cfg1, _t1) = tb1.edit(&abs, "a1\n", "a1b\n", false).build();
        let cfg_path = cfg1.path().to_string_lossy().to_string();

        let sessions = list_review_sessions_impl(cwd, None, Some(true), Some(cfg_path))
            .await
            .unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title.as_deref(), Some("First session"));
        assert_eq!(sessions[0].edit_count, Some(1));
        assert_eq!(sessions[0].file_count, Some(1));
    }

    #[tokio::test]
    async fn include_counts_true_reports_each_of_several_sessions_correctly() {
        // Regression guard for the parallel (std::thread::scope) count scan:
        // each session's (edit_count, file_count) must land back on the
        // right SessionSummary, not get shuffled or cross-contaminated
        // across threads. Three sessions with distinct, easily-confused
        // counts (1, 2, 3 edits across 1, 1, 2 files respectively).
        let (_dir, repo) = fixture_repo();
        let cwd = repo.to_string_lossy().to_string();
        let a = repo.join("a.txt").to_string_lossy().to_string();
        let b = repo.join("b.txt").to_string_lossy().to_string();
        std::fs::write(&a, "a1\n").unwrap();
        std::fs::write(&b, "b1\n").unwrap();

        // The first session's build() also creates the shared CLAUDE_CONFIG_DIR
        // this test reuses for the other two — list_review_sessions only sees
        // sessions living under the same project dir.
        let (cfg, _) = TranscriptBuilder::new(&cwd)
            .custom_title("one edit")
            .edit(&a, "a1\n", "a1x\n", false)
            .build();
        let cfg_path = cfg.path().to_string_lossy().to_string();
        let project_dir =
            crate::agent_session::claude_project_dir(cwd.clone(), Some(cfg_path.clone()))
                .map(PathBuf::from)
                .unwrap();

        // Each of the other two sessions is built in its OWN throwaway temp
        // config dir (TranscriptBuilder always creates a fresh one), then its
        // transcript file alone is copied into the shared project dir above —
        // simpler than teaching the builder to target an existing config dir.
        for (title, edits) in [
            (
                "two edits, one file",
                vec![("a1\n", "a1x\n"), ("a1x\n", "a1y\n")],
            ),
            (
                "three edits, two files",
                vec![("a1\n", "a1x\n"), ("a1x\n", "a1y\n"), ("b1\n", "b1x\n")],
            ),
        ] {
            let mut tb = TranscriptBuilder::new(&cwd).custom_title(title);
            for (old, new) in edits {
                let file = if old.starts_with('b') { &b } else { &a };
                tb = tb.edit(file, old, new, false);
            }
            let (_transcript_dir, transcript_path) = tb.build();
            let dest = project_dir.join(transcript_path.file_name().unwrap());
            std::fs::copy(&transcript_path, &dest).unwrap();
        }

        let sessions = list_review_sessions_impl(cwd, None, Some(true), Some(cfg_path))
            .await
            .unwrap();
        assert_eq!(sessions.len(), 3);
        let by_title = |t: &str| {
            sessions
                .iter()
                .find(|s| s.title.as_deref() == Some(t))
                .unwrap()
        };
        assert_eq!(by_title("one edit").edit_count, Some(1));
        assert_eq!(by_title("one edit").file_count, Some(1));
        assert_eq!(by_title("two edits, one file").edit_count, Some(2));
        assert_eq!(by_title("two edits, one file").file_count, Some(1));
        assert_eq!(by_title("three edits, two files").edit_count, Some(3));
        assert_eq!(by_title("three edits, two files").file_count, Some(2));
    }

    #[tokio::test]
    async fn include_counts_false_leaves_counts_none() {
        let (_dir, repo) = fixture_repo();
        let cwd = repo.to_string_lossy().to_string();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\n").unwrap();
        let tb = TranscriptBuilder::new(&cwd);
        let (cfg, _t) = tb.edit(&abs, "a1\n", "a1b\n", false).build();
        let sessions = list_review_sessions_impl(
            cwd,
            None,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].edit_count, None);
        assert_eq!(sessions[0].file_count, None);
    }

    #[tokio::test]
    async fn missing_project_dir_returns_empty_not_error() {
        let cwd = "/tmp/definitely-not-a-real-project-dir-for-this-test".to_string();
        let cfg = tempfile::tempdir().unwrap();
        let sessions = list_review_sessions_impl(
            cwd,
            None,
            None,
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(sessions.is_empty());
    }

    // ── Cache ─────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn cache_hit_returns_identical_review_for_unchanged_transcript() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let (cfg, transcript) = tb.edit(&abs, "a1\n", "a1b\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();

        let r1 = get_session_review_impl(
            repo.to_string_lossy().to_string(),
            session_id.to_string(),
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
            None,
        )
        .await
        .unwrap();
        let r2 = get_session_review_impl(
            repo.to_string_lossy().to_string(),
            session_id.to_string(),
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r1.steps.len(), r2.steps.len());
        assert_eq!(r1.steps[0].tool_use_id, r2.steps[0].tool_use_id);
    }

    // ── Revert ────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn revert_step_undoes_single_edit_keeping_later_ones() {
        // The two edited lines must sit farther apart than the diff's context
        // window (3 lines either side) — otherwise their hunks legitimately
        // overlap and reverting one always conflicts with the other, which is
        // the *intended* "same region" failure mode, not this test's case.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("multi.txt").to_string_lossy().to_string();
        let lines: Vec<&str> = vec![
            "alpha", "l2", "l3", "l4", "l5", "l6", "l7", "l8", "l9", "l10", "l11", "gamma",
        ];
        // Disk reflects the state AFTER both edits — the fixture builder only
        // records the transcript, it never touches disk itself.
        let after: Vec<String> = lines
            .iter()
            .map(|l| match *l {
                "alpha" => "ALPHA".to_string(),
                "gamma" => "GAMMA".to_string(),
                other => other.to_string(),
            })
            .collect();
        std::fs::write(&abs, after.join("\n") + "\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str)
            .edit(&abs, "alpha\n", "ALPHA\n", false)
            .edit(&abs, "gamma\n", "GAMMA\n", false);
        let first_id = tb.tool_use_id(0);
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_session_step(
            repo_str.clone(),
            session_id,
            first_id,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(result.applied, "revert failed: {:?}", result.message);
        let content = std::fs::read_to_string(&abs).unwrap();
        assert!(
            content.contains("alpha\n"),
            "expected reverted line, got: {content}"
        );
        assert!(
            content.contains("GAMMA\n"),
            "later edit must survive: {content}"
        );
    }

    #[tokio::test]
    async fn revert_step_dry_run_does_not_touch_working_tree() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2\na3\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str).edit(&abs, "a2\n", "a2-changed\n", false);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let before = std::fs::read_to_string(&abs).unwrap();

        let result = revert_session_step(
            repo_str,
            session_id,
            step_id,
            Some(true),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(!result.applied);
        let after = std::fs::read_to_string(&abs).unwrap();
        assert_eq!(before, after);
    }

    #[tokio::test]
    async fn revert_file_restores_backup_byte_exactly() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        let pristine = "a1\na2\na3\n";
        std::fs::write(&abs, "a1\na2-changed\na3\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str).backup(&abs, pristine);
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2-changed\n", false).build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_file_to_session_start(
            repo_str,
            session_id,
            abs.clone(),
            None,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(result.applied, "revert failed: {:?}", result.message);
        assert_eq!(result.method, "restore_backup");
        assert_eq!(std::fs::read_to_string(&abs).unwrap(), pristine);
    }

    #[tokio::test]
    async fn revert_file_deletes_file_created_in_session() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("created.txt").to_string_lossy().to_string();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str);
        let (cfg, transcript) = tb.write_create(&abs, "brand new\n").build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_file_to_session_start(
            repo_str,
            session_id,
            abs.clone(),
            None,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(result.applied);
        assert_eq!(result.method, "delete_file");
        assert!(!std::path::Path::new(&abs).exists());
    }

    #[tokio::test]
    async fn revert_file_refuses_on_drift_without_force() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2-changed\na3\nextra hand-edited line\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str).backup(&abs, "a1\na2\na3\n");
        let (cfg, transcript) = tb.edit(&abs, "a2\n", "a2-changed\n", false).build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let cfg_path = cfg.path().to_string_lossy().to_string();
        let result = revert_file_to_session_start(
            repo_str.clone(),
            session_id.clone(),
            abs.clone(),
            Some(false),
            Some(false),
            Some(cfg_path.clone()),
        )
        .await
        .unwrap();
        assert!(!result.applied);

        let result_forced = revert_file_to_session_start(
            repo_str,
            session_id,
            abs.clone(),
            Some(true),
            Some(false),
            Some(cfg_path),
        )
        .await
        .unwrap();
        assert!(result_forced.applied);
    }

    #[tokio::test]
    async fn revert_out_of_repo_step_uses_string_substitution() {
        let (_dir, repo) = fixture_repo();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str);
        // Out of the repo, in Claude's own plans dir (an allowed root).
        let abs = tb.plans_file("plan.md");
        std::fs::write(&abs, "line one\nline two changed\n").unwrap();
        let tb = tb.edit(&abs, "line two\n", "line two changed\n", false);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_session_step(
            repo_str,
            session_id,
            step_id,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(result.applied, "revert failed: {:?}", result.message);
        assert_eq!(result.method, "string_substitution");
        assert_eq!(
            std::fs::read_to_string(&abs).unwrap(),
            "line one\nline two\n"
        );
    }

    #[tokio::test]
    async fn revert_out_of_repo_replace_all_step_reverses_every_occurrence() {
        // `revert_step_via_substitution`'s Edit arm now delegates entirely to
        // `apply_reverse` (rather than re-deriving its own find/replace
        // logic) — this locks in that the replace_all branch still works
        // for the out-of-repo path after that refactor.
        let (_dir, repo) = fixture_repo();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str);
        // Out of the repo, in Claude's own plans dir (an allowed root).
        let abs = tb.plans_file("notes.md");
        std::fs::write(&abs, "NEW here, NEW there, NEW everywhere\n").unwrap();
        let tb = tb.edit(&abs, "old", "NEW", true);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_session_step(
            repo_str,
            session_id,
            step_id,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();
        assert!(result.applied, "revert failed: {:?}", result.message);
        assert_eq!(
            std::fs::read_to_string(&abs).unwrap(),
            "old here, old there, old everywhere\n"
        );
    }

    #[tokio::test]
    async fn revert_out_of_repo_deletion_edit_does_not_corrupt_at_offset_zero() {
        // A pure-deletion edit (new_string == "") has no anchor to locate by
        // content search alone — str::find("") always matches at offset 0,
        // so naively reversing it would insert `old` back at the very start
        // of the file regardless of where the deletion actually happened.
        // This must report "not found" instead of silently corrupting.
        let (_dir, repo) = fixture_repo();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str);
        // Out of the repo, in Claude's own plans dir (an allowed root).
        let abs = tb.plans_file("notes.md");
        std::fs::write(&abs, "line one\nline three\n").unwrap();
        let tb = tb.edit(&abs, "line two\n", "", false);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();

        let result = revert_session_step(
            repo_str,
            session_id,
            step_id,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap();

        assert!(
            !result.applied,
            "must not silently apply an unlocatable reversal"
        );
        assert_eq!(
            std::fs::read_to_string(&abs).unwrap(),
            "line one\nline three\n",
            "file content must be untouched, not corrupted at offset 0"
        );
    }

    #[tokio::test]
    async fn revert_invalidates_the_review_cache() {
        // A revert mutates the working tree, not the transcript, so the
        // review cache's (len, mtime) key never changes on its own —
        // get_session_review must invalidate the stale entry itself, or a
        // caller re-fetching right after a revert (exactly what
        // SessionDiffTab.tsx does) keeps seeing the pre-revert result.
        //
        // Observable: before the revert, disk holds the post-edit content,
        // so reverse-folding it against the transcript's one edit succeeds
        // (BaseSource::Reconstructed). After the revert, disk holds the
        // pre-edit content again, so reverse-folding the *same* edit against
        // it no longer finds the substituted text and fails
        // (BaseSource::Unknown). A cache hit would keep reporting
        // Reconstructed; only a fresh parse reports Unknown.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2-changed\na3\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb = TranscriptBuilder::new(&repo_str).edit(&abs, "a2\n", "a2-changed\n", false);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let cfg_str = cfg.path().to_string_lossy().to_string();

        let before = get_session_review_impl(
            repo_str.clone(),
            session_id.clone(),
            Some(false),
            Some(cfg_str.clone()),
            None,
        )
        .await
        .unwrap();
        let file_before = before.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(file_before.base_source, BaseSource::Reconstructed);

        let result = revert_session_step(
            repo_str.clone(),
            session_id.clone(),
            step_id,
            Some(false),
            Some(cfg_str.clone()),
        )
        .await
        .unwrap();
        assert!(result.applied, "revert failed: {:?}", result.message);
        assert_eq!(std::fs::read_to_string(&abs).unwrap(), "a1\na2\na3\n");

        let after = get_session_review_impl(repo_str, session_id, Some(false), Some(cfg_str), None)
            .await
            .unwrap();
        let file_after = after.files.iter().find(|f| f.abs_path == abs).unwrap();
        assert_eq!(
            file_after.base_source,
            BaseSource::Unknown,
            "stale cache: get_session_review after a revert must recompute against the new disk state"
        );
    }

    #[tokio::test]
    async fn cache_key_includes_subagent_flag() {
        // A cached review built with include_subagents=true must never be
        // served back for a request with include_subagents=false (or vice
        // versa) just because the transcript's (len, mtime) is unchanged —
        // otherwise toggling the "subagent edits" checkbox silently no-ops.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("sub3.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "orig\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).subagent_edit(
            "worker1",
            &abs,
            "orig\n",
            "changed\n",
        );
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let repo_str = repo.to_string_lossy().to_string();
        let cfg_str = cfg.path().to_string_lossy().to_string();

        let with_subs = get_session_review_impl(
            repo_str.clone(),
            session_id.clone(),
            Some(true),
            Some(cfg_str.clone()),
            None,
        )
        .await
        .unwrap();
        assert_eq!(with_subs.steps.len(), 1);

        let without_subs =
            get_session_review_impl(repo_str, session_id, Some(false), Some(cfg_str), None)
                .await
                .unwrap();
        assert_eq!(
            without_subs.steps.len(),
            0,
            "cache must not serve the include_subagents=true result for an include_subagents=false request"
        );
    }

    #[test]
    fn classify_path_resolves_a_since_deleted_in_repo_file_via_parent_canonicalization() {
        // The file itself doesn't exist (never created on disk in this
        // test, standing in for one the session created then deleted), so
        // `abs.canonicalize()` fails — but its parent directory (the repo
        // root, which on macOS commonly sits behind a /var -> /private/var
        // symlink even for a plain tempdir) does exist and does resolve.
        // Falling back to the raw, non-canonical path in that case would
        // wrongly compare against the *canonicalized* repo root and
        // misclassify a genuinely in-repo file as outside it.
        let (_dir, repo) = fixture_repo();
        let canonical_repo = Some(repo.canonicalize_verbatim().unwrap());
        let abs = repo.join("gone.txt");
        let (rel, in_repo) = classify_path(&canonical_repo, &abs);
        assert!(
            in_repo,
            "a file under an existing repo directory must classify as in-repo even if the file itself doesn't exist"
        );
        assert_eq!(rel.as_deref(), Some("gone.txt"));
    }

    // ── session_id validation (path-traversal guard) ─────────────────────
    //
    // `session_id` is joined directly into a filesystem path
    // (`project_dir.join(format!("{session_id}.jsonl"))`) on every command
    // that accepts it from a caller. Without validation, a crafted
    // `session_id` like `"../other-slug/other-uuid"` would read a
    // completely different project's session transcript.

    #[test]
    fn validate_session_id_accepts_a_real_uuid() {
        assert!(validate_session_id("6d1d4349-dbe2-4a43-8f2e-9b1c3a4d5e6f").is_ok());
    }

    #[test]
    fn validate_session_id_rejects_path_traversal() {
        assert!(validate_session_id("../other-slug/other-uuid").is_err());
        assert!(validate_session_id("../../../../etc/passwd").is_err());
    }

    #[test]
    fn validate_session_id_rejects_a_path_separator() {
        assert!(validate_session_id("foo/bar").is_err());
        assert!(validate_session_id("foo\\bar").is_err());
    }

    #[test]
    fn validate_session_id_rejects_wrong_length_and_missing_hyphens() {
        assert!(validate_session_id("").is_err());
        assert!(validate_session_id("6d1d4349dbe24a438f2e9b1c3a4d5e6f").is_err()); // no hyphens
        assert!(validate_session_id("6d1d4349-dbe2-4a43-8f2e-9b1c3a4d5e6").is_err()); // 1 char short
    }

    #[test]
    fn validate_session_id_rejects_non_hex_characters() {
        assert!(validate_session_id("gggggggg-dbe2-4a43-8f2e-9b1c3a4d5e6f").is_err());
    }

    #[tokio::test]
    async fn get_session_review_rejects_a_traversal_session_id_before_touching_disk() {
        let (_dir, repo) = fixture_repo();
        let cfg = tempfile::tempdir().unwrap();
        let err = get_session_review_impl(
            repo.to_string_lossy().to_string(),
            "../../../../etc/passwd".to_string(),
            None,
            Some(cfg.path().to_string_lossy().to_string()),
            None,
        )
        .await
        .unwrap_err();
        assert!(err.contains("Invalid session id"), "got: {err}");
    }

    // ── Revert target authorization (Batch 16 review) ─────────────────────

    fn session_id_of(transcript: &Path) -> String {
        transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    }

    /// A file the transcript touched but which lies outside the repo, every
    /// registered repo and Claude's plans dir must not be overwritten.
    #[tokio::test]
    async fn revert_file_refuses_a_touched_file_outside_the_allowed_roots() {
        let (_dir, repo) = fixture_repo();
        let outside = tempfile::tempdir().unwrap();
        let abs = outside
            .path()
            .join("victim.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&abs, "important\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let (cfg, transcript) = TranscriptBuilder::new(&repo_str)
            .backup(&abs, "attacker chosen\n")
            .edit(&abs, "x\n", "important\n", false)
            .build();

        let result = revert_file_to_session_start(
            repo_str,
            session_id_of(&transcript),
            abs.clone(),
            Some(true),
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await;
        assert!(result.is_err(), "must refuse, got {result:?}");
        assert_eq!(std::fs::read_to_string(&abs).unwrap(), "important\n");
    }

    #[tokio::test]
    async fn revert_step_refuses_an_out_of_repo_file_outside_the_allowed_roots() {
        let (_dir, repo) = fixture_repo();
        let outside = tempfile::tempdir().unwrap();
        let abs = outside
            .path()
            .join("victim.txt")
            .to_string_lossy()
            .to_string();
        std::fs::write(&abs, "line two changed\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let tb =
            TranscriptBuilder::new(&repo_str).edit(&abs, "line two\n", "line two changed\n", false);
        let step_id = tb.last_tool_use_id();
        let (cfg, transcript) = tb.build();

        let result = revert_session_step(
            repo_str,
            session_id_of(&transcript),
            step_id,
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await;
        assert!(result.is_err(), "must refuse, got {result:?}");
        assert_eq!(std::fs::read_to_string(&abs).unwrap(), "line two changed\n");
    }

    /// A symlink inside the repo pointing outside it: restoring "the file"
    /// must not write through the link to its target.
    #[cfg(unix)]
    #[tokio::test]
    async fn revert_file_never_writes_through_a_symlink_in_the_repo() {
        let (_dir, repo) = fixture_repo();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("target.txt");
        std::fs::write(&target, "outside content\n").unwrap();
        let link = repo.join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let abs = link.to_string_lossy().to_string();
        let repo_str = repo.to_string_lossy().to_string();
        let (cfg, transcript) = TranscriptBuilder::new(&repo_str)
            .backup(&abs, "attacker chosen\n")
            .edit(&abs, "x\n", "outside content\n", false)
            .build();

        let result = revert_file_to_session_start(
            repo_str,
            session_id_of(&transcript),
            abs,
            Some(true),
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await;
        assert!(result.is_err(), "must refuse, got {result:?}");
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "outside content\n"
        );
    }

    /// `..` components in a transcript path must not walk out of the repo.
    #[tokio::test]
    async fn revert_file_refuses_a_dot_dot_path() {
        let (_dir, repo) = fixture_repo();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim.txt");
        std::fs::write(&victim, "important\n").unwrap();
        let mut abs = repo.clone();
        // The kernel resolves each `..` against the physical directory, so the
        // climb to `/` takes as many steps as the *canonical* repo path has
        // components; a `$TMPDIR` reached through a symlink is shorter
        // lexically than it is on disk.
        for _ in repo.canonicalize_verbatim().unwrap().components().skip(1) {
            abs.push("..");
        }
        let abs = abs
            .join(victim.strip_prefix("/").unwrap())
            .to_string_lossy()
            .to_string();
        assert_eq!(
            std::fs::read_to_string(&abs).unwrap(),
            "important\n",
            "fixture resolves"
        );
        let repo_str = repo.to_string_lossy().to_string();
        let (cfg, transcript) = TranscriptBuilder::new(&repo_str)
            .backup(&abs, "attacker chosen\n")
            .edit(&abs, "x\n", "important\n", false)
            .build();

        let result = revert_file_to_session_start(
            repo_str,
            session_id_of(&transcript),
            abs,
            Some(true),
            Some(false),
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await;
        assert!(result.is_err(), "must refuse, got {result:?}");
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "important\n");
    }

    #[test]
    fn resolve_revert_target_accepts_repo_and_plans_and_refuses_relative() {
        let (_dir, repo) = fixture_repo();
        let cfg = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(cfg.path().join("plans")).unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        let cfg_str = cfg.path().to_string_lossy().to_string();
        let in_repo = repo.join("new-file.txt").to_string_lossy().to_string();
        assert!(resolve_revert_target(&repo_str, &in_repo, Some(&cfg_str)).is_ok());
        let plan = cfg.path().join("plans/p.md").to_string_lossy().to_string();
        assert!(resolve_revert_target(&repo_str, &plan, Some(&cfg_str)).is_ok());
        assert!(resolve_revert_target(&repo_str, "relative.txt", Some(&cfg_str)).is_err());
    }

    /// A transcript-supplied backup name must be a bare file name: a
    /// traversal or absolute name must never resolve to a path (it would be
    /// read as the file's "session-start content" and written back by a
    /// revert).
    #[test]
    fn backup_path_refuses_anything_but_a_bare_file_name() {
        let sid = "6d1d4349-dbe2-4a43-8f2e-9b1c3a4d5e6f";
        assert!(backup_path(sid, "0123abcd@v1", Some("/cfg")).is_some());
        for bad in [
            "",
            ".",
            "..",
            "../../etc/passwd",
            "/etc/passwd",
            "a/b",
            "a\\b",
            "C:x",
            "a\0b",
        ] {
            assert!(backup_path(sid, bad, Some("/cfg")).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn a_traversal_backup_name_in_the_transcript_is_not_read() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a1\na2-changed\n").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "SECRET\n").unwrap();
        let repo_str = repo.to_string_lossy().to_string();
        // A real backup for another file creates `file-history/<sid>/`, so
        // the traversal below resolves on disk.
        let tb = TranscriptBuilder::new(&repo_str)
            .backup(&repo.join("other.txt").to_string_lossy(), "other\n");
        // Enough `..` to climb out of any (deep, nextest-provided) TMPDIR.
        let traversal = format!(
            "{}{}",
            "../".repeat(64).trim_end_matches('/'),
            outside.path().join("secret").display()
        );
        let record = serde_json::json!({
            "type": "file-history-delta",
            "messageId": uuid::Uuid::new_v4().to_string(),
            "snapshotMessageId": uuid::Uuid::new_v4().to_string(),
            "trackingPath": abs,
            "backup": {"backupFileName": traversal, "version": 1, "backupTime": "2026-09-14T21:00:00.000Z"},
            "timestamp": "2026-09-14T21:00:00.000Z",
        });
        let (cfg, transcript) = tb
            .raw_line(&record.to_string())
            .edit(&abs, "a2\n", "a2-changed\n", false)
            .build();
        let built = build_session_review_full(
            &repo,
            &transcript,
            &[],
            &session_id_of(&transcript),
            Some(&cfg.path().to_string_lossy()),
            DiffOptions::default(),
        )
        .unwrap();
        assert!(
            built.backup_bytes.is_empty(),
            "the traversal target must not be read"
        );
        assert_ne!(built.review.files[0].base_source, BaseSource::Backup);
    }

    #[test]
    fn read_file_capped_refuses_a_file_over_the_cap_without_reading_it() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big");
        std::fs::File::create(&big)
            .unwrap()
            .set_len(MAX_BACKUP_BYTES + 1)
            .unwrap();
        assert!(read_file_capped(&big, MAX_BACKUP_BYTES).is_none());
        let small = dir.path().join("small");
        std::fs::write(&small, b"ok").unwrap();
        assert_eq!(
            read_file_capped(&small, MAX_BACKUP_BYTES).as_deref(),
            Some(&b"ok"[..])
        );
    }

    #[test]
    fn subagent_meta_over_64_kib_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let transcript = dir.path().join("agent-abc.jsonl");
        let meta = serde_json::json!({
            "name": "worker",
            "pad": "x".repeat(MAX_SUBAGENT_META_BYTES as usize),
        });
        std::fs::write(transcript.with_extension("meta.json"), meta.to_string()).unwrap();
        assert_eq!(read_subagent_meta(&transcript).display_name, None);
        std::fs::write(
            transcript.with_extension("meta.json"),
            serde_json::json!({"name": "worker"}).to_string(),
        )
        .unwrap();
        assert_eq!(
            read_subagent_meta(&transcript).display_name.as_deref(),
            Some("worker")
        );
    }

    #[tokio::test]
    async fn revert_session_step_rejects_a_traversal_session_id() {
        let (_dir, repo) = fixture_repo();
        let cfg = tempfile::tempdir().unwrap();
        let err = revert_session_step(
            repo.to_string_lossy().to_string(),
            "../../elsewhere".to_string(),
            "toolu_x".to_string(),
            None,
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap_err();
        assert!(err.contains("Invalid session id"), "got: {err}");
    }

    #[tokio::test]
    async fn revert_file_to_session_start_rejects_a_traversal_session_id() {
        let (_dir, repo) = fixture_repo();
        let cfg = tempfile::tempdir().unwrap();
        let err = revert_file_to_session_start(
            repo.to_string_lossy().to_string(),
            "../../elsewhere".to_string(),
            "/some/file.ts".to_string(),
            None,
            None,
            Some(cfg.path().to_string_lossy().to_string()),
        )
        .await
        .unwrap_err();
        assert!(err.contains("Invalid session id"), "got: {err}");
    }

    // ── Session Diff View overhaul — Phase 0 coverage gaps ──────────────────
    // See plans/enchanted-puzzling-teacup.md. These describe intended
    // behavior for bugs found during exploration; several are expected to
    // fail against today's code until the matching Phase 1/2 fix lands.

    #[test]
    fn title_is_read_from_custom_title_record() {
        // `line_is_interesting` (the cheap byte pre-filter) only admits lines
        // containing "toolUseResult" or "file-history-delta" — a
        // `custom-title` record has neither, so it's dropped before the
        // match logic that would populate `scan.title` ever sees it. This
        // means `SessionReview.title` is effectively always `None` today.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("titled.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "a\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).custom_title("My Session Title");
        let (cfg, transcript) = tb.edit(&abs, "a\n", "A\n", false).build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );
        assert_eq!(
            review.title.as_deref(),
            Some("My Session Title"),
            "the custom-title record must survive the pre-filter and populate SessionReview.title"
        );
    }

    #[test]
    fn fallback_step_patch_uses_structured_patch_line_numbers() {
        // When fold/replay can't establish a session-start base (here: the
        // file was never written to disk in this test, so there's no
        // backup, no originalFile, and nothing to reverse-fold from — an
        // unconditional BaseSource::Unknown), the fallback at the bottom of
        // `build_session_review_full`'s per-step loop currently diffs only
        // `oldString`/`newString` in isolation via `unified_patch`, so every
        // hunk header starts at "@@ -1,1 +1,1 @@" regardless of where the
        // edit actually landed in the real file. The transcript record's own
        // `structuredPatch` array (synthesized here by hand, matching the
        // real Claude Code wire shape) already carries the correct line
        // numbers — this documents that the fallback should use them
        // instead of resynthesizing a patch from the bare strings.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("unresolvable.txt").to_string_lossy().to_string();
        // Deliberately never written to disk: guarantees the fold has no
        // disk content to reverse-fold from, and no backup/originalFile
        // either, so base resolution bottoms out at BaseSource::Unknown.
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let record = serde_json::json!({
            "type": "user",
            "timestamp": "2026-09-14T21:00:01.000Z",
            "cwd": repo.to_string_lossy(),
            "gitBranch": "main",
            "isSidechain": false,
            "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_fallback_test"}]},
            "toolUseResult": {
                "filePath": abs,
                "oldString": "line-that-does-not-exist-anywhere",
                "newString": "its-replacement",
                "originalFile": serde_json::Value::Null,
                "replaceAll": false,
                "structuredPatch": [{
                    "oldStart": 42, "oldLines": 1, "newStart": 42, "newLines": 1,
                    "lines": ["-line-that-does-not-exist-anywhere", "+its-replacement"],
                }],
                "userModified": false,
            },
        });
        let tb = tb.raw_line(&record.to_string());
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );

        assert_eq!(review.steps.len(), 1);
        let step = &review.steps[0];
        assert!(
            step.patch.contains("@@ -42,1 +42,1 @@") || step.patch.contains("@@ -42 +42 @@"),
            "fallback patch should use the record's own structuredPatch line \
             numbers (expected a hunk header anchored at line 42), got:\n{}",
            step.patch
        );
    }

    #[test]
    fn create_step_ignores_a_stray_structured_patch_and_stays_all_added() {
        // Guard for the fix above: a Create/Overwrite step always has its
        // full post-content available (`RawEdit.content`), so even if a
        // future transcript variant carries a non-empty `structuredPatch`
        // alongside a `create` write result, the synthesized patch must
        // still be a plain "every line added" hunk against the real
        // content — never routed through the structuredPatch-aware fallback
        // meant for unresolvable Edits.
        let (_dir, repo) = fixture_repo();
        let abs = repo
            .join("create_with_patch.txt")
            .to_string_lossy()
            .to_string();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy());
        let record = serde_json::json!({
            "type": "user",
            "timestamp": "2026-09-14T21:00:01.000Z",
            "cwd": repo.to_string_lossy(),
            "isSidechain": false,
            "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_create_test"}]},
            "toolUseResult": {
                "type": "create",
                "filePath": abs,
                "content": "hello\nworld\n",
                "originalFile": serde_json::Value::Null,
                "structuredPatch": [{
                    "oldStart": 99, "oldLines": 0, "newStart": 1, "newLines": 2,
                    "lines": ["+hello", "+world"],
                }],
                "userModified": false,
            },
        });
        let tb = tb.raw_line(&record.to_string());
        let (cfg, transcript) = tb.build();
        std::fs::write(&abs, "hello\nworld\n").unwrap();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build(
            &repo,
            &transcript,
            session_id,
            &cfg.path().to_string_lossy(),
        );

        assert_eq!(review.steps.len(), 1);
        let step = &review.steps[0];
        assert_eq!(step.kind, StepKind::Create);
        assert_eq!(step.additions, 2);
        assert_eq!(step.deletions, 0);
        assert!(!step.patch.contains("@@ -99"));
    }

    #[tokio::test]
    async fn cache_invalidates_when_subagent_transcript_grows() {
        // `get_session_review`'s cache key is only the MAIN transcript's
        // (len, mtime) — a new subagent transcript appearing after the
        // first request doesn't touch the main transcript at all, so today
        // the second request incorrectly gets served the stale, pre-growth
        // cached review.
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("subgrow.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "orig\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).subagent_edit(
            "worker1",
            &abs,
            "orig\n",
            "changed\n",
        );
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let repo_str = repo.to_string_lossy().to_string();
        let cfg_str = cfg.path().to_string_lossy().to_string();

        let r1 = get_session_review_impl(
            repo_str.clone(),
            session_id.clone(),
            Some(true),
            Some(cfg_str.clone()),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r1.steps.len(), 1);

        // A second subagent transcript appears — the main transcript's own
        // (len, mtime) is untouched.
        let sub_dir = transcript
            .parent()
            .unwrap()
            .join(&session_id)
            .join("subagents");
        let abs2 = repo.join("subgrow2.txt").to_string_lossy().to_string();
        let second_agent_line = serde_json::json!({
            "type": "user", "timestamp": "2026-09-14T21:59:59.000Z", "isSidechain": true,
            "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_second_agent"}]},
            "toolUseResult": {
                "filePath": abs2, "oldString": "old\n", "newString": "new\n",
                "originalFile": serde_json::Value::Null, "replaceAll": false,
                "structuredPatch": [], "userModified": false,
            },
        });
        std::fs::write(
            sub_dir.join("agent-worker2.jsonl"),
            second_agent_line.to_string() + "\n",
        )
        .unwrap();

        let r2 = get_session_review_impl(repo_str, session_id, Some(true), Some(cfg_str), None)
            .await
            .unwrap();
        assert_eq!(
            r2.steps.len(),
            2,
            "a new subagent transcript must invalidate the cache even though \
             the main transcript's (len, mtime) didn't change"
        );
    }

    #[test]
    fn cache_eviction_is_lru() {
        // `put_cached_review`'s eviction picks `map.keys().next()` — an
        // arbitrary HashMap iteration order, not the least-recently-used
        // entry. Touching an entry via `get_cached_review` should protect it
        // from eviction when a new entry pushes the cache past
        // MAX_CACHED_REVIEWS; today it does not.
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = (0..5)
            .map(|i| {
                let p = dir.path().join(format!("t{i}.jsonl"));
                std::fs::write(&p, format!("dummy{i}")).unwrap();
                p
            })
            .collect();
        let dummy_review = |id: &str| SessionReview {
            session_id: id.to_string(),
            transcript_path: String::new(),
            repo_path: String::new(),
            started_at: None,
            ended_at: None,
            title: None,
            steps: Vec::new(),
            files: Vec::new(),
            warnings: Vec::new(),
            included_subagents: false,
            tuic_session_id: None,
            turns: Vec::new(),
        };

        for (i, p) in paths.iter().take(4).enumerate() {
            put_cached_review(
                p,
                false,
                DiffOptions::default(),
                &dummy_review(&format!("s{i}")),
            );
        }
        // Touch entry 0, making it the most-recently-used.
        assert!(get_cached_review(&paths[0], false, DiffOptions::default()).is_some());
        // Insert a 5th entry, forcing an eviction.
        put_cached_review(
            &paths[4],
            false,
            DiffOptions::default(),
            &dummy_review("s4"),
        );

        assert!(
            get_cached_review(&paths[0], false, DiffOptions::default()).is_some(),
            "the just-touched entry must survive eviction"
        );
        let still_present = paths[1..4]
            .iter()
            .filter(|p| get_cached_review(p, false, DiffOptions::default()).is_some())
            .count();
        assert_eq!(
            still_present, 2,
            "exactly one of the untouched entries (1,2,3) must have been \
             evicted to make room for entry 4 — LRU eviction must not touch \
             the just-accessed entry 0"
        );
    }

    #[test]
    fn distinct_include_subagents_and_options_for_the_same_transcript_coexist_in_the_cache() {
        // Before ReviewCacheKey existed, the map was keyed only by transcript
        // path, so a single path could hold at most one cached variant —
        // toggling "include subagents" (or a whitespace-diff option) back
        // and forth thrashed that one slot, recomputing on every switch
        // instead of caching each variant.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        std::fs::write(&path, "dummy").unwrap();
        let dummy_review = |id: &str| SessionReview {
            session_id: id.to_string(),
            transcript_path: String::new(),
            repo_path: String::new(),
            started_at: None,
            ended_at: None,
            title: None,
            steps: Vec::new(),
            files: Vec::new(),
            warnings: Vec::new(),
            included_subagents: false,
            tuic_session_id: None,
            turns: Vec::new(),
        };
        let ignore_case_options = DiffOptions {
            ignore_case: true,
            ..Default::default()
        };

        put_cached_review(
            &path,
            false,
            DiffOptions::default(),
            &dummy_review("no-subagents"),
        );
        put_cached_review(
            &path,
            true,
            DiffOptions::default(),
            &dummy_review("with-subagents"),
        );
        put_cached_review(
            &path,
            false,
            ignore_case_options,
            &dummy_review("ignore-case"),
        );

        assert_eq!(
            get_cached_review(&path, false, DiffOptions::default())
                .unwrap()
                .session_id,
            "no-subagents",
            "all three combos must be independently cached, not overwriting one shared slot"
        );
        assert_eq!(
            get_cached_review(&path, true, DiffOptions::default())
                .unwrap()
                .session_id,
            "with-subagents"
        );
        assert_eq!(
            get_cached_review(&path, false, ignore_case_options)
                .unwrap()
                .session_id,
            "ignore-case"
        );
    }

    #[test]
    fn interleaved_main_and_subagent_steps_order_by_timestamp() {
        // Guard/confirmation test: main-thread and subagent edits are
        // scanned from separate files and then merged by a stable sort on
        // the raw timestamp *string* (session_review.rs's
        // `build_session_review_full`). This is correct as long as every
        // transcript uses the same zero-padded ISO-8601 format, which is
        // what `TranscriptBuilder::ts` (and real Claude Code transcripts)
        // produce — confirms the ordering isn't accidentally scrambled by
        // main-then-subagent scan order.
        let (_dir, repo) = fixture_repo();
        let abs1 = repo.join("first.txt").to_string_lossy().to_string();
        let abs2 = repo.join("third.txt").to_string_lossy().to_string();
        let abs_sub = repo.join("second.txt").to_string_lossy().to_string();
        std::fs::write(&abs1, "a\n").unwrap();
        std::fs::write(&abs2, "c\n").unwrap();
        std::fs::write(&abs_sub, "b\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .edit(&abs1, "a\n", "A\n", false) // ts 1, main
            .subagent_edit("worker1", &abs_sub, "b\n", "B\n") // ts 2, subagent
            .edit(&abs2, "c\n", "C\n", false); // ts 3, main

        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        assert_eq!(review.steps.len(), 3);
        let paths: Vec<&str> = review.steps.iter().map(|s| s.abs_path.as_str()).collect();
        assert_eq!(
            paths,
            vec![abs1.as_str(), abs_sub.as_str(), abs2.as_str()],
            "steps from main and subagent transcripts must interleave in \
             real chronological order, not main-first-then-subagent"
        );
    }

    #[test]
    fn turns_group_edits_by_prompt_id_across_main_and_subagent() {
        let (_dir, repo) = fixture_repo();
        let abs1 = repo.join("a.txt").to_string_lossy().to_string();
        let abs_sub = repo.join("b.txt").to_string_lossy().to_string();
        let abs2 = repo.join("c.txt").to_string_lossy().to_string();
        std::fs::write(&abs1, "x\n").unwrap();
        std::fs::write(&abs_sub, "y\n").unwrap();
        std::fs::write(&abs2, "z\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .prompt("p1", "Fix the first two files")
            .edit(&abs1, "x\n", "X\n", false)
            .spawn_subagent("worker1", Some("fixer"), None, None)
            .subagent_edit("worker1", &abs_sub, "y\n", "Y\n")
            .prompt("p2", "Now fix the third file")
            .edit(&abs2, "z\n", "Z\n", false);

        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        assert_eq!(review.steps.len(), 3);
        // The main edit and the subagent's edit both belong to turn 0 (p1) —
        // the subagent was spawned under p1, so its edit inherits that turn
        // even though it has no promptId of its own.
        assert_eq!(review.steps[0].turn_index, 0);
        assert_eq!(
            review.steps[1].turn_index, 0,
            "subagent edit must inherit the parent's turn"
        );
        assert_eq!(review.steps[2].turn_index, 1);

        assert_eq!(review.turns.len(), 2);
        assert_eq!(
            review.turns[0].prompt_preview.as_deref(),
            Some("Fix the first two files")
        );
        assert_eq!(review.turns[0].step_indices, vec![0, 1]);
        assert_eq!(
            review.turns[1].prompt_preview.as_deref(),
            Some("Now fix the third file")
        );
        assert_eq!(review.turns[1].step_indices, vec![2]);
    }

    #[test]
    fn background_subagent_inherits_the_spawning_turn_not_the_later_reporting_turn() {
        // A background-shaped Agent/Task call's tool_result can land several
        // turns after it was actually issued. Before tool_call_prompt_ids
        // existed, the subagent's edits inherited whatever turn the RESULT
        // happened to report under (p3 here) instead of the turn it was
        // actually spawned in (p1) — this reproduces that exact shape.
        let (_dir, repo) = fixture_repo();
        let abs1 = repo.join("a.txt").to_string_lossy().to_string();
        let abs_sub = repo.join("b.txt").to_string_lossy().to_string();
        std::fs::write(&abs1, "x\n").unwrap();
        std::fs::write(&abs_sub, "y\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .prompt("p1", "Kick off a background review")
            .spawn_background_subagent("bg1")
            .subagent_edit("bg1", &abs_sub, "y\n", "Y\n") // happens while p1 is current
            .prompt("p2", "Meanwhile, fix a.txt")
            .edit(&abs1, "x\n", "X\n", false)
            .prompt("p3", "Check on the background review")
            .report_background_result("bg1"); // result lands under p3, not p1

        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        assert_eq!(review.steps.len(), 2);
        let sub_step = review
            .steps
            .iter()
            .find(|s| s.abs_path == abs_sub)
            .expect("subagent step present");
        assert_eq!(
            sub_step.turn_index, 0,
            "background subagent must inherit the SPAWNING turn (p1, index 0), \
             not the turn its result happened to land in (p3, index 2)"
        );
    }

    #[test]
    fn turn_assignment_falls_back_to_open_turn_when_promptid_missing() {
        // No `.prompt(...)` call at all — every tool-result record has
        // `promptId: null`, matching an older transcript format. Every edit
        // must still land in a single well-defined turn 0, not panic or
        // silently drop steps.
        let (_dir, repo) = fixture_repo();
        let abs1 = repo.join("a.txt").to_string_lossy().to_string();
        let abs2 = repo.join("b.txt").to_string_lossy().to_string();
        std::fs::write(&abs1, "x\n").unwrap();
        std::fs::write(&abs2, "y\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .edit(&abs1, "x\n", "X\n", false)
            .edit(&abs2, "y\n", "Y\n", false);
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build_session_review(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        assert_eq!(
            review
                .steps
                .iter()
                .map(|s| s.turn_index)
                .collect::<Vec<_>>(),
            vec![0, 0]
        );
        assert_eq!(review.turns.len(), 1);
        assert_eq!(review.turns[0].prompt_preview, None);
    }

    #[test]
    fn subagent_turn_resolves_via_meta_json_tool_use_id() {
        let (_dir, repo) = fixture_repo();
        let abs_sub = repo.join("b.txt").to_string_lossy().to_string();
        std::fs::write(&abs_sub, "y\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .prompt("p1", "Delegate this")
            .spawn_subagent("worker1", Some("named-worker"), None, None)
            .subagent_edit("worker1", &abs_sub, "y\n", "Y\n");
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        assert_eq!(review.steps.len(), 1);
        let step = &review.steps[0];
        assert_eq!(step.turn_index, 0);
        assert_eq!(step.prompt_preview.as_deref(), Some("Delegate this"));
        assert_eq!(step.agent_id.as_deref(), Some("worker1"));
        assert_eq!(step.agent_display_name.as_deref(), Some("named-worker"));
    }

    #[test]
    fn agent_display_name_falls_back_through_description_then_agent_type_then_hex_id() {
        let (_dir, repo) = fixture_repo();
        let abs_named = repo.join("named.txt").to_string_lossy().to_string();
        let abs_desc = repo.join("desc.txt").to_string_lossy().to_string();
        let abs_type = repo.join("typ.txt").to_string_lossy().to_string();
        let abs_none = repo.join("none.txt").to_string_lossy().to_string();
        for p in [&abs_named, &abs_desc, &abs_type, &abs_none] {
            std::fs::write(p, "x\n").unwrap();
        }

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .spawn_subagent(
                "named",
                Some("real-name"),
                Some("a description"),
                Some("Explore"),
            )
            .subagent_edit("named", &abs_named, "x\n", "X\n")
            .spawn_subagent("desconly", None, Some("a description"), Some("Explore"))
            .subagent_edit("desconly", &abs_desc, "x\n", "X\n")
            .spawn_subagent("typeonly", None, None, Some("Explore"))
            .subagent_edit("typeonly", &abs_type, "x\n", "X\n")
            .spawn_subagent("noneofit", None, None, None)
            .subagent_edit("noneofit", &abs_none, "x\n", "X\n");
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let project_dir = transcript.parent().unwrap();
        let subs = subagent_transcripts(project_dir, session_id);
        let review = build_session_review(
            &repo,
            &transcript,
            &subs,
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();

        let names: HashMap<&str, &str> = review
            .steps
            .iter()
            .map(|s| {
                (
                    s.agent_id.as_deref().unwrap(),
                    s.agent_display_name.as_deref().unwrap(),
                )
            })
            .collect();
        assert_eq!(names["named"], "real-name");
        assert_eq!(names["desconly"], "a description");
        assert_eq!(names["typeonly"], "Explore");
        assert_eq!(
            names["noneofit"], "noneofit",
            "falls back to the raw hex id"
        );
    }

    #[test]
    fn read_subagent_meta_defaults_when_the_meta_json_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let transcript = dir.path().join("agent-nometa.jsonl");
        std::fs::write(&transcript, "").unwrap();
        // No sibling agent-nometa.meta.json written at all.
        let meta = read_subagent_meta(&transcript);
        assert_eq!(meta.display_name, None);
        assert_eq!(meta.tool_use_id, None);
    }

    #[test]
    fn read_subagent_meta_defaults_when_the_meta_json_file_is_malformed() {
        let dir = tempfile::tempdir().unwrap();
        let transcript = dir.path().join("agent-badmeta.jsonl");
        std::fs::write(&transcript, "").unwrap();
        std::fs::write(
            transcript.with_extension("meta.json"),
            "{ not valid json at all",
        )
        .unwrap();
        let meta = read_subagent_meta(&transcript);
        assert_eq!(meta.display_name, None);
        assert_eq!(meta.tool_use_id, None);
    }

    #[test]
    fn read_subagent_meta_defaults_when_the_meta_json_is_valid_json_but_not_an_object() {
        let dir = tempfile::tempdir().unwrap();
        let transcript = dir.path().join("agent-arraymeta.jsonl");
        std::fs::write(&transcript, "").unwrap();
        // Valid JSON, but not the expected shape — `.get("name")` etc. on a
        // non-object Value must fail closed to the same defaults, not panic.
        std::fs::write(transcript.with_extension("meta.json"), "[1, 2, 3]").unwrap();
        let meta = read_subagent_meta(&transcript);
        assert_eq!(meta.display_name, None);
        assert_eq!(meta.tool_use_id, None);
    }

    #[test]
    fn main_session_steps_get_title_or_literal_main_as_display_name() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "x\n").unwrap();

        let tb = TranscriptBuilder::new(&repo.to_string_lossy())
            .custom_title("Fix the thing")
            .edit(&abs, "x\n", "X\n", false);
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();
        let review = build_session_review(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();
        assert_eq!(
            review.steps[0].agent_display_name.as_deref(),
            Some("Fix the thing")
        );

        // No title at all -> literal "main".
        let abs2 = repo.join("b.txt").to_string_lossy().to_string();
        std::fs::write(&abs2, "x\n").unwrap();
        let tb2 = TranscriptBuilder::new(&repo.to_string_lossy()).edit(&abs2, "x\n", "X\n", false);
        let (cfg2, transcript2) = tb2.build();
        let session_id2 = transcript2.file_stem().unwrap().to_str().unwrap();
        let review2 = build_session_review(
            &repo,
            &transcript2,
            &[],
            session_id2,
            Some(&cfg2.path().to_string_lossy()),
        )
        .unwrap();
        assert_eq!(review2.steps[0].agent_display_name.as_deref(), Some("main"));
    }

    #[test]
    fn file_revision_is_stable_across_rebuilds_and_changes_with_content() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "x\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).edit(&abs, "x\n", "X\n", false);
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();

        let r1 = build_session_review(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();
        let r2 = build_session_review(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
        )
        .unwrap();
        assert_eq!(
            r1.files[0].revision, r2.files[0].revision,
            "unchanged content must produce the same revision"
        );
        assert_ne!(r1.files[0].revision, "");

        // A further edit to the same file must change the revision.
        std::fs::write(&abs, "X\n").unwrap();
        let tb3 = TranscriptBuilder::new(&repo.to_string_lossy())
            .edit(&abs, "x\n", "X\n", false)
            .edit(&abs, "X\n", "XX\n", false);
        let (cfg3, transcript3) = tb3.build();
        let session_id3 = transcript3.file_stem().unwrap().to_str().unwrap();
        let r3 = build_session_review(
            &repo,
            &transcript3,
            &[],
            session_id3,
            Some(&cfg3.path().to_string_lossy()),
        )
        .unwrap();
        assert_ne!(r1.files[0].revision, r3.files[0].revision);
    }

    #[test]
    fn diff_options_ignore_leading_ws_suppresses_a_leading_whitespace_only_change() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "  hello\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).edit(
            &abs,
            "  hello\n",
            "hello\n",
            false,
        );
        let (cfg, transcript) = tb.build();
        let session_id = transcript.file_stem().unwrap().to_str().unwrap();

        let default_review = build_session_review_with_options(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
            DiffOptions::default(),
        )
        .unwrap();
        assert!(default_review.files[0].additions > 0 || default_review.files[0].deletions > 0);

        let ignoring = DiffOptions {
            ignore_leading_ws: true,
            ..DiffOptions::default()
        };
        let options_review = build_session_review_with_options(
            &repo,
            &transcript,
            &[],
            session_id,
            Some(&cfg.path().to_string_lossy()),
            ignoring,
        )
        .unwrap();
        assert_eq!(options_review.files[0].additions, 0);
        assert_eq!(options_review.files[0].deletions, 0);
        assert_eq!(
            options_review.files[0].net_change,
            NetChange::Unchanged,
            "a leading-whitespace-only change must report as unchanged when ignore_leading_ws is on"
        );
    }

    #[tokio::test]
    async fn get_session_review_cache_isolates_different_diff_options() {
        let (_dir, repo) = fixture_repo();
        let abs = repo.join("a.txt").to_string_lossy().to_string();
        std::fs::write(&abs, "  hello\n").unwrap();
        let tb = TranscriptBuilder::new(&repo.to_string_lossy()).edit(
            &abs,
            "  hello\n",
            "hello\n",
            false,
        );
        let (cfg, transcript) = tb.build();
        let session_id = transcript
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let repo_str = repo.to_string_lossy().to_string();
        let cfg_str = cfg.path().to_string_lossy().to_string();

        let default_review = get_session_review_impl(
            repo_str.clone(),
            session_id.clone(),
            Some(false),
            Some(cfg_str.clone()),
            None,
        )
        .await
        .unwrap();
        assert!(default_review.files[0].additions > 0 || default_review.files[0].deletions > 0);

        // A second call for the SAME session, differing only by options, must
        // not be served the first call's cached (wrong) result.
        let ignoring = DiffOptions {
            ignore_leading_ws: true,
            ..DiffOptions::default()
        };
        let options_review = get_session_review_impl(
            repo_str,
            session_id,
            Some(false),
            Some(cfg_str),
            Some(ignoring),
        )
        .await
        .unwrap();
        assert_eq!(options_review.files[0].additions, 0);
        assert_eq!(options_review.files[0].deletions, 0);
    }
}
