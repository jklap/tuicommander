#![recursion_limit = "256"]
#![cfg_attr(
    not(feature = "desktop"),
    allow(dead_code, unused_imports, unused_variables)
)]

pub(crate) mod accounts;
#[cfg(test)]
mod accounts_regression_tests;
pub mod acp;
pub(crate) mod acp_chat;
pub(crate) mod acp_commands;
mod acp_message_actions;
pub(crate) mod agent;
pub(crate) mod agent_health;
pub(crate) mod agent_hook;
pub(crate) mod agent_hook_codex;
pub(crate) mod agent_hook_codex_trust;
pub(crate) mod agent_hook_commands;
pub(crate) mod agent_hook_installer;
pub(crate) mod agent_hook_launch;
pub(crate) mod agent_hook_opencode;
pub(crate) mod agent_hook_payload;
pub(crate) mod agent_hook_pi;
pub(crate) mod agent_mcp;
pub mod agent_report;
pub(crate) mod agent_session;
pub(crate) mod agent_stage;
pub(crate) mod agent_tool_readout;
pub(crate) mod agent_wrap_prompt;
pub(crate) mod ai_agent;
pub(crate) mod api_retry;
pub(crate) mod archived_worktrees;
pub(crate) mod attachments;
#[cfg(feature = "desktop")]
pub(crate) mod audio_enumeration;
pub(crate) mod background_mode;
#[cfg(test)]
mod background_mode_tests;
mod boss_attention;
pub(crate) mod db;
#[cfg(all(debug_assertions, feature = "desktop"))]
pub mod dev_backend;
mod fabbrica_attention;
mod heap_profile;
pub(crate) mod launch_instructions;
pub(crate) mod mail_subscriptions;
pub(crate) mod markdown_review;
pub(crate) mod prompt_receipt;
pub(crate) mod session_resume;
pub(crate) mod session_wake;
pub(crate) mod sqlite_once;
pub(crate) mod suspended_sessions;
pub(crate) mod windows_launch;
pub mod work_items;
pub use tuic_core::app_instance;
mod agent_test;
mod app_event_bus;
pub(crate) mod app_logger;
pub(crate) mod changelog;
mod frame_workload;
mod stall_journal;
pub(crate) use tuic_terminal::chrome;
pub(crate) mod circleci;
pub(crate) mod claude_usage;
pub(crate) use tuic_core::cli;
pub(crate) mod agent_capabilities;
mod ai_chat_selection;
#[expect(
    dead_code,
    reason = "Automation runtime and API consumers follow in plan steps 2–8"
)]
pub(crate) mod automations;
pub(crate) mod cli_usage_rpc;
pub(crate) mod codex_usage;
pub(crate) mod config;
pub(crate) mod conflict_assist;
pub(crate) mod connection_test;
pub(crate) mod content_index;
mod custom_mods;
pub(crate) mod mcp_capabilities;
mod open_markdown_tabs;
pub(crate) mod session_usage;
pub mod settings;
pub mod settings_changes;
pub(crate) use tuic_git::cow;
pub(crate) mod cpu_watchdog;
pub(crate) use tuic_core::credentials;
pub(crate) use tuic_git::diff_options;
#[cfg(feature = "desktop")]
#[expect(
    dead_code,
    reason = "Browser tab API; callers land in steps 3-4 (#3244-6102)"
)]
mod browser;
#[cfg(feature = "desktop")]
mod default_app;
pub(crate) mod design_mode;
pub(crate) mod direct_proxy;
// Tests of the sidecar config override that build.rs also compiles; a build
// script has no test harness.
#[cfg(test)]
#[path = "../build_sidecars.rs"]
mod build_sidecars;
#[cfg(feature = "dictation")]
mod dictation;
pub(crate) mod dir_watcher;
pub(crate) mod ego_cli;
pub(crate) mod event_wire;
#[cfg(feature = "desktop")]
mod finder_service;
pub(crate) mod frontend_liveness;
pub(crate) mod fs;
pub(crate) mod generators;
pub(crate) mod git;
#[cfg(all(feature = "desktop", not(feature = "dictation")))]
#[path = "dictation/ownership.rs"]
mod input_ownership;
pub(crate) mod remote_transfer;
pub(crate) use tuic_git::git_cli;
pub(crate) mod git_graph;
pub(crate) mod idle_close;
pub(crate) use tuic_git::git_locks;
pub(crate) use tuic_git::git_reads;
pub(crate) mod bots;
#[cfg(test)]
mod critic_1420_tests;
pub(crate) mod error_code;
pub(crate) mod github;
pub(crate) mod github_account;
pub(crate) mod github_auth;
#[cfg(test)]
mod github_compat_tests;
#[cfg(feature = "desktop")]
pub(crate) mod github_pr_action_commands;
pub(crate) mod github_pr_actions;
pub(crate) mod github_pr_api;
pub(crate) mod github_review_threads;
pub(crate) mod pr_conversation;
pub(crate) mod pr_open_threads;
pub(crate) mod review_suggestion;
pub(crate) mod timeline;
pub(crate) mod work_item_visits;
pub(crate) use tuic_git::github_debug;
pub(crate) mod github_poller;
#[cfg(feature = "desktop")]
mod global_hotkey;
pub(crate) use tuic_terminal::grid_gate;
pub(crate) mod grid_watch;
pub(crate) mod grok_usage;
#[cfg(feature = "desktop")]
pub(crate) mod hook_binary;
// Resolves the `tuic` sidecar via the desktop-only `tuic_cli` module.
#[cfg(feature = "desktop")]
pub(crate) mod image_cli_shims;
pub(crate) mod image_payload_elision;
pub(crate) mod improvement_scan;
pub(crate) use tuic_core::jsonc_edit;
pub(crate) use tuic_terminal::input_line_buffer;
#[cfg(feature = "desktop")]
pub(crate) mod ego_install;
mod exec_probe;
#[cfg(feature = "desktop")]
mod exit_signals;
pub(crate) mod launch_service;
pub(crate) mod mcp_http;
#[allow(dead_code)] // Incremental build: wired in story 1196+ (OAuth flow/token/registry)
pub(crate) mod mcp_oauth;
pub(crate) mod mcp_proxy;
pub(crate) mod mcp_upstream_config;
#[allow(dead_code)] // Used by OAuth discovery (story 1193-7f78), not yet wired
pub(crate) mod mcp_upstream_credentials;
pub(crate) mod mdkb_client;
#[cfg(feature = "desktop")]
pub(crate) mod mdkb_commands;
pub(crate) mod mdkb_daemon;
pub(crate) mod memory_report;
#[cfg(feature = "desktop")]
mod menu;
#[cfg(feature = "desktop")]
mod native_clipboard;
#[cfg(feature = "desktop")]
mod native_dialog;
#[cfg(feature = "desktop")]
mod native_drag;
#[cfg(feature = "desktop")]
mod native_keys;
#[cfg(feature = "desktop")]
mod native_notification;
#[cfg(feature = "desktop")]
pub(crate) mod notification_sound;
pub(crate) mod osc_interleave;
pub(crate) mod osc_title;
#[cfg(feature = "desktop")]
pub(crate) mod release_install;
pub(crate) mod secrets;
pub(crate) use tuic_terminal::output_parser;
pub(crate) use tuic_terminal::output_watchers;
#[cfg(feature = "desktop")]
mod app_nap;
#[cfg(feature = "desktop")]
mod panel_window;
mod plugin_content;
pub(crate) mod plugin_credentials;
pub(crate) mod plugin_exec;
pub(crate) mod plugin_fs;
pub(crate) mod plugin_github;
pub(crate) mod plugin_http;
pub(crate) mod plugin_pty;
pub(crate) mod plugin_settings;
pub(crate) mod plugins;
pub(crate) mod pr_review;
mod process_tree;
// The elevated-copy staging serves the desktop-only release installer.
#[cfg(feature = "desktop")]
mod press_and_hold;
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
pub(crate) mod private_scratch;
pub(crate) use tuic_core::process_env;
pub(crate) mod progress;
pub(crate) mod prompt;
pub(crate) mod provider_gateway;
pub(crate) mod provider_quota;
mod provider_quota_transport;
pub(crate) mod pty;
pub(crate) mod pty_capture;
pub(crate) mod push;
pub(crate) use tuic_core::redaction;
mod agent_question;
pub(crate) mod chat_view;
mod codex_binding;
pub(crate) mod discussion;
mod monitoring_status;
pub(crate) mod registry;
pub(crate) mod relay_client;
pub(crate) mod relay_tunnel;
pub use relay_tunnel::service::{RelayPairOptions, relay_pair};
#[allow(dead_code)] // Constructors used by remote binary and future tests
pub(crate) mod remote_connection;
pub(crate) mod remote_deploy;
#[cfg_attr(feature = "desktop", allow(dead_code))]
pub(crate) mod remote_lifetime;
pub(crate) mod remote_mirror;
pub(crate) mod remote_runtime;
pub(crate) mod remote_update;
pub(crate) mod repo_template;
pub(crate) mod repo_watcher;
pub(crate) mod script_env;
pub(crate) mod scrollback_store;
#[cfg(feature = "desktop")]
pub(crate) mod selfsigned;
pub(crate) mod session_review;
pub(crate) mod session_review_watcher;
mod shell_integration;
#[cfg(feature = "desktop")]
pub(crate) mod sleep_prevention;
pub(crate) mod smart_prompt;
pub(crate) mod sse;
pub(crate) mod ssh_connection;
pub(crate) mod ssh_provision;
pub(crate) mod state;
pub(crate) mod stories;
pub(crate) mod story_adapter;
pub(crate) mod subagent_map;
pub(crate) mod tailscale;
pub(crate) mod tasks;
#[expect(
    dead_code,
    reason = "Telegram offline ports await native integration after 1419/1420"
)]
pub(crate) mod telegram;
pub(crate) mod transcript_tail;
pub(crate) use tuic_terminal::terminal_grid;
pub(crate) use tuic_terminal::terminal_image_transmission;
#[cfg(test)]
mod build_graph_tests;
#[cfg(test)]
pub(crate) mod replay_oracle;
#[cfg(feature = "desktop")]
mod streamdock;
#[cfg(feature = "desktop")]
pub(crate) mod terminal_grid_commands;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) use tuic_core::text_rank;
mod safe_worktrees;
pub(crate) mod themes;
pub(crate) mod tool_search;
#[cfg(feature = "desktop")]
mod tuic_cli;
#[allow(dead_code)] // Many items used only by the remote binary (not(desktop) build)
pub(crate) mod tunnels;
#[cfg(feature = "desktop")]
mod update_install;
#[cfg(any(feature = "desktop", test))]
pub(crate) mod update_install_core;
#[cfg(feature = "desktop")]
mod updater;
pub(crate) mod webview_recovery;
#[cfg(feature = "desktop")]
pub(crate) mod webview_url;
pub(crate) mod window_geometry;
pub(crate) mod workflows;
pub(crate) mod workitem_links;
pub(crate) mod worktree;
mod worktree_policy;
pub(crate) mod worktree_sync;

use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(feature = "desktop")]
use tauri::{Emitter, Manager, State, WebviewWindow};

// Re-export shared types from state module
pub(crate) use state::MAX_CONCURRENT_SESSIONS;
pub(crate) use state::{AppState, OutputRingBuffer, PtySession};

#[cfg(feature = "desktop")]
/// Open a secondary window for multi-monitor use. The window loads the same
/// frontend with a `?mode=secondary` query param so App.tsx can render a
/// pane-only layout without sidebar or tab bar.
#[tauri::command]
async fn open_secondary_window(app: tauri::AppHandle) -> Result<(), String> {
    // If it already exists, just focus it
    if let Some(existing) = app.get_webview_window("secondary") {
        existing.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }

    let url = tauri::WebviewUrl::App("/?mode=secondary".into());
    let builder = tauri::WebviewWindowBuilder::new(&app, "secondary", url);
    themes::window_background::configure(builder, themes::window_background::current(&app))
        .title("TUICommander — Secondary")
        .inner_size(1200.0, 800.0)
        .min_inner_size(800.0, 600.0)
        .build()
        .map_err(|e| format!("Failed to create secondary window: {e}"))?;

    Ok(())
}

/// Pure core of [`sanitize_window_state`]: patch any per-window entry in a
/// `.window-state.json` document whose persisted width/height has fossilised
/// below the app's minimum (see `sanitize_window_state` for why that happens).
/// Returns whether the document was modified, so the caller can skip the
/// write when nothing changed. Free of any filesystem access so it can be
/// unit-tested directly against constructed JSON.
fn sanitize_window_state_doc(json: &mut serde_json::Value) -> bool {
    let Some(map) = json.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    for (_label, state) in map.iter_mut() {
        let Some(obj) = state.as_object_mut() else {
            continue;
        };
        let w = obj.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
        let h = obj.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
        if w < 800 || h < 600 {
            obj.insert("width".into(), serde_json::json!(1200));
            obj.insert("height".into(), serde_json::json!(800));
            changed = true;
        }
    }
    changed
}

#[cfg(feature = "desktop")]
/// Fix corrupted dimensions in the window-state JSON before the plugin reads it.
/// titleBarStyle Overlay can persist width/height 0; SIZE is excluded from the
/// plugin flags so these zeros stay fossilised forever. We patch them at startup.
fn sanitize_window_state() {
    let Some(cfg_dir) = dirs::config_dir() else {
        return;
    };
    for id in ["com.tuic.preview", "com.tuic.commander"] {
        let path = cfg_dir.join(id).join(".window-state.json");
        let Ok(data) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&data) else {
            continue;
        };
        if sanitize_window_state_doc(&mut json)
            && let Ok(out) = serde_json::to_string_pretty(&json)
        {
            let _ = std::fs::write(&path, out);
        }
    }
}

/// Minimum window dimensions — below this the window is considered corrupted.
const MIN_WINDOW_WIDTH: u32 = 800;
const MIN_WINDOW_HEIGHT: u32 = 600;
/// Fallback size applied when a window's persisted geometry is invalid.
const FALLBACK_WINDOW_WIDTH: u32 = 1200;
const FALLBACK_WINDOW_HEIGHT: u32 = 800;

/// A monitor's `(position, size)` in physical pixels.
type MonitorRect = ((i32, i32), (u32, u32));

/// The corrected size to apply when a window's geometry is invalid or its
/// center falls off every available monitor. `window_geometry_fix` always
/// resets to the fallback size — repositioning back on-screen is handled
/// separately by `window.center()`, since the fallback size alone doesn't
/// imply a sensible position.
struct GeometryFix {
    width: u32,
    height: u32,
}

/// Pure core of [`ensure_window_visible`]: decide whether a window's geometry
/// needs correcting, given its outer size, outer position, and the set of
/// available monitors as `(position, size)` pairs. Returns `None` when the
/// window is already valid and on-screen.
///
/// Free of any Tauri window/monitor types so it can be unit-tested directly
/// with synthetic geometry — including the corrupted-dimension case that
/// motivated the `i32::try_from`/saturating-arithmetic guard below.
fn window_geometry_fix(
    size: (u32, u32),
    pos: (i32, i32),
    monitors: &[MonitorRect],
) -> Option<GeometryFix> {
    let (width, height) = size;
    let (x, y) = pos;

    let size_invalid = width < MIN_WINDOW_WIDTH || height < MIN_WINDOW_HEIGHT;

    // A window larger than the combined bounding box of every available
    // monitor cannot be a legitimate size — it's corrupted geometry (e.g. a
    // runaway `corrected_size` correction from a stale pre-resize read). Its
    // center can still land on-screen despite this, so this must be checked
    // independently of `on_screen` below rather than folded into it.
    let size_oversized = if monitors.is_empty() {
        false
    } else {
        let min_x = monitors.iter().map(|(mp, _)| mp.0).min().unwrap_or(0);
        let min_y = monitors.iter().map(|(mp, _)| mp.1).min().unwrap_or(0);
        let max_x = monitors
            .iter()
            .map(|(mp, ms)| mp.0.saturating_add(ms.0 as i32))
            .max()
            .unwrap_or(0);
        let max_y = monitors
            .iter()
            .map(|(mp, ms)| mp.1.saturating_add(ms.1 as i32))
            .max()
            .unwrap_or(0);
        let bounding_width = max_x.saturating_sub(min_x).max(0) as u32;
        let bounding_height = max_y.saturating_sub(min_y).max(0) as u32;
        width > bounding_width || height > bounding_height
    };

    // Check whether the window center is on any available monitor.
    // Use saturating conversion to avoid arithmetic overflow on corrupted dimensions.
    let half_w = i32::try_from(width / 2).unwrap_or(i32::MAX);
    let half_h = i32::try_from(height / 2).unwrap_or(i32::MAX);
    let center_x = x.saturating_add(half_w);
    let center_y = y.saturating_add(half_h);
    let on_screen = monitors.iter().any(|(mp, ms)| {
        center_x >= mp.0
            && center_x < mp.0.saturating_add(ms.0 as i32)
            && center_y >= mp.1
            && center_y < mp.1.saturating_add(ms.1 as i32)
    });

    if size_invalid || size_oversized || !on_screen {
        Some(GeometryFix {
            width: FALLBACK_WINDOW_WIDTH,
            height: FALLBACK_WINDOW_HEIGHT,
        })
    } else {
        None
    }
}

#[cfg(feature = "desktop")]
/// Ensure the window has valid dimensions and is positioned on a visible monitor.
/// The window-state plugin can persist invalid state (e.g. width/height 0, or
/// positions off-screen) which causes downstream failures like PTY garbage output.
fn ensure_window_visible(window: &WebviewWindow) {
    use tauri::PhysicalPosition;

    let size = window.outer_size().unwrap_or_default();
    let pos = window.outer_position().unwrap_or_default();
    let monitors: Vec<MonitorRect> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let mp = m.position();
            let ms = m.size();
            ((mp.x, mp.y), (ms.width, ms.height))
        })
        .collect();

    if let Some(fix) = window_geometry_fix((size.width, size.height), (pos.x, pos.y), &monitors) {
        tracing::warn!(
            width = size.width,
            height = size.height,
            x = pos.x,
            y = pos.y,
            "Invalid window state — resetting to defaults"
        );
        if let Err(e) = window.set_size(tauri::PhysicalSize::new(fix.width, fix.height)) {
            tracing::warn!("Failed to reset window size: {e}");
        }
        if let Err(e) = window.set_position(PhysicalPosition::new(100i32, 100i32)) {
            tracing::warn!("Failed to reset window position: {e}");
        }
        if let Err(e) = window.center() {
            tracing::warn!("Failed to center window: {e}");
        }
    }
}

/// One Newton-style correction step for a `set_size` round-trip that doesn't
/// land where requested.
///
/// `tauri_runtime::set_size` sets the window's INNER size, but we save and
/// restore `outer_size()` (frame included) — see the module doc on
/// `window_geometry.rs` for why. If asking for `requested` produces
/// `observed`, the frame contributed a constant offset of
/// `observed - requested`; asking for `requested - offset` should land
/// exactly on `requested` next time. Clamped to be non-zero so a corrected
/// dimension is never degenerate.
fn corrected_size(requested: u32, observed: u32) -> u32 {
    let offset = i64::from(observed) - i64::from(requested);
    let corrected = i64::from(requested) - offset;
    corrected.clamp(1, i64::from(u32::MAX)) as u32
}

/// Real OS window-chrome (title bar/border) offsets between inner and outer
/// size are always small: ~0 under `titleBarStyle: Overlay`'s full-size
/// content view (macOS), and a native decorated title bar plus borders
/// (Windows/Linux — `Overlay`/`hiddenTitle` are macOS-only builder options,
/// see the `#[cfg(target_os = "macos")]` split around window creation) elsewhere
/// — generous headroom is kept here for that case at high DPI scale factors,
/// well short of the multi-hundred-to-thousand-pixel deltas a stale read
/// actually produces (see the test below reproducing the field bug's ~1000px
/// gap). A post-`set_size` read that disagrees with what was requested by
/// more than this is not a legitimate frame offset; it means the read raced
/// an async compositor and caught the window's stale pre-resize geometry
/// (see `wait_for_geometry_to_settle`'s doc comment). Trusting a stale
/// reading here would feed a wrong "correction" back through `record_size`
/// into persisted geometry, and because each restart's correction is
/// computed relative to the previous (already wrong) saved value, the error
/// compounds geometrically across restarts instead of converging — this is
/// how a window ends up saved far wider than any monitor. Skip the
/// correction outright rather than act on an implausible reading.
const MAX_TRUSTED_FRAME_OFFSET: u32 = 256;

/// Whether an `observed` outer size is close enough to `requested` to trust
/// the gap as a real OS frame offset worth correcting for. See
/// `MAX_TRUSTED_FRAME_OFFSET`.
fn is_frame_offset_plausible(requested: (u32, u32), observed: (u32, u32)) -> bool {
    observed.0.abs_diff(requested.0) <= MAX_TRUSTED_FRAME_OFFSET
        && observed.1.abs_diff(requested.1) <= MAX_TRUSTED_FRAME_OFFSET
}

#[cfg(feature = "desktop")]
/// One `(outer_size, outer_position)` sample, as read from a live window or
/// supplied synthetically in tests.
type GeometryReading = (
    Option<tauri::PhysicalSize<u32>>,
    Option<tauri::PhysicalPosition<i32>>,
);

#[cfg(feature = "desktop")]
/// Pure core of [`wait_for_geometry_to_settle`]: starting from `initial` (the
/// reading taken the instant the wait begins, before any sleep), pull
/// readings from `next_reading` — one per iteration, up to `max_iters` — and
/// stop as soon as two consecutive readings agree.
///
/// Generic over `next_reading` (rather than taking a `&WebviewWindow`
/// directly) specifically so this loop — not just a paraphrase of it — can be
/// driven with a scripted sequence of synthetic readings in tests, to
/// reproduce the exact race described on `wait_for_geometry_to_settle`: two
/// consecutive readings agreeing is treated as proof the change is complete
/// and stable, but an async compositor that hasn't started applying the
/// change yet produces the exact same signal (both readings are the stale
/// pre-change value) — this loop cannot tell the two cases apart.
fn settle_loop(
    initial: GeometryReading,
    max_iters: u32,
    mut next_reading: impl FnMut() -> GeometryReading,
) {
    let mut last = initial;
    for _ in 0..max_iters {
        let current = next_reading();
        if current == last {
            return;
        }
        last = current;
    }
}

#[cfg(feature = "desktop")]
/// Poll `window`'s outer geometry until two consecutive reads agree, or a
/// small iteration budget is exhausted.
///
/// macOS, X11 and Windows apply `set_position`/`set_size` synchronously, so
/// this returns after its first (single, ~10ms) sleep there. Some compositors
/// (Wayland in particular) negotiate resize/move asynchronously, so a read
/// immediately after issuing one can still reflect the pre-change geometry —
/// which would make both the inner/outer drift correction in
/// `apply_window_geometry` and the immediately-following
/// `ensure_window_visible` act on stale data. This is a best-effort mitigation
/// bounded to ~50ms worst case, not a guarantee: a compositor slower than that
/// still races it — see `settle_loop`'s doc comment and its `settle_loop_*`
/// tests below for exactly how that plays out.
fn wait_for_geometry_to_settle(window: &WebviewWindow) {
    const MAX_ITERS: u32 = 5;
    const DELAY: std::time::Duration = std::time::Duration::from_millis(10);
    let initial = (window.outer_size().ok(), window.outer_position().ok());
    settle_loop(initial, MAX_ITERS, || {
        std::thread::sleep(DELAY);
        (window.outer_size().ok(), window.outer_position().ok())
    });
}

#[cfg(feature = "desktop")]
/// Apply this session's saved geometry to `window`, self-correcting the
/// `set_size` inner/outer drift with one measure-and-correct step. Falls back
/// to whatever `window.set_size`/`set_position` land on if the correction
/// itself doesn't fully converge — `ensure_window_visible`, called right
/// after this in `RunEvent::Ready`, is the safety net for anything still
/// invalid or off-screen.
fn apply_window_geometry(window: &WebviewWindow, saved: window_geometry::WindowGeometry) {
    use tauri::{PhysicalPosition, PhysicalSize};

    if let Err(e) = window.set_position(PhysicalPosition::new(saved.x, saved.y)) {
        tracing::warn!("Failed to restore window position: {e}");
    }
    if let Err(e) = window.set_size(PhysicalSize::new(saved.width, saved.height)) {
        tracing::warn!("Failed to restore window size: {e}");
    }
    wait_for_geometry_to_settle(window);

    if let Ok(observed) = window.outer_size()
        && (observed.width != saved.width || observed.height != saved.height)
    {
        if !is_frame_offset_plausible(
            (saved.width, saved.height),
            (observed.width, observed.height),
        ) {
            tracing::warn!(
                requested_width = saved.width,
                requested_height = saved.height,
                observed_width = observed.width,
                observed_height = observed.height,
                "Skipping window size correction — observed size implausibly far from requested, \
                 likely a stale pre-resize read rather than a real frame offset"
            );
        } else {
            let corrected = PhysicalSize::new(
                corrected_size(saved.width, observed.width),
                corrected_size(saved.height, observed.height),
            );
            if let Err(e) = window.set_size(corrected) {
                tracing::warn!("Failed to apply corrected window size: {e}");
            }
            wait_for_geometry_to_settle(window);
        }
    }

    if saved.maximized {
        let _ = window.maximize();
    }
    if saved.fullscreen {
        let _ = window.set_fullscreen(true);
    }
}

#[cfg(feature = "desktop")]
/// Load configuration from cached AppState
#[tauri::command]
async fn load_config(app: tauri::AppHandle) -> config::AppConfig {
    let state = app.state::<Arc<AppState>>();
    state.config.read().clone()
}

#[cfg(feature = "desktop")]
mod boot_commands {
    use super::config;

    async fn load_boot_file<T, F>(name: &'static str, loader: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        tokio::task::spawn_blocking(loader)
            .await
            .map_err(|error| format!("{name} hydration task failed: {error}"))
    }

    #[tauri::command(rename = "load_repositories")]
    pub(super) async fn load_repositories_async() -> Result<serde_json::Value, String> {
        load_boot_file("repositories", config::load_repositories).await
    }

    #[tauri::command(rename = "load_ui_prefs")]
    pub(super) async fn load_ui_prefs_async() -> Result<config::UIPrefsConfig, String> {
        load_boot_file("UI preferences", config::load_ui_prefs).await
    }

    #[tauri::command(rename = "load_notification_config")]
    pub(super) async fn load_notification_config_async()
    -> Result<config::NotificationConfig, String> {
        load_boot_file("notification config", config::load_notification_config).await
    }

    #[tauri::command(rename = "load_repo_settings")]
    pub(super) async fn load_repo_settings_async() -> Result<config::RepoSettingsMap, String> {
        load_boot_file("repository settings", config::load_repo_settings).await
    }

    #[tauri::command(rename = "load_repo_defaults")]
    pub(super) async fn load_repo_defaults_async() -> Result<config::RepoDefaultsConfig, String> {
        load_boot_file("repository defaults", config::load_repo_defaults).await
    }

    #[tauri::command(rename = "load_prompt_library")]
    pub(super) async fn load_prompt_library_async() -> Result<config::PromptLibraryConfig, String> {
        load_boot_file("prompt library", config::load_prompt_library).await
    }

    #[tauri::command(rename = "load_notes")]
    pub(super) async fn load_notes_async() -> Result<serde_json::Value, String> {
        load_boot_file("notes", config::load_notes).await?
    }

    #[tauri::command(rename = "load_activity")]
    pub(super) async fn load_activity_async() -> Result<serde_json::Value, String> {
        load_boot_file("activity", config::load_activity).await
    }

    #[tauri::command(rename = "load_keybindings")]
    pub(super) async fn load_keybindings_async() -> Result<serde_json::Value, String> {
        load_boot_file("keybindings", config::load_keybindings).await
    }

    #[tauri::command(rename = "load_agents_config")]
    pub(super) async fn load_agents_config_async() -> Result<config::AgentsConfig, String> {
        load_boot_file("agent config", config::load_agents_config).await
    }
}

#[cfg(feature = "desktop")]
/// Save configuration to disk, update the AppState cache, and live-restart the HTTP server
/// if MCP / Remote Access settings changed (no app restart required).
#[tauri::command]
fn save_config(
    state: State<'_, Arc<AppState>>,
    base: config::AppConfig,
    config: config::AppConfig,
) -> Result<(), String> {
    // Serialized read-merge-persist: see config::commit_config_change. Two overlapping
    // saves used to read the same snapshot and the loser's fields were silently dropped.
    let effects = config::commit_config_save(state.inner(), base, config)?;

    if effects.tools_changed {
        let _ = state.mcp.tools_changed.send(());
    }

    if effects.server_changed {
        restart_server(state.inner(), "remote-access configuration changed");
    }

    if effects.streamdock_changed {
        let streamdock_state = state.inner().clone();
        tauri::async_runtime::spawn(async move {
            streamdock_state
                .streamdock
                .apply_config(&streamdock_state)
                .await;
        });
    }

    Ok(())
}

/// Hash a plaintext password with bcrypt for remote access config
#[cfg_attr(feature = "desktop", tauri::command)]
async fn hash_password(password: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        bcrypt::hash(&password, 12).map_err(|e| format!("Failed to hash password: {e}"))
    })
    .await
    .map_err(|e| format!("spawn_blocking join error: {e}"))?
}

/// Clear all git/GitHub operation caches
#[cfg(feature = "desktop")]
#[tauri::command]
fn clear_caches(state: State<'_, Arc<AppState>>) {
    state.clear_caches();
}

/// Clear git/GitHub caches for a specific repo path
#[cfg(feature = "desktop")]
#[tauri::command]
fn clear_repo_caches(state: State<'_, Arc<AppState>>, path: String) {
    state.invalidate_repo_caches(&path);
}

#[cfg(feature = "desktop")]
#[tauri::command]
fn report_progress_event(
    state: State<'_, Arc<AppState>>,
    project: String,
    report: crate::progress::ProgressReportInput,
) -> Result<crate::progress::ProgressReceipt, String> {
    // A local caller is not an agent: it has no name to attribute and no
    // per-agent override to apply.
    crate::mcp_http::mcp_transport::report_progress(
        state.inner(),
        Some(&project),
        report,
        None,
        None,
        None,
        None,
    )
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn progress_reply(
    state: State<'_, Arc<AppState>>,
    project: String,
    input: progress::ProgressReplyInput,
) -> Result<progress::ProgressReplyReceipt, String> {
    progress::progress_reply(state.inner().clone(), project, input).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
fn progress_list(
    project: String,
    input: progress::ProgressListInput,
) -> Result<progress::ProgressList, String> {
    progress::progress_list(&project, input)
}
#[cfg(feature = "desktop")]
#[tauri::command]
fn progress_recent(
    input: progress::ProgressRecentInput,
) -> Result<Vec<progress::ProgressRecentEntry>, String> {
    progress::progress_recent(input)
}
#[cfg(feature = "desktop")]
#[tauri::command]
fn progress_projects() -> Result<Vec<String>, String> {
    progress::progress_projects()
}
#[cfg(feature = "desktop")]
#[tauri::command]
fn progress_delete(
    project: String,
    input: progress::ProgressDeleteInput,
) -> Result<progress::ProgressDeleteReceipt, String> {
    progress::progress_delete(&project, input)
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn progress_flow(
    state: State<'_, Arc<AppState>>,
    project: String,
    input: progress::ProgressFlowInput,
) -> Result<progress::ProgressFlow, String> {
    progress::progress_flow_blocking(state.inner().clone(), project, input).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn discussion_ask(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    question: String,
) -> Result<progress::ProgressEntry, String> {
    discussion::service::ask(state.inner().clone(), session_id, question).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn discussion_follow_up(
    state: State<'_, Arc<AppState>>,
    entry_id: i64,
    question: String,
) -> Result<progress::ProgressEntry, String> {
    discussion::service::follow_up(state.inner().clone(), entry_id, question).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn discussion_get(entry_id: i64) -> Result<discussion::store::ThreadDetail, String> {
    discussion::service::get(entry_id).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn discussion_cancel(entry_id: i64) -> Result<(), String> {
    discussion::service::cancel(entry_id).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn chat_view_snapshot(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    epoch: Option<u64>,
    from_seq: Option<u64>,
    pending_texts: Option<Vec<String>>,
) -> Result<chat_view::ChatViewSnapshot, String> {
    chat_view::chat_view_snapshot_blocking(
        state.inner().clone(),
        session_id,
        epoch,
        from_seq.unwrap_or(0),
        pending_texts.unwrap_or_default(),
    )
    .await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn chat_view_full_text(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    message_id: String,
) -> Result<chat_view::ChatFullText, String> {
    chat_view::chat_view_full_text_blocking(state.inner().clone(), session_id, message_id).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
async fn progress_flow_detail(
    state: State<'_, Arc<AppState>>,
    input: progress::ProgressFlowDetailInput,
) -> Result<progress::ProgressFlowDetail, String> {
    progress::progress_flow_detail_blocking(state.inner().clone(), input).await
}
#[cfg(feature = "desktop")]
#[tauri::command]
fn progress_mark_viewed(
    project: String,
    pty_id: Option<String>,
) -> Result<progress::ProgressViewedReceipt, String> {
    progress::progress_mark_viewed(&project, pty_id.as_deref())
}

#[cfg(feature = "desktop")]
#[tauri::command]
fn save_notes(
    state: State<'_, Arc<AppState>>,
    base: serde_json::Value,
    config: serde_json::Value,
) -> Result<(), String> {
    config::save_notes(base, config)?;
    state.notify_ideas_changed();
    Ok(())
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn boss_attention(
    state: State<'_, Arc<AppState>>,
) -> Result<boss_attention::BossAttention, String> {
    let state = state.inner().clone();
    boss_attention::load(state, false).await
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn answer_outside_request(
    state: State<'_, Arc<AppState>>,
    request_id: String,
    decision: String,
) -> Result<(), String> {
    fabbrica_attention::answer_outside_request(&state, &request_id, &decision).await
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn story_capabilities(project: Option<String>) -> Result<stories::StoryCapabilities, String> {
    let Some(project) = project else {
        return Ok(stories::NATIVE_CAPABILITIES);
    };
    // Reading an external backend's capabilities can start its adapter process.
    tokio::task::spawn_blocking(move || stories::story_capabilities_for(&project))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn story_action_command(
    state: State<'_, Arc<AppState>>,
    project: String,
    action: stories::StoryAction,
    session_id: Option<String>,
) -> Result<stories::StoryReply, error_code::RpcError> {
    story_action_command_for_state(state.inner().clone(), project, action, session_id)
        .await
        .map_err(Into::into)
}

#[cfg(feature = "desktop")]
async fn story_action_command_for_state(
    state: Arc<AppState>,
    project: String,
    action: stories::StoryAction,
    session_id: Option<String>,
) -> Result<stories::StoryReply, String> {
    tokio::task::spawn_blocking(move || {
        stories::story_action_for_session(&state, &project, action, session_id.as_deref())
    })
    .await
    .map_err(|error| format!("story task failed: {error}"))?
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn story_generate_draft(
    state: State<'_, Arc<AppState>>,
    project: String,
    request: String,
    request_id: String,
) -> Result<stories::draft::StoryDraft, acp::AcpClientError> {
    stories::draft::generate(state.inner(), project, request, request_id).await
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn automation_action(
    state: State<'_, Arc<AppState>>,
    input: serde_json::Value,
) -> Result<serde_json::Value, String> {
    automations::api::execute(input, state.inner().clone()).await
}

#[cfg(feature = "desktop")]
#[tauri::command]
async fn workflow_neutral_action(
    state: State<'_, Arc<AppState>>,
    project: String,
    action: workflows::neutral_api::model::NeutralAction,
) -> Result<workflows::neutral_api::model::NeutralReply, error_code::RpcError> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        workflows::neutral_api::neutral_action(
            &state,
            &project,
            action,
            Some(workflows::NativeCaller::Owner),
        )
    })
    .await
    .map_err(|error| format!("neutral workflow task failed: {error}"))?
    .map_err(error_code::RpcError::from_refusal)
}

/// Receive a screenshot response from the frontend (captured iframe content).
/// Pairs with the `screenshot-request` Tauri event emitted by `ui(action=screenshot)`.
#[cfg(feature = "desktop")]
#[tauri::command]
fn screenshot_response(state: State<'_, Arc<AppState>>, request_id: String, data: Option<String>) {
    if let Some((_, sender)) = state.screenshot_responses.remove(&request_id) {
        let _ = sender.send(data);
    }
}

/// Answer a pending MCP confirmation. Pairs with `ui(action=confirm)`.
///
/// Every client is shown the same request, so this is a race by design and the
/// first answer wins: a request already resolved (or expired) is a no-op rather
/// than an error, because the loser of that race did nothing wrong.
#[cfg(feature = "desktop")]
#[tauri::command]
fn mcp_confirm_response(state: State<'_, Arc<AppState>>, request_id: String, confirmed: bool) {
    crate::mcp_http::resolve_mcp_confirm(&state, &request_id, confirmed);
}

/// Answer a pending "wrap my shell function?" prompt. `decision` is
/// `Some(true)`/`Some(false)` for an explicit answer, or `None` for a
/// dismiss (Escape/overlay-click/close) — see `agent_wrap_prompt::resolve`'s
/// doc comment for why this is a separate mechanism from `mcp_confirm_response`
/// rather than reusing its bool-only shape.
///
/// Deliberately not gated behind `require_local_or_auth` on the HTTP side
/// (`mcp_http::mod::agent_wrap_prompt_response_http`) — same accepted
/// precedent as `mcp_confirm_response`/`resolve_mcp_confirm`: the
/// server-generated `request_id` UUID is the effective credential, and
/// `resolve` only acts when it exactly matches the one pending entry for
/// that `agent_type`. Reviewed and confirmed 2026-09-25 (code review +
/// security review) — not a gap, don't re-flag without a concrete new
/// exploitation path (see `AGENTS.md`'s "Accepted Security Decisions").
#[cfg(feature = "desktop")]
#[tauri::command]
fn agent_wrap_prompt_response(
    state: State<'_, Arc<AppState>>,
    request_id: String,
    agent_type: String,
    decision: Option<bool>,
) -> Result<(), String> {
    crate::agent_wrap_prompt::resolve(&state, &request_id, &agent_type, decision)
}

/// One IPv4 address found on a network interface.
#[derive(serde::Serialize)]
struct LocalIpEntry {
    ip: String,
    label: String,
}

/// Return all non-loopback IP addresses on this machine, with human-readable labels.
///
/// Uses getifaddrs on Unix (macOS/Linux) to enumerate every interface.
/// On Windows, falls back to the UDP-route trick (returns one address only).
/// When `ipv6_enabled` is true in config, also includes non-loopback, non-link-local IPv6 addresses.
///
/// Labels are classified as:
///   "Tailscale" — 100.64.0.0/10 (CGNAT range Tailscale uses)
///   "Wi-Fi / LAN" — 192.168.x.x or 10.x.x.x with a broadcast address
///   "VPN" — 10.x.x.x point-to-point (no broadcast, /32)
///   "Network" — anything else non-loopback
/// Implementation shared between Tauri command and HTTP handler.
pub(crate) fn get_local_ips_impl(state: &AppState) -> Vec<LocalIpEntry> {
    let ipv6_enabled = state.config.read().services.server.ipv6_enabled;
    order_remote_access_ips(state, get_local_ips_with_config(ipv6_enabled))
}

/// Pairing and phone entry use the first candidate. Keep all addresses available
/// for an explicit user selection, preserving interface order within each rank.
fn order_remote_access_ips(state: &AppState, mut ips: Vec<LocalIpEntry>) -> Vec<LocalIpEntry> {
    let tailscale_https = matches!(
        &*state.tailscale_state.read(),
        tailscale::TailscaleState::Running {
            https_enabled: true,
            ..
        }
    ) && state.tls_listener.read().strong_count() > 0;
    ips.sort_by_key(|entry| {
        let tailscale = crate::mcp_http::auth::is_tailscale_ip(&entry.ip);
        if tailscale && tailscale_https {
            0
        } else if entry.label.contains("Wi-Fi") || entry.label.contains("LAN") {
            1
        } else if tailscale {
            2
        } else {
            3
        }
    });
    ips
}

#[cfg(feature = "desktop")]
#[tauri::command]
fn get_local_ips(state: State<'_, Arc<AppState>>) -> Vec<LocalIpEntry> {
    get_local_ips_impl(&state)
}

fn get_local_ips_with_config(ipv6_enabled: bool) -> Vec<LocalIpEntry> {
    #[cfg_attr(not(feature = "desktop"), allow(unused_mut))]
    let mut result = get_local_ip_entries(ipv6_enabled);
    // `selfsigned` (and so the mDNS name) is desktop-only: the headless
    // daemon serves no self-signed cert whose SAN would cover `.local`.
    #[cfg(feature = "desktop")]
    append_mdns_entry(&mut result, selfsigned::local_mdns_hostname());
    result
}

/// The IP-only entries, without the mDNS entry `get_local_ips_with_config`
/// adds on top. Split out so `current_lan_ips` (TLS SAN coverage, which only
/// cares about parseable IPs) doesn't pay for a `scutil` shell-out whose
/// result it would immediately discard via `entry.ip.parse().ok()`.
fn get_local_ip_entries(ipv6_enabled: bool) -> Vec<LocalIpEntry> {
    #[cfg(unix)]
    {
        enumerate_unix_ips(ipv6_enabled)
    }
    #[cfg(windows)]
    {
        let mut result = Vec::new();
        use std::net::UdpSocket;
        // IPv4 route trick
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
            && sock.connect("8.8.8.8:80").is_ok()
            && let Ok(addr) = sock.local_addr()
        {
            let ip = addr.ip().to_string();
            if !ip.starts_with("127.") {
                result.push(LocalIpEntry {
                    ip,
                    label: "Network".to_string(),
                });
            }
        }
        // IPv6 route trick
        if ipv6_enabled
            && let Ok(sock) = UdpSocket::bind("[::]:0")
            && sock.connect("[2001:4860:4860::8888]:80").is_ok()
            && let Ok(addr) = sock.local_addr()
        {
            let ip_str = addr.ip().to_string();
            if !ip_str.starts_with("::1") {
                let label = classify_ipv6_addr(&addr.ip());
                result.push(LocalIpEntry { ip: ip_str, label });
            }
        }
        result
    }
}

/// "Free tier" mDNS: macOS's built-in mDNSResponder already answers this name
/// for anything listening on the machine (see selfsigned.rs), so it's
/// surfaced here as an extra, non-preferred entry — appended last so it never
/// displaces the existing Tailscale/Wi-Fi/LAN auto-select preference in
/// RemoteQrDialog/ServicesTab. Split out from `get_local_ips_with_config` so
/// it's testable without depending on real network interfaces/`scutil`.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
fn append_mdns_entry(result: &mut Vec<LocalIpEntry>, hostname: Option<String>) {
    if let Some(hostname) = hostname {
        result.push(LocalIpEntry {
            ip: hostname,
            label: "mDNS".to_string(),
        });
    }
}

#[cfg(unix)]
fn enumerate_unix_ips(ipv6_enabled: bool) -> Vec<LocalIpEntry> {
    use std::ffi::CStr;
    use std::net::{Ipv4Addr, Ipv6Addr};

    let mut result = Vec::new();
    // SAFETY: `getifaddrs` writes a valid linked list to `ifap` on success (return 0).
    // Each node's `ifa_addr` is checked for null before dereferencing. Pointer casts
    // to `sockaddr_in`/`sockaddr_in6` are valid only after verifying `sa_family`.
    // `freeifaddrs` is called unconditionally after traversal to free the list.
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 {
            return result;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            if !ifa.ifa_addr.is_null() {
                let family = (*ifa.ifa_addr).sa_family as i32;
                let iface_name = || -> String {
                    if ifa.ifa_name.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned()
                    }
                };

                if family == libc::AF_INET {
                    let sa = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let raw = u32::from_be(sa.sin_addr.s_addr);
                    let ip = Ipv4Addr::from(raw);
                    if !ip.is_loopback() && !ip.is_link_local() {
                        let iface = iface_name();
                        let has_broadcast = (ifa.ifa_flags & libc::IFF_BROADCAST as u32) != 0;
                        let label = classify_ip(ip, &iface, has_broadcast);
                        result.push(LocalIpEntry {
                            ip: ip.to_string(),
                            label,
                        });
                    }
                } else if ipv6_enabled && family == libc::AF_INET6 {
                    let sa6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                    let ip = Ipv6Addr::from(sa6.sin6_addr.s6_addr);
                    // Skip loopback (::1) and link-local (fe80::/10, requires scope ID)
                    if !ip.is_loopback() && (ip.segments()[0] & 0xffc0) != 0xfe80 {
                        let iface = iface_name();
                        let label = classify_ipv6(ip, &iface);
                        result.push(LocalIpEntry {
                            ip: ip.to_string(),
                            label,
                        });
                    }
                }
            }
            cur = (*cur).ifa_next;
        }
        libc::freeifaddrs(ifap);
    }
    result
}

/// Classify a non-loopback IPv4 address into a human-readable label.
#[cfg(unix)]
fn classify_ip(ip: std::net::Ipv4Addr, iface: &str, has_broadcast: bool) -> String {
    let o = ip.octets();
    // Tailscale: 100.64.0.0 – 100.127.255.255 (CGNAT / RFC 6598)
    if o[0] == 100 && o[1] >= 64 && o[1] <= 127 {
        return format!("Tailscale ({})", iface);
    }
    // 192.168.x.x — always LAN
    if o[0] == 192 && o[1] == 168 {
        return format!("Wi-Fi / LAN ({})", iface);
    }
    // 10.x.x.x — LAN if it has a broadcast address (not point-to-point), else VPN
    if o[0] == 10 {
        if has_broadcast {
            return format!("LAN ({})", iface);
        } else {
            return format!("VPN ({})", iface);
        }
    }
    // 172.16–31.x.x — private LAN
    if o[0] == 172 && o[1] >= 16 && o[1] <= 31 {
        return format!("LAN ({})", iface);
    }
    format!("Network ({})", iface)
}

/// Classify a non-loopback, non-link-local IPv6 address into a human-readable label.
fn classify_ipv6(ip: std::net::Ipv6Addr, iface: &str) -> String {
    let seg = ip.segments();
    // Tailscale IPv6: fd7a:115c:a1e0::/48
    if seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0 {
        return format!("Tailscale ({})", iface);
    }
    // ULA fc00::/7 — private LAN
    if (seg[0] & 0xfe00) == 0xfc00 {
        return format!("LAN ({})", iface);
    }
    // Global unicast
    format!("Network ({})", iface)
}

/// Classify an IPv6 address without interface name (used by Windows UDP trick).
#[cfg(windows)]
fn classify_ipv6_addr(ip: &std::net::IpAddr) -> String {
    match ip {
        std::net::IpAddr::V6(v6) => classify_ipv6(*v6, ""),
        _ => "Network".to_string(),
    }
}

/// Pick the first address from the backend-ranked remote access candidates.
pub(crate) fn pick_preferred_ip(ips: Vec<LocalIpEntry>) -> Option<String> {
    ips.into_iter().next().map(|e| e.ip)
}

/// Legacy single-IP command kept for backwards compatibility.
/// Returns the LAN/Tailscale IP preferred for remote access, or the default-route IP.
#[cfg(feature = "desktop")]
#[tauri::command]
fn get_local_ip(state: State<'_, Arc<AppState>>) -> Option<String> {
    pick_preferred_ip(get_local_ips(state))
}

/// A markdown file with its git status
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct MarkdownFileEntry {
    pub path: String,
    /// Git status: "modified", "staged", "untracked", or "" (clean).
    pub git_status: String,
    /// Whether the file is listed in .gitignore.
    pub is_ignored: bool,
    /// Last modification time as Unix epoch seconds (0 if unavailable).
    pub modified_at: u64,
}

/// List all markdown files in a repository recursively, with git status (shared logic)
pub(crate) fn list_markdown_files_impl(path: String) -> Result<Vec<MarkdownFileEntry>, String> {
    let repo_path = PathBuf::from(&path);

    if !repo_path.exists() {
        return Err(format!("Path does not exist: {path}"));
    }

    // Walk the filesystem to find all .md files (fast, skips heavy dirs).
    // We avoid `git ls-files --others` which is extremely slow on large repos.
    fn walk_dir(dir: &Path, base: &Path, md_paths: &mut Vec<(String, u64)>) {
        if dir.is_dir() {
            // One unreadable directory must not blank the whole panel: log and move on.
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) => {
                    tracing::warn!(source = "markdown", dir = %dir.display(), "Skipping unreadable directory: {e}");
                    return;
                }
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();

                // Skip hidden directories and common ignore patterns
                if let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && (name.starts_with('.') || name == "node_modules" || name == "target")
                {
                    continue;
                }

                // `file_type` does not follow symlinks: a link to an ancestor must not loop.
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    walk_dir(&path, base, md_paths);
                } else if path.extension().and_then(|s| s.to_str()) == Some("md")
                    && let Ok(relative) = path.strip_prefix(base)
                {
                    let mtime = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    md_paths.push((relative.to_string_lossy().replace('\\', "/"), mtime));
                }
            }
        }
    }

    let mut md_paths = Vec::new();
    walk_dir(&repo_path, &repo_path, &mut md_paths);

    // Get git statuses for .md files only (reuses the same logic as FileBrowser)
    // Passing "" scans whole repo but parse_git_status is fast (single git status call)
    let git_statuses = fs::parse_git_status(&path, "");

    // Detect gitignored paths
    let just_paths: Vec<String> = md_paths.iter().map(|(p, _)| p.clone()).collect();
    let ignored_set = fs::get_ignored_paths(&path, &just_paths);

    // Build entries with status
    let mut entries: Vec<MarkdownFileEntry> = md_paths
        .into_iter()
        .map(|(p, mtime)| {
            let git_status = git_statuses.get(&p).cloned().unwrap_or_default();
            let is_ignored = ignored_set.contains(&p);
            MarkdownFileEntry {
                path: p,
                git_status,
                is_ignored,
                modified_at: mtime,
            }
        })
        .collect();

    // Sort files alphabetically
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

#[cfg_attr(feature = "desktop", tauri::command)]
fn list_markdown_files(path: String) -> Result<Vec<MarkdownFileEntry>, String> {
    list_markdown_files_impl(path)
}

/// Max file size for the generic readers used by the markdown/html-preview/plugin
/// panels. Those panels render the whole payload eagerly (markdown → HTML, etc.),
/// so a large file would freeze them — guarded at the source via `metadata().len()`
/// before reading. (AI-agent reads have their own limit in ai_agent/tools.rs.)
pub(crate) const MAX_EDITOR_FILE_SIZE: u64 = 10 * 1024 * 1024;

/// Larger cap for the CodeMirror code editor specifically (`read_editor_file*`).
/// The editor keeps the doc in a CM6 rope and renders only the viewport, so it
/// tolerates far larger files than the eager panels above.
///
/// Hard ceiling for the editor: files above this are refused before reading so a
/// huge payload can't freeze the webview crossing IPC as one string. The 100 MB
/// Tier-1 measurement (`plans/large-file-editor.md` T1.4) showed sub-100 ms JS cost
/// with heap ~1.2× the file; 250 MB trades some headroom for opening bigger files,
/// with the frontend showing a non-blocking "may be slow" warning past 100 MB.
pub(crate) const MAX_EDITOR_LARGE_FILE_SIZE: u64 = 250 * 1024 * 1024;

/// Read a UTF-8 text file, refusing files over `limit` before reading so a huge
/// file can't freeze the webview. The "too large" message is matched by the editor
/// frontend (regex /too large/i) to show a friendly blocking notice, so keep that
/// phrase stable.
fn read_text_file_guarded_with_limit(path: &std::path::Path, limit: u64) -> Result<String, String> {
    if let Ok(meta) = std::fs::metadata(path)
        && meta.len() > limit
    {
        return Err(editor_too_large_error(meta.len(), limit));
    }
    std::fs::read_to_string(path).map_err(|e| format!("Failed to read file: {e}"))
}

/// The editor's size refusal, shared by whole reads and editor pages. The
/// frontend matches "too large", so keep that phrase stable.
pub(crate) fn editor_too_large_error(size: u64, limit: u64) -> String {
    format!(
        "File too large to open in editor: {:.1} MB (limit {} MB)",
        size as f64 / (1024.0 * 1024.0),
        limit / (1024 * 1024)
    )
}

/// Guarded read at the generic [`MAX_EDITOR_FILE_SIZE`] cap (markdown/html/plugin panels).
fn read_text_file_guarded(path: &std::path::Path) -> Result<String, String> {
    read_text_file_guarded_with_limit(path, MAX_EDITOR_FILE_SIZE)
}

/// Read file content within a repo (shared logic), guarded at `limit`.
pub(crate) fn read_file_impl_with_limit(
    path: String,
    file: String,
    limit: u64,
) -> Result<String, String> {
    let file_path = resolve_repo_file(&path, &file)?;
    read_text_file_guarded_with_limit(&file_path, limit)
}

/// Shared full/range read path: repo-relative input, owner symlinks followed.
pub(crate) fn resolve_repo_file(path: &str, file: &str) -> Result<PathBuf, String> {
    crate::fs::validate_path(path, file).map(|(_repo, target)| target)
}

/// Read file content (shared logic) at the generic [`MAX_EDITOR_FILE_SIZE`] cap.
pub(crate) fn read_file_impl(path: String, file: String) -> Result<String, String> {
    read_file_impl_with_limit(path, file, MAX_EDITOR_FILE_SIZE)
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_file(path: String, file: String) -> Result<String, String> {
    fs::spawn_blocking_fs(move || read_file_impl(path, file)).await
}

/// Read a repo file for the CodeMirror editor, at the larger
/// [`MAX_EDITOR_LARGE_FILE_SIZE`] cap. Same repo-containment check as `read_file`.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_editor_file(repo_path: String, file: String) -> Result<String, String> {
    fs::spawn_blocking_fs(move || {
        read_file_impl_with_limit(repo_path, file, MAX_EDITOR_LARGE_FILE_SIZE)
    })
    .await
}

/// Read a file by absolute path (read-only, no repo constraint).
/// Used for viewing files outside the active repository (e.g. drag & drop).
///
/// No TCC directory blocking: reading a specific file by known path does not
/// trigger macOS permission dialogs (TCC guards directory enumeration, not
/// individual reads). The HTTP endpoint adds path-syntax validation.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_external_file(path: String) -> Result<String, String> {
    fs::spawn_blocking_fs(move || read_external_file_impl(&path)).await
}

pub(crate) fn read_external_file_impl(path: &str) -> Result<String, String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return Err("read_external_file requires an absolute path".to_string());
    }
    read_text_file_guarded(p)
}

/// Read an absolute-path file (read-only) guarded at `limit`. Shared by the
/// `read_editor_file_external` command and its HTTP route.
pub(crate) fn read_external_file_with_limit(path: &str, limit: u64) -> Result<String, String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return Err("read_editor_file_external requires an absolute path".to_string());
    }
    read_text_file_guarded_with_limit(p, limit)
}

/// Read an absolute-path file for the CodeMirror editor, at the larger
/// [`MAX_EDITOR_LARGE_FILE_SIZE`] cap. The HTTP endpoint adds path-syntax validation.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_editor_file_external(path: String) -> Result<String, String> {
    fs::spawn_blocking_fs(move || read_external_file_with_limit(&path, MAX_EDITOR_LARGE_FILE_SIZE))
        .await
}

/// One bounded page of a repo file for the code editor, on request. Lets a client
/// whose whole read stops below the editor ceiling (a `tuic-remote` browser) page
/// in the file; the 250 MB ceiling still applies.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_editor_file_page(
    repo_path: String,
    file: String,
    offset: u64,
    length: Option<u64>,
) -> Result<fs::range::FileRange, String> {
    fs::spawn_blocking_fs(move || fs::range::read_editor(&repo_path, &file, offset, length)).await
}

/// One bounded page of an absolute-path file for the code editor. The HTTP
/// endpoint checks path syntax, like the whole external read.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn read_editor_file_external_page(
    path: String,
    offset: u64,
    length: Option<u64>,
) -> Result<fs::range::FileRange, String> {
    fs::spawn_blocking_fs(move || fs::range::read_editor_external(&path, offset, length)).await
}

/// Write a file at an absolute path (used by the UI for files outside any registered repo,
/// e.g. markdown files opened via absolute path without a git root).
///
/// Target must be inside the user's home directory — see
/// [`crate::fs::validate_external_write_path`] for the full rationale (story 1273-c95e).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn write_external_file(path: String, content: String) -> Result<(), String> {
    fs::spawn_blocking_fs(move || write_external_file_impl(path, content)).await
}

pub(crate) fn write_external_file_impl(path: String, content: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let home =
        dirs::home_dir().ok_or_else(|| "Could not resolve user home directory".to_string())?;
    fs::validate_external_write_path(p, &home)?;
    fs::atomic_write(p, content.as_bytes()).map_err(|e| format!("Failed to write file: {e}"))
}

/// Body-free MCP tools/call outcome audit; `enabled: false` while the setting is off.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn get_mcp_audit(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    Ok(mcp_http::mcp_call_audit::snapshot(&state))
}

/// Last 7 days of MCP usage per role (same body as `GET /mcp/usage`).
#[cfg(feature = "desktop")]
#[tauri::command]
async fn get_mcp_usage(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    let state = Arc::clone(&state);
    tokio::task::spawn_blocking(move || mcp_http::mcp_usage_rollup::snapshot(&state))
        .await
        .map_err(|error| error.to_string())
}

/// Get MCP server status (running, port, active sessions).
/// Async to avoid blocking the Tauri IPC thread during the TCP self-test.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn get_mcp_status(state: State<'_, Arc<AppState>>) -> Result<serde_json::Value, String> {
    // Collect config and session count synchronously first (fast, no I/O)
    let (remote_enabled, active_sessions, mcp_protocol_sessions) = {
        let cfg = state.config.read();
        (
            cfg.services.server.enabled,
            state.session_maps.sessions.len(),
            state.mcp.sessions.len(),
        )
    };

    // Check if the Unix socket is alive with a real connect attempt.
    // file.exists() is unreliable — a stale socket from a crashed run passes
    // the file check but refuses connections.
    #[cfg(unix)]
    let running = tokio::net::UnixStream::connect(mcp_http::socket_path())
        .await
        .is_ok();
    #[cfg(not(unix))]
    let running = false;

    // TCP reachability self-test for remote access
    let remote_port = state.config.read().services.server.port;
    let reachable = if remote_enabled {
        let preferred_ip = pick_preferred_ip(get_local_ips_impl(&state));
        if let Some(ip) = preferred_ip {
            let port = remote_port;
            let addr = if ip.contains(':') {
                format!("[{ip}]:{port}")
            } else {
                format!("{ip}:{port}")
            };
            tokio::task::spawn_blocking(move || {
                addr.parse::<std::net::SocketAddr>().ok().map(|sa| {
                    std::net::TcpStream::connect_timeout(&sa, std::time::Duration::from_millis(200))
                        .is_ok()
                })
            })
            .await
            .ok()
            .flatten()
        } else {
            None
        }
    } else {
        None
    };

    Ok(serde_json::json!({
        "native_tools": mcp_http::mcp_transport::native_tool_catalog(),
        "native_capabilities": mcp_http::mcp_transport::native_capability_catalog(&state),
        "enabled": true,
        "running": running,
        "remote_port": if remote_enabled { Some(remote_port) } else { None },
        "active_sessions": active_sessions,
        "mcp_clients": mcp_protocol_sessions,
        "max_sessions": MAX_CONCURRENT_SESSIONS,
        "reachable": reachable,
        "tls_active": state.tls_listener.read().strong_count() > 0,
    }))
}

/// Execute an MCP tool call via deep link: `tuic://cmd/{tool}/{action}?{params}`.
/// Reuses the same dispatch as the MCP `tools/call` handler — no HTTP round-trip.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn deep_link_mcp_call(
    state: State<'_, Arc<AppState>>,
    tool: String,
    action: String,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    // Build the args object: merge action into params
    let mut args = match params {
        serde_json::Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    // Defense-in-depth backstop: deep-link-handler.ts is the enforcement boundary
    // (default-deny + confirm dialog), but mirror its hard BLOCKED set here so these
    // can never run via a tuic:// URL even if the frontend allowlist regresses.
    // config/save mutates app config; debug/invoke_js is arbitrary JS execution.
    if matches!(
        (tool.as_str(), action.as_str()),
        ("config", "save") | ("debug", "invoke_js")
    ) {
        return Ok(serde_json::json!({
            "error": "This command is not permitted via deep link"
        }));
    }

    args.insert("action".to_string(), serde_json::Value::String(action));

    let addr: std::net::SocketAddr = ([127, 0, 0, 1], 0).into();
    let result = Box::pin(mcp_http::mcp_transport::handle_mcp_tool_call(
        &state.inner().clone(),
        addr,
        &tool,
        &serde_json::Value::Object(args),
        None,
    ))
    .await;

    Ok(result)
}

/// Regenerate the session token, invalidating all existing remote sessions.
#[cfg(feature = "desktop")]
#[tauri::command]
fn regenerate_session_token(state: State<'_, Arc<AppState>>) {
    if let Err(e) = config::rotate_session_token(state.inner()) {
        tracing::error!(
            source = "auth",
            "Failed to persist regenerated session token: {e}"
        );
    }
}

/// Build a QR-code connect URL server-side, selecting scheme/host from the
/// current Tailscale + TLS state. The returned URL embeds the raw session
/// token as a `?token=` query param, so the token IS exposed to the JS caller.
/// Uses HTTPS + Tailscale FQDN when TLS is active on a Tailscale IP.
#[cfg(feature = "desktop")]
#[tauri::command]
fn get_connect_url(state: State<'_, Arc<AppState>>, ip: String) -> String {
    let token = state.session_token.read().clone();
    let (scheme, host, port) = remote_access_address(&state, &ip);
    build_connect_url(scheme, &host, port, &token)
}

/// Shared address policy for pairing and private phone-entry links.
pub(crate) fn remote_access_base_url(state: &AppState, ip: &str) -> String {
    let (scheme, host, port) = remote_access_address(state, ip);
    build_remote_base_url(scheme, &host, port)
}

fn remote_access_address(state: &AppState, ip: &str) -> (&'static str, String, u16) {
    let port = state.config.read().services.server.port;
    let ts = state.tailscale_state.read().clone();
    let self_signed_active = state
        .self_signed_active
        .load(std::sync::atomic::Ordering::Relaxed);
    // No https URL while no TLS listener is live: the scheme would point at a
    // port that answers plain HTTP only.
    let tls_live = state.tls_listener.read().strong_count() > 0;

    let (scheme, host) = resolve_connect_target(&ts, self_signed_active, tls_live, ip);
    (scheme, host, port)
}

/// Decide the scheme + host to embed in a connect URL, given current
/// Tailscale state, whether the self-signed cert fallback is active, whether a
/// TLS listener is live, and the target IP. Zero-warning Tailscale HTTPS wins
/// when available; otherwise the self-signed fallback (if active) still
/// upgrades any IP to `https`; plain `http` is the last resort, and the only
/// answer while no TLS listener is live.
fn resolve_connect_target(
    ts: &tailscale::TailscaleState,
    self_signed_active: bool,
    tls_live: bool,
    ip: &str,
) -> (&'static str, String) {
    if !tls_live {
        return ("http", ip.to_string());
    }
    // `self_signed_active` is only ever true when `provision_tls_config`'s
    // Tailscale branch did NOT win (Tailscale's `https_enabled` reflects the
    // tailnet admin-console setting, not whether we actually have a live
    // Tailscale-issued cert — provisioning can fail transiently while that
    // flag stays true). Trusting `https_enabled` alone here would hand out a
    // `https://<fqdn>` URL while the self-signed cert (which doesn't cover
    // the FQDN) is what's actually being served — a hostname-mismatch error
    // instead of the documented one-time self-signed warning.
    if !self_signed_active
        && let tailscale::TailscaleState::Running {
            fqdn,
            https_enabled: true,
        } = ts
        && crate::mcp_http::auth::is_tailscale_ip(ip)
    {
        return ("https", fqdn.clone());
    }

    if self_signed_active {
        return ("https", ip.to_string());
    }

    ("http", ip.to_string())
}

/// Get Tailscale daemon status for the frontend Settings panel.
#[cfg(feature = "desktop")]
#[tauri::command]
fn get_tailscale_status(state: State<'_, Arc<AppState>>) -> tailscale::TailscaleState {
    state.tailscale_state.read().clone()
}

/// Self-signed cert status for the Settings panel's LAN-HTTPS fallback
/// section. Reports the cache as-is — never generates a cert as a side
/// effect of checking status.
#[derive(serde::Serialize)]
struct SelfSignedCertStatus {
    /// True when the self-signed cert is the one currently serving TLS
    /// (i.e. Tailscale HTTPS isn't active).
    active: bool,
    generated: bool,
    not_after_unix: Option<i64>,
    fingerprint_sha256: Option<String>,
}

#[cfg(feature = "desktop")]
#[tauri::command]
fn get_self_signed_cert_status(state: State<'_, Arc<AppState>>) -> SelfSignedCertStatus {
    let status = selfsigned::cert_status();
    SelfSignedCertStatus {
        active: state
            .self_signed_active
            .load(std::sync::atomic::Ordering::Relaxed),
        generated: status.generated,
        not_after_unix: status.not_after_unix,
        fingerprint_sha256: status.fingerprint_sha256,
    }
}

/// Force-regenerate the self-signed cert and restart the server to pick it
/// up. Used by the Settings panel's "Regenerate" action.
///
/// Regeneration itself runs synchronously here (fast — cert generation is
/// milliseconds of local crypto/file I/O) so a real failure is returned to
/// the caller as `Err`, rather than only being attempted later inside
/// `restart_server`'s detached thread where nothing could report it back to
/// the UI. `restart_server` afterward just swaps the live listener onto the
/// now-freshly-cached cert (a cheap cache hit, not a second generation).
#[cfg(feature = "desktop")]
#[tauri::command]
fn regenerate_self_signed_cert(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    selfsigned::clear_cached_cert().map_err(|e| e.to_string())?;
    let ipv6_enabled = state.config.read().services.server.ipv6_enabled;
    selfsigned::ensure_self_signed_cert(
        &current_lan_ips(ipv6_enabled),
        selfsigned::local_mdns_hostname().as_deref(),
    )
    .map_err(|e| e.to_string())?;
    restart_server(state.inner(), "self-signed cert regeneration requested");
    Ok(())
}

/// A provisioned TLS config plus which source produced it — a Tailscale
/// zero-warning cert, or the self-signed LAN fallback.
#[cfg(feature = "desktop")]
struct ProvisionedTls {
    config: axum_server::tls_rustls::RustlsConfig,
    self_signed: bool,
}

#[cfg(feature = "desktop")]
/// Provision TLS config from current Tailscale state, falling back to a
/// self-signed cert covering the machine's current LAN IPs when Tailscale
/// HTTPS isn't active (or fails to provision) and remote access is enabled.
/// Tailscale HTTPS always wins when available — zero-warning beats
/// one-warning.
async fn provision_tls_config(
    ts_state: &tailscale::TailscaleState,
    remote_enabled: bool,
    ipv6_enabled: bool,
) -> Option<ProvisionedTls> {
    if let tailscale::TailscaleState::Running {
        fqdn,
        https_enabled: true,
    } = ts_state
    {
        match tailscale::provision_cert(fqdn).await {
            Ok((cert_pem, key_pem)) => {
                match axum_server::tls_rustls::RustlsConfig::from_pem(cert_pem, key_pem).await {
                    Ok(config) => {
                        tracing::info!(source = "tailscale", fqdn, "TLS cert provisioned");
                        return Some(ProvisionedTls {
                            config,
                            self_signed: false,
                        });
                    }
                    Err(e) => {
                        tracing::error!(source = "tailscale", "Failed to load TLS config: {e}")
                    }
                }
            }
            Err(e) => tracing::error!(source = "tailscale", "Failed to provision cert: {e}"),
        }
    }

    if !remote_enabled {
        return None;
    }

    // File I/O + rcgen crypto work (ensure_self_signed_cert) and the scutil
    // shell-out (local_mdns_hostname) don't belong directly on a tokio worker
    // thread, matching the spawn_blocking(tailscale::detect) convention used
    // for an equivalent shell-out elsewhere in this file.
    let cert_result = tokio::task::spawn_blocking(move || {
        selfsigned::ensure_self_signed_cert(
            &current_lan_ips(ipv6_enabled),
            selfsigned::local_mdns_hostname().as_deref(),
        )
    })
    .await;

    match cert_result {
        Ok(Ok((cert_pem, key_pem))) => {
            match axum_server::tls_rustls::RustlsConfig::from_pem(cert_pem, key_pem).await {
                Ok(config) => {
                    tracing::info!(
                        source = "selfsigned",
                        "Self-signed TLS cert active (Tailscale HTTPS unavailable)"
                    );
                    Some(ProvisionedTls {
                        config,
                        self_signed: true,
                    })
                }
                Err(e) => {
                    tracing::error!(
                        source = "selfsigned",
                        "Failed to load self-signed TLS config: {e}"
                    );
                    None
                }
            }
        }
        Ok(Err(e)) => {
            tracing::error!(
                source = "selfsigned",
                "Failed to generate self-signed TLS cert: {e}"
            );
            None
        }
        Err(join_err) => {
            tracing::error!(
                source = "selfsigned",
                "Self-signed cert generation task failed: {join_err}"
            );
            None
        }
    }
}

#[cfg(feature = "desktop")]
/// Current non-loopback IP addresses as parsed `IpAddr`s (the frontend/RPC
/// surface deals in strings via `LocalIpEntry`; TLS SAN-coverage checks need
/// the parsed form).
fn current_lan_ips(ipv6_enabled: bool) -> Vec<std::net::IpAddr> {
    get_local_ip_entries(ipv6_enabled)
        .into_iter()
        .filter_map(|entry| entry.ip.parse().ok())
        .collect()
}

#[cfg(feature = "desktop")]
/// Periodically re-check the self-signed cert against the machine's current
/// LAN IPs, hot-reloading the live TLS config in place (via
/// `RustlsConfig::reload_from_pem`, the same mechanism
/// `tailscale::cert_renewal_loop` uses) when `ensure_self_signed_cert`
/// regenerates — e.g. because the laptop roamed to a new network and the
/// cached cert's SAN list no longer covers the new IP. `provision_tls_config`
/// only re-evaluates this at boot/restart, which would otherwise leave a
/// long-running session on a stale, non-covering cert until the next restart.
/// Runs on a much shorter interval than Tailscale's 24h renewal loop since
/// network changes happen far more often than TLS expiry.
pub(crate) async fn self_signed_recheck_loop(
    state: Arc<AppState>,
    tls_config: axum_server::tls_rustls::RustlsConfig,
) {
    const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
    loop {
        tokio::time::sleep(CHECK_INTERVAL).await;

        let ipv6_enabled = state.config.read().services.server.ipv6_enabled;
        // See provision_tls_config's matching comment: keep this off the
        // async runtime, not just at boot but on every 60s tick forever.
        let cert_result = tokio::task::spawn_blocking(move || {
            selfsigned::ensure_self_signed_cert(
                &current_lan_ips(ipv6_enabled),
                selfsigned::local_mdns_hostname().as_deref(),
            )
        })
        .await;

        match cert_result {
            Ok(Ok((cert_pem, key_pem))) => {
                if let Err(e) = tls_config.reload_from_pem(cert_pem, key_pem).await {
                    tracing::error!(
                        source = "selfsigned",
                        "Failed to hot-reload self-signed TLS config: {e}"
                    );
                }
            }
            Ok(Err(e)) => tracing::error!(
                source = "selfsigned",
                "Failed to check/regenerate self-signed cert: {e}"
            ),
            Err(join_err) => tracing::error!(
                source = "selfsigned",
                "Self-signed cert recheck task failed: {join_err}"
            ),
        }
    }
}

#[cfg(feature = "desktop")]
/// Restart the HTTP/MCP server with fresh TLS config (reuses the shutdown/spawn pattern from save_config).
fn restart_server(state: &Arc<AppState>, reason: &'static str) {
    tracing::info!(
        source = "mcp_http",
        reason,
        remote_enabled = state.config.read().services.server.enabled,
        "HTTP server reconfiguration requested; local MCP IPC remains active"
    );
    *state.tls_listener.write() = std::sync::Weak::new();
    // Shutdown existing server
    if let Some(tx) = state.server_shutdown.lock().take()
        && tx.send(()).is_err()
    {
        tracing::warn!(
            source = "mcp_http",
            reason,
            "Previous TCP server lifecycle had already stopped"
        );
    }
    let remote_enabled = state.config.read().services.server.enabled;
    let state_arc = state.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime for HTTP server restart");
        rt.block_on(async move {
            let ts = state_arc.tailscale_state.read().clone();
            let ipv6_enabled = state_arc.config.read().services.server.ipv6_enabled;
            let provisioned = provision_tls_config(&ts, remote_enabled, ipv6_enabled).await;
            let self_signed_active = provisioned.as_ref().is_some_and(|p| p.self_signed);
            state_arc
                .self_signed_active
                .store(self_signed_active, std::sync::atomic::Ordering::Relaxed);
            let tls_config = provisioned.map(|p| p.config);
            mcp_http::start_server(
                state_arc,
                true,
                remote_enabled,
                tls_config,
                self_signed_active,
            )
            .await;
        });
    });
}

/// Run the initial server future without letting its owning Tokio runtime die
/// after a TCP restart. Always-on IPC/background tasks are children of that
/// runtime and must live for the process lifetime.
async fn keep_server_owner_runtime_alive<F>(server: F)
where
    F: std::future::Future,
{
    let _ = server.await;
    std::future::pending::<()>().await;
}

/// Re-detect Tailscale daemon status and restart server if HTTPS availability changed.
#[cfg(feature = "desktop")]
#[tauri::command]
async fn recheck_tailscale_status(
    state: State<'_, Arc<AppState>>,
) -> Result<tailscale::TailscaleState, String> {
    let new_state = tokio::task::spawn_blocking(tailscale::detect)
        .await
        .map_err(|e| format!("detect task failed: {e}"))?;
    Ok(apply_tailscale_status(&state, new_state))
}

/// Publish a fresh detection through the same state used by the Host guard.
fn apply_tailscale_status(
    state: &Arc<AppState>,
    new_state: tailscale::TailscaleState,
) -> tailscale::TailscaleState {
    #[cfg(feature = "desktop")]
    let old_https = matches!(
        *state.tailscale_state.read(),
        tailscale::TailscaleState::Running {
            https_enabled: true,
            ..
        }
    );

    #[cfg(feature = "desktop")]
    let new_https = matches!(
        new_state,
        tailscale::TailscaleState::Running {
            https_enabled: true,
            ..
        }
    );

    *state.tailscale_state.write() = new_state.clone();

    // Restart server if HTTPS availability changed (HTTP→HTTPS or HTTPS→HTTP)
    #[cfg(feature = "desktop")]
    if (old_https != new_https || (new_https && state.tls_listener.read().strong_count() == 0))
        && state.config.read().services.server.enabled
    {
        tracing::info!(
            source = "tailscale",
            old_https,
            new_https,
            "HTTPS state changed, restarting server"
        );
        restart_server(state, "Tailscale HTTPS availability changed");
    }

    new_state
}

#[cfg(any(not(feature = "desktop"), test))]
/// Retry often enough to recover boot ordering without continuously spawning CLI processes.
const TAILSCALE_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

/// Refresh after boot; daemon TLS stays under its explicit manual/off configuration.
#[cfg(any(not(feature = "desktop"), test))]
async fn maintain_tailscale_status<D, F>(state: Arc<AppState>, mut detect: D)
where
    D: FnMut() -> F,
    F: std::future::Future<Output = tailscale::TailscaleState>,
{
    let mut ticks = tokio::time::interval_at(
        tokio::time::Instant::now() + TAILSCALE_REFRESH_INTERVAL,
        TAILSCALE_REFRESH_INTERVAL,
    );
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        // A timed-out probe says nothing about the daemon: keep the last known state.
        if let Some(detected) = detect_tailscale_timed(detect()).await {
            apply_tailscale_status(&state, detected);
        }
    }
}

/// Relay client status (enabled, connected, url, session_id).
///
/// Shared by the `get_relay_status` command and `GET /system/relay-status`:
/// one body means the two transports cannot answer different shapes.
#[cfg(feature = "desktop")]
pub(crate) fn relay_status_json(state: &AppState) -> serde_json::Value {
    let cfg = state.config.read();
    let connected = state
        .relay
        .connected
        .load(std::sync::atomic::Ordering::Relaxed);
    serde_json::json!({
        "enabled": cfg.services.relay.enabled,
        "connected": connected,
        "url": cfg.services.relay.url,
        "session_id": cfg.services.relay.session_id,
    })
}

/// Get relay client status (enabled, connected, url, session_id).
#[cfg(feature = "desktop")]
#[tauri::command]
fn get_relay_status(state: State<'_, Arc<AppState>>) -> serde_json::Value {
    relay_status_json(&state)
}

/// Raise the open-file descriptor soft limit toward the hard limit.
///
/// No-op when the current soft limit already meets the target (e.g. launched
/// from a terminal that inherited a high ulimit). On non-Unix this does nothing.
#[cfg(unix)]
fn raise_fd_limit() {
    // macOS caps per-process descriptors at kern.maxfilesperproc (≈138k here);
    // 64k is comfortably below that and far above our steady state (~95) plus
    // any realistic git fan-out.
    const DESIRED: libc::rlim_t = 65_536;
    let mut lim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut lim) } != 0 {
        tracing::warn!(
            source = "boot",
            "getrlimit(RLIMIT_NOFILE) failed; leaving FD limit unchanged"
        );
        return;
    }
    let target = if lim.rlim_max == libc::RLIM_INFINITY {
        DESIRED
    } else {
        DESIRED.min(lim.rlim_max)
    };
    if lim.rlim_cur >= target {
        return;
    }
    let old = lim.rlim_cur;
    lim.rlim_cur = target;
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lim) } == 0 {
        tracing::info!(source = "boot", "Raised FD soft limit {old} → {target}");
    } else {
        tracing::warn!(
            source = "boot",
            "setrlimit(RLIMIT_NOFILE) {old} → {target} failed"
        );
    }
}

#[cfg(not(unix))]
fn raise_fd_limit() {}

const TAILSCALE_DETECTION_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

async fn detect_tailscale_bounded<F>(detection: F) -> tailscale::TailscaleState
where
    F: std::future::Future<Output = tailscale::TailscaleState>,
{
    detect_tailscale_timed(detection)
        .await
        .unwrap_or(tailscale::TailscaleState::NotInstalled)
}

/// `None` when detection did not answer in time. Boot treats that as "no TLS"; the
/// refresh loop keeps the state it already has instead.
async fn detect_tailscale_timed<F>(detection: F) -> Option<tailscale::TailscaleState>
where
    F: std::future::Future<Output = tailscale::TailscaleState>,
{
    match tokio::time::timeout(TAILSCALE_DETECTION_TIMEOUT, detection).await {
        Ok(state) => Some(state),
        Err(_) => {
            tracing::warn!(
                source = "tailscale",
                timeout_ms = TAILSCALE_DETECTION_TIMEOUT.as_millis(),
                "Tailscale detection timed out"
            );
            None
        }
    }
}

fn boot_repo_paths(repositories: &serde_json::Value) -> Vec<String> {
    repositories
        .get("repos")
        .and_then(|repos| repos.as_object())
        .into_iter()
        .flat_map(|repos| repos.iter())
        .filter(|(_, repo)| repo.get("parked").and_then(|value| value.as_bool()) != Some(true))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Which repos to pre-warm a content index for at boot, in order.
///
/// - `active_only` / `active_and_switch`: the active repo, if it is known.
/// - `all_sequential`: every known repo, active first.
///
/// Pure, and shared by both boot paths on purpose. The desktop spawns the warm
/// loop through Tauri's runtime and the daemon through tokio's, but *which*
/// repos get an index must not be able to differ between them: a repo that is
/// never warmed on the daemon is a repo cross-repo search skips forever, since
/// `search_content_all` reports it pending and deliberately starts no build.
fn repos_to_prewarm(
    mut known: Vec<String>,
    active: Option<String>,
    index_strategy: &str,
) -> Vec<String> {
    if known.is_empty() {
        return Vec::new();
    }
    match index_strategy {
        "all_sequential" => {
            if let Some(ref active) = active
                && let Some(pos) = known.iter().position(|p| p == active)
            {
                known.swap(0, pos);
            }
            known
        }
        _ => match active {
            Some(active) if known.contains(&active) => vec![active],
            _ => Vec::new(),
        },
    }
}

/// Build the content index of each repo in turn, one at a time.
///
/// The two second delay keeps the first build off the boot path, where it would
/// compete with the window (desktop) or the socket bind (daemon).
async fn prewarm_content_indices(state: Arc<AppState>, repos: Vec<String>) {
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    for repo in repos {
        let index_arc = crate::content_index::ensure_index(&state, &repo);
        while !index_arc.read().is_ready() {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    }
    tracing::info!("content index pre-warm complete");
}

#[cfg(feature = "desktop")]
fn is_app_navigation(url: &tauri::Url, dev_url: Option<&tauri::Url>) -> bool {
    // Wry invokes this callback for subframes on macOS and Linux. Keep the
    // origins and schemes used by previews, plugin panels and downloads here;
    // rendered Markdown links are intercepted before they can navigate a frame.
    let bundled_origin = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
        || (cfg!(windows)
            && url.scheme() == "http"
            && url.host_str() == Some("tauri.localhost")
            && url.port().is_none());
    let internal_frame = matches!(url.scheme(), "asset" | "plugin")
        || (url.scheme() == "http"
            && matches!(url.host_str(), Some("asset.localhost" | "plugin.localhost")))
        || (url.scheme() == "about" && matches!(url.path(), "blank" | "srcdoc"))
        || matches!(url.scheme(), "data" | "blob")
        || (matches!(url.scheme(), "http" | "https")
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));
    #[cfg(debug_assertions)]
    {
        bundled_origin || internal_frame || dev_url.is_some_and(|dev| url.origin() == dev.origin())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = dev_url;
        bundled_origin || internal_frame
    }
}

#[cfg(feature = "desktop")]
fn release_webview_document_resources(state: &AppState, webview_label: &str) {
    let mut removed = Vec::new();
    state.grid.channels.retain(|session_id, subscription| {
        if subscription.webview_label == webview_label {
            removed.push((session_id.clone(), subscription.epoch));
            false
        } else {
            true
        }
    });
    for (session_id, epoch) in removed {
        state
            .grid
            .gates
            .remove_if(&session_id, |_, gate| gate.epoch() == epoch);
    }
    state
        .plugin_output_watchers
        .write()
        .remove_webview(webview_label);
}

/// Isolated desktop entry point. Normal launches cannot enable this policy by env.
#[cfg(feature = "desktop")]
pub fn run_agent_test(mut context: tauri::Context<tauri::Wry>) {
    // DEFERRED (2026-10-20) — coordinator owns simultaneous desktop/TCC proof;
    // the implementation-only peer must not launch another desktop instance.
    if let Err(error) = agent_test::enable() {
        eprintln!("agent-test: {error}");
        std::process::exit(1);
    }
    use sha2::Digest;
    let instance = std::env::var(app_instance::APP_INSTANCE_ENV_VAR)
        .expect("agent-test enable validates its instance");
    let digest =
        sha2::Sha256::digest(format!("{}\0{instance}", env!("CARGO_MANIFEST_DIR")).as_bytes());
    let mut profile = [0; 16];
    profile.copy_from_slice(&digest[..16]);
    context.config_mut().identifier = "com.tuic.commander.agent-test".into();
    context.config_mut().product_name = Some("TUICommander Agent Test".into());
    for window in &mut context.config_mut().app.windows {
        // Configure after code generation: the config macro emits Vec for this array.
        window.profile_identifier = Some(profile);
        window.title = "TUICommander Agent Test".into();
    }
    run(context);
}

#[cfg(feature = "desktop")]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run(mut context: tauri::Context<tauri::Wry>) {
    // Must run before the first `config::config_dir()` read (below) — see
    // `app_instance::select_app_instance_from_env` for why this exists: a
    // debug/test build launched with `TUIC_APP_INSTANCE=<id>` gets its own
    // isolated config directory instead of sharing Boss's production
    // `repositories.json` (#763-d219).
    if let Err(e) = app_instance::select_app_instance_from_env() {
        eprintln!("Invalid {}: {e}", app_instance::APP_INSTANCE_ENV_VAR);
        std::process::exit(1);
    }

    // Install the rustls CryptoProvider before anything touches TLS.
    // With both `ring` and `aws-lc-rs` features active, rustls cannot
    // auto-detect which provider to use and panics at runtime.
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("Failed to install rustls CryptoProvider");

    // Create the shared log ring buffer and initialise the tracing subscriber.
    // This must happen before any other code so all log output is captured —
    // including config loading, migration warnings, etc.
    let log_buffer = Arc::new(parking_lot::Mutex::new(app_logger::LogRingBuffer::new(
        app_logger::LOG_RING_CAPACITY,
    )));
    app_logger::init_tracing(log_buffer.clone());

    // Raise the open-file descriptor soft limit before any watcher or subprocess
    // fan-out starts. macOS GUI apps launched via launchd inherit a soft
    // RLIMIT_NOFILE of just 256 (`launchctl limit maxfiles`). TUIC spawns many
    // subprocesses (git, agents, PTYs) and watches many repos; a repo-change
    // burst can fan out enough concurrent git pipes to cross 256 → EMFILE
    // ("Too many open files"). Best-effort: logs and continues on failure.
    raise_fd_limit();

    // Default worktrees directory: <config_dir>/worktrees
    let worktrees_dir = config::config_dir().join("worktrees");

    let mut config = config::load_app_config();
    if let Some(port) = agent_test::port() {
        agent_test::apply_config(&mut config, port);
    }

    // Auto-generate VAPID keys and session token on first run
    let mut config_dirty = false;
    if config.services.push.vapid_private_key.is_empty() {
        match push::generate_vapid_keys() {
            Ok((private, public)) => {
                tracing::info!(source = "push", "Generated VAPID key pair");
                config.services.push.vapid_private_key = private;
                config.services.push.vapid_private_key_exists = true;
                config.services.push.vapid_public_key = public;
                config_dirty = true;
            }
            Err(e) => {
                tracing::error!(source = "push", "Failed to generate VAPID keys: {e}");
            }
        }
    }
    if config.services.auth.session_token.is_empty() {
        config.services.auth.session_token = uuid::Uuid::new_v4().to_string();
        config.services.auth.session_token_exists = true;
        tracing::info!(source = "auth", "Generated persistent session token");
        config_dirty = true;
    }
    if config_dirty && let Err(e) = config::save_app_config(config.clone()) {
        tracing::error!(source = "app", "Failed to persist config: {e}");
    }

    // Boot reads the environment and nothing else. The other token source reads
    // the OS credential store, which is not guaranteed to answer, and this runs
    // before the window is built. `setup()` finishes the chain
    // once the window exists.
    let (github_token, github_token_source) = crate::github_auth::resolve_token_from_env();

    let data_dir = config::config_dir();

    agent_hook_launch::regenerate_launch_assets_at_boot(&data_dir);
    ssh_connection::legacy::migrate_persisted_shapes(&data_dir);

    let mut app_state = AppState::new(data_dir, worktrees_dir, config.clone(), log_buffer);
    *app_state.github.token.get_mut() = github_token;
    *app_state.github.token_source.get_mut() = github_token_source;

    let state = Arc::new(app_state);
    crate::discussion::service::startup();
    crate::db::retention::start(&state);
    state.wire_event_bus();

    // The relay supervisor runs whether or not the relay is enabled at boot:
    // "off" is a state it supervises, and spawning it only when the setting was
    // already on is what made the Settings toggle need an app restart.
    let (relay_tx, relay_rx) = tokio::sync::oneshot::channel();
    *state.relay.shutdown.lock() = Some(relay_tx);

    // Always start HTTP API server (Unix socket is always on; TCP only if remote access enabled)
    // Tailscale detection + TLS provisioning happens inside the server thread (non-blocking to Tauri setup)
    {
        let remote_enabled = config.services.server.enabled;
        let server_state = state.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new()
                .expect("Failed to create tokio runtime for HTTP server");
            rt.block_on(async move {
                spawn_background_tasks(&server_state);

                if !agent_test::active() {
                    tokio::spawn(relay_client::supervise(server_state.clone(), relay_rx));
                }

                // Detect Tailscale and provision TLS cert (async, doesn't block window render)
                let provisioned = if remote_enabled && !agent_test::active() {
                    let ts_state = detect_tailscale_bounded(async {
                        tokio::task::spawn_blocking(tailscale::detect)
                            .await
                            .unwrap_or(tailscale::TailscaleState::NotInstalled)
                    })
                    .await;
                    tracing::info!(
                        source = "tailscale",
                        ?ts_state,
                        "Tailscale detection result"
                    );
                    *server_state.tailscale_state.write() = ts_state.clone();
                    let ipv6_enabled = server_state.config.read().services.server.ipv6_enabled;
                    provision_tls_config(&ts_state, remote_enabled, ipv6_enabled).await
                } else {
                    None
                };
                let self_signed_active = provisioned.as_ref().is_some_and(|p| p.self_signed);
                server_state
                    .self_signed_active
                    .store(self_signed_active, std::sync::atomic::Ordering::Relaxed);
                let tls_config = provisioned.map(|p| p.config);

                // `start_server` binds the IPC socket and then parks on the
                // shutdown signal — it only returns on save_config/restart, so
                // it must be the call that owns this boot thread's runtime for
                // the process lifetime. Auto-connect therefore CANNOT run after
                // it (that line would be dead code, leaving every upstream
                // unconnected until the user touches the UI). Spawn auto-connect
                // to run concurrently: it registers upstreams + spawns their
                // async init (it does not await slow network/OAuth), so it never
                // delays socket binding — keeping the MCP bridge reachable for
                // Claude Code while still connecting saved upstreams at boot.
                let auto_state = server_state.clone();
                let settle_guard = auto_state.clone();
                // Remote machines come up on their own too, for the same reason
                // upstreams do: a machine the user registered is one they expect
                // to be there. Each gets a supervisor that connects and then
                // keeps retrying, so this returns at once and nothing here waits
                // on a machine that is asleep.
                crate::remote_runtime::autoconnect_all(&auto_state);
                let auto_handle = tokio::spawn(async move {
                    crate::mcp_upstream_config::auto_connect_saved_upstreams(&auto_state).await;
                });
                // If the auto-connect task panics it would never call
                // mark_initial_connect_complete(), leaving every tools/list to
                // block for the full settle timeout with no log. Watch the handle
                // and recover the latch on failure.
                tokio::spawn(async move {
                    if let Err(e) = auto_handle.await {
                        tracing::error!(
                            source = "mcp_upstream",
                            "auto_connect_saved_upstreams task failed: {e}"
                        );
                        settle_guard
                            .mcp
                            .upstream_registry
                            .mark_initial_connect_complete();
                    }
                });

                let srv_state = server_state.clone();
                keep_server_owner_runtime_alive(mcp_http::start_server(
                    srv_state,
                    true,
                    remote_enabled,
                    tls_config,
                    self_signed_active,
                ))
                .await;
            });
        });
    }

    // Ensure MCP bridge config is installed and up-to-date in all agent configs.
    // Runs every launch: installs missing entries and updates stale paths.
    // Skips agents the user explicitly disabled via Settings > Agents.
    agent_mcp::ensure_mcp_configs(&config.disabled_mcp_agents);

    if !agent_test::active() {
        sanitize_window_state();
    }

    let themes_dir = config::config_dir().join("themes");
    if let Err(e) = themes::seed_builtin_themes(&themes_dir) {
        tracing::warn!("Failed to seed themes: {e}");
    }
    let startup_background =
        themes::window_background::resolve(&themes::load_themes(&themes_dir), &config.theme);
    for window in &mut context.config_mut().app.windows {
        window.background_color = Some(tauri::window::Color(
            startup_background[0],
            startup_background[1],
            startup_background[2],
            255,
        ));
    }
    let index_strategy = config.index_strategy.clone();
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.activate_ignoring_other_apps(!agent_test::active());
    #[cfg(debug_assertions)]
    let builder = builder.plugin(
        tauri::plugin::Builder::<tauri::Wry, ()>::new("dev-backend-identity")
            .js_init_script(format!(
                "window.__TUIC_DEV_BACKEND__ = {};",
                dev_backend::identity()
            ))
            .build(),
    );
    let builder = plugins::register_plugin_protocol(builder);
    let builder = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard")
                .on_navigation(|webview, url| {
                    // Wry also calls this for subframes on macOS/Linux; allow
                    // internal preview/panel origins while refusing external
                    // top-document navigation. Explicit opens use the opener.
                    let dev_url = webview.app_handle().config().build.dev_url.as_ref();
                    if is_app_navigation(url, dev_url) {
                        return true;
                    }
                    // The callback has no user-gesture or frame identity. Tell the
                    // UI what was blocked, but never open it from here: scripts in
                    // an embedded dashboard could otherwise spam the OS browser.
                    if matches!(url.scheme(), "http" | "https" | "mailto") {
                        let _ = webview.emit("navigation-blocked", url.as_str());
                    }
                    tracing::debug!(url = %url, "Blocked implicit WebView navigation");
                    false
                })
                .on_page_load(|webview, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Started
                        && let Some(state) = webview.try_state::<Arc<AppState>>()
                    {
                        release_webview_document_resources(state.inner(), webview.label());
                    }
                    // A WebContent crash leaves the WebView on about:blank; the
                    // 2026-09-08 standby incident left it on about:srcdoc. Both
                    // are blank top documents with no URL behind them, so both
                    // are recovered the same way — see `webview_recovery`.
                    if payload.event() == tauri::webview::PageLoadEvent::Finished
                        && webview_recovery::is_lost(payload.url().as_str())
                    {
                        tracing::error!(
                            source = "webview",
                            label = webview.label(),
                            url = %payload.url(),
                            "WebView landed on a blank document — navigating back to the app"
                        );
                        let handle = webview.app_handle().clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                            // The last healthy URL, not a hardcoded one: the
                            // previous `tauri://localhost/` was never the dev
                            // server's address, so this hook could not recover
                            // a `make dev` window at all.
                            let state: tauri::State<'_, Arc<AppState>> = handle.state();
                            let _ =
                                webview_recovery::navigate_home(state.inner(), "page_load_hook");
                        });
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_process::init())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_filter(|_| !agent_test::active())
                .with_state_flags(
                    // Exclude SIZE to prevent progressive shrinking with titleBarStyle Overlay
                    tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED
                        | tauri_plugin_window_state::StateFlags::VISIBLE
                        | tauri_plugin_window_state::StateFlags::DECORATIONS
                        | tauri_plugin_window_state::StateFlags::FULLSCREEN,
                )
                // `main` is fully owned by window_geometry.rs instead (position,
                // size, maximized, fullscreen — all of it), which self-corrects
                // the inner/outer `set_size` drift the SIZE exclusion above works
                // around for this plugin. Every other window (floating-*, panel-*)
                // still goes through the plugin unchanged.
                .with_denylist(&["main"])
                .build(),
        )
        .manage(background_mode::desktop::BackgroundMode::default())
        .manage(background_mode::tray::desktop::NativeTray::default())
        .manage(state)
        .manage(crate::fs::ContentSearchCancel(std::sync::Mutex::new(None)))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                background_mode::desktop::close_window(window, api);
            }
            if window.label() == "main"
                && let tauri::WindowEvent::Focused(focused) = event
            {
                window
                    .state::<Arc<AppState>>()
                    .desktop_window_focused
                    .store(*focused, std::sync::atomic::Ordering::Relaxed);
            }
            #[cfg(all(target_os = "macos", feature = "dictation"))]
            if matches!(event, tauri::WindowEvent::Focused(false))
                && dictation::fn_key_monitor::DICTATION_WINDOWS.contains(&window.label())
            {
                dictation::fn_key_monitor::release_on_focus_loss(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Focused(true)) && window.label() == "main" {
                background_mode::desktop::shown(window.app_handle());
            }
            if matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(state) = window.try_state::<Arc<AppState>>()
            {
                release_webview_document_resources(state.inner(), window.label());
            }
        })
        .manage(native_clipboard::NativeClipboard::default());
    let builder = if agent_test::active() {
        builder
    } else {
        builder.plugin(tauri_plugin_deep_link::init())
    };

    #[cfg(feature = "desktop")]
    let builder = builder.manage(Arc::new(sleep_prevention::SleepBlocker::new()));

    #[cfg(feature = "dictation")]
    let builder = builder.manage(dictation::DictationState::new());

    // Single-instance lock only in release builds — allows tauri dev to run
    // alongside the installed TUIC-preview.app (they share the same identifier).
    #[cfg(not(debug_assertions))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        background_mode::desktop::leave_background(app);
    }));

    builder
        .setup(move |app| {
            exit_signals::install(app.handle().clone());
            #[cfg(desktop)]
            if !agent_test::active() {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }

            #[cfg(feature = "desktop")]
            {
                let m = menu::build_menu(app)?;
                app.set_menu(m)?;
                app.on_menu_event(|app_handle, event| {
                    // Tray Show uses the same menu event path as application menus.
                    if event.id().0 == "show" {
                        background_mode::desktop::leave_background(app_handle);
                        return;
                    }
                    if event.id().0 == "quit-app" {
                        background_mode::desktop::request_quit(app_handle.clone());
                        return;
                    }
                    let _ = app_handle.emit("menu-action", event.id().0.as_str());
                });
            }

            if !agent_test::active() {
                use tauri_plugin_deep_link::DeepLinkExt;
                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |_| background_mode::desktop::leave_background(&handle));
            }

            // Store AppHandle so HTTP handlers can emit Tauri events
            let app_state: &Arc<AppState> = app.state::<Arc<AppState>>().inner();
            *app_state.app_handle.write() = Some(app.handle().clone());
            sleep_prevention::spawn(
                app_state,
                app.state::<Arc<sleep_prevention::SleepBlocker>>().inner().clone(),
            )?;
            background_mode::tray::desktop::sync(app.handle());

            // Ensure main window exists — if tauri.conf.json windows[] is
            // empty (accidental edit, merge conflict), create it programmatically
            // so the app doesn't start as a headless dock icon.
            if app.get_webview_window("main").is_none() {
                tracing::warn!("Main window missing from config — creating programmatically");
                let builder = tauri::WebviewWindowBuilder::new(
                    app.handle(),
                    "main",
                    tauri::WebviewUrl::App("index.html".into()),
                )
                .title("TUICommander")
                .inner_size(1200.0, 800.0)
                .min_inner_size(800.0, 600.0)
                .decorations(true)
                .resizable(true);
                // hidden_title / title_bar_style are macOS-only builder methods.
                #[cfg(target_os = "macos")]
                let builder = builder
                    .hidden_title(true)
                    .title_bar_style(tauri::TitleBarStyle::Overlay);
                themes::window_background::configure(builder, startup_background).build()?;
            }

            // Seed and track main-window geometry for our own persistence — see
            // window_geometry.rs for why this bypasses tauri-plugin-window-state's
            // SIZE flag (the plugin still owns every other window).
            if let Some(window) = app.get_webview_window("main") {
                let outer_size = window.outer_size().unwrap_or_default();
                let outer_pos = window.outer_position().unwrap_or_default();
                let maximized = window.is_maximized().unwrap_or(false);
                let fullscreen = window.is_fullscreen().unwrap_or(false);
                app_state.window_geometry.set_maximized(maximized);
                app_state.window_geometry.set_fullscreen(fullscreen);
                app_state
                    .window_geometry
                    .record_size(outer_size.width, outer_size.height);
                app_state
                    .window_geometry
                    .record_position(outer_pos.x, outer_pos.y);
                // The seed above is the window's geometry at startup, not a
                // user-driven change — it must not force an immediate write.
                app_state.window_geometry.take_if_dirty();

                let geometry_handle = app.handle().clone();
                let geometry_state = Arc::clone(app_state);
                window.on_window_event(move |event| match event {
                    tauri::WindowEvent::Resized(size) => {
                        // Re-fetch the window rather than capturing it directly —
                        // is_maximized()/is_fullscreen() need a live handle, and
                        // AppHandle (unlike WebviewWindow) is cheaply Clone.
                        let Some(w) = geometry_handle.get_webview_window("main") else {
                            return;
                        };
                        let maximized = w.is_maximized().unwrap_or(false);
                        let fullscreen = w.is_fullscreen().unwrap_or(false);
                        geometry_state.window_geometry.set_maximized(maximized);
                        geometry_state.window_geometry.set_fullscreen(fullscreen);
                        geometry_state
                            .window_geometry
                            .record_size(size.width, size.height);
                    }
                    tauri::WindowEvent::Moved(pos) => {
                        // Re-derive maximized/fullscreen here too, same as
                        // Resized — a WM can emit Moved without a paired
                        // Resized when a maximized/fullscreen window changes
                        // monitor, and record_position must not act on a
                        // stale cached flag from before that transition.
                        let Some(w) = geometry_handle.get_webview_window("main") else {
                            return;
                        };
                        let maximized = w.is_maximized().unwrap_or(false);
                        let fullscreen = w.is_fullscreen().unwrap_or(false);
                        geometry_state.window_geometry.set_maximized(maximized);
                        geometry_state.window_geometry.set_fullscreen(fullscreen);
                        geometry_state.window_geometry.record_position(pos.x, pos.y);
                    }
                    _ => {}
                });

                // Periodic flush: writes only when the setting is on AND the
                // tracker is actually dirty, so an idle app never rewrites the
                // file. Final flush happens at RunEvent::Exit regardless of the
                // interval's phase.
                let flush_state = Arc::clone(app_state);
                tauri::async_runtime::spawn(async move {
                    let mut interval = tokio::time::interval(std::time::Duration::from_secs(2));
                    loop {
                        interval.tick().await;
                        if !flush_state.config.read().restore_window_geometry {
                            continue;
                        }
                        if let Some(geometry) = flush_state.window_geometry.take_if_dirty()
                            && let Err(e) = window_geometry::save("main", geometry)
                        {
                            tracing::warn!("Failed to save window geometry: {e}");
                        }
                    }
                });
            }

            // Periodic terminal-scrollback capture (mirrors the frontend's own
            // 30s savedTerminals snapshot timer in useAppInit.ts). Entirely a
            // no-op — one config-flag read, no allocation — while
            // restore_scrollback is off, which is the default.
            {
                let scrollback_state = Arc::clone(app_state);
                tauri::async_runtime::spawn(async move {
                    let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
                    loop {
                        interval.tick().await;
                        scrollback_store::sweep_all(&scrollback_state);
                    }
                });
            }
            // Drop scrollback files nobody has touched in a week — the backstop
            // against the directory growing forever from tabs closed without an
            // explicit clear. One pass at startup is enough; this is hygiene, not
            // a live constraint.
            scrollback_store::prune(std::time::Duration::from_secs(7 * 24 * 3600));

            #[cfg(feature = "desktop")]
            {
                #[cfg(feature = "dictation")]
                let input_plan = {
                    let dictation_state = app.state::<dictation::DictationState>();
                    dictation_state.claim_ownership(&config::config_dir());
                    dictation::ownership::GlobalInputPlan::for_ownership(dictation_state.is_owner())
                };
                #[cfg(feature = "dictation")]
                let restore_hotkey = input_plan.restore_hotkey;
                #[cfg(not(feature = "dictation"))]
                let restore_hotkey = {
                    let ownership = input_ownership::Ownership::acquire(&config::config_dir());
                    let is_owner = ownership.is_owner();
                    tracing::info!(source = "dictation", path = %ownership.path().display(), owner = is_owner, "Global input ownership");
                    app.manage(ownership);
                    is_owner
                };

                // The same config-directory lock guards global shortcuts with or without voice.
                if let Err(e) = global_hotkey::init(app.handle()) {
                    tracing::warn!(source = "global-hotkey", "Failed to init plugin: {e}");
                } else if restore_hotkey {
                    global_hotkey::restore_from_config(app.handle());
                }

                // StreamDock M18 macropad — same "apply_config is the single
                // entry point for both startup and a later toggle" pattern
                // as global_hotkey above. Spawned, not awaited: attaching
                // involves a hot-plug wait plus a USB connect and must never
                // block app startup.
                {
                    let streamdock_state = Arc::clone(app_state);
                    tauri::async_runtime::spawn(async move {
                        streamdock_state
                            .streamdock
                            .apply_config(&streamdock_state)
                            .await;
                    });
                }

                #[cfg(feature = "dictation")]
                {
                    // Install Fn/Globe key monitor for push-to-talk dictation
                    if input_plan.install_fn_monitor {
                        dictation::fn_key_monitor::install(app.handle().clone());
                    }
                    dictation::spawn_idle_unload_sweeper(app.handle().clone());
                    // Before any conversation can be armed: a speaker built without
                    // this one reports its replies to nobody but a poller.
                    dictation::commands::install_utterance_observer(app.handle());
                }
            }

            #[cfg(feature = "desktop")]
            {
                // Install the native key monitor (macOS swallows Ctrl+Tab and F13-F20
                // before JS/WKWebView ever sees them)
                native_keys::install(app.handle().clone());

                // Disable macOS press-and-hold accent popup so held keys repeat
                // in the terminal's hidden input (vim j/l/i — issue #79)
                press_and_hold::disable();

                // An occluded window must not nap the backend: PTYs, the local
                // API and the heartbeat share this process (story 1638-c94c).
                app_nap::disable();
            }

            // Themes are seeded before window creation so the first paint uses
            // the saved theme. Start hot reload after the AppHandle is available.
            themes::start_theme_watcher(config::config_dir().join("themes"), app_state);

            // Former built-ins are seeded once as ordinary uninstallable plugins.
            // Seed before the watcher starts so startup does not emit redundant
            // hot-reload events for packages the frontend has not loaded yet.
            if let Err(e) = plugins::seed_externalized_builtin_plugins(&config::config_dir()) {
                tracing::warn!(
                    source = "plugins",
                    "Failed to seed externalized plugins: {e}"
                );
            }

            // Start plugin directory watcher for hot-reload
            plugins::start_plugin_watcher(app.handle());
            custom_mods::start_watcher(app_state);

            // Auto-start repo watchers for known repositories.
            // Uses raw notify::RecommendedWatcher — registration is instant on
            // macOS (FSEvents) and Windows (ReadDirectoryChangesW). On Linux
            // (inotify) notify emulates recursion with a per-directory walk, so
            // registration is not free there (see issue #82 / repo_watcher.rs).
            let repos_json = config::load_repositories();
            let known_repo_paths = boot_repo_paths(&repos_json);
            for repo_path in &known_repo_paths {
                if let Err(e) = repo_watcher::start_watching(repo_path, app_state) {
                    app_logger::log_via_state(
                        app_state,
                        "warn",
                        "app",
                        &format!("[RepoWatcher] Failed to watch {repo_path}: {e}"),
                    );
                }
            }

            // Auto-update CLI binary if installed
            #[cfg(feature = "desktop")]
            tauri::async_runtime::spawn(async {
                if let Err(error) = tokio::task::spawn_blocking(tuic_cli::auto_update_cli).await {
                    tracing::warn!(source = "tuic_cli", "CLI auto-update task failed: {error}");
                }
                // After the update: probe what is installed now, so a copy the kernel
                // kills on exec is replaced before the next MCP session needs it.
                if let Err(error) = tokio::task::spawn_blocking(exec_probe::heal_startup).await {
                    tracing::warn!(source = "exec_probe", "exec-probe task failed: {error}");
                }
            });

            // Finish GitHub token resolution now the window exists. Boot only
            // took the env vars; the keychain/`gh` part of the chain runs here,
            // off the window path and under its own timeout.
            crate::github_auth::spawn_deferred_token_resolution(Arc::clone(app_state));

            // Refresh the tuic-hook stable copy hook commands are written
            // against, and re-install any agent's hooks that have drifted
            // from the current map (e.g. this app version fixed the `jq`
            // dependency) — without this, an existing user who already
            // toggled hook instrumentation on keeps the old shell-script
            // hooks indefinitely, since nothing else re-triggers install.
            #[cfg(feature = "desktop")]
            {
                hook_binary::ensure_current();
                agent_hook_commands::reinstall_outdated_hooks();
            }

            // Pre-warm content indices per the `index_strategy` setting. The
            // global semaphore in AppState (capacity 1) serialises the builds.
            let repos_to_warm = repos_to_prewarm(
                known_repo_paths,
                repos_json
                    .get("activeRepoPath")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_owned()),
                &index_strategy,
            );
            if !repos_to_warm.is_empty() {
                let state_for_prewarm = Arc::clone(app_state);
                tauri::async_runtime::spawn(prewarm_content_indices(
                    state_for_prewarm,
                    repos_to_warm,
                ));
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            background_mode::desktop::request_quit,
            background_mode::desktop::resolve_close,
            background_mode::desktop::ack_background_snapshot,
            telegram::settings::telegram_settings,
            telegram::settings::telegram_setup,
            generators::generate_value,
            native_dialog::pick_path,
            native_clipboard::write_clipboard_text,
            native_clipboard::read_clipboard_text,
            native_drag::start_native_drag,
            remote_connection::list_remote_connections,
            remote_connection::save_remote_connection,
            remote_connection::delete_remote_connection,
            remote_connection::set_remote_connection_password,
            remote_connection::set_remote_connection_relay_pairing,
            remote_connection::remote_connection_password_exists,
            remote_connection::fetch_remote_connection_token,
            remote_runtime::connect_remote_connection,
            remote_runtime::disconnect_remote_connection,
            ssh_provision::plan_ssh_daemon_provision,
            ssh_provision::start_ssh_daemon,
            ssh_provision::stop_ssh_daemon,
            ssh_provision::configure_ssh_daemon_password,
            remote_runtime::remote_connection_statuses,
            remote_update::prepare_remote_update,
            remote_update::update_and_restart_remote,
            remote_deploy::service::install_remote_daemon,
            remote_deploy::service::uninstall_remote_daemon,
            connection_test::test_connection,
            direct_proxy::probe_direct_tls_connection,
            open_secondary_window,
            default_app::open_default_app,
            native_notification::show_native_notification,
            panel_window::open_panel_window,
            panel_window::focus_panel_window,
            panel_window::close_panel_window,
            panel_window::focus_main_window,
            scrollback_store::clear_saved_scrollback,
            pty::create_pty,
            pty::create_pty_with_worktree,
            pty::list_worktrees,
            pty::force_retry_provider_recovery_command,
            pty::write_pty,
            pty::write_pty_parts,
            pty::get_input_buffer_content,
            pty::send_agent_input_if_empty,
            pty::resize_pty,
            pty::set_ansi_colors,
            pty::pause_pty,
            pty::resume_pty,
            pty::get_last_prompt,
            prompt_receipt::get_prompt_receipt,
            pty::get_shell_state,
            pty::get_session_shell_family,
            pty::close_pty,
            worktree::get_worktrees_dir,
            git::get_repo_info,
            git::get_remote_url,
            work_items::provider_bridge::work_item_provider_bridge,
            workitem_links::get_git_remotes,
            workitem_links::list_workitem_links,
            workitem_links::link_workitem,
            workitem_links::unlink_workitem,
            git::get_git_diff,
            git::get_diff_stats,
            git::get_changed_files,
            git::get_file_diff,
            git::get_gutter_changes,
            git::get_recent_commits,
            session_review::list_review_sessions,
            session_review::get_session_review,
            session_review::revert_session_step,
            session_review::revert_file_to_session_start,
            session_review_watcher::watch_session_review,
            session_review_watcher::unwatch_session_review,
            list_markdown_files,
            read_file,
            read_editor_file,
            read_external_file,
            read_editor_file_external,
            read_editor_file_page,
            read_editor_file_external_page,
            write_external_file,
            github::get_github_status,
            pty::get_orchestrator_stats,
            pty::get_session_metrics,
            pty::can_spawn_session,
            pty::list_active_sessions,
            pty::enqueue_agent_command,
            pty::clear_queued_agent_commands,
            pty::list_queued_agent_commands,
            pty::remove_queued_agent_command,
            pty::send_queued_agent_command_now,
            pty::get_process_stats,
            pty::subscribe_terminal_grid,
            pty::unsubscribe_terminal_grid,
            pty::terminal_request_frame,
            pty::ack_terminal_frame,
            frontend_liveness::frontend_heartbeat,
            frame_workload::save_frame_workload,
            pty::terminal_exit_alt_screen,
            pty::terminal_scroll,
            pty::terminal_scroll_to_offset,
            pty::terminal_scroll_to_anchor,
            pty::terminal_styled_rows,
            pty::terminal_scroll_to,
            pty::terminal_scroll_info,
            pty::terminal_search,
            pty::terminal_search_buffer,
            pty::terminal_get_row_text,
            pty::terminal_get_logical_line,
            pty::terminal_get_selection_text,
            pty::terminal_get_lines,
            pty::terminal_get_cursor_line,
            pty::terminal_hyperlink_span,
            pty::terminal_image_ref_at,
            pty::terminal_image_bytes,
            pty::terminal_image_meta,
            pty::terminal_image_placements,
            pty::set_session_visible,
            pty::focus_session,
            pty::run_ui_action,
            streamdock::tauri_commands::streamdock_status,
            streamdock::tauri_commands::streamdock_list_devices,
            pty::set_session_name,
            ai_chat_selection::ai_chat_selection,
            ai_chat_selection::select_ai_chat_conversation,
            open_markdown_tabs::sync_open_markdown_tabs,
            open_markdown_tabs::list_open_markdown_tabs,
            pty::set_session_accent_color,
            pty::get_session_foreground_process,
            pty::get_session_leaf_pid,
            pty::has_foreground_process,
            pty::explain_session_state,
            pty_capture::get_pty_capture,
            pty_capture::set_pty_capture,
            secrets::set_terminal_literal_reads,
            load_config,
            save_config,
            themes::list_themes,
            mdkb_commands::mdkb_outline,
            mdkb_commands::mdkb_goto_definition,
            mdkb_commands::mdkb_references,
            mdkb_commands::mdkb_code_find,
            mdkb_commands::mdkb_status,
            mdkb_commands::install_mdkb,
            mdkb_commands::uninstall_mdkb,
            ego_install::install_ego,
            hash_password,
            agent::open_in_app,
            agent::open_in_custom,
            agent::detect_claude_binary,
            agent::detect_agent_binary,
            agent_hook_launch::prepare_agent_launch_args,
            agent::detect_all_agent_binaries,
            agent::spawn_agent,
            mcp_http::launch_transaction::managed_agent_launch,
            agent_session::discover_agent_session,
            agent_session::verify_agent_session,
            agent_session::claude_project_dir,
            safe_worktrees::safe_worktrees,
            safe_worktrees::remove_safe_worktrees,
            worktree::remove_worktree,
            worktree::check_worktree_dirty,
            worktree::get_workspace_lifecycle,
            worktree::delete_local_branch,
            agent::detect_installed_ides,
            worktree::create_worktree,
            git::rename_branch,
            git::create_branch,
            git::get_branch_base,
            git::update_from_base,
            git::delete_branch,
            worktree::get_worktree_paths,
            git::get_git_branches,
            git::get_branches_detail,
            git::get_recent_branches,
            git::get_merged_branches,
            git::get_repo_summary,
            git::get_repo_structure,
            git::get_repo_diff_stats,
            git::check_is_main_branch,
            git::get_initials,
            git::run_git_command,
            git::get_working_tree_status,
            git::git_stage_files,
            git::git_unstage_files,
            git::git_discard_files,
            git::git_apply_reverse_patch,
            git::git_commit,
            git::get_commit_log,
            git::get_stash_list,
            git::git_stash_apply,
            git::git_stash_pop,
            git::git_stash_drop,
            git::git_stash_show,
            git::git_stash_facts,
            git::git_stash_check_drop,
            git::get_file_history,
            git::get_file_blame,
            github::get_github_viewer_login,
            github::get_ci_checks,
            github::get_pr_review_threads,
            github::get_repo_pr_statuses,
            github::get_all_pr_statuses,
            github::merge_pr_via_github,
            github::get_pr_diff,
            github::approve_pr,
            github::update_pr_branch,
            github::close_pr,
            github::create_pr,
            github::create_issue,
            github::post_pr_review,
            github_pr_action_commands::get_pr_action_state,
            github_pr_action_commands::set_pr_auto_merge,
            github_pr_action_commands::set_pr_merge_queue,
            github_pr_action_commands::merge_or_enqueue_pr,
            github_pr_action_commands::rerun_failed_pr_jobs,
            github_review_threads::get_pr_line_threads,
            pr_open_threads::get_pr_open_threads,
            github_review_threads::get_pr_thread_comments,
            github_review_threads::set_pr_thread_resolved,
            github_review_threads::reply_pr_thread,
            github_review_threads::submit_pr_draft_review,
            work_item_visits::visit_work_item,
            bots::create_bot,
            bots::get_bot,
            bots::suggest_bot_notes_folder,
            bots::bot_workspace,
            bots::bot_cutover,
            bots::bot_hand,
            bots::list_bots,
            bots::bot_request,
            bots::bot_question,
            bots::update_bot,
            bots::delete_bot,
            bots::bot_session,
            bots::bot_submit,
            bots::bot_rotate,
            bots::bot_pause,
            bots::bot_stop_children,
            bots::bot_history,
            bots::bot_mark_read,
            review_suggestion::apply_review_suggestion,
            review_suggestion::pr_thread_agent_prompt,
            pr_conversation::pr_conversation_view,
            pr_conversation::toggle_pr_comment_checkbox,
            timeline::api::timeline_list,
            timeline::api::timeline_record,
            timeline::api::timeline_acknowledge,
            github::get_merged_prs,
            pr_review::run_pr_review,
            changelog::generate_changelog,
            improvement_scan::run_improvement_scan,
            improvement_scan::create_issue_from_proposal,
            conflict_assist::start_conflict_assist,
            github::fetch_ci_failure_logs,
            circleci::circleci_token_status,
            circleci::circleci_set_token,
            circleci::circleci_delete_token,
            github::get_all_issues,
            github::get_issue_detail,
            github::close_issue,
            github::reopen_issue,
            github_poller::github_start_polling,
            github_poller::github_stop_polling,
            github_poller::github_set_visibility,
            github_poller::github_poll_repo,
            github_poller::github_update_paths,
            github_poller::github_set_issue_filter,
            github_poller::github_set_pr_hide_drafts,
            github_auth::github_start_login,
            github_auth::github_poll_login,
            github_auth::github_poll_add_account,
            github_auth::github_logout,
            github_auth::github_disconnect,
            github_auth::github_diagnostics,
            github_auth::github_auth_status,
            accounts::account_action,
            secrets::account_sink::account_secret_form,
            github_account::github_remove_account,
            github_account::github_bind_repo,
            github_account::github_unbind_repo,
            github_account::github_resolve_repo,
            github_account::github_resolve_repos,
            github_account::github_list_accounts,
            github_account::github_list_bindings,
            worktree::generate_worktree_name_cmd,
            worktree::generate_clone_branch_name_cmd,
            worktree::merge_and_archive_worktree,
            worktree::finalize_merged_worktree,
            worktree_policy::post_merge_cleanup,
            worktree_policy::workspace_cleanup_keep,
            archived_worktrees::list_archived_worktrees,
            archived_worktrees::remove_archived_worktrees,
            worktree::list_local_branches,
            worktree::list_base_ref_options,
            worktree::switch_branch,
            worktree::checkout_remote_branch,
            worktree::detect_orphan_worktrees,
            worktree::assess_orphan_cleanup,
            worktree::begin_orphan_cleanup,
            worktree::pending_orphan_cleanup_answer,
            worktree::clear_orphan_cleanup,
            worktree::remove_orphan_worktree,
            worktree::resolve_worktree_diagnostic_cmd,
            worktree::resolve_detached_worktree_cmd,
            worktree::run_setup_script,
            clear_caches,
            clear_repo_caches,
            report_progress_event,
            progress_list,
            progress_reply,
            progress_projects,
            progress_recent,
            progress_delete,
            progress_mark_viewed,
            progress_flow,
            progress_flow_detail,
            chat_view_snapshot,
            discussion_ask,
            discussion_follow_up,
            discussion_get,
            discussion_cancel,
            chat_view_full_text,
            boss_attention,
            answer_outside_request,
            story_action_command,
            story_capabilities,
            automation_action,
            workflow_neutral_action,
            get_local_ip,
            get_local_ips,
            updater::check_update_channel,
            update_install::install_app_update,
            get_mcp_status,
            get_mcp_audit,
            get_mcp_usage,
            deep_link_mcp_call,
            get_connect_url,
            regenerate_session_token,
            get_tailscale_status,
            recheck_tailscale_status,
            get_self_signed_cert_status,
            regenerate_self_signed_cert,
            get_relay_status,
            #[cfg(feature = "dictation")]
            dictation::commands::get_dictation_status,
            #[cfg(feature = "dictation")]
            dictation::commands::get_model_info,
            #[cfg(feature = "dictation")]
            dictation::commands::download_whisper_model,
            #[cfg(feature = "dictation")]
            dictation::commands::delete_whisper_model,
            #[cfg(feature = "dictation")]
            dictation::commands::get_speech_assets,
            #[cfg(feature = "dictation")]
            dictation::commands::download_speech_asset,
            #[cfg(feature = "dictation")]
            dictation::commands::cancel_speech_download,
            #[cfg(feature = "dictation")]
            dictation::commands::delete_speech_asset,
            #[cfg(feature = "dictation")]
            dictation::commands::get_speech_voices,
            #[cfg(feature = "dictation")]
            dictation::commands::get_edge_voices,
            #[cfg(feature = "dictation")]
            dictation::commands::import_speech_voice,
            #[cfg(feature = "dictation")]
            dictation::commands::delete_speech_voice,
            #[cfg(feature = "dictation")]
            dictation::commands::preview_speech_voice,
            #[cfg(feature = "dictation")]
            dictation::commands::speak_reply,
            #[cfg(feature = "dictation")]
            dictation::commands::stop_speech,
            #[cfg(feature = "dictation")]
            dictation::commands::pause_speech,
            #[cfg(feature = "dictation")]
            dictation::commands::resume_speech,
            #[cfg(feature = "dictation")]
            dictation::commands::get_speech_status,
            #[cfg(feature = "dictation")]
            dictation::commands::start_dictation,
            #[cfg(feature = "dictation")]
            dictation::commands::stop_dictation_and_transcribe,
            #[cfg(feature = "dictation")]
            dictation::commands::get_correction_map,
            #[cfg(feature = "dictation")]
            dictation::commands::set_correction_map,
            #[cfg(feature = "dictation")]
            dictation::commands::list_audio_devices,
            #[cfg(feature = "dictation")]
            dictation::commands::inject_text,
            #[cfg(feature = "dictation")]
            dictation::commands::get_dictation_config,
            #[cfg(feature = "dictation")]
            dictation::commands::get_hands_free_default_notice,
            #[cfg(feature = "dictation")]
            dictation::commands::set_dictation_config,
            #[cfg(feature = "dictation")]
            dictation::commands::check_microphone_permission,
            #[cfg(feature = "dictation")]
            dictation::commands::open_microphone_settings,
            #[cfg(feature = "dictation")]
            dictation::commands::arm_hands_free_dictation,
            #[cfg(feature = "dictation")]
            dictation::commands::disarm_hands_free_dictation,
            #[cfg(feature = "dictation")]
            dictation::commands::get_hands_free_status,
            #[cfg(feature = "dictation")]
            dictation::commands::get_voice_targets,
            global_hotkey::set_global_hotkey,
            boot_commands::load_notification_config_async,
            settings::legacy::save_notification_config,
            boot_commands::load_ui_prefs_async,
            settings::legacy::save_ui_prefs,
            boot_commands::load_repo_settings_async,
            settings::legacy::save_repo_settings,
            config::set_branch_label,
            config::load_repo_local_config,
            config::save_repo_local_config,
            mcp_upstream_config::load_mcp_upstreams,
            mcp_upstream_config::save_mcp_upstreams,
            mcp_upstream_config::set_project_mcp_upstreams,
            mcp_upstream_config::reconnect_mcp_upstream,
            mcp_upstream_config::get_mcp_upstream_status,
            mcp_upstream_credentials::commands::save_mcp_upstream_credential,
            mcp_upstream_credentials::commands::delete_mcp_upstream_credential,
            mcp_oauth::commands::start_mcp_upstream_oauth,
            mcp_oauth::commands::mcp_oauth_callback,
            mcp_oauth::commands::cancel_mcp_upstream_oauth,
            config::check_has_custom_settings,
            boot_commands::load_repo_defaults_async,
            settings::legacy::save_repo_defaults,
            boot_commands::load_repositories_async,
            config::save_repositories,
            config::list_stale_temp_repository_candidates,
            config::repair_stale_temp_repositories,
            config::load_pane_layout,
            settings::legacy::save_pane_layout,
            boot_commands::load_prompt_library_async,
            settings::legacy::save_prompt_library,
            boot_commands::load_notes_async,
            save_notes,
            config::save_note_image,
            config::delete_note_assets,
            config::delete_note_assets_batch,
            config::get_note_images_dir,
            config::get_scratchpad_path,
            boot_commands::load_activity_async,
            config::save_activity,
            boot_commands::load_keybindings_async,
            settings::legacy::save_keybindings,
            boot_commands::load_agents_config_async,
            config::list_agent_run_configs,
            settings::legacy::save_agents_config,
            config::get_config_defaults,
            agent_hook_commands::set_agent_hook_instrumentation,
            agent_hook_commands::get_agent_hook_state,
            agent_hook_commands::get_agent_native_status_signals,
            agent_hook_commands::set_agent_native_status_signals,
            agent_hook_commands::get_agent_wrap_user_function,
            agent_hook_commands::set_agent_wrap_user_function,
            agent_mcp::get_agent_mcp_status,
            agent_mcp::install_agent_mcp,
            agent_mcp::remove_agent_mcp,
            agent_mcp::list_installed_mcp_integrations,
            agent_mcp::remove_all_mcp_integrations,
            agent_mcp::get_agent_config_path,
            agent_mcp::get_mcp_bridge_info,
            prompt::extract_prompt_variables,
            prompt::process_prompt_content,
            prompt::process_prompt_content_shell_safe,
            prompt::resolve_context_variables,
            prompt::resolve_prompt_variables,
            smart_prompt::execute_headless_prompt,
            smart_prompt::execute_shell_script,
            repo_watcher::start_repo_watcher,
            repo_watcher::stop_repo_watcher,
            repo_watcher::set_hot_repos,
            dir_watcher::start_dir_watcher,
            dir_watcher::stop_dir_watcher,
            sleep_prevention::block_sleep,
            sleep_prevention::unblock_sleep,
            fs::resolve_terminal_path,
            fs::resolve_terminal_paths,
            fs::resolve_markdown_link,
            fs::list_directory,
            fs::get_home_directory,
            fs::stat_path,
            fs::search_files,
            fs::warm_content_index,
            fs::search_content,
            fs::search_content_all,
            fs::fs_read_file,
            work_items::start_work_prompt::build_start_work_prompt,
            work_items::local_query::project_work_items,
            work_items::notices::compare_work_item_comments,
            fs::write_file,
            fs::write_file_if_unchanged,
            markdown_review::markdown_review_changed_lines,
            fs::create_file,
            fs::create_directory,
            fs::delete_path,
            fs::rename_path,
            fs::copy_path,
            fs::copy_path_abs,
            fs::move_path_abs,
            fs::fs_transfer_paths,
            remote_transfer::fs_transfer_remote_paths,
            fs::add_to_gitignore,
            custom_mods::ipc::list_custom_mods,
            custom_mods::ipc::read_custom_mod,
            custom_mods::ipc::review_custom_mod,
            custom_mods::ipc::set_custom_mod_enabled,
            custom_mods::ipc::request_custom_mod_approval,
            custom_mods::ipc::report_custom_mod_status,
            plugins::list_user_plugins,
            plugins::get_plugin_readme_path,
            plugins::read_plugin_data,
            plugins::write_plugin_data,
            plugins::delete_plugin_data,
            plugins::install_plugin_from_zip,
            plugins::install_plugin_from_folder,
            plugins::install_plugin_from_url,
            plugins::uninstall_plugin,
            plugins::register_loaded_plugin,
            plugin_settings::plugin_settings_action,
            settings::api::settings_action,
            plugins::unregister_loaded_plugin,
            plugins::set_plugin_output_watchers,
            plugin_fs::plugin_read_file,
            plugin_fs::plugin_read_files,
            plugin_fs::plugin_read_file_base64,
            plugin_fs::range::plugin_file_size,
            plugin_fs::range::plugin_read_file_range,
            plugin_fs::plugin_write_file_base64,
            plugin_fs::plugin_list_directory,
            plugin_fs::plugin_read_file_tail,
            plugin_fs::plugin_write_file,
            plugin_fs::plugin_rename_path,
            plugin_fs::plugin_watch_path,
            plugin_fs::plugin_unwatch,
            plugin_fs::scan_build_artifacts,
            plugin_fs::delete_build_artifact,
            plugin_fs::trim_build_artifact,
            plugin_http::plugin_http_fetch,
            plugin_http::plugin_http_cancel,
            plugin_github::plugin_github_action,
            plugin_pty::plugin_read_session_output,
            plugin_exec::plugin_exec_cli,
            plugin_credentials::plugin_read_credential,
            registry::fetch_plugin_registry,
            provider_gateway::stats::provider_gateway_stats,
            provider_quota_transport::get_provider_quotas,
            provider_quota_transport::get_session_quota_binding,
            provider_quota_transport::refresh_provider_quota,
            claude_usage::get_claude_usage_api,
            claude_usage::get_claude_usage_timeline,
            claude_usage::get_claude_session_stats,
            claude_usage::get_claude_project_list,
            session_usage::get_session_usage,
            codex_usage::get_codex_usage_api,
            codex_usage::get_codex_usage_stats,
            grok_usage::get_grok_usage_api,
            terminal_grid_commands::set_terminal_theme_colors,
            screenshot_response,
            secrets::forms::secret_form_bootstrap,
            secrets::forms::secret_form_submit,
            mcp_confirm_response,
            mcp_http::suspended_routes::suspended_session_action,
            mcp_http::suspended_routes::resume_session,
            agent_wrap_prompt_response,
            app_logger::push_log,
            app_logger::get_logs,
            app_logger::clear_logs,
            notification_sound::play_notification_sound,
            notification_sound::list_audio_output_devices,
            git::get_commit_graph,
            tuic_cli::get_cli_status,
            tuic_cli::install_cli,
            tuic_cli::uninstall_cli,
            tuic_cli::dismiss_cli_prompt,
            tuic_cli::get_last_seen_version,
            tuic_cli::set_last_seen_version,
            finder_service::get_finder_service_status,
            finder_service::install_finder_service,
            finder_service::uninstall_finder_service,
            finder_service::dismiss_finder_service_prompt,
            tunnels::tauri_commands::list_tunnel_profiles,
            tunnels::tauri_commands::save_tunnel_profile,
            tunnels::tauri_commands::delete_tunnel_profile,
            tunnels::tauri_commands::start_tunnel,
            tunnels::tauri_commands::stop_tunnel,
            tunnels::tauri_commands::list_active_tunnels,
            tunnels::tauri_commands::get_tunnel_status,
            tunnels::tauri_commands::list_ssh_config_hosts,
            tunnels::tauri_commands::list_discovered_ssh_hosts,
            tunnels::tauri_commands::probe_discovered_ssh_host,
            tunnels::tauri_commands::probe_ssh_config_hosts,
            tunnels::tauri_commands::list_ssh_agent_keys,
            tunnels::tauri_commands::get_tunnel_audit,
            design_mode::tauri_commands::start_design_mode,
            design_mode::tauri_commands::stop_design_mode,
            design_mode::tauri_commands::reload_design_mode,
            design_mode::tauri_commands::navigate_design_mode,
            design_mode::tauri_commands::design_mode_browser_command,
            design_mode::tauri_commands::get_design_mode_status,
            browser::tauri_commands::browser_open,
            browser::tauri_commands::browser_close,
            browser::tauri_commands::browser_chrome_download,
            browser::tauri_commands::browser_resize,
            browser::tauri_commands::browser_input,
            browser::tauri_commands::browser_design,
            browser::tauri_commands::browser_drawn,
            browser::tauri_commands::browser_navigate,
            browser::tauri_commands::browser_stream,
            browser::tauri_commands::browser_unsubscribe,
            browser::tauri_commands::browser_file_chooser_reply,
            browser::tauri_commands::browser_set_agent_control,
            acp_commands::acp_workspace_root,
            acp_commands::acp_connect,
            acp_chat::acp_chat_open,
            acp_commands::acp_reconnect,
            acp_commands::acp_disconnect,
            acp_commands::acp_kill,
            acp_commands::acp_connection_snapshot,
            acp_commands::acp_subscribe,
            acp_commands::acp_session_new,
            acp_commands::acp_session_list,
            acp_commands::acp_session_load,
            acp_commands::acp_session_resume,
            acp_commands::acp_session_fork,
            acp_commands::acp_session_delete,
            acp_commands::acp_session_close,
            acp_commands::acp_session_prompt,
            acp_commands::acp_message_action,
            acp_commands::acp_message_reactions,
            acp_commands::acp_session_set_viewed_repo,
            acp_commands::acp_session_cancel,
            acp_commands::acp_tool_call_cancel,
            acp_commands::acp_session_set_config_option,
            acp_commands::acp_turn_pause,
            acp_commands::acp_turn_resume,
            acp_commands::acp_turn_retry_provider,
            acp_commands::acp_session_compact,
            acp_commands::acp_pending_interactions,
            acp_commands::acp_respond_permission,
            acp_commands::acp_respond_elicitation,
            acp_commands::acp_one_shot_prompt,
            acp_commands::acp_one_shot_prepare,
            acp_commands::acp_one_shot_cancel,
            story_generate_draft,
            ego_cli::ego_providers,
            ego_cli::usage::get_ego_usage,
            ego_cli::perimeter::ego_perimeter,
            ego_cli::perimeter::ego_set_perimeter_roots,
            ego_cli::perimeter::ego_set_perimeter_network,
            ego_cli::ego_set_default_model
        ])
        .build(context)
        .map(agent_test::without_launch_activation)
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            match &event {
                tauri::RunEvent::ExitRequested { code, api, .. } => {
                    if background_mode::prevent_exit(*code, background_mode::desktop::is_hidden(app_handle)) {
                        api.prevent_exit();
                    }
                }
                // `main` is denylisted from tauri-plugin-window-state (see its
                // registration above), so nothing else restores its geometry —
                // apply our own save before the ensure_window_visible safety net.
                // Must run at Ready, same as ensure_window_visible always has:
                // the window exists but hasn't necessarily settled into its
                // final on-screen geometry until the event loop is running.
                tauri::RunEvent::Ready => {
                    if let Some(window) = app_handle.get_webview_window("main") {
                        if agent_test::active() {
                            #[cfg(target_os = "macos")]
                            if let Err(error) = agent_test::present_without_focus(&window) {
                                tracing::warn!(%error, "Failed to present agent-test window");
                            }
                        } else {
                            if let Some(state) = app_handle.try_state::<Arc<AppState>>()
                                && state.config.read().restore_window_geometry
                                && let Some(saved) = window_geometry::load("main")
                            {
                                apply_window_geometry(&window, saved);
                            }
                            ensure_window_visible(&window);
                        }
                    }
                }
                // Dock-icon click (applicationShouldHandleReopen). macOS suppresses
                // the default un-minimize when ANY window is visible — and a detached
                // panel counts as visible, so the minimized main window would stay
                // hidden. Explicitly restore main on every reopen.
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { .. } => {
                    background_mode::desktop::leave_background(app_handle);
                }
                // Forward file-open events (macOS file associations) to the frontend
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Opened { urls } => {
                    let paths: Vec<String> = urls
                        .iter()
                        .filter_map(|u| {
                            if u.scheme() == "file" {
                                u.to_file_path()
                                    .ok()
                                    .map(|p| p.to_string_lossy().into_owned())
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !paths.is_empty() {
                        let _ = app_handle.emit("file-open", paths);
                    }
                }
                // Cleanly tear down the Whisper/GGML context before std::process::exit
                // triggers C++ static destructors. GGML's Metal backend uses
                // dispatch_async for GPU resource init — if that GCD thread is still
                // running when __cxa_finalize_ranges destroys the Metal device
                // singleton, ggml_metal_rsets_free aborts. shutdown() joins the
                // streaming thread (which holds an Arc<WhisperContext>), then drops
                // the transcriber while the process is still alive.
                tauri::RunEvent::Exit => {
                    app_handle.state::<native_clipboard::NativeClipboard>().clear();
                    workflows::shutdown_checks();
                    #[cfg(feature = "dictation")]
                    if let Some(dictation) = app_handle.try_state::<dictation::DictationState>() {
                        dictation.shutdown();
                    }
                    // Kill all SSH tunnel processes so ports are freed for restart.
                    // Waited (bounded by GRACEFUL_SHUTDOWN_TIMEOUT), not
                    // fire-and-forget: shutdown_all() only sends each
                    // supervisor a signal and returns immediately, and since
                    // this process is about to exit, nothing would otherwise
                    // be left running long enough to confirm the SSH child
                    // processes are actually gone before we do.
                    if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                        state.workflow_runtime.shutdown_gitlab_polling();
                        tauri::async_runtime::block_on(github_poller::shutdown_event_subscriptions(&state));
                        state.secrets.clear();
                        tauri::async_runtime::block_on(
                            state.tunnel_manager.shutdown_all_and_wait(),
                        );
                        if let Some(manager) = state.design_mode.get() {
                            tauri::async_runtime::block_on(manager.stop_all());
                        }
                        tauri::async_runtime::block_on(browser::shutdown_shared_bounded());
                        // End every ego AI Chat started: `std::process::exit`
                        // skips the destructors that would kill them.
                        tauri::async_runtime::block_on(state.acp.shutdown_all());
                        // Final geometry flush — the periodic task's 2s interval
                        // may not have ticked since the last resize/move.
                        if state.config.read().restore_window_geometry
                            && let Err(e) =
                                window_geometry::save("main", state.window_geometry.current())
                        {
                            tracing::warn!("Failed to save window geometry on exit: {e}");
                        }
                        // Final scrollback flush — the periodic task's 30s
                        // interval may not have ticked since the last output.
                        scrollback_store::sweep_all(state.inner());
                        // Best-effort, bounded: clears the panel and sends the
                        // device's own disconnect opcode before the process
                        // exits. Low stakes if it doesn't finish in time — a
                        // device left mid-shutdown just shows stale content
                        // until the next reconnect, not a stability risk — so
                        // this is a timeout, not something exit waits on
                        // indefinitely the way the Whisper GGML teardown above
                        // must.
                        shutdown_streamdock_bounded(state.streamdock.clone());
                    }
                    // Flush the last buffered log lines to disk before the
                    // process exits (story #672-c1a3) — the lines a shutdown
                    // bug needs most.
                    app_logger::flush_logs_on_exit();
                }
                _ => {}
            }
        });
}

/// Bounded StreamDock teardown for the exit handler, which runs outside the
/// async runtime. The timeout is built INSIDE the future: `tokio::time::timeout`
/// registers its timer at construction, so building it as `block_on`'s argument
/// panicked with "no reactor running" on every quit.
#[cfg(feature = "desktop")]
fn shutdown_streamdock_bounded(streamdock: Arc<streamdock::StreamDockManager>) {
    let _ = tauri::async_runtime::block_on(async move {
        tokio::time::timeout(std::time::Duration::from_millis(750), streamdock.shutdown()).await
    });
}

/// Build a connect URL for QR-code authentication.
/// Brackets IPv6 addresses for valid URL syntax.
fn build_connect_url(scheme: &str, host: &str, port: u16, token: &str) -> String {
    format!(
        "{}?token={token}",
        build_remote_base_url(scheme, host, port)
    )
}

fn build_remote_base_url(scheme: &str, host: &str, port: u16) -> String {
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    format!("{scheme}://{host}:{port}/")
}

/// Which boot root a background service runs under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BootRoot {
    Desktop,
    // Constructed only by the headless boot; the desktop build never names it.
    #[cfg_attr(feature = "desktop", allow(dead_code))]
    Daemon,
}

/// Which roots start a service. A service that one root must not run says so
/// here, as data, instead of in a comment next to one boot function.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunsOn {
    Both,
    DesktopOnly,
    DaemonOnly,
}

struct BackgroundService {
    name: &'static str,
    runs_on: RunsOn,
    start: fn(&Arc<AppState>),
}

const fn service(
    name: &'static str,
    runs_on: RunsOn,
    start: fn(&Arc<AppState>),
) -> BackgroundService {
    BackgroundService {
        name,
        runs_on,
        start,
    }
}

/// The one list of background services. Desktop boot (`spawn_background_tasks`)
/// and the `tuic-remote` daemon (`spawn_daemon_background_tasks`) both start
/// from it, so adding a service as `Both` starts it everywhere.
///
/// Not here on purpose: the worktree cleanup scheduler and GitLab polling. The
/// workflow runtime starts them once this process owns the profile lock, so a
/// standby process starts neither.
///
/// Not on the daemon on purpose: `sleep_prevention::spawn` (desktop setup owns
/// the machine's native power assertion; the daemon's lifetime is not a desktop
/// sleep policy).
const BACKGROUND_SERVICES: &[BackgroundService] = &[
    service("stories_ingest", RunsOn::Both, |_| stories::ingest::spawn()),
    service("gateway_maintenance", RunsOn::Both, |s| {
        s.gateway.spawn_maintenance()
    }),
    service("provider_gateway_signals", RunsOn::Both, |s| {
        provider_gateway::signals::spawn(s.clone())
    }),
    service(
        "workflow_runtime",
        RunsOn::Both,
        workflows::WorkflowRuntime::spawn,
    ),
    service("automation_runtime", RunsOn::Both, |s| {
        automations::runtime::AutomationRuntime::spawn(s)
    }),
    service("session_state_accumulator", RunsOn::Both, |s| {
        AppState::spawn_session_state_accumulator(s.clone())
    }),
    service("idle_close", RunsOn::Both, |s| idle_close::spawn(s.clone())),
    service("bot_sessions", RunsOn::Both, |s| {
        bots::runtime::spawn(s);
    }),
    // Strict-allowlist bus -> window forwarder (UpstreamStatusChanged only);
    // everything else is dual-emitted at its call site.
    // Not on the daemon: it forwards bus-only events to the desktop window; the
    // daemon has no window, and its remote clients already receive every bus
    // event over `/events` SSE.
    #[cfg(feature = "desktop")]
    service("desktop_event_bridge", RunsOn::DesktopOnly, |s| {
        AppState::spawn_desktop_event_bridge(s.clone())
    }),
    service("acp_notice_pump", RunsOn::Both, |s| {
        AppState::spawn_acp_notice_pump(s.clone());
    }),
    service("oauth_cleanup", RunsOn::Both, |s| {
        drop(
            s.mcp
                .oauth_flow_manager
                .spawn_cleanup_task(s.mcp.upstream_registry.clone()),
        )
    }),
    service("tool_search_index_updater", RunsOn::Both, |s| {
        mcp_http::mcp_transport::spawn_tool_search_index_updater(s.clone())
    }),
    service("tool_usage_updater", RunsOn::Both, |s| {
        mcp_http::tool_usage::spawn_updater(s.clone())
    }),
    service("provider_quota_transport", RunsOn::Both, |s| {
        provider_quota_transport::spawn(s.clone())
    }),
    service("provider_quota_scheduler", RunsOn::Both, |s| {
        provider_quota::spawn_scheduler(s.clone())
    }),
    service("pty_tombstone_sweeper", RunsOn::Both, |s| {
        pty::spawn_tombstone_sweeper(s.clone())
    }),
    service("content_index_updater", RunsOn::Both, |s| {
        content_index::spawn_content_index_updater(s.clone())
    }),
    service("discussion_capture", RunsOn::Both, |s| {
        discussion::capture::start(s.clone())
    }),
    // The daemon is precisely where nobody can watch a CPU spike happen.
    service("cpu_watchdog", RunsOn::Both, |s| {
        cpu_watchdog::spawn(s.clone())
    }),
    // Its own thread on purpose: probing the webview URL blocks on the event
    // loop, and the CPU watchdog must not be able to hang behind it. The
    // daemon has no WebView whose document can be lost.
    #[cfg(feature = "desktop")]
    service("webview_recovery", RunsOn::DesktopOnly, |s| {
        webview_recovery::spawn(s.clone())
    }),
    // The agents run here, so the argv/env snapshot session discovery reads is
    // this process's to keep: no snapshot, no resume after a restart.
    service("process_snapshot_refresher", RunsOn::DaemonOnly, |s| {
        pty::spawn_process_snapshot_refresher(s.clone())
    }),
    // A remote client reports tab visibility over `/sessions/{id}/visible`, so
    // parking an idle hidden session is as correct here as on the desktop.
    #[cfg(unix)]
    service("pty_standby_checker", RunsOn::DaemonOnly, |s| {
        pty::spawn_standby_checker(s.clone())
    }),
    service("upstream_health_checker", RunsOn::DaemonOnly, |s| {
        crate::mcp_proxy::registry::UpstreamRegistry::spawn_health_checker(Arc::clone(
            &s.mcp.upstream_registry,
        ))
    }),
    service("fabbrica_attention_poller", RunsOn::DaemonOnly, |s| {
        crate::fabbrica_attention::spawn_poller(s.clone())
    }),
    service(
        "acp_mcp_install",
        RunsOn::DaemonOnly,
        mcp_http::acp_mcp::install,
    ),
    service("telegram", RunsOn::Both, telegram::start),
    service("mcp_maintenance_sweep", RunsOn::DaemonOnly, |s| {
        mcp_http::spawn_maintenance_sweep(s)
    }),
];

fn start_background_services(
    services: &[BackgroundService],
    root: BootRoot,
    state: &Arc<AppState>,
) {
    for service in services {
        let runs = matches!(
            (service.runs_on, root),
            (RunsOn::Both, _)
                | (RunsOn::DesktopOnly, BootRoot::Desktop)
                | (RunsOn::DaemonOnly, BootRoot::Daemon)
        );
        if runs {
            tracing::debug!(service = service.name, "starting background service");
            (service.start)(state);
        }
    }
}

/// Spawn the background services the desktop runs.
fn spawn_background_tasks(state: &Arc<AppState>) {
    start_background_services(BACKGROUND_SERVICES, BootRoot::Desktop, state);
}

/// Whether a daemon already has Basic Auth credentials. Either half counts:
/// `--set-password-if-unset` must never overwrite (or complete) an existing
/// configuration, only fill an empty one.
#[cfg(any(not(feature = "desktop"), test))]
pub(crate) fn auth_credentials_configured(auth: &config::AuthConfig) -> bool {
    !auth.username.is_empty() || !auth.password_hash.is_empty()
}

/// What `--set-password-if-unset` prints (on stderr, exit 1) when the daemon
/// already has credentials. `ssh_provision` matches it to say "nothing was
/// changed" rather than report a failure it cannot explain.
pub const PASSWORD_ALREADY_CONFIGURED: &str =
    "credentials are already configured; refusing to overwrite them";

/// Interactive CLI to set username + password for headless auth.
/// Reads from stdin, hashes with bcrypt, writes to config.json.
#[cfg(not(feature = "desktop"))]
pub fn set_password_interactive() -> anyhow::Result<()> {
    set_password_from_stdin(false)
}

/// `tuic-remote --set-password-if-unset`: the same stdin interface, but it
/// refuses — before reading anything — when credentials already exist. This is
/// the only mode the desktop's SSH provisioning uses (`ssh_provision`), so an
/// existing password is never overwritten from the other end of a connection;
/// the check runs on the daemon's own config, not on what the client believes.
#[cfg(not(feature = "desktop"))]
pub fn set_password_if_unset_interactive() -> anyhow::Result<()> {
    set_password_from_stdin(true)
}

#[cfg(not(feature = "desktop"))]
fn set_password_from_stdin(only_if_unset: bool) -> anyhow::Result<()> {
    use std::io::{self, BufRead, Write};

    if only_if_unset && auth_credentials_configured(&config::load_app_config().services.auth) {
        anyhow::bail!(PASSWORD_ALREADY_CONFIGURED);
    }

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    print!("Username: ");
    stdout.flush()?;
    let mut username = String::new();
    stdin.lock().read_line(&mut username)?;
    let username = username.trim().to_string();
    if username.is_empty() {
        anyhow::bail!("Username cannot be empty");
    }

    print!("Password: ");
    stdout.flush()?;
    let mut password = String::new();
    stdin.lock().read_line(&mut password)?;
    let password = password.trim().to_string();
    if password.is_empty() {
        anyhow::bail!("Password cannot be empty");
    }

    let hash =
        bcrypt::hash(&password, 12).map_err(|e| anyhow::anyhow!("Failed to hash password: {e}"))?;

    let mut cfg = config::load_app_config();
    // Re-checked on the copy about to be written: stdin may have taken a while.
    if only_if_unset && auth_credentials_configured(&cfg.services.auth) {
        anyhow::bail!(PASSWORD_ALREADY_CONFIGURED);
    }
    cfg.services.auth.username = username.clone();
    cfg.services.auth.password_hash = hash;
    config::save_app_config(cfg).map_err(|e| anyhow::anyhow!(e))?;

    println!("Credentials saved for user \"{}\"", mask_username(&username));
    Ok(())
}

/// The username as `set_password_from_stdin` prints it: first character, then
/// `*` (two characters or fewer) or `…` and the last character. Character-
/// aware: byte slicing panicked on a multibyte first or last character —
/// AFTER the credentials were already saved, so the caller saw a failure for a
/// password that had in fact been set (Batch 32 review #5).
#[cfg_attr(feature = "desktop", allow(dead_code))]
fn mask_username(username: &str) -> String {
    let mut chars = username.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    match (username.chars().count(), chars.next_back()) {
        (count, Some(last)) if count > 2 => format!("{first}…{last}"),
        _ => format!("{first}*"),
    }
}

/// Background services the `tuic-remote` daemon runs: the same list as the
/// desktop, filtered by [`BootRoot::Daemon`].
#[cfg(not(feature = "desktop"))]
fn spawn_daemon_background_tasks(state: &Arc<AppState>) {
    start_background_services(BACKGROUND_SERVICES, BootRoot::Daemon, state);
}

#[cfg(any(not(feature = "desktop"), test))]
fn start_remote_repo_services(
    state: &Arc<AppState>,
    repos_json: &serde_json::Value,
    index_strategy: &str,
) -> Option<tokio::task::JoinHandle<()>> {
    // Watch and pre-warm the repos this machine holds. Cross-repo content search
    // never starts a build of its own, so without this the daemon answers every
    // such query with "pending" for as long as it runs.
    let known_repo_paths = boot_repo_paths(repos_json);
    for repo_path in &known_repo_paths {
        if let Err(e) = repo_watcher::start_watching(repo_path, state) {
            tracing::warn!(source = "remote", repo = %repo_path, "Failed to watch repo: {e}");
        }
    }
    let repos_to_warm = repos_to_prewarm(
        known_repo_paths,
        repos_json
            .get("activeRepoPath")
            .and_then(|v| v.as_str())
            .map(|s| s.to_owned()),
        index_strategy,
    );
    if !repos_to_warm.is_empty() {
        Some(tokio::spawn(prewarm_content_indices(
            state.clone(),
            repos_to_warm,
        )))
    } else {
        None
    }
}

/// Runtime options for the standalone remote daemon.
pub struct RemoteOptions {
    /// TCP port exposed by the daemon.
    pub port: u16,
    /// IP address the daemon binds.
    pub bind: std::net::IpAddr,
    /// Idle lifetime in seconds, or no automatic expiry.
    pub survive_secs: Option<u64>,
    /// Whether startup writes MCP configuration for local agents.
    pub agent_configs: bool,
    /// Exit with failure after an update so the installed service restarts us.
    pub supervised: bool,
    /// Allow the old process a short grace period to release its TCP port.
    pub wait_for_restart: bool,
    /// Run the automation scheduler and event intake. Off for a worker whose
    /// work arrives only through assigned workflow runs.
    pub automations: bool,
    /// Suppress local workflow source starts without disabling assigned runs.
    pub workflow_triggers: bool,
    /// Node-installed Unix credential socket; present only on factory workers.
    pub factory_credentials_socket: Option<std::path::PathBuf>,
    pairing_token: Option<String>,
}

/// Select a mounted, read-once credential seed before headless startup.
#[cfg(not(feature = "desktop"))]
pub fn select_remote_credential_file(path: &std::path::Path) -> Result<(), String> {
    credentials::select_credential_file(path)
}

/// Read-only metadata for selecting a locally built daemon binary.
pub fn remote_build_info_json() -> Result<String, String> {
    let build = remote_deploy::assets::running_build_identity()?;
    serde_json::to_string(build).map_err(|error| error.to_string())
}

impl Default for RemoteOptions {
    fn default() -> Self {
        Self {
            port: 9877,
            bind: std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
            survive_secs: None,
            agent_configs: true,
            supervised: false,
            wait_for_restart: false,
            automations: true,
            workflow_triggers: true,
            factory_credentials_socket: None,
            pairing_token: None,
        }
    }
}

impl RemoteOptions {
    /// Return the complete TCP bind address.
    pub fn bind_addr(&self) -> std::net::SocketAddr {
        std::net::SocketAddr::new(self.bind, self.port)
    }

    /// Apply the remote boot policy before touching host agent configuration.
    #[cfg(any(not(feature = "desktop"), test))]
    pub(crate) fn configure_agent_mcp(&self, disabled: &[String]) {
        if self.agent_configs {
            agent_mcp::ensure_mcp_configs(disabled);
        }
    }

    /// Set the one-shot pairing token supplied by the launcher.
    pub fn set_pairing_token(&mut self, token: Option<String>) {
        self.pairing_token = token;
    }
}

#[cfg(any(not(feature = "desktop"), test))]
struct RemotePidFile(std::path::PathBuf);

#[cfg(any(not(feature = "desktop"), test))]
impl RemotePidFile {
    fn create(config_dir: &std::path::Path) -> std::io::Result<Self> {
        let path = config_dir.join("tuic-remote.pid");
        std::fs::write(&path, std::process::id().to_string())?;
        Ok(Self(path))
    }
}

#[cfg(any(not(feature = "desktop"), test))]
impl Drop for RemotePidFile {
    fn drop(&mut self) {
        if std::fs::read_to_string(&self.0).ok().as_deref() != Some(&std::process::id().to_string())
        {
            return;
        }
        if let Err(error) = std::fs::remove_file(&self.0)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(source = "remote", path = %self.0.display(), "Failed to remove pid file: {error}");
        }
    }
}

#[cfg(all(unix, not(feature = "desktop")))]
async fn remote_shutdown_signal() -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
        _ = hangup.recv() => Ok(()),
    }
}

#[cfg(all(not(unix), not(feature = "desktop")))]
async fn remote_shutdown_signal() -> std::io::Result<()> {
    tokio::signal::ctrl_c().await
}

#[cfg(not(feature = "desktop"))]
pub async fn run_remote(mut options: RemoteOptions) -> anyhow::Result<()> {
    crate::remote_deploy::assets::running_build_identity().map_err(anyhow::Error::msg)?;
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("Failed to install rustls CryptoProvider"))?;

    credentials::probe_named_vault_read().map_err(anyhow::Error::msg)?;

    let log_buffer = Arc::new(parking_lot::Mutex::new(app_logger::LogRingBuffer::new(
        app_logger::LOG_RING_CAPACITY,
    )));
    app_logger::init_tracing(log_buffer.clone());

    let mut app_config = config::load_app_config();
    if credentials::credential_file_selected() {
        // A first boot has no config.json, so the config reader returns defaults
        // without hydration. Mounted credentials still apply to that first boot.
        let _ = config::hydrate_app_config_secrets(&mut app_config);
    }
    // Reject invalid key material before starting either IPC or TCP listeners.
    let tls_config = load_remote_tls(&app_config.services.tls).await?;
    app_config.services.server.enabled = true;
    if app_config.services.server.port != options.port {
        tracing::info!(
            source = "remote",
            config_port = app_config.services.server.port,
            override_port = options.port,
            "Port overridden by TUIC_PORT / CLI argument"
        );
        app_config.services.server.port = options.port;
    }
    if app_config.services.auth.lan_auth_bypass {
        tracing::warn!(
            source = "remote",
            "lan_auth_bypass is not supported in headless mode — forcing off"
        );
        app_config.services.auth.lan_auth_bypass = false;
    }
    if let Some(token) = options.pairing_token.take() {
        app_config.services.auth.session_token = token;
        app_config.services.auth.session_token_exists = true;
    } else if app_config.services.auth.session_token.is_empty() {
        app_config.services.auth.session_token = uuid::Uuid::new_v4().to_string();
        app_config.services.auth.session_token_exists = true;
        // Keep it across restarts so paired phones stay logged in. A host with
        // no usable vault falls back to a token that lives for this run only.
        if let Err(e) = config::persist_session_token(&app_config.services.auth.session_token) {
            tracing::warn!(
                source = "remote",
                error = %e,
                "Could not persist the session token; it changes on every restart"
            );
        }
    }

    let data_dir = config::config_dir();
    let worktrees_dir = data_dir.join("worktrees");
    std::fs::create_dir_all(&worktrees_dir)?;
    let _pid_file = RemotePidFile::create(&data_dir)?;

    // Env only, for the same reason the desktop boot does it: the rest of the
    // chain spawns `gh` or reads the credential store, and this runs before the
    // HTTP server binds. No window here, but a wedged `gh` would still keep the
    // server unreachable.
    let (github_token, github_token_source) = crate::github_auth::resolve_token_from_env();

    agent_hook_launch::regenerate_launch_assets_at_boot(&data_dir);
    ssh_connection::legacy::migrate_persisted_shapes(&data_dir);

    let mut app_state = AppState::new(data_dir, worktrees_dir, app_config.clone(), log_buffer);
    app_state.remote_survive_secs = options.survive_secs;
    let restart = Arc::new(tokio::sync::Notify::new());
    let executable = std::env::current_exe()?;
    app_state.remote_update = Some(remote_update::RemoteUpdateState {
        executable: executable.clone(),
        restart: restart.clone(),
        in_progress: tokio::sync::Mutex::new(()),
        installed: std::sync::atomic::AtomicBool::new(false),
    });
    *app_state.github.token.get_mut() = github_token;
    *app_state.github.token_source.get_mut() = github_token_source;

    let state = Arc::new(app_state);
    crate::discussion::service::startup();
    crate::db::retention::start(&state);
    // The Host guard trusts the Tailscale FQDN only while the state is Running, so
    // the daemon must detect it like the desktop boot does (#1535).
    let detected = detect_tailscale_bounded(async {
        tokio::task::spawn_blocking(tailscale::detect)
            .await
            .unwrap_or(tailscale::TailscaleState::NotInstalled)
    })
    .await;
    apply_tailscale_status(&state, detected);
    tokio::spawn(maintain_tailscale_status(state.clone(), || async {
        tokio::task::spawn_blocking(tailscale::detect)
            .await
            .unwrap_or(tailscale::TailscaleState::NotInstalled)
    }));
    state.wire_event_bus();
    crate::github_auth::spawn_deferred_token_resolution(state.clone());

    if !options.automations {
        state.automation_runtime.disable();
    }
    state
        .workflow_runtime
        .set_workflow_triggers(options.workflow_triggers);
    if let Some(socket) = &options.factory_credentials_socket {
        state
            .workflow_runtime
            .factory_credentials
            .configure(socket.clone())
            .map_err(anyhow::Error::msg)?;
    }
    spawn_daemon_background_tasks(&state);

    // The bridge reaches this process over the local IPC socket, and an agent on
    // this machine can only find the socket if it is listening. Awaited: the
    // configs written below name a bridge that must have something to connect to.
    mcp_http::spawn_ipc_listener(&state, true).await;
    options.configure_agent_mcp(&app_config.disabled_mcp_agents);

    drop(start_remote_repo_services(
        &state,
        &config::load_repositories(),
        &app_config.index_strategy,
    ));

    // Upstream MCP servers are per-machine configuration (#792-c255), so the
    // machine that holds them is the one that must connect them. Spawned, not
    // awaited: registration is fast but a dead upstream must not delay the bind.
    let auto_state = state.clone();
    let settle_guard = auto_state.clone();
    let auto_handle = tokio::spawn(async move {
        crate::mcp_upstream_config::auto_connect_saved_upstreams(&auto_state).await;
    });
    // Recover the settle latch if the auto-connect task panics: nothing else
    // releases it, and a waiter would park for the life of the daemon.
    tokio::spawn(async move {
        if let Err(e) = auto_handle.await {
            tracing::error!(
                source = "mcp_upstream",
                "auto_connect_saved_upstreams task failed: {e}"
            );
            settle_guard
                .mcp
                .upstream_registry
                .mark_initial_connect_complete();
        }
    });

    let protocol_version = remote_runtime::REMOTE_PROTOCOL_VERSION as u32;
    tracing::info!(
        source = "remote",
        port = options.port,
        tls = tls_config.is_some(),
        protocol_version,
        "Starting tuic-remote"
    );

    let bind_addr = options.bind_addr();
    let listener = if options.wait_for_restart {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            match std::net::TcpListener::bind(bind_addr) {
                Ok(listener) => break listener,
                Err(error)
                    if error.kind() == std::io::ErrorKind::AddrInUse
                        && std::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                Err(error) => anyhow::bail!("Fatal: failed to bind TCP on {bind_addr}: {error}"),
            }
        }
    } else {
        std::net::TcpListener::bind(bind_addr)
            .map_err(|e| anyhow::anyhow!("Fatal: failed to bind TCP on {bind_addr}: {e}"))?
    };
    listener.set_nonblocking(true)?;

    // Outbound registration with the relay, when `--relay-pair` has stored a
    // pairing. The agent can only reach this daemon's own loopback listener.
    let relay_shutdown = Arc::new(tokio::sync::Notify::new());
    let upstream = std::net::SocketAddr::new(
        if options.bind.is_unspecified() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            options.bind
        },
        options.port,
    );
    {
        let stop = relay_shutdown.clone();
        let token = app_config.services.auth.session_token.clone();
        tokio::spawn(relay_tunnel::service::supervise(
            move || relay_tunnel::service::load_agent(upstream, &token),
            std::time::Duration::from_secs(2),
            |agent| relay_tunnel::daemon::run(agent, std::future::pending()),
            async move { stop.notified().await },
        ));
    }

    let router = mcp_http::build_remote_router(state.clone());
    let lifetime = remote_lifetime::expired(
        state.clone(),
        options.survive_secs.map(std::time::Duration::from_secs),
    );
    tokio::pin!(lifetime);

    let mut updated = false;
    let shutdown_result: anyhow::Result<()> = tokio::select! {
        result = serve_remote_listener(listener, router, tls_config, state.clone()) => {
            result.map_err(|e| anyhow::anyhow!("TCP server error: {e}"))
        }
        signal = remote_shutdown_signal() => {
            signal.map_err(anyhow::Error::from).map(|()| {
                tracing::info!(source = "remote", "Received shutdown signal");
            })
        }
        () = &mut lifetime => {
            tracing::info!(source = "remote", "Remote daemon survive time expired");
            Ok(())
        }
        () = restart.notified() => {
            updated = true;
            tracing::info!(source = "remote", "Restarting after remote binary update");
            Ok(())
        }
    };

    relay_shutdown.notify_one();
    state.workflow_runtime.shutdown_gitlab_polling();
    workflows::shutdown_checks();
    github_poller::shutdown_event_subscriptions(&state).await;
    shutdown_result?;
    // Flush the last buffered log lines to disk before the process exits
    // (story #672-c1a3) — the lines a shutdown bug needs most.
    app_logger::flush_logs_on_exit();
    if updated {
        if options.supervised {
            anyhow::bail!("Remote update installed; exiting for supervisor restart");
        }
        // Linux current_exe() refers to the deleted inode after replacement.
        // Relaunch the same startup path that the updater installed into.
        let mut child = tuic_ipc::process::background_command(executable);
        child.args(
            std::env::args()
                .skip(1)
                .filter(|arg| arg != "--wait-for-restart"),
        );
        child.arg("--wait-for-restart");
        if !credentials::credential_file_selected() {
            child.env(
                "TUIC_PAIRING_TOKEN",
                &app_config.services.auth.session_token,
            );
        }
        child
            .spawn()
            .map_err(|e| anyhow::anyhow!("Updated remote failed to restart: {e}"))?;
    }
    Ok(())
}

#[cfg(any(not(feature = "desktop"), test))]
async fn load_remote_tls(
    tls: &config::TlsConfig,
) -> anyhow::Result<Option<axum_server::tls_rustls::RustlsConfig>> {
    match tls {
        config::TlsConfig::Manual {
            cert_path,
            key_path,
        } => {
            let cert_pem = std::fs::read(cert_path)
                .map_err(|e| anyhow::anyhow!("Failed to read TLS cert at {cert_path}: {e}"))?;
            let key_pem = std::fs::read(key_path)
                .map_err(|e| anyhow::anyhow!("Failed to read TLS key at {key_path}: {e}"))?;
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem(cert_pem, key_pem)
                .await
                .map_err(|e| anyhow::anyhow!("Invalid TLS cert/key: {e}"))?;
            tracing::info!(
                source = "remote",
                cert_path,
                key_path,
                "TLS loaded (manual mode)"
            );
            Ok(Some(tls))
        }
        config::TlsConfig::Off => Ok(None),
    }
}

// The daemon has one TCP listener for HTTP, SSE and WebSocket upgrades.
#[cfg(any(not(feature = "desktop"), test))]
async fn serve_remote_listener(
    listener: std::net::TcpListener,
    router: axum::Router,
    tls: Option<axum_server::tls_rustls::RustlsConfig>,
    state: Arc<AppState>,
) -> std::io::Result<()> {
    let addr = listener.local_addr()?;
    let svc = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
    if let Some(tls) = tls {
        // Match desktop remote access: relay and SSH clients still use HTTP on
        // this listener. TLS negotiation errors must never retry as plaintext.
        use axum_server_dual_protocol::ServerExt;
        let server = axum_server_dual_protocol::from_tcp_dual_protocol(listener, tls)?;
        let tls_lifetime = Arc::new(());
        *state.tls_listener.write() = Arc::downgrade(&tls_lifetime);
        tracing::info!(source = "remote", %addr, tls = true, "TCP listening (HTTP+HTTPS)");
        let result = server.set_upgrade(false).serve(svc).await;
        drop(tls_lifetime);
        result
    } else {
        let server = axum_server::from_tcp(listener)?;
        tracing::info!(source = "remote", %addr, tls = false, "TCP listening (HTTP only)");
        server.serve(svc).await
    }
}

#[cfg(test)]
mod remote_listener_tests;

#[cfg(test)]
mod github_http_guard_tests;

#[cfg(test)]
mod tests {
    use super::*;

    // Catches: the exit handler's StreamDock teardown building its timeout
    // outside the runtime ("no reactor running" panic on quit).
    #[cfg(feature = "desktop")]
    #[test]
    fn streamdock_shutdown_runs_from_outside_any_runtime() {
        shutdown_streamdock_bounded(Arc::new(streamdock::StreamDockManager::new()));
    }

    // Catches: one unreadable directory or a symlink loop failing the whole Markdown
    // listing instead of skipping what it cannot walk.
    #[cfg(unix)]
    #[test]
    fn list_markdown_files_skips_unreadable_dirs_and_symlink_loops() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir_in(crate::test_support::test_temp_root()).unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.md"), "# a").unwrap();
        std::fs::create_dir(root.join("locked")).unwrap();
        std::fs::write(root.join("locked/hidden.md"), "# h").unwrap();
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000))
            .unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/b.md"), "# b").unwrap();
        symlink(root, root.join("sub/loop")).unwrap();

        let listed = list_markdown_files_impl(root.to_string_lossy().into_owned());

        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let paths: Vec<String> = listed
            .expect("one bad entry must not fail the listing")
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert_eq!(paths, ["a.md", "sub/b.md"]);
    }

    /// Batch 32 review #5: `&username[..1]` panicked on a multibyte first
    /// character (and the last-character slice on a multibyte last one).
    #[test]
    fn mask_username_is_character_aware() {
        assert_eq!(mask_username("bo"), "b*");
        assert_eq!(mask_username("b"), "b*");
        assert_eq!(mask_username("boss"), "b…s");
        assert_eq!(mask_username("éa"), "é*");
        assert_eq!(mask_username("étienne"), "é…e");
        assert_eq!(mask_username("ab日"), "a…日");
        assert_eq!(mask_username("日本語"), "日…語");
        assert_eq!(mask_username(""), "");
    }

    #[cfg(feature = "desktop")]
    fn register_document_grid(state: &AppState, session_id: &str, webview_label: &str) -> u64 {
        let gate = Arc::new(crate::grid_gate::GridGate::new());
        let epoch = gate.epoch();
        state.grid.gates.insert(session_id.to_string(), gate);
        state.grid.channels.insert(
            session_id.to_string(),
            crate::state::DesktopGridChannel {
                channel: tauri::ipc::Channel::new(|_| Ok(())),
                webview_label: webview_label.to_string(),
                epoch,
                visible: std::sync::atomic::AtomicBool::new(true),
            },
        );
        epoch
    }

    #[cfg(feature = "desktop")]
    fn watcher(id: &str, pattern: &str) -> output_watchers::WatcherSpec {
        output_watchers::WatcherSpec {
            id: id.to_string(),
            pattern: pattern.to_string(),
            flags: String::new(),
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn reload_releases_every_old_grid_channel_and_watcher() {
        let state = crate::state::tests_support::make_test_app_state();
        register_document_grid(&state, "one", "main");
        register_document_grid(&state, "two", "main");
        state.plugin_output_watchers.write().sync_for_webview(
            "main",
            "old-document",
            1,
            &[watcher("w", "old document")],
        );

        release_webview_document_resources(&state, "main");

        assert!(state.grid.channels.is_empty());
        assert!(state.grid.gates.is_empty());
        assert!(!crate::pty::grid_has_subscriber(&state, "one"));
        assert!(!crate::pty::grid_has_subscriber(&state, "two"));
        assert_eq!(
            state
                .plugin_output_watchers
                .read()
                .matching_ids("old document"),
            [] as [std::string::String; 0]
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn closing_a_panel_releases_only_its_watcher_set() {
        let state = crate::state::tests_support::make_test_app_state();
        register_document_grid(&state, "main-terminal", "main");
        state.plugin_output_watchers.write().sync_for_webview(
            "main",
            "main-client",
            1,
            &[watcher("w", "main line")],
        );
        state.plugin_output_watchers.write().sync_for_webview(
            "panel-activity",
            "panel-client",
            1,
            &[watcher("w", "panel line")],
        );

        release_webview_document_resources(&state, "panel-activity");

        assert!(crate::pty::grid_has_subscriber(&state, "main-terminal"));
        let watchers = state.plugin_output_watchers.read();
        assert_eq!(watchers.matching_ids("main line"), vec!["main-client/w"]);
        assert_eq!(
            watchers.matching_ids("panel line"),
            [] as [std::string::String; 0]
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn main_reload_preserves_a_floating_terminals_grid_subscription() {
        let state = crate::state::tests_support::make_test_app_state();
        register_document_grid(&state, "main-terminal", "main");
        let floating_epoch = register_document_grid(&state, "floating-terminal", "floating-tab-1");

        release_webview_document_resources(&state, "main");

        assert!(!crate::pty::grid_has_subscriber(&state, "main-terminal"));
        assert!(crate::pty::grid_has_subscriber(&state, "floating-terminal"));
        assert_eq!(
            state.grid.gates.get("floating-terminal").unwrap().epoch(),
            floating_epoch
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn destroying_a_floating_window_releases_only_its_grid_subscription() {
        let state = crate::state::tests_support::make_test_app_state();
        let main_epoch = register_document_grid(&state, "main-terminal", "main");
        register_document_grid(&state, "floating-terminal", "floating-tab-1");

        release_webview_document_resources(&state, "floating-tab-1");

        assert!(crate::pty::grid_has_subscriber(&state, "main-terminal"));
        assert_eq!(
            state.grid.gates.get("main-terminal").unwrap().epoch(),
            main_epoch
        );
        assert!(!crate::pty::grid_has_subscriber(
            &state,
            "floating-terminal"
        ));
        assert!(!state.grid.gates.contains_key("floating-terminal"));
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn reload_keeps_browser_watchers_and_accepts_fresh_document() {
        let state = crate::state::tests_support::make_test_app_state();
        state
            .plugin_output_watchers
            .write()
            .sync("browser", 1, &[watcher("w", "browser line")]);
        state.plugin_output_watchers.write().sync_for_webview(
            "main",
            "old-document",
            1,
            &[watcher("w", "old line")],
        );
        release_webview_document_resources(&state, "main");

        let new_epoch = register_document_grid(&state, "one", "main");
        state.plugin_output_watchers.write().sync_for_webview(
            "main",
            "new-document",
            1,
            &[watcher("w", "new line")],
        );

        assert_eq!(state.grid.gates.get("one").unwrap().epoch(), new_epoch);
        let watchers = state.plugin_output_watchers.read();
        assert_eq!(watchers.matching_ids("browser line"), vec!["browser/w"]);
        assert_eq!(watchers.matching_ids("new line"), vec!["new-document/w"]);
        assert_eq!(
            watchers.matching_ids("old line"),
            [] as [std::string::String; 0]
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn repeated_reloads_leave_only_the_latest_document_watchers() {
        let state = crate::state::tests_support::make_test_app_state();
        for i in 0..10 {
            release_webview_document_resources(&state, "main");
            let client = format!("document-{i}");
            state.plugin_output_watchers.write().sync_for_webview(
                "main",
                &client,
                1,
                &[watcher("w", &format!("line-{i}"))],
            );
        }
        let watchers = state.plugin_output_watchers.read();
        for i in 0..9 {
            assert_eq!(
                watchers.matching_ids(&format!("line-{i}")),
                [] as [std::string::String; 0]
            );
        }
        assert_eq!(watchers.matching_ids("line-9"), vec!["document-9/w"]);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn navigation_guard_preserves_internal_frames_and_blocks_external_targets() {
        let dev = tauri::Url::parse("http://dev.example:1421/").unwrap();
        for allowed in [
            "tauri://localhost/index.html",
            "asset://localhost/file.pdf",
            "http://asset.localhost/file.pdf",
            "plugin://localhost/panel",
            "plugin://custom/panel",
            "http://plugin.localhost/panel",
            "about:blank",
            "about:srcdoc#/3",
            "data:text/html,hello",
            "blob:tauri://localhost/id",
            "http://localhost:9877/panel",
            "http://127.0.0.1:14319/",
            "http://[::1]:9877/",
        ] {
            assert!(
                is_app_navigation(&tauri::Url::parse(allowed).unwrap(), Some(&dev)),
                "{allowed}"
            );
        }
        assert_eq!(
            is_app_navigation(
                &tauri::Url::parse("http://dev.example:1421/docs").unwrap(),
                Some(&dev)
            ),
            cfg!(debug_assertions)
        );
        for blocked in [
            "http://dev.example:1422/docs",
            "https://example.com/",
            "http://localhost@evil.com/",
            "tauri://localhost.evil/",
            "file:///tmp/secret",
            "javascript:alert(1)",
        ] {
            assert!(
                !is_app_navigation(&tauri::Url::parse(blocked).unwrap(), Some(&dev)),
                "{blocked}"
            );
        }
        assert_eq!(
            is_app_navigation(&tauri::Url::parse("http://tauri.localhost/").unwrap(), None),
            cfg!(windows)
        );
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn story_action_ipc_shared_path_creates_a_plan() {
        let config = tempfile::tempdir().expect("config directory");
        let _guard = crate::config::set_config_dir_override(config.path().to_path_buf());
        let project = tempfile::tempdir().expect("project directory");
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let reply = story_action_command_for_state(
            state,
            project.path().to_string_lossy().into_owned(),
            stories::StoryAction::CreatePlan {
                title: "IPC plan".into(),
                source: "plan.md".into(),
            },
            None,
        )
        .await
        .expect("IPC story action");
        let stories::StoryReply::Plan(plan) = reply else {
            panic!("expected created plan");
        };
        assert_eq!(plan.title, "IPC plan");
    }

    static STARTED_BY_TEST_SERVICE: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);

    /// Catches: a desktop service that the daemon silently does not start (the
    /// failure #793-23a5 fixed when the daemon ran three of twelve tasks).
    #[test]
    fn a_both_roots_service_starts_on_the_headless_boot() {
        let state = std::sync::Arc::new(crate::state::tests_support::make_test_app_state());
        let services = [
            service("t_both", RunsOn::Both, |_| {
                STARTED_BY_TEST_SERVICE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }),
            service("t_desktop", RunsOn::DesktopOnly, |_| {
                STARTED_BY_TEST_SERVICE.fetch_add(100, std::sync::atomic::Ordering::SeqCst);
            }),
            service("t_daemon", RunsOn::DaemonOnly, |_| {
                STARTED_BY_TEST_SERVICE.fetch_add(10, std::sync::atomic::Ordering::SeqCst);
            }),
        ];
        start_background_services(&services, BootRoot::Daemon, &state);
        assert_eq!(
            STARTED_BY_TEST_SERVICE.swap(0, std::sync::atomic::Ordering::SeqCst),
            11,
            "the daemon starts Both and DaemonOnly services, never DesktopOnly"
        );
    }

    #[test]
    fn background_service_names_are_unique() {
        let mut names: Vec<_> = BACKGROUND_SERVICES.iter().map(|s| s.name).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            total,
            "a service listed twice would start twice"
        );
    }

    /// Catches a wire identifier changing on only one side of the frontend/backend boundary.
    #[test]
    fn frontend_wire_identifiers_match_backend_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../src/data/backend-contract.json")).unwrap();
        assert_eq!(
            contract["egoReviewMarker"].as_str(),
            Some(tuic_git::review_bots::EGO_MARKER)
        );
        assert_eq!(
            contract["pluginFsChangePrefix"].as_str(),
            Some(plugin_fs::CHANGE_EVENT_PREFIX)
        );
    }

    /// Catches: Telegram setup accepted but the shared poller never started on
    /// one of the roots (it replaced a source-text check of both boot bodies).
    #[test]
    fn the_telegram_supervisor_starts_on_both_roots() {
        let telegram = BACKGROUND_SERVICES
            .iter()
            .find(|s| s.name == "telegram")
            .expect("telegram supervisor is a background service");
        assert_eq!(telegram.runs_on, RunsOn::Both);
        assert!(std::ptr::fn_addr_eq(
            telegram.start,
            telegram::start as fn(&Arc<AppState>)
        ));
    }

    // Catches: the daemon watches repos but leaves cross-repo search pending
    // forever, or warms an index without watching it for later changes.
    #[tokio::test]
    async fn remote_repo_boot_watches_and_indexes_active_repo() {
        let repo = tempfile::tempdir_in(crate::test_support::test_temp_root()).unwrap();
        let path = repo.path().to_str().unwrap();
        crate::git_cli::git_cmd(repo.path())
            .args(["init", "-q"])
            .run()
            .unwrap();
        std::fs::write(
            repo.path().join("probe.rs"),
            "fn quokka_calibration_marker() {}\n",
        )
        .unwrap();
        crate::git_cli::git_cmd(repo.path())
            .args(["add", "probe.rs"])
            .run()
            .unwrap();
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let repos = serde_json::json!({"repos": {(path): {}}, "activeRepoPath": path});
        let warm = start_remote_repo_services(&state, &repos, "active_only").unwrap();
        assert!(state.repo_watchers.contains_key(path));
        tokio::time::timeout(std::time::Duration::from_secs(30), warm)
            .await
            .expect("boot index build must finish")
            .expect("boot index task");
        assert!(
            state
                .content_indices
                .get(path)
                .unwrap()
                .read()
                .search("quokka_calibration_marker", 5)
                .iter()
                .any(|hit| hit.rel_path == "probe.rs")
        );
        crate::repo_watcher::stop_watching(path, &state);
    }

    #[test]
    fn remote_options_control_binding() {
        let options = RemoteOptions {
            port: 4545,
            bind: "127.0.0.1".parse().expect("loopback"),
            ..RemoteOptions::default()
        };
        assert_eq!(options.bind_addr(), "127.0.0.1:4545".parse().unwrap());
    }

    #[test]
    fn remote_pid_file_is_removed_when_its_guard_drops() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tuic-remote.pid");
        {
            let _guard = RemotePidFile::create(dir.path()).expect("pid file");
            assert_eq!(
                std::fs::read_to_string(&path).expect("pid contents"),
                std::process::id().to_string()
            );
        }
        assert!(!path.exists());
    }

    #[test]
    fn remote_restart_old_pid_guard_preserves_successor_pid() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("tuic-remote.pid");
        let old = RemotePidFile::create(dir.path()).expect("old pid file");
        std::fs::write(&path, "424242").expect("successor pid");
        drop(old);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "424242");
    }

    #[test]
    fn prewarm_follows_the_index_strategy() {
        let known = || vec!["/a".to_string(), "/b".to_string(), "/c".to_string()];

        // Default strategies warm the active repo and nothing else.
        assert_eq!(
            repos_to_prewarm(known(), Some("/b".to_string()), "active_and_switch"),
            vec!["/b".to_string()]
        );
        assert_eq!(
            repos_to_prewarm(known(), Some("/b".to_string()), "active_only"),
            vec!["/b".to_string()]
        );
        // An active repo that is not registered (or parked) warms nothing.
        assert_eq!(
            repos_to_prewarm(known(), Some("/gone".to_string()), "active_only"),
            [] as [std::string::String; 0]
        );
        assert_eq!(
            repos_to_prewarm(known(), None, "active_and_switch"),
            [] as [std::string::String; 0]
        );
        // `all_sequential` warms every repo, active first so it is ready first.
        assert_eq!(
            repos_to_prewarm(known(), Some("/c".to_string()), "all_sequential"),
            vec!["/c".to_string(), "/b".to_string(), "/a".to_string()]
        );
        assert_eq!(
            repos_to_prewarm(Vec::new(), Some("/a".to_string()), "all_sequential"),
            [] as [std::string::String; 0]
        );
    }

    // --- sanitize_window_state_doc ---

    #[test]
    fn sanitize_window_state_doc_repairs_fossilised_zero_size() {
        let mut json = serde_json::json!({
            "main": { "x": 10, "y": 10, "width": 0, "height": 0 }
        });
        assert!(sanitize_window_state_doc(&mut json));
        assert_eq!(json["main"]["width"], serde_json::json!(1200));
        assert_eq!(json["main"]["height"], serde_json::json!(800));
    }

    #[test]
    fn sanitize_window_state_doc_repairs_sub_minimum_dims() {
        let mut json = serde_json::json!({
            "main": { "width": 799, "height": 599 }
        });
        assert!(sanitize_window_state_doc(&mut json));
        assert_eq!(json["main"]["width"], serde_json::json!(1200));
        assert_eq!(json["main"]["height"], serde_json::json!(800));
    }

    #[test]
    fn sanitize_window_state_doc_leaves_valid_dims_untouched() {
        let mut json = serde_json::json!({
            "main": { "x": 10, "y": 10, "width": 1400, "height": 900 }
        });
        assert!(!sanitize_window_state_doc(&mut json));
        assert_eq!(json["main"]["width"], serde_json::json!(1400));
        assert_eq!(json["main"]["height"], serde_json::json!(900));
    }

    #[test]
    fn sanitize_window_state_doc_skips_non_object_entries() {
        let mut json = serde_json::json!({ "main": "not-an-object" });
        assert!(!sanitize_window_state_doc(&mut json));
    }

    #[test]
    fn sanitize_window_state_doc_handles_empty_map() {
        let mut json = serde_json::json!({});
        assert!(!sanitize_window_state_doc(&mut json));
    }

    #[test]
    fn sanitize_window_state_doc_handles_non_object_root() {
        let mut json = serde_json::json!([1, 2, 3]);
        assert!(!sanitize_window_state_doc(&mut json));
    }

    #[test]
    fn sanitize_window_state_doc_fixes_only_the_bad_entry() {
        let mut json = serde_json::json!({
            "main": { "width": 1400, "height": 900 },
            "secondary": { "width": 0, "height": 0 }
        });
        assert!(sanitize_window_state_doc(&mut json));
        assert_eq!(json["main"]["width"], serde_json::json!(1400));
        assert_eq!(json["secondary"]["width"], serde_json::json!(1200));
    }

    // --- window_geometry_fix ---

    #[test]
    fn window_geometry_fix_none_when_on_screen_and_valid() {
        let monitors = [((0, 0), (1920, 1080))];
        let fix = window_geometry_fix((1200, 800), (100, 100), &monitors);
        assert!(fix.is_none());
    }

    #[test]
    fn window_geometry_fix_resets_when_center_off_every_monitor() {
        let monitors = [((0, 0), (1920, 1080))];
        // Center at (100000, 100000) — far off the only monitor.
        let fix = window_geometry_fix((1200, 800), (99400, 99600), &monitors);
        let fix = fix.expect("off-screen center must be corrected");
        assert_eq!(fix.width, FALLBACK_WINDOW_WIDTH);
        assert_eq!(fix.height, FALLBACK_WINDOW_HEIGHT);
    }

    #[test]
    fn window_geometry_fix_resets_when_size_below_minimum() {
        let monitors = [((0, 0), (1920, 1080))];
        let fix = window_geometry_fix((10, 10), (900, 500), &monitors);
        assert!(fix.is_some(), "sub-minimum size must always be corrected");
    }

    #[test]
    fn window_geometry_fix_resets_with_empty_monitor_list() {
        let fix = window_geometry_fix((1200, 800), (100, 100), &[]);
        assert!(
            fix.is_some(),
            "no monitors means the window cannot be on-screen"
        );
    }

    #[test]
    fn window_geometry_fix_does_not_overflow_on_corrupted_dimensions() {
        // u32::MAX width/height must not panic the saturating-arithmetic path.
        let monitors = [((0, 0), (1920, 1080))];
        let fix = window_geometry_fix(
            (u32::MAX, u32::MAX),
            (i32::MAX - 10, i32::MAX - 10),
            &monitors,
        );
        assert!(fix.is_some());
    }

    #[test]
    fn window_geometry_fix_accepts_center_on_second_monitor() {
        let monitors = [((0, 0), (1920, 1080)), ((1920, 0), (1920, 1080))];
        // Window centered on the second monitor.
        let fix = window_geometry_fix((800, 600), (2400, 200), &monitors);
        assert!(fix.is_none());
    }

    #[test]
    fn window_geometry_fix_resets_when_wider_than_every_monitor() {
        // Reproduces the real corrupted geometry seen in the field: a
        // 4944x2368 window on a single 3456x2234 display, positioned so its
        // center still lands on-screen (x=334,y=126) — `on_screen` alone
        // would miss this entirely.
        let monitors = [((0, 0), (3456, 2234))];
        let fix = window_geometry_fix((4944, 2368), (334, 126), &monitors);
        let fix = fix.expect("oversized window must be corrected even with an on-screen center");
        assert_eq!(fix.width, FALLBACK_WINDOW_WIDTH);
        assert_eq!(fix.height, FALLBACK_WINDOW_HEIGHT);
    }

    #[test]
    fn window_geometry_fix_allows_window_spanning_multiple_monitors() {
        // A window sized to span two side-by-side monitors is legitimate —
        // the oversized check must compare against the combined bounding box,
        // not any single monitor.
        let monitors = [((0, 0), (1920, 1080)), ((1920, 0), (1920, 1080))];
        let fix = window_geometry_fix((3840, 1080), (0, 0), &monitors);
        assert!(fix.is_none());
    }

    // --- corrected_size ---

    #[test]
    fn corrected_size_converges_in_one_step() {
        // Simulate a 28px inner/outer offset: requesting 1200 lands on 1228.
        // The correction should ask for 1172 so the NEXT set_size(1172) would
        // land on exactly 1200 — i.e. corrected = requested - (observed - requested).
        assert_eq!(corrected_size(1200, 1228), 1172);
    }

    #[test]
    fn corrected_size_handles_negative_offset() {
        // observed < requested (offset shrinks the window) is symmetric.
        assert_eq!(corrected_size(1200, 1172), 1228);
    }

    #[test]
    fn corrected_size_is_noop_when_already_exact() {
        assert_eq!(corrected_size(1200, 1200), 1200);
    }

    #[test]
    fn corrected_size_never_returns_zero_or_negative() {
        // A huge positive offset must clamp to a sane minimum, not underflow.
        assert_eq!(corrected_size(10, 10_000), 1);
    }

    // --- is_frame_offset_plausible ---

    #[test]
    fn frame_offset_plausible_for_small_real_chrome_offset() {
        assert!(is_frame_offset_plausible((1200, 800), (1228, 828)));
    }

    #[test]
    fn frame_offset_implausible_for_stale_pre_resize_read() {
        // Reproduces the field bug: a stale read far from what was requested
        // must be rejected, not fed into `corrected_size`.
        assert!(!is_frame_offset_plausible((3456, 2234), (2400, 1600)));
    }

    #[test]
    fn frame_offset_plausible_at_exact_threshold() {
        assert!(is_frame_offset_plausible((1200, 800), (1456, 1056)));
    }

    #[test]
    fn frame_offset_implausible_just_past_threshold() {
        assert!(!is_frame_offset_plausible((1200, 800), (1457, 800)));
    }

    // --- settle_loop ---

    #[cfg(feature = "desktop")]
    fn reading(width: u32, height: u32, x: i32, y: i32) -> GeometryReading {
        (
            Some(tauri::PhysicalSize::new(width, height)),
            Some(tauri::PhysicalPosition::new(x, y)),
        )
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn settle_loop_converges_once_two_consecutive_polls_agree() {
        // The documented synchronous case: the first poll already shows the
        // real new geometry, and the second poll confirms it's stable.
        let stale = reading(2400, 1600, 0, 0);
        let new = reading(3456, 2234, 334, 126);
        let mut polls = [new, new].into_iter();
        let mut iters = 0;
        settle_loop(stale, 5, || {
            iters += 1;
            polls.next().expect("test provided enough polls")
        });
        assert_eq!(iters, 2, "should settle as soon as two polls agree");
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn settle_loop_reports_settled_on_a_stale_reading_that_never_actually_changed() {
        // Reproduces the real race this loop cannot detect: the compositor
        // hasn't started applying the resize by the time of the first poll,
        // so `initial` and the first poll are both the STALE pre-change
        // geometry. The loop has no way to distinguish "no change has
        // happened yet" from "the change is complete and stable" — it
        // returns after just one poll, having never observed the real new
        // geometry (`real_new`) that appears only afterward in the sequence.
        let stale = reading(2400, 1600, 0, 0);
        let real_new = reading(3456, 2234, 334, 126);
        let mut polls = [stale, real_new, real_new].into_iter();
        let mut iters = 0;
        settle_loop(stale, 5, || {
            iters += 1;
            polls.next().expect("test provided enough polls")
        });
        assert_eq!(
            iters, 1,
            "settled after a single poll — on the stale reading, before the real change ever appeared"
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn settle_loop_gives_up_after_max_iters_when_geometry_never_stabilizes() {
        // A pathological compositor that keeps reporting a different value
        // on every poll must not loop forever — the iteration budget bounds
        // the wait even when nothing ever settles.
        let stale = reading(0, 0, 0, 0);
        let mut i = 0u32;
        let mut iters = 0;
        settle_loop(stale, 5, || {
            iters += 1;
            i += 1;
            reading(i, i, i as i32, i as i32)
        });
        assert_eq!(
            iters, 5,
            "must stop at the iteration budget, not loop indefinitely"
        );
    }

    #[tokio::test]
    async fn tailscale_detection_is_bounded_before_server_bind() {
        let started = std::time::Instant::now();
        let state = detect_tailscale_bounded(async {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            tailscale::TailscaleState::NotInstalled
        })
        .await;

        assert_eq!(state, tailscale::TailscaleState::NotInstalled);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "a stalled tailscale status must not delay local socket and HTTP binding"
        );
    }

    #[test]
    fn boot_repo_paths_exclude_parked_repositories() {
        let repositories = serde_json::json!({
            "repos": {
                "/active": { "parked": false },
                "/legacy": {},
                "/parked": { "parked": true }
            }
        });

        let paths = boot_repo_paths(&repositories);

        assert_eq!(paths.len(), 2);
        assert!(paths.iter().any(|path| path == "/active"));
        assert!(paths.iter().any(|path| path == "/legacy"));
        assert!(!paths.iter().any(|path| path == "/parked"));
    }

    #[tokio::test]
    async fn initial_server_runtime_stays_alive_after_tcp_shutdown() {
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        let owner = tokio::spawn(keep_server_owner_runtime_alive(async move {
            let _ = shutdown_rx.await;
        }));

        shutdown_tx.send(()).unwrap();
        tokio::task::yield_now().await;
        assert!(
            !owner.is_finished(),
            "the runtime owner must remain parked after start_server returns"
        );
        owner.abort();
    }

    // Catches: a 500 ms detection timeout in the 30 s refresh overwriting a Running
    // tailnet state with NotInstalled, so the tailnet Host is rejected until the next tick.
    #[tokio::test(start_paused = true)]
    async fn tailscale_refresh_timeout_keeps_the_previous_state() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let running = tailscale::TailscaleState::Running {
            fqdn: "host.tail.example".into(),
            https_enabled: false,
        };
        *state.tailscale_state.write() = running.clone();
        let task = tokio::spawn(maintain_tailscale_status(state.clone(), || {
            std::future::pending::<tailscale::TailscaleState>()
        }));

        tokio::time::sleep(TAILSCALE_REFRESH_INTERVAL + std::time::Duration::from_secs(1)).await;

        assert_eq!(*state.tailscale_state.read(), running);
        task.abort();
    }

    // Catches: an enumerated bridge winning over a later usable Tailscale HTTPS address.
    #[test]
    fn phone_entry_prefers_tailscale_https_over_first_bridge_ip() {
        let state = crate::state::tests_support::make_test_app_state();
        state.config.write().services.server.port = 9876;
        *state.tailscale_state.write() = tailscale::TailscaleState::Running {
            fqdn: "host.tail.example".into(),
            https_enabled: true,
        };
        let tls = Arc::new(());
        *state.tls_listener.write() = Arc::downgrade(&tls);
        for candidates in [
            [
                ("172.18.0.1", "Network (bridge0)"),
                ("192.168.1.42", "Wi-Fi / LAN (en0)"),
                ("100.64.1.2", "Tailscale (utun0)"),
            ],
            [
                ("100.64.1.2", "Tailscale (utun0)"),
                ("172.18.0.1", "Network (bridge0)"),
                ("192.168.1.42", "Wi-Fi / LAN (en0)"),
            ],
        ] {
            let ips = order_remote_access_ips(&state, local_ip_candidates(&candidates));
            // Both phone entry and the pairing UI consume the first backend candidate.
            assert_eq!(
                remote_access_base_url(&state, &ips[0].ip),
                "https://host.tail.example:9876/"
            );
            assert_eq!(pick_preferred_ip(ips).as_deref(), Some("100.64.1.2"));
        }
    }

    fn local_ip_candidates(entries: &[(&str, &str)]) -> Vec<LocalIpEntry> {
        entries
            .iter()
            .map(|(ip, label)| LocalIpEntry {
                ip: (*ip).into(),
                label: (*label).into(),
            })
            .collect()
    }

    // Catches: daemon HTTPS eligibility outranking LAN when no TLS listener is usable.
    #[test]
    fn remote_address_prefers_lan_without_usable_tailscale_https() {
        let state = crate::state::tests_support::make_test_app_state();
        let tls = Arc::new(());
        for (https_enabled, listener_active) in [(true, false), (false, true)] {
            *state.tailscale_state.write() = tailscale::TailscaleState::Running {
                fqdn: "host.tail.example".into(),
                https_enabled,
            };
            *state.tls_listener.write() = if listener_active {
                Arc::downgrade(&tls)
            } else {
                Default::default()
            };
            let ips = order_remote_access_ips(
                &state,
                local_ip_candidates(&[
                    ("172.18.0.1", "Network (bridge0)"),
                    ("100.64.1.2", "Tailscale (utun0)"),
                    ("192.168.1.42", "LAN (en0)"),
                ]),
            );
            assert_eq!(
                remote_access_base_url(&state, &ips[0].ip),
                "http://192.168.1.42:9876/"
            );
            assert_eq!(pick_preferred_ip(ips).as_deref(), Some("192.168.1.42"));
        }
    }

    // Catches: IPv6 Tailscale not receiving the HTTPS preference, or a LAN literal lacking brackets.
    #[test]
    fn remote_address_ipv6_uses_the_same_preference_and_url_policy() {
        let state = crate::state::tests_support::make_test_app_state();
        *state.tailscale_state.write() = tailscale::TailscaleState::Running {
            fqdn: "host.tail.example".into(),
            https_enabled: true,
        };
        let tls = Arc::new(());
        *state.tls_listener.write() = Arc::downgrade(&tls);
        let candidates = [
            ("fd00::1", "LAN (en0)"),
            ("fd7a:115c:a1e0::1", "Tailscale (utun0)"),
        ];
        let ips = order_remote_access_ips(&state, local_ip_candidates(&candidates));
        assert_eq!(
            remote_access_base_url(&state, &ips[0].ip),
            "https://host.tail.example:9876/"
        );
        drop(tls);
        let ips = order_remote_access_ips(&state, local_ip_candidates(&candidates));
        assert_eq!(
            remote_access_base_url(&state, &ips[0].ip),
            "http://[fd00::1]:9876/"
        );
    }

    // Catches: losing the HTTP-only tailnet/other-network fallback or inventing an empty-list address.
    #[test]
    fn remote_address_fallback_preserves_candidates_and_empty_result() {
        let state = crate::state::tests_support::make_test_app_state();
        let ips = order_remote_access_ips(
            &state,
            local_ip_candidates(&[
                ("172.18.0.1", "Network (bridge0)"),
                ("100.64.1.2", "Tailscale (utun0)"),
            ]),
        );
        assert_eq!(ips.len(), 2);
        assert_eq!(
            remote_access_base_url(&state, &ips[0].ip),
            "http://100.64.1.2:9876/"
        );
        let ips = order_remote_access_ips(
            &state,
            local_ip_candidates(&[
                ("192.0.2.1", "Network (en0)"),
                ("192.0.2.2", "Network (en1)"),
            ]),
        );
        assert_eq!(ips[0].ip, "192.0.2.1");
        assert_eq!(ips[1].ip, "192.0.2.2");
        assert!(pick_preferred_ip(order_remote_access_ips(&state, vec![])).is_none());
    }

    // Catches: secret-entry links choosing a different scheme/host from pairing,
    // exposing the pairing token, or failing to bracket IPv6.
    #[test]
    fn phone_and_pairing_share_remote_address_policy() {
        let state = crate::state::tests_support::make_test_app_state();
        state.config.write().services.server.port = 9876;
        *state.tailscale_state.write() = tailscale::TailscaleState::Running {
            fqdn: "host.tail.example".into(),
            https_enabled: true,
        };
        let tls = std::sync::Arc::new(());
        *state.tls_listener.write() = std::sync::Arc::downgrade(&tls);
        for (ip, expected) in [
            ("100.64.1.2", "https://host.tail.example:9876/"),
            ("192.168.1.42", "http://192.168.1.42:9876/"),
            ("fd00::1", "http://[fd00::1]:9876/"),
        ] {
            let base = remote_access_base_url(&state, ip);
            assert_eq!(base, expected);
            let (scheme, host, port) = remote_access_address(&state, ip);
            assert_eq!(
                build_connect_url(scheme, &host, port, "pairing-token"),
                format!("{base}?token=pairing-token")
            );
            assert!(!base.contains("token"));
        }
        drop(tls);
        assert_eq!(
            remote_access_base_url(&state, "100.64.1.2"),
            "http://100.64.1.2:9876/"
        );
    }

    #[test]
    fn build_connect_url_ipv4() {
        assert_eq!(
            build_connect_url("http", "192.168.1.1", 8080, "abc-123"),
            "http://192.168.1.1:8080/?token=abc-123"
        );
    }

    #[test]
    fn build_connect_url_ipv6() {
        assert_eq!(
            build_connect_url("http", "fe80::1", 9443, "tok"),
            "http://[fe80::1]:9443/?token=tok"
        );
    }

    #[test]
    fn read_text_file_guarded_reads_small_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("small.txt");
        std::fs::write(&f, "hello world").unwrap();
        assert_eq!(read_text_file_guarded(&f).unwrap(), "hello world");
    }

    #[test]
    fn read_text_file_guarded_refuses_oversized_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("huge.txt");
        // One byte over the limit must be refused BEFORE reading, with a stable
        // "too large" phrase the editor frontend matches.
        std::fs::write(&f, vec![b'a'; (MAX_EDITOR_FILE_SIZE + 1) as usize]).unwrap();
        let err = read_text_file_guarded(&f).unwrap_err();
        assert!(
            err.to_lowercase().contains("too large"),
            "expected a 'too large' message, got: {err}"
        );
    }

    #[test]
    fn read_text_file_guarded_allows_file_at_limit() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("atlimit.bin");
        // Exactly at the limit (not over) is allowed; content is valid UTF-8.
        std::fs::write(&f, vec![b'a'; MAX_EDITOR_FILE_SIZE as usize]).unwrap();
        assert!(read_text_file_guarded(&f).is_ok());
    }

    #[test]
    fn read_text_file_guarded_with_limit_respects_custom_limit() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("sized.txt");
        std::fs::write(&f, vec![b'a'; 50]).unwrap();
        // Under a generous limit → read; over a tight limit → refused "too large".
        assert!(read_text_file_guarded_with_limit(&f, 100).is_ok());
        let err = read_text_file_guarded_with_limit(&f, 10).unwrap_err();
        assert!(
            err.to_lowercase().contains("too large"),
            "expected a 'too large' message, got: {err}"
        );
    }

    #[test]
    fn editor_large_cap_exceeds_generic_cap() {
        // The editor reader must allow strictly larger files than the generic one,
        // otherwise the dedicated command is pointless.
        const { assert!(MAX_EDITOR_LARGE_FILE_SIZE > MAX_EDITOR_FILE_SIZE) };
    }

    #[test]
    fn read_editor_file_external_requires_absolute_path() {
        let err = read_external_file_with_limit("relative/path.txt", MAX_EDITOR_LARGE_FILE_SIZE)
            .unwrap_err();
        assert!(
            err.contains("absolute path"),
            "expected an absolute-path error, got: {err}"
        );
    }

    #[test]
    fn build_connect_url_localhost() {
        assert_eq!(
            build_connect_url("http", "127.0.0.1", 3000, "t"),
            "http://127.0.0.1:3000/?token=t"
        );
    }

    #[test]
    fn build_connect_url_https_fqdn() {
        assert_eq!(
            build_connect_url("https", "myhost.tail-abc.ts.net", 9876, "tok"),
            "https://myhost.tail-abc.ts.net:9876/?token=tok"
        );
    }

    // --- append_mdns_entry ---

    #[test]
    fn append_mdns_entry_adds_labeled_entry_when_hostname_present() {
        let mut result = vec![LocalIpEntry {
            ip: "192.168.1.50".to_string(),
            label: "Wi-Fi / LAN (en0)".to_string(),
        }];
        append_mdns_entry(&mut result, Some("MyMac.local".to_string()));

        assert_eq!(result.len(), 2);
        assert_eq!(result[1].ip, "MyMac.local");
        assert_eq!(result[1].label, "mDNS");
    }

    #[test]
    fn append_mdns_entry_appends_last_not_first() {
        // Auto-select in RemoteQrDialog/ServicesTab falls back to `ips[0]`
        // when no Tailscale/Wi-Fi/LAN label matches — the mDNS entry must not
        // become that default by landing at the front of the list.
        let mut result = vec![LocalIpEntry {
            ip: "192.168.1.50".to_string(),
            label: "Wi-Fi / LAN (en0)".to_string(),
        }];
        append_mdns_entry(&mut result, Some("MyMac.local".to_string()));

        assert_eq!(result[0].ip, "192.168.1.50");
    }

    #[test]
    fn append_mdns_entry_no_op_when_hostname_absent() {
        let mut result = vec![LocalIpEntry {
            ip: "192.168.1.50".to_string(),
            label: "Wi-Fi / LAN (en0)".to_string(),
        }];
        append_mdns_entry(&mut result, None);

        assert_eq!(result.len(), 1);
    }

    // --- resolve_connect_target ---

    #[test]
    fn resolve_connect_target_tailscale_https_wins_for_tailscale_ip() {
        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: true,
        };
        let (scheme, host) = resolve_connect_target(&ts, false, true, "100.64.1.2");
        assert_eq!(scheme, "https");
        assert_eq!(host, "myhost.tail-abc.ts.net");
    }

    #[test]
    fn resolve_connect_target_tailscale_https_ignored_for_non_tailscale_ip() {
        // Tailscale HTTPS is active, but the caller is asking about a plain
        // LAN IP — the FQDN doesn't cover it, so it must not be substituted.
        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: true,
        };
        let (scheme, host) = resolve_connect_target(&ts, false, true, "192.168.1.50");
        assert_eq!(scheme, "http");
        assert_eq!(host, "192.168.1.50");
    }

    #[test]
    fn resolve_connect_target_plain_lan_ip_no_tailscale_stays_http_today() {
        // Characterizes today's behavior: no Tailscale, no self-signed fallback
        // active yet — a plain LAN IP must get http://. Once the self-signed
        // fallback (Phase 3) defaults `self_signed_active` to true, the real
        // call site's behavior changes to https — this exact case (explicit
        // self_signed_active: false) stays a green, deliberate characterization.
        let (scheme, host) = resolve_connect_target(
            &tailscale::TailscaleState::NotRunning,
            false,
            true,
            "192.168.1.50",
        );
        assert_eq!(scheme, "http");
        assert_eq!(host, "192.168.1.50");
    }

    #[test]
    fn resolve_connect_target_self_signed_upgrades_plain_lan_ip() {
        let (scheme, host) = resolve_connect_target(
            &tailscale::TailscaleState::NotRunning,
            true,
            true,
            "192.168.1.50",
        );
        assert_eq!(scheme, "https");
        assert_eq!(host, "192.168.1.50");
    }

    #[test]
    fn resolve_connect_target_self_signed_wins_when_tailscale_provisioning_failed() {
        // Tailscale's admin-console `https_enabled` flag stays true even when
        // `provision_cert` transiently failed and `provision_tls_config` fell
        // back to the self-signed cert — `self_signed_active` is the
        // authoritative signal for what's actually being served.
        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: true,
        };
        let (scheme, host) = resolve_connect_target(&ts, true, true, "100.64.1.2");
        assert_eq!(scheme, "https");
        assert_eq!(
            host, "100.64.1.2",
            "must not claim the FQDN when the self-signed cert (not the Tailscale cert) is what's actually being served"
        );
    }

    #[test]
    fn resolve_connect_target_stays_http_without_a_live_tls_listener() {
        // Main's TLS-readiness rule: an https URL is only handed out while a
        // TLS listener is actually serving, for both the Tailscale and the
        // self-signed branch.
        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: true,
        };
        assert_eq!(
            resolve_connect_target(&ts, false, false, "100.64.1.2"),
            ("http", "100.64.1.2".to_string())
        );
        assert_eq!(
            resolve_connect_target(&ts, true, false, "192.168.1.50"),
            ("http", "192.168.1.50".to_string())
        );
    }

    // --- provision_tls_config ---

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn provision_tls_config_none_when_tailscale_not_installed_and_remote_disabled() {
        assert!(
            provision_tls_config(&tailscale::TailscaleState::NotInstalled, false, false)
                .await
                .is_none()
        );
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn provision_tls_config_none_when_tailscale_not_running_and_remote_disabled() {
        assert!(
            provision_tls_config(&tailscale::TailscaleState::NotRunning, false, false)
                .await
                .is_none()
        );
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn provision_tls_config_none_when_tailscale_https_disabled_and_remote_disabled() {
        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: false,
        };
        assert!(provision_tls_config(&ts, false, false).await.is_none());
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn provision_tls_config_self_signed_fallback_when_no_tailscale_and_remote_enabled() {
        // `RustlsConfig::from_pem` needs a process-wide rustls CryptoProvider;
        // outside the real binary entrypoints (which install one at startup)
        // nothing does this, so install it here. Already-installed is fine.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let tmp = tempfile::tempdir().unwrap();
        let _guard = config::set_config_dir_override(tmp.path().to_path_buf());

        let provisioned = provision_tls_config(&tailscale::TailscaleState::NotRunning, true, false)
            .await
            .expect("self-signed fallback must activate when remote access is enabled");
        assert!(provisioned.self_signed);
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn provision_tls_config_self_signed_fallback_when_tailscale_https_disabled_and_remote_enabled()
     {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let tmp = tempfile::tempdir().unwrap();
        let _guard = config::set_config_dir_override(tmp.path().to_path_buf());

        let ts = tailscale::TailscaleState::Running {
            fqdn: "myhost.tail-abc.ts.net".to_string(),
            https_enabled: false,
        };
        let provisioned = provision_tls_config(&ts, true, false)
            .await
            .expect("self-signed fallback must activate when Tailscale HTTPS isn't active");
        assert!(provisioned.self_signed);
    }

    // --- self-signed cert generation must not block the async runtime ---
    // Source-text scans (like `run_remote_applies_its_computed_tls_config`
    // below) rather than a timing-based execution test, since "did this run
    // on a blocking-pool thread instead of a tokio worker" isn't reliably
    // observable from the outside — `ensure_self_signed_cert`'s file I/O +
    // rcgen crypto work and `local_mdns_hostname`'s `scutil` shell-out belong
    // off the async runtime, matching the existing
    // `tokio::task::spawn_blocking(tailscale::detect)` convention used for an
    // equivalent shell-out elsewhere in this file.

    #[test]
    fn provision_tls_config_generates_self_signed_cert_via_spawn_blocking() {
        let source = include_str!("lib.rs");
        let start = source
            .find("async fn provision_tls_config(")
            .expect("provision_tls_config must exist");
        let end = source[start..]
            .find("\nfn current_lan_ips(")
            .map(|i| start + i)
            .expect("current_lan_ips must immediately follow provision_tls_config");
        let body = &source[start..end];
        assert!(
            body.contains("spawn_blocking"),
            "provision_tls_config must run ensure_self_signed_cert/local_mdns_hostname \
             via tokio::task::spawn_blocking, not directly on the async runtime"
        );
    }

    #[test]
    fn self_signed_recheck_loop_generates_self_signed_cert_via_spawn_blocking() {
        let source = include_str!("lib.rs");
        let start = source
            .find("async fn self_signed_recheck_loop(")
            .expect("self_signed_recheck_loop must exist");
        let end = source[start..]
            .find("\nfn restart_server(")
            .map(|i| start + i)
            .expect("restart_server must immediately follow self_signed_recheck_loop");
        let body = &source[start..end];
        assert!(
            body.contains("spawn_blocking"),
            "self_signed_recheck_loop must run ensure_self_signed_cert/local_mdns_hostname \
             via tokio::task::spawn_blocking, not directly on the async runtime"
        );
    }

    // --- run_remote must actually serve the TLS config it computes ---
    // A source-text scan (like `relay_does_not_own_a_second_tokio_runtime`
    // above) rather than a call into `run_remote` itself, since `run_remote`
    // only compiles under `not(feature = "desktop")` while this test suite
    // normally runs under the default `desktop` feature.

    #[test]
    fn run_remote_applies_its_computed_tls_config() {
        // `run_remote` computes `tls_config` from `app_config.services.tls` but
        // (as of the bug this test encodes) never threads it into the actual
        // serve call, which is unconditionally plain `axum::serve`. Once fixed,
        // `run_remote`'s body must branch on `tls_config` the same way
        // `mcp_http::start_server` does — dual-protocol when `Some`.
        let source = include_str!("lib.rs");
        let start = source
            .find("pub async fn run_remote(")
            .expect("run_remote must exist");
        // Bound the search to run_remote's body only, not the whole file.
        let end = source[start..]
            .find("\n#[cfg(test)]\nmod tests {")
            .map(|i| start + i)
            .unwrap_or(source.len());
        let body = &source[start..end];
        assert!(
            body.contains("axum_server_dual_protocol"),
            "run_remote must serve dual-protocol HTTP+HTTPS when tls_config is Some, \
             matching mcp_http::start_server's branch"
        );
    }
}
