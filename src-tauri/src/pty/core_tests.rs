#[cfg(unix)]
use tuic_ipc::paths::CanonicalPath as _;
/// A fresh reader state with explicit geometry and ring capacity. Keep these
/// parameters visible at each test's boundary rather than hiding width changes.
fn chunk_state_with_geometry(
    sid: &str,
    rows: u16,
    cols: u16,
    history: usize,
    output_capacity: usize,
) -> (Arc<AppState>, Arc<Mutex<SilenceState>>) {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.into(), silence.clone());
    state
        .session_maps
        .shell_states
        .insert(sid.into(), std::sync::atomic::AtomicU8::new(SHELL_NULL));
    install_test_grid(&state, sid, rows, cols, history);
    state.session_maps.output_buffers.insert(
        sid.into(),
        Mutex::new(OutputRingBuffer::new(output_capacity)),
    );
    state
        .session_maps
        .last_output_ms
        .insert(sid.into(), AtomicU64::new(0));
    (state, silence)
}

/// Enter through the production input FSM, then consume a real agent's working
/// screen. Busy delivery tests must not seed the result they need to observe.
fn start_recorded_busy_turn(sid: &str) -> Arc<AppState> {
    let capture =
        crate::pty_capture::decode_capture(&agent_prompt_fixture("grok-1.0.5-minimal-turn.tcap"))
            .expect("recorded real Grok turn");
    // This legacy fixture has no geometry header. Match the grid used by
    // grok_minimal_capture_reaches_ready_and_declares_completion below.
    let (rows, cols) = capture.geometry.unwrap_or((40, 120));
    let (state, _) = chunk_state_with_geometry(sid, rows, cols, 2000, OUTPUT_RING_BUFFER_CAPACITY);
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "grok");
    let silence = test_session_silence(&state, sid);
    crate::mcp_http::session::apply_input_bookkeeping(&state, sid, "continue\r");
    let mut processor = ChunkProcessor::new(None, None);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    for record in capture.records {
        if record.direction != crate::pty_capture::CaptureDirection::Output {
            continue;
        }
        let clean = escapes.push(utf8.push(&record.data));
        processor.process_chunk(&clean, &silence, sid, &state);
        if silence.lock().cached_screen_activity == AgentScreenActivity::Working {
            assert_eq!(
                state
                    .session_maps
                    .shell_states
                    .get(sid)
                    .unwrap()
                    .load(Ordering::Acquire),
                SHELL_BUSY
            );
            return state;
        }
    }
    panic!("recorded Grok turn must reach working through the production reader");
}

/// Shared map setup only; tests retain their own lifecycle inputs and assertions.
fn set_test_agent(state: &AppState, sid: &str, agent: &str) {
    state
        .session_maps
        .session_states
        .get_mut(sid)
        .unwrap()
        .agent_type = Some(agent.into());
}

fn install_test_grid(state: &AppState, sid: &str, rows: u16, cols: u16, history: usize) {
    state.grid.vt_log_buffers.insert(
        sid.into(),
        Mutex::new(crate::state::VtLogBuffer::new(rows, cols, history)),
    );
}

fn test_session_silence(state: &AppState, sid: &str) -> Arc<Mutex<SilenceState>> {
    state.session_maps.silence_states.get(sid).unwrap().clone()
}

#[test]
fn agent_alternate_screen_warning_is_once_per_session() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "agent-alt-screen-warning";
    agent_session(&state, session_id, SHELL_BUSY);
    set_test_agent(&state, session_id, "codex");
    install_test_grid(&state, session_id, 24, 80, 1000);
    let silence = test_session_silence(&state, session_id);
    let mut processor = ChunkProcessor::new(None, None);
    assert!(!processor.alt_screen_warned);
    processor.process_chunk("\x1b[?1049h", &silence, session_id, &state);
    assert!(processor.alt_screen_warned);
    processor.process_chunk("\x1b[?1049l\x1b[?1049h", &silence, session_id, &state);
    assert!(processor.alt_screen_warned);
    assert!(!processor.should_warn_alt_screen(None, true));
    assert!(!processor.should_warn_alt_screen(Some("codex"), false));
    assert!(!processor.should_warn_alt_screen(Some("codex"), true));
}

/// Feed `chunks` to a fresh processor for `session_id` and return the alt-screen
/// toasts the bus carried, as (title, message, origin_session_id).
fn alt_screen_toasts(
    session_id: &str,
    agent_type: Option<&str>,
    chunks: &[&str],
    startup_elapsed: std::time::Duration,
) -> Vec<(String, String, Option<String>)> {
    let state = crate::state::tests_support::make_test_app_state();
    agent_session(&state, session_id, SHELL_BUSY);
    state
        .session_maps
        .session_states
        .get_mut(session_id)
        .unwrap()
        .agent_type = agent_type.map(Arc::from);
    install_test_grid(&state, session_id, 24, 80, 1000);
    let silence = test_session_silence(&state, session_id);
    let mut processor = ChunkProcessor::new(None, None);
    processor.startup_deadline -= startup_elapsed;
    let mut events = state.event_bus.subscribe();
    for chunk in chunks {
        processor.process_chunk(chunk, &silence, session_id, &state);
    }
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            crate::state::AppEvent::McpToast {
                title,
                message,
                origin_session_id,
                ..
            } => Some((title, message.unwrap_or_default(), origin_session_id)),
            _ => None,
        })
        .collect()
}

#[test]
fn startup_alt_screen_entry_toasts_once_naming_the_session() {
    for enter in ["\x1b[?1049h", "\x1b[?47h", "\x1b[?1047h"] {
        let toasts = alt_screen_toasts(
            "startup-alt-toast",
            Some("claude"),
            &[enter, "\x1b[?1049l\x1b[?1049h"],
            std::time::Duration::ZERO,
        );
        assert_eq!(toasts.len(), 1, "{enter:?}: one toast per session");
        let (title, message, origin) = &toasts[0];
        assert!(title.contains("alternate screen"), "{enter:?}: {title}");
        assert!(
            message.contains("startup-alt-toast"),
            "{enter:?}: {message}"
        );
        assert_eq!(origin.as_deref(), Some("startup-alt-toast"));
    }
}

#[test]
fn startup_alt_screen_toast_covers_plain_shells() {
    let toasts = alt_screen_toasts(
        "startup-alt-shell",
        None,
        &["\x1b[?1049h"],
        std::time::Duration::ZERO,
    );
    assert_eq!(toasts.len(), 1);
}

#[test]
fn alt_screen_after_the_startup_window_does_not_toast() {
    let toasts = alt_screen_toasts(
        "late-alt-toast",
        None,
        &["\x1b[?1049h"],
        std::time::Duration::from_secs(3600),
    );
    assert!(
        toasts.is_empty(),
        "vim/less later in the session: {toasts:?}"
    );
}

#[test]
fn alt_screen_entered_and_left_in_one_chunk_does_not_toast() {
    let toasts = alt_screen_toasts(
        "probe-alt-toast",
        Some("codex"),
        &["\x1b[?1049h\x1b[?1049l"],
        std::time::Duration::ZERO,
    );
    assert!(toasts.is_empty(), "transient probe: {toasts:?}");
}

#[test]
fn alt_screen_toast_text_names_the_fix_per_agent() {
    let claude = alt_screen_toast_message("s", Some("claude"));
    assert!(claude.contains("CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN"));
    assert!(claude.contains("CLAUDE_CODE_DISABLE_AGENT_VIEW"));
    assert!(alt_screen_toast_message("s", Some("codex")).contains("--no-alt-screen"));
    assert!(alt_screen_toast_message("s", Some("opencode")).contains("--mini"));
    for agent in [None, Some("opencode")] {
        let text = alt_screen_toast_message("s", agent);
        assert!(text.contains("scrollback"), "{agent:?}: {text}");
        assert!(text.contains("state detection"), "{agent:?}: {text}");
    }
}

fn fixture_rows(fixture: &str) -> Vec<String> {
    fixture
        .trim_end_matches('\n')
        .lines()
        .map(str::to_string)
        .collect()
}

/// The interactive-path threads raise their QoS to USER_INTERACTIVE. Verify
/// the syscall actually takes effect by reading the class back on the same
/// thread (default QoS for a fresh test thread is *not* USER_INTERACTIVE).
#[cfg(target_os = "macos")]
#[test]
fn raises_thread_to_user_interactive_qos() {
    // Run on a dedicated thread so we don't leave the test runner's worker
    // permanently bumped.
    let observed = std::thread::spawn(|| {
        raise_thread_for_interactive_io();
        thread_qos::current_qos_class()
    })
    .join()
    .expect("qos probe thread panicked");
    // QOS_CLASS_USER_INTERACTIVE == 0x21.
    assert_eq!(
        observed, 0x21,
        "thread QoS was not raised to USER_INTERACTIVE"
    );
}

/// A keystroke borrows a thread from the shared tokio blocking pool and gives
/// it back. Bumping that thread's QoS without putting it back promotes the
/// pool itself: the next git walk, content-index build, or config write to
/// land on that thread runs in the interactive band forever after — the one
/// band the keystroke path needs kept clear.
#[cfg(target_os = "macos")]
#[test]
fn a_keystroke_gives_the_shared_blocking_thread_back_at_its_original_qos() {
    // The whole pair, not just the class: restoring the band while dropping
    // the relative priority is still handing back a thread that is not the
    // one we borrowed, and a class-only assertion cannot see it.
    let (before, during, after) = std::thread::spawn(|| {
        let before = thread_qos::current_qos_pair();
        let during = {
            let _boost = interactive_io_boost();
            thread_qos::current_qos_pair()
        };
        (before, during, thread_qos::current_qos_pair())
    })
    .join()
    .expect("qos probe thread panicked");
    // QOS_CLASS_USER_INTERACTIVE == 0x21.
    assert_eq!(
        during.0, 0x21,
        "keystroke did not run in the interactive band"
    );
    assert_ne!(before.0, 0x21, "probe thread started already bumped");
    assert_eq!(
        after, before,
        "the blocking-pool thread stayed promoted after the keystroke"
    );
}

/// The restore is a `Drop`, so the path that matters most is the one nobody
/// writes on purpose: a panic inside the write. `spawn_blocking` catches it
/// and returns the thread to the pool either way, so a boost that only
/// unwound on the happy path would promote the pool exactly when something
/// is already going wrong.
#[cfg(target_os = "macos")]
#[test]
fn a_panicking_keystroke_still_gives_the_thread_back_at_its_original_qos() {
    let (before, after) = std::thread::spawn(|| {
        let before = thread_qos::current_qos_pair();
        let panicked = std::panic::catch_unwind(|| {
            let _boost = interactive_io_boost();
            panic!("write failed mid-keystroke");
        });
        assert!(panicked.is_err(), "the probe did not actually panic");
        (before, thread_qos::current_qos_pair())
    })
    .join()
    .expect("qos probe thread panicked");
    assert_ne!(before.0, 0x21, "probe thread started already bumped");
    assert_eq!(
        after, before,
        "a panicking keystroke left the blocking-pool thread promoted"
    );
}

/// The reader thread runs its whole body inside `catch_unwind`, and the
/// `running.store(false)` that stops the frame ticker and the 1 Hz silence
/// timer sits INSIDE that closure. A panic skips it: the ticker keeps waking
/// ~62 times a second and the tokio timer keeps ticking for the life of the
/// process, and the ticker never reaches the code after its loop that removes
/// the session's `grid_frame_dirty` / `sync_update_active` entries.
///
/// Liveness is read off the two things each loop owns: the ticker removes its
/// map entries only after the loop ends, and the silence timer holds a clone
/// of the `SilenceState` Arc that teardown drops from `silence_states`.
#[tokio::test(flavor = "current_thread", start_paused = false)]
async fn a_reader_panic_stops_the_ticker_and_the_silence_timer() {
    const PAYLOAD: &str = "simulated PTY reader panic";

    struct PanicOnRead(Arc<AtomicBool>);
    impl Read for PanicOnRead {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            while !self.0.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("{PAYLOAD}");
        }
    }

    // The injected panic is the fixture, not a failure. Swallow that one
    // payload so the suite prints no stray backtrace, record that it fired so
    // the test still proves the panic path ran, and delegate anything else.
    let observed = Arc::new(AtomicBool::new(false));
    let seen = observed.clone();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info
            .payload()
            .downcast_ref::<String>()
            .is_some_and(|s| s == PAYLOAD)
        {
            seen.store(true, Ordering::Relaxed);
        } else {
            previous(info);
        }
    }));

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "reader-panic-session".to_string();
    let detonate = Arc::new(AtomicBool::new(false));
    spawn_reader_thread(
        Box::new(PanicOnRead(detonate.clone())),
        Arc::new(AtomicBool::new(false)),
        sid.clone(),
        state.clone(),
        None,
    );

    // Take the handle BEFORE the panic: teardown removes the map entry, so
    // afterwards the only clones left are this one and the timer's.
    let silence = state
        .session_maps
        .silence_states
        .get(&sid)
        .map(|e| Arc::clone(e.value()))
        .expect("silence state is registered before the threads start");
    assert!(
        state.grid.frame_dirty.contains_key(&sid)
            && state.grid.sync_update_active.contains_key(&sid)
            && state.grid.input_frame_priority.contains_key(&sid),
        "precondition: the ticker owns both per-session entries"
    );

    detonate.store(true, Ordering::Relaxed);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let ticker_alive = state.grid.frame_dirty.contains_key(&sid)
            || state.grid.sync_update_active.contains_key(&sid)
            || state.grid.input_frame_priority.contains_key(&sid);
        let timer_alive = Arc::strong_count(&silence) > 1;
        if !ticker_alive && !timer_alive {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reader panic leaked: ticker still live={ticker_alive}, \
                 1 Hz timer still live={timer_alive} ({} silence refs)",
            Arc::strong_count(&silence)
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert!(
        observed.load(Ordering::Relaxed),
        "the injected reader panic never fired — the test proved nothing"
    );
    let _ = std::panic::take_hook();
}

/// `pending_scroll` is the target `terminal_scroll_to_offset` writes on both
/// transports and the ticker consumes. It used to be created by
/// `subscribe_terminal_grid`, a desktop-only Tauri command, so a session nothing
/// desktop had ever rendered had no entry to write to at all — the wheel and the
/// scrollbar drag in browser mode wrote nowhere and answered ok. It belongs to
/// the session, like the `grid_frame_dirty` flag the same handler sets, and the
/// only funnel every creation path shares is `spawn_reader_thread`.
#[tokio::test(flavor = "current_thread", start_paused = false)]
async fn a_session_owns_its_pending_scroll_entry_from_the_start() {
    struct EofReader;
    impl Read for EofReader {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Ok(0)
        }
    }

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "pending-scroll-owner".to_string();
    spawn_reader_thread(
        Box::new(EofReader),
        Arc::new(AtomicBool::new(false)),
        sid.clone(),
        state.clone(),
        None,
    );

    assert!(
        state.grid.pending_scroll.contains_key(&sid),
        "a session with no desktop grid subscriber has nowhere to record a scroll"
    );
}

/// `take_pending_scroll` is the frame ticker's ONLY consumer of `pending_scroll`
/// — its swap-to-`-1` is what makes "latest wins" true (see its own doc
/// comment) and is exactly the contract the alt-screen-transition fix above
/// relies on staying intact. Had zero direct test coverage before this —
/// closing that gap alongside the alt-screen fix rather than leaving this
/// closely-related piece of the same mechanism untested.
#[test]
fn take_pending_scroll_consumes_the_target_exactly_once() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "take-pending-scroll";
    state
        .grid
        .pending_scroll
        .insert(sid.to_string(), Arc::new(AtomicI64::new(-1)));

    assert_eq!(
        take_pending_scroll(&state, sid),
        None,
        "the -1 sentinel means nothing is pending"
    );

    state
        .grid
        .pending_scroll
        .get(sid)
        .unwrap()
        .store(17, Ordering::Relaxed);
    assert_eq!(take_pending_scroll(&state, sid), Some(17));
    assert_eq!(
        take_pending_scroll(&state, sid),
        None,
        "a target is applied at most once — the swap must reset the slot to -1"
    );
}

#[test]
fn take_pending_scroll_returns_none_for_an_unknown_session() {
    let state = crate::state::tests_support::make_test_app_state();
    assert_eq!(take_pending_scroll(&state, "does-not-exist"), None);
}

/// Regression test for the alt-screen `pending_scroll` race fixed in
/// `c4f3875a6`: a wheel/scrollbar target computed against the OLD grid must
/// be discarded, not replayed against the NEW one, when `swap_alt()` runs in
/// between (entering/exiting an app's alternate screen — e.g. launching or
/// quitting Claude Code). `clear_pending_scroll_on_alt_screen_transition`'s
/// own unit tests (`pending_scroll_alt_screen_tests`, below `take_pending_scroll`)
/// cover that extracted helper in isolation; THIS drives the real
/// `ChunkProcessor::process_chunk` end-to-end, so a wiring bug at its call
/// site (wrong variable passed, `last_grid_alt_screen` never threaded) would
/// be caught too — the exact "caller coverage" gap a pure unit test on the
/// helper alone would miss.
#[test]
fn process_chunk_clears_stale_pending_scroll_across_a_real_alt_screen_swap() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "alt-screen-scroll-race";
    state.grid.vt_log_buffers.insert(
        sid.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    state
        .grid
        .pending_scroll
        .insert(sid.to_string(), Arc::new(AtomicI64::new(-1)));
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    let mut processor = ChunkProcessor::new(None, None);
    let pending = || state.grid.pending_scroll.get(sid).unwrap();

    // A gesture computed against the primary screen, still in flight when
    // Claude Code launches (entering the alternate screen).
    pending().store(42, Ordering::Relaxed);
    processor.process_chunk("\x1b[?1049h", &silence, sid, &state);
    assert_eq!(
        pending().load(Ordering::Relaxed),
        -1,
        "a stale scroll target from before an alt-screen swap must be discarded, \
         not replayed against the new grid"
    );

    // Same on the way back out (quitting Claude Code, exiting the alternate
    // screen) — the transition direction must not matter.
    pending().store(7, Ordering::Relaxed);
    processor.process_chunk("\x1b[?1049l", &silence, sid, &state);
    assert_eq!(
        pending().load(Ordering::Relaxed),
        -1,
        "a stale scroll target from before an alt-screen exit must be discarded too"
    );

    // Negative control: an ordinary chunk with no alt-screen transition must
    // leave a legitimately still-pending target alone.
    pending().store(55, Ordering::Relaxed);
    processor.process_chunk("just some output\r\n", &silence, sid, &state);
    assert_eq!(
        pending().load(Ordering::Relaxed),
        55,
        "a chunk with no alt-screen transition must not touch pending_scroll"
    );
}

#[test]
fn grid_send_min_interval_policy() {
    // Short burst, no typing → no floor: full-speed for low latency.
    assert_eq!(grid_send_min_interval_ms(false, 0), 0);
    assert_eq!(grid_send_min_interval_ms(false, 5), 0);
    // Sustained animation (dirty ≥ 6 ticks), no typing → ~30 fps floor.
    assert_eq!(grid_send_min_interval_ms(false, 6), 33);
    assert_eq!(grid_send_min_interval_ms(false, 1000), 33);
    // Typing under load → ~20 fps floor, regardless of dirty_run (even a
    // short burst), because keystroke latency is what we protect.
    assert_eq!(grid_send_min_interval_ms(true, 0), 50);
    assert_eq!(grid_send_min_interval_ms(true, 1000), 50);
    // Typing floor must be the more aggressive (larger interval) of the two.
    assert!(grid_send_min_interval_ms(true, 1000) > grid_send_min_interval_ms(false, 1000));
}

#[test]
fn system_load_per_core_is_non_negative_and_finite() {
    // Links libc getloadavg/sysconf on Unix; returns 0.0 elsewhere. Either
    // way it must be a sane, non-negative, finite ratio.
    let v = system_load_per_core();
    assert!(v.is_finite());
    assert!(v >= 0.0);
}

#[test]
fn clean_action_required_title_strips_marker_spinner_and_separators() {
    // Real grok permission-prompt title (captured live).
    assert_eq!(
        clean_action_required_title(
            "⚠ Action Required - ⠙ - Running: echo hello - Execute Shell Command"
        ),
        "Running: echo hello - Execute Shell Command"
    );
}

#[test]
fn clean_action_required_title_handles_each_spinner_frame() {
    // Title repaints with a different braille frame each tick; cleaned output is stable.
    for frame in ["⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇"] {
        assert_eq!(
            clean_action_required_title(&format!("⚠ Action Required - {frame} - Running: ls")),
            "Running: ls"
        );
    }
}

#[test]
fn clean_action_required_title_fallback_when_empty() {
    assert_eq!(
        clean_action_required_title("⚠ Action Required - ⠙ - "),
        "grok is awaiting approval"
    );
}

#[test]
fn test_parse_osc133_exit_code() {
    assert_eq!(parse_osc133_exit_code('D', "0"), Some(0));
    assert_eq!(parse_osc133_exit_code('D', "127"), Some(127));
    assert_eq!(parse_osc133_exit_code('D', ""), None);
    assert_eq!(parse_osc133_exit_code('A', "0"), None);
}

/// Catches: OSC 7770 from ego being ignored for question suppression because the
/// user never set `hook_instrumentation` — ego has no hook to configure.
#[test]
fn test_ego_is_always_hook_instrumented() {
    let agents = crate::config::AgentsConfig::default();
    assert!(hook_instrumented_for(&agents, Some("ego")));
}

// Catches: a saved hook preference disables heuristic questions on native Windows.
#[test]
fn windows_saved_hooks_keep_heuristic_detection_and_native_ego() {
    let mut agents = crate::config::AgentsConfig::default();
    for preference in [None, Some(true), Some(false)] {
        for agent in ["claude", "codex", "agy", "grok", "opencode", "pi"] {
            agents.agents.insert(
                agent.into(),
                crate::config::AgentSettings {
                    hook_instrumentation: preference,
                    native_status_signals: preference,
                    ..Default::default()
                },
            );
            let instrumented = hook_instrumented_on(&agents, Some(agent), true);
            assert!(
                !suppress_heuristic_question(
                    instrumented,
                    &ParsedEvent::Question {
                        prompt_text: "Approve this action?".into(),
                        confident: true,
                    }
                ),
                "{agent}/{preference:?}"
            );
        }
        assert!(hook_instrumented_on(&agents, Some("ego"), true));
    }
    assert!(!hook_instrumented_on(&agents, None, true));
}

// --- parse_osc7_cwd tests (story 1558-81bb) ---

#[test]
fn osc7_simple_path() {
    assert_eq!(
        parse_osc7_cwd("file://hostname/Users/me"),
        Ok("/Users/me".into())
    );
}

#[test]
fn osc7_empty_hostname() {
    assert_eq!(parse_osc7_cwd("file:///home/user"), Ok("/home/user".into()));
}

#[test]
fn osc7_localhost() {
    assert_eq!(
        parse_osc7_cwd("file://localhost/tmp/foo"),
        Ok("/tmp/foo".into())
    );
}

#[test]
fn osc7_trailing_slash_stripped() {
    assert_eq!(
        parse_osc7_cwd("file:///home/user/"),
        Ok("/home/user".into())
    );
}

#[test]
fn osc7_root_path_preserved() {
    assert_eq!(parse_osc7_cwd("file:///"), Ok("/".into()));
}

#[test]
fn osc7_percent_encoded_space() {
    assert_eq!(
        parse_osc7_cwd("file:///home/user/my%20project"),
        Ok("/home/user/my project".into()),
    );
}

#[test]
fn osc7_percent_encoded_special_chars() {
    assert_eq!(
        parse_osc7_cwd("file:///tmp/%E2%9C%93"),
        Ok("/tmp/\u{2713}".into()),
    );
}

#[test]
fn osc7_missing_scheme() {
    assert!(parse_osc7_cwd("/home/user").is_err());
}

#[test]
fn osc7_wrong_scheme() {
    assert!(parse_osc7_cwd("http://localhost/foo").is_err());
}

#[test]
fn osc7_invalid_percent_encoding() {
    assert!(parse_osc7_cwd("file:///home/%GG").is_err());
}

// --- TurnEvidence / EvidenceRank / decide() tests ---
//
// `record_busy`/`record_idle`/`record_awaiting`/`force_idle` are the rank-gate
// primitives every busy/idle/awaiting transition routes through (#744-138c);
// `decide()` is the sole arbiter reading the result. Both were previously
// exercised only indirectly through `SilenceState` in integration-shaped
// tests — no test asserted the `bool` a recorder returns, which is exactly
// the rejection path the state-explain feature's decision trail needs to
// report faithfully.

#[test]
fn record_busy_accepts_when_no_idle_or_busy_held() {
    let mut ev = TurnEvidence::default();
    assert!(ev.record_busy(EvidenceRank::Screen, "working-screen"));
}

#[test]
fn record_busy_rejected_by_strictly_higher_idle() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Protocol, "hook-idle");
    assert!(
        !ev.record_busy(EvidenceRank::Screen, "working-screen"),
        "a Screen-rank busy must not reopen a Protocol-rank idle turn"
    );
}

#[test]
fn record_busy_accepted_at_equal_rank_and_clears_idle() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Protocol, "hook-idle");
    assert!(
        ev.record_busy(EvidenceRank::Protocol, "hook-busy"),
        "equal-rank busy must be accepted, not just strictly-higher"
    );
    assert!(
        !ev.idle_confirmed(),
        "busy must clear the held idle evidence"
    );
}

#[test]
fn record_busy_rejected_by_strictly_higher_busy_no_downgrade() {
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    assert!(
        !ev.record_busy(EvidenceRank::Screen, "working-screen"),
        "a weaker busy source must not downgrade already-held busy evidence"
    );
}

#[test]
fn record_idle_rejected_by_strictly_higher_busy() {
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    assert!(
        !ev.record_idle(EvidenceRank::Screen, "agent-ready-screen"),
        "a Screen-rank idle must not close a Protocol-rank busy turn"
    );
}

#[test]
fn record_idle_accepted_at_equal_rank_and_clears_busy() {
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    assert!(ev.record_idle(EvidenceRank::Protocol, "hook-idle"));
    assert!(ev.idle_confirmed());
}

#[test]
fn record_idle_preserves_at_across_repeated_same_rank_source() {
    // The `AGENT_READY_CONFIRM` debounce clock: repeated observations of the
    // identical (rank, source) must not reset the "since when" timestamp, or
    // a ready screen that keeps repainting would never accumulate enough age
    // to confirm.
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Screen, "agent-ready-screen");
    let first_at = ev.idle.expect("idle evidence recorded").at;
    std::thread::sleep(std::time::Duration::from_millis(5));
    ev.record_idle(EvidenceRank::Screen, "agent-ready-screen");
    let second_at = ev.idle.expect("idle evidence recorded").at;
    assert_eq!(
        first_at, second_at,
        "repeated same (rank, source) idle observation must preserve its original `at`"
    );
}

#[test]
fn record_idle_new_source_at_same_rank_resets_at() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Screen, "agent-ready-screen");
    let first_at = ev.idle.expect("idle evidence recorded").at;
    std::thread::sleep(std::time::Duration::from_millis(5));
    ev.record_idle(EvidenceRank::Screen, "interrupted-screen");
    let second_at = ev.idle.expect("idle evidence recorded").at;
    assert!(
        second_at > first_at,
        "a different source at the same rank is a new observation, not a repeat"
    );
}

#[test]
fn force_idle_bypasses_the_busy_rank_gate() {
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    let evidence = ev.force_idle(EvidenceRank::Screen, "restored-confirmed-idle");
    assert_eq!(evidence.rank, EvidenceRank::Screen);
    assert_eq!(evidence.source, "restored-confirmed-idle");
    assert!(
        ev.idle_confirmed(),
        "force_idle must record idle unconditionally, bypassing record_idle's busy-rank gate"
    );
}

#[test]
fn force_idle_preserves_at_across_repeated_same_rank_source() {
    let mut ev = TurnEvidence::default();
    let first = ev.force_idle(EvidenceRank::Silence, "silence-timeout-agent");
    std::thread::sleep(std::time::Duration::from_millis(5));
    let second = ev.force_idle(EvidenceRank::Silence, "silence-timeout-agent");
    assert_eq!(first.at, second.at);
}

#[test]
fn clear_idle_drops_idle_without_recording_busy() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Screen, "agent-ready-screen");
    ev.clear_idle();
    assert!(!ev.idle_confirmed());
    assert!(
        ev.busy.is_none(),
        "clear_idle must not record busy evidence"
    );
}

#[test]
fn record_awaiting_rejected_by_strictly_higher_rank() {
    let mut ev = TurnEvidence::default();
    ev.record_awaiting(EvidenceRank::Protocol, "hook-awaiting");
    assert!(
        !ev.record_awaiting(EvidenceRank::Screen, "footer-heuristic"),
        "a low-confidence screen-scrape must not overwrite a confident protocol question"
    );
    assert_eq!(ev.awaiting_rank(), Some(EvidenceRank::Protocol));
}

#[test]
fn record_awaiting_accepted_at_equal_rank_updates_source() {
    let mut ev = TurnEvidence::default();
    ev.record_awaiting(EvidenceRank::Protocol, "hook-awaiting");
    assert!(
        ev.record_awaiting(EvidenceRank::Protocol, "hook-awaiting-updated"),
        "same-rank awaiting must update, not just strictly-higher"
    );
}

#[test]
fn clear_awaiting_drops_it_regardless_of_rank() {
    let mut ev = TurnEvidence::default();
    ev.record_awaiting(EvidenceRank::Protocol, "hook-awaiting");
    ev.clear_awaiting();
    assert_eq!(ev.awaiting_rank(), None);
}

#[test]
fn idle_confirmed_true_for_silence_timeout_shell_at_silence_rank() {
    // A plain (non-agent) shell's silence timeout IS confirmed idle — the one
    // exception at `Silence` rank, which is otherwise the weakest evidence.
    let mut ev = TurnEvidence::default();
    ev.force_idle(EvidenceRank::Silence, "silence-timeout-shell");
    assert!(
        ev.idle_confirmed(),
        "silence-timeout-shell at Silence rank must read as confirmed idle"
    );
}

#[test]
fn idle_confirmed_false_for_silence_timeout_agent_at_silence_rank() {
    // An agent silence timeout with no screen confirmation is explicitly NOT
    // confirmed (mirrors the pre-#744-138c `idle_confirmed`) — silence alone
    // is not enough evidence for an agent, only for a plain shell.
    let mut ev = TurnEvidence::default();
    ev.force_idle(EvidenceRank::Silence, "silence-timeout-agent");
    assert!(
        !ev.idle_confirmed(),
        "silence-timeout-agent at Silence rank must NOT read as confirmed idle"
    );
}

#[test]
fn idle_confirmed_true_for_any_source_above_silence_rank() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Screen, "agent-ready-screen");
    assert!(ev.idle_confirmed());
}

#[test]
fn idle_confirmed_false_with_no_idle_evidence() {
    let ev = TurnEvidence::default();
    assert!(!ev.idle_confirmed());
}

// --- decide() truth table ---
//
// The single arbiter every busy/idle transition site routes through
// (pty.rs's `decide()`) had zero direct tests before this — only 4 production
// call sites and one doc-comment mention. Pin its full 4-cell truth table.

#[test]
fn decide_returns_to_idle_when_shell_busy_and_idle_evidence_held() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Protocol, "hook-idle");
    match decide(&ev, true, std::time::Instant::now()) {
        Some(Transition::ToIdle(evidence)) => assert_eq!(evidence.source, "hook-idle"),
        other => panic!("expected ToIdle, got {other:?}"),
    }
}

#[test]
fn decide_returns_none_when_shell_busy_and_no_idle_evidence() {
    let ev = TurnEvidence::default();
    assert!(decide(&ev, true, std::time::Instant::now()).is_none());
}

#[test]
fn decide_returns_to_busy_when_shell_idle_and_busy_evidence_held() {
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    match decide(&ev, false, std::time::Instant::now()) {
        // Main's `Transition::ToBusy` carries no evidence (only `ToIdle` does).
        Some(Transition::ToBusy) => assert_eq!(ev.busy.unwrap().source, "hook-busy"),
        other => panic!("expected ToBusy, got {other:?}"),
    }
}

#[test]
fn decide_returns_none_when_shell_idle_and_no_busy_evidence() {
    let ev = TurnEvidence::default();
    assert!(decide(&ev, false, std::time::Instant::now()).is_none());
}

#[test]
fn decide_ignores_busy_evidence_while_shell_already_busy() {
    // decide() only ever proposes a transition AWAY from the current shell
    // state — held busy evidence while the shell already reads busy must not
    // produce a (redundant) ToBusy.
    let mut ev = TurnEvidence::default();
    ev.record_busy(EvidenceRank::Protocol, "hook-busy");
    assert!(decide(&ev, true, std::time::Instant::now()).is_none());
}

#[test]
fn decide_ignores_idle_evidence_while_shell_already_idle() {
    let mut ev = TurnEvidence::default();
    ev.record_idle(EvidenceRank::Protocol, "hook-idle");
    assert!(decide(&ev, false, std::time::Instant::now()).is_none());
}

// --- SilenceState tests ---

#[test]
fn test_silence_state_no_pending_returns_none() {
    let mut s = SilenceState::new();
    assert!(s.check_silence().is_none());
}

// --- DecisionTrail tests (state-explain feature) ---
//
// The trail's single most valuable field is a REJECTED attempt's
// `outranked_by` — otherwise invisible, since every pre-existing call site
// discarded `record_busy`/`record_idle`'s returned `bool`. Reproduce the
// actual failure mode a stuck badge comes from: a weak attempt rejected by
// already-held stronger evidence.

#[test]
fn trail_records_a_rejected_busy_attempt_with_outranked_by() {
    let mut s = SilenceState::new();
    s.record_idle(EvidenceRank::Protocol, "hook-idle");
    let accepted = s.record_busy(EvidenceRank::Screen, "working-screen");
    assert!(
        !accepted,
        "Screen-rank busy must not reopen a Protocol-rank idle turn"
    );

    let last = s.trail.entries().last().expect("a trail entry was pushed");
    assert_eq!(last.kind, TrailKind::Busy);
    assert_eq!(last.rank, Some(EvidenceRank::Screen));
    assert_eq!(last.source, Some("working-screen"));
    assert!(!last.accepted);
    assert_eq!(
        last.outranked_by,
        Some((EvidenceRank::Protocol, "hook-idle")),
        "a rejection must name the evidence that outranked it"
    );
}

/// Code-review-caught gap: `record_awaiting`/`clear_awaiting` were not
/// wrapped with trail logging like their busy/idle siblings, so a rejected
/// awaiting attempt — a low-confidence screen-scrape question blocked by an
/// already-held confident one — never showed up in the trail at all.
#[test]
fn trail_records_a_rejected_awaiting_attempt_with_outranked_by() {
    let mut s = SilenceState::new();
    s.record_awaiting(EvidenceRank::Protocol, "hook-awaiting");
    let accepted = s.record_awaiting(EvidenceRank::Screen, "footer-heuristic");
    assert!(
        !accepted,
        "a low-confidence screen-scrape must not overwrite a confident protocol question"
    );

    let last = s.trail.entries().last().expect("a trail entry was pushed");
    assert_eq!(last.kind, TrailKind::Awaiting);
    assert_eq!(last.rank, Some(EvidenceRank::Screen));
    assert_eq!(last.source, Some("footer-heuristic"));
    assert!(!last.accepted);
    assert_eq!(
        last.outranked_by,
        Some((EvidenceRank::Protocol, "hook-awaiting"))
    );
}

#[test]
fn trail_records_clear_awaiting() {
    let mut s = SilenceState::new();
    s.record_awaiting(EvidenceRank::Protocol, "hook-awaiting");
    s.clear_awaiting();

    let last = s.trail.entries().last().expect("a trail entry was pushed");
    assert_eq!(last.kind, TrailKind::ClearAwaiting);
    assert!(last.accepted);
    assert_eq!(last.outranked_by, None);
}

#[test]
fn trail_records_an_accepted_attempt_with_no_outranked_by() {
    let mut s = SilenceState::new();
    let accepted = s.record_busy(EvidenceRank::Protocol, "hook-busy");
    assert!(accepted);

    let last = s.trail.entries().last().expect("a trail entry was pushed");
    assert!(last.accepted);
    assert_eq!(last.outranked_by, None);
}

/// Regression for a real bug a review pass caught: `note_busy_evidence()`'s
/// `clear_idle()` call (and repeated `record_busy` re-affirmation of the
/// same evidence) fires on essentially every PTY chunk of a busy streaming
/// turn, so without deduplication the bounded ring fills with identical
/// no-op entries within a handful of calls — evicting the one rejected
/// attempt someone opened the dump to find. A repeated identical outcome
/// must collapse into the existing entry, not push a new one.
#[test]
fn trail_collapses_repeated_identical_clear_idle_into_one_entry() {
    let mut s = SilenceState::new();
    for _ in 0..10 {
        s.clear_idle();
    }
    let entries: Vec<&TrailEntry> = s.trail.entries().collect();
    assert_eq!(
        entries.len(),
        1,
        "10 identical no-op clear_idle calls must collapse to a single trail entry"
    );
    assert_eq!(entries[0].kind, TrailKind::ClearIdle);
}

#[test]
fn trail_collapses_repeated_identical_busy_reaffirmation_into_one_entry() {
    let mut s = SilenceState::new();
    for _ in 0..10 {
        s.record_busy(EvidenceRank::Screen, "real-activity");
    }
    let entries: Vec<&TrailEntry> = s.trail.entries().collect();
    assert_eq!(
        entries.len(),
        1,
        "10 identical accepted busy re-affirmations must collapse to a single trail entry"
    );
}

/// A rejection that keeps repeating (the same weak attempt blocked by the
/// same held evidence, on every chunk) must ALSO collapse — repeating it 50
/// times isn't more informative than showing it once, and it would
/// otherwise flood the ring exactly like the accepted-evidence case above.
#[test]
fn trail_collapses_repeated_identical_rejection_into_one_entry() {
    let mut s = SilenceState::new();
    s.record_idle(EvidenceRank::Protocol, "hook-idle");
    for _ in 0..10 {
        s.record_busy(EvidenceRank::Screen, "working-screen");
    }
    let entries: Vec<&TrailEntry> = s.trail.entries().collect();
    // One entry for the initial accepted idle, one for the (collapsed)
    // repeated rejection.
    assert_eq!(entries.len(), 2);
    let rejection = entries.last().unwrap();
    assert!(!rejection.accepted);
    assert_eq!(
        rejection.outranked_by,
        Some((EvidenceRank::Protocol, "hook-idle"))
    );
}

/// A genuinely DIFFERENT outcome right after a repeat must still push a new
/// entry — dedup only collapses an exact repeat of the immediately
/// preceding one, it must never suppress a real transition.
#[test]
fn trail_does_not_collapse_a_genuinely_different_outcome() {
    let mut s = SilenceState::new();
    s.record_busy(EvidenceRank::Screen, "real-activity");
    s.record_busy(EvidenceRank::Screen, "real-activity"); // repeat, collapses
    s.record_idle(EvidenceRank::Protocol, "hook-idle"); // genuinely different
    let entries: Vec<&TrailEntry> = s.trail.entries().collect();
    assert_eq!(
        entries.len(),
        2,
        "the real transition must not be swallowed by dedup"
    );
    assert_eq!(entries[0].kind, TrailKind::Busy);
    assert_eq!(entries[1].kind, TrailKind::Idle);
}

#[test]
fn trail_marks_force_idle_entries_as_forced() {
    let mut s = SilenceState::new();
    s.force_idle(EvidenceRank::Screen, "agent-ready-screen");

    let last = s.trail.entries().last().expect("a trail entry was pushed");
    assert_eq!(last.kind, TrailKind::Idle);
    assert!(
        last.forced,
        "force_idle entries must be distinguishable from record_idle"
    );
    assert!(last.accepted, "force_idle always accepts");
}

#[test]
fn trail_records_user_submit_as_a_turn_boundary_marker() {
    let mut s = SilenceState::new();
    s.note_user_submission(true);

    let kinds: Vec<TrailKind> = s.trail.entries().map(|e| e.kind).collect();
    assert!(
        kinds.contains(&TrailKind::UserSubmit),
        "note_user_submission must push a turn-boundary marker: {kinds:?}"
    );
}

#[test]
fn trail_ring_is_bounded_and_drops_oldest_first() {
    let mut s = SilenceState::new();
    // Push well past capacity with alternating busy/idle so every call is
    // accepted (no rank gate blocks it) and therefore actually pushes.
    for i in 0..(TRAIL_CAPACITY * 2) {
        if i % 2 == 0 {
            s.record_busy(EvidenceRank::Protocol, "hook-busy");
        } else {
            s.record_idle(EvidenceRank::Protocol, "hook-idle");
        }
    }
    let entries: Vec<&TrailEntry> = s.trail.entries().collect();
    assert_eq!(
        entries.len(),
        TRAIL_CAPACITY,
        "ring must stay bounded at capacity"
    );
}

// --- explain_session_state_impl tests (state-explain feature, Phase 3) ---

#[test]
fn explain_session_state_decide_now_matches_an_independent_decide_call() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "explain-test-session";

    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            turn_epoch: 1,
            ..Default::default()
        },
    );
    state.session_maps.shell_states.insert(
        session_id.into(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );
    let mut silence = SilenceState::new();
    silence.record_idle(EvidenceRank::Protocol, "hook-idle");
    let evidence_snapshot = silence.evidence.clone();
    state.session_maps.silence_states.insert(
        session_id.into(),
        std::sync::Arc::new(parking_lot::Mutex::new(silence)),
    );

    let explain = explain_session_state_impl(&state, session_id)
        .expect("explain_session_state_impl should find the session");

    // Independent decide() call on the same evidence, for comparison — the
    // whole point of `decide_now` is that it can never disagree with a
    // fresh call against the same inputs.
    let expected = match decide(&evidence_snapshot, true, std::time::Instant::now()) {
        Some(Transition::ToBusy) => Some("to_busy"),
        Some(Transition::ToIdle(_)) => Some("to_idle"),
        None => None,
    };
    assert_eq!(explain.evidence.decide_now, expected);
    assert_eq!(explain.evidence.decide_now, Some("to_idle"));
    assert_eq!(
        explain.evidence.idle,
        Some(EvidenceSnapshot {
            rank: "protocol",
            source: "hook-idle",
            age_ms: explain.evidence.idle.as_ref().unwrap().age_ms,
        })
    );

    // agent_state_rung must match session_state_with_shell_detailed's own
    // answer for the identical inputs — the two must never disagree.
    let (_, rung, ..) = state
        .session_state_with_shell_detailed(session_id)
        .expect("session_state_with_shell_detailed should find the session");
    assert_eq!(explain.visible.agent_state_rung, rung);
}

#[test]
fn explain_session_state_surfaces_a_rejected_trail_entry() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "explain-test-rejection";

    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );
    state.session_maps.shell_states.insert(
        session_id.into(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );
    let mut silence = SilenceState::new();
    silence.record_idle(EvidenceRank::Protocol, "hook-idle");
    silence.record_busy(EvidenceRank::Screen, "working-screen");
    state.session_maps.silence_states.insert(
        session_id.into(),
        std::sync::Arc::new(parking_lot::Mutex::new(silence)),
    );

    let explain = explain_session_state_impl(&state, session_id)
        .expect("explain_session_state_impl should find the session");

    let rejected = explain
        .trail
        .iter()
        .find(|e| !e.accepted)
        .expect("the rejected busy attempt must appear in the trail");
    assert_eq!(rejected.kind, "busy");
    assert_eq!(rejected.source, Some("working-screen"));
    assert_eq!(
        rejected.outranked_by,
        Some(RankedSource {
            rank: "protocol",
            source: "hook-idle",
        })
    );
}

#[test]
fn explain_session_state_returns_none_for_an_unknown_session() {
    let state = crate::state::tests_support::make_test_app_state();
    assert!(explain_session_state_impl(&state, "no-such-session").is_none());
}

/// `agent_session_id` exists specifically so a pasted `explain_state` snapshot
/// can be joined directly against a hook transcript (e.g. `hook-debug.log`)
/// without re-deriving the mapping via the pid registry — it must round-trip
/// unchanged from `SessionState`.
#[test]
fn explain_session_state_surfaces_the_hook_reported_agent_session_id() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "explain-agent-session-id-test";

    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            agent_session_id: Some("02fa3f80-c777-4277-9723-65fd872c46aa".into()),
            ..Default::default()
        },
    );
    state.session_maps.silence_states.insert(
        session_id.into(),
        std::sync::Arc::new(parking_lot::Mutex::new(SilenceState::new())),
    );

    let explain = explain_session_state_impl(&state, session_id)
        .expect("explain_session_state_impl should find the session");

    assert_eq!(
        explain.agent.agent_session_id.as_deref(),
        Some("02fa3f80-c777-4277-9723-65fd872c46aa")
    );
}

#[test]
fn test_tool_error_no_candidate_returns_none() {
    let mut s = SilenceState::new();
    assert!(s.check_tool_error(true).is_none());
}

#[test]
fn test_tool_error_fires_after_silence_threshold() {
    let mut s = SilenceState::new();
    s.mark_tool_error_candidate("Error: Exit code 128".to_string());
    // Force last_output_at past the threshold to simulate silence.
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert_eq!(
        s.check_tool_error(true),
        Some("Error: Exit code 128".to_string())
    );
    // Dedup: second call returns None (already emitted).
    assert!(s.check_tool_error(true).is_none());
}

#[test]
fn test_tool_error_waits_for_turn_end_while_agent_keeps_working() {
    // A failed tool call followed by model thinking is silent for longer than
    // the threshold, yet the agent continues on its own. Only a turn that
    // actually ended on the error may ask for the user.
    let mut s = SilenceState::new();
    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(
        s.check_tool_error(false).is_none(),
        "a busy agent must not raise a tool error"
    );
    assert_eq!(
        s.check_tool_error(true),
        Some("Error: Exit code 1".to_string()),
        "the candidate survives until the turn ends on it"
    );
}

#[test]
fn test_tool_error_recovery_clears_candidate() {
    let mut s = SilenceState::new();
    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.clear_tool_error_on_recovery();
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(
        s.check_tool_error(true).is_none(),
        "recovery must clear pending tool error"
    );
}

#[test]
fn test_tool_error_does_not_refire_same_line_after_recovery() {
    // Reproduces the scroll-induced re-fire bug: once an error has been
    // surfaced, scrolling the Ink TUI viewport re-introduces the error line
    // in `changed_rows`. `clear_tool_error_on_recovery` must NOT re-enable
    // notification for a line the user already saw.
    let mut s = SilenceState::new();
    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert_eq!(
        s.check_tool_error(true),
        Some("Error: Exit code 1".to_string()),
        "first occurrence must fire"
    );

    // Agent produced real output → recovery.
    s.clear_tool_error_on_recovery();

    // Viewport scrolls, same error line reappears in changed_rows.
    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(
        s.check_tool_error(true).is_none(),
        "same error line must not refire after recovery (scroll-induced)"
    );
}

#[test]
fn test_tool_error_refires_after_memory_reset() {
    // After the user submits a line (explicit re-engagement), a recurrence
    // of the same failure in a new turn must notify again.
    let mut s = SilenceState::new();
    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(s.check_tool_error(true).is_some());

    s.reset_tool_error_memory();

    s.mark_tool_error_candidate("Error: Exit code 1".to_string());
    s.last_output_at = std::time::Instant::now()
        - SILENCE_TOOL_ERROR_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert_eq!(
        s.check_tool_error(true),
        Some("Error: Exit code 1".to_string()),
        "after user input, same error text must be allowed to notify again"
    );
}

#[test]
fn test_is_retry_line_matches_connection_retries() {
    // Claude subagent SDK retry loop (the reported false-idle scenario).
    assert!(is_retry_line(
        "  Unable to connect to API (ECONNRESET) · Retrying in 0s · attempt 6/10"
    ));
    assert!(is_retry_line(
        "Teammate @spinach-mail-validate failed: API Error: Unable to connect to API (ConnectionRefused)"
    ));
    // Goose stream-error retry form.
    assert!(is_retry_line(
        "⚠  stream error: exceeded retry limit, last status: 401; retrying 5/5 in 3s…"
    ));
    // Non-retry prose / code must NOT latch busy — the N/M counter is required.
    assert!(!is_retry_line(
        "I'll be retrying the request in a moment if it fails."
    ));
    assert!(!is_retry_line(
        "let retrying = true; // attempt to reconnect"
    ));
    assert!(!is_retry_line(
        "Successfully connected to the API endpoint."
    ));
}

#[test]
fn test_api_retry_hold_active_then_expires() {
    let mut s = SilenceState::new();
    assert!(!s.is_api_retry_active(), "no hold armed initially");
    s.mark_api_retry();
    assert!(s.is_api_retry_active(), "hold active right after arming");
    // Simulate the hold window elapsing.
    s.api_retry_hold_until = Some(std::time::Instant::now() - std::time::Duration::from_millis(1));
    assert!(
        !s.is_api_retry_active(),
        "hold self-expires after AGENT_RETRY_HOLD"
    );
}

#[test]
fn test_api_retry_hold_cleared_on_recovery_and_user_input() {
    let mut s = SilenceState::new();
    s.mark_api_retry();
    // Real non-error output → agent recovered.
    s.clear_tool_error_on_recovery();
    assert!(!s.is_api_retry_active(), "recovery releases the retry hold");

    s.mark_api_retry();
    // User re-engages (submitted a line / Ctrl+C).
    s.reset_tool_error_memory();
    assert!(
        !s.is_api_retry_active(),
        "user input releases the retry hold"
    );
}

// --- is_tool_error_line tests ---

#[test]
fn test_tool_error_matches_claude_code_format() {
    // Claude Code prefixes tool-result rows with `⎿ `.
    assert!(is_tool_error_line("⎿  Error: Exit code 1"));
    assert!(is_tool_error_line("  ⎿  Error: Exit code 127"));
}

#[test]
fn test_tool_error_matches_bare_format() {
    assert!(is_tool_error_line("Error: Exit code 1"));
    assert!(is_tool_error_line("  Error: Exit code 128"));
}

#[test]
fn test_tool_error_rejects_source_code_literal() {
    // Exact string that triggered the false-positive in Boss's session:
    // the test file's own content displayed in a terminal armed a red
    // notification because the unanchored regex matched inside a string
    // literal. These must never fire.
    assert!(!is_tool_error_line(
        r#"s.mark_tool_error_candidate("Error: Exit code 2".to_string());"#
    ));
    assert!(!is_tool_error_line(
        r#"assert_eq!(s.check_tool_error(), Some("Error: Exit code 1".to_string()));"#
    ));
    assert!(!is_tool_error_line(
        r#"3895          s.mark_tool_error_candidate("Error: Exit code 2".to_string"#
    ));
}

#[test]
fn test_tool_error_rejects_markdown_mention() {
    // Commit messages, docs, release notes that quote the error text.
    assert!(!is_tool_error_line(
        r#"fix: resolve "Error: Exit code 1" in claude tool pipeline"#
    ));
}

#[test]
fn test_tool_error_allows_box_drawing_variations() {
    // Other box-drawing chars Claude uses for tool-call hierarchy rows.
    assert!(is_tool_error_line("╰  Error: Exit code 2"));
    assert!(is_tool_error_line("│  Error: Exit code 5"));
}

#[test]
fn test_suggest_drain_consumes_items() {
    let mut s = SilenceState::new();
    s.mark_suggest_candidate(vec!["a".to_string()], 0);
    let _ = s.drain_pending_suggest();
    assert!(
        s.drain_pending_suggest().is_none(),
        "second drain must return None — single-shot semantics"
    );
}

#[test]
fn test_suggest_drain_none_when_nothing_parked() {
    let mut s = SilenceState::new();
    assert!(s.drain_pending_suggest().is_none());
}

#[test]
fn test_suggest_reset_on_user_input() {
    let mut s = SilenceState::new();
    s.mark_suggest_candidate(vec!["stale".to_string()], 0);
    s.reset_suggest_memory();
    assert!(
        s.drain_pending_suggest().is_none(),
        "user input must drop pending suggest so it doesn't fire across turns"
    );
}

#[test]
fn test_silence_state_pending_but_too_soon() {
    let mut s = SilenceState::new();
    s.on_chunk(false, Some("Continue?".to_string()), false, false, false);
    // Just set — not enough time has passed
    assert!(s.check_silence().is_none());
}

#[test]
fn test_silence_state_no_double_emission() {
    let mut s = SilenceState::new();
    s.on_chunk(false, Some("Continue?".to_string()), false, false, false);
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(s.check_silence().is_some());
    // Second check should return None (already emitted)
    assert!(s.check_silence().is_none());
}

#[test]
fn test_silence_state_regex_suppresses_timer() {
    let mut s = SilenceState::new();
    // regex_found_question = true means instant detection already fired
    s.on_chunk(
        true,
        Some("Would you like to proceed?".to_string()),
        false,
        false,
        false,
    );
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(s.check_silence().is_none());
}

#[test]
fn test_silence_state_suppress_user_input() {
    let mut s = SilenceState::new();
    // User types a line ending with `?` — PTY will echo it back
    s.on_chunk(
        false,
        Some("c'è ancora una storia?".to_string()),
        false,
        false,
        false,
    );
    // write_pty detects user input and suppresses
    s.suppress_user_input();
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    // Should NOT fire — the question was typed by the user
    assert!(s.check_silence().is_none());
}

#[test]
fn test_silence_state_suppress_echo_after_user_input() {
    let mut s = SilenceState::new();
    // write_pty detects user input and suppresses BEFORE the echo arrives
    s.suppress_user_input();
    // PTY echoes the user's text back — this should NOT re-enable detection
    s.on_chunk(
        false,
        Some("lo hai mai provato?".to_string()),
        false,
        false,
        false,
    );
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    // Should NOT fire — the echo window blocks re-enabling
    assert!(
        s.check_silence().is_none(),
        "PTY echo after suppress should not trigger question detection"
    );
}

// --- is_chrome_row / chrome_only classification tests ---

#[test]
fn test_chrome_only_empty_changed_rows_is_chrome() {
    // Empty changed_rows means the chunk produced no visible change
    // (cursor blink, OSC title update, mouse report). It must count as
    // chrome-only so periodic re-emits don't latch the shell to busy.
    let rows: Vec<ChangedRow> = vec![];
    assert!(
        compute_chrome_only(&rows, false, false, false),
        "empty changed_rows should be chrome_only (no real output)"
    );
}

#[test]
fn test_chrome_only_plain_text_is_not_chrome() {
    let rows = make_rows(&["I will edit the file for you."]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(
        !chrome_only,
        "plain text without chrome markers is not chrome"
    );
}

#[test]
fn test_chrome_only_statusline_with_text_rows_is_not_chrome() {
    let rows = make_rows(&[
        "\u{23F5}\u{23F5} auto mode",
        "Here is the code change:",
        "  fn main() {",
        "    println!(\"hello\");",
    ]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(!chrome_only, "mode-line + text rows should not be chrome");
}

#[test]
fn test_chrome_only_single_statusline_row_is_chrome() {
    let rows = make_rows(&["\u{23F5}\u{23F5} auto mode"]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "single mode-line row should be chrome");
}

#[test]
fn test_chrome_only_wrapped_statusline_is_chrome() {
    let rows = make_rows(&[
        "\u{23F5}\u{23F5} bypass permissions on",
        "\u{273B} Cogitated 3m 47s",
    ]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "wrapped mode-line rows should all be chrome");
}

#[test]
fn test_chrome_only_subtasks_row_is_chrome() {
    let rows = make_rows(&["\u{203A}\u{203A} bypass permissions on \u{00B7} 1 local agent"]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "subtask mode-line row should be chrome");
}

#[test]
fn test_chrome_only_codex_spinner_is_chrome() {
    let rows = make_rows(&["\u{2022} Boot"]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "Codex spinner row should be chrome");
}

#[test]
fn test_chrome_only_gemini_braille_spinner_is_chrome() {
    // Gemini braille spinner chars (U+2800-28FF) are now in is_chrome_row
    let rows = make_rows(&["\u{280B} Connecting to MCP servers..."]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "Gemini braille spinner should be chrome");
}

#[test]
fn test_chrome_only_tool_progress_spinner_is_chrome() {
    let rows = make_rows(&["\u{25D0} Bash: .../b... | \u{2713} Bash \u{00D7}9"]);
    let chrome_only = !rows.is_empty() && rows.iter().all(|r| is_chrome_row(&r.text));
    assert!(chrome_only, "CC tool progress spinner should be chrome");
    assert!(
        crate::chrome::is_spinner_row(&rows[0].text),
        "CC tool progress spinner should be detected as spinner (keepalive)"
    );
}

// --- chrome_only full formula tests (mirrors process_chunk logic) ---

/// Helper: compute chrome_only using the same formula as process_chunk.
fn compute_chrome_only(
    rows: &[ChangedRow],
    has_status_line: bool,
    regex_found_question: bool,
    last_q_line: bool,
) -> bool {
    let all_chrome_markers = rows.iter().all(|r| is_chrome_row(&r.text));
    let no_real_output = rows.iter().all(|r| {
        is_chrome_row(&r.text)
            || r.text.trim().is_empty()
            || crate::chrome::is_separator_line(&r.text)
            || crate::chrome::is_prompt_line(&r.text)
    });
    !regex_found_question
        && !last_q_line
        && (rows.is_empty() || all_chrome_markers || (has_status_line && no_real_output))
}

#[test]
fn test_chrome_only_formula_timer_tick_only() {
    // CC timer tick: only the timer row changed
    let rows = make_rows(&["\u{273B} Cogitated 3m 47s"]);
    assert!(
        compute_chrome_only(&rows, true, false, false),
        "timer-only tick should be chrome_only"
    );
}

#[test]
fn test_chrome_only_formula_timer_plus_separator() {
    // CC timer tick + separator repaint (ESC[2J full redraw)
    let rows = make_rows(&[
        "────────────────────────────────────",
        "\u{273B} Cogitated 3m 48s",
    ]);
    assert!(
        compute_chrome_only(&rows, true, false, false),
        "timer + separator should be chrome_only"
    );
}

#[test]
fn test_chrome_only_formula_timer_plus_prompt_and_separator() {
    // CC timer tick + prompt + separator (full bottom chrome zone)
    let rows = make_rows(&[
        "────────────────────────────────────",
        "❯",
        "────────────────────────────────────",
        "\u{23F5}\u{23F5} auto mode",
        "\u{273B} Cogitated 3m 48s",
    ]);
    assert!(
        compute_chrome_only(&rows, true, false, false),
        "timer + prompt + separator + mode-line should be chrome_only"
    );
}

#[test]
fn test_chrome_only_formula_timer_plus_blank_rows() {
    // CC timer tick with blank rows (padding in TUI)
    let rows = make_rows(&["", "\u{273B} Cogitated 3m 48s", ""]);
    assert!(
        compute_chrome_only(&rows, true, false, false),
        "timer + blank rows should be chrome_only"
    );
}

#[test]
fn test_chrome_only_formula_real_output_not_chrome() {
    // Real agent output mixed with status line
    let rows = make_rows(&["I will edit the file for you.", "\u{273B} Cogitated 3m 48s"]);
    assert!(
        !compute_chrome_only(&rows, true, false, false),
        "real text + timer should NOT be chrome_only"
    );
}

#[test]
fn test_chrome_only_formula_question_line_not_chrome() {
    // Even if all chrome, a pending question line disables chrome_only
    let rows = make_rows(&["\u{273B} Cogitated 3m 48s"]);
    assert!(
        !compute_chrome_only(&rows, true, false, true),
        "chrome with pending question should NOT be chrome_only"
    );
}

// --- Spinner → busy gate tests (mirrors process_chunk transition logic) ---

/// The busy transition gate `(!chrome_only || has_spinner)` must be true
/// when changed_rows contain an active spinner, even when chrome_only is true.
#[test]
fn test_spinner_only_chunk_can_trigger_busy() {
    let rows = make_rows(&["\u{2022} Working (1m 31s \u{2022} esc to interrupt)"]);
    let chrome_only = compute_chrome_only(&rows, false, false, false);
    let has_spinner = chrome_only && rows.iter().any(|r| crate::chrome::is_spinner_row(&r.text));
    assert!(chrome_only, "Codex spinner is chrome_only");
    assert!(has_spinner, "Codex spinner is detected as spinner");
    assert!(
        !chrome_only || has_spinner,
        "spinner-only chunk must pass the busy transition gate"
    );
}

#[test]
fn test_static_chrome_cannot_trigger_busy() {
    let rows = make_rows(&["\u{23F5}\u{23F5} auto mode"]);
    let chrome_only = compute_chrome_only(&rows, false, false, false);
    let has_spinner = chrome_only && rows.iter().any(|r| crate::chrome::is_spinner_row(&r.text));
    assert!(chrome_only, "mode-line is chrome_only");
    assert!(!has_spinner, "mode-line is NOT a spinner");
    assert!(
        chrome_only && !has_spinner,
        "static chrome must NOT pass the busy transition gate"
    );
}

/// Build ChangedRows for a subset of a full screen, mirroring how the VT
/// reader reports only the rows a chunk actually repainted (`row_index`
/// preserved against the full screen).
fn changed_at(screen: &[&str], indices: &[usize]) -> Vec<ChangedRow> {
    indices
        .iter()
        .map(|&i| ChangedRow {
            row_index: i,
            text: screen[i].to_string(),
        })
        .collect()
}

/// Mirror process_chunk's chrome-cutoff filter (pty.rs ~1996): drop changed
/// rows at or below the footer cutoff, keeping only the content zone.
fn filter_below_cutoff(screen: &[&str], changed: Vec<ChangedRow>) -> Vec<ChangedRow> {
    if changed.is_empty() {
        return changed;
    }
    match crate::chrome::find_chrome_cutoff(screen) {
        Some(cutoff) => changed
            .into_iter()
            .filter(|r| r.row_index < cutoff)
            .collect(),
        None => changed,
    }
}

/// Regression for the false-busy "flap" (root cause + agnostic fix,
/// 2026-06-17). Claude Code repaints its whole input area periodically.
/// Positionally, EVERYTHING below the second separator of the input box is
/// chrome — status bar, mode line, usage gauge — regardless of its glyphs.
/// The user's custom HUD renders a context gauge (`█░`) and a mode line
/// (`·`) there; `is_spinner_row` reads those glyphs as a live spinner.
///
/// The fix is positional, not glyph-based: spinner keepalive runs on the
/// SAME post-cutoff `changed_rows` as everything else. A repaint that only
/// touches footer rows below the cutoff yields an EMPTY post-filter set →
/// chrome_only with no spinner → no busy transition. Agnostic to whatever
/// the user puts in their status bar. These are the exact rows captured
/// from the live flapping instance.
#[test]
fn test_statusbar_repaint_below_cutoff_does_not_flap_busy() {
    let sep = "────────────────────────────────────────────────────────────────────────";
    let screen: Vec<&str> = vec![
        "Here is the answer to your question.",
        "",
        sep,
        "❯",
        sep,
        "[Opus 4.8 (1M) | Team] █░░░░░░░░░ 6% | gh-metrics git:(master)",
        "5h: 21% (50m) | 7d: 23% | $31.00 | 📅 $199.70 | 13h",
        "⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents",
    ];
    // The periodic repaint re-emits only the footer rows (indices 5-7).
    let changed = changed_at(&screen, &[5, 6, 7]);
    let filtered = filter_below_cutoff(&screen, changed);
    assert!(
        filtered.is_empty(),
        "all-footer repaint must yield an empty post-cutoff set"
    );
    let chrome_only = compute_chrome_only(&filtered, true, false, false);
    let has_spinner = chrome_only
        && filtered
            .iter()
            .any(|r| crate::chrome::is_spinner_row(&r.text));
    assert!(chrome_only, "empty post-cutoff set is chrome_only");
    assert!(
        chrome_only && !has_spinner,
        "statusbar repaint must NOT pass the busy transition gate (no flap)"
    );
}

/// Companion to the flap regression: a REAL working spinner renders ABOVE
/// the input separator (in the content zone), so it survives the chrome
/// cutoff and the post-filter spinner check fires — keeping the agent alive.
/// Otherwise the agent false-idles mid-think (the dangerous direction the
/// single-path design prevents). This is what makes the positional fix safe:
/// no supported agent renders a genuine working spinner below the separator.
#[test]
fn test_content_zone_spinner_still_keeps_alive() {
    let cc_sep = "────────────────────────────────────────────────────────────────────────";
    let gem_sep =
        "─────────────────────────────────────────────────────────────────────────────────";
    let gem_top = "▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀";
    let gem_bot = "▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▀▀";
    // (full screen, index of the working spinner row). Spinner is ABOVE the
    // input separator in every case — verified against the cutoff tests.
    let cases: Vec<(Vec<&str>, usize)> = vec![
        // Claude Code: dingbat thinking spinner in the transcript zone.
        (
            vec![
                "✻ Cogitating… (3m 47s · ↓ 2.2k tokens)",
                "",
                cc_sep,
                "❯",
                cc_sep,
                "[Opus 4.8 (1M) | Team] █░░░░░░░░░ 6% | gh-metrics git:(master)",
            ],
            0,
        ),
        // Gemini CLI: braille spinner above the separator (live layout).
        (
            vec![
                "✦ I will read the package.json file.",
                " ⠴ Check tool-specific usage stats… (esc to cancel, 14s)",
                gem_sep,
                " Shift+Tab to accept edits",
                gem_top,
                " >   Type your message or @path/to/file",
                gem_bot,
                " workspace (/directory)          branch          sandbox",
            ],
            1,
        ),
    ];
    for (screen, spinner_idx) in &cases {
        let changed = changed_at(screen, &[*spinner_idx]);
        let filtered = filter_below_cutoff(screen, changed);
        assert!(
            filtered.iter().any(|r| r.row_index == *spinner_idx),
            "content-zone spinner at row {spinner_idx} must survive the cutoff: {:?}",
            screen[*spinner_idx]
        );
        let chrome_only = compute_chrome_only(&filtered, false, false, false);
        let has_spinner = chrome_only
            && filtered
                .iter()
                .any(|r| crate::chrome::is_spinner_row(&r.text));
        assert!(
            !chrome_only || has_spinner,
            "content-zone spinner {:?} must pass the busy transition gate",
            screen[*spinner_idx]
        );
    }
}

// --- Presence-driven working-status keepalive (Codex frozen-TUI false-idle) ---

/// Codex freezes its TUI during a child subprocess (long `cargo`/`git`): the
/// grid stops changing for minutes, so the change-driven spinner keepalive
/// cannot refresh `last_output_ms` and the idle timer would falsely flip
/// idle. The presence guard must still see the `• Working (… esc to
/// interrupt)` line in the content zone and hold the agent busy.
#[test]
fn test_codex_frozen_working_line_holds_busy() {
    // Real layout (mirrors the live capture): the working line sits directly
    // above the `›` input prompt, with the model footer below it.
    let screen: Vec<String> = vec![
        "• Ran cargo test -p agent2-transport --locked".into(),
        "  └     Blocking waiting for file lock on package cache".into(),
        "    … +30 lines (ctrl + t to view transcript)".into(),
        "• Working (14m 56s • esc to interrupt)".into(),
        "› Improve documentation in @filename".into(),
        "  gpt-5.5 high · ~/Gits/LS/agent2".into(),
    ];
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Working,
        "a frozen Codex working line above the prompt must keep the agent busy"
    );
}

/// When Codex finishes a turn the working line is gone (only the ready
/// prompt remains) → the presence guard must NOT hold busy, so the idle
/// timer is free to transition busy→idle normally.
#[test]
fn test_codex_ready_prompt_allows_idle() {
    let screen: Vec<String> = vec![
        "• Done. Added deny.toml and updated Cargo.toml.".into(),
        "› Improve documentation in @filename".into(),
        "  gpt-5.5 high · ~/Gits/LS/agent2".into(),
    ];
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Ready,
        "a ready prompt with no working line must allow the idle transition"
    );
}

/// Regression: Codex separators divide tool output from the answer; they are
/// not prompt-box chrome. The old presence helper applied find_chrome_cutoff,
/// chose this separator over the later prompt, and discarded Working.
#[test]
fn test_codex_working_after_tool_separator_is_detected() {
    let screen: Vec<String> = vec![
        "• Ran cargo test --workspace".into(),
        "────────────────────────────────────────────────────────".into(),
        "• I am checking the remaining failures.".into(),
        "• Working (2m 55s • esc to interrupt)".into(),
        "› Add tests for the activity detector".into(),
        "  gpt-5.5 high · ~/repo".into(),
    ];
    assert_eq!(
        crate::chrome::find_chrome_cutoff(&screen),
        Some(1),
        "fixture must reproduce the misleading generic cutoff"
    );
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Working
    );
}

/// Regression (live capture, session "Native Closure"): while a background
/// terminal runs Codex swaps the status verb to `Waiting for background
/// terminal`. The turn is still interruptible, but the verb-keyed presence
/// check read Ready and the session showed a green idle dot for minutes.
#[test]
fn test_codex_background_terminal_wait_holds_busy() {
    let screen: Vec<String> = vec![
        "• Il secondo pre-push ha già superato nuovamente check, Clippy e audit root/plugin.".into(),
        String::new(),
        "• Waiting for background terminal (41s • esc to interrupt) · 1 background terminal running · /ps to view · …".into(),
        "  └ rtk git fetch origin POC-00002-BLADES-REFINEMENT && rtk git rev-parse origin/POC-00002…".into(),
        String::new(),
        String::new(),
        "› Use /skills to list available skills".into(),
        "  gpt-5.6-sol medium · ~/Gits/CC_Playground/itview · master · Context 67% left".into(),
    ];
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Working,
        "a running background terminal must keep the Codex session busy"
    );
}

/// Live 2026-07-28 regression: while a background command is running Codex
/// v0.145 renders the current composer with `»`, while submitted transcript
/// prompts still use `›`. Looking only for `›` selected the historical row,
/// missed the later Working marker, and flipped the session idle every few
/// seconds until the next user submission.
#[test]
fn test_codex_guillemet_composer_finds_later_working_status() {
    let screen = fixture_rows(include_str!(
        "../../../tests/terminal-stress/fixtures/codex-background-working.txt"
    ));
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Working,
        "the lowest current composer must anchor the working neighborhood"
    );
}

/// Live 2026-07-29 regression: Codex may begin an internal continuation
/// after the previous task emitted `suggest:`. Its persistent goal HUD still
/// says `Goal achieved`, but the interruptible Working row is authoritative.
#[test]
fn test_codex_goal_achieved_hud_does_not_hide_current_working_status() {
    let screen = fixture_rows(include_str!(
        "../../../tests/terminal-stress/fixtures/codex-completed-internal-working.txt"
    ));
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Working
    );
}

#[test]
fn test_codex_historical_working_far_from_prompt_does_not_latch_busy() {
    let mut screen = vec!["• Working (1m • esc to interrupt)".to_string()];
    screen.extend((0..8).map(|n| format!("old transcript row {n}")));
    screen.push("› Ready for the next request".into());
    screen.push("  gpt-5.5 high · ~/repo".into());
    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Ready
    );
}

#[test]
fn historical_codex_prompt_outside_current_chrome_is_not_ready() {
    let mut screen = vec!["› an old submitted request".to_string()];
    screen.extend((0..8).map(|n| format!("current output row {n}")));

    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Unknown
    );
}

#[test]
fn codex_draft_prompt_above_tall_hud_is_current_chrome() {
    let mut screen = vec![
        "current output".to_string(),
        "─".repeat(80),
        "› Run /review on my current changes".to_string(),
        "─".repeat(80),
    ];
    screen.extend((0..30).map(|n| format!("custom HUD row {n}")));

    assert_eq!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Ready
    );
}

#[test]
fn agy_markdown_quote_in_history_is_not_a_ready_prompt() {
    let mut screen = vec!["> quoted user prose".to_string()];
    screen.extend((0..8).map(|n| format!("current output row {n}")));

    assert_eq!(
        detect_agy_screen_activity(&screen),
        AgentScreenActivity::Unknown
    );
}

#[test]
fn agy_prompt_above_tall_hud_is_current_chrome() {
    let mut screen = vec![
        "current output".to_string(),
        "─".repeat(80),
        "> Type your message".to_string(),
        "─".repeat(80),
    ];
    screen.extend((0..30).map(|n| format!("custom HUD row {n}")));

    assert_eq!(
        detect_agy_screen_activity(&screen),
        AgentScreenActivity::Ready
    );
}

// ---------------------------------------------------------------------
// Stuck-busy battery (#446-596f).
//
// Symptom history: sessions pinned BUSY forever by STATIC glyphs the screen
// classifier read as a live spinner — a completed-turn summary (`✻ Sautéed
// for 1m 25s`), a `· run /mcp` hint, a wiz HUD `░░` bar. Each glyph fix
// regressed differently (a hash-based liveness gate blocked re-latching but
// never demoted the Working classification, so the idle path stayed
// unreachable).
//
// Definitive design: "if the text above the input area moves, the agent is
// active — period." BUSY is latched/kept ONLY by movement (post-cutoff
// `changed_rows` are text-equality diffed, so a frozen glyph produces no
// ChangedRow and is inert by construction), by user submission, and by
// hooks. The Claude/Gemini screen classifiers are PROMPT-based only
// (Ready/Unknown, never Working), so a static glyph can never mask the
// ready prompt or hold the idle path hostage. Codex is the one deliberate
// exception: its presence-based `• Working (… esc to interrupt)` line holds
// BUSY while its TUI legitimately freezes during a child process — accepted
// policy: for Codex we prefer false-BUSY over false-IDLE.
// ---------------------------------------------------------------------

/// A representative Claude idle screen: assistant output, a summary/spinner
/// line, a blank gap, then the input prompt.
fn claude_screen_with(mid_line: &str) -> Vec<String> {
    vec![
        "⏺ Fixed the bug and ran the tests — all green.".into(),
        String::new(),
        "  Searched for 1 pattern, read 1 file (ctrl+o to expand)".into(),
        String::new(),
        mid_line.into(),
        String::new(),
        "❯ ".into(),
        String::new(),
    ]
}

/// Completed summaries and inert decoration above an empty composer remain
/// Ready. Active phase names are covered separately because current Claude
/// versions can leave the composer visible during long tool calls.
#[test]
fn claude_completed_decorations_remain_ready() {
    for mid in [
        "✻ Sautéed for 1m 25s", // completed-turn summary
        "✳ Ideated for 2m 9s · 1 local agent still running",
        "· Proofed for 1m 14s (↓ 1.6k tokens)",
        "✽ Sautéed for 12s",
    ] {
        let screen = claude_screen_with(mid);
        assert_eq!(
            detect_claude_screen_activity(&screen),
            AgentScreenActivity::Ready,
            "{mid:?}: a visible empty ❯ composer is Ready — no glyph can mask it"
        );
    }
}

/// Live capture from session "DB corruption": Claude kept the empty `❯`
/// composer on screen throughout a long tool call. The active phase marker
/// must outrank that composer even if load/coalescing freezes its text.
#[test]
fn claude_active_phase_with_visible_composer_holds_busy() {
    let screen = fixture_rows(include_str!(
        "../../../tests/terminal-stress/fixtures/claude-blocking-stop-hook.txt"
    ));
    assert_eq!(
        detect_claude_screen_activity(&screen),
        AgentScreenActivity::Working
    );
}

/// A semantic active phase is Working with or without a visible composer.
/// This presence fallback is required when repaint movement freezes while a
/// long child or blocking hook still owns the turn.
#[test]
fn claude_active_phase_without_prompt_holds_busy() {
    let screen: Vec<String> = vec![
        "⏺ Editing src/main.rs…".into(),
        String::new(),
        "✻ Sautéing… (12s · esc to interrupt)".into(),
        String::new(),
    ];
    assert_eq!(
        detect_claude_screen_activity(&screen),
        AgentScreenActivity::Working
    );
}

/// Live 2026-07-19 regression: Claude echoes the submitted argv prompt as a
/// `❯ task` transcript row. While the turn is still running that historical
/// row can remain inside the bottom scan window beside an animated spinner;
/// it is not the empty composer and must never confirm idle.
#[test]
fn claude_submitted_prompt_row_is_not_a_ready_composer() {
    for prompt in [
        "❯ Read-only review the Windows native smoke scope",
        "  ❯ draft text not yet submitted",
    ] {
        let screen = vec![
            prompt.to_string(),
            "⏺ Reading 1 file…".into(),
            "✻ Boogieing…".into(),
        ];
        assert_eq!(
            detect_claude_screen_activity(&screen),
            AgentScreenActivity::Unknown,
            "only Claude's empty composer is Ready: {prompt:?}"
        );
    }
}

/// A narrow PTY (phone) wraps or truncates the placeholder, so the closing
/// quote may be missing; the tab must still read Ready, not Busy forever.
#[test]
fn claude_truncated_placeholder_hint_is_a_ready_composer() {
    for row in [
        "❯\u{a0}Try \"fix typec",
        "❯\u{a0}Try \"fix typecheck errors\"",
    ] {
        let screen = vec![row.to_string()];
        assert_eq!(
            detect_claude_screen_activity(&screen),
            AgentScreenActivity::Ready,
            "placeholder hint must read Ready: {row:?}"
        );
    }
}

/// THE core invariant of the movement design: a byte-identical repaint of a
/// frozen "spinner" line produces NO ChangedRow (text-equality diff in
/// `TerminalGrid::process`), so it can never pass the reader's busy gate —
/// while a genuinely animating frame always does.
#[test]
fn frozen_summary_repaint_produces_no_movement() {
    let mut grid = crate::terminal_grid::TerminalGrid::new(24, 80, 1000);
    let frame = "\x1b[H\x1b[2K\u{273B} Saut\u{00E9}ed for 1m 25s";
    let first = grid.process(frame.as_bytes());
    assert!(
        first.iter().any(|r| crate::chrome::is_spinner_row(&r.text)),
        "first paint of the line IS movement"
    );
    let repaint = grid.process(frame.as_bytes());
    assert!(
        repaint.is_empty(),
        "byte-identical repaint must produce no ChangedRow → no busy evidence"
    );
    let animated = grid.process("\x1b[H\x1b[2K\u{273B} Saut\u{00E9}ing\u{2026} (13s)".as_bytes());
    assert!(
        animated
            .iter()
            .any(|r| crate::chrome::is_spinner_row(&r.text)),
        "an animating spinner frame IS movement and keeps/latches BUSY"
    );
}

/// A real captured Claude idle screen: the `▐▛███▜▌` welcome banner (█ art),
/// the empty `❯` input box framed by separators, and a wiz status-line HUD
/// whose progress bar is a run of `░`/`█` block glyphs. Nothing here is an
/// animated spinner — the turn is over and Claude waits for input.
fn claude_idle_with_banner_and_hud() -> Vec<String> {
    vec![
        "╭─── Claude Code v2.1.202 ──────────────────────────────╮".into(),
        "│                   ▐▛███▜▌                   │ What's new".into(),
        "│                  ▝▜█████▛▘                  │ Forked subagents".into(),
        "│      Opus 4.8 (1M context) · Claude Team    │           ".into(),
        "╰───────────────────────────────────────────────────────╯".into(),
        String::new(),
        " ⚠ 2 MCP servers need authentication · run /mcp".into(),
        String::new(),
        "───────────────────────────────────────────────────────────".into(),
        "❯ ".into(),
        "───────────────────────────────────────────────────────────".into(),
        "  [Opus 4.8 (1M) | Team] ░░░░░░░░░░ 0% | cerebro | [C1 S33]".into(),
        "  5h: 52% (52m) | 7d: 18% (22h) | $0 | 📅 $124.01 | 13m".into(),
        "  ⏵⏵ bypass permissions on (shift+tab to cycle) · ← for agents".into(),
    ]
}

// Catches: the interrupt banner of an EARLIER turn, still within the scan
// rows above the composer, keeps a later finished turn reading Interrupted.
// Every Ready-only gate (local-command `native_idle_claim`, `protocol-stale`,
// suggest, launch-ready) then never sees Ready and the tab stays working.
#[test]
fn claude_interrupt_banner_of_an_earlier_turn_does_not_outlive_the_next_turn() {
    let screen: Vec<String> = vec![
        "> run the migration".into(),
        "\u{23FA} Bash(./migrate.sh)".into(),
        "  \u{23BF}  Interrupted \u{b7} What should Claude do instead?".into(),
        String::new(),
        "> /cost".into(),
        "  \u{23BF}  Total cost:            $0.0123".into(),
        "     Total duration (API):  4s".into(),
        String::new(),
        "\u{2500}".repeat(60),
        "\u{276F} ".into(),
        "\u{2500}".repeat(60),
        "  \u{23F5}\u{23F5} bypass permissions on (shift+tab to cycle)".into(),
    ];
    assert_eq!(
        detect_claude_screen_activity(&screen),
        AgentScreenActivity::Ready,
        "output after the banner shows a later turn ended; the old banner is history"
    );
}

/// #446-596f regression: block-glyph art (the welcome banner) and a status-
/// line HUD progress bar (`░░░░`) are NOT Claude's animated spinner. Claude's
/// spinner is dingbats (✻ ✳ ✶) / middle-dot `·`; solid blocks appear only in
/// static art. Before the fix, `is_spinner_row` matched `█`/`░`, so an idle
/// Claude prompt read Working and the session never returned to idle.
#[test]
fn claude_idle_with_wiz_hud_is_ready_not_working() {
    let screen = claude_idle_with_banner_and_hud();
    assert_eq!(
        detect_claude_screen_activity(&screen),
        AgentScreenActivity::Ready,
        "an idle Claude prompt under banner art, a `· run /mcp` hint and a \
             live wiz HUD is Ready, not Working"
    );
}

/// The wiz HUD ticks every second (elapsed timer, token counts), so the old
/// frozen-signature liveness gate could not save us — the bar is genuinely
/// changing. The only robust cut is that block glyphs are not a spinner.
#[test]
fn wiz_hud_progress_bar_is_not_a_claude_spinner() {
    let hud = "  [Opus 4.8 (1M) | Team] ██░░░░░░░░ 17% | cerebro".to_string();
    assert!(
        !crate::chrome::is_spinner_row(&hud),
        "a status-line progress bar is not an animated spinner"
    );
}

/// Codex v0.146.0 grew its status row from `<model> <effort> · <N>% left · <dir>` to
/// `<model> <effort> · <dir> · <branch> · Context <N>% left · <N>K window`. The adapter
/// must stay blind to that row: it anchors on the `›` prompt plus the interrupt hint,
/// both branch- and gauge-independent. Rows transcribed from a live v0.146.0 session
/// captured 2026-08-02.
#[test]
fn test_codex_v0_146_status_row_with_git_branch_does_not_change_detection() {
    const STATUS_ROW: &str = "  gpt-5.6-luna xhigh \u{00B7} ~/Gits/personal/tuicommander \u{00B7} main \u{00B7} Context 96% left \u{00B7} 247K window";

    let working = vec![
        "\u{203A} Run this shell command with your tool: sleep 25 && echo hello".to_string(),
        "\u{2022} Boss, eseguo il comando richiesto.".to_string(),
        "\u{2022} Working (3s \u{2022} esc to interrupt) \u{00B7} 1 background terminal running \u{00B7} /ps to view".to_string(),
        "\u{203A} Explain this codebase".to_string(),
        STATUS_ROW.to_string(),
    ];
    assert_eq!(
        detect_codex_screen_activity(&working),
        AgentScreenActivity::Working
    );

    // Finished turn: separators and `• Output:` sit in the prompt neighborhood, and the
    // status row still carries the branch. Nothing there is an interrupt hint.
    let finished = vec![
        "\u{2022} Ran sleep 25 && echo hello".to_string(),
        "  \u{2514} hello".to_string(),
        "\u{2500}".repeat(120),
        "\u{2022} Output:".to_string(),
        "  hello".to_string(),
        "\u{2500}".repeat(120),
        "\u{203A} Explain this codebase".to_string(),
        STATUS_ROW.to_string(),
    ];
    assert_eq!(
        detect_codex_screen_activity(&finished),
        AgentScreenActivity::Ready
    );

    // The branch field itself must never be mistaken for chrome that holds BUSY.
    assert!(!crate::chrome::is_working_status_row(STATUS_ROW));
}

#[test]
fn osc133_b_is_a_noop() {
    // 'B' (command start) is new, real production traffic as of
    // shell_integration.rs emitting 133;B — it falls into handle_osc133_event's
    // `_ => {}` catch-all, correctly, but nothing pinned that before this test.
    // A future edit that accidentally gives 'B' a state effect (or drops it
    // before the Osc133Event forwarding, which happens unconditionally for
    // every marker right after this call) should fail here.
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-osc133-b";
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(session_id.to_string(), std::sync::atomic::AtomicU64::new(0));
    state
        .session_maps
        .has_osc133_integration
        .insert(session_id.to_string(), ());

    let mut rx = state.event_bus.subscribe();
    let mut proc = ChunkProcessor::new(None, None);

    // Run C first, so a wrongly-implemented 'B' has a busy state it could
    // plausibly (and wrongly) clear or overwrite.
    proc.handle_osc133_event('C', "", session_id, &state);
    let _ = rx.try_recv(); // drain C's own busy-transition event, not under test
    proc.handle_osc133_event('B', "", session_id, &state);

    let current = state
        .session_maps
        .shell_states
        .get(session_id)
        .map(|s| s.load(std::sync::atomic::Ordering::Relaxed))
        .unwrap();
    assert_eq!(current, SHELL_BUSY, "B must not change shell state");
    assert!(
        rx.try_recv().is_err(),
        "B must not emit a shell-state event onto the bus"
    );
}

/// Captured live from grok 0.2.114: the composer moved inside a rounded box, so the old
/// bare-`❯` match never fired and the tab stayed BUSY minutes after the turn finished.
#[test]
fn test_grok_boxed_composer_is_ready_and_spinner_still_wins() {
    let finished = vec![
        "     ❯ List the numbers 1 to 60, one per line.                    5:42 PM".to_string(),
        "     1 2 3 4 5 6 7 8 9 10                                                ".to_string(),
        "     Worked for 2.6s                                   stop  [hooks: 1]  ".to_string(),
        "  ╭────────────────────────────────────────────────────────────────────╮".to_string(),
        "  │ ❯                                                                  │".to_string(),
        "  ╰─────────────────────────────── Grok 4.5 (high) · always-approve ───╯".to_string(),
        "  Shift+Tab:mode  │  Ctrl+.:shortcuts".to_string(),
    ];
    assert_eq!(
        detect_agent_screen_activity(Some("grok"), &finished),
        AgentScreenActivity::Ready
    );

    // Mid-turn grok keeps the same composer box on screen, so the spinner must outrank it.
    let mut running = finished.clone();
    running.insert(
        2,
        "    ⠋ Waiting for response… 1.1s                     1.1s ⇣6.98k [stop]".to_string(),
    );
    assert_eq!(
        detect_agent_screen_activity(Some("grok"), &running),
        AgentScreenActivity::Working
    );
}

/// Captured live from pi 0.83.0. pi's composer is a bare reverse-video cursor block with
/// no prompt glyph, so readiness rests on the status row plus the absence of a spinner.
#[test]
fn test_pi_finished_turn_is_ready_and_working_row_wins() {
    let separator = "─".repeat(100);
    let finished = vec![
        " Count from 1 to 40, one number per line, no tools, no commentary.".to_string(),
        " 1".to_string(),
        " 2".to_string(),
        separator.clone(),
        "                                                                  ".to_string(),
        separator.clone(),
        "~/Gits/personal/tuicommander (main)".to_string(),
        "↑1.3k ↓1.8k R15k W6.0k CH88.5% $0.104 3.4%/272k (auto)      (openai) gpt-5.6-sol • medium"
            .to_string(),
    ];
    assert_eq!(
        detect_agent_screen_activity(Some("pi"), &finished),
        AgentScreenActivity::Ready
    );

    // Mid-turn pi keeps the same separators and status row; only the composer row swaps.
    let mut running = finished.clone();
    running[4] = " ⠏ Working...".to_string();
    assert_eq!(
        detect_agent_screen_activity(Some("pi"), &running),
        AgentScreenActivity::Working
    );
}

#[test]
fn test_pi_status_row_needs_the_context_gauge_and_model_separator() {
    assert!(is_pi_status_row(
        "0.0%/272k (auto)                          (openai) gpt-5.6-sol • medium"
    ));
    // Prose carrying a bullet but no context gauge is not chrome.
    assert!(!is_pi_status_row("read the file • then summarise it"));
    // A percentage that is not the context gauge must not qualify.
    assert!(!is_pi_status_row("coverage 88.5% • done"));
    assert!(!is_pi_status_row(""));
}

#[test]
fn test_pi_is_recognised_as_an_agent() {
    assert_eq!(classify_agent("pi"), Some("pi"));
    assert!(has_ready_screen_adapter(Some("pi")));
}

/// Rows below are transcribed from live opencode v1.18.5 screens captured on
/// 2026-08-02 in this repo (welcome, mid-turn, and finished-turn). The frame glyphs
/// were confirmed against a `script(1)` byte log: `┃` U+2503, `╹` U+2579, `▀` U+2580.
fn opencode_finished_screen() -> Vec<String> {
    vec![
        "     VT100 is dead. The terminal it defined will be with us for a long time.".into(),
        "     \u{25A3}  Build \u{00B7} Big Pickle \u{00B7} 31.3s".into(),
        "  \u{2503}".into(),
        "  \u{2503}".into(),
        "  \u{2503}".into(),
        "  \u{2503}  Build \u{00B7} Big Pickle OpenCode Zen".into(),
        format!("  \u{2579}{}", "\u{2580}".repeat(98)),
        "   /Users/stefano.straus/Gits/personal/tuicommander       18.1K (9%)  ctrl+p commands"
            .into(),
    ]
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn test_only_interpreters_take_the_argv0_detour() {
    assert!(is_script_interpreter("node"));
    assert!(is_script_interpreter("bun"));
    assert!(!is_script_interpreter("claude"));
    assert!(!is_script_interpreter("zsh"));
}

#[test]
fn stale_busy_prior_hook_busy_cannot_be_treated_as_prior_idle() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "stale-busy-prior-hook";
    agent_session(&state, sid, SHELL_BUSY);
    transition_explicit_shell_state(&state, sid, SHELL_BUSY, "busy", true);
    note_submitted_input(&state, sid);
    let silence = test_session_silence(&state, sid);
    {
        let mut sl = silence.lock();
        sl.evidence.busy.as_mut().unwrap().at = std::time::Instant::now() - PROTOCOL_STALE_TIMEOUT;
        sl.last_output_at = std::time::Instant::now() - PROTOCOL_STALE_TIMEOUT;
    }
    assert!(
        !try_timer_idle_transition(
            &state,
            &silence,
            sid,
            AgentScreenActivity::Unknown,
            Some("claude"),
            Some(1)
        )
        .transitioned
    );
    assert_eq!(
        state
            .session_state_with_shell(sid)
            .unwrap()
            .agent_state
            .as_deref(),
        Some("working")
    );
}

#[test]
fn test_working_row_cannot_relatch_a_declared_completed_turn() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "completed-working-row";
    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            ..Default::default()
        },
    );
    state.session_maps.shell_states.insert(
        session_id.into(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    let mut lifecycle = SilenceState::new();
    lifecycle.confirm_idle();
    lifecycle.mark_suggest_candidate(vec!["Review diff".into()], 0);
    let lifecycle = Arc::new(Mutex::new(lifecycle));

    apply_working_evidence(
        &state,
        &lifecycle,
        session_id,
        now_epoch_ms(),
        "working-screen",
    );

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(session_id)
            .unwrap()
            .load(std::sync::atomic::Ordering::Acquire),
        SHELL_IDLE
    );
    assert!(lifecycle.lock().idle_confirmed());
}

#[test]
fn test_codex_moving_working_row_reopens_completed_internal_continuation() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "codex-completed-internal-continuation";
    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            suggested_actions: Some(vec!["Review diff".into()]),
            ..Default::default()
        },
    );
    state
        .session_maps
        .shell_states
        .insert(session_id.into(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .last_output_ms
        .insert(session_id.into(), AtomicU64::new(1));
    let mut lifecycle = SilenceState::new();
    lifecycle.confirm_idle();
    lifecycle.mark_suggest_candidate(vec!["Review diff".into()], 0);
    let lifecycle = Arc::new(Mutex::new(lifecycle));

    apply_working_evidence(
        &state,
        &lifecycle,
        session_id,
        now_epoch_ms(),
        "working-screen-movement",
    );

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(session_id)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_BUSY
    );
    assert!(
        state
            .session_maps
            .session_states
            .get(session_id)
            .unwrap()
            .suggested_actions
            .is_none()
    );
    let lifecycle = lifecycle.lock();
    assert!(!lifecycle.completion_declared_for_epoch(0));
    assert!(!lifecycle.idle_confirmed());
}

// Catches: Claude's Stop-hook recovery restores a Codex completion after an internal
// continuation reopens it, allowing queued mail into a non-ready composer (#2837-df6a).
#[cfg(unix)]
#[test]
fn codex_reopen_unknown_screen_does_not_restore_idle_or_deliver_mail() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "codex-reopen-no-claude-recovery";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let bytes = insert_recording_session(&state, sid);
    let silence = test_session_silence(&state, sid);
    silence.lock().note_explicit_state(SHELL_IDLE, true);
    apply_working_evidence(
        &state,
        &silence,
        sid,
        now_epoch_ms(),
        "working-screen-movement",
    );
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_BUSY
    );
    assert!(!silence.lock().idle_confirmed());
    assert!(matches!(
        deliver_notice_to_pty(&state, sid, PEER_MAIL_WAKE),
        PtyDelivery::Unavailable
    ));
    let epoch = state
        .session_maps
        .session_states
        .get(sid)
        .unwrap()
        .turn_epoch;
    let first = try_timer_idle_transition(
        &state,
        &silence,
        sid,
        AgentScreenActivity::Unknown,
        Some("codex"),
        Some(epoch),
    );
    state
        .process_snapshot_cache
        .store(Some(vec![process(10, 1, "codex", "codex")]));
    refresh_background_work_from_cached_snapshot(
        &state,
        sid,
        10,
        "codex",
        epoch,
        state.process_snapshot_cache.load(),
    );
    let second = try_timer_idle_transition(
        &state,
        &silence,
        sid,
        AgentScreenActivity::Unknown,
        Some("codex"),
        Some(epoch),
    );
    assert!(
        !first.transitioned && !second.transitioned,
        "a Codex continuation must not regain its old idle"
    );
    assert!(!silence.lock().idle_confirmed());
    flush_pending_injections_blocking(&state, sid);
    assert!(
        bytes.lock().unwrap().is_empty(),
        "a terminal wake must remain unwritten on an Unknown Codex screen"
    );
    assert_eq!(queued_command_count(&state, sid), 0);
}

#[test]
fn test_claude_native_stop_preserves_suggestions_during_retained_marker() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "claude-blocking-stop-hook";
    state.session_maps.session_states.insert(
        session_id.into(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            suggested_actions: Some(vec!["Premature follow-up".into()]),
            ..Default::default()
        },
    );
    state
        .session_maps
        .shell_states
        .insert(session_id.into(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .last_output_ms
        .insert(session_id.into(), AtomicU64::new(1));
    let mut lifecycle = SilenceState::new();
    lifecycle.mark_suggest_candidate(vec!["Premature follow-up".into()], 0);
    lifecycle.note_explicit_state(SHELL_BUSY, true);
    lifecycle.note_explicit_state(SHELL_IDLE, true);
    let lifecycle = Arc::new(Mutex::new(lifecycle));
    state
        .session_maps
        .silence_states
        .insert(session_id.into(), lifecycle.clone());

    let screen = vec![
        "✽ Nucleating… (8m 47s · ↓ 29.0k tokens)".to_string(),
        "❯".to_string(),
    ];
    let activity = detect_agent_screen_activity(Some("claude"), &screen);
    assert_eq!(activity, AgentScreenActivity::Working);
    assert_eq!(
        completion_adjusted_screen_activity(&state, &lifecycle, session_id, activity,),
        AgentScreenActivity::Working,
        "premature completion must not downgrade current Claude work"
    );

    apply_working_evidence(
        &state,
        &lifecycle,
        session_id,
        now_epoch_ms(),
        "working-screen",
    );

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(session_id)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_IDLE
    );
    assert!(
        state
            .session_maps
            .session_states
            .get(session_id)
            .unwrap()
            .suggested_actions
            .is_some()
    );
    let lifecycle = lifecycle.lock();
    assert!(lifecycle.completion_declared_for_epoch(0));
    assert!(lifecycle.explicit_idle());
    assert!(lifecycle.idle_confirmed());
}

#[test]
fn test_declared_completion_turns_stale_working_screen_into_ready_evidence() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "completed-working-timer";
    agent_session(&state, session_id, SHELL_BUSY);
    {
        let mut session = state
            .session_maps
            .session_states
            .get_mut(session_id)
            .unwrap();
        session.agent_type = Some("codex".into());
        session.background_probe_satisfied_turn_epoch = Some(session.turn_epoch);
    }
    let lifecycle = test_session_silence(&state, session_id);
    {
        let mut lifecycle = lifecycle.lock();
        lifecycle.mark_suggest_candidate(vec!["Review diff".into()], 0);
        lifecycle.screen_ready_pending_since =
            Some(std::time::Instant::now() - AGENT_READY_CONFIRM);
    }

    let screen_activity = completion_adjusted_screen_activity(
        &state,
        &lifecycle,
        session_id,
        AgentScreenActivity::Working,
    );
    let transition = try_timer_idle_transition(
        &state,
        &lifecycle,
        session_id,
        screen_activity,
        Some("codex"),
        Some(0),
    );

    assert!(transition.screen_confirms_idle);
    assert!(transition.transitioned);
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(session_id)
            .unwrap()
            .load(std::sync::atomic::Ordering::Acquire),
        SHELL_IDLE
    );
}

/// The measurement `SCREEN_CLASSIFY_CALLS` was built for and never got.
///
/// #744-138c claimed the reader chunk path and the silence timer no longer each
/// classify the screen independently, and added a counter plus a `#[cfg(test)]`
/// accessor to prove it. The accessor had zero callers, so the claim went
/// unmeasured and `--all-targets` clippy reported the accessor as dead code.
/// Deleting it was the wrong fix: it is not dead, it is the only surviving
/// trace that a de-duplication was asserted and never checked.
///
/// The counter is a process-wide static, so the delta is only meaningful under
/// a process-per-test runner. That is nextest, which is what this project runs
/// (src-tauri/AGENTS.md); the bound is deliberately one-sided so a shared-process runner
/// cannot make it flaky in the other direction.
#[test]
fn the_screen_is_classified_once_per_chunk_not_once_per_reader_and_once_per_timer() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "screen-classify-once";
    agent_session(&state, session_id, SHELL_BUSY);
    set_test_agent(&state, session_id, "codex");
    install_test_grid(&state, session_id, 24, 80, 2000);
    let silence = test_session_silence(&state, session_id);

    let before = screen_classify_calls();
    let mut processor = ChunkProcessor::new(None, None);
    processor.process_chunk("working on it\r\n", &silence, session_id, &state);
    let delta = screen_classify_calls() - before;
    assert!(
        delta <= 1,
        "one chunk must not classify the screen more than once, saw {delta}"
    );
}

#[test]
fn test_interrupt_request_plus_interrupted_screen_confirms_idle() {
    let mut silence = SilenceState::new();
    silence.note_explicit_state(SHELL_BUSY, true);
    silence.note_interrupt_requested();
    assert!(silence.note_interrupted_screen());
    assert!(!silence.explicit_busy());
    assert!(silence.idle_confirmed());
}

#[test]
fn test_ctrl_c_alone_never_confirms_idle() {
    let mut silence = SilenceState::new();
    silence.note_explicit_state(SHELL_BUSY, true);
    silence.note_interrupt_requested();
    assert!(silence.explicit_busy());
    assert!(!silence.idle_confirmed());
}

#[test]
fn test_working_screen_recovers_idle_to_busy() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "codex-false-idle";
    state
        .session_maps
        .shell_states
        .insert(sid.into(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .last_output_ms
        .insert(sid.into(), AtomicU64::new(1));
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.into(), silence.clone());

    apply_working_evidence(&state, &silence, sid, now_epoch_ms(), "working-screen");

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_BUSY
    );
    assert!(!silence.lock().idle_confirmed());
}

#[test]
fn test_explicit_idle_outvotes_stale_working_screen() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "codex-stale-working";
    state
        .session_maps
        .shell_states
        .insert(sid.into(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .last_output_ms
        .insert(sid.into(), AtomicU64::new(1));
    let mut sl = SilenceState::new();
    sl.note_explicit_state(SHELL_IDLE, true);
    let silence = Arc::new(Mutex::new(sl));
    state
        .session_maps
        .silence_states
        .insert(sid.into(), silence.clone());

    apply_working_evidence(&state, &silence, sid, now_epoch_ms(), "working-screen");

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_IDLE
    );
    assert!(silence.lock().idle_confirmed());
}

#[test]
fn active_screen_matrix_is_stable_and_repairs_false_idle_repeatedly() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

    let state = crate::state::tests_support::make_test_app_state();
    let cases = [
        (
            "codex-chevron",
            "codex",
            vec![
                "• Working (7s • esc to interrupt)".to_string(),
                "› Use /skills to list available skills".to_string(),
            ],
        ),
        (
            "codex-guillemet-background",
            "codex",
            vec![
                "› historical submitted prompt".to_string(),
                "• Waiting for background terminal (41s • esc to interrupt) · 1 background terminal running".to_string(),
                String::new(),
                "» Use /skills to list available skills".to_string(),
            ],
        ),
        (
            "claude-visible-composer",
            "claude",
            vec![
                "✽ Nucleating… (3m 50s · ↓ 7.8k tokens)".to_string(),
                String::new(),
                "────────────────────────────────────────".to_string(),
                "❯".to_string(),
                "────────────────────────────────────────".to_string(),
            ],
        ),
        (
            "claude-frozen-tool",
            "claude",
            vec![
                "✻ Sautéing… (12s · esc to interrupt)".to_string(),
                String::new(),
                "❯".to_string(),
            ],
        ),
        (
            "grok-responding",
            "grok",
            vec![
                "❯ Ask anything".to_string(),
                "⠴ Responding… 12s [stop]".to_string(),
                "⌘ Grok 4.3 OpenRouter · Medium effort".to_string(),
            ],
        ),
    ];

    for (sid, agent, rows) in cases {
        state.session_maps.session_states.insert(
            sid.into(),
            crate::state::SessionState {
                agent_type: Some(agent.into()),
                ..Default::default()
            },
        );
        state
            .session_maps
            .shell_states
            .insert(sid.into(), AtomicU8::new(SHELL_IDLE));
        state
            .session_maps
            .last_output_ms
            .insert(sid.into(), AtomicU64::new(1));
        let lifecycle = Arc::new(Mutex::new(SilenceState::new()));
        state
            .session_maps
            .silence_states
            .insert(sid.into(), lifecycle.clone());

        for iteration in 0..256 {
            state
                .session_maps
                .shell_states
                .get(sid)
                .unwrap()
                .store(SHELL_IDLE, Ordering::Release);
            lifecycle.lock().confirm_idle();

            let activity = detect_agent_screen_activity(Some(agent), &rows);
            assert_eq!(
                activity,
                AgentScreenActivity::Working,
                "{sid} iteration {iteration}"
            );
            apply_working_evidence(&state, &lifecycle, sid, now_epoch_ms(), "working-screen");
            assert_eq!(
                state
                    .session_maps
                    .shell_states
                    .get(sid)
                    .unwrap()
                    .load(Ordering::Acquire),
                SHELL_BUSY,
                "{sid} failed to repair false idle at iteration {iteration}"
            );
            assert!(!lifecycle.lock().idle_confirmed());
        }
    }
}

#[test]
fn completed_and_lookalike_screen_matrix_never_latches_working() {
    let claude_completed = fixture_rows(include_str!(
        "../../../tests/terminal-stress/fixtures/claude-completed.txt"
    ));
    let cases = [
        (
            "codex completed output",
            "codex",
            vec![
                "• Waited for background terminal · cargo test".to_string(),
                "» Use /skills to list available skills".to_string(),
            ],
            AgentScreenActivity::Ready,
        ),
        (
            "claude completed summary",
            "claude",
            claude_completed,
            AgentScreenActivity::Ready,
        ),
        (
            "claude hud progress",
            "claude",
            vec![
                "  [Opus | Team] ██░░░░░░░░ 17%".to_string(),
                "❯".to_string(),
            ],
            AgentScreenActivity::Ready,
        ),
        (
            "claude source lookalike below composer",
            "claude",
            vec![
                "Completed normally".to_string(),
                "❯".to_string(),
                "✻ source_example… (not live)".to_string(),
            ],
            AgentScreenActivity::Ready,
        ),
    ];

    for iteration in 0..256 {
        for (name, agent, rows, expected) in &cases {
            assert_eq!(
                detect_agent_screen_activity(Some(agent), rows),
                *expected,
                "{name} iteration {iteration}"
            );
        }
    }
}

#[test]
fn sanitized_codex_and_claude_trace_replay_requires_post_submit_consumption() {
    // Sanitized from the 2026-07-18 live sequence: ready prompt → injected
    // checkpoint → working/real output → final protocol text → ready prompt.
    // Repository paths, prompts, and response content are intentionally omitted.
    for agent in ["codex", "claude"] {
        let completed = replay_sanitized_agent_trace(
            agent,
            &[
                SanitizedTraceStep::Submit,
                SanitizedTraceStep::WorkingScreen,
                SanitizedTraceStep::RealActivity,
                SanitizedTraceStep::ReadyScreen,
            ],
        );
        assert!(completed.idle_confirmed(), "{agent} completed trace");

        let silent = replay_sanitized_agent_trace(
            agent,
            &[
                SanitizedTraceStep::Submit,
                SanitizedTraceStep::ReadyScreen,
                SanitizedTraceStep::ReadyScreen,
            ],
        );
        assert!(
            !silent.idle_confirmed(),
            "{agent} silent/no-op submission must remain conservative without positive consumption"
        );

        let partial_redraw = replay_sanitized_agent_trace(
            agent,
            &[
                SanitizedTraceStep::Submit,
                SanitizedTraceStep::UnknownScreen,
                SanitizedTraceStep::ReadyScreen,
            ],
        );
        assert!(
            !partial_redraw.idle_confirmed(),
            "{agent} partial/alternate-screen redraw must not prove consumption"
        );
    }
}

#[test]
fn a_bare_shell_reads_as_a_prompt() {
    assert!(is_prompt_shell_process(&process(1, 0, "sh", "sh")));
    assert!(is_prompt_shell_process(&process(1, 0, "bash", "bash -l")));
    // A login shell reports its name with a leading dash.
    assert!(is_prompt_shell_process(&process(1, 0, "-zsh", "-zsh")));
}

#[test]
fn a_shell_handed_a_command_is_work() {
    assert!(!is_prompt_shell_process(&process(
        1,
        0,
        "sh",
        "sh -c 'while true; do sleep 1; done'"
    )));
    assert!(!is_prompt_shell_process(&process(
        1,
        0,
        "bash",
        "bash -c make"
    )));
}

#[test]
fn a_non_shell_is_never_a_prompt() {
    assert!(!is_prompt_shell_process(&process(
        1,
        0,
        "dd",
        "dd if=/dev/rdisk11 of=/tmp/x.img"
    )));
    assert!(!is_prompt_shell_process(&process(1, 0, "vim", "vim a.txt")));
}

#[test]
fn nested_interactive_shell_is_a_prompt_not_work() {
    // The regression: `sudo su` latches the outer shell BUSY via OSC 133 and
    // the inner `sh` never emits the closing marker, so the tab reported
    // working for as long as the root shell lived.
    assert!(foreground_group_at_prompt(200, &sudo_su_tree()));
    assert!(foreground_group_at_prompt(
        300,
        &[process(300, 100, "sh", "sh")]
    ));
}

#[test]
fn a_wrapper_running_real_work_is_not_a_prompt() {
    let mut tree = sudo_su_tree();
    tree.push(process(204, 203, "dd", "dd if=/dev/rdisk11 of=/tmp/x.img"));
    assert!(
        !foreground_group_at_prompt(200, &tree),
        "work anywhere under the wrapper must keep the session busy"
    );
    assert!(!foreground_group_at_prompt(
        400,
        &[
            process(400, 100, "sudo", "sudo dd if=/dev/rdisk11"),
            process(401, 400, "dd", "dd if=/dev/rdisk11"),
        ]
    ));
}

/// Native snapshot under `sudo su`: the root hops' argv is unreadable to an
/// unprivileged caller (user decision Q1). The inner shell could be
/// `bash -c 'long job'`, so an unknown argv must never clear BUSY.
#[test]
fn a_shell_with_unknown_argv_does_not_override_busy() {
    let mut tree = sudo_su_tree();
    for entry in tree.iter_mut().skip(1) {
        entry.command.clear();
        entry.argv_unknown = true;
    }
    assert!(
        !foreground_group_at_prompt(200, &tree),
        "a root shell whose argv is unknown may be running a script"
    );
    let unknown_shell = ProcessTreeEntry {
        argv_unknown: true,
        ..process(1, 0, "/bin/zsh", "")
    };
    assert!(!is_prompt_shell_process(&unknown_shell));
    let unknown_wrapper = ProcessTreeEntry {
        argv_unknown: true,
        ..process(1, 0, "/usr/bin/sudo", "")
    };
    assert!(
        is_prompt_shell_process(&unknown_wrapper),
        "wrappers are judged by name alone, as before"
    );
}

#[test]
fn an_unknown_root_is_not_a_prompt() {
    // No snapshot entry for the pid means no evidence; fail toward busy.
    assert!(!foreground_group_at_prompt(999, &sudo_su_tree()));
}

fn busy_plain_shell(sid: &str, silent_for_ms: u64) -> AppState {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());
    state.session_maps.last_output_ms.insert(
        sid.to_string(),
        AtomicU64::new(now_epoch_ms() - silent_for_ms),
    );
    state
}

#[test]
fn prompt_probe_waits_for_real_silence() {
    let sid = "s";
    assert!(prompt_probe_applies(
        &busy_plain_shell(sid, SHELL_PROMPT_PROBE_SILENCE_MS + 500),
        sid
    ));
    assert!(
        !prompt_probe_applies(&busy_plain_shell(sid, 200), sid),
        "a command that just printed is running, not parked at a prompt"
    );
}

#[test]
fn prompt_probe_leaves_agents_alone() {
    let sid = "s";
    let state = busy_plain_shell(sid, SHELL_PROMPT_PROBE_SILENCE_MS + 500);
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );
    assert!(
        !prompt_probe_applies(&state, sid),
        "agents own a ready-screen adapter; this probe must not second-guess it"
    );
}

#[test]
fn prompt_probe_ignores_an_idle_session() {
    use std::sync::atomic::AtomicU8;
    let sid = "s";
    let state = busy_plain_shell(sid, SHELL_PROMPT_PROBE_SILENCE_MS + 500);
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_IDLE));
    assert!(!prompt_probe_applies(&state, sid));
}

#[test]
fn prompt_probe_demands_the_process_snapshot() {
    let sid = "s";
    let state = busy_plain_shell(sid, SHELL_PROMPT_PROBE_SILENCE_MS + 500);
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), Arc::new(Mutex::new(SilenceState::new())));
    assert!(
        process_snapshot_is_demanded(&state),
        "without demand the cache stays empty and the probe can never fire"
    );
}

#[test]
fn persistent_helpers_are_not_background_work() {
    let mut processes = vec![
        process(10, 1, "codex", "codex"),
        process(11, 10, "tuic-bridge", "tuic-bridge"),
        process(12, 10, "mdkb", "mdkb serve"),
        // Descendants owned by helper plumbing are ignored with the helper.
        process(14, 12, "sqlite-worker", "sqlite-worker"),
    ];
    // Recognised by its command line rather than its name, which only holds
    // where the process snapshot reports one — Toolhelp gives the executable
    // name alone, so `node` stays meaningful work on Windows by design. See
    // `windows_helper_classification_does_not_guess_node_arguments`.
    if cfg!(not(windows)) {
        processes.push(process(13, 10, "node", "node /opt/codex/node_repl.js"));
    }
    assert!(!has_meaningful_descendant(10, &processes));

    let mut with_real_child = processes;
    with_real_child.push(process(20, 10, "cargo", "cargo test --locked"));
    assert!(has_meaningful_descendant(10, &with_real_child));
}

#[test]
fn missing_ages_leave_the_helper_name_list_in_charge() {
    // Windows reports no creation time. The rule must then behave exactly as
    // it did before ages existed — erring toward reporting work.
    let ageless = vec![
        process(10, 1, "codex", "codex"),
        process(11, 10, "codex-code-mode-host", "codex-code-mode-host"),
    ];
    assert!(has_meaningful_descendant(10, &ageless));

    // A descendant older than its own agent cannot be work that agent
    // spawned; a skewed `ps` sample must not invent background work.
    let skewed = vec![
        aged_process(10, 1, "codex", "codex", 100),
        aged_process(11, 10, "mystery", "mystery", 400),
    ];
    assert!(!has_meaningful_descendant(10, &skewed));
}

#[test]
fn windows_helper_classification_does_not_guess_node_arguments() {
    let node = process(40, 10, "node.exe", "node.exe node_repl.js");
    assert!(is_persistent_agent_helper_with_command_line(&node, true));
    assert!(
        !is_persistent_agent_helper_with_command_line(&node, false),
        "Toolhelp exposes only the executable name, so node.exe remains meaningful"
    );
    let dedicated = process(41, 10, "node_repl.exe", "");
    assert!(is_persistent_agent_helper_with_command_line(
        &dedicated, false
    ));
}

#[test]
fn failed_first_process_entry_is_not_a_valid_snapshot() {
    assert!(valid_process_snapshot(false, vec![process(10, 1, "zsh", "zsh")]).is_none());
    assert!(valid_process_snapshot(true, Vec::new()).is_none());
}

#[test]
fn the_foreground_probe_records_process_rank_idle_evidence() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "foreground-probe-records-evidence";
    let silence = probe_evidence_fixture(&state, session_id);

    // Nothing has been reconciled yet: the probe arms itself and holds the
    // turn open, contributing no evidence at all.
    let armed = try_timer_idle_transition(
        &state,
        &silence,
        session_id,
        AgentScreenActivity::Ready,
        Some("codex"),
        Some(0),
    );
    assert!(!armed.transitioned);
    assert!(
        armed.evidence.is_none(),
        "an unreconciled probe must not produce evidence"
    );

    // A snapshot in which the agent stands alone — no meaningful descendant.
    state
        .process_snapshot_cache
        .store(Some(vec![process(10, 1, "codex", "codex")]));
    assert!(refresh_background_work_from_cached_snapshot(
        &state,
        session_id,
        10,
        "codex",
        0,
        state.process_snapshot_cache.load(),
    ));
    assert!(
        !state
            .session_maps
            .session_states
            .get(session_id)
            .unwrap()
            .background_work
    );

    let closed = try_timer_idle_transition(
        &state,
        &silence,
        session_id,
        AgentScreenActivity::Ready,
        Some("codex"),
        Some(0),
    );
    assert!(closed.transitioned);
    let evidence = closed.evidence.expect("a close must carry its evidence");
    // These two assertions are the whole point of the story: reduce the probe
    // back to a boolean gate and the turn still closes, but on the ready
    // screen that asked for the probe (`Screen`/`agent-ready-screen`) instead
    // of on the process observation that answered it.
    assert_eq!(
        evidence.rank,
        EvidenceRank::Process,
        "the probe read the process table, so its evidence is Process rank"
    );
    assert_eq!(
        evidence.source, "process",
        "activity_source must name the probe, not the screen, and must stay \
         distinguishable from protocol-stale and from a silence timeout"
    );
}

#[test]
fn a_probe_that_still_sees_work_does_not_claim_process_evidence() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "foreground-probe-still-working";
    let silence = probe_evidence_fixture(&state, session_id);

    assert!(
        !try_timer_idle_transition(
            &state,
            &silence,
            session_id,
            AgentScreenActivity::Ready,
            Some("codex"),
            Some(0),
        )
        .transitioned
    );

    // Same reconciliation, but the tree still holds a build under the agent.
    state.process_snapshot_cache.store(Some(vec![
        process(10, 1, "codex", "codex"),
        process(11, 10, "cargo", "cargo test"),
    ]));
    assert!(refresh_background_work_from_cached_snapshot(
        &state,
        session_id,
        10,
        "codex",
        0,
        state.process_snapshot_cache.load(),
    ));
    assert!(
        state
            .session_maps
            .session_states
            .get(session_id)
            .unwrap()
            .background_work
    );

    let closed = try_timer_idle_transition(
        &state,
        &silence,
        session_id,
        AgentScreenActivity::Ready,
        Some("codex"),
        Some(0),
    );
    // The transition itself is unchanged by this story — a reconciled probe
    // opened the gate before it and still does. What must NOT happen is the
    // close claiming a process observation it did not make.
    assert!(closed.transitioned);
    let evidence = closed.evidence.expect("a close must carry its evidence");
    assert_eq!(evidence.rank, EvidenceRank::Screen);
    assert_eq!(
        evidence.source, "agent-ready-screen",
        "a tree that still shows work says nothing about this turn ending"
    );
}

/// Raising the close from `Screen` to `Process` raises what the NEXT turn has
/// to outrank, and a working screen is only `Screen` rank. The reopen survives
/// because `note_busy_evidence` clears the held idle evidence before
/// `record_busy` meets the rank gate — delete that `clear_idle` and a session
/// closed by the probe can never go busy again without a Protocol-rank signal
/// (#771-4733).
#[test]
fn a_process_rank_close_does_not_strand_the_next_turn_idle() {
    use std::sync::atomic::Ordering;
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "foreground-probe-reopen";
    let silence = probe_evidence_fixture(&state, session_id);

    assert!(
        !try_timer_idle_transition(
            &state,
            &silence,
            session_id,
            AgentScreenActivity::Ready,
            Some("codex"),
            Some(0),
        )
        .transitioned
    );
    state
        .process_snapshot_cache
        .store(Some(vec![process(10, 1, "codex", "codex")]));
    assert!(refresh_background_work_from_cached_snapshot(
        &state,
        session_id,
        10,
        "codex",
        0,
        state.process_snapshot_cache.load(),
    ));
    let closed = try_timer_idle_transition(
        &state,
        &silence,
        session_id,
        AgentScreenActivity::Ready,
        Some("codex"),
        Some(0),
    );
    assert!(closed.transitioned);
    assert_eq!(
        closed.evidence.map(|e| e.rank),
        Some(EvidenceRank::Process),
        "this test is only meaningful after a Process-rank close"
    );

    // No completion and no hook idle, so this is the ordinary `Screen`-rank
    // reopen — the weakest evidence that must still be able to start a turn.
    apply_working_evidence(
        &state,
        &silence,
        session_id,
        now_epoch_ms(),
        "working-screen",
    );

    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(session_id)
            .unwrap()
            .load(Ordering::Acquire),
        SHELL_BUSY,
        "a working screen must reopen a turn the process probe closed"
    );
}

// --- Screen verification tests ---

#[test]
fn test_verify_question_on_screen_found() {
    let screen = vec![
        String::new(),
        "Some output".to_string(),
        "Do you want to proceed?".to_string(),
        "⏵⏵ task_name".to_string(),
        String::new(),
    ];
    assert!(verify_question_on_screen(
        &screen,
        "Do you want to proceed?",
        5
    ));
}

#[test]
fn test_verify_question_on_screen_ink_indented() {
    // Ink agents indent text with leading whitespace. extract_question_line
    // captures "  Want me to do that?" (with spaces), screen_rows also has
    // the same. Verification must match despite leading whitespace.
    let screen = vec![
        "⏺ Boss, this is a plan file".to_string(),
        "  Is that right?".to_string(),
        String::new(),
        "  Want me to do that?".to_string(),
        String::new(),
    ];
    // Question stored with leading whitespace from extract_question_line
    assert!(verify_question_on_screen(
        &screen,
        "  Want me to do that?",
        5
    ));
    // Also works if question was stored without whitespace
    assert!(verify_question_on_screen(&screen, "Want me to do that?", 5));
}

#[test]
fn test_verify_question_on_screen_scrolled_away() {
    // Question is NOT among the last 5 rows
    let screen: Vec<String> = (0..24).map(|i| format!("line {i}")).collect();
    assert!(!verify_question_on_screen(
        &screen,
        "Do you want to proceed?",
        5
    ));
}

#[test]
fn test_verify_question_on_screen_empty() {
    let screen: Vec<String> = vec![];
    assert!(!verify_question_on_screen(&screen, "Continue?", 5));
}

#[test]
fn test_verify_question_on_screen_partial_match() {
    let screen = vec![
        "This is not a question? but has more text".to_string(),
        String::new(),
    ];
    // The stored question is just "question?" — substring should not match
    assert!(!verify_question_on_screen(&screen, "question?", 5));
}

#[test]
fn current_chat_question_distinguishes_history_from_missing_prompt_anchor() {
    let rows = vec![
        "Confermi questa rimozione?".to_string(),
        "› si".to_string(),
        "Removed the worktree successfully.".to_string(),
        "› ".to_string(),
    ];
    assert_eq!(
        current_chat_question(&rows),
        CurrentChatQuestion::PromptAnchored(None),
        "later answer and completion must make the old question historical"
    );
    assert_eq!(
        current_chat_question(&["Confermi questa rimozione?".to_string()]),
        CurrentChatQuestion::NoPromptAnchor,
        "headless/incomplete rendering may still use the bounded fallback"
    );
}

#[test]
fn test_silence_state_different_question_after_emitted_does_fire() {
    let mut s = SilenceState::new();
    // First question fires
    s.on_chunk(false, Some("Continue?".to_string()), false, false, false);
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert!(s.check_silence().is_some());

    // Different question arrives — this IS a new question, must fire
    s.on_chunk(
        false,
        Some("Are you sure?".to_string()),
        false,
        false,
        false,
    );
    s.last_output_at = std::time::Instant::now()
        - SILENCE_QUESTION_THRESHOLD
        - std::time::Duration::from_millis(100);
    assert_eq!(s.check_silence(), Some("Are you sure?".to_string()));
}

// --- find_last_chat_question tests ---

fn screen(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|s| s.to_string()).collect()
}

#[test]
fn test_find_last_chat_question_basic() {
    let rows = screen(&[
        "Do you want to proceed?",
        "",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    assert_eq!(
        find_last_chat_question(&rows),
        Some("Do you want to proceed?".to_string()),
    );
}

#[test]
fn test_find_last_chat_question_trailing_disclaimer_blocks_detection() {
    // When the agent emits trailing text AFTER the suggest block (e.g.
    // Claude Code's "(stopping here — waiting for your answer)" footer),
    // the last chat line is the disclaimer, not the question. We
    // deliberately do NOT scavenge past it — accepting this edge case
    // false negative in exchange for not crossing the agent-turn boundary
    // and matching the user's own previous `?`-ending input.
    let rows = screen(&[
        "⏺ TUICommander v1.0.2 is connected.",
        "  intent: await handshake then relay fixed response (Await ACK)",
        "  Do you want me to proceed with this fix?",
        "  suggest: 1) Screenshot overview panel | 2) Fix suggest scroll flicker | 3)",
        "   Fix Cmd+Shift+M keybinding collision | 4) Manual test OSC 133",
        "  (stopping here — waiting for your answer)",
        "────────",
        "❯ ",
        "────────",
        "  [Opus 4.6 | Max]",
        "  ⏵⏵ bypass permissions on",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
}

#[test]
fn test_find_last_chat_question_does_not_cross_previous_input() {
    // The user previously typed `tutto ok?` (ending with a `?`), the agent
    // replied with a plain statement, then arrives at an empty prompt.
    // The walker MUST NOT scavenge past the agent statement to pick up
    // the user's own prior input — doing so fires a phantom question
    // notification 10s after the reply.
    let rows = screen(&[
        "❯ tutto ok?",
        "────────",
        "⏺ Sì, tutto funziona correttamente.",
        "  Il fix è stato verificato.",
        "────────",
        "❯ ",
        "────────",
        "  ⏵⏵ bypass permissions on",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
}

#[test]
fn test_find_last_chat_question_skips_wrapped_suggest_block() {
    // Wrapped suggest between question and prompt must not block detection.
    let rows = screen(&[
        "Should I implement this approach?",
        "suggest: 1) Opzione A | 2) Opzione B | 3) Opzione molto lunga che continua",
        "su una seconda riga | 4) Quarta opzione",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    assert_eq!(
        find_last_chat_question(&rows),
        Some("Should I implement this approach?".to_string()),
    );
}

#[test]
fn wrapped_suggest_question_is_not_an_agent_question() {
    let rows = screen(&[
        "The work is complete.",
        "suggest: [ Inspect the report | Review the changes |",
        "  Chi ha lanciato powermetrics?",
        "────────────────────────────────",
        "> ",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
    assert_eq!(
        extract_question_line(&[
            ChangedRow {
                row_index: 1,
                text: "suggest: [ Inspect the report | Review the changes |".into(),
            },
            ChangedRow {
                row_index: 2,
                text: "  Chi ha lanciato powermetrics?".into(),
            },
        ]),
        None,
        "a wrapped suggest item must not arm the silence fallback"
    );
}

#[test]
fn suggest_following_real_question_preserves_question_candidate() {
    let changed = [
        ChangedRow {
            row_index: 0,
            text: "Should I proceed?".into(),
        },
        ChangedRow {
            row_index: 1,
            text: "suggest: [ Review it | Inspect the report |".into(),
        },
        ChangedRow {
            row_index: 2,
            text: "  Chi ha lanciato powermetrics?".into(),
        },
    ];
    assert_eq!(
        extract_question_line(&changed),
        Some("Should I proceed?".into())
    );
}

#[test]
fn closing_suggest_does_not_hide_a_later_question() {
    let rows = screen(&[
        "suggest: [ Inspect the report | Review the changes |",
        "  Chi ha lanciato powermetrics? ]",
        "Should I proceed?",
        "────────────────────────────────",
        "> ",
    ]);
    assert_eq!(
        find_last_chat_question(&rows),
        Some("Should I proceed?".into())
    );
}

#[test]
fn ordinary_question_with_protocol_punctuation_remains_visible() {
    let question = "Should I use [safe] mode | continue?";
    let rows = screen(&[question, "────────────────────────────────", "> "]);
    assert_eq!(find_last_chat_question(&rows), Some(question.into()));
    assert_eq!(
        extract_question_line(&[ChangedRow {
            row_index: 0,
            text: question.into(),
        }]),
        Some(question.into())
    );
}

#[tokio::test(flavor = "current_thread")]
async fn hooked_claude_keeps_suggestions_distinct_from_real_questions() {
    let sid = "hooked-claude-suggest-question";
    let state = accumulating_state(sid);
    agent_session(&state, sid, SHELL_IDLE);
    {
        let mut session = state.session_maps.session_states.get_mut(sid).unwrap();
        session.agent_type = Some("claude".into());
        session.hook_instrumented = true;
    }
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(
        "claude-wrapped-suggest-question-synthetic.tcap",
    ))
    .expect("valid synthetic PTY capture");
    let (rows, cols) = capture.geometry.expect("recorded terminal geometry");
    install_test_grid(&state, sid, rows, cols, 2000);
    let silence = test_session_silence(&state, sid);
    let mut processor = ChunkProcessor::new(None, None);
    for record in capture.records {
        processor.process_chunk(
            std::str::from_utf8(&record.data).unwrap(),
            &silence,
            sid,
            &state,
        );
    }
    assert!(
        silence.lock().native_state.activity().is_none(),
        "configured hooks need a runtime marker before heuristic suppression"
    );
    let screen = state
        .grid
        .vt_log_buffers
        .get(sid)
        .unwrap()
        .lock()
        .screen_rows();
    assert_eq!(
        current_chat_question(&screen),
        CurrentChatQuestion::PromptAnchored(None)
    );
    assert!(
        !state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .awaiting_input
    );

    // A plain question may be pending before hooks start. The next submitted
    // prompt and observed busy marker must clear its badge.
    state.emit_pty_event(heuristic_question(sid, "Shall I continue?"));
    assert!(await_session(&state, sid, |s| s.awaiting_input).await);
    note_submitted_input(&state, sid);
    processor.process_chunk("\x1b]7770;state=busy\x07", &silence, sid, &state);
    assert!(await_session(&state, sid, |s| !s.awaiting_input).await);

    // AskUserQuestion still has an authoritative awaiting signal.
    processor.process_chunk("\x1b]7770;state=awaiting\x07", &silence, sid, &state);
    assert!(
        await_session(&state, sid, |s| s.awaiting_input && s.question_confident).await,
        "AskUserQuestion must report a confident question"
    );
}

#[test]
fn test_find_last_chat_question_no_question() {
    // Agent statement (not a question) above prompt → None.
    let rows = screen(&[
        "I have completed the refactor.",
        "",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
}

#[test]
fn test_find_last_chat_question_only_checks_first_chat_line() {
    // With multiple chat lines above the prompt, only the immediately
    // preceding one is considered — even if an older line ends with `?`.
    let rows = screen(&[
        "Old question from earlier?",
        "Here is some context.",
        "Do you agree with this plan?",
        "",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    // Last chat line is the empty line (skipped), then "Do you agree…?" → detected
    assert_eq!(
        find_last_chat_question(&rows),
        Some("Do you agree with this plan?".to_string()),
    );
}

#[test]
fn test_find_last_chat_question_non_question_last_line_blocks() {
    // If the last chat line above the prompt is not a question, we do NOT
    // keep walking upward to find an older question.
    let rows = screen(&[
        "Shall I proceed?",
        "Here is some unrelated follow-up text.",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
}

#[test]
fn test_find_last_chat_question_rejects_code_syntax() {
    // `?` in code syntax must not be treated as a question.
    let rows = screen(&[
        "let x = map.get(&key)?",
        "",
        "────────────────────────────────",
        "> ",
        "────────────────────────────────",
        "⏵⏵ bypass permissions on",
    ]);
    assert_eq!(find_last_chat_question(&rows), None);
}

#[test]
fn test_find_last_chat_question_codex_layout() {
    // Codex has no separator lines — the walk must still find the question.
    let rows = screen(&[
        "Do you want me to proceed?",
        "",
        "› ",
        "",
        "  gpt-5.3-codex high · 100% left · ~/project",
    ]);
    assert_eq!(
        find_last_chat_question(&rows),
        Some("Do you want me to proceed?".to_string()),
    );
}

// --- extract_question_line content filter tests ---

fn make_rows(texts: &[&str]) -> Vec<ChangedRow> {
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| ChangedRow {
            row_index: i,
            text: t.to_string(),
        })
        .collect()
}

#[test]
fn test_extract_question_line_rejects_code_comment() {
    let rows = make_rows(&["// What is this?"]);
    assert_eq!(extract_question_line(&rows), None);
}

#[test]
fn test_extract_question_line_rejects_markdown_header() {
    let rows = make_rows(&["## FAQ?"]);
    assert_eq!(extract_question_line(&rows), None);
}

#[test]
fn test_extract_question_line_rejects_diff_context() {
    assert_eq!(extract_question_line(&make_rows(&["+  if x?"])), None);
    assert_eq!(extract_question_line(&make_rows(&["-  if x?"])), None);
    assert_eq!(extract_question_line(&make_rows(&[">  quoted?"])), None);
}

#[test]
fn test_extract_question_line_rejects_numbered_diff_context() {
    assert_eq!(
        extract_question_line(&make_rows(&["1 +Run the following release checklist?"])),
        None,
        "a numbered diff row must not seed awaiting-question silence detection"
    );
}

#[test]
fn test_extract_question_line_rejects_code_syntax() {
    assert_eq!(
        extract_question_line(&make_rows(&["fn foo() -> Option<bool>?"])),
        None
    );
    assert_eq!(
        extract_question_line(&make_rows(&["map.entry(key)?"])),
        None
    );
    assert_eq!(extract_question_line(&make_rows(&["let x = a::b?"])), None);
}

#[test]
fn test_extract_question_line_accepts_real_question() {
    let rows = make_rows(&["Do you want to proceed?"]);
    assert_eq!(
        extract_question_line(&rows),
        Some("Do you want to proceed?".to_string())
    );
}

#[test]
fn test_extract_question_line_accepts_yn_prompt() {
    // Y/n prompt ends with `]`, not `?` — extract_question_line only matches `?`-ending.
    // The actual question before the Y/n suffix ends with `?`:
    let rows = make_rows(&["Continue?"]);
    assert_eq!(extract_question_line(&rows), Some("Continue?".to_string()));
}

#[test]
fn test_extract_question_line_accepts_short_natural_question() {
    // Boss confirmed: "continuo?" is a valid question
    let rows = make_rows(&["continuo?"]);
    assert_eq!(extract_question_line(&rows), Some("continuo?".to_string()));
}

#[test]
fn test_extract_question_line_rejects_asterisk_comment() {
    let rows = make_rows(&["* What is this?"]);
    assert_eq!(extract_question_line(&rows), None);
}

#[test]
fn test_extract_question_line_accepts_parenthetical_options() {
    let rows = make_rows(&["Continue (yes/no)?"]);
    assert_eq!(
        extract_question_line(&rows),
        Some("Continue (yes/no)?".to_string())
    );
}

#[test]
fn test_extract_question_line_accepts_yn_parens() {
    let rows = make_rows(&["Procedo (s/n)?"]);
    assert_eq!(
        extract_question_line(&rows),
        Some("Procedo (s/n)?".to_string())
    );
}

#[test]
fn test_extract_question_line_accepts_option_prompt() {
    let rows = make_rows(&["Apply changes (y)?"]);
    assert_eq!(
        extract_question_line(&rows),
        Some("Apply changes (y)?".to_string())
    );
}

#[test]
fn test_extract_question_line_rejects_rust_try() {
    assert_eq!(extract_question_line(&make_rows(&["foo.bar()?"])), None);
}

#[test]
fn test_extract_question_line_rejects_generic_try() {
    // Also caught by `::` filter
    assert_eq!(extract_question_line(&make_rows(&["Vec::new()?"])), None);
}

#[test]
fn test_extract_question_line_rejects_method_chain_try() {
    assert_eq!(
        extract_question_line(&make_rows(&["iter().map(|x| x)?"])),
        None
    );
}

// --- Prompt-prefixed user input rejection ---

#[test]
fn test_extract_question_line_rejects_claude_prompt() {
    assert_eq!(extract_question_line(&make_rows(&["❯ tutto ok?"])), None);
}

#[test]
fn test_extract_question_line_rejects_codex_prompt() {
    assert_eq!(
        extract_question_line(&make_rows(&["› is this done?"])),
        None
    );
}

#[test]
fn test_extract_question_line_rejects_gemini_prompt() {
    assert_eq!(
        extract_question_line(&make_rows(&["> are you sure?"])),
        None
    );
}

// --- Resize grace period tests ---

#[test]
fn test_resize_grace_active_immediately_after_resize() {
    let mut s = SilenceState::new();
    s.on_resize();
    assert!(
        s.is_resize_grace(),
        "grace period should be active right after resize"
    );
}

#[test]
fn test_resize_grace_inactive_before_resize() {
    let s = SilenceState::new();
    assert!(
        !s.is_resize_grace(),
        "grace period should be inactive with no resize"
    );
}

/// The grace re-arm reads "the durable log did not grow" as "this chunk was a
/// SIGWINCH repaint". In the ALTERNATE screen that reading is always wrong:
/// `VtLogBuffer::process` skips log capture entirely while alt is active, so
/// `total_lines()` is frozen no matter how much the agent writes. Every chunk
/// therefore re-armed the grace, and one resize suppressed low-confidence
/// questions, rate-limit and API-error events plus the BUSY transition until
/// the agent went quiet for a full second.
///
/// The probe reads `last_resize_at` directly instead of sleeping out the
/// window: the re-arm IS that assignment, so whether the stamp moved is the
/// behaviour, not a proxy for it.
///
/// This latch cannot become a `.tcap` fixture. A capture records PTY output
/// and user input bytes, and `replay_capture` drives `VtLogBuffer::process` +
/// `raw_stream_events` + `parse_clean_lines` with no `SilenceState` at all —
/// but the trigger here is `resize_pty` calling `on_resize()`, which is
/// out-of-band and appears nowhere in the byte stream. The grace is only
/// reachable through `process_chunk`, so that is where the test has to sit.
#[test]
fn resize_grace_re_arms_only_on_a_repaint_never_on_agent_output() {
    use std::sync::atomic::AtomicU64;

    /// Feeds `prelude` then `chunk` through the real `process_chunk` with the
    /// grace armed and 200 ms left to run, and reports whether `chunk`
    /// pushed the grace deadline forward.
    fn re_armed_by(sid: &str, prelude: &str, chunk: &str) -> bool {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let silence = Arc::new(Mutex::new(SilenceState::new()));
        state
            .session_maps
            .silence_states
            .insert(sid.to_string(), silence.clone());
        state.session_maps.shell_states.insert(
            sid.to_string(),
            std::sync::atomic::AtomicU8::new(SHELL_NULL),
        );
        // Six rows: a screenful plus one line is enough to scroll and grow
        // the durable log, which is what "real output" means in primary.
        install_test_grid(&state, sid, 6, 40, 1000);
        state
            .session_maps
            .output_buffers
            .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
        state
            .session_maps
            .last_output_ms
            .insert(sid.to_string(), AtomicU64::new(0));

        let mut cp = ChunkProcessor::new(None, None);
        cp.process_chunk(prelude, &silence, sid, &state);

        // Arm the grace with 200 ms left: a re-arm is visible as a moved
        // stamp, and no sleep is needed to tell the two apart.
        let armed_at =
            std::time::Instant::now() - RESIZE_GRACE + std::time::Duration::from_millis(200);
        silence.lock().last_resize_at = Some(armed_at);
        assert!(
            silence.lock().is_resize_grace(),
            "precondition: the grace must still be running when the chunk lands"
        );

        cp.process_chunk(chunk, &silence, sid, &state);
        silence.lock().last_resize_at != Some(armed_at)
    }

    // Primary screen, pure repaint: no new line scrolled in, so this is the
    // post-SIGWINCH reflow the extension exists for. It must still re-arm.
    assert!(
        re_armed_by(
            "grace-primary-repaint",
            "one\r\ntwo\r\n",
            "\x1b[H\x1b[2Kone"
        ),
        "a primary-screen repaint must still extend the grace"
    );

    // Primary screen, real output: eight lines on a six-row screen scroll the
    // oldest into the durable log. Genuine work must end the extension.
    assert!(
        !re_armed_by(
            "grace-primary-growth",
            "boot\r\n",
            "l1\r\nl2\r\nl3\r\nl4\r\nl5\r\nl6\r\nl7\r\nl8\r\n"
        ),
        "growing output must not extend the grace"
    );

    // Alternate screen, the same real output. The log cannot grow here, so
    // the unfixed check calls it a repaint and latches the grace forever.
    assert!(
        !re_armed_by(
            "grace-alt-output",
            "\x1b[?1049h",
            "l1\r\nl2\r\nl3\r\nl4\r\nl5\r\nl6\r\nl7\r\nl8\r\n"
        ),
        "alternate-screen output must not extend the grace — the durable log \
             is frozen there, so a frozen total is not evidence of a repaint"
    );
}

// --- Startup grace period tests ---

#[test]
fn test_startup_grace_active_on_new_session() {
    let s = SilenceState::new();
    assert!(
        s.is_startup_grace(),
        "startup grace should be active on new session"
    );
}

#[test]
fn test_startup_grace_settles_after_silence() {
    let mut s = SilenceState::new();
    // Simulate output stopping long enough ago
    s.last_output_at =
        std::time::Instant::now() - STARTUP_SETTLE_SILENCE - std::time::Duration::from_millis(100);
    s.check_startup_settle();
    assert!(
        !s.is_startup_grace(),
        "startup grace should end after output silence"
    );
}

#[test]
fn test_startup_grace_persists_during_output() {
    let mut s = SilenceState::new();
    // Output is recent — grace should persist
    s.last_output_at = std::time::Instant::now();
    s.check_startup_settle();
    assert!(
        s.is_startup_grace(),
        "startup grace should persist while output is flowing"
    );
}

// --- VtLogBuffer + parse_clean_lines pipeline tests ---

/// VtLogBuffer changed rows feed parse_clean_lines and produce a StatusLine event
/// for normal screen output.
#[test]
fn test_vt_log_pipeline_status_line_normal_screen() {
    use crate::output_parser::{OutputParser, ParsedEvent};
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let mut parser = OutputParser::new();

    let changed = vt_log.process(b"* Reading files...");
    let events = parser.parse_clean_lines(&changed, true);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ParsedEvent::StatusLine { .. })),
        "expected StatusLine from normal screen, got: {:?}",
        events
    );
}

/// The production chunk pipeline captures an alternate-screen intent.
#[cfg(unix)]
#[test]
fn test_vt_log_pipeline_intent_alternate_screen() {
    let (events, entries) =
        run_progress_intent_case(&["intent: Doing work (Test)"], 80, true, false);
    assert_eq!(events, [("Doing work".into(), Some("Test".into()))]);
    assert_eq!(entries, ["Doing work"]);
}

/// Replays the recorded output of a capture through the production raw-stream
/// path, one PTY read at a time, so chunk boundaries match the live session.
fn raw_stream_events_of_capture(name: &str) -> Vec<ParsedEvent> {
    let capture =
        crate::pty_capture::decode_capture(&agent_prompt_fixture(name)).expect("valid capture");
    let mut carry = String::new();
    let mut events = Vec::new();
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            raw_stream_events(
                &mut carry,
                &String::from_utf8_lossy(&record.data),
                &mut events,
            );
        }
    }
    events
}

/// The recorded Claude Code and grok progress bytes reach the event stream the
/// frontend store reads (`progress` in `terminals.ts`). Catches: a parser that
/// accepts the synthetic form but not the bytes these agents really send.
#[test]
fn captured_claude_and_grok_progress_reaches_the_event_stream() {
    for (fixture, expected) in [
        (
            "claude-2627-permission-accept.tcap",
            vec![(0, None), (3, None), (0, None)],
        ),
        (
            "grok-hook-ask-2624.tcap",
            vec![(3, None), (3, None), (3, None)],
        ),
    ] {
        // Empty and negative values are absent (`None`), not 0.
        let progress: Vec<(u8, Option<u8>)> = raw_stream_events_of_capture(fixture)
            .into_iter()
            .filter_map(|e| match e {
                ParsedEvent::Progress { state, value } => Some((state, value)),
                _ => None,
            })
            .collect();
        assert_eq!(progress, expected, "{fixture}");
    }
}

/// Claude Code's plain OSC 9 notification takes the OSC 777 path. Catches: the
/// recorded OSC 9 permission notification being lost on the raw stream.
#[test]
fn captured_claude_osc9_notification_reaches_the_event_stream() {
    assert_eq!(
        awaiting_prompts(&raw_stream_events_of_capture("claude-narrow-2093.tcap")),
        vec!["Claude needs your permission".to_string()]
    );
}

/// parse_osc94 is called on raw data (OSC 9;4 is invisible in clean rows).
#[test]
fn test_osc94_from_raw_stream() {
    use crate::output_parser::{ParsedEvent, parse_osc94};

    let raw = "\x1b]9;4;1;50\x07"; // OSC 9;4 progress 50%
    let event = parse_osc94(raw);
    assert!(
        matches!(event, Some(ParsedEvent::Progress { .. })),
        "expected Progress from raw OSC 9;4, got: {:?}",
        event
    );
}

/// Same raw-stream invisibility applies to every non-normal state, not
/// just the original state=1 case above — error/indeterminate/warning
/// are just as absent from the vt100-rendered clean rows.
#[test]
fn test_osc94_error_indeterminate_warning_from_raw_stream() {
    use crate::output_parser::{ParsedEvent, parse_osc94};

    for raw in [
        "\x1b]9;4;2;50\x07", // error
        "\x1b]9;4;3;\x07",   // indeterminate, no value
        "\x1b]9;4;4;30\x07", // warning
    ] {
        let event = parse_osc94(raw);
        assert!(
            matches!(event, Some(ParsedEvent::Progress { .. })),
            "expected Progress from raw OSC 9;4 sequence {:?}, got: {:?}",
            raw,
            event
        );
    }
}

/// extract_question_line finds `?`-ending rows from VtLogBuffer output.
#[test]
fn test_extract_question_line_basic() {
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let changed = vt_log.process(b"Would you like to proceed?");
    assert_eq!(
        extract_question_line(&changed).as_deref(),
        Some("Would you like to proceed?")
    );
}

/// Question row must be found even when a mode line with a higher row index
/// arrives in the same chunk (e.g. Claude Code question + ⏵⏵ status line).
#[test]
fn test_extract_question_line_with_mode_line_same_chunk() {
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let data = b"Le committo?\r\n\r\n\xe2\x8f\xb5\xe2\x8f\xb5 Reading files";
    let changed = vt_log.process(data);
    assert_eq!(
        extract_question_line(&changed).as_deref(),
        Some("Le committo?"),
        "question must be found even when mode line is on a later row; changed_rows: {:?}",
        changed
            .iter()
            .map(|r| format!("[{}] {:?}", r.row_index, r.text))
            .collect::<Vec<_>>()
    );
}

/// Question must be found in alternate screen with cursor-positioned rows.
#[test]
fn test_extract_question_line_alternate_screen() {
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let _ = vt_log.process(b"\x1b[?1049h");
    let data = b"\x1b[5;1HDo you want to proceed?\x1b[23;1H* Thinking...";
    let changed = vt_log.process(data);
    assert_eq!(
        extract_question_line(&changed).as_deref(),
        Some("Do you want to proceed?"),
        "question must be found in alternate screen; changed_rows: {:?}",
        changed
            .iter()
            .map(|r| format!("[{}] {:?}", r.row_index, r.text))
            .collect::<Vec<_>>()
    );
}

// --- Headless reader structured event tests ---

/// A title-less marker reaches the journal at the idle boundary.
#[cfg(unix)]
#[test]
fn test_headless_reader_intent_event_logic() {
    let (events, entries) =
        run_progress_intent_case(&["intent: Testing headless reader"], 80, true, true);
    assert_eq!(events, [("Testing headless reader".into(), None)]);
    assert_eq!(entries, ["Testing headless reader"]);
}

/// The headless reader emits events for alternate screen content (e.g. Claude Code).
#[test]
fn test_headless_reader_alternate_screen_events() {
    use crate::output_parser::{OutputParser, ParsedEvent};
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let mut parser = OutputParser::new();

    let _ = vt_log.process(b"\x1b[?1049h"); // enter alternate screen
    let changed = vt_log.process(b"* Reading files...");
    let events = parser.parse_clean_lines(&changed, true);

    assert!(
        events
            .iter()
            .any(|e| matches!(e, ParsedEvent::StatusLine { .. })),
        "headless reader must detect StatusLine during alternate screen, got: {:?}",
        events
    );
}

// --- Escape sequence handling diagnostics (using TerminalGrid) ---

/// Verify that `\x1b[<n>F` (CPL — Cursor Previous Line) is handled
/// and does NOT leak parameter digits into screen cell text.
#[test]
fn test_cpl_sequence_does_not_leak() {
    let mut grid = crate::terminal_grid::TerminalGrid::new(24, 80, 0);
    grid.process(b"\n");
    grid.process(b"old content here\n");
    grid.process(b"\x1b[1F");
    grid.process(b"new content");
    let row1 = grid.get_row_text(1);
    assert_eq!(
        row1.trim_end(),
        "new content here",
        "CPL should move cursor up; row1 = {:?}",
        row1
    );
    assert!(
        !row1.contains("1F"),
        "escape param '1F' leaked into screen text: {:?}",
        row1
    );
}

/// Verify that `\x1b[<n>E` (CNL — Cursor Next Line) is handled.
#[test]
fn test_cnl_sequence_does_not_leak() {
    let mut grid = crate::terminal_grid::TerminalGrid::new(24, 80, 0);
    grid.process(b"line0");
    grid.process(b"\x1b[1E");
    grid.process(b"line1");
    let row0 = grid.get_row_text(0);
    let row1 = grid.get_row_text(1);
    assert_eq!(
        row0.trim_end(),
        "line0",
        "row0 should be unchanged; got {:?}",
        row0
    );
    assert_eq!(
        row1.trim_end(),
        "line1",
        "CNL should move cursor down; got {:?}",
        row1
    );
}

/// Ink's CPL overwrite reaches the same chunk pipeline as a live PTY.
#[cfg(unix)]
#[test]
fn test_vt100_ink_style_intent_with_cpl() {
    let (events, entries) = run_progress_intent_case(
        &[
            "placeholder text\r\n",
            "\x1b[1F\x1b[2Kintent: Fix all 34 documentation gaps (Fixing gaps)",
        ],
        80,
        true,
        false,
    );
    assert_eq!(
        events,
        [(
            "Fix all 34 documentation gaps".into(),
            Some("Fixing gaps".into())
        )]
    );
    assert_eq!(entries, ["Fix all 34 documentation gaps"]);
}

/// Chunked delivery: CSI split across two process() calls.
/// Verifies the vt100 parser buffers incomplete escapes correctly.
#[test]
fn test_vt100_chunked_csi_does_not_leak() {
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let _ = vt_log.process(b"\x1b[?1049h"); // alternate screen
    let _ = vt_log.process(b"old line\r\n");

    // Chunk 1: partial CSI (just the introducer)
    let changed1 = vt_log.process(b"\x1b[");
    // Chunk 2: parameter + final byte completing CPL, then text
    let changed2 = vt_log.process(b"1Fintent: Fix all gaps");

    // Check that no row contains literal "1F" as text
    for row in changed1.iter().chain(changed2.iter()) {
        assert!(
            !row.text.contains("1F"),
            "chunked CSI leaked '1F' into row text: {:?}",
            row.text
        );
    }
}

/// Test what happens when CSI is aborted by an unexpected byte.
#[test]
fn test_aborted_csi_does_not_leak_digits() {
    let mut grid = crate::terminal_grid::TerminalGrid::new(24, 80, 0);
    // \x1b[1\x1b[2K — the first CSI is aborted by the second ESC
    grid.process(b"\x1b[1\x1b[2KHello");
    let row = grid.get_row_text(0);
    eprintln!("aborted CSI row: {:?}", row);
    assert!(
        !row.starts_with('1'),
        "aborted CSI parameter '1' should not appear in cell text: {:?}",
        row
    );
}

/// Test that unknown private CSI sequences don't leak.
#[test]
fn test_unknown_private_csi_does_not_leak() {
    let mut grid = crate::terminal_grid::TerminalGrid::new(24, 80, 0);
    // \x1b[?1234z — fictional private sequence with unknown final byte 'z'
    grid.process(b"\x1b[?1234zVisible text");
    let row = grid.get_row_text(0);
    eprintln!("unknown private CSI row: {:?}", row);
    assert_eq!(
        row.trim_end(),
        "Visible text",
        "unknown private CSI should not leak; got: {:?}",
        row
    );
}

/// Simulate realistic Ink output with SGR + cursor movement + text.
/// This mimics what Claude Code actually sends through the PTY.
#[cfg(unix)]
#[test]
fn test_vt100_realistic_ink_render_cycle() {
    let (events, entries) = run_progress_intent_case(
        &[
            "\x1b[1;1H\x1b[38;2;128;128;128m●\x1b[0m \x1b[1mintent: Reading codebase structure (Reading code)\x1b[0m",
            "\x1b[1F\x1b[2K\x1b[38;2;128;128;128m●\x1b[0m \x1b[1mintent: Fix all 34 documentation gaps (Fixing gaps)\x1b[0m",
        ],
        80,
        true,
        false,
    );
    assert_eq!(
        events,
        [
            (
                "Reading codebase structure".into(),
                Some("Reading code".into())
            ),
            (
                "Fix all 34 documentation gaps".into(),
                Some("Fixing gaps".into())
            )
        ]
    );
    assert_eq!(
        entries,
        [
            "Fix all 34 documentation gaps",
            "Reading codebase structure"
        ]
    );
}

/// Multi-chunk Ink render: data arrives in small fragments.
#[test]
fn test_vt100_fragmented_ink_output() {
    use crate::state::VtLogBuffer;

    let mut vt_log = VtLogBuffer::new(24, 80, 1000);
    let _ = vt_log.process(b"\x1b[?1049h");

    // Simulate fragmented delivery of: \x1b[1F\x1b[2Kintent: Fix all gaps
    let fragments: Vec<&[u8]> = vec![
        b"\x1b[", // CSI introducer
        b"1",     // parameter
        b"F",     // final byte (CPL)
        b"\x1b[", // CSI introducer
        b"2K",    // erase line
        b"intent: Fix all gaps",
    ];

    let mut all_changed = Vec::new();
    for frag in fragments {
        let changed = vt_log.process(frag);
        all_changed.extend(changed);
    }

    // Check no row contains '1F' leak
    for row in &all_changed {
        eprintln!("fragmented row[{}]: {:?}", row.row_index, row.text);
        assert!(
            !row.text.contains("1F"),
            "fragmented delivery leaked '1F': {:?}",
            row.text
        );
    }
}

// --- Shell state transition tests ---

#[test]
fn test_shell_state_busy_on_real_output() {
    use std::sync::atomic::{AtomicU8, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_NULL));
    state.session_maps.last_output_ms.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU64::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64,
        ),
    );

    // Transition null → busy
    assert!(
        try_shell_transition(&state, sid, SHELL_NULL, SHELL_BUSY, true),
        "should transition null → busy"
    );
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Relaxed),
        SHELL_BUSY
    );

    // Transition busy → busy should fail (already busy, no re-emit)
    assert!(
        !try_shell_transition(&state, sid, SHELL_NULL, SHELL_BUSY, true),
        "should NOT re-transition to busy"
    );
}

#[test]
fn test_shell_state_idle_after_500ms() {
    use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());

    // Set last output to 600ms ago (> SHELL_IDLE_MS)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 600));

    assert!(
        should_transition_idle(&state, sid).should_transition,
        "should be ready to transition idle (600ms elapsed, no sub-tasks)"
    );
    assert!(
        try_shell_transition(&state, sid, SHELL_BUSY, SHELL_IDLE, true),
        "should transition busy → idle"
    );
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Relaxed),
        SHELL_IDLE
    );
}

#[test]
fn test_shell_state_no_idle_with_subtasks() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));

    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            active_sub_tasks: 2,
            ..Default::default()
        },
    );

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 600));

    assert!(
        !should_transition_idle(&state, sid).should_transition,
        "should NOT transition idle when active_sub_tasks > 0 and elapsed < SUBTASK_STALE_MS"
    );
}

#[test]
fn test_shell_state_idle_stale_subtasks_force_cleared() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));

    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            active_sub_tasks: 2,
            ..Default::default()
        },
    );

    // Set last output to 31s ago (> SUBTASK_STALE_MS)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 31_000));

    assert!(
        should_transition_idle(&state, sid).should_transition,
        "should transition idle when active_sub_tasks > 0 but elapsed >= SUBTASK_STALE_MS"
    );
    // Verify the stale counter was force-cleared
    let sub = state
        .session_maps
        .session_states
        .get(sid)
        .map(|s| s.active_sub_tasks)
        .unwrap_or(999);
    assert_eq!(sub, 0, "active_sub_tasks should be force-cleared to 0");
}

// ---- Activity pulse (story 625-56b0) ----
//
// What these protect: commit cda39f31 deleted the `pty-output` emit and left
// the frontend listener subscribed to it, so desktop `lastDataAt` and the
// background-tab unread flag silently froze for a commit. Nothing failed,
// because no test tied a producer to a consumer.
//
// LIMIT, stated rather than papered over: these drive `ActivityPulse`
// directly. They prove the pulse throttles and reaches the bus, and the
// frontend suite (`transport.test.ts`) proves both transports route the
// event to `onActivity`. Neither proves the PTY reader loop still CALLS
// `pulse()` — that needs a live PTY, and this crate has no harness that
// spawns one. Deleting the call site would still pass; deleting or renaming
// either end of the signal would not.

/// A session that produces output must announce it on the bus.
#[test]
fn activity_pulse_emits_on_first_output() {
    let state = crate::state::tests_support::make_test_app_state();
    let mut rx = state.event_bus.subscribe();
    let mut pulse = ActivityPulse::new();

    pulse.pulse(&state, "sess-a");

    match rx.try_recv().expect("bus must receive the activity pulse") {
        crate::state::AppEvent::PtyActivity { session_id } => {
            assert_eq!(session_id, "sess-a");
        }
        other => panic!("unexpected event variant: {other:?}"),
    }
}

/// Repeated output inside the window collapses to one pulse. Dropping is the
/// intended behaviour here — the signal is payload-free and idempotent, so a
/// suppressed pulse carries nothing a later one does not.
#[test]
fn activity_pulse_suppresses_repeats_inside_window() {
    let state = crate::state::tests_support::make_test_app_state();
    let mut rx = state.event_bus.subscribe();
    let mut pulse = ActivityPulse::new();

    for _ in 0..50 {
        pulse.pulse(&state, "sess-a");
    }

    assert!(
        matches!(
            rx.try_recv(),
            Ok(crate::state::AppEvent::PtyActivity { .. })
        ),
        "first pulse must go out"
    );
    assert!(
        rx.try_recv().is_err(),
        "a burst inside one window must collapse to a single pulse"
    );
}

/// ...but the session must not go quiet forever: once the window has passed,
/// the next chunk pulses again. A latch here would freeze `lastDataAt` at the
/// first byte of a long-running command, which is the bug in a new costume.
#[test]
fn activity_pulse_resumes_after_window() {
    let state = crate::state::tests_support::make_test_app_state();
    let mut rx = state.event_bus.subscribe();
    let mut pulse = ActivityPulse::new();

    pulse.pulse(&state, "sess-a");
    let _ = rx.try_recv();
    // Reach back past the window instead of sleeping through it.
    pulse.last = Some(std::time::Instant::now() - ACTIVITY_PULSE_WINDOW);
    pulse.pulse(&state, "sess-a");

    assert!(
        matches!(
            rx.try_recv(),
            Ok(crate::state::AppEvent::PtyActivity { .. })
        ),
        "a chunk after the window must pulse again"
    );
}

// The matching guarantee — that the pulse must NOT restamp
// `SessionState.last_activity_ms` — is asserted in `state.rs`, next to the
// accumulator that owns that field.

/// Story 1366-2b3e/H1: when the stale-subtasks recovery path force-clears
/// the in-memory counter, the caller must emit ActiveSubtasks{count:0}
/// so the frontend store and notification gate also reset.
#[test]
fn test_force_cleared_subtasks_signal_propagates() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            active_sub_tasks: 3,
            ..Default::default()
        },
    );
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 31_000));

    let decision = should_transition_idle(&state, sid);
    assert!(
        decision.should_transition,
        "stale path must transition idle"
    );
    assert!(
        decision.force_cleared_subtasks,
        "stale path must signal force-clear so caller emits count=0"
    );

    // Subscribe BEFORE emitting so the broadcast is captured.
    let mut rx = state.event_bus.subscribe();
    emit_active_subtasks(&state, sid, 0, "");

    let event = rx.try_recv().expect("event bus must receive PtyParsed");
    match event {
        crate::state::AppEvent::PtyParsed { session_id, parsed } => {
            assert_eq!(session_id, sid);
            let kind = parsed.get("type").and_then(|v| v.as_str()).unwrap_or("");
            assert_eq!(kind, "active-subtasks", "wrong event variant: {parsed}");
            let count = parsed.get("count").and_then(|v| v.as_u64()).unwrap_or(999);
            assert_eq!(count, 0, "count must be 0 to clear the badge");
        }
        other => panic!("unexpected event variant: {other:?}"),
    }
}

/// Inverse: the normal idle path (no sub-tasks at all) must NOT signal
/// force_cleared_subtasks — otherwise we would emit redundant count=0
/// events on every healthy busy→idle.
#[test]
fn test_normal_idle_does_not_signal_force_clear() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 600));

    let decision = should_transition_idle(&state, sid);
    assert!(decision.should_transition);
    assert!(
        !decision.force_cleared_subtasks,
        "no-sub-tasks idle must not request a redundant count=0 emission"
    );
}

#[test]
fn test_shell_state_no_idle_agent_session_under_agent_threshold() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));

    // Agent session: agent_type is set
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );

    // 600ms elapsed — would trigger idle for a shell, but NOT for an agent session
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 600));

    assert!(
        !should_transition_idle(&state, sid).should_transition,
        "agent session should NOT transition idle at 600ms (under AGENT_IDLE_MS)"
    );
}

#[test]
fn test_shell_state_idle_agent_session_over_agent_threshold() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));

    // Agent session: agent_type is set
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );

    // 3000ms elapsed — over the 2500ms agent threshold
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 3000));

    assert!(
        should_transition_idle(&state, sid).should_transition,
        "agent session SHOULD transition idle after agent threshold"
    );
}

#[test]
fn test_shell_state_no_idle_before_500ms() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 200));

    assert!(
        !should_transition_idle(&state, sid).should_transition,
        "should NOT transition idle when only 200ms elapsed"
    );
}

#[test]
fn test_shell_state_cas_prevents_duplicate_idle() {
    use std::sync::atomic::{AtomicU8, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));

    // First CAS succeeds
    assert!(try_shell_transition(
        &state, sid, SHELL_BUSY, SHELL_IDLE, true
    ));
    // Second CAS fails (already idle)
    assert!(
        !try_shell_transition(&state, sid, SHELL_BUSY, SHELL_IDLE, true),
        "second idle transition must fail — already idle"
    );
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Relaxed),
        SHELL_IDLE
    );
}

#[test]
fn test_shell_state_idle_to_busy_on_real_output() {
    use std::sync::atomic::{AtomicU8, Ordering};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_IDLE));

    assert!(
        try_shell_transition(&state, sid, SHELL_IDLE, SHELL_BUSY, true),
        "should transition idle → busy on real output"
    );
    assert_eq!(
        state
            .session_maps
            .shell_states
            .get(sid)
            .unwrap()
            .load(Ordering::Relaxed),
        SHELL_BUSY
    );
}

// --- Backup idle guard: has_recent_chunks ---

#[test]
fn test_has_recent_chunks_true_after_any_chunk() {
    let mut s = SilenceState::new();
    // Any chunk (including chrome-only) updates last_chunk_at
    s.on_chunk(false, None, true, true, false);
    assert!(
        s.has_recent_chunks(),
        "has_recent_chunks should be true right after any chunk"
    );
}

#[test]
fn test_has_recent_chunks_true_after_real_chunk() {
    let mut s = SilenceState::new();
    s.on_chunk(false, None, false, false, false);
    assert!(
        s.has_recent_chunks(),
        "has_recent_chunks should be true right after a real output chunk"
    );
}

#[test]
fn test_has_recent_chunks_false_when_no_chunks_for_2s() {
    let mut s = SilenceState::new();
    s.on_chunk(false, None, true, true, false);
    // Backdate last_chunk_at to 3 seconds ago
    s.last_chunk_at = std::time::Instant::now() - std::time::Duration::from_secs(3);
    assert!(
        !s.has_recent_chunks(),
        "has_recent_chunks should be false when last chunk was 3s ago"
    );
}

#[test]
fn test_backup_idle_blocked_when_chunks_arriving() {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "test-session";
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_BUSY));
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());

    // last_output_ms is 600ms ago (stale — would normally trigger idle)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(now - 600));

    // Any chunk just arrived (real or chrome-only)
    let mut silence = SilenceState::new();
    silence.on_chunk(false, None, false, false, false); // chunk just arrived

    // should_transition_idle says yes (based on last_output_ms alone)
    assert!(
        should_transition_idle(&state, sid).should_transition,
        "should_transition_idle sees stale last_output_ms"
    );
    // But has_recent_chunks blocks the backup timer (recent chunk activity)
    assert!(
        silence.has_recent_chunks(),
        "backup idle must be blocked because chunks are arriving"
    );
}

// Status-line idle transition: covered by test_backup_idle_blocked_by_chrome_only_ticks.
// Status-line ticking proves the agent is alive — the reader thread's !has_status_line
// guard blocks idle, and has_recent_chunks() (using last_chunk_at) blocks the backup timer.

#[test]
fn test_is_spinner_row_distinguishes_spinner_from_static_chrome() {
    // Spinner rows prove agent is alive
    assert!(crate::chrome::is_spinner_row("✻ Cogitated for 3m 47s"));
    assert!(crate::chrome::is_spinner_row("⠋ Generating..."));
    // Tool progress spinners prove agent is alive
    assert!(crate::chrome::is_spinner_row("◐ Bash: .../b..."));
    assert!(crate::chrome::is_spinner_row("◑ Read: src/main.rs"));
    // Static chrome does NOT prove agent is alive
    assert!(!crate::chrome::is_spinner_row("⏵ auto mode"));
    assert!(!crate::chrome::is_spinner_row("▀▀▀▀▀▀▀▀"));
}

// --- ChunkProcessor tests ---

#[test]
fn test_chunk_processor_new_has_correct_defaults() {
    let cp = ChunkProcessor::new(Some("/home/user/repo".to_string()), None);
    assert_eq!(cp.session_cwd, Some("/home/user/repo".to_string()));
    assert!(cp.last_status_task.is_none());
    assert!(cp.last_question_text.is_none());
    assert!(cp.last_choice_prompt_sig.is_none());
}

#[test]
fn test_chunk_processor_dedup_status_task() {
    let sid = "test-cp-dedup";
    let (state, silence) = chunk_state_with_geometry(sid, 24, 80, 1000, 4096);

    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();

    // First chunk with status line "* Reading files..."
    let raw = b"* Reading files...";
    let utf8_data = utf8_buf.push(raw);
    let esc_data = esc_buf.push(&utf8_data);
    let result1 = cp.process_chunk(&esc_data, &silence, sid, &state);

    // Count how many PtyParsed events were sent with StatusLine
    let mut rx = state.event_bus.subscribe();
    // Second chunk with same status — should be deduped
    let raw2 = b"\r\n* Reading files...";
    let utf8_data2 = utf8_buf.push(raw2);
    let esc_data2 = esc_buf.push(&utf8_data2);
    let _result2 = cp.process_chunk(&esc_data2, &silence, sid, &state);

    // Collect events from the second call
    let mut status_count = 0;
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
            && parsed.get("type").and_then(|t| t.as_str()) == Some("status-line")
        {
            status_count += 1;
        }
    }
    assert_eq!(
        status_count, 0,
        "duplicate StatusLine with same task_name should be deduped"
    );

    // Verify the result contains data
    assert!(result1, "first chunk should report data");
}

/// The api-error dedup must reopen when the user submits a line. The reset
/// used to live in `parse_clean_lines`, keyed on a `ParsedEvent::UserInput`
/// no output parser ever produces — that event is emitted on the INPUT
/// thread by `record_submitted_line` — so the branch was dead and the first
/// API error of a session silenced every later one for the whole session.
#[test]
fn user_submission_rearms_the_api_error_dedup() {
    use std::sync::atomic::AtomicU64;

    const API_ERROR: &str = "API Error: 500 Internal server error.\r\n";

    /// Drain the bus and count the api-error notifications it carried.
    fn api_errors(rx: &mut crate::app_event_bus::AppEventReceiver) -> usize {
        let mut count = 0;
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("api-error")
            {
                count += 1;
            }
        }
        count
    }

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "api-error-rearm";
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    // The startup grace drops ApiError outright; this test is about dedup.
    silence.lock().startup_settled = true;
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_NULL),
    );
    install_test_grid(&state, sid, 24, 80, 1000);
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    cp.process_chunk("boot\r\n", &silence, sid, &state);
    cp.process_chunk(API_ERROR, &silence, sid, &state);
    assert_eq!(api_errors(&mut rx), 1, "the first API error must notify");

    // Same error text, same turn: still on screen, so it stays deduped.
    cp.process_chunk("retrying\r\n", &silence, sid, &state);
    cp.process_chunk(API_ERROR, &silence, sid, &state);
    assert_eq!(
        api_errors(&mut rx),
        0,
        "a repaint of the same error inside one turn must stay deduped"
    );

    // The user answers. That is the signal that reopens the dedup.
    record_submitted_line(&state, sid, "try again".to_string(), -1);
    api_errors(&mut rx); // drop the submission bookkeeping events

    cp.process_chunk(API_ERROR, &silence, sid, &state);
    assert_eq!(
        api_errors(&mut rx),
        1,
        "the same API error after a user submission is a NEW failure and must notify"
    );
}

/// Catches: the backend auto-retry types `continue` without the submission
/// bookkeeping, so the identical API error of the failed retry stays deduped and
/// retries 2 and 3 of the budget never arm (story 2746-2348).
#[cfg(unix)]
#[test]
fn backend_auto_retry_submission_rearms_the_api_error_dedup() {
    use std::sync::atomic::{AtomicU64, Ordering};

    const API_ERROR: &str = "API Error: 500 Internal server error.\r\n";

    fn api_errors(rx: &mut crate::app_event_bus::AppEventReceiver) -> usize {
        let mut count = 0;
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("api-error")
            {
                count += 1;
            }
        }
        count
    }

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "api-error-backend-retry-rearm";
    crate::test_support::insert_recording_session(&state, sid);
    agent_session(&state, sid, SHELL_IDLE);
    let silence = state
        .session_maps
        .silence_states
        .get(sid)
        .map(|entry| Arc::clone(&*entry))
        .unwrap();
    silence.lock().startup_settled = true;
    install_test_grid(&state, sid, 24, 80, 1000);
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();
    cp.process_chunk("boot\r\n", &silence, sid, &state);
    cp.process_chunk(API_ERROR, &silence, sid, &state);
    assert_eq!(api_errors(&mut rx), 1, "the first API error must notify");

    // The backend owner retries: the agent is idle at the prompt.
    state
        .session_maps
        .shell_states
        .get(sid)
        .unwrap()
        .store(SHELL_IDLE, Ordering::Release);
    let armed = crate::api_retry::arm_after_error(&state, sid, "server", true).expect("armed");
    crate::api_retry::fire(&state, sid, armed.generation, 0);
    crate::pty::wait_for_injection_queue();
    api_errors(&mut rx);

    // The retried turn fails with the same text: a new failure, not a repaint.
    cp.process_chunk(API_ERROR, &silence, sid, &state);
    assert_eq!(
        api_errors(&mut rx),
        1,
        "the API error of a failed auto-retry must notify, or the budget stops at one retry"
    );
}

/// A new turn must re-emit its status line even when the task name is
/// identical to the previous turn's. Codex names every turn "Working", so a
/// session-lifetime dedup swallows the status line of every turn after the
/// first. Nothing then clears the prior turn's `suggested_actions`, which
/// `session_state_with_shell` reads as a completion marker — a busy agent is
/// reported completed/idle for the rest of the session.
#[test]
fn test_chunk_processor_status_dedup_is_scoped_to_turn() {
    let sid = "test-cp-dedup-turn";
    let (state, silence) = chunk_state_with_geometry(sid, 24, 80, 1000, 4096);
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            turn_epoch: 1,
            ..Default::default()
        },
    );

    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();

    let feed = |cp: &mut ChunkProcessor,
                utf8_buf: &mut Utf8ReadBuffer,
                esc_buf: &mut EscapeAwareBuffer,
                raw: &[u8]|
     -> usize {
        let mut rx = state.event_bus.subscribe();
        let utf8_data = utf8_buf.push(raw);
        let esc_data = esc_buf.push(&utf8_data);
        cp.process_chunk(&esc_data, &silence, sid, &state);
        let mut count = 0;
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("status-line")
            {
                count += 1;
            }
        }
        count
    };

    let turn1 = feed(
        &mut cp,
        &mut utf8_buf,
        &mut esc_buf,
        "• Working (1s • esc to interrupt)".as_bytes(),
    );
    assert_eq!(turn1, 1, "first turn must emit its status line");

    // Spinner rotation inside the SAME turn stays deduped.
    let same_turn = feed(
        &mut cp,
        &mut utf8_buf,
        &mut esc_buf,
        "\r\n• Working (2s • esc to interrupt)".as_bytes(),
    );
    assert_eq!(same_turn, 0, "spinner rotation within a turn must dedup");

    // The user submits again: a new turn begins.
    state
        .session_maps
        .session_states
        .get_mut(sid)
        .expect("session state")
        .turn_epoch = 2;

    let turn2 = feed(
        &mut cp,
        &mut utf8_buf,
        &mut esc_buf,
        "\r\n• Working (1s • esc to interrupt)".as_bytes(),
    );
    assert_eq!(
        turn2, 1,
        "a new turn must re-emit the status line even with an identical task name"
    );
}

#[test]
fn test_chunk_processor_dedup_choice_prompt() {
    let sid = "test-cp-choice-dedup";
    let (state, silence) = chunk_state_with_geometry(sid, 24, 80, 1000, 4096);

    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();

    // Paint a Claude Code edit-confirm screen into the terminal.
    let screen_bytes = b"Do you want to make this edit to CLAUDE.md?\r\n\
              \xe2\x9d\xaf 1. Yes\r\n\
              \x20\x20 2. Yes, allow all edits (shift+tab)\r\n\
              \x20\x20 3. No\r\n\
              \r\n\
              Esc to cancel \xc2\xb7 Tab to amend\r\n";
    let utf8_data = utf8_buf.push(screen_bytes);
    let esc_data = esc_buf.push(&utf8_data);
    let _ = cp.process_chunk(&esc_data, &silence, sid, &state);

    // Drain events from the first chunk and count ChoicePrompt emits.
    let mut rx = state.event_bus.subscribe();

    // Second chunk: add an innocuous repaint (cursor home + re-emit same dialog).
    // Same (title, option keys) signature → must be deduped.
    let utf8_data2 = utf8_buf.push(screen_bytes);
    let esc_data2 = esc_buf.push(&utf8_data2);
    let _ = cp.process_chunk(&esc_data2, &silence, sid, &state);

    let mut choice_count = 0;
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
            && parsed.get("type").and_then(|t| t.as_str()) == Some("choice-prompt")
        {
            choice_count += 1;
        }
    }
    assert_eq!(
        choice_count, 0,
        "second chunk with identical ChoicePrompt (same title + option keys) must be deduped",
    );
    assert!(
        cp.last_choice_prompt_sig.is_some(),
        "signature must be stored after first emission"
    );
}

/// Every Ink menu footer is byte-identical, so a session-lifetime question
/// dedup made the awaiting badge a one-shot: the first menu of a session
/// silently swallowed every later one. The marker must retire as soon as the
/// prompt leaves the screen.
#[test]
fn test_chunk_processor_question_dedup_retires_when_prompt_leaves_screen() {
    let sid = "test-cp-question-dedup";
    let (state, silence) = chunk_state_with_geometry(sid, 24, 80, 1000, 4096);

    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();
    let mut feed = |cp: &mut ChunkProcessor, bytes: &[u8]| {
        let utf8_data = utf8_buf.push(bytes);
        let esc_data = esc_buf.push(&utf8_data);
        let _ = cp.process_chunk(&esc_data, &silence, sid, state.as_ref());
    };
    let count_questions = |rx: &mut crate::app_event_bus::AppEventReceiver| {
        let mut n = 0;
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("question")
            {
                n += 1;
            }
        }
        n
    };

    // Ink menu footer — identical bytes for every Claude Code menu.
    const FOOTER: &[u8] =
        "\x1b[2J\x1b[HEnter to select · ↑/↓ to navigate · Esc to cancel\r\n".as_bytes();

    let mut rx = state.event_bus.subscribe();
    feed(&mut cp, FOOTER);
    assert_eq!(count_questions(&mut rx), 1, "first menu must be detected");

    // Repaint while the prompt is still on screen: must stay deduped.
    feed(&mut cp, "\x1b[H".as_bytes());
    feed(&mut cp, FOOTER);
    assert_eq!(
        count_questions(&mut rx),
        0,
        "a repaint of the same on-screen prompt must not re-notify"
    );

    // The user answers: the prompt leaves the screen and the agent works.
    feed(&mut cp, "\x1b[2J\x1b[Hrunning the fix\r\n".as_bytes());
    assert!(
        cp.last_question_text.is_none(),
        "dedup marker must retire once the prompt is off screen"
    );

    // A second menu, byte-identical footer: must be detected again.
    feed(&mut cp, FOOTER);
    assert_eq!(
        count_questions(&mut rx),
        1,
        "a later menu with the same footer must be detected again"
    );
}

/// Same one-shot trap as the question dedup: a dialog the user answers must be
/// detectable again the next time the agent raises it.
#[test]
fn test_chunk_processor_choice_prompt_dedup_retires_when_dialog_leaves_screen() {
    let sid = "test-cp-choice-retire";
    let (state, silence) = chunk_state_with_geometry(sid, 24, 80, 1000, 4096);

    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();
    let mut feed = |cp: &mut ChunkProcessor, bytes: &[u8]| {
        let utf8_data = utf8_buf.push(bytes);
        let esc_data = esc_buf.push(&utf8_data);
        let _ = cp.process_chunk(&esc_data, &silence, sid, state.as_ref());
    };
    let count_choices = |rx: &mut crate::app_event_bus::AppEventReceiver| {
        let mut n = 0;
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("choice-prompt")
            {
                n += 1;
            }
        }
        n
    };

    const DIALOG: &[u8] = "\x1b[2J\x1b[HDo you want to make this edit to CLAUDE.md?\r\n\
              ❯ 1. Yes\r\n\
                2. Yes, allow all edits (shift+tab)\r\n\
                3. No\r\n\
              \r\n\
              Esc to cancel · Tab to amend\r\n"
        .as_bytes();

    let mut rx = state.event_bus.subscribe();
    feed(&mut cp, DIALOG);
    assert_eq!(count_choices(&mut rx), 1, "first dialog must be detected");

    // Answered: the dialog leaves the screen while the agent applies the edit.
    feed(&mut cp, "\x1b[2J\x1b[Happlying the edit\r\n".as_bytes());
    assert!(
        cp.last_choice_prompt_sig.is_none(),
        "signature must retire once the dialog is off screen"
    );

    // The agent raises the identical dialog again.
    feed(&mut cp, DIALOG);
    assert_eq!(
        count_choices(&mut rx),
        1,
        "the same dialog raised again must be detected again"
    );
}

#[test]
fn test_chunk_processor_planfile_resolution() {
    let cp = ChunkProcessor::new(Some("/home/user/repo".to_string()), None);
    // Test that resolve_planfile_path resolves relative paths
    let resolved = cp.resolve_planfile_path("plans/foo.md");
    // Joined and normalised with the host separator, so compare in one spelling.
    assert_eq!(
        resolved.as_deref().map(crate::test_support::slashed),
        Some("/home/user/repo/plans/foo.md".to_string())
    );
}

#[test]
fn test_chunk_processor_planfile_resolution_absolute_passthrough() {
    let cp = ChunkProcessor::new(Some("/home/user/repo".to_string()), None);
    let resolved = cp.resolve_planfile_path("/absolute/path/plan.md");
    assert_eq!(resolved, Some("/absolute/path/plan.md".to_string()));
}

#[test]
fn test_chunk_processor_planfile_resolution_no_cwd() {
    let cp = ChunkProcessor::new(None, None);
    // Relative path with no CWD should return None
    let resolved = cp.resolve_planfile_path("plans/foo.md");
    assert_eq!(resolved, None);
}

#[test]
fn test_chunk_processor_planfile_normalizes_dotdot() {
    let cp = ChunkProcessor::new(Some("/home/user/repo__wt/feat".to_string()), None);
    let resolved = cp.resolve_planfile_path("../../repo/plans/foo.md");
    assert_eq!(
        resolved.as_deref().map(crate::test_support::slashed),
        Some("/home/user/repo/plans/foo.md".to_string())
    );
}

#[test]
fn test_inline_tui_mouse_mode_sets_fullscreen_without_1049() {
    let mut cp = ChunkProcessor::new(None, None);
    cp.apply_inline_tui_mode(false, true, Some("grok"));
    assert!(cp.terminal_mode.is_fullscreen());
    match &cp.terminal_mode {
        crate::ai_agent::tui_detect::TerminalMode::FullscreenTui { app_hint, depth } => {
            assert_eq!(app_hint.as_deref(), Some("grok"));
            assert_eq!(*depth, 1);
        }
        other => panic!("expected FullscreenTui, got {other:?}"),
    }
    cp.apply_inline_tui_mode(false, false, Some("grok"));
    assert!(!cp.terminal_mode.is_fullscreen());
}

#[test]
fn test_inline_tui_does_not_override_alt_screen_mode() {
    let mut cp = ChunkProcessor::new(None, None);
    cp.observe_alt_buffer("\x1b[?1049h");
    cp.apply_inline_tui_mode(true, true, Some("grok"));
    match &cp.terminal_mode {
        crate::ai_agent::tui_detect::TerminalMode::FullscreenTui { depth, .. } => {
            assert_eq!(*depth, 1, "must not nest on top of 1049");
        }
        other => panic!("expected FullscreenTui, got {other:?}"),
    }
}

// Bug caught: the Store build of WSL lives in `C:\Program Files\WSL`; reading
// the first whitespace token sees the program `C:\Program`, so the session
// gets neither the unix terminal environment nor the WSL integration.
#[test]
fn is_wsl_shell_reads_a_program_path_with_spaces() {
    assert!(super::is_wsl_shell(r"C:\Program Files\WSL\wsl.exe"));
    assert!(super::is_wsl_shell(
        r"C:\Program Files\WSL\wsl.exe -d Ubuntu"
    ));
    assert!(super::is_wsl_shell(
        r#""C:\Program Files\WSL\wsl.exe" -d Ubuntu"#
    ));
    // A WSL path passed as an argument does not make the shell WSL.
    assert!(!super::is_wsl_shell(
        r"C:\Program Files\Git\bin\bash.exe C:\tools\wsl.exe"
    ));
}

// --- is_wsl_shell tests ---

#[test]
fn is_wsl_shell_bare() {
    assert!(super::is_wsl_shell("wsl.exe"));
    assert!(super::is_wsl_shell("WSL.EXE"));
    assert!(super::is_wsl_shell("wsl"));
}

#[test]
fn is_wsl_shell_with_args() {
    assert!(super::is_wsl_shell("wsl.exe -d Ubuntu"));
    assert!(super::is_wsl_shell(
        "wsl.exe --distribution Debian -- /bin/zsh"
    ));
}

#[test]
fn is_wsl_shell_full_path() {
    assert!(super::is_wsl_shell("C:\\Windows\\System32\\wsl.exe"));
    assert!(super::is_wsl_shell(
        "C:\\Windows\\System32\\wsl.exe -d Ubuntu"
    ));
}

#[test]
fn is_wsl_shell_non_wsl() {
    assert!(!super::is_wsl_shell("powershell.exe"));
    assert!(!super::is_wsl_shell("/bin/zsh"));
    assert!(!super::is_wsl_shell("cmd.exe"));
    assert!(!super::is_wsl_shell("wslconfig.exe"));
}

// --- PTY spawn retry parity (#493-fce6) ---

/// A binary that cannot exist, so `spawn_command` fails on every attempt
/// without depending on the host's PATH.
fn unspawnable_command() -> CommandBuilder {
    CommandBuilder::new("/nonexistent/tuic-spawn-retry-probe")
}

/// A command that spawns and exits at once, whatever the host is. `/bin/echo`
/// is not a path Windows can start.
fn trivial_command() -> CommandBuilder {
    let (shell, flag) = crate::test_support::host_shell();
    let mut command = CommandBuilder::new(shell);
    command.arg(flag);
    command.arg("echo tuic-spawn-probe");
    command
}

#[test]
fn permanent_allocation_failure_is_not_retried() {
    let mut attempts = 0;
    let result = retry_transient(
        || {
            attempts += 1;
            Err::<(), _>("permission denied")
        },
        |_| false,
        |_| panic!("permanent failure must not sleep"),
    );

    assert_eq!(result, Err((1, "permission denied")));
    assert_eq!(attempts, 1);
}

#[test]
fn permanent_command_spawn_failure_builds_once() {
    let attempts = std::cell::Cell::new(0);
    let Err(error) = spawn_pty_pair_with_retry(probe_size(), || {
        attempts.set(attempts.get() + 1);
        unspawnable_command()
    }) else {
        panic!("a nonexistent binary must not spawn");
    };

    assert_eq!(attempts.get(), 1);
    assert!(error.contains("Failed to spawn shell"), "{error}");
}

// --- build_shell_command arg splitting tests ---

#[test]
fn build_shell_command_splits_args() {
    let cmd = super::build_shell_command("wsl.exe -d Ubuntu");
    let argv = cmd.as_unix_command_line().unwrap();
    // The command line should contain the args as separate tokens
    assert!(argv.contains("-d"), "Expected -d in: {}", argv);
    assert!(argv.contains("Ubuntu"), "Expected Ubuntu in: {}", argv);
}

#[test]
fn build_shell_command_single_exe() {
    // Single executable should still work (no extra empty args)
    let cmd = super::build_shell_command("/bin/zsh");
    let argv = cmd.as_unix_command_line().unwrap();
    assert!(argv.contains("/bin/zsh"), "Expected /bin/zsh in: {}", argv);
}

// Bug caught: the configured shell is split on whitespace again, so
// `C:\Program Files\Git\bin\bash.exe` reaches CreateProcessW as the program
// `C:\Program` (story 3101-6b39). portable-pty quotes argv[0] itself, so the
// argv this builder holds is the whole contract.
#[test]
fn build_shell_command_keeps_a_program_path_with_spaces_as_argv0() {
    let argv_of = |shell: &str| -> Vec<String> {
        super::build_shell_command(shell)
            .get_argv()
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            // The login flag is appended on unix hosts only.
            .filter(|arg| arg != "-l")
            .collect()
    };
    let bash = r"C:\Program Files\Git\bin\bash.exe";
    assert_eq!(argv_of(bash), [bash]);
    assert_eq!(
        argv_of(&format!("{bash} --login -i")),
        [bash, "--login", "-i"]
    );
    assert_eq!(argv_of(&format!("\"{bash}\" --login")), [bash, "--login"]);
    assert_eq!(
        argv_of(r"C:\Windows\System32\cmd.exe /K"),
        [r"C:\Windows\System32\cmd.exe", "/K"]
    );
}

// --- windows_to_wsl_path tests ---

#[test]
fn wsl_path_drive_letter_backslash() {
    assert_eq!(
        super::windows_to_wsl_path("C:\\Users\\foo\\repos"),
        "/mnt/c/Users/foo/repos"
    );
}

#[test]
fn wsl_path_drive_letter_forward_slash() {
    assert_eq!(
        super::windows_to_wsl_path("C:/Users/foo/repos"),
        "/mnt/c/Users/foo/repos"
    );
}

#[test]
fn wsl_path_lowercase_drive() {
    assert_eq!(super::windows_to_wsl_path("d:\\work"), "/mnt/d/work");
}

#[test]
fn wsl_path_already_linux() {
    assert_eq!(
        super::windows_to_wsl_path("/home/user/repos"),
        "/home/user/repos"
    );
}

#[test]
fn wsl_path_unc_unchanged() {
    // UNC paths are not drive-letter paths — returned as-is
    assert_eq!(
        super::windows_to_wsl_path("\\\\server\\share"),
        "\\\\server\\share"
    );
}

#[test]
fn wsl_path_root_drive() {
    assert_eq!(super::windows_to_wsl_path("C:\\"), "/mnt/c/");
}

const SUMMARY_CHILD: &str = "8c261794-91e5-44a4-bf63-ec8afafd2adc";
const SUMMARY_CHILD_B: &str = "9d3728a5-91e5-44a4-bf63-ec8afafd2adc";

#[test]
fn prompt_delivery_failure_reads_the_same_in_both_paths() {
    let payload = serde_json::json!({
        "type": "prompt_delivery_failed",
        "reason": "timeout",
        "session_id": SUMMARY_CHILD,
    });
    let line = describe_lifecycle_payload(SUMMARY_CHILD, &payload);
    assert!(line.starts_with("child agent 8c261794 "), "{line}");
    assert!(
        line.contains("queued"),
        "the notice must not read as a final failure when the prompt is still pending: {line}"
    );
    assert!(!line.contains('\n'), "the line is typed into a composer");
}

#[test]
fn cursor_prefix_completion_preserves_background_epoch_release() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "child-background-cursor-completed";
    // The turn is running when the suggest arrives. Seeding SHELL_IDLE and
    // relying on the output to flip it busy stopped working with ranked
    // evidence (#744-138c): `agent_session` confirms idle at Protocol rank,
    // and Screen-rank output must not reopen a protocol-idle turn.
    agent_session(&state, child_id, SHELL_BUSY);
    state
        .session_maps
        .session_states
        .get_mut(child_id)
        .unwrap()
        .background_work = true;
    state.grid.vt_log_buffers.insert(
        child_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(child_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk("........................| C ]", &silence, child_id, &state);
    processor.process_chunk("\rsuggest: [ A | B", &silence, child_id, &state);
    assert!(!silence.lock().completion_declared_for_epoch(0));
    processor.process_chunk("\r\x1b[", &silence, child_id, &state);
    assert!(!silence.lock().completion_declared_for_epoch(0));
    processor.process_chunk("Ksuggest: [ A | B | C ]", &silence, child_id, &state);

    {
        let guard = silence.lock();
        assert!(guard.completion_declared_for_epoch(0));
        assert_eq!(
            guard.pending_suggest_items.as_deref(),
            Some(&["A".to_string(), "B".to_string(), "C".to_string()][..])
        );
        assert_eq!(guard.pending_suggest_turn_epoch, 0);
    }
    assert!(try_shell_transition(
        &state, child_id, SHELL_BUSY, SHELL_IDLE, false
    ));
    let deferred = state.session_state_with_shell(child_id).unwrap();
    assert_eq!(deferred.agent_state.as_deref(), Some("working"));
    assert!(deferred.background_work);
    assert!(set_background_work_for_epoch(&state, child_id, 0, 1, false));
    let snapshot = state.session_state_with_shell(child_id).unwrap();
    assert_eq!(snapshot.agent_state.as_deref(), Some("completed"));
    assert!(!snapshot.background_work);
}

#[test]
fn physical_cursor_suggest_completes_after_wrapped_background_probe_clears() {
    for wrap_count in 1..=5 {
        let state = crate::state::tests_support::make_test_app_state();
        let child_id = format!("wrapped-background-physical-suggest-{wrap_count}");
        agent_session(&state, &child_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            child_id.clone(),
            Mutex::new(crate::state::VtLogBuffer::new(10, 80, 1000)),
        );
        let silence = state
            .session_maps
            .silence_states
            .get(&child_id)
            .unwrap()
            .clone();
        let mut processor = ChunkProcessor::new(None, None);

        note_submitted_input(&state, &child_id);
        processor.process_chunk(
            &"x".repeat(wrap_count * 80 + 1),
            &silence,
            &child_id,
            &state,
        );
        {
            let mut session = state
                .session_maps
                .session_states
                .get_mut(&child_id)
                .unwrap();
            session.background_probe_turn_epoch = Some(1);
            session.background_probe_after_generation = Some(0);
        }
        assert!(set_background_work_for_epoch(&state, &child_id, 1, 1, true));
        assert!(
            state
                .session_maps
                .session_states
                .get(&child_id)
                .unwrap()
                .background_work
        );

        assert!(try_shell_transition(
            &state, &child_id, SHELL_BUSY, SHELL_IDLE, false,
        ));
        assert!(set_background_work_for_epoch(
            &state, &child_id, 1, 2, false
        ));
        assert_eq!(
            state
                .session_state_with_shell(&child_id)
                .unwrap()
                .agent_state
                .as_deref(),
            Some("idle"),
            "wrap_count={wrap_count}"
        );

        processor.process_chunk(
            "\r\x1b[2Ksuggest: [ background cleared | lifecycle complete | close smoke ]",
            &silence,
            &child_id,
            &state,
        );

        let snapshot = state.session_state_with_shell(&child_id).unwrap();
        assert_eq!(
            snapshot.agent_state.as_deref(),
            Some("completed"),
            "wrap_count={wrap_count}"
        );
        assert!(!snapshot.background_work, "wrap_count={wrap_count}");
        assert!(
            silence.lock().completion_declared_for_epoch(1),
            "wrap_count={wrap_count}"
        );
    }
}

#[test]
fn identical_suggest_reopens_only_after_fresh_work_in_a_new_turn() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "suggest-multiple-turns";
    agent_session(&state, child_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        child_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(child_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);
    let marker = "suggest: [ lifecycle fixed | close smoke | continue parity ]";

    processor.process_chunk("first response\r\n", &silence, child_id, &state);
    processor.process_chunk(marker, &silence, child_id, &state);
    assert_eq!(
        silence.lock().drain_pending_suggest(),
        Some(vec![
            "lifecycle fixed".to_string(),
            "close smoke".to_string(),
            "continue parity".to_string(),
        ])
    );

    note_submitted_input(&state, child_id);
    assert_eq!(
        state
            .session_maps
            .session_states
            .get(child_id)
            .unwrap()
            .turn_epoch,
        1
    );

    // A previous-turn row can repaint as the input scrolls. Submission by
    // itself must not reopen the content deduplication boundary.
    processor.process_chunk(&format!("\r\n{marker}"), &silence, child_id, &state);
    assert_eq!(silence.lock().drain_pending_suggest(), None);
    processor.process_chunk(&format!("\r\n{marker}"), &silence, child_id, &state);
    assert_eq!(silence.lock().drain_pending_suggest(), None);

    // Real output proves the next response started. The identical marker
    // is now a valid completion, but a second repaint in the same turn is
    // still suppressed.
    processor.process_chunk("\r\nsecond response\r\n", &silence, child_id, &state);
    processor.process_chunk(marker, &silence, child_id, &state);
    assert_eq!(
        silence.lock().drain_pending_suggest(),
        Some(vec![
            "lifecycle fixed".to_string(),
            "close smoke".to_string(),
            "continue parity".to_string(),
        ])
    );
    processor.process_chunk(&format!("\r\n{marker}"), &silence, child_id, &state);
    assert_eq!(silence.lock().drain_pending_suggest(), None);
    assert!(silence.lock().completion_declared_for_epoch(1));
}

#[test]
fn cursor_prefix_rejects_stale_suffix_then_emits_real_completion_once() {
    for (index, bullet) in ["●", "⏺", "•", "◦"].into_iter().enumerate() {
        let state = crate::state::tests_support::make_test_app_state();
        let child_id = format!("cursor-stale-suffix-{index}");
        agent_session(&state, &child_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            child_id.clone(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
        let silence = state
            .session_maps
            .silence_states
            .get(&child_id)
            .unwrap()
            .clone();
        let mut processor = ChunkProcessor::new(None, None);

        processor.process_chunk(
            "............................| C ]",
            &silence,
            &child_id,
            &state,
        );
        processor.process_chunk(
            &format!("\r{bullet} suggest: [ A | B"),
            &silence,
            &child_id,
            &state,
        );
        assert_eq!(silence.lock().drain_pending_suggest(), None, "{bullet}");

        processor.process_chunk("\r\x1b[", &silence, &child_id, &state);
        assert_eq!(silence.lock().drain_pending_suggest(), None, "{bullet}");
        processor.process_chunk(
            &format!("K{bullet} suggest: [ A | B | C ]"),
            &silence,
            &child_id,
            &state,
        );
        assert_eq!(
            silence.lock().drain_pending_suggest(),
            Some(vec!["A".to_string(), "B".to_string(), "C".to_string()]),
            "{bullet}"
        );

        processor.process_chunk(
            &format!("\r\x1b[K{bullet} suggest: [ A | B | C ]"),
            &silence,
            &child_id,
            &state,
        );
        assert_eq!(silence.lock().drain_pending_suggest(), None, "{bullet}");
    }
}

#[test]
fn wrapped_suggest_reconstructs_unchanged_anchor_across_chunks() {
    for (index, bullet) in ["●", "⏺", "•", "◦"].into_iter().enumerate() {
        let state = crate::state::tests_support::make_test_app_state();
        let child_id = format!("wrapped-suggest-across-chunks-{index}");
        agent_session(&state, &child_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            child_id.clone(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 14, 1000)),
        );
        let silence = state
            .session_maps
            .silence_states
            .get(&child_id)
            .unwrap()
            .clone();
        let mut processor = ChunkProcessor::new(None, None);

        processor.process_chunk(
            &format!("{bullet} suggest: [ A"),
            &silence,
            &child_id,
            &state,
        );
        assert_eq!(silence.lock().drain_pending_suggest(), None, "{bullet}");
        processor.process_chunk("界 | B | C ]", &silence, &child_id, &state);

        assert_eq!(
            silence.lock().drain_pending_suggest(),
            Some(vec!["A界".to_string(), "B".to_string(), "C".to_string()]),
            "{bullet}"
        );
    }
}

#[test]
fn bounded_cursor_prefix_refusal_suppresses_structured_completion() {
    for (child_id, columns, token) in [
        (
            "cursor-prefix-over-512-bytes",
            700,
            format!("suggest: [ A | B | C ]{}", "x".repeat(520)),
        ),
        (
            "cursor-prefix-over-four-wraps",
            20,
            format!(
                "suggest: [ {} | {} | {} | {} ]",
                "a".repeat(30),
                "b".repeat(30),
                "c".repeat(30),
                "d".repeat(30)
            ),
        ),
    ] {
        let state = crate::state::tests_support::make_test_app_state();
        agent_session(&state, child_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            child_id.to_string(),
            Mutex::new(crate::state::VtLogBuffer::new(24, columns, 1000)),
        );
        let silence = state
            .session_maps
            .silence_states
            .get(child_id)
            .unwrap()
            .clone();
        let mut processor = ChunkProcessor::new(None, None);

        processor.process_chunk(&token, &silence, child_id, &state);

        assert_eq!(silence.lock().drain_pending_suggest(), None, "{child_id}");
    }
}

#[test]
fn wrapped_suggest_requires_complete_non_nested_prefix() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "wrapped-suggest-incomplete";
    agent_session(&state, child_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        child_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 10, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(child_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk("suggest: [", &silence, child_id, &state);
    processor.process_chunk(" A | B", &silence, child_id, &state);
    assert_eq!(silence.lock().drain_pending_suggest(), None);

    processor.process_chunk("\r\x1b[2K\x1b[1A\r\x1b[2K", &silence, child_id, &state);
    processor.process_chunk("suggest: [", &silence, child_id, &state);
    processor.process_chunk(" A | EP[\"node\"] | C ]", &silence, child_id, &state);
    assert_eq!(silence.lock().drain_pending_suggest(), None);
}

#[test]
fn stale_background_clear_cannot_emit_after_new_turn() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "child-background-race";
    let parent_id = "parent-background-race";
    state
        .session_maps
        .session_parent
        .insert(child_id.to_string(), parent_id.to_string());
    state.agent_inbox.entry(parent_id.to_string()).or_default();
    state.session_maps.session_states.insert(
        child_id.to_string(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            background_work: true,
            turn_epoch: 7,
            ..Default::default()
        },
    );
    state.session_maps.shell_states.insert(
        child_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    state.session_maps.silence_states.insert(
        child_id.to_string(),
        Arc::new(Mutex::new(SilenceState::new())),
    );

    note_submitted_input(&state, child_id);
    assert!(!set_background_work_for_epoch(
        &state, child_id, 7, 1, false
    ));
    assert!(
        state
            .session_maps
            .session_states
            .get(child_id)
            .unwrap()
            .background_work
    );
    assert!(state.agent_inbox.get(parent_id).unwrap().is_empty());
}

#[test]
fn background_snapshot_teardown_does_not_recreate_lifecycle_or_notify() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "background-teardown";
    let parent_id = "background-teardown-parent";
    agent_session(&state, child_id, SHELL_IDLE);
    state
        .session_maps
        .session_states
        .get_mut(child_id)
        .unwrap()
        .background_work = true;
    state
        .session_maps
        .session_parent
        .insert(child_id.to_string(), parent_id.to_string());
    state.agent_inbox.entry(parent_id.to_string()).or_default();

    assert!(!set_background_work_for_epoch_with_hook(
        &state,
        child_id,
        0,
        1,
        false,
        || {
            state.session_maps.silence_states.remove(child_id);
            state.session_maps.shell_states.remove(child_id);
            state.session_maps.session_states.remove(child_id);
        },
    ));
    assert!(!state.session_maps.silence_states.contains_key(child_id));
    assert!(state.agent_inbox.get(parent_id).unwrap().is_empty());
}

#[test]
fn failed_or_invalid_cached_snapshot_preserves_background_work() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "background-snapshot-failure";
    state.session_maps.session_states.insert(
        session_id.to_string(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            background_work: true,
            turn_epoch: 3,
            ..Default::default()
        },
    );

    assert!(!refresh_background_work_from_cached_snapshot(
        &state, session_id, 10, "codex", 3, None,
    ));
    let invalid = Arc::new(vec![process(20, 1, "codex", "codex")]);
    assert!(!refresh_background_work_from_cached_snapshot(
        &state,
        session_id,
        10,
        "codex",
        3,
        Some((1, invalid)),
    ));
    assert!(
        state
            .session_maps
            .session_states
            .get(session_id)
            .unwrap()
            .background_work
    );
}

#[test]
fn try_shell_transition_non_agent_session_does_not_push_idle_notification() {
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "non-agent-sess";
    let parent_id = "parent-non-agent-sess";

    state
        .session_maps
        .session_parent
        .insert(child_id.to_string(), parent_id.to_string());
    state.agent_inbox.entry(parent_id.to_string()).or_default();
    // No agent_type set — plain shell session
    state
        .session_maps
        .session_states
        .insert(child_id.to_string(), crate::state::SessionState::default());
    state.session_maps.shell_states.insert(
        child_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );

    try_shell_transition(&state, child_id, SHELL_BUSY, SHELL_IDLE, true);

    let inbox = state.agent_inbox.get(parent_id).unwrap();
    assert!(
        inbox.is_empty(),
        "non-agent sessions must not send idle notifications to parent"
    );
}

#[test]
fn try_shell_transition_exit_path_does_not_push_idle_to_parent() {
    // notify_parent=false (exit path): orchestrator must NOT receive spurious "idle"
    // before the "exited" message from mark_session_exited.
    let state = crate::state::tests_support::make_test_app_state();
    let child_id = "child-exit-path";
    let parent_id = "parent-exit-path";

    state
        .session_maps
        .session_parent
        .insert(child_id.to_string(), parent_id.to_string());
    state.agent_inbox.entry(parent_id.to_string()).or_default();
    let ss = crate::state::SessionState {
        agent_type: Some("claude".into()),
        ..Default::default()
    };
    state
        .session_maps
        .session_states
        .insert(child_id.to_string(), ss);
    state.session_maps.shell_states.insert(
        child_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );

    let transitioned = try_shell_transition(&state, child_id, SHELL_BUSY, SHELL_IDLE, false);
    assert!(transitioned, "transition must succeed");

    let inbox = state.agent_inbox.get(parent_id).unwrap();
    assert!(
        inbox.is_empty(),
        "exit path must not push idle notification — mark_session_exited sends exited"
    );
}

#[test]
fn timer_idle_evidence_from_prior_turn_cannot_mutate_new_submission() {
    use std::sync::atomic::Ordering;

    for (session_id, activity) in [
        ("ready-idle-epoch", AgentScreenActivity::Ready),
        ("interrupted-idle-epoch", AgentScreenActivity::Interrupted),
        ("unknown-idle-epoch", AgentScreenActivity::Unknown),
    ] {
        let state = crate::state::tests_support::make_test_app_state();
        agent_session(&state, session_id, SHELL_BUSY);
        let evidence_turn_epoch = Some(0);
        note_submitted_input(&state, session_id);

        let transition = try_timer_idle_transition(
            &state,
            &state
                .session_maps
                .silence_states
                .get(session_id)
                .unwrap()
                .clone(),
            session_id,
            activity,
            Some("claude"),
            evidence_turn_epoch,
        );

        assert!(!transition.transitioned);
        assert_new_turn_silence_evidence(
            &state
                .session_maps
                .silence_states
                .get(session_id)
                .unwrap()
                .lock(),
        );
        assert_eq!(
            state
                .session_maps
                .shell_states
                .get(session_id)
                .unwrap()
                .load(Ordering::Acquire),
            SHELL_BUSY
        );
    }
}

#[test]
fn should_inject_now_only_for_idle_agent() {
    let state = start_recorded_busy_turn("busy-agent");
    agent_session(&state, "idle-agent", SHELL_IDLE);
    assert!(
        should_inject_now(&state, "idle-agent"),
        "idle agent → inject"
    );
    assert!(
        !should_inject_now(&state, "busy-agent"),
        "busy agent → queue"
    );
    assert!(
        !should_inject_now(&state, "unknown"),
        "unknown session → never inject"
    );
}

#[test]
fn should_inject_now_false_for_shell_and_confident_question() {
    use std::sync::atomic::AtomicU8;
    let state = crate::state::tests_support::make_test_app_state();
    // Plain shell (no agent_type) — must never be injected into.
    state
        .session_maps
        .shell_states
        .insert("shell".to_string(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .session_states
        .insert("shell".to_string(), crate::state::SessionState::default());
    assert!(!should_inject_now(&state, "shell"), "shell → never inject");

    // Agent idle but blocked on a CONFIDENT user-facing question (Ink menu,
    // cliclack prompt, "Action Required" title) — never answer it.
    state
        .session_maps
        .shell_states
        .insert("q".to_string(), AtomicU8::new(SHELL_IDLE));
    state.session_maps.session_states.insert(
        "q".to_string(),
        crate::state::SessionState {
            spawn_root_role: crate::state::SpawnRootRole::DirectProgram,
            agent_type: Some("claude".into()),
            awaiting_input: true,
            question_confident: true,
            ..Default::default()
        },
    );
    let mut ready_silence = SilenceState::new();
    ready_silence.confirm_idle();
    state
        .session_maps
        .silence_states
        .insert("ready".to_string(), Arc::new(Mutex::new(ready_silence)));
    assert!(
        !should_inject_now(&state, "q"),
        "confident question agent → do not answer its prompt"
    );

    // Agent idle at a mere ready prompt: the low-confidence silence heuristic
    // sets awaiting_input WITHOUT question_confident (codex parks here
    // permanently — story 091). Injection must proceed or delivery starves.
    state
        .session_maps
        .shell_states
        .insert("ready".to_string(), AtomicU8::new(SHELL_IDLE));
    state.session_maps.session_states.insert(
        "ready".to_string(),
        crate::state::SessionState {
            spawn_root_role: crate::state::SpawnRootRole::DirectProgram,
            agent_type: Some("codex".into()),
            awaiting_input: true,
            question_confident: false,
            ..Default::default()
        },
    );
    assert!(
        should_inject_now(&state, "ready"),
        "awaiting_input-only (ready prompt) agent → inject, do not starve"
    );
}

/// A quiet PTY is not a ready composer while Codex still paints Working.
/// The readiness retry must leave that queued user command untouched.
#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn queued_codex_command_waits_when_idle_shell_still_shows_working() {
    tokio::time::pause();
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "codex-working-on-idle-shell";
    agent_session(&state, sid, SHELL_BUSY);
    set_test_agent(&state, sid, "codex");
    let bytes = insert_recording_session(&state, sid);
    assert_eq!(
        enqueue_user_command(&state, sid, "wait for completion", None)
            .unwrap()
            .queued,
        1
    );
    assert!(try_shell_transition(
        &state, sid, SHELL_BUSY, SHELL_IDLE, true
    ));
    let silence = test_session_silence(&state, sid);
    {
        let mut silence = silence.lock();
        silence.force_idle_unconfirmed();
        silence.cached_screen_activity = AgentScreenActivity::Working;
    }

    let running = Arc::new(AtomicBool::new(true));
    spawn_silence_timer(silence, running.clone(), sid.into(), state.clone());
    tokio::task::yield_now().await;
    tokio::time::advance(SILENCE_CHECK_INTERVAL + std::time::Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    running.store(false, Ordering::Release);

    assert!(
        bytes.lock().unwrap().is_empty(),
        "Working must not receive queued input"
    );
    assert_eq!(queued_command_count(&state, sid), 1);
}

#[cfg(unix)]
#[test]
fn enqueue_refuses_shells_and_dead_sessions() {
    use std::sync::atomic::AtomicU8;
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .shell_states
        .insert("shell".to_string(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .session_states
        .insert("shell".to_string(), crate::state::SessionState::default());
    insert_recording_session(&state, "shell");
    assert_eq!(
        enqueue_user_command(&state, "shell", "ls", None).unwrap_err(),
        "Session is not running an agent"
    );

    agent_session(&state, "gone", SHELL_IDLE);
    assert_eq!(
        enqueue_user_command(&state, "gone", "hi", None).unwrap_err(),
        "Session not found",
        "a tombstoned agent still has session_states — the PTY is what decides"
    );

    agent_session(&state, "blank", SHELL_IDLE);
    insert_recording_session(&state, "blank");
    assert_eq!(
        enqueue_user_command(&state, "blank", "   \n ", None).unwrap_err(),
        "Command text is empty"
    );
    assert_eq!(queued_command_count(&state, "blank"), 0);
}

/// A completed PTY write is not evidence that the child accepted Enter. A
/// silent raw-mode composer can retain the entire prompt after that write.
#[cfg(unix)]
#[test]
fn queued_wake_without_agent_response_reports_uncertain_delivery() {
    for agent_type in [
        "codex", "claude", "agy", "opencode", "goose", "grok", "pi", "unknown",
    ] {
        let state = crate::state::tests_support::make_test_app_state();
        let sid = format!("silent-{agent_type}");
        agent_session(&state, &sid, SHELL_IDLE);
        state
            .session_maps
            .session_states
            .get_mut(&sid)
            .unwrap()
            .agent_type = Some(agent_type.into());
        let bytes = insert_recording_session(&state, &sid);
        let mut alerts = state.event_bus.subscribe();

        enqueue_user_command(&state, &sid, "wake the agent", None).unwrap();

        assert!(
            state
                .session_maps
                .silence_states
                .get(&sid)
                .unwrap()
                .lock()
                .injection_delivery_uncertain,
            "{agent_type} must not count a silent Enter as a confirmed submission"
        );
        assert!(bytes.lock().unwrap().ends_with(b"\r"));
        let alert = std::iter::from_fn(|| alerts.try_recv().ok())
            .find(|event| matches!(event, crate::state::AppEvent::McpToast { .. }))
            .expect("report uncertain delivery to clients");
        match alert {
            crate::state::AppEvent::McpToast {
                title,
                message,
                level,
                origin_session_id,
                ..
            } => {
                assert_eq!(title, "Agent input was not confirmed");
                assert!(
                    message
                        .as_deref()
                        .is_some_and(|text| text.contains("Do not retype"))
                );
                assert_eq!(level, "error");
                assert_eq!(origin_session_id.as_deref(), Some(sid.as_str()));
            }
            other => panic!("expected delivery failure notification, got {other:?}"),
        }
    }
}

/// These three agents have neither a verified screen adapter nor hook support.
/// Preserve their previous PTY-write result until a live capture can supply a
/// trustworthy acknowledgement signal.
#[cfg(unix)]
#[test]
fn unverified_agents_keep_legacy_queued_write_result() {
    for agent_type in ["amp", "cursor", "droid"] {
        let state = crate::state::tests_support::make_test_app_state();
        let sid = format!("legacy-{agent_type}");
        agent_session(&state, &sid, SHELL_IDLE);
        state
            .session_maps
            .session_states
            .get_mut(&sid)
            .unwrap()
            .agent_type = Some(agent_type.into());
        let bytes = insert_recording_session(&state, &sid);
        let mut alerts = state.event_bus.subscribe();
        enqueue_user_command(&state, &sid, "wake the agent", None).unwrap();
        assert!(bytes.lock().unwrap().ends_with(b"\r"));
        assert!(
            !state
                .session_maps
                .silence_states
                .get(&sid)
                .unwrap()
                .lock()
                .injection_delivery_uncertain
        );
        assert!(
            !std::iter::from_fn(|| alerts.try_recv().ok())
                .any(|event| matches!(event, crate::state::AppEvent::McpToast { .. }))
        );
    }
}

/// A human can resolve an uncertain composer by pressing Enter once. A later
/// confirmed ready prompt must let the next queued command through without
/// replaying the earlier text.
#[cfg(unix)]
#[test]
fn manual_submit_after_uncertain_delivery_reopens_next_queue_slot() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "uncertain-then-manual-enter";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let bytes = insert_recording_session(&state, sid);

    enqueue_user_command(&state, sid, "first wake", None).unwrap();
    assert!(
        state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .injection_delivery_uncertain
    );
    enqueue_user_command(&state, sid, "second wake", None).unwrap();
    assert_eq!(queued_command_count(&state, sid), 1);
    assert!(!String::from_utf8_lossy(&bytes.lock().unwrap()).contains("second wake"));

    // The user submits the retained composer, then the next ready prompt is
    // independently confirmed. Neither step asks TUIC to resend the first wake.
    note_submitted_input(&state, sid);
    assert!(
        !state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .injection_delivery_uncertain,
        "a human Enter resolves the uncertain composer before another queued write"
    );
    state
        .session_maps
        .silence_states
        .get(sid)
        .unwrap()
        .lock()
        .confirm_idle();
    state
        .session_maps
        .shell_states
        .get(sid)
        .unwrap()
        .store(SHELL_IDLE, std::sync::atomic::Ordering::Release);

    flush_pending_injections_blocking(&state, sid);
    let written = String::from_utf8_lossy(&bytes.lock().unwrap()).into_owned();
    assert_eq!(written.matches("first wake").count(), 1);
    assert_eq!(
        written.matches("second wake").count(),
        1,
        "next queued command must not stay parked"
    );
}

/// The OSC idle marker is parsed on the PTY reader. It must finish publishing
/// that chunk before a queued write waits for the child's next output chunk.
#[cfg(unix)]
#[test]
fn queued_idle_on_reader_defers_delivery_until_chunk_is_published() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "reader-queued-idle";
    agent_session(&state, sid, SHELL_BUSY);
    set_test_agent(&state, sid, "codex");
    install_test_grid(&state, sid, 24, 80, 1000);
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    let bytes = insert_recording_session(&state, sid);
    state
        .pending_injections
        .entry(sid.into())
        .or_default()
        .push_back(crate::state::PendingInjection::notice("wake the agent"));
    let silence = test_session_silence(&state, sid);
    let mut reader = ChunkProcessor::new(None, None);

    reader.process_chunk("\x1b]7770;state=idle\x07", &silence, sid, &state);

    assert!(
        bytes.lock().unwrap().is_empty(),
        "queued write must wait for reader publication"
    );
    assert_eq!(queued_command_count(&state, sid), 1);
}

/// rb-tool stayed in a stale Working/Busy state with a queued wake in its
/// composer. Its PTY emitted only cursor updates until a manual CR arrived;
/// that CR finally produced the BG DONE turn. Replaying those real cursor
/// chunks must not turn a pre-existing Working screen into a new receipt.
#[cfg(unix)]
#[test]
fn captured_codex_stale_working_screen_does_not_confirm_queued_enter() {
    struct RecordingChannel(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for RecordingChannel {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(
        "codex-queued-wake-stuck-20260929.tcap",
    ))
    .expect("authentic rb-tool capture");
    let first_input = capture
        .records
        .iter()
        .position(|record| record.direction == crate::pty_capture::CaptureDirection::Input)
        .expect("manual Enter in capture");
    assert_eq!(first_input, 4);
    assert_eq!(capture.records[first_input].data, b"\r");
    assert!(
        capture.records[first_input].elapsed_us - capture.records[0].elapsed_us
            > 30 * 60 * 1_000_000,
        "the composer persisted through a long quiet interval"
    );
    assert!(capture.records[first_input + 1..].iter().any(|record| {
        record.direction == crate::pty_capture::CaptureDirection::Output
            && record
                .data
                .windows(b"BG DONE".len())
                .any(|window| window == b"BG DONE")
    }));

    let state = crate::state::tests_support::make_test_app_state();
    let sid = "captured-codex-stale-working";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(48, 110, 1000);
    vt.process(b"\x1b[2J\x1b[45;1H\xe2\x80\xa2 Working (1s \xe2\x80\xa2 esc to interrupt)\x1b[46;1H\xe2\x80\xba Ask Codex to do anything");
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    assert_eq!(agent_submission_ack_kind(&state, sid), "working_screen");
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(
        &state,
        sid,
        Box::new(RecordingChannel(writes)),
        TtyMode::Raw,
    );

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, "wake the agent", None).unwrap());
        for expected in [b"wake the agent".as_slice(), b"\r"] {
            assert_eq!(
                received
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap(),
                expected
            );
        }
        for record in &capture.records[..first_input] {
            state
                .grid
                .vt_log_buffers
                .get(sid)
                .unwrap()
                .lock()
                .process(&record.data);
            state
                .session_maps
                .output_buffers
                .get(sid)
                .unwrap()
                .lock()
                .write(&record.data);
        }
    });

    assert!(
        state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .injection_delivery_uncertain,
        "cursor movement beneath a stale Working screen must not acknowledge Enter"
    );
}

/// A Codex stop hook can delay the child's Working repaint well past Enter.
/// The sender must not see an error when that turn was actually accepted.
#[cfg(unix)]
#[test]
fn queued_codex_stop_hook_accepts_working_screen_three_seconds_after_enter() {
    struct ChannelWriter(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChannelWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let state = crate::state::tests_support::make_test_app_state();
    let sid = "codex-stop-hook-delayed-working";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(24, 80, 1000);
    vt.process(b"\x1b[22;1H\xe2\x80\xba Ask Codex to do anything");
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    assert_eq!(agent_submission_ack_kind(&state, sid), "ready_screen");
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(&state, sid, Box::new(ChannelWriter(writes)), TtyMode::Raw);
    let mut alerts = state.event_bus.subscribe();
    let silence = test_session_silence(&state, sid);

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, "wake the agent", None).unwrap());
        for expected in [b"wake the agent".as_slice(), b"\r"] {
            assert_eq!(
                received
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap(),
                expected
            );
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut reader = ChunkProcessor::new(None, None);
        reader.process_chunk(
            "\x1b[21;1H• Working (1s • esc to interrupt)",
            &silence,
            sid,
            &state,
        );
    });

    assert!(
        !state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .injection_delivery_uncertain,
        "a Codex Working screen three seconds after Enter confirms the queued turn"
    );
    assert!(
        std::iter::from_fn(|| alerts.try_recv().ok())
            .all(|event| !matches!(event, crate::state::AppEvent::McpToast { .. })),
        "the accepted turn must not show a false failure toast"
    );
}

/// Drive one queued Codex delivery whose first Enter draws `screen_after_enter`
/// (text and Enter are consumed first) and report every write the PTY
/// saw plus whether the delivery ended uncertain. `after_retry` runs once a
/// second Enter arrives, to draw the agent's reaction.
#[cfg(unix)]
fn run_codex_queued_delivery(
    sid: &str,
    screen_after_enter: &str,
    after_retry: Option<&str>,
) -> (Vec<Vec<u8>>, bool) {
    struct ChannelWriter(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChannelWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let state = crate::state::tests_support::make_test_app_state();
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(24, 80, 1000);
    vt.process(b"\x1b[22;1H\xe2\x80\xba Ask Codex to do anything");
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(&state, sid, Box::new(ChannelWriter(writes)), TtyMode::Raw);
    let silence = test_session_silence(&state, sid);
    let mut seen = Vec::new();

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, "wake the agent", None).unwrap());
        for expected in [b"wake the agent".as_slice(), b"\r"] {
            let write = received
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            assert_eq!(write, expected);
            seen.push(write);
        }
        let mut reader = ChunkProcessor::new(None, None);
        reader.process_chunk(screen_after_enter, &silence, sid, &state);
        if let Some(reaction) = after_retry
            && let Ok(retry) = received.recv_timeout(std::time::Duration::from_secs(10))
        {
            seen.push(retry);
            reader.process_chunk(reaction, &silence, sid, &state);
        }
    });

    let uncertain = silence.lock().injection_delivery_uncertain;
    seen.extend(std::iter::from_fn(|| received.try_recv().ok()));
    (seen, uncertain)
}

/// Codex can swallow the Enter (paste-burst window) and keep the text in its
/// composer. The retained composer gets exactly one more Enter, which submits.
#[cfg(unix)]
#[test]
fn ignored_codex_enter_with_text_still_in_composer_retries_once_and_submits() {
    let (writes, uncertain) = run_codex_queued_delivery(
        "codex-ignored-enter-retained",
        "\x1b[22;1H\x1b[2K\u{203a} wake the agent",
        Some(
            "\x1b[21;1H\u{2022} Working (1s \u{2022} esc to interrupt)\x1b[22;1H\x1b[2K\u{203a} Ask Codex to do anything",
        ),
    );
    assert_eq!(
        writes
            .iter()
            .filter(|write| write.as_slice() == b"\r")
            .count(),
        2,
        "one Enter for the delivery, exactly one retry"
    );
    assert!(!uncertain, "the retry's Working screen confirms the turn");
}

/// Real Codex 0.159 PTY capture (2026-09-30): a 1967-character brief typed into
/// a fresh composer collapses to `[Pasted Content 1967 chars]`. The first Enter
/// (200 ms after the plain text, as the old Codex gap did) is swallowed and the
/// placeholder stays in the composer; a bare Enter 5 s later submits and Codex
/// prints `Working` 0.18 s after it. The composer never shows the text, so the
/// retry must recognise the placeholder as the queued text.
#[cfg(unix)]
#[test]
fn swallowed_enter_on_a_long_codex_brief_is_retried_from_the_paste_placeholder() {
    struct ChannelWriter(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChannelWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    use crate::pty_capture::CaptureDirection::{Input, Output};

    let bytes = agent_prompt_fixture("codex-0.159-long-brief-swallowed-enter.tcap");
    let capture = crate::pty_capture::decode_capture(&bytes).expect("valid capture");
    let (rows, cols) = capture.geometry.expect("capture geometry");
    let records = capture.records;
    let inputs: Vec<usize> = (0..records.len())
        .filter(|&i| records[i].direction == Input)
        .collect();
    // The recorded inputs: Ctrl-U (the injector of that era cleared the line
    // first; injection no longer sends it), brief, first Enter, second Enter.
    assert_eq!(inputs.len(), 4);
    let brief = String::from_utf8(records[inputs[1]].data.clone()).unwrap();
    // The capture predates the bracketed long-Codex payload: the brief was typed
    // as plain characters and its Enter was swallowed. Replaying it still proves
    // the retry from the placeholder; the write is now the framed paste.
    let framed_brief = format!("\x1b[200~{brief}\x1b[201~");
    let second_enter = inputs[3];

    let state = crate::state::tests_support::make_test_app_state();
    let sid = "codex-long-brief-swallowed-enter";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(rows, cols, 2000);
    for record in records[..inputs[1]]
        .iter()
        .filter(|r| r.direction == Output)
    {
        vt.process(&record.data);
    }
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1 << 20)));
    assert_eq!(agent_submission_ack_kind(&state, sid), "ready_screen");
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(&state, sid, Box::new(ChannelWriter(writes)), TtyMode::Raw);
    let mut alerts = state.event_bus.subscribe();
    let silence = test_session_silence(&state, sid);
    let replay = |reader: &mut ChunkProcessor, range: std::ops::Range<usize>| {
        for record in records[range].iter().filter(|r| r.direction == Output) {
            reader.process_chunk(
                &String::from_utf8_lossy(&record.data),
                &silence,
                sid,
                &state,
            );
        }
    };
    let mut seen = Vec::new();

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, &brief, None).unwrap());
        for expected in [framed_brief.as_bytes(), b"\r"] {
            let write = received
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            assert_eq!(write, expected);
            seen.push(write);
        }
        let mut reader = ChunkProcessor::new(None, None);
        replay(&mut reader, inputs[1]..second_enter);
        // The terminal also answers the agent's queries through the PTY writer
        // during the replay; only the retry Enter ends the wait.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
            let Ok(write) = received.recv_timeout(left) else {
                break;
            };
            let is_retry = write == b"\r";
            seen.push(write);
            if is_retry {
                replay(&mut reader, second_enter..records.len());
                break;
            }
        }
    });

    assert_eq!(
        seen.iter().filter(|w| w.as_slice() == b"\r").count(),
        2,
        "the placeholder in the composer gets exactly one retry Enter"
    );
    assert!(
        !silence.lock().injection_delivery_uncertain,
        "the retry's Working screen confirms the turn"
    );
    assert!(
        std::iter::from_fn(|| alerts.try_recv().ok()).all(|event| !matches!(
            event,
            crate::state::AppEvent::McpToast { ref title, .. }
                if title == "Agent input was not confirmed"
        )),
        "no false failure toast"
    );
}

/// A retained composer that ignores the retry too stays uncertain; there is no
/// second retry.
#[cfg(unix)]
#[test]
fn codex_enter_retry_is_never_repeated() {
    let (writes, uncertain) = run_codex_queued_delivery(
        "codex-ignored-enter-twice",
        "\x1b[22;1H\x1b[2K\u{203a} wake the agent",
        Some("\x1b[22;1H\x1b[2K\u{203a} wake the agent"),
    );
    assert_eq!(
        writes
            .iter()
            .filter(|write| write.as_slice() == b"\r")
            .count(),
        2
    );
    assert!(uncertain);
}

/// An empty composer after the first Enter means nothing is left to submit.
#[cfg(unix)]
#[test]
fn codex_enter_is_not_retried_when_composer_is_empty() {
    let (writes, uncertain) = run_codex_queued_delivery(
        "codex-empty-composer",
        "\x1b[22;1H\x1b[2K\u{203a} Ask Codex to do anything",
        None,
    );
    assert_eq!(
        writes
            .iter()
            .filter(|write| write.as_slice() == b"\r")
            .count(),
        1,
        "an empty composer must not receive a second Enter"
    );
    assert!(uncertain, "no acknowledgement still reports uncertainty");
}

#[cfg(unix)]
#[test]
fn queued_agent_without_child_response_remains_uncertain() {
    for agent_type in ["codex", "claude"] {
        let state = crate::state::tests_support::make_test_app_state();
        let sid = format!("{agent_type}-silent-after-enter");
        agent_session(&state, &sid, SHELL_IDLE);
        state
            .session_maps
            .session_states
            .get_mut(&sid)
            .unwrap()
            .agent_type = Some(agent_type.into());
        state
            .grid
            .vt_log_buffers
            .insert(sid.clone(), Mutex::new(VtLogBuffer::new(24, 80, 1000)));
        state
            .session_maps
            .output_buffers
            .insert(sid.clone(), Mutex::new(OutputRingBuffer::new(1024)));
        let bytes = insert_recording_session(&state, &sid);
        let mut alerts = state.event_bus.subscribe();

        enqueue_user_command(&state, &sid, "wake the agent", None).unwrap();

        assert!(bytes.lock().unwrap().ends_with(b"\r"));
        assert!(
            state
                .session_maps
                .silence_states
                .get(&sid)
                .unwrap()
                .lock()
                .injection_delivery_uncertain,
            "a silent {agent_type} child cannot confirm its own queued turn"
        );
        assert!(
            std::iter::from_fn(|| alerts.try_recv().ok()).any(|event| matches!(
                event,
                crate::state::AppEvent::McpToast { level, .. } if level == "error"
            ))
        );
    }
}

#[cfg(unix)]
#[test]
fn queued_claude_hook_busy_four_seconds_after_enter_confirms_submission() {
    struct ChannelWriter(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChannelWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let state = crate::state::tests_support::make_test_app_state();
    let sid = "claude-hook-confirmed-queue";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "claude");
    install_test_grid(&state, sid, 24, 80, 1000);
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(&state, sid, Box::new(ChannelWriter(writes)), TtyMode::Raw);
    let mut alerts = state.event_bus.subscribe();
    let silence = test_session_silence(&state, sid);
    let capture = String::from_utf8(agent_prompt_fixture(
        "claude-hooked-missing-question-20260921.raw",
    ))
    .expect("recorded Claude hook stream is UTF-8");
    let busy = capture.find("state=busy").expect("captured busy hook");
    let start = capture[..busy].rfind('\x1b').expect("hook escape start");
    let end = busy + capture[busy..].find("\x1b\\").expect("hook terminator") + 2;
    let busy_hook = &capture[start..end];

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, "wake the agent", None).unwrap());
        for expected in [b"wake the agent".as_slice(), b"\r"] {
            assert_eq!(
                received
                    .recv_timeout(std::time::Duration::from_secs(15))
                    .unwrap(),
                expected
            );
        }
        // The affected live session took 3.8 seconds to move a queued notice
        // from Enter into its transcript. Replay the real busy hook after that.
        std::thread::sleep(std::time::Duration::from_secs(4));
        let mut reader = ChunkProcessor::new(None, None);
        reader.process_chunk(busy_hook, &silence, sid, &state);
    });

    assert!(
        !state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .injection_delivery_uncertain
    );
    assert!(
        std::iter::from_fn(|| alerts.try_recv().ok())
            .all(|event| !matches!(event, crate::state::AppEvent::McpToast { .. })),
        "Claude's busy hook must confirm queued Enter without a false toast"
    );
}

/// A Codex idle marker can precede its ready repaint. The old Working row is
/// still visible when Enter is written, then a fresh Ready and Working pair
/// arrive from the child. This is a real new turn despite that old row.
#[cfg(unix)]
#[test]
fn queued_codex_accepts_ready_then_working_after_enter() {
    struct ChannelWriter(std::sync::mpsc::Sender<Vec<u8>>);
    impl std::io::Write for ChannelWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).expect("record PTY write");
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let state = crate::state::tests_support::make_test_app_state();
    let sid = "late-ready-redraw";
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(24, 80, 1000);
    vt.process(b"\x1b[2J\x1b[21;1H\xe2\x80\xa2 Working (1s \xe2\x80\xa2 esc to interrupt)\x1b[22;1H\xe2\x80\xba Ask Codex to do anything");
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(1024)));
    assert_eq!(agent_submission_ack_kind(&state, sid), "working_screen");
    let (writes, received) = std::sync::mpsc::channel();
    insert_session_with_writer(&state, sid, Box::new(ChannelWriter(writes)), TtyMode::Raw);
    let mut alerts = state.event_bus.subscribe();
    let silence = test_session_silence(&state, sid);

    std::thread::scope(|scope| {
        scope.spawn(|| enqueue_user_command(&state, sid, "wake the agent", None).unwrap());
        for expected in [b"wake the agent".as_slice(), b"\r"] {
            assert_eq!(
                received
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap(),
                expected
            );
        }
        let mut reader = ChunkProcessor::new(None, None);
        reader.process_chunk(
            "\x1b[2J\x1b[22;1H› Ask Codex to do anything",
            &silence,
            sid,
            &state,
        );
        reader.process_chunk(
            "\x1b[21;1H• Working (1s • esc to interrupt)",
            &silence,
            sid,
            &state,
        );
    });

    assert!(
        std::iter::from_fn(|| alerts.try_recv().ok())
            .all(|event| !matches!(event, crate::state::AppEvent::McpToast { .. })),
        "a new Ready-to-Working transition after Enter must confirm delivery"
    );
}

#[cfg(all(unix, feature = "dictation"))]
fn set_question_confident(state: &AppState, session_id: &str, confident: bool) {
    state
        .session_maps
        .session_states
        .get_mut(session_id)
        .expect("agent session")
        .question_confident = confident;
}

#[cfg(all(unix, feature = "dictation"))]
fn shell_state_of(state: &AppState, session_id: &str) -> u8 {
    state
        .session_maps
        .shell_states
        .get(session_id)
        .expect("shell atom")
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Refused outright, as before: not an agent, gone, or empty.
#[cfg(all(unix, feature = "dictation"))]
#[test]
fn a_voice_turn_is_refused_for_shells_dead_sessions_and_empty_text() {
    use std::sync::atomic::AtomicU8;
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .shell_states
        .insert("shell".to_string(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .session_states
        .insert("shell".to_string(), crate::state::SessionState::default());
    insert_recording_session(&state, "shell");
    assert!(write_voice_turn(&state, "shell", "ls").is_err());
    agent_session(&state, "gone", SHELL_BUSY);
    assert!(write_voice_turn(&state, "gone", "hi").is_err());
    agent_session(&state, "blank", SHELL_BUSY);
    insert_recording_session(&state, "blank");
    assert!(write_voice_turn(&state, "blank", "  ").is_err());
}

#[test]
fn deliver_noop_for_non_agent() {
    let state = crate::state::tests_support::make_test_app_state();
    // No session_states entry → not an agent.
    deliver_notice_to_pty(&state, "ghost", "hi");
    assert!(
        !state.pending_injections.contains_key("ghost"),
        "non-agent must never queue"
    );
}

#[test]
fn failed_not_started_injection_rolls_back_claim_and_requeues() {
    // The test state has no live PTY session, so composer lookup fails before
    // any byte can be written. The delivery claim must be rolled back and the
    // message kept pending instead of leaving a false BUSY state.
    let state = crate::state::tests_support::make_test_app_state();
    agent_session(&state, "idle", SHELL_IDLE);
    deliver_notice_to_pty(&state, "idle", "now");
    assert!(
        state
            .session_maps
            .shell_states
            .get("idle")
            .is_some_and(|state| state.load(Ordering::Acquire) == SHELL_IDLE),
        "a claim that never reached PTY I/O must restore IDLE"
    );
    assert_eq!(
        state
            .pending_injections
            .get("idle")
            .and_then(|queue| queue.front().map(|entry| entry.text().to_string())),
        Some("now".to_string()),
        "a not-started delivery must remain retryable"
    );
}

#[test]
fn partial_write_is_uncertain_not_not_started() {
    struct PartialThenError {
        wrote_once: bool,
    }
    impl std::io::Write for PartialThenError {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.wrote_once {
                Err(std::io::Error::other("injected failure"))
            } else {
                self.wrote_once = true;
                Ok(bytes.len().min(2))
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut writer = PartialThenError { wrote_once: false };
    let failure = write_all_with_progress(&mut writer, b"payload", 0).unwrap_err();
    assert_eq!(failure.0, 2, "partial progress must be retained");
    assert!(failure.1.contains("injected failure"));
}

/// Simulates a stalled/backed-up PTY write (e.g. a SIGSTOP'd standby
/// child) — blocks on the first `write()` until the test sends on
/// `release_rx`, then records the bytes like `RecordingWriter`.
#[cfg(unix)]
struct BlockingWriter {
    bytes: Arc<std::sync::Mutex<Vec<u8>>>,
    release_rx: std::sync::mpsc::Receiver<()>,
}

#[cfg(unix)]
impl std::io::Write for BlockingWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = self.release_rx.recv();
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `leaf` (and other pagers) query cursor position with a DSR/CPR request
/// (`ESC[6n`) on their first paint and give up waiting for the reply after
/// a short internal deadline, printing it as raw text if it's late.
/// `process_chunk` must flush that reply to the child's stdin itself,
/// not merely produce it internally — regression coverage for the
/// early-flush ordering fixed alongside this test.
#[cfg(unix)]
#[test]
fn dsr_cursor_position_query_is_flushed_by_process_chunk() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "dsr-cpr-query";
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        sid,
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Raw,
    );

    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_NULL),
    );
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(24, 80, 1000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));

    let mut cp = ChunkProcessor::new(None, None);
    // Cursor starts at (0,0) on a fresh grid, so the reply is 1-indexed row 1, col 1.
    let _ = cp.process_chunk("\x1b[6n", &silence, sid, &state);

    assert_eq!(
        *bytes.lock().unwrap(),
        b"\x1b[1;1R",
        "the CPR reply must reach the session's real PTY writer"
    );
}

/// Shared setup for the DSR/CPR edge-case tests below: a real PTY session
/// backed by a `RecordingWriter`, plus the per-session state `process_chunk`
/// requires.
/// What [`setup_dsr_test_session`] hands back: the app state, the bytes the
/// session's `RecordingWriter` captured, and the session's silence state.
#[cfg(unix)]
type DsrTestSession = (
    crate::state::AppState,
    Arc<std::sync::Mutex<Vec<u8>>>,
    Arc<Mutex<SilenceState>>,
);

#[cfg(unix)]
fn setup_dsr_test_session(sid: &str) -> DsrTestSession {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        sid,
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Raw,
    );
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_NULL),
    );
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(24, 80, 1000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));
    (state, bytes, silence)
}

/// `EscapeAwareBuffer` (the layer above `process_chunk`, in front of every
/// real PTY read) must hold back an incomplete CSI sequence rather than
/// let it reach `process_chunk` split in two — `n` (0x6E) is a valid CSI
/// final byte, so `ESC[6` with no final byte yet must not be mistaken for
/// a complete, unrelated sequence and must not produce a premature (or
/// duplicate) reply once the final byte arrives in the next PTY read.
#[cfg(unix)]
#[test]
fn dsr_query_split_across_two_pty_reads_is_not_dispatched_early() {
    let sid = "dsr-split-read";
    let (state, bytes, silence) = setup_dsr_test_session(sid);
    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();

    let utf8_data = utf8_buf.push(b"\x1b[6");
    let esc_data = esc_buf.push(&utf8_data);
    let _ = cp.process_chunk(&esc_data, &silence, sid, &state);
    assert!(
        bytes.lock().unwrap().is_empty(),
        "an incomplete CSI sequence must not be dispatched or answered early"
    );

    let utf8_data2 = utf8_buf.push(b"n");
    let esc_data2 = esc_buf.push(&utf8_data2);
    let _ = cp.process_chunk(&esc_data2, &silence, sid, &state);
    assert_eq!(
        *bytes.lock().unwrap(),
        b"\x1b[1;1R",
        "the reply must land once the split sequence completes"
    );
}

/// Two CPR queries in the same chunk, with a cursor-moving byte between
/// them, must produce two distinct replies in order — each reflecting the
/// cursor position AT THE TIME its own query was dispatched, not the
/// position after the rest of the chunk (including the second query) has
/// been processed. `vt.process()` runs the whole chunk synchronously
/// before any reply is read back out, so this also guards against a
/// future refactor that re-reads cursor state lazily instead of at
/// dispatch time.
#[cfg(unix)]
#[test]
fn multiple_dsr_queries_in_one_chunk_report_distinct_positions_in_order() {
    let sid = "dsr-multi-query";
    let (state, bytes, silence) = setup_dsr_test_session(sid);
    let mut cp = ChunkProcessor::new(None, None);

    let _ = cp.process_chunk("\x1b[6nx\x1b[6n", &silence, sid, &state);
    assert_eq!(
        *bytes.lock().unwrap(),
        b"\x1b[1;1R\x1b[1;2R".to_vec(),
        "each reply must reflect the cursor position at its own query, in order"
    );
}

/// `device_status` only answers arg 5 and 6; the DEC-private `ESC[?6n`
/// variant isn't even routed to it by the vte dispatch table (it requires
/// empty intermediates). Both must be silently ignored — no reply, no
/// panic — confirming a future change to that match can't start emitting
/// a bogus reply for an argument nothing actually asked for.
#[cfg(unix)]
#[test]
fn unsupported_dsr_variants_produce_no_reply_and_do_not_panic() {
    let sid = "dsr-unsupported";
    let (state, bytes, silence) = setup_dsr_test_session(sid);
    let mut cp = ChunkProcessor::new(None, None);

    let _ = cp.process_chunk("\x1b[99n\x1b[?6n", &silence, sid, &state);
    assert!(
        bytes.lock().unwrap().is_empty(),
        "unsupported DSR queries must not produce a reply"
    );
}

/// `process_chunk` must not hold the session's `vt_log` lock while
/// flushing a `PtyWrite` reply — `write_terminal_reply`'s `write_all`/
/// `flush` can block (a SIGSTOP'd/standby child, or a full PTY input
/// queue), and blocking there while still holding the lock would stall
/// every other consumer of this session's grid (the frame ticker,
/// HTTP terminal reads) for as long as the write is stuck. Regression
/// coverage for the lock-scope fix alongside the early-flush ordering
/// fix: hangs a write mid-`process_chunk` and asserts the vt_log lock
/// is still acquirable (non-blocking) while it's stuck.
#[cfg(unix)]
#[test]
fn process_chunk_does_not_hold_the_vt_log_lock_while_flushing_a_reply() {
    let sid = "dsr-lock-scope";
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    insert_session_with_writer(
        &state,
        sid,
        Box::new(BlockingWriter {
            bytes: Arc::clone(&bytes),
            release_rx,
        }),
        TtyMode::Raw,
    );
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_NULL),
    );
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(24, 80, 1000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(4096)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));

    let state = Arc::new(state);
    let worker_state = Arc::clone(&state);
    let worker = std::thread::spawn(move || {
        let mut cp = ChunkProcessor::new(None, None);
        let _ = cp.process_chunk("\x1b[6n", &silence, sid, &worker_state);
    });

    // Give the worker time to reach the blocked write.
    std::thread::sleep(std::time::Duration::from_millis(120));
    assert!(
        bytes.lock().unwrap().is_empty(),
        "test setup: the write should still be blocked at this point"
    );

    let vt_log = state.grid.vt_log_buffers.get(sid).expect("vt_log inserted");
    assert!(
        vt_log.try_lock().is_some(),
        "vt_log lock must be free while a PtyWrite reply is stuck in write()"
    );

    release_tx.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(*bytes.lock().unwrap(), b"\x1b[1;1R");
}

#[cfg(unix)]
struct FailingWriter;

#[cfg(unix)]
#[test]
fn concurrent_user_input_and_terminal_reply_are_both_serialized() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "serialized-writes",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Raw,
    );

    let writer = state.pty_writer("serialized-writes").unwrap();
    let held = writer.lock();
    let input_state = Arc::clone(&state);
    let input = std::thread::spawn(move || {
        input_state
            .write_pty_parts("serialized-writes", &[b"input"])
            .unwrap();
    });
    let reply_state = Arc::clone(&state);
    let reply = std::thread::spawn(move || {
        write_terminal_reply(&reply_state, "serialized-writes", b"reply", "test");
    });

    drop(held);
    input.join().unwrap();
    reply.join().unwrap();
    let output = bytes.lock().unwrap().clone();
    assert!(
        output == b"inputreply" || output == b"replyinput",
        "{output:?}"
    );
}

#[cfg(unix)]
#[test]
fn multiple_terminal_replies_keep_reader_order() {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "reply-order",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Raw,
    );

    write_terminal_reply(&state, "reply-order", b"first", "test");
    write_terminal_reply(&state, "reply-order", b"second", "test");
    assert_eq!(*bytes.lock().unwrap(), b"firstsecond");
}

/// Claude Code emits `ESC[c` before it leaves cooked mode. Answering it there
/// does not reach Claude — a canonical read blocks for a newline the reply
/// never contains, and `ECHO` paints `ESC[?6c` as the literal `^[[?6c`, which
/// is the garbage Boss saw above the startup banner (capture `f2bddfb0`,
/// 2026-09-07). The querier re-asks from raw mode, so nothing is lost.
#[cfg(unix)]
#[test]
fn terminal_reply_is_withheld_while_the_tty_is_canonical() {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "echoing-tty",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Cooked,
    );

    write_terminal_reply(&state, "echoing-tty", b"\x1b[?6c", "DA1");
    assert!(
        bytes.lock().unwrap().is_empty(),
        "a reply the querier cannot read must not be painted on its screen"
    );
}

/// Switch a test session's tty to raw, as an agent does once it starts reading.
#[cfg(unix)]
fn set_tty_raw(state: &AppState, session_id: &str) {
    let entry = state.session_maps.sessions.get(session_id).unwrap();
    let fd = entry.value().lock().master.as_raw_fd().unwrap();
    let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
    assert_eq!(unsafe { libc::tcgetattr(fd, termios.as_mut_ptr()) }, 0);
    let mut termios = unsafe { termios.assume_init() };
    termios.c_lflag &= !(libc::ICANON | libc::ECHO);
    assert_eq!(unsafe { libc::tcsetattr(fd, libc::TCSANOW, &termios) }, 0);
}

#[cfg(unix)]
fn queued_reply_owner(state: &AppState, session_id: &str) -> Option<i32> {
    state
        .session_maps
        .terminal_replies
        .get(session_id)
        .unwrap()
        .lock()
        .owner_pgid
}

// Catches: a query reply queued while the tty is canonical outlives the program that
// asked (`cat` of a log holding ESC[6n) and is typed into the shell that follows it.
#[cfg(unix)]
#[test]
fn queued_reply_is_dropped_when_the_foreground_group_changed() {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "stale-reply",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Cooked,
    );
    write_terminal_reply(&state, "stale-reply", b"stale", "test");
    let asker = queued_reply_owner(&state, "stale-reply").expect("owner recorded at queue time");
    // The asking program exits and another group takes the foreground.
    state
        .session_maps
        .terminal_replies
        .get("stale-reply")
        .unwrap()
        .lock()
        .owner_pgid = Some(asker + 1);
    flush_terminal_replies(&state, "stale-reply");
    set_tty_raw(&state, "stale-reply");
    write_terminal_reply(&state, "stale-reply", b"fresh", "test");
    assert_eq!(*bytes.lock().unwrap(), b"fresh");
}

// Catches: the drop also eats replies of a program that is still in the foreground.
#[cfg(unix)]
#[test]
fn queued_reply_survives_while_its_asker_keeps_the_foreground() {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "live-asker",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Cooked,
    );
    write_terminal_reply(&state, "live-asker", b"first", "test");
    flush_terminal_replies(&state, "live-asker");
    set_tty_raw(&state, "live-asker");
    flush_terminal_replies(&state, "live-asker");
    assert_eq!(*bytes.lock().unwrap(), b"first");
}

/// The case that decides which flag the gate reads. In cbreak the tty still
/// echoes, so keying on `ECHO` would withhold here — but `ICANON` is off, so
/// the querier reads the reply immediately and nothing will ever resend it.
/// Withholding would trade Boss's cosmetic `^[[?6c` for a hung agent.
#[cfg(unix)]
#[test]
fn terminal_reply_is_delivered_in_cbreak_even_though_the_tty_echoes() {
    let state = crate::state::tests_support::make_test_app_state();
    let bytes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "cbreak-tty",
        Box::new(RecordingWriter {
            bytes: Arc::clone(&bytes),
        }),
        TtyMode::Cbreak,
    );

    write_terminal_reply(&state, "cbreak-tty", b"\x1b[?6c", "DA1");
    assert_eq!(
        *bytes.lock().unwrap(),
        b"\x1b[?6c",
        "cbreak delivers the reply; withholding it would hang the querier"
    );
}

#[cfg(unix)]
#[test]
fn shared_pty_write_reports_writer_failure_and_teardown() {
    let state = crate::state::tests_support::make_test_app_state();
    insert_session_with_writer(
        &state,
        "failed-writer",
        Box::new(FailingWriter),
        TtyMode::Raw,
    );

    let error = state
        .write_pty_parts("failed-writer", &[b"reply"])
        .expect_err("writer error must be observable");
    assert!(error.contains("injected PTY failure"), "{error}");

    state.session_maps.sessions.remove("failed-writer");
    let error = state
        .write_pty_parts("failed-writer", &[b"late reply"])
        .expect_err("removed session must reject writes");
    assert_eq!(error, "Session not found");
    write_terminal_reply(&state, "failed-writer", b"late reply", "test");
}

/// Accepts every write before `fail_at` whole. At `fail_at` it either fails
/// outright or, when `partial`, takes two bytes and fails the next call.
#[cfg(unix)]
struct FailsAtWrite {
    calls: usize,
    fail_at: usize,
    partial: bool,
}

/// Records every `write` call with the instant it arrived, so a test can tell
/// two writes apart in time rather than only in order.
#[cfg(unix)]
type TimedWrites = Arc<std::sync::Mutex<Vec<(std::time::Instant, Vec<u8>)>>>;

#[cfg(unix)]
struct TimedWriter {
    writes: TimedWrites,
}

#[cfg(unix)]
#[test]
fn agent_submission_with_unrecognized_type_keeps_the_unverified_gap_and_plain_payload() {
    let state = crate::state::tests_support::make_test_app_state();
    let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
    insert_session_with_writer(
        &state,
        "unrecognized-agent",
        Box::new(TimedWriter {
            writes: Arc::clone(&writes),
        }),
        TtyMode::Raw,
    );
    agent_session(&state, "unrecognized-agent", SHELL_IDLE);
    state
        .session_maps
        .session_states
        .get_mut("unrecognized-agent")
        .unwrap()
        .agent_type = Some("future-agent".into());

    write_agent_command_to_pty(&state, "unrecognized-agent", "review this").unwrap();

    let writes = writes.lock().unwrap();
    assert_eq!(
        writes
            .iter()
            .map(|(_, bytes)| bytes.as_slice())
            .collect::<Vec<_>>(),
        vec![b"review this".as_slice(), b"\r".as_slice()]
    );
    assert!(
        writes[1].0 - writes[0].0 >= std::time::Duration::from_millis(195),
        "an unverified agent keeps the long Enter gap"
    );
}

#[test]
fn ready_prompt_delivery_attempts_and_requeues_when_pty_is_missing() {
    // Claude idles at its ready prompt with awaiting_input=true (low-confidence
    // silence heuristic) — delivery must inject, not queue forever (story 091).
    use std::sync::atomic::AtomicU8;
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .shell_states
        .insert("claude".to_string(), AtomicU8::new(SHELL_IDLE));
    state.session_maps.session_states.insert(
        "claude".to_string(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            awaiting_input: true,
            question_confident: false,
            ..Default::default()
        },
    );
    let mut silence = SilenceState::new();
    silence.confirm_idle();
    state
        .session_maps
        .silence_states
        .insert("claude".to_string(), Arc::new(Mutex::new(silence)));
    deliver_notice_to_pty(&state, "claude", "[TUIC message from lead] go");
    assert_eq!(
        state
            .pending_injections
            .get("claude")
            .and_then(|queue| queue.front().map(|entry| entry.text().to_string())),
        Some("[TUIC message from lead] go".to_string()),
        "ready-prompt delivery must stay retryable when PTY lookup fails"
    );
}

#[test]
fn tuic_osc_suggest_parsed_from_pty_stream() {
    use crate::terminal_grid::TerminalGrid;
    let mut grid = TerminalGrid::new(24, 80, 1000);
    grid.process(b"\x1b]7770;suggest=Fix bug|Run tests|Deploy\x07");
    let events = grid.drain_events();
    let tuic: Vec<_> = events
        .into_iter()
        .filter(|e| matches!(e, crate::terminal_grid::TermEvent::Tuic { .. }))
        .collect();
    assert_eq!(tuic.len(), 1);
    if let crate::terminal_grid::TermEvent::Tuic { verb, payload, .. } = &tuic[0] {
        assert_eq!(verb, "suggest");
        let items: Vec<String> = payload.split('|').map(|s| s.trim().to_string()).collect();
        assert_eq!(items, vec!["Fix bug", "Run tests", "Deploy"]);
    }
}

#[test]
fn tuic_osc_intent_with_title_parsed() {
    use crate::terminal_grid::TerminalGrid;
    let mut grid = TerminalGrid::new(24, 80, 1000);
    grid.process(b"\x1b]7770;intent=Refactoring auth (Auth)\x07");
    let events = grid.drain_events();
    let tuic: Vec<_> = events
        .into_iter()
        .filter(|e| matches!(e, crate::terminal_grid::TermEvent::Tuic { .. }))
        .collect();
    assert_eq!(tuic.len(), 1);
    if let crate::terminal_grid::TermEvent::Tuic { verb, payload, .. } = &tuic[0] {
        assert_eq!(verb, "intent");
        assert_eq!(payload, "Refactoring auth (Auth)");
    }
}

#[test]
fn tuic_osc_block_start_parsed() {
    use crate::terminal_grid::TerminalGrid;
    let mut grid = TerminalGrid::new(24, 80, 1000);
    grid.process(b"\x1b]7770;block=start\x07");
    let events = grid.drain_events();
    let tuic: Vec<_> = events
        .into_iter()
        .filter(|e| matches!(e, crate::terminal_grid::TermEvent::Tuic { .. }))
        .collect();
    assert_eq!(tuic.len(), 1);
    if let crate::terminal_grid::TermEvent::Tuic { verb, payload, .. } = &tuic[0] {
        assert_eq!(verb, "block");
        assert_eq!(payload, "start");
    }
}

#[test]
fn tuic_osc_block_end_with_exit_code_parsed() {
    let payload = "end;1".to_string();
    let (action, exit_code) = if let Some(rest) = payload.strip_prefix("end;") {
        ("end".to_string(), rest.parse::<i32>().ok())
    } else {
        (payload.clone(), None)
    };
    assert_eq!(action, "end");
    assert_eq!(exit_code, Some(1));
}

#[test]
fn tuic_osc_block_end_without_exit_code() {
    let payload = "end".to_string();
    let (action, exit_code) = if let Some(rest) = payload.strip_prefix("end;") {
        ("end".to_string(), rest.parse::<i32>().ok())
    } else {
        (payload.clone(), None)
    };
    assert_eq!(action, "end");
    assert_eq!(exit_code, None);
}

#[test]
fn tuic_osc_block_invalid_action_ignored() {
    let payload = "invalid".to_string();
    let (action, _exit_code) = if let Some(rest) = payload.strip_prefix("end;") {
        ("end".to_string(), rest.parse::<i32>().ok())
    } else {
        (payload.clone(), None)
    };
    let is_valid = action == "start" || action == "end";
    assert!(!is_valid, "invalid action should not produce an event");
}

#[test]
fn tuic_osc_state_transitions_shell_state() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tuic-state";
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(session_id.to_string(), std::sync::atomic::AtomicU64::new(0));

    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("busy", session_id, 0, false, &state);

    let current = state
        .session_maps
        .shell_states
        .get(session_id)
        .unwrap()
        .load(std::sync::atomic::Ordering::Acquire);
    assert_eq!(current, SHELL_BUSY);

    let _ = proc.handle_tuic_state("idle", session_id, 0, false, &state);
    let current = state
        .session_maps
        .shell_states
        .get(session_id)
        .unwrap()
        .load(std::sync::atomic::Ordering::Acquire);
    assert_eq!(current, SHELL_IDLE);
}

fn setup_idle_session(session_id: &str) -> crate::state::AppState {
    let state = crate::state::tests_support::make_test_app_state();
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(session_id.to_string(), std::sync::atomic::AtomicU64::new(0));
    state
}

#[test]
fn short_followup_prompt_clears_stale_last_prompts_entry() {
    // record_submitted_line only inserts into last_prompts for
    // submissions of 10+ words. Without an explicit clear on a short
    // submission, a short follow-up ("fix it") would inherit the
    // previous turn's prompt text for both get_last_prompt and
    // AgentBlock.prompt_text — showing the WRONG prompt, not simply a
    // missing one.
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-short-followup";
    let state = Arc::new(state);
    record_submitted_line(
        &state,
        session_id,
        "please refactor the parser to handle nested brackets correctly now".to_string(),
        -1,
    );
    assert_eq!(
        last_prompt_text(&state, session_id),
        Some("please refactor the parser to handle nested brackets correctly now".to_string())
    );

    record_submitted_line(&state, session_id, "fix it".to_string(), -1);
    assert_eq!(
        last_prompt_text(&state, session_id),
        None,
        "a short follow-up must not inherit the previous turn's stale prompt text"
    );
}

#[test]
fn handle_tuic_state_busy_edge_emits_agent_block_start_with_prompt_text() {
    let session_id = "test-block-start";
    let state = setup_idle_session(session_id);
    state.session_maps.last_prompts.insert(
        session_id.to_string(),
        "please refactor the parser".to_string(),
    );

    let proc = ChunkProcessor::new(None, None);
    let (transitioned, block_event) = proc.handle_tuic_state("busy", session_id, 42, false, &state);
    assert!(transitioned, "idle->busy must be a real transition");
    match block_event {
        Some(ParsedEvent::AgentBlock {
            action,
            line,
            exit_code,
            prompt_text,
            ..
        }) => {
            assert_eq!(action, "start");
            assert_eq!(line, 42);
            assert_eq!(exit_code, None);
            assert_eq!(prompt_text, Some("please refactor the parser".to_string()));
        }
        other => panic!("expected AgentBlock start, got {other:?}"),
    }
}

#[test]
fn handle_tuic_state_idle_edge_emits_agent_block_end_with_no_flag() {
    let session_id = "test-block-end";
    let state = setup_idle_session(session_id);
    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("busy", session_id, 10, false, &state);

    let (transitioned, block_event) = proc.handle_tuic_state("idle", session_id, 55, false, &state);
    assert!(transitioned, "busy->idle must be a real transition");
    match block_event {
        Some(ParsedEvent::AgentBlock {
            action,
            line,
            exit_code,
            ..
        }) => {
            assert_eq!(action, "end");
            assert_eq!(line, 55);
            assert_eq!(
                exit_code, None,
                "no turn_error_flags entry means no red tick"
            );
        }
        other => panic!("expected AgentBlock end, got {other:?}"),
    }
}

#[test]
fn handle_tuic_state_idle_edge_reads_and_clears_turn_error_flags() {
    let session_id = "test-block-end-flagged";
    let state = setup_idle_session(session_id);
    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("busy", session_id, 10, false, &state);
    state
        .session_maps
        .turn_error_flags
        .insert(session_id.to_string(), ());

    let (_, block_event) = proc.handle_tuic_state("idle", session_id, 55, false, &state);
    match block_event {
        Some(ParsedEvent::AgentBlock { exit_code, .. }) => {
            assert_eq!(
                exit_code,
                Some(1),
                "flagged turn must produce a non-zero exit code"
            );
        }
        other => panic!("expected AgentBlock end, got {other:?}"),
    }
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_none(),
        "the flag must be cleared after being read, so it doesn't leak into the next turn"
    );

    // Next turn, with no new flag set, must not be flagged.
    let _ = proc.handle_tuic_state("busy", session_id, 60, false, &state);
    let (_, next_end) = proc.handle_tuic_state("idle", session_id, 65, false, &state);
    match next_end {
        Some(ParsedEvent::AgentBlock { exit_code, .. }) => {
            assert_eq!(
                exit_code, None,
                "the cleared flag must not leak into the next turn"
            );
        }
        other => panic!("expected AgentBlock end, got {other:?}"),
    }
}

#[test]
fn handle_tuic_state_busy_edge_clears_a_flag_that_arrived_too_late_for_the_previous_turn() {
    // The ToolError/ApiError fallback tier is gated by a 5s silence
    // threshold that, for a hook-instrumented session, typically fires
    // well after Stop's idle transition already read-and-cleared
    // turn_error_flags (finding it empty). Simulate that: the flag is
    // set *after* the previous turn's idle edge already ran.
    let session_id = "test-stale-flag-race";
    let state = setup_idle_session(session_id);
    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("busy", session_id, 10, false, &state);
    let (_, end_event) = proc.handle_tuic_state("idle", session_id, 20, false, &state);
    match end_event {
        Some(ParsedEvent::AgentBlock { exit_code, .. }) => {
            assert_eq!(
                exit_code, None,
                "no flag was set yet, so turn 1 closes clean"
            )
        }
        other => panic!("expected AgentBlock end, got {other:?}"),
    }

    // The delayed silence-timer detection for turn 1's error finally
    // fires, well after turn 1 already closed.
    state
        .session_maps
        .turn_error_flags
        .insert(session_id.to_string(), ());

    // Turn 2 starts — its busy edge must discard the stale flag rather
    // than letting it attach to turn 2's own idle transition.
    let _ = proc.handle_tuic_state("busy", session_id, 30, false, &state);
    let (_, turn2_end) = proc.handle_tuic_state("idle", session_id, 40, false, &state);
    match turn2_end {
        Some(ParsedEvent::AgentBlock { exit_code, .. }) => {
            assert_eq!(
                exit_code, None,
                "a flag that arrived after turn 1 already closed must not bleed into turn 2"
            );
        }
        other => panic!("expected AgentBlock end, got {other:?}"),
    }
}

#[test]
fn handle_tuic_state_same_state_reaffirmation_emits_neither() {
    let session_id = "test-block-noop";
    let state = setup_idle_session(session_id);
    let proc = ChunkProcessor::new(None, None);
    let (first, _) = proc.handle_tuic_state("busy", session_id, 10, false, &state);
    assert!(first);

    // Simulates a redundant busy re-affirmation (e.g. the surviving
    // PostToolUse(AskUserQuestion|ExitPlanMode) entry): same target,
    // already busy — must be a no-op, not a second block start.
    let (second, block_event) = proc.handle_tuic_state("busy", session_id, 20, false, &state);
    assert!(
        !second,
        "same-state re-affirmation must not be a real transition"
    );
    assert!(block_event.is_none(), "must not emit a second block start");
}

#[test]
fn tuic_osc_state_emits_shell_state_event() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tuic-emit";
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(session_id.to_string(), std::sync::atomic::AtomicU64::new(0));

    let mut rx = state.event_bus.subscribe();

    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("busy", session_id, 0, false, &state);

    let evt = rx.try_recv();
    assert!(
        evt.is_ok(),
        "event_bus should have received a shell state event"
    );
    if let Ok(crate::state::AppEvent::PtyParsed {
        session_id: sid,
        parsed,
    }) = evt
    {
        assert_eq!(sid, session_id);
        assert_eq!(parsed["type"], "shell-state");
        assert_eq!(parsed["state"], "busy");
    } else {
        panic!("expected PtyParsed event with shell-state");
    }
}

#[test]
fn tuic_osc_state_unknown_verb_ignored() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tuic-unknown";
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );

    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("thinking", session_id, 0, false, &state);

    let current = state
        .session_maps
        .shell_states
        .get(session_id)
        .unwrap()
        .load(std::sync::atomic::Ordering::Acquire);
    assert_eq!(
        current, SHELL_IDLE,
        "unknown state should not change shell_states"
    );
}

#[test]
fn heuristic_synthesizes_block_when_no_tuic_state_integration() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-heuristic-active";
    agent_session(&state, session_id, SHELL_BUSY);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk("⏺ Bash(ls)\r\n", &silence, session_id, &state);
    assert!(
        processor.last_agent_block_line.is_some(),
        "the ⏺ heuristic must synthesize a block when no OSC 7770 state event has arrived"
    );
}

#[test]
fn heuristic_suppressed_once_tuic_state_integration_observed() {
    // The primary turn-level source (idle<->busy edge) is authoritative
    // once a session has ever received an OSC 7770 state event — the
    // heuristic must not also run and produce a second, conflicting
    // block source.
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-heuristic-suppressed";
    agent_session(&state, session_id, SHELL_BUSY);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    state
        .session_maps
        .has_tuic_state_integration
        .insert(session_id.to_string(), ());
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk("⏺ Bash(ls)\r\n", &silence, session_id, &state);
    assert!(
        processor.last_agent_block_line.is_none(),
        "the ⏺ heuristic must not fire once has_tuic_state_integration is set"
    );
}

#[test]
fn heuristic_block_open_before_suppression_is_closed_not_orphaned() {
    // Suppression can activate mid-turn: a `⏺` header opens a heuristic
    // block before the first OSC 7770 state event sets the flag (the
    // common path is UserPromptSubmit firing before any tool call, but
    // this isn't guaranteed). Without an explicit close, that block would
    // stay open forever — never folded, no exit code, no scrollbar tick.
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-heuristic-orphan";
    agent_session(&state, session_id, SHELL_BUSY);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    // Open a heuristic block before integration is detected.
    processor.process_chunk("⏺ Bash(ls)\r\n", &silence, session_id, &state);
    assert!(processor.last_agent_block_line.is_some());

    // Integration is now detected (simulating a hook event arriving late).
    state
        .session_maps
        .has_tuic_state_integration
        .insert(session_id.to_string(), ());

    let mut rx = state.event_bus.subscribe();
    processor.process_chunk("some more output\r\n", &silence, session_id, &state);

    assert!(
        processor.last_agent_block_line.is_none(),
        "the dangling block must be closed, not left open forever"
    );
    let mut saw_end = false;
    while let Ok(crate::state::AppEvent::PtyParsed { parsed, .. }) = rx.try_recv() {
        if parsed["type"] == "agent-block" && parsed["action"] == "end" {
            saw_end = true;
        }
    }
    assert!(
        saw_end,
        "must emit an AgentBlock end event for the orphaned block"
    );
}

#[test]
fn api_error_sets_turn_error_flag() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-api-error-flag";
    agent_session(&state, session_id, SHELL_BUSY);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    silence.lock().startup_settled = true;
    let mut processor = ChunkProcessor::new(None, None);

    let input = "API Error: 500 {\"type\":\"error\",\"error\":{\"type\":\"api_error\",\"message\":\"Internal server error\"},\"request_id\":\"req_1\"}\r\n";
    processor.process_chunk(input, &silence, session_id, &state);
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_some(),
        "an ApiError event must flag the session's turn as failed"
    );
}

#[test]
fn tool_error_sets_turn_error_flag() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tool-error-flag";
    let silence = Mutex::new(SilenceState::new());
    {
        let mut sl = silence.lock();
        sl.mark_tool_error_candidate("Error: Exit code 1".to_string());
        sl.last_output_at = std::time::Instant::now()
            - (SILENCE_TOOL_ERROR_THRESHOLD + std::time::Duration::from_secs(1));
    }
    fire_tool_error_if_ready(&silence, session_id, &state, true);
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_some(),
        "a genuinely turn-ending tool error must flag the session's turn as failed"
    );
}

#[test]
fn recovered_tool_error_does_not_set_turn_error_flag() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tool-error-recovered";
    let silence = Mutex::new(SilenceState::new());
    {
        let mut sl = silence.lock();
        sl.mark_tool_error_candidate("Error: Exit code 1".to_string());
        // The agent recovers before the silence threshold elapses.
        sl.clear_tool_error_on_recovery();
        sl.last_output_at = std::time::Instant::now()
            - (SILENCE_TOOL_ERROR_THRESHOLD + std::time::Duration::from_secs(1));
    }
    fire_tool_error_if_ready(&silence, session_id, &state, true);
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_none(),
        "a recovered error must not flag the block"
    );
}

#[test]
fn tuic_osc_toolfail_sets_turn_error_flag() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-toolfail";
    agent_session(&state, session_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_none()
    );
    processor.process_chunk("\x1b]7770;toolfail=1\x07", &silence, session_id, &state);
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_some(),
        "a toolfail OSC event must flag the session's turn as failed"
    );
}

#[test]
fn tuic_osc_toolfail_with_non_numeric_payload_still_sets_the_flag() {
    // The Rust dispatch never parses the payload — presence of the event
    // is the whole signal (see tuic-hook's `DERIVATIONS`/`toolfail_from_exit_code`
    // in crates/tuic-hook/src/main.rs) — so a malformed/non-numeric payload
    // must not be silently dropped.
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-toolfail-garbage";
    agent_session(&state, session_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk(
        "\x1b]7770;toolfail=not-a-number\x07",
        &silence,
        session_id,
        &state,
    );
    assert!(
        state
            .session_maps
            .turn_error_flags
            .get(session_id)
            .is_some()
    );
}

/// One test per new verb, table-driven: each must reach the event bus as
/// `ParsedEvent::AgentMetadata` with the right `field` name and a
/// correctly percent-decoded `value` — mirrors `tuic_osc_toolfail_sets_turn_error_flag`
/// above, but asserting on the emitted event rather than a state side table,
/// since `AgentMetadata` (unlike `toolfail`) has none.
#[test]
fn tuic_osc_metadata_verbs_decode_and_emit_agent_metadata() {
    let cases = [
        ("ccsession", "abc123", "session_id", "abc123"),
        ("cwd", "%2FUsers%2Fme%2Fproject", "cwd", "/Users/me/project"),
        (
            "transcript",
            "%2Ftmp%2Ft.jsonl",
            "transcript_path",
            "/tmp/t.jsonl",
        ),
        ("tool", "Bash", "tool_name", "Bash"),
        (
            "notify",
            "needs%20your%20input%3B%20now",
            "message",
            "needs your input; now",
        ),
    ];

    for (verb, wire_payload, expected_field, expected_value) in cases {
        let state = crate::state::tests_support::make_test_app_state();
        let session_id = format!("test-metadata-{verb}");
        agent_session(&state, &session_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            session_id.clone(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
        let silence = state
            .session_maps
            .silence_states
            .get(&session_id)
            .unwrap()
            .clone();
        let mut processor = ChunkProcessor::new(None, None);

        let mut rx = state.event_bus.subscribe();
        processor.process_chunk(
            &format!("\x1b]7770;{verb}={wire_payload}\x07"),
            &silence,
            &session_id,
            &state,
        );

        let event = rx
            .try_recv()
            .unwrap_or_else(|_| panic!("event bus must receive a PtyParsed for verb {verb}"));
        match event {
            crate::state::AppEvent::PtyParsed { parsed, .. } => {
                assert_eq!(
                    parsed.get("type").and_then(|v| v.as_str()),
                    Some("agent-metadata"),
                    "verb {verb}: wrong event type: {parsed}"
                );
                assert_eq!(
                    parsed.get("field").and_then(|v| v.as_str()),
                    Some(expected_field),
                    "verb {verb}: wrong field: {parsed}"
                );
                assert_eq!(
                    parsed.get("value").and_then(|v| v.as_str()),
                    Some(expected_value),
                    "verb {verb}: payload not decoded correctly: {parsed}"
                );
            }
            other => panic!("verb {verb}: unexpected event variant: {other:?}"),
        }
    }
}

/// Characterization test, written before the resume-banner-on-exit change:
/// an empty (but present) `ccsession=` payload still unconditionally emits
/// an `AgentMetadata` event with an empty `value` — the verb arm decodes and
/// forwards the payload with no emptiness check of its own, same as every
/// other free-text metadata verb.
#[test]
fn tuic_osc_ccsession_with_empty_payload_still_emits_agent_metadata_with_empty_value() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-metadata-ccsession-empty";
    agent_session(&state, session_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    let mut rx = state.event_bus.subscribe();
    processor.process_chunk("\x1b]7770;ccsession=\x07", &silence, session_id, &state);

    let event = rx
        .try_recv()
        .expect("event bus must receive a PtyParsed even for an empty ccsession payload");
    match event {
        crate::state::AppEvent::PtyParsed { parsed, .. } => {
            assert_eq!(
                parsed.get("type").and_then(|v| v.as_str()),
                Some("agent-metadata")
            );
            assert_eq!(
                parsed.get("field").and_then(|v| v.as_str()),
                Some("session_id")
            );
            assert_eq!(parsed.get("value").and_then(|v| v.as_str()), Some(""));
        }
        other => panic!("unexpected event variant: {other:?}"),
    }
}

/// An OSC 7770 verb this build doesn't recognize must be silently ignored —
/// no panic, no event on the bus — the same "unrecognized is not an error"
/// contract `tuic-hook`'s own module doc comment promises on the sending
/// side (a stale/newer binary's future vocabulary must degrade gracefully).
#[test]
fn tuic_osc_unknown_verb_is_ignored_without_panicking() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-metadata-unknown-verb";
    agent_session(&state, session_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    let mut rx = state.event_bus.subscribe();
    processor.process_chunk(
        "\x1b]7770;totallymadeupverb=whatever\x07",
        &silence,
        session_id,
        &state,
    );
    assert!(
        rx.try_recv().is_err(),
        "an unrecognized verb must not emit anything on the event bus"
    );
}

/// A TUIC session that reports a SECOND, different `ccsession` value (a
/// `claude --resume` into a new session id, an agent restart, or — since
/// this is PTY output, i.e. attacker-controlled input — a crafted OSC 7770
/// sequence a `cat`'d file could emit repeatedly) must not leave the FIRST
/// claude_session_id permanently mapped in `AppState::claude_session_map`.
/// Before the fix, only `tuic_to_claude_session` was ever overwritten;
/// `claude_session_map` accumulated one entry per distinct value forever,
/// bounded only by how many different ids a single long-lived terminal
/// happened to emit over its life.
#[test]
fn ccsession_retires_the_previous_claude_session_mapping_for_the_same_tuic_session() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-ccsession-retire";
    agent_session(&state, session_id, SHELL_IDLE);
    state.grid.vt_log_buffers.insert(
        session_id.to_string(),
        Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
    );
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk(
        "\x1b]7770;ccsession=claude-first\x07",
        &silence,
        session_id,
        &state,
    );
    assert_eq!(
        state
            .claude_session_map
            .get("claude-first")
            .map(|v| v.clone()),
        Some(session_id.to_string())
    );

    processor.process_chunk(
        "\x1b]7770;ccsession=claude-second\x07",
        &silence,
        session_id,
        &state,
    );
    assert_eq!(
        state
            .claude_session_map
            .get("claude-second")
            .map(|v| v.clone()),
        Some(session_id.to_string()),
        "the new mapping must be present"
    );
    assert!(
        state.claude_session_map.get("claude-first").is_none(),
        "the superseded claude_session_id must be evicted, not left leaking forever"
    );
    assert_eq!(
        state
            .tuic_to_claude_session
            .get(session_id)
            .map(|v| v.clone()),
        Some("claude-second".to_string())
    );
}

/// Feeds one `ccsession` report through the real chunk path for `session_id`.
fn report_ccsession(state: &crate::AppState, session_id: &str, claude_session_id: &str) {
    if !state.session_maps.silence_states.contains_key(session_id) {
        agent_session(state, session_id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            session_id.to_string(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
    }
    let silence = state
        .session_maps
        .silence_states
        .get(session_id)
        .unwrap()
        .clone();
    ChunkProcessor::new(None, None).process_chunk(
        &format!("\x1b]7770;ccsession={claude_session_id}\x07"),
        &silence,
        session_id,
        state,
    );
}

/// Closing a PTY session drops its Claude-session mapping AND the Session Diff
/// "first edit announced" mark for that Claude session — `announced_edit_sessions`
/// is otherwise only cleared by a last unwatch.
#[test]
fn closing_a_session_drops_its_claude_mapping_and_announced_mark() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "close-claude-map";
    report_ccsession(&state, sid, "claude-x");
    state
        .announced_edit_sessions
        .insert("claude-x".to_string(), ());

    cleanup_session(sid, &state, "closed");

    assert!(state.claude_session_map.get("claude-x").is_none());
    assert!(state.tuic_to_claude_session.get(sid).is_none());
    assert!(!state.announced_edit_sessions.contains_key("claude-x"));
}

/// A second tab that resumed the same Claude session owns its mapping: neither
/// the first tab moving on to another Claude session nor the first tab closing
/// may drop it (or its announced mark).
#[test]
fn a_mapping_another_tab_took_over_survives_the_first_tab() {
    let state = crate::state::tests_support::make_test_app_state();
    report_ccsession(&state, "tab-a", "claude-x");
    report_ccsession(&state, "tab-b", "claude-x");
    state
        .announced_edit_sessions
        .insert("claude-x".to_string(), ());

    report_ccsession(&state, "tab-a", "claude-y");
    assert_eq!(
        state.tuic_session_for_claude_session("claude-x").as_deref(),
        Some("tab-b"),
        "tab-a moving on must not drop tab-b's mapping"
    );

    cleanup_session("tab-a", &state, "closed");
    assert_eq!(
        state.tuic_session_for_claude_session("claude-x").as_deref(),
        Some("tab-b"),
        "tab-a closing must not drop tab-b's mapping"
    );
    assert!(state.claude_session_map.get("claude-y").is_none());
    assert!(state.announced_edit_sessions.contains_key("claude-x"));
}

/// Two different TUIC sessions can report the SAME `claude_session_id` (a
/// resumed/duplicated transcript, two tabs racing to reattach, or crafted PTY
/// output). `claude_session_map` is last-write-wins by design — the most
/// recent claimant is the one `tuic_session_for_claude_session` should
/// return — but the FIRST session's own `tuic_to_claude_session` entry must
/// be cleared too, or closing that stale claimant later would incorrectly
/// evict the SECOND session's still-valid mapping (see
/// `teardown_session_state`'s guarded remove (Exited phase)).
#[test]
fn ccsession_reassigned_to_a_different_tuic_session_does_not_let_the_stale_claimant_evict_it_on_close()
 {
    let state = crate::state::tests_support::make_test_app_state();
    let session_a = "test-ccsession-dup-a";
    let session_b = "test-ccsession-dup-b";
    for id in [session_a, session_b] {
        agent_session(&state, id, SHELL_IDLE);
        state.grid.vt_log_buffers.insert(
            id.to_string(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
    }
    let silence_a = state
        .session_maps
        .silence_states
        .get(session_a)
        .unwrap()
        .clone();
    let silence_b = state
        .session_maps
        .silence_states
        .get(session_b)
        .unwrap()
        .clone();
    let mut processor = ChunkProcessor::new(None, None);

    processor.process_chunk(
        "\x1b]7770;ccsession=claude-shared\x07",
        &silence_a,
        session_a,
        &state,
    );
    assert_eq!(
        state
            .claude_session_map
            .get("claude-shared")
            .map(|v| v.clone()),
        Some(session_a.to_string())
    );

    // Session B claims the SAME claude_session_id — last write wins.
    processor.process_chunk(
        "\x1b]7770;ccsession=claude-shared\x07",
        &silence_b,
        session_b,
        &state,
    );
    assert_eq!(
        state
            .claude_session_map
            .get("claude-shared")
            .map(|v| v.clone()),
        Some(session_b.to_string()),
        "the most recent claimant must own the mapping"
    );
    assert!(
        state.tuic_to_claude_session.get(session_a).is_none(),
        "session A's reverse-map entry must be cleared once B claims the same id, \
         or A closing later would wrongly evict B's still-valid mapping"
    );

    // Closing the STALE first claimant (A) must not evict B's current, valid mapping.
    cleanup_session(session_a, &state, "closed");
    assert_eq!(
        state
            .claude_session_map
            .get("claude-shared")
            .map(|v| v.clone()),
        Some(session_b.to_string()),
        "closing the superseded session must not evict the live session's mapping"
    );

    // Closing the real current owner (B) does clear it.
    cleanup_session(session_b, &state, "closed");
    assert!(state.claude_session_map.get("claude-shared").is_none());
}

#[test]
fn percent_decode_osc_payload_passes_through_plain_text() {
    assert_eq!(percent_decode_osc_payload("Bash"), "Bash");
}

#[test]
fn percent_decode_osc_payload_decodes_escapes() {
    assert_eq!(
        percent_decode_osc_payload("needs%20your%20input%3B%20now"),
        "needs your input; now"
    );
}

#[test]
fn percent_decode_osc_payload_tolerates_a_trailing_lone_percent() {
    // Must not panic on a truncated/malformed escape at the end of input —
    // an OSC payload is attacker-adjacent (an agent's own hook stdin), so
    // decoding must degrade gracefully, never panic.
    assert_eq!(percent_decode_osc_payload("abc%"), "abc%");
    assert_eq!(percent_decode_osc_payload("abc%2"), "abc%2");
}

#[test]
fn percent_decode_osc_payload_tolerates_invalid_hex() {
    assert_eq!(percent_decode_osc_payload("abc%ZZdef"), "abc%ZZdef");
}

#[test]
fn tuic_state_prompt_yields_userinput_clear_with_prompt_line() {
    // The submit hook's absolute prompt row (history_size + cursor row, here 42)
    // must reach the UserInput event so the frontend can mark the user-prompt
    // line on the scrollbar.
    match tuic_state_awaiting_event("prompt", 42, None, None, false) {
        Some(ParsedEvent::UserInput { content, line }) => {
            assert_eq!(content, "", "prompt clear must not overwrite last_prompt");
            assert_eq!(line, 42, "prompt UserInput must carry the prompt row");
        }
        other => panic!("expected UserInput clear, got {other:?}"),
    }
}

#[test]
fn tuic_state_busy_carries_no_prompt_row() {
    // Catches #1388: PreToolUse fires state=busy on every tool call, and each one
    // used to mark a user-prompt tick at the cursor row, painting a solid green
    // band on the scrollbar. Busy still clears awaiting but has no prompt row.
    match tuic_state_awaiting_event("busy", 42, None, None, false) {
        Some(ParsedEvent::UserInput { content, line }) => {
            assert_eq!(content, "");
            assert_eq!(line, -1, "busy must not claim a prompt row");
        }
        other => panic!("expected UserInput clear, got {other:?}"),
    }
}

#[test]
fn tuic_state_prompt_drives_shell_busy() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "test-tuic-prompt";
    state.session_maps.shell_states.insert(
        session_id.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_IDLE),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(session_id.to_string(), std::sync::atomic::AtomicU64::new(0));

    let proc = ChunkProcessor::new(None, None);
    let _ = proc.handle_tuic_state("prompt", session_id, 0, false, &state);

    let current = state
        .session_maps
        .shell_states
        .get(session_id)
        .unwrap()
        .load(std::sync::atomic::Ordering::Acquire);
    assert_eq!(current, SHELL_BUSY);
}

#[test]
fn tuic_state_idle_retracts_a_wait_in_the_same_chunk() {
    // Catches: idle clears only an already-accumulated question, so a modal
    // exception whose open/close frames share a PTY read latches awaiting.
    assert!(matches!(
        tuic_state_awaiting_event("idle", 0, None, None, false),
        Some(ParsedEvent::UserInput { content, line: -1 }) if content.is_empty()
    ));
}

#[test]
fn tuic_state_unknown_yields_no_awaiting_event() {
    assert!(
        tuic_state_awaiting_event("thinking", 0, None, None, false).is_none(),
        "unknown verb must push no awaiting event"
    );
}

/// Neither existing `build_shell_command` test asserts the `-l` (login shell)
/// flag or any env var — both would pass unnoticed if `inject_unix_terminal_env`
/// or the unconditional `-l` append were ever dropped from this function.
#[cfg(not(windows))]
#[test]
fn build_shell_command_appends_login_flag_on_unix() {
    let cmd = super::build_shell_command("/bin/zsh");
    let argv = cmd.as_unix_command_line().unwrap();
    assert!(
        argv.split_whitespace().any(|token| token == "-l"),
        "build_shell_command must append -l (login shell) on unix: {argv}"
    );
}

#[cfg(not(windows))]
#[test]
fn build_shell_command_applies_terminal_env() {
    let cmd = super::build_shell_command("/bin/sh");
    assert_eq!(
        cmd.get_env("TERM_PROGRAM")
            .map(|v| v.to_string_lossy().to_string()),
        Some("ghostty".to_string()),
        "build_shell_command must call inject_unix_terminal_env"
    );
}

#[test]
fn question_suppress_filters_only_questions_when_instrumented() {
    let q_low = ParsedEvent::Question {
        prompt_text: "?".into(),
        confident: false,
    };
    let q_high = ParsedEvent::Question {
        prompt_text: "Proceed?".into(),
        confident: true,
    };
    let other = ParsedEvent::UserInput {
        content: "hi".into(),
        line: -1,
    };
    // Instrumented: every Question (silence + regex) is suppressed.
    assert!(suppress_heuristic_question(true, &q_low));
    assert!(suppress_heuristic_question(true, &q_high));
    // Non-questions are never suppressed (idle/busy/etc. pass through).
    assert!(!suppress_heuristic_question(true, &other));
    // Not instrumented: nothing is suppressed.
    assert!(!suppress_heuristic_question(false, &q_low));
}

// --- Raw-stream OSC reassembly ----------------------------------------

/// The failure the fixture caught: a PTY read ends mid-`ESC]777;…`. Each
/// half alone matches nothing, so without a carry the awaiting signal is
/// lost — silently, which is how it reached Boss's screen.
#[test]
fn raw_stream_reassembles_an_osc_split_across_reads() {
    let whole = "\x1b]777;notify;Claude Code;Claude needs your permission\x07";
    for split in [1, 8, 20, whole.len() - 1] {
        let mut carry = String::new();
        let mut events = Vec::new();
        raw_stream_events(&mut carry, &whole[..split], &mut events);
        raw_stream_events(&mut carry, &whole[split..], &mut events);
        assert_eq!(
            awaiting_prompts(&events),
            vec!["Claude needs your permission".to_string()],
            "split at {split} must yield exactly one awaiting signal"
        );
    }
}

/// A sequence that arrived whole leaves nothing behind, so the next chunk
/// cannot re-match it. One notification, one badge.
#[test]
fn raw_stream_does_not_refire_a_complete_sequence() {
    let mut carry = String::new();
    let mut events = Vec::new();
    raw_stream_events(
        &mut carry,
        "\x1b]777;notify;Claude Code;Claude needs your permission\x07",
        &mut events,
    );
    assert!(carry.is_empty(), "complete sequence must not be carried");
    raw_stream_events(&mut carry, "ordinary output\r\n", &mut events);
    assert_eq!(awaiting_prompts(&events).len(), 1);
}

/// An OSC that never terminates (or one whose payload we do not parse, like
/// a long OSC 52 clipboard blob) must not pin memory for the session.
#[test]
fn raw_stream_carry_is_bounded() {
    let mut carry = String::new();
    let mut events = Vec::new();
    let huge = format!("\x1b]52;c;{}", "A".repeat(MAX_RAW_CARRY * 4));
    raw_stream_events(&mut carry, &huge, &mut events);
    assert!(
        carry.len() <= MAX_RAW_CARRY,
        "carry grew to {} bytes",
        carry.len()
    );
}

/// ST-terminated sequences close the carry too — otherwise every agent that
/// ends OSC with ESC-backslash would carry its whole stream forward.
#[test]
fn raw_stream_carry_recognises_st_termination() {
    assert_eq!(
        unterminated_osc_tail("\x1b]777;notify;Codex;approval\x1b\\"),
        ""
    );
    assert_ne!(unterminated_osc_tail("\x1b]777;notify;Codex;approval"), "");
}

// --- Awaiting-signal fixtures -----------------------------------------
//
// Captures of real agent output, replayed through the SAME composition the
// PTY hot path runs. Unit tests cover each parser in isolation; what kept
// breaking was the pipeline around them — which signals survive the hook
// suppression, and which never reach a parser at all. That gap is what a
// fixture closes: one file per observed failure, byte-for-byte off a live
// session, no mocks.
//
// Capturing a new one:
//   POST /diagnostics/capture with {"enabled":true,"session_id":"<id>"}
//   BEFORE reproducing, then POST {"enabled":false}. Copy the exact `.tcap`
//   file reported by GET /diagnostics/capture from the config-dir captures/
//   directory into src/fixtures/agent_prompts/. `/sessions/:id/output` is a
//   rendered/ring-buffer snapshot and is not valid raw-stream evidence.

fn agent_prompt_fixture(name: &str) -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/fixtures/agent_prompts")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|primary_error| {
        let supplied = std::env::var_os("TUIC_CAPTURE_FIXTURE_DIR")
            .map(std::path::PathBuf::from)
            .map(|dir| dir.join(name));
        supplied
            .as_deref()
            .and_then(|fallback| std::fs::read(fallback).ok())
            .unwrap_or_else(|| panic!("missing fixture {}: {primary_error}", path.display()))
    })
}

#[cfg(unix)]
fn replay_captured_codex_narrow_intent(name: &str, text: &str, title: &str) {
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(name))
        .expect("decode Codex capture");
    let (rows, cols) = capture.geometry.expect("capture geometry");
    assert_eq!(cols, 80);
    let config = tempfile::tempdir().expect("config directory");
    let _config_guard = crate::config::set_config_dir_override(config.path().to_path_buf());
    let project = tempfile::tempdir().expect("registered project");
    crate::config::replace_repositories_for_test(serde_json::json!({
        "repos": { project.path().to_string_lossy(): {} }
    }))
    .expect("register project for ownership");
    let state = std::sync::Arc::new(crate::state::tests_support::make_test_app_state());
    crate::repo_watcher::start_watching(project.path().to_str().expect("UTF-8 path"), &state)
        .expect("register project watcher");
    let sid = "captured-codex-narrow-hard-wrap";
    crate::state::tests_support::insert_dummy_session(&state, sid);
    crate::state::tests_support::set_session_cwd(
        &state,
        sid,
        project.path().to_str().expect("UTF-8 path"),
    );
    agent_session(&state, sid, SHELL_BUSY);
    state
        .session_maps
        .session_states
        .get_mut(sid)
        .expect("agent session")
        .agent_type = Some("codex".into());
    install_test_grid(&state, sid, rows, cols, 2000);
    let silence = state
        .session_maps
        .silence_states
        .get(sid)
        .expect("silence state")
        .clone();
    let mut parsed_events = state.event_bus.subscribe();
    let mut processor = ChunkProcessor::new(None, None);
    let mut intents = Vec::new();
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            processor.process_chunk(
                std::str::from_utf8(&record.data).expect("complete UTF-8 chunk"),
                &silence,
                sid,
                &state,
            );
        }
        for event in std::iter::from_fn(|| parsed_events.try_recv().ok()) {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = event
                && parsed.get("type").and_then(serde_json::Value::as_str) == Some("intent")
            {
                intents.push((
                    parsed["text"].as_str().unwrap_or_default().to_string(),
                    parsed["title"].as_str().map(str::to_string),
                ));
            }
        }
    }
    assert_eq!(intents, [(text.to_string(), Some(title.to_string()))]);
    let entries = crate::progress::ProgressStore::open()
        .expect("open Progress journal")
        .list(
            &project
                .path()
                .canonical_path()
                .expect("canonical project")
                .to_string_lossy(),
            &crate::progress::ProgressListInput::default(),
        )
        .expect("list Progress journal")
        .entries;
    assert!(matches!(entries.as_slice(), [entry]
        if entry.kind == crate::progress::ProgressKind::Intent && entry.text == text));
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn run_progress_intent_case_grid(
    chunks: &[&str],
    cols: u16,
    agent: bool,
    timer_idle: bool,
    teardown: Option<&str>,
    idle_is_quiet: bool,
    fail_journal: bool,
    history_capacity: usize,
    alt_screen: bool,
) -> (Vec<(String, Option<String>)>, Vec<String>) {
    #[cfg(not(feature = "desktop"))]
    let runtime = tokio::runtime::Handle::try_current().is_err().then(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test Tokio runtime")
    });
    #[cfg(not(feature = "desktop"))]
    let _runtime_guard = runtime.as_ref().map(|runtime| runtime.enter());
    let config = tempfile::tempdir().expect("config directory");
    let _config_guard = crate::config::set_config_dir_override(config.path().to_path_buf());
    let project = tempfile::tempdir().expect("registered project");
    crate::config::replace_repositories_for_test(serde_json::json!({
        "repos": { project.path().to_string_lossy(): {} }
    }))
    .expect("register project for ownership");
    let state = std::sync::Arc::new(crate::state::tests_support::make_test_app_state());
    crate::repo_watcher::start_watching(project.path().to_str().expect("UTF-8 path"), &state)
        .expect("register project watcher");
    if fail_journal {
        std::fs::create_dir(config.path().join("progress.sqlite3"))
            .expect("block journal database path");
    }
    let sid = "progress-intent-matrix";
    crate::state::tests_support::insert_dummy_session(&state, sid);
    crate::state::tests_support::set_session_cwd(
        &state,
        sid,
        project.path().to_str().expect("UTF-8 path"),
    );
    agent_session(&state, sid, SHELL_BUSY);
    state
        .session_maps
        .session_states
        .get_mut(sid)
        .expect("session")
        .agent_type = agent.then(|| "codex".into());
    install_test_grid(&state, sid, 16, cols, history_capacity);
    let silence = state
        .session_maps
        .silence_states
        .get(sid)
        .expect("silence state")
        .clone();
    let mut parsed_events = state.event_bus.subscribe();
    let mut processor = ChunkProcessor::new(None, None);
    if alt_screen {
        processor.process_chunk("\x1b[?1049h", &silence, sid, &state);
    }
    let mut capped_intent_start = None;
    for (index, chunk) in chunks.iter().enumerate() {
        processor.process_chunk(chunk, &silence, sid, &state);
        if !alt_screen && history_capacity == 20 && index == 1 {
            capped_intent_start = Some(
                silence
                    .lock()
                    .open_intent
                    .as_ref()
                    .expect("the capped-scroll fixture opened an intent")
                    .start_row,
            );
        }
        if !alt_screen && history_capacity == 20 && index == 2 {
            assert_eq!(
                silence
                    .lock()
                    .open_intent
                    .as_ref()
                    .expect("scroll must retain the open intent")
                    .start_row,
                capped_intent_start.expect("captured the anchor before scrolling"),
                "the capped history origin must not move the open intent anchor"
            );
        }
    }
    if !alt_screen && history_capacity == 20 {
        let vt = state.grid.vt_log_buffers.get(sid).expect("terminal grid");
        let vt = vt.lock();
        assert!(
            vt.grid_screen_origin() > vt.grid_history_size(),
            "the main-screen test must scroll beyond the actual grid history cap"
        );
    }
    if timer_idle {
        if idle_is_quiet {
            silence.lock().last_output_at = std::time::Instant::now()
                - SILENCE_INTENT_THRESHOLD
                - std::time::Duration::from_millis(1);
        }
        state
            .session_maps
            .shell_states
            .get(sid)
            .expect("shell state")
            .store(SHELL_IDLE, std::sync::atomic::Ordering::Release);
        emit_open_intent_if_idle(&state, &silence, sid);
        emit_open_intent_if_idle(&state, &silence, sid);
    }
    match teardown {
        Some("close") => {
            close_pty_core(&state, sid, false);
            assert!(!state.session_maps.sessions.contains_key(sid));
        }
        Some("kill") => assert!(kill_pty_core(&state, sid)),
        Some("exit") => mark_session_exited(sid, &state),
        None => {}
        Some(other) => panic!("unknown teardown {other}"),
    }
    let events = std::iter::from_fn(|| parsed_events.try_recv().ok())
        .filter_map(|event| match event {
            crate::state::AppEvent::PtyParsed { parsed, .. }
                if parsed.get("type").and_then(serde_json::Value::as_str) == Some("intent") =>
            {
                Some((
                    parsed["text"].as_str().unwrap_or_default().to_string(),
                    parsed["title"].as_str().map(str::to_string),
                ))
            }
            _ => None,
        })
        .collect();
    let entries = if fail_journal {
        Vec::new()
    } else {
        crate::progress::ProgressStore::open()
            .expect("open Progress journal")
            .list(
                &project
                    .path()
                    .canonical_path()
                    .expect("canonical project")
                    .to_string_lossy(),
                &crate::progress::ProgressListInput::default(),
            )
            .expect("list Progress journal")
            .entries
            .into_iter()
            .filter(|entry| entry.kind == crate::progress::ProgressKind::Intent)
            .map(|entry| entry.text)
            .collect()
    };
    (events, entries)
}

/// Run a titleless intent through a 16-row grid whose screen origin is 3
/// (18 line feeds scroll three rows into history), then feed `after`.
#[cfg(unix)]
fn scrolled_intent_events(after: &[&str]) -> Vec<(String, Option<String>)> {
    let filler = "f\r\n".repeat(18);
    let mut chunks = vec![
        filler.as_str(),
        "\x1b[4;1H\x1b[2K• intent: Inspect the scrolled start",
    ];
    chunks.extend_from_slice(after);
    run_progress_intent_case_grid(&chunks, 80, true, false, None, true, false, 100, false).0
}

/// The screen a capture leaves behind, rendered through the same VT the PTY hot
/// path uses. A screen-activity adapter is a function of the rendered grid, not
/// of the byte stream, so replaying to the grid is the only way a fixture can
/// prove one: goose repaints its footer in place with `\r\x1b[2K`, and asserting
/// on raw bytes would pass on output no terminal would ever display.
fn replay_final_screen(bytes: &[u8]) -> Vec<String> {
    let capture = crate::pty_capture::decode_capture(bytes).expect("valid capture");
    let (rows, cols) = capture.geometry.unwrap_or((41, 128));
    let mut vt_log = crate::state::VtLogBuffer::new(rows, cols, 2000);
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            vt_log.process(&record.data);
        }
    }
    vt_log.screen_rows()
}

/// What a replay saw on the way through, beyond the events it produced.
///
/// The counter that matters is `ticks_without_cutoff`: `find_chrome_cutoff`
/// returning `None` means NO trim, so on that tick every status-line row
/// reached every parser. It is the fail-open branch, it is silent, and the
/// only way to know how often it fires on a real agent is to count it over
/// real bytes.
#[derive(Default)]
struct CaptureStats {
    output_records: usize,
    input_records: usize,
    bytes: usize,
    /// Output ticks whose screen held at least one non-blank row.
    ticks_with_content: usize,
    /// …of those, the ticks where no chrome anchor was found.
    ticks_without_cutoff: usize,
    rows_offered: usize,
    rows_trimmed: usize,
}

/// Replay framed captures using their original PTY read/write boundaries.
/// Legacy `.raw` files decode as one output record; they retain parser value
/// but cannot prove boundary-sensitive or input-state behavior.
fn replay_capture(bytes: &[u8], hook_instrumented: bool) -> Vec<ParsedEvent> {
    replay_capture_measured(bytes, hook_instrumented).0
}

fn replay_capture_measured(
    bytes: &[u8],
    hook_instrumented: bool,
) -> (Vec<ParsedEvent>, CaptureStats) {
    use crate::state::VtLogBuffer;

    let capture = crate::pty_capture::decode_capture(bytes).expect("valid capture");
    let (rows, cols) = capture.geometry.unwrap_or((41, 128));
    let mut vt_log = VtLogBuffer::new(rows, cols, 2000);
    let mut parser = crate::output_parser::OutputParser::new();
    let mut input = crate::input_line_buffer::InputLineBuffer::new();
    let mut carry = String::new();
    let mut events = Vec::new();
    let mut stats = CaptureStats::default();
    for record in capture.records {
        stats.bytes += record.data.len();
        match record.direction {
            crate::pty_capture::CaptureDirection::Output => {
                stats.output_records += 1;
                let mut changed = vt_log.process(&record.data);
                let offered = changed.len();
                let screen = vt_log.screen_rows();
                let cutoff = crate::chrome::find_chrome_cutoff(&screen);
                if screen.iter().any(|row| !row.trim().is_empty()) {
                    stats.ticks_with_content += 1;
                    if cutoff.is_none() {
                        stats.ticks_without_cutoff += 1;
                    }
                }
                if let Some(cutoff) = cutoff {
                    changed.retain(|row| row.row_index < cutoff);
                }
                stats.rows_offered += offered;
                stats.rows_trimmed += offered - changed.len();
                let data = String::from_utf8_lossy(&record.data);
                raw_stream_events(&mut carry, &data, &mut events);
                events.extend(
                    parser
                        .parse_clean_lines(&changed, true)
                        .into_iter()
                        .filter(|e| !suppress_heuristic_question(hook_instrumented, e)),
                );
            }
            crate::pty_capture::CaptureDirection::Input => {
                stats.input_records += 1;
                if let Ok(text) = std::str::from_utf8(&record.data) {
                    for action in input.feed(text) {
                        match action {
                            crate::input_line_buffer::InputAction::Line(content) => {
                                events.push(ParsedEvent::UserInput { content, line: -1 });
                            }
                            crate::input_line_buffer::InputAction::Interrupt => {
                                events.push(ParsedEvent::UserInput {
                                    content: String::new(),
                                    line: -1,
                                });
                            }
                        }
                    }
                }
            }
            // Fixture replays carry no emulator replies.
            crate::pty_capture::CaptureDirection::Reply => {}
        }
    }
    (events, stats)
}

/// Replay a real Codex turn at its recorded 63x160 geometry and at the
/// capture's monotonic timestamps. A Ready classification is only known to be
/// false retrospectively, when a later frame restores Codex's Working row.
/// Protocol-ranked submission evidence must keep the turn BUSY throughout
/// that interval, regardless of the adapter's transient verdict.
fn assert_codex_false_ready_capture(name: &str, expected_variant: &str) {
    let bytes = agent_prompt_fixture(name);
    let capture = crate::pty_capture::decode_capture(&bytes).expect("valid capture");
    let geometry = capture.geometry.unwrap_or((63, 160));
    assert_eq!(geometry, (63, 160), "{name}: wrong capture geometry");
    let mut vt = crate::state::VtLogBuffer::new(geometry.0, geometry.1, 2000);
    let mut silence = SilenceState::new();
    silence.note_user_submission(true);
    let mut ready_candidate: Option<(u64, Vec<String>)> = None;
    let mut false_ready_screen = None;
    let mut saw_variant = false;

    for record in capture.records {
        if record.direction != crate::pty_capture::CaptureDirection::Output {
            continue;
        }
        vt.process(&record.data);
        let screen = vt.screen_rows();
        saw_variant |= screen.iter().any(|row| row.contains(expected_variant));
        match detect_agent_screen_activity(Some("codex"), &screen) {
            AgentScreenActivity::Working => {
                if let Some((_, candidate)) = ready_candidate.take() {
                    false_ready_screen = Some(candidate);
                }
                silence.note_working_screen();
            }
            AgentScreenActivity::Ready if false_ready_screen.is_none() => {
                let (first_ready_us, _) =
                    ready_candidate.get_or_insert_with(|| (record.elapsed_us, screen.clone()));
                let stable_for = record.elapsed_us.saturating_sub(*first_ready_us);
                silence.screen_ready_pending_since =
                    Some(std::time::Instant::now() - std::time::Duration::from_micros(stable_for));
                assert!(
                    !silence.note_ready_screen(),
                    "{name}: a Ready screen overrode Protocol busy at {record:?}"
                );
            }
            AgentScreenActivity::Ready | AgentScreenActivity::Unknown => {}
            AgentScreenActivity::Interrupted => {
                panic!("{name}: capture unexpectedly contains an interrupted turn")
            }
        }
        if false_ready_screen.is_none() {
            assert!(silence.explicit_busy(), "{name}: lost BUSY during replay");
        }
    }

    let false_ready_screen = false_ready_screen.unwrap_or_else(|| {
        panic!("{name}: no Ready classification was followed by resumed Working")
    });
    assert!(
        saw_variant,
        "{name}: expected variant {expected_variant:?}; false Ready rows: {false_ready_screen:#?}"
    );
}

/// Measure, for one capture, the longest UNBROKEN run of Ready frames — the
/// same window `screen_ready_pending_since` accumulates in production.
///
/// The geometry is a caller argument because TUICCAP1 carries none and both
/// false-ready fixtures predate TUICCAP2. Read it off the capture: the highest
/// CSI CUP row and the widest horizontal box rule.
fn longest_ready_run_us(bytes: &[u8], rows: u16, cols: u16) -> u64 {
    let capture = crate::pty_capture::decode_capture(bytes).expect("valid capture");
    let mut vt = crate::state::VtLogBuffer::new(rows, cols, 2000);
    let mut ready_since: Option<u64> = None;
    let mut longest = 0u64;

    for record in capture.records {
        if record.direction != crate::pty_capture::CaptureDirection::Output {
            continue;
        }
        vt.process(&record.data);
        match detect_agent_screen_activity(Some("codex"), &vt.screen_rows()) {
            AgentScreenActivity::Ready => {
                let first = *ready_since.get_or_insert(record.elapsed_us);
                longest = longest.max(record.elapsed_us.saturating_sub(first));
            }
            // Anything that is not Ready ends the window, because production
            // does exactly that: `note_unknown_screen` clears
            // `screen_ready_pending_since`, so an Unknown frame in the middle
            // restarts the AGENT_READY_CONFIRM countdown from zero. Measuring
            // Ready-to-Ready across an Unknown gap reports a stability the
            // production code never sees.
            AgentScreenActivity::Working
            | AgentScreenActivity::Unknown
            | AgentScreenActivity::Interrupted => ready_since = None,
        }
    }
    longest
}

/// Regression fixture for the tty-resolution fix (commit `4914bb42`):
/// before it, a hook-instrumented Claude tab never emitted OSC 7770 at all
/// because `tuic-hook` couldn't find a tty to write to (see
/// `crates/tuic-hook/src/emit.rs`). Captured live via `POST
/// /diagnostics/capture` from a real hook-instrumented `claude` turn
/// (single `pwd` via the Bash tool, no failures) with the fix applied, then
/// replayed here through the same `TerminalGrid` the PTY hot path uses.
#[test]
fn claude_hook_osc7770_turn_reaches_busy_then_idle() {
    use crate::pty_capture::CaptureDirection;
    use crate::terminal_grid::TerminalGrid;

    let bytes = agent_prompt_fixture("claude-hook-osc7770-basic-turn.tcap");
    let mut grid = TerminalGrid::new(40, 120, 2000);
    let mut states = Vec::new();

    for record in crate::pty_capture::decode(&bytes).expect("valid capture") {
        if record.direction != CaptureDirection::Output {
            continue;
        }
        grid.process(&record.data);
        for event in grid.drain_events() {
            if let crate::terminal_grid::TermEvent::Tuic { verb, payload, .. } = event
                && verb == "state"
            {
                states.push(payload);
            }
        }
    }

    // Two `busy` events are real: the hook fires on both UserPromptSubmit
    // and PreToolUse. What the tty-resolution regression actually broke was
    // ALL of it — `emit()` returned early before a single byte reached the
    // terminal, so this vec would be empty and `last() == idle` would never
    // hold.
    assert_eq!(
        states,
        vec!["busy".to_string(), "busy".to_string(), "idle".to_string()],
        "the hook must resolve a tty and emit busy...busy...idle for this \
         single-tool turn — silently finding zero states is exactly how the \
         tty-resolution regression presented"
    );
}

/// Regression for a real hook-instrumented `claude` session that called
/// `AskUserQuestion` twice, answering each in turn. Live, the session's
/// `awaiting_input` badge lit for the first question and never lit for the
/// second — the tab read "working" while genuinely blocked on the user.
///
/// Root cause: `tuic_state_awaiting_event`'s hook-based `state=awaiting`
/// mapping always emits `ParsedEvent::Question { prompt_text: String::new(), .. }`
/// — there is no real question text to offer for a bare protocol marker.
/// The question-dedup guard a few chunks down keyed off that same
/// `prompt_text` with no regard for where the event came from, so the
/// first `state=awaiting` (empty prompt_text) recorded `last_question_text
/// = Some("")`, and the screen-absence reset that is supposed to retire it
/// (`!screen.iter().any(|row| row.contains(last))`) can never fire for an
/// empty needle — `"".contains("")` and `anything.contains("")` are both
/// trivially true, so `last_question_text` stayed `Some("")` for the rest
/// of the session. Every later hook-based awaiting signal (this fixture's
/// second `AskUserQuestion`, and any subsequent one) matched that stale
/// empty placeholder and was silently swallowed, one chunk before ever
/// reaching `SessionState`.
///
/// This replays only the OUTPUT half of the capture through the real
/// `ChunkProcessor::process_chunk` (the exact production hot path,
/// `last_question_text` and all) and counts "question" events published on
/// the event bus — a direct measurement of what the dedup let through,
/// independent of whether applying it to `SessionState` was itself a
/// no-op. The raw byte stream carries `state=awaiting` FOUR times (two
/// redundant hook-matcher registrations firing per `AskUserQuestion`, an
/// orthogonal quirk this test does not need to fix): before the dedup fix,
/// only the first ever survived (count == 1); after it, all four do.
#[test]
fn claude_double_askuserquestion_both_survive_dedup() {
    use crate::pty_capture::CaptureDirection;
    use crate::state::VtLogBuffer;
    use std::sync::atomic::AtomicU64;

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "test-double-askuserquestion";
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_NULL),
    );
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(40, 120, 2000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(65536)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            hook_instrumented: true,
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();
    let mut question_count = 0;
    let mut footer_question_count = 0;

    let bytes = agent_prompt_fixture("claude_double_askuserquestion_second_missed.tcap");
    for record in crate::pty_capture::decode(&bytes).expect("valid capture") {
        if record.direction != CaptureDirection::Output {
            continue;
        }
        let data = String::from_utf8_lossy(&record.data).into_owned();
        let _ = cp.process_chunk(&data, &silence, sid, &state);
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
                && parsed.get("type").and_then(|t| t.as_str()) == Some("question")
            {
                // Main also re-arms awaiting from the rendered `Enter to select`
                // footer for hook-instrumented sessions (full-screen presence
                // recovery), which emits its own non-empty-prompt `question`
                // per dialog. Count only the hook-sourced (empty prompt_text)
                // markers this test is about, and the footer ones separately.
                if parsed.get("prompt_text").and_then(|t| t.as_str()) == Some("") {
                    question_count += 1;
                } else {
                    footer_question_count += 1;
                }
            }
        }
    }
    // Main's footer re-arm stands down for any chunk that already carries a
    // Question (`rearm_awaiting_for_open_dialog`'s `question_this_tick`), and in
    // this capture the footer only paints in chunks that also carry a hook
    // `state=awaiting` marker — so the hook markers own both dialogs and the
    // footer path fires exactly one stray question. Pinned exactly: a bound
    // like `<= 2` would also pass if footer recovery stopped firing at all.
    assert_eq!(
        footer_question_count, 1,
        "footer recovery must not storm: {footer_question_count} footer questions"
    );

    assert_eq!(
        question_count, 4,
        "all four raw `state=awaiting` markers (two per AskUserQuestion, from \
         two hook-matcher registrations) must survive the question dedup — \
         a count stuck at 1 is exactly how the second AskUserQuestion's \
         awaiting signal got silently swallowed"
    );
}

/// Regression for the 2026-09-01 stuck-badge bug, live-reproduced on two real
/// unattended/auto-approve Claude sessions (`commerce-journal`'s `publish` tab,
/// `agent-tooling-analysis`'s `tool-scan` tab): a mid-turn `AskUserQuestion`
/// left `awaiting_input` stuck `true` through full task completion.
///
/// Root cause: `PreToolUse(AskUserQuestion)`'s `--state awaiting` override never
/// touches the shell busy/idle bit (`handle_tuic_state`'s doc comment — there is
/// no SHELL_AWAITING), so the shell was already `SHELL_BUSY` — the ordinary case,
/// mid-turn — both before and after. `claude_hook_map()`'s `PostToolUse
/// (AskUserQuestion|ExitPlanMode)` busy re-affirmation exists specifically to
/// clear the badge afterward, but landed on that same already-busy state:
/// `transition_explicit_shell_state` saw no edge, `busy_transitioned` was
/// `false`, and `tuic_state_awaiting_event`'s old signature dropped the clear
/// silently. Nothing else was allowed to touch a confident question besides
/// real user input, which never arrived (the agent answered its own question in
/// auto-mode) — the badge was permanently stuck.
///
/// This constructs the session already `awaiting_input: true, question_confident:
/// true` (the state a real `PreToolUse(AskUserQuestion)` `state=awaiting` fire
/// leaves it in, proven independently by the sibling
/// `claude_double_askuserquestion_both_survive_dedup` test above) and shell
/// already `SHELL_BUSY` (the ordinary mid-turn case), then feeds exactly the
/// `PostToolUse` busy re-affirmation through the real `process_chunk` hot path.
#[test]
fn claude_askuserquestion_midturn_busy_reaffirmation_clears_stuck_awaiting() {
    use crate::state::VtLogBuffer;
    use std::sync::atomic::AtomicU64;

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "test-midturn-askuserquestion-busy-reaffirmation";
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    // Already busy, mid-turn — the ordinary case. `awaiting` never flips this.
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(SHELL_BUSY),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(sid.to_string(), std::sync::atomic::AtomicU64::new(0));
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(40, 120, 2000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(65536)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            hook_instrumented: true,
            agent_type: Some("claude".into()),
            awaiting_input: true,
            question_confident: true,
            ..Default::default()
        },
    );

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    // The PostToolUse(AskUserQuestion|ExitPlanMode) busy re-affirmation: a
    // same-state (SHELL_BUSY → SHELL_BUSY) re-affirmation, busy_transitioned
    // == false.
    let _ = cp.process_chunk("\x1b]7770;state=busy\x07", &silence, sid, &state);

    let mut saw_clear = false;
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
            && parsed.get("type").and_then(|t| t.as_str()) == Some("user-input")
        {
            saw_clear = true;
        }
    }
    assert!(
        saw_clear,
        "a redundant busy re-affirmation while awaiting_input is set must still \
         emit the UserInput clear — before the 2026-09-01 fix, busy_transitioned \
         being false silently dropped it and the badge stuck forever, surviving \
         even full task completion"
    );
}

/// Shared scaffolding for the `notification_hook_*_through_process_chunk`
/// wire-level tests below: a fresh session past startup grace, ready for
/// `process_chunk` to run real OSC 7770 bytes through.
fn notification_hook_test_session(
    sid: &str,
    shell_state: u8,
) -> (Arc<crate::state::AppState>, Arc<Mutex<SilenceState>>) {
    use crate::state::VtLogBuffer;
    use std::sync::atomic::AtomicU64;

    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    // Past startup grace — these tests are about steady-state Notification
    // behavior, not "historical output replayed by --continue," which is
    // what the grace period guards against by suppressing non-confident
    // questions outright.
    silence.lock().startup_settled = true;
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), silence.clone());
    state.session_maps.shell_states.insert(
        sid.to_string(),
        std::sync::atomic::AtomicU8::new(shell_state),
    );
    state
        .session_maps
        .shell_state_since_ms
        .insert(sid.to_string(), AtomicU64::new(0));
    state
        .grid
        .vt_log_buffers
        .insert(sid.to_string(), Mutex::new(VtLogBuffer::new(40, 120, 2000)));
    state
        .session_maps
        .output_buffers
        .insert(sid.to_string(), Mutex::new(OutputRingBuffer::new(65536)));
    state
        .session_maps
        .last_output_ms
        .insert(sid.to_string(), AtomicU64::new(0));
    state.session_maps.session_states.insert(
        sid.to_string(),
        crate::state::SessionState {
            hook_instrumented: true,
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );
    (state, silence)
}

/// The last "question" event seen on the bus, if any, plus whether one
/// was seen at all — distinguishing "no question event fired" from "one
/// fired with some confident value," which a bare `Option<bool>` can't.
fn drain_question_confidence(rx: &mut crate::app_event_bus::AppEventReceiver) -> Option<bool> {
    let mut confident = None;
    let mut saw_question = false;
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
            && parsed.get("type").and_then(|t| t.as_str()) == Some("question")
        {
            saw_question = true;
            confident = parsed.get("confident").and_then(|c| c.as_bool());
        }
    }
    saw_question.then_some(confident).flatten()
}

/// Wire-level regression for the 2026-09-02 `dbsql-test-review` incident
/// (`agent-signal-architecture.html`'s "OSC 777 vs OSC 7770" section): the
/// exact real shape from that session's `hook-debug.log` capture — a
/// `Stop` already put the shell idle, then ~60s later `Notification`
/// fires with `notification_type=idle_prompt`. `tuic-hook` derives
/// `notify=<message>`, `notifytype=<type>`, then `state=awaiting` in one
/// `write_all` for every `Notification` fire; this drives those exact
/// three wire sequences through the real `process_chunk` hot path (not
/// the bare `tuic_state_awaiting_event` unit above) to prove the
/// `notify`/`notifytype` → `state` pairing built into `ChunkProcessor`
/// actually threads both fields through, and that the shell-already-idle
/// case is dropped outright — no badge flash at all, confident or not.
#[test]
fn notification_hook_idle_prompt_after_stop_is_suppressed_through_process_chunk() {
    let sid = "test-notification-idle-prompt-after-stop";
    let (state, silence) = notification_hook_test_session(sid, SHELL_IDLE);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Claude%20is%20waiting%20for%20your%20input\x1b\\\
         \x1b]7770;notifytype=idle_prompt\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    assert_eq!(
        drain_question_confidence(&mut rx),
        None,
        "idle_prompt after the shell is already idle (a real Stop already fired) \
         must not badge awaiting at all — a genuinely idle session must not flash \
         'awaiting' through full task completion, not even briefly"
    );
}

/// Sibling of the test above: the same `notification_type=idle_prompt`
/// firing while the shell is still busy (no `Stop` yet — e.g. stuck on an
/// un-hooked plan/skill picker) must still surface, just non-confidently,
/// since it's the only awaiting signal available for that gap.
#[test]
fn notification_hook_idle_prompt_mid_turn_is_non_confident_through_process_chunk() {
    let sid = "test-notification-idle-prompt-mid-turn";
    let (state, silence) = notification_hook_test_session(sid, SHELL_BUSY);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Claude%20is%20waiting%20for%20your%20input\x1b\\\
         \x1b]7770;notifytype=idle_prompt\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    assert_eq!(
        drain_question_confidence(&mut rx),
        Some(false),
        "idle_prompt mid-turn (no Stop yet) must still surface, non-confidently"
    );
}

// ── wake_on_focus ───────────────────────────────────────────────

#[cfg(unix)]
#[test]
fn wake_on_focus_reports_an_unknown_session_and_still_consumes_a_stale_parked_entry() {
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .standby_sessions
        .insert("vanished".to_string(), 0);

    assert_eq!(wake_on_focus(&state, "vanished"), FocusWake::UnknownSession);
    assert!(
        !state.session_maps.standby_sessions.contains_key("vanished"),
        "a parked entry for a session that no longer exists is dropped, as wake_session does"
    );
    assert_eq!(
        wake_on_focus(&state, "never-existed"),
        FocusWake::UnknownSession
    );
}

#[cfg(unix)]
#[test]
fn wake_on_focus_on_a_live_session_that_is_not_parked_is_a_quiet_no_op() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "live", 24, 80);

    assert_eq!(wake_on_focus(&state, "live"), FocusWake::NotParked);
}

#[cfg(unix)]
#[test]
fn wake_on_focus_wakes_a_parked_live_session_by_its_pty_session_id() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "pty-uuid", 24, 80);
    assert_eq!(standby_session(&state, "pty-uuid"), Ok(true));
    assert!(state.session_maps.standby_sessions.contains_key("pty-uuid"));

    assert_eq!(wake_on_focus(&state, "pty-uuid"), FocusWake::Woken);
    assert!(!state.session_maps.standby_sessions.contains_key("pty-uuid"));
}

/// The regression behind tabs that never woke on click: the frontend sent the terminal-store id
/// ("term-6") where the backend wants the PTY session id, and the backend answered exactly as it
/// does for a session that is not parked — so the session stayed SIGSTOP'd with no trace.
#[cfg(unix)]
#[test]
fn wake_on_focus_with_a_terminal_id_leaves_the_real_session_parked_and_says_so() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "pty-uuid", 24, 80);
    assert_eq!(standby_session(&state, "pty-uuid"), Ok(true));

    assert_eq!(wake_on_focus(&state, "term-6"), FocusWake::UnknownSession);
    assert!(
        state.session_maps.standby_sessions.contains_key("pty-uuid"),
        "the parked session is untouched — and the caller is told the id was wrong"
    );

    // Leave nothing SIGSTOP'd behind.
    assert_eq!(wake_on_focus(&state, "pty-uuid"), FocusWake::Woken);
}

// ── standby must not hand the terminal back to the shell ────────

#[cfg(unix)]
fn foreground_group_of(state: &crate::state::AppState, sid: &str) -> Option<i32> {
    let entry = state.session_maps.sessions.get(sid)?;
    entry.lock().master.process_group_leader()
}

/// Polls for `wait_ms` and reports whether the terminal's foreground group EVER left `expected`:
/// the shell reclaims the terminal asynchronously, a moment after it sees its child stop.
#[cfg(unix)]
fn foreground_group_stays(
    state: &crate::state::AppState,
    sid: &str,
    expected: i32,
    wait_ms: u64,
) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms);
    while std::time::Instant::now() < deadline {
        if foreground_group_of(state, sid) != Some(expected) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

/// A real interactive, job-control bash in a PTY with `sleep 300` running as its foreground job —
/// the shape of an agent under a user's shell. (`ForegroundIdentityProbe` cannot stand in: its
/// `bash -c` parent never takes the terminal back from a stopped child.)
#[cfg(unix)]
struct InteractiveJob {
    sid: &'static str,
    shell_pid: i32,
    job_group: i32,
    shell_stopped: std::cell::Cell<bool>,
}

#[cfg(unix)]
impl InteractiveJob {
    fn start(state: &Arc<crate::state::AppState>, sid: &'static str) -> Self {
        use std::io::Write;
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("openpty");
        let mut cmd = CommandBuilder::new("/bin/bash");
        cmd.args(["--noprofile", "--norc", "-i"]);
        cmd.env("PS1", "$ ");
        let child = pair
            .slave
            .spawn_command(cmd)
            .expect("spawn interactive bash");
        let shell_pid = child.process_id().expect("shell pid") as i32;
        let master = pair.master;
        let mut writer = master.take_writer().expect("writer");
        // Drain the shell's output so it can never block on a full PTY buffer.
        let mut reader = master.try_clone_reader().expect("reader");
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while matches!(reader.read(&mut buf), Ok(n) if n > 0) {}
        });
        state.session_maps.sessions.insert(
            sid.to_string(),
            Mutex::new(PtySession {
                writer: Arc::new(Mutex::new(Box::new(std::io::sink()))),
                master,
                _child: child,
                paused: Arc::new(AtomicBool::new(false)),
                worktree: None,
                cwd: None,
                display_name: None,
                display_name_is_custom: false,
                display_name_from_spawn: false,
                is_remote: false,
                shell: "/bin/bash".to_string(),
                initial_cwd: None,
                launch_receipt: None,
            }),
        );
        // Start the job the way a user starts an agent, then wait until it owns the terminal.
        writer.write_all(b"sleep 300\n").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let job_group = loop {
            match foreground_group_of(state, sid) {
                Some(group) if group != shell_pid => break group,
                _ => {}
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the foreground job never took the terminal"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        Self {
            sid,
            shell_pid,
            job_group,
            shell_stopped: std::cell::Cell::new(false),
        }
    }

    /// Whether the shell process is stopped now (it is this process's child, so its stop/continue
    /// events can be read; each is reported once, hence the remembered state).
    fn shell_is_stopped(&self) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(150));
        loop {
            let mut status = 0;
            let reaped = unsafe {
                libc::waitpid(
                    self.shell_pid,
                    &mut status,
                    libc::WUNTRACED | libc::WCONTINUED | libc::WNOHANG,
                )
            };
            if reaped != self.shell_pid {
                return self.shell_stopped.get();
            }
            if libc::WIFSTOPPED(status) {
                self.shell_stopped.set(true);
            } else if libc::WIFCONTINUED(status) {
                self.shell_stopped.set(false);
            }
        }
    }

    /// The job must still own the terminal for 700 ms, so a shell that reclaims it asynchronously
    /// is caught.
    fn still_foreground(&self, state: &crate::state::AppState) -> bool {
        foreground_group_stays(state, self.sid, self.job_group, 700)
    }

    /// Leave nothing running or stopped behind, pass or fail: the job, then the shell itself, which
    /// is killed and reaped so the PTY reader thread sees EOF and exits.
    fn cleanup(&self, state: &crate::state::AppState) {
        unsafe {
            libc::kill(-self.job_group, libc::SIGKILL);
            libc::kill(-self.shell_pid, libc::SIGCONT);
        }
        if let Some((_, session)) = state.session_maps.sessions.remove(self.sid) {
            let mut session = session.into_inner();
            let _ = session._child.kill();
            let _ = session._child.wait();
        }
    }
}

/// Run `body`, then always clean the job up — even when an assertion inside it panics.
#[cfg(unix)]
fn with_interactive_job(
    sid: &'static str,
    body: impl FnOnce(&Arc<crate::state::AppState>, &InteractiveJob),
) {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let job = InteractiveJob::start(&state, sid);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(&state, &job)));
    job.cleanup(&state);
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}

/// An agent runs as a foreground job under an INTERACTIVE, job-control shell. SIGSTOP on its group
/// alone makes the shell (still its parent) report `suspended` and take the terminal back, so the
/// tab shows a bare prompt where the agent was and a later SIGCONT resumes it as a background job —
/// it looks killed. Standby therefore stops the shell with it and wakes the agent first, so the agent
/// is still the foreground job after both.
#[cfg(unix)]
#[test]
fn standby_and_wake_keep_a_foreground_job_in_the_foreground_under_an_interactive_shell() {
    with_interactive_job("standby-fg-job", |state, job| {
        assert_eq!(standby_session(state, job.sid), Ok(true));
        assert!(
            job.still_foreground(state),
            "the shell took the terminal back from the stopped job"
        );
        assert!(
            job.shell_is_stopped(),
            "the shell must be parked with its job"
        );
        assert_eq!(wake_session(state, job.sid), Ok(true));
        assert!(
            job.still_foreground(state),
            "the job was left as a background process after waking"
        );
        assert!(
            !job.shell_is_stopped(),
            "the shell was left frozen after waking"
        );
    });
}

/// The user-facing path: clicking a parked tab (`set_session_visible` → `wake_on_focus`).
#[cfg(unix)]
#[test]
fn focusing_a_parked_tab_keeps_its_foreground_job_in_the_foreground() {
    with_interactive_job("standby-focus-job", |state, job| {
        assert_eq!(standby_session(state, job.sid), Ok(true));

        apply_session_visibility(state, job.sid, true, true, "viewer", true);

        assert!(!state.session_maps.standby_sessions.contains_key(job.sid));
        assert!(
            job.still_foreground(state),
            "waking by focus left the job as a background process"
        );
        assert!(
            !job.shell_is_stopped(),
            "waking by focus left the shell frozen"
        );
    });
}

/// Setting the standby timeout to 0 wakes every parked session; that bulk path must not strand a
/// foreground agent either.
#[cfg(unix)]
#[test]
fn wake_all_standby_keeps_a_parked_foreground_job_in_the_foreground() {
    with_interactive_job("standby-wake-all-job", |state, job| {
        assert_eq!(standby_session(state, job.sid), Ok(true));

        assert_eq!(wake_all_standby(state), 1);

        assert!(
            job.still_foreground(state),
            "wake-all left the job as a background process"
        );
        assert!(!job.shell_is_stopped(), "wake-all left the shell frozen");
    });
}

#[cfg(unix)]
#[test]
fn standby_groups_names_the_shell_group_only_when_it_is_not_the_foreground() {
    // An idle shell: the foreground group IS the shell's group, so one signal covers it.
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "idle-prompt", 24, 80);
    let idle = {
        let entry = state.session_maps.sessions.get("idle-prompt").unwrap();
        standby_groups(&entry.lock()).unwrap()
    };
    assert_eq!(idle.shell, None);

    // A job under the shell: both groups, and they differ.
    with_interactive_job("standby-groups-job", |state, job| {
        let entry = state.session_maps.sessions.get(job.sid).unwrap();
        let groups = standby_groups(&entry.lock()).unwrap();
        assert_eq!(groups.foreground, job.job_group);
        assert_eq!(groups.shell, Some(job.shell_pid));
    });
}

#[cfg(unix)]
#[test]
fn standby_session_refuses_an_unknown_session_and_a_second_park() {
    let state = crate::state::tests_support::make_test_app_state();
    assert!(
        standby_session(&state, "nope")
            .unwrap_err()
            .contains("Session not found")
    );

    spawn_real_pty_session(&state, "once", 24, 80);
    assert_eq!(standby_session(&state, "once"), Ok(true));
    assert_eq!(
        standby_session(&state, "once"),
        Ok(false),
        "an already-parked session is not signalled twice"
    );
    assert_eq!(wake_session(&state, "once"), Ok(true));
}

/// A real child in its own process group, with a settled view of whether it is stopped.
#[cfg(unix)]
struct SleepGroup {
    child: std::process::Child,
    stopped: std::cell::Cell<bool>,
}

#[cfg(unix)]
impl SleepGroup {
    fn new() -> Self {
        use std::os::unix::process::CommandExt;
        Self {
            child: std::process::Command::new("/bin/sleep")
                .arg("300")
                // Never inherit the test runner's pipes: a child outliving the test would hold them.
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .process_group(0)
                .spawn()
                .expect("spawn sleep"),
            stopped: std::cell::Cell::new(false),
        }
    }

    fn pgid(&self) -> i32 {
        self.child.id() as i32
    }

    /// Whether the group's leader is stopped now. The kernel reports each stop/continue ONCE, so
    /// this replays every event queued since the last call on top of the remembered state —
    /// calling it twice must not forget a stop it already saw.
    fn is_stopped(&self) -> bool {
        std::thread::sleep(std::time::Duration::from_millis(150));
        loop {
            let mut status = 0;
            let reaped = unsafe {
                libc::waitpid(
                    self.pgid(),
                    &mut status,
                    libc::WUNTRACED | libc::WCONTINUED | libc::WNOHANG,
                )
            };
            if reaped != self.pgid() {
                return self.stopped.get();
            }
            if libc::WIFSTOPPED(status) {
                self.stopped.set(true);
            } else if libc::WIFCONTINUED(status) {
                self.stopped.set(false);
            }
        }
    }
}

#[cfg(unix)]
impl Drop for SleepGroup {
    fn drop(&mut self) {
        unsafe {
            libc::kill(-self.pgid(), libc::SIGKILL);
            libc::kill(-self.pgid(), libc::SIGCONT);
        }
        let _ = self.child.wait();
    }
}

/// A process-group id nothing is using: a child that has already been reaped.
#[cfg(unix)]
fn dead_group_id() -> i32 {
    let mut child = std::process::Command::new("/usr/bin/true")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn true");
    let pid = child.id() as i32;
    child.wait().unwrap();
    pid
}

#[cfg(unix)]
#[test]
fn stop_and_continue_groups_signal_both_groups() {
    let (shell, job) = (SleepGroup::new(), SleepGroup::new());
    let groups = StandbyGroups {
        foreground: job.pgid(),
        shell: Some(shell.pgid()),
    };

    stop_groups(&groups).unwrap();
    assert!(
        shell.is_stopped() && job.is_stopped(),
        "both groups must be stopped"
    );

    continue_groups(&groups).unwrap();
    assert!(
        !shell.is_stopped() && !job.is_stopped(),
        "both groups must be running again"
    );
}

#[cfg(unix)]
#[test]
fn stop_and_continue_groups_leave_other_groups_alone_when_there_is_no_separate_shell() {
    let (bystander, only) = (SleepGroup::new(), SleepGroup::new());
    let groups = StandbyGroups {
        foreground: only.pgid(),
        shell: None,
    };

    stop_groups(&groups).unwrap();
    assert!(only.is_stopped());
    assert!(
        !bystander.is_stopped(),
        "an unrelated group must not be touched"
    );

    continue_groups(&groups).unwrap();
    assert!(!only.is_stopped());
}

/// If the foreground stop fails after the shell was stopped, the shell must not stay frozen: nothing
/// would be parked yet, and the tab would hang with no way to wake it.
/// Records every signal instead of sending it, optionally failing one group.
#[cfg(unix)]
fn recording_signal(
    log: &std::cell::RefCell<Vec<(i32, i32)>>,
    fail_on: Option<(i32, i32)>,
) -> impl FnMut(i32, i32) -> std::io::Result<()> + '_ {
    move |pgid, signal| {
        log.borrow_mut().push((pgid, signal));
        if fail_on == Some((pgid, signal)) {
            Err(std::io::Error::from_raw_os_error(libc::ESRCH))
        } else {
            Ok(())
        }
    }
}

/// The order is the whole point and cannot be observed reliably through real processes (the shell
/// would have to run in the microseconds between two signals): stop the shell first so it cannot
/// react to its child stopping, wake the foreground group first so the shell never sees it stopped.
#[cfg(unix)]
#[test]
fn groups_are_stopped_shell_first_and_woken_foreground_first() {
    let groups = StandbyGroups {
        foreground: 200,
        shell: Some(100),
    };

    let log = std::cell::RefCell::new(Vec::new());
    stop_groups_with(&groups, &mut recording_signal(&log, None)).unwrap();
    assert_eq!(*log.borrow(), [(100, libc::SIGSTOP), (200, libc::SIGSTOP)]);

    let log = std::cell::RefCell::new(Vec::new());
    continue_groups_with(&groups, &mut recording_signal(&log, None)).unwrap();
    assert_eq!(*log.borrow(), [(200, libc::SIGCONT), (100, libc::SIGCONT)]);
}

#[cfg(unix)]
#[test]
fn a_session_with_one_group_is_signalled_once() {
    let groups = StandbyGroups {
        foreground: 200,
        shell: None,
    };
    let log = std::cell::RefCell::new(Vec::new());
    stop_groups_with(&groups, &mut recording_signal(&log, None)).unwrap();
    continue_groups_with(&groups, &mut recording_signal(&log, None)).unwrap();
    assert_eq!(*log.borrow(), [(200, libc::SIGSTOP), (200, libc::SIGCONT)]);
}

#[cfg(unix)]
#[test]
fn a_failed_foreground_stop_continues_the_shell_again_and_a_failed_continue_still_wakes_it() {
    let groups = StandbyGroups {
        foreground: 200,
        shell: Some(100),
    };

    let log = std::cell::RefCell::new(Vec::new());
    let err = stop_groups_with(
        &groups,
        &mut recording_signal(&log, Some((200, libc::SIGSTOP))),
    )
    .unwrap_err();
    assert!(err.contains("SIGSTOP failed"), "{err}");
    assert_eq!(
        *log.borrow(),
        [
            (100, libc::SIGSTOP),
            (200, libc::SIGSTOP),
            (100, libc::SIGCONT)
        ],
        "the shell is rolled back, not left frozen"
    );

    let log = std::cell::RefCell::new(Vec::new());
    let err = continue_groups_with(
        &groups,
        &mut recording_signal(&log, Some((200, libc::SIGCONT))),
    )
    .unwrap_err();
    assert!(err.contains("SIGCONT failed"), "{err}");
    assert_eq!(
        *log.borrow(),
        [(200, libc::SIGCONT), (100, libc::SIGCONT)],
        "the shell is still woken when the foreground continue fails"
    );

    let log = std::cell::RefCell::new(Vec::new());
    let err = stop_groups_with(
        &groups,
        &mut recording_signal(&log, Some((100, libc::SIGSTOP))),
    )
    .unwrap_err();
    assert!(err.contains("(shell)"), "{err}");
    assert_eq!(
        *log.borrow(),
        [(100, libc::SIGSTOP)],
        "nothing else is stopped when the shell cannot be"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_foreground_stop_rolls_the_shell_back() {
    let shell = SleepGroup::new();
    let groups = StandbyGroups {
        foreground: dead_group_id(),
        shell: Some(shell.pgid()),
    };

    let err = stop_groups(&groups).unwrap_err();

    assert!(err.contains("SIGSTOP failed"), "{err}");
    assert!(
        !shell.is_stopped(),
        "the shell was left frozen after the rollback"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_shell_stop_stops_nothing_and_reports_it() {
    let job = SleepGroup::new();
    let groups = StandbyGroups {
        foreground: job.pgid(),
        shell: Some(dead_group_id()),
    };

    let err = stop_groups(&groups).unwrap_err();

    assert!(err.contains("(shell)"), "{err}");
    assert!(
        !job.is_stopped(),
        "the foreground group must not be stopped without its shell"
    );
}

/// A foreground group that vanished while parked must not strand the shell: it is continued anyway
/// and the failure is still reported.
#[cfg(unix)]
#[test]
fn a_failed_foreground_continue_still_wakes_the_shell() {
    let shell = SleepGroup::new();
    unsafe { libc::kill(-shell.pgid(), libc::SIGSTOP) };
    assert!(shell.is_stopped());
    let groups = StandbyGroups {
        foreground: dead_group_id(),
        shell: Some(shell.pgid()),
    };

    let err = continue_groups(&groups).unwrap_err();

    assert!(err.contains("SIGCONT failed"), "{err}");
    assert!(!shell.is_stopped(), "the shell was left frozen");
}

// ── the standby checker, end to end ─────────────────────────────

/// A clock for `standby_tick`, far from zero so "idle for N ms" is a plain subtraction.
#[cfg(unix)]
const TICK_NOW_MS: u64 = 10_000_000_000;
#[cfg(unix)]
const FIVE_MINUTES_MS: u64 = 5 * 60_000;

/// Give an existing session every property the checker demands before it parks one — hidden,
/// settled, an idle shell, idle for `idle_for_ms` — and set the timeout to 5 minutes. Each test then
/// breaks exactly one of them.
#[cfg(unix)]
fn make_parkable(state: &crate::state::AppState, sid: &str, now_ms: u64, idle_for_ms: u64) {
    use std::sync::atomic::{AtomicU8, AtomicU64};
    state
        .session_maps
        .shell_states
        .insert(sid.to_string(), AtomicU8::new(SHELL_IDLE));
    state
        .session_maps
        .shell_state_since_ms
        .insert(sid.to_string(), AtomicU64::new(now_ms - idle_for_ms));
    let mut silence = SilenceState::new();
    silence.startup_settled = true;
    state
        .session_maps
        .silence_states
        .insert(sid.to_string(), Arc::new(Mutex::new(silence)));
    // Hidden: a viewer asserted it, then withdrew. A session nobody ever reported on counts as
    // visible, so this step is what makes it a candidate.
    crate::background_mode::hidden::set_visible(&state, sid, true, true);
    crate::background_mode::hidden::set_visible(&state, sid, false, true);
    state.config.write().standby_timeout_minutes = 5;
}

#[cfg(unix)]
fn is_parked(state: &crate::state::AppState, sid: &str) -> bool {
    state.session_maps.standby_sessions.contains_key(sid)
}

/// A live, plain-shell session that `standby_tick` WILL park unless the test breaks a condition.
#[cfg(unix)]
fn parkable_state(sid: &str) -> crate::state::AppState {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, sid, 24, 80);
    make_parkable(&state, sid, TICK_NOW_MS, FIVE_MINUTES_MS);
    state
}

#[cfg(unix)]
#[test]
fn the_checker_parks_a_hidden_settled_idle_session_once_it_has_been_idle_for_the_timeout() {
    let state = parkable_state("eligible");

    standby_tick(&state, TICK_NOW_MS);

    assert!(is_parked(&state, "eligible"));
    wake_all_standby(&state);
}

#[cfg(unix)]
#[test]
fn the_checker_waits_for_the_full_timeout() {
    let state = parkable_state("almost");
    make_parkable(&state, "almost", TICK_NOW_MS, FIVE_MINUTES_MS - 1);

    standby_tick(&state, TICK_NOW_MS);

    assert!(
        !is_parked(&state, "almost"),
        "one millisecond short of the timeout"
    );
    standby_tick(&state, TICK_NOW_MS + 1);
    assert!(
        is_parked(&state, "almost"),
        "and parked the moment it is reached"
    );
    wake_all_standby(&state);
}

#[cfg(unix)]
#[test]
fn the_checker_never_parks_a_session_someone_is_looking_at() {
    let state = parkable_state("watched");
    crate::background_mode::hidden::set_visible(&state, "watched", true, true);

    standby_tick(&state, TICK_NOW_MS);

    assert!(!is_parked(&state, "watched"));
}

#[cfg(unix)]
#[test]
fn the_checker_skips_a_session_whose_shell_is_not_idle() {
    let state = parkable_state("busy");
    state
        .session_maps
        .shell_states
        .get("busy")
        .unwrap()
        .store(SHELL_BUSY, Ordering::Release);

    standby_tick(&state, TICK_NOW_MS);

    assert!(!is_parked(&state, "busy"));
}

#[cfg(unix)]
#[test]
fn the_checker_skips_a_session_that_has_not_finished_starting_up() {
    let state = parkable_state("starting");
    state
        .session_maps
        .silence_states
        .get("starting")
        .unwrap()
        .lock()
        .startup_settled = false;

    standby_tick(&state, TICK_NOW_MS);

    assert!(!is_parked(&state, "starting"));
}

#[cfg(unix)]
#[test]
fn the_checker_does_not_park_an_agent_whose_idle_is_only_a_silence_guess() {
    let state = parkable_state("claude-guess");
    state.session_maps.session_states.insert(
        "claude-guess".to_string(),
        crate::state::SessionState {
            agent_type: Some("claude".into()),
            ..Default::default()
        },
    );

    standby_tick(&state, TICK_NOW_MS);
    assert!(
        !is_parked(&state, "claude-guess"),
        "a working agent that went quiet must not be SIGSTOPped"
    );

    // The same agent once idle is CONFIRMED (a Stop hook, or a stable ready screen) is parked.
    state
        .session_maps
        .silence_states
        .get("claude-guess")
        .unwrap()
        .lock()
        .confirm_idle();
    standby_tick(&state, TICK_NOW_MS);
    assert!(is_parked(&state, "claude-guess"));
    wake_all_standby(&state);
}

#[cfg(unix)]
#[test]
fn the_checker_does_not_park_a_session_with_background_work() {
    let state = parkable_state("bg");
    state.session_maps.session_states.insert(
        "bg".to_string(),
        crate::state::SessionState {
            agent_type: Some("codex".into()),
            background_work: true,
            ..Default::default()
        },
    );
    state
        .session_maps
        .silence_states
        .get("bg")
        .unwrap()
        .lock()
        .confirm_idle();

    standby_tick(&state, TICK_NOW_MS);

    assert!(!is_parked(&state, "bg"));
}

#[cfg(unix)]
#[test]
fn the_checker_does_not_signal_a_session_that_is_already_parked() {
    let state = parkable_state("twice");
    standby_tick(&state, TICK_NOW_MS);
    let parked_at = *state.session_maps.standby_sessions.get("twice").unwrap();

    standby_tick(&state, TICK_NOW_MS + 60_000);

    assert_eq!(
        *state.session_maps.standby_sessions.get("twice").unwrap(),
        parked_at,
        "a second tick must not re-park (re-stamp) an already parked session"
    );
    wake_all_standby(&state);
}

#[cfg(unix)]
#[test]
fn the_checker_parks_only_the_eligible_sessions_among_several() {
    let state = parkable_state("a-idle");
    spawn_real_pty_session(&state, "b-busy", 24, 80);
    make_parkable(&state, "b-busy", TICK_NOW_MS, FIVE_MINUTES_MS);
    state
        .session_maps
        .shell_states
        .get("b-busy")
        .unwrap()
        .store(SHELL_BUSY, Ordering::Release);
    spawn_real_pty_session(&state, "c-watched", 24, 80);
    make_parkable(&state, "c-watched", TICK_NOW_MS, FIVE_MINUTES_MS);
    crate::background_mode::hidden::set_visible(&state, "c-watched", true, true);

    standby_tick(&state, TICK_NOW_MS);

    assert!(is_parked(&state, "a-idle"));
    assert!(!is_parked(&state, "b-busy"));
    assert!(!is_parked(&state, "c-watched"));
    wake_all_standby(&state);
}

#[cfg(unix)]
#[test]
fn a_timeout_of_zero_disables_standby_and_wakes_whatever_is_parked() {
    let state = parkable_state("was-parked");
    standby_tick(&state, TICK_NOW_MS);
    assert!(is_parked(&state, "was-parked"));
    spawn_real_pty_session(&state, "would-park", 24, 80);
    make_parkable(&state, "would-park", TICK_NOW_MS, FIVE_MINUTES_MS);
    state.config.write().standby_timeout_minutes = 0;

    standby_tick(&state, TICK_NOW_MS);

    assert!(
        !is_parked(&state, "was-parked"),
        "disabling standby wakes what was parked"
    );
    assert!(
        !is_parked(&state, "would-park"),
        "and nothing new is parked"
    );
}

#[cfg(unix)]
#[test]
fn every_tick_prunes_visibility_entries_that_name_no_session_even_with_standby_disabled() {
    let state = parkable_state("real");
    state
        .session_maps
        .session_visibility
        .insert("term-6".to_string(), false);
    state.config.write().standby_timeout_minutes = 0;

    standby_tick(&state, TICK_NOW_MS);

    assert!(!state.session_maps.session_visibility.contains_key("term-6"));
    assert!(state.session_maps.session_visibility.contains_key("real"));
}

/// The whole story for a Claude-style tab: the checker parks it, it stays the foreground job (the
/// shell must not take the terminal back), and focusing the tab brings it back running.
#[cfg(unix)]
#[test]
fn the_checker_parks_a_foreground_job_without_the_shell_reclaiming_the_terminal_and_focus_wakes_it()
{
    with_interactive_job("checker-fg-job", |state, job| {
        make_parkable(state, job.sid, TICK_NOW_MS, FIVE_MINUTES_MS);

        standby_tick(state, TICK_NOW_MS);

        assert!(is_parked(state, job.sid));
        assert!(
            job.still_foreground(state),
            "the checker left the shell holding the terminal"
        );
        assert!(job.shell_is_stopped());

        apply_session_visibility(state, job.sid, true, true, "viewer", true);

        assert!(!is_parked(state, job.sid));
        assert!(job.still_foreground(state));
        assert!(!job.shell_is_stopped(), "focus left the shell frozen");
    });
}

/// The real timer loop, not just one tick: it must run `standby_tick` on its own. The first tick of
/// a tokio interval is immediate, so the session parks without waiting 30 seconds.
#[cfg(unix)]
#[tokio::test]
async fn the_spawned_checker_loop_parks_an_eligible_session_by_itself() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    spawn_real_pty_session(&state, "looped", 24, 80);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    make_parkable(&state, "looped", now_ms, FIVE_MINUTES_MS + 60_000);

    spawn_standby_checker(state.clone());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !is_parked(&state, "looped") {
        assert!(
            std::time::Instant::now() < deadline,
            "the checker loop never parked an eligible session"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    wake_all_standby(&state);
}

// ── callers that wake a parked session ──────────────────────────

/// `resume_pty` is the frontend's flow-control "buffer drained" call; it also wakes a session that
/// auto-standby parked, so output can flow again.
// `resume_pty_core` lives in the desktop-only `pty::commands`.
#[cfg(all(unix, feature = "desktop"))]
#[test]
fn resume_pty_clears_the_flow_control_pause_and_reports_an_unknown_session() {
    let state = crate::state::tests_support::make_test_app_state();
    assert!(
        resume_pty_core(&state, "nope")
            .unwrap_err()
            .contains("Session not found")
    );

    spawn_real_pty_session(&state, "flow", 24, 80);
    let paused = state
        .session_maps
        .sessions
        .get("flow")
        .unwrap()
        .lock()
        .paused
        .clone();
    paused.store(true, Ordering::Relaxed);

    resume_pty_core(&state, "flow").unwrap();

    assert!(
        !paused.load(Ordering::Relaxed),
        "the reader must be released"
    );
}

// `resume_pty_core` lives in the desktop-only `pty::commands`.
#[cfg(all(unix, feature = "desktop"))]
#[test]
fn resume_pty_wakes_a_parked_foreground_job_and_leaves_it_in_the_foreground() {
    with_interactive_job("resume-pty-job", |state, job| {
        assert_eq!(standby_session(state, job.sid), Ok(true));

        resume_pty_core(state, job.sid).unwrap();

        assert!(!state.session_maps.standby_sessions.contains_key(job.sid));
        assert!(
            job.still_foreground(state),
            "resume left the job as a background process"
        );
        assert!(!job.shell_is_stopped(), "resume left the shell frozen");
    });
}

/// A parent agent waiting on its children gets a lifecycle wake typed into its terminal. If auto-standby
/// had parked it, the wake must un-park it first, or the notice sits unread in a stopped process.
#[cfg(unix)]
#[test]
fn an_orchestrator_mail_wake_unparks_a_parked_parent() {
    let state = crate::state::tests_support::make_test_app_state();
    let parent_id = "parent-parked-for-mail";
    agent_session(&state, parent_id, SHELL_IDLE);
    let bytes = insert_recording_session(&state, parent_id);
    state.orchestrator_peers.insert(parent_id.to_string());
    state.agent_inbox.insert(
        parent_id.to_string(),
        std::collections::VecDeque::from([crate::state::AgentMessage {
            id: "peer-result".to_string(),
            from_tuic_session: "child".to_string(),
            from_name: "worker".to_string(),
            content: "child result".to_string(),
            timestamp: 1,
            delivered_via_channel: false,
            report: None,
        }]),
    );
    assert_eq!(standby_session(&state, parent_id), Ok(true));

    route_registered_orchestrator_mail(&state, parent_id, "peer-result", 1);

    assert!(
        !state.session_maps.standby_sessions.contains_key(parent_id),
        "the mail wake left the parent parked"
    );
    assert!(
        !bytes.lock().unwrap().is_empty(),
        "and the wake itself was typed into its terminal"
    );
}

// ── apply_session_visibility / prune_orphan_session_visibility ──

/// Teardown only reaps `session_visibility` entries of ids that WERE sessions, so an id that never
/// named one (the frontend used to send "term-6") would stay in the map for the whole process.
#[test]
fn apply_session_visibility_does_not_record_an_id_that_names_no_session() {
    let state = crate::state::tests_support::make_test_app_state();

    apply_session_visibility(&state, "term-6", true, true, "viewer", true);
    apply_session_visibility(&state, "term-6", true, true, "viewer", false);
    apply_session_visibility(&state, "term-6", false, true, "viewer", true);

    assert!(
        !state.session_maps.session_visibility.contains_key("term-6"),
        "a bogus id must not leave an entry behind"
    );
}

#[cfg(unix)]
#[test]
fn apply_session_visibility_records_and_clears_a_live_session() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "pty-uuid", 24, 80);

    apply_session_visibility(&state, "pty-uuid", true, true, "viewer", true);
    assert!(state.is_session_visible("pty-uuid"));
    assert!(
        state
            .session_maps
            .session_visibility
            .contains_key("pty-uuid")
    );

    apply_session_visibility(&state, "pty-uuid", false, true, "viewer", true);
    assert!(
        !state.is_session_visible("pty-uuid"),
        "hiding drops this viewer's assertion"
    );
}

#[cfg(unix)]
#[test]
fn apply_session_visibility_wakes_a_parked_live_session_but_not_on_a_keep_alive() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "pty-uuid", 24, 80);
    assert_eq!(standby_session(&state, "pty-uuid"), Ok(true));

    apply_session_visibility(&state, "pty-uuid", true, true, "viewer", false);
    assert!(
        state.session_maps.standby_sessions.contains_key("pty-uuid"),
        "a keep-alive must never SIGCONT a parked session"
    );

    apply_session_visibility(&state, "pty-uuid", true, true, "viewer", true);
    assert!(
        !state.session_maps.standby_sessions.contains_key("pty-uuid"),
        "a real focus wakes it"
    );
}

#[cfg(unix)]
#[test]
fn apply_session_visibility_for_an_unknown_id_consumes_a_stale_parked_entry_only_when_waking() {
    let state = crate::state::tests_support::make_test_app_state();
    state
        .session_maps
        .standby_sessions
        .insert("vanished".to_string(), 0);

    apply_session_visibility(&state, "vanished", true, true, "viewer", false);
    assert!(
        state.session_maps.standby_sessions.contains_key("vanished"),
        "a keep-alive leaves the entry alone"
    );

    apply_session_visibility(&state, "vanished", true, true, "viewer", true);
    assert!(!state.session_maps.standby_sessions.contains_key("vanished"));
}

#[cfg(unix)]
#[test]
fn prune_orphan_session_visibility_drops_ids_with_no_session_and_keeps_live_ones() {
    let state = crate::state::tests_support::make_test_app_state();
    spawn_real_pty_session(&state, "pty-uuid", 24, 80);
    apply_session_visibility(&state, "pty-uuid", true, true, "viewer", false);
    // What the old frontend left behind: ids that never named a session.
    for bogus in ["term-6", "term-11"] {
        state
            .session_maps
            .session_visibility
            .insert(bogus.to_string(), false);
    }

    assert_eq!(state.prune_orphan_session_visibility(), 2);

    assert!(
        state
            .session_maps
            .session_visibility
            .contains_key("pty-uuid")
    );
    assert!(!state.session_maps.session_visibility.contains_key("term-6"));
    assert!(
        !state
            .session_maps
            .session_visibility
            .contains_key("term-11")
    );
    assert_eq!(
        state.prune_orphan_session_visibility(),
        0,
        "a second pass finds nothing"
    );
}

/// A genuine blocking `notification_type` (`permission_prompt`) must stay
/// a confident question, classified deterministically off the type field
/// rather than by sniffing `message` wording.
#[test]
fn notification_hook_permission_prompt_stays_confident_through_process_chunk() {
    let sid = "test-notification-permission-prompt";
    let (state, silence) = notification_hook_test_session(sid, SHELL_BUSY);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Claude%20needs%20your%20permission%20to%20run%20this%20command\x1b\\\
         \x1b]7770;notifytype=permission_prompt\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    assert_eq!(
        drain_question_confidence(&mut rx),
        Some(true),
        "a real permission prompt must stay a confident question"
    );
}

/// A purely informational `notification_type` (`agent_completed` — a
/// background session finishing, not the agent asking anything) must
/// never badge awaiting at all, regardless of shell state.
#[test]
fn notification_hook_informational_type_never_badges_through_process_chunk() {
    let sid = "test-notification-informational-type";
    let (state, silence) = notification_hook_test_session(sid, SHELL_IDLE);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Background%20task%20finished\x1b\\\
         \x1b]7770;notifytype=agent_completed\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    assert_eq!(
        drain_question_confidence(&mut rx),
        None,
        "a purely informational notification_type must never badge awaiting"
    );
}

/// Stronger than the test above: an informational `notification_type`
/// must push NO `PtyParsed` event at all besides its own metadata scrape
/// — not a `Question`, not a `UserInput` clear, nothing that could
/// disturb an already-confident awaiting session sitting mid-block (e.g.
/// a real `AskUserQuestion` block, with a background session finishing
/// concurrently).
#[test]
fn notification_hook_informational_type_emits_no_awaiting_related_event_at_all() {
    let sid = "test-notification-informational-no-side-effect";
    let (state, silence) = notification_hook_test_session(sid, SHELL_BUSY);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Background%20task%20finished\x1b\\\
         \x1b]7770;notifytype=agent_completed\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    let mut other_types = Vec::new();
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt {
            let ty = parsed
                .get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if ty != "agent-metadata" {
                other_types.push(ty);
            }
        }
    }
    assert!(
        other_types.is_empty(),
        "an informational notification_type must emit nothing besides its own \
         metadata scrape — got: {other_types:?}"
    );
}

/// All confidences seen, in order — unlike `drain_question_confidence`
/// (which only keeps the last), this proves a batch of several
/// `Notification` fires in one chunk each got its OWN correctly paired
/// `notify`/`notifytype`, not a stale value left over from an earlier
/// fire in the same chunk.
fn drain_all_question_confidences(
    rx: &mut crate::app_event_bus::AppEventReceiver,
) -> Vec<Option<bool>> {
    let mut out = Vec::new();
    while let Ok(evt) = rx.try_recv() {
        if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt
            && parsed.get("type").and_then(|t| t.as_str()) == Some("question")
        {
            out.push(parsed.get("confident").and_then(|c| c.as_bool()));
        }
    }
    out
}

/// Two `Notification` fires batched into a single chunk (plausible if
/// Claude Code's own hook invocations land close enough together to
/// coalesce into one PTY read) must each classify off their OWN
/// `notify`/`notifytype` pair, not leak state across fires. Regression
/// guard for `pending_notify_message`/`pending_notification_type` being
/// simple `Option<String>` locals reused across the whole chunk's loop —
/// a `.take()` that ran at the wrong point, or an ordering assumption
/// that broke, would show up here as the second fire inheriting the
/// first's classification.
#[test]
fn two_notification_fires_in_one_chunk_classify_independently() {
    let sid = "test-notification-two-fires-one-chunk";
    let (state, silence) = notification_hook_test_session(sid, SHELL_BUSY);

    let mut cp = ChunkProcessor::new(None, None);
    let mut rx = state.event_bus.subscribe();

    let _ = cp.process_chunk(
        "\x1b]7770;notify=Claude%20needs%20your%20permission%20to%20run%20this%20command\x1b\\\
         \x1b]7770;notifytype=permission_prompt\x1b\\\
         \x1b]7770;state=awaiting\x1b\\\
         \x1b]7770;notify=Claude%20is%20waiting%20for%20your%20input\x1b\\\
         \x1b]7770;notifytype=idle_prompt\x1b\\\
         \x1b]7770;state=awaiting\x1b\\",
        &silence,
        sid,
        &state,
    );

    assert_eq!(
        drain_all_question_confidences(&mut rx),
        vec![Some(true), Some(false)],
        "each Notification fire in the batch must classify off its own paired \
         notify/notifytype, not a stale value from the previous fire in the same chunk"
    );
}

fn awaiting_prompts(events: &[ParsedEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            ParsedEvent::Question {
                prompt_text,
                confident: true,
            } => Some(prompt_text.clone()),
            _ => None,
        })
        .collect()
}

/// Every prompt the pipeline reported, whatever its confidence.
fn awaiting_prompts_any_confidence(events: &[ParsedEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            ParsedEvent::Question { prompt_text, .. } => Some(prompt_text.clone()),
            _ => None,
        })
        .collect()
}

// --- Awaiting RETRACTION -----------------------------------------------
//
// Why the fixtures above could not catch the stuck "question" badge: they
// replay bytes through the PARSERS and assert which events come out. The
// badge is not an event, it is `SessionState.awaiting_input` — and this
// failure was the ABSENCE of any event, so no capture can express it. The
// tests below close that gap by driving the real accumulator instead of
// the parser output: they assert the state a tab actually renders.

/// Wait for the event-bus accumulator to apply what we emitted. Polls
/// rather than sleeping a fixed amount so it neither flakes nor stalls.
async fn await_session<F: Fn(&crate::state::SessionState) -> bool>(
    state: &Arc<AppState>,
    session_id: &str,
    pred: F,
) -> bool {
    for _ in 0..200 {
        if state
            .session_maps
            .session_states
            .get(session_id)
            .is_some_and(|s| pred(&s))
        {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    false
}

fn accumulating_state(session_id: &str) -> Arc<AppState> {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    state.session_maps.session_states.insert(
        session_id.to_string(),
        crate::state::SessionState::default(),
    );
    crate::state::AppState::spawn_session_state_accumulator(state.clone());
    state
}

fn heuristic_question(session_id: &str, prompt: &str) -> crate::state::AppEvent {
    crate::state::AppEvent::PtyParsed {
        session_id: session_id.to_string(),
        parsed: serde_json::json!({
            "type": "question",
            "prompt_text": prompt,
            "confident": false,
        })
        .into(),
    }
}

/// A multi-question `AskUserQuestion` as Claude renders it: a tab bar of
/// sub-questions, the current one's title and options, and the Ink footer.
/// `answered` moves the ⊠ and swaps the body — everything except the footer.
fn askuserquestion_wizard_screen(answered: usize) -> Vec<String> {
    let tabs = ["CLI.md", "Exit codes", "Provider row"];
    let bar = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| format!("{} {t}", if i < answered { "⊠" } else { "□" }))
        .collect::<Vec<_>>()
        .join("  ");
    vec![
        format!("←  {bar}  ✓ Submit  →"),
        String::new(),
        format!("Sub-question {}: what should step 14 send?", answered + 1),
        String::new(),
        format!("› 1. Option A for {}", tabs[answered.min(2)]),
        format!("  2. Option B for {}", tabs[answered.min(2)]),
        "  3. Type something.".to_string(),
        String::new(),
        "Enter to select · Tab/Arrow keys to navigate · Esc to cancel".to_string(),
    ]
}

// --- is_cc_tool_call_header tests ---

// ── cleanup_session ─────────────────────────────────────────────


// ── ChunkProcessor::check_pending_planfiles ─────────────────────

// ── wake_session ────────────────────────────────────────────────

// --- Chunk-path characterization ---------------------------------------
//
// The chunk path is a refactor target: cutoff placement, snapshot reuse,
// lock coalescing and clone removal must all be observationally silent.
// These tests pin what a session actually sees — the emitted `PtyParsed`
// payloads, the shell state and the awaiting badge — for a real capture
// replayed through the real `process_chunk`, so a regression shows up as a
// diff in the recorded trace rather than as a subtle live-session bug.

/// Everything a refactor of `process_chunk` is allowed to leave unchanged.
#[derive(Debug, PartialEq)]
struct ChunkTrace {
    /// One entry per chunk: the parsed-event payloads it emitted, in order.
    per_chunk_events: Vec<Vec<serde_json::Value>>,
    /// Shell state after the last chunk.
    shell_state: Option<u8>,
    /// Non-event side effects the chunk path writes directly.
    last_question_text: Option<String>,
    last_choice_prompt_sig: Option<String>,
    terminal_mode_fullscreen: bool,
    /// Bytes the ring buffer accumulated (proves the passthrough is intact).
    ring_len: usize,
}

/// Build the exact set of per-session maps `process_chunk` touches.
fn chunk_trace_state(sid: &str) -> (Arc<AppState>, Arc<Mutex<SilenceState>>) {
    let (state, silence) =
        chunk_state_with_geometry(sid, 41, 128, 2000, OUTPUT_RING_BUFFER_CAPACITY);
    state
        .session_maps
        .session_states
        .insert(sid.to_string(), crate::state::SessionState::default());
    (state, silence)
}

/// Replay a capture's OUTPUT records through the production `process_chunk`,
/// preserving the original chunk boundaries, and record everything observable.
fn trace_capture_through_process_chunk(bytes: &[u8], agent_type: Option<&str>) -> ChunkTrace {
    let sid = "chunk-trace";
    let (state, silence) = chunk_trace_state(sid);
    if let Some(agent) = agent_type
        && let Some(mut entry) = state.session_maps.session_states.get_mut(sid)
    {
        entry.agent_type = Some(agent.into());
    }
    let mut rx = state.event_bus.subscribe();
    let mut cp = ChunkProcessor::new(None, None);
    let mut utf8_buf = Utf8ReadBuffer::new();
    let mut esc_buf = EscapeAwareBuffer::new();
    let mut per_chunk_events = Vec::new();

    for record in crate::pty_capture::decode(bytes).expect("valid capture") {
        if record.direction != crate::pty_capture::CaptureDirection::Output {
            continue;
        }
        let utf8_data = utf8_buf.push(&record.data);
        let esc_data = esc_buf.push(&utf8_data);
        let _ = cp.process_chunk(&esc_data, &silence, sid, state.as_ref());
        // Drain per chunk: the bus holds 256 messages and a long capture
        // would otherwise lag and silently drop the evidence.
        let mut this_chunk = Vec::new();
        while let Ok(evt) = rx.try_recv() {
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = evt {
                this_chunk.push((*parsed).clone());
            }
        }
        per_chunk_events.push(this_chunk);
    }

    ChunkTrace {
        per_chunk_events,
        shell_state: state
            .session_maps
            .shell_states
            .get(sid)
            .map(|a| a.load(std::sync::atomic::Ordering::Acquire)),
        last_question_text: cp.last_question_text.clone(),
        last_choice_prompt_sig: cp.last_choice_prompt_sig.clone(),
        terminal_mode_fullscreen: cp.terminal_mode.is_fullscreen(),
        ring_len: state
            .session_maps
            .output_buffers
            .get(sid)
            .map(|r| r.lock().len())
            .unwrap_or(0),
    }
}

fn replay_ego_slash_menu(name: &str, expected: &[&str], final_commands: &[&str]) {
    use crate::pty_capture::CaptureDirection::{Input, Output};
    let capture =
        crate::pty_capture::decode_capture(&agent_prompt_fixture(name)).expect("real ego capture");
    let (rows, cols) = capture.geometry.expect("capture geometry");
    let sid = "ego-slash-filter";
    let (state, silence) = chunk_trace_state(sid);
    install_test_grid(&state, sid, rows, cols, 2000);
    let mut events = state.event_bus.subscribe();
    let mut processor = ChunkProcessor::new(None, None);
    let mut draft = String::new();
    let mut checked = Vec::new();
    for record in capture.records {
        if record.direction == Input && !record.data.starts_with(b"\x1b") {
            // Inspect the settled output before the next recorded user edit.
            let items = state
                .session_maps
                .session_states
                .get(sid)
                .unwrap()
                .slash_menu_items
                .clone()
                .unwrap_or_default();
            match draft.as_str() {
                "/" if record.data == b"g" => {
                    assert!(items.iter().any(|item| item.command == "/help"));
                    checked.push("broad");
                }
                "/g" | "/go" | "/goa" if !record.data.contains(&0x7f) => {
                    assert_eq!(
                        items
                            .iter()
                            .map(|item| item.command.as_str())
                            .collect::<Vec<_>>(),
                        ["/goal"],
                        "draft {draft}"
                    );
                    checked.push("single");
                }
                "/goal" => {
                    assert!(
                        items.is_empty(),
                        "exact command must retract the previous menu"
                    );
                    checked.push("exact");
                }
                "/gz" => {
                    assert!(
                        items.is_empty(),
                        "zero matches must retract the single result"
                    );
                    checked.push("zero");
                }
                "/zz" => {
                    assert!(
                        items.is_empty(),
                        "unmatched text must not restore an old menu"
                    );
                    checked.push("unmatched");
                }
                _ => {}
            }
            for byte in record.data {
                match byte {
                    0x7f => {
                        draft.pop();
                    }
                    0x15 => draft.clear(),
                    _ => draft.push(char::from(byte)),
                }
            }
            state
                .session_maps
                .slash_mode
                .insert(sid.into(), AtomicBool::new(draft.starts_with('/')));
        } else if record.direction == Output {
            processor.process_chunk(
                &String::from_utf8_lossy(&record.data),
                &silence,
                sid,
                &state,
            );
            while let Ok(event) = events.try_recv() {
                crate::state::tests_support::apply_replay_event(&state, &event);
            }
        }
    }
    assert_eq!(checked, expected);
    let items = state
        .session_maps
        .session_states
        .get(sid)
        .unwrap()
        .slash_menu_items
        .clone()
        .unwrap_or_default();
    assert_eq!(
        items
            .iter()
            .map(|item| item.command.as_str())
            .collect::<Vec<_>>(),
        final_commands
    );
}

#[cfg(not(windows))]
#[test]
fn collect_process_stats_includes_tuicommander_itself() {
    let state = crate::state::tests_support::make_test_app_state();
    let stats = collect_process_stats(&state);
    let own = std::process::id();
    assert!(
        stats
            .iter()
            .any(|s| s.session_id.is_none() && s.pid == own && s.name == "TUICommander"),
        "TUIC's own process must appear with no session id"
    );
}

#[cfg(test)]
mod grid_subscriber_tests {
    use super::*;

    /// F28. The frame ticker used to take the vt lock and run a full
    /// `serialize_dirty_rows` on every dirty tick, and only then discover in
    /// `send_grid_frame` that there was no channel and no watch receiver to hand
    /// the bytes to. A session whose tab is closed but whose PTY still runs — an
    /// agent working in an unmounted pane — paid a whole encode per tick for
    /// nothing. This is the check that now runs first, so it has to agree
    /// exactly with what `send_grid_frame` treats as a consumer.

    #[test]
    fn nobody_is_subscribed_to_a_session_with_neither_channel_nor_watch() {
        let state = crate::state::tests_support::make_test_app_state();
        assert!(!grid_has_subscriber(&state, "s1"));
    }

    #[test]
    fn a_watch_whose_receivers_have_all_gone_is_not_a_subscriber() {
        let state = crate::state::tests_support::make_test_app_state();
        // The sender outlives its clients: a browser tab that closed leaves the
        // entry behind. Counting the entry rather than its receivers would keep
        // every such session serializing forever.
        state
            .grid
            .watch
            .insert("s1".to_string(), crate::grid_watch::new_grid_watch());
        assert!(!grid_has_subscriber(&state, "s1"));
    }

    #[test]
    fn a_live_watch_receiver_is_a_subscriber() {
        let state = crate::state::tests_support::make_test_app_state();
        let tx = crate::grid_watch::new_grid_watch();
        let rx = tx.subscribe();
        state.grid.watch.insert("s1".to_string(), tx);

        assert!(grid_has_subscriber(&state, "s1"));

        drop(rx);
        assert!(
            !grid_has_subscriber(&state, "s1"),
            "the last receiver going away must close the session again"
        );
    }

    #[test]
    fn one_session_having_a_subscriber_says_nothing_about_another() {
        let state = crate::state::tests_support::make_test_app_state();
        let tx = crate::grid_watch::new_grid_watch();
        let _rx = tx.subscribe();
        state.grid.watch.insert("watched".to_string(), tx);

        assert!(grid_has_subscriber(&state, "watched"));
        assert!(!grid_has_subscriber(&state, "unwatched"));
    }
}

#[cfg(test)]
mod vt_read_tests {
    use super::*;

    // Grid reads take the VT mutex, and the PTY reader holds that same mutex
    // through a whole `serialize_dirty_rows`. Waiting for it inline in the IPC
    // handler — the macOS main thread — freezes the WebView for the length of
    // someone else's serialize. `vt_read` is the one door they all go through.

    #[tokio::test]
    async fn a_read_against_a_live_session_returns_the_buffers_answer() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        state.grid.vt_log_buffers.insert(
            "s1".to_string(),
            parking_lot::Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );

        let lines = vt_read(&state, "s1".to_string(), |vt| vt.grid_screen_lines())
            .await
            .unwrap();

        assert_eq!(lines, 24);
    }

    // A tab can be closed while a hover or a selection read is in flight. That
    // is not an error to surface — the caller gets the empty answer it would
    // have got from an empty grid.
    #[tokio::test]
    async fn a_read_against_a_session_that_is_gone_is_the_default() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());

        let text: String = vt_read(&state, "nope".to_string(), |vt| vt.grid_get_cursor_line())
            .await
            .unwrap();

        assert_eq!(text, "");
    }

    // The lock is taken inside the closure, on the pool thread. If it were taken
    // before the hop, the caller would wait for it on the thread it is trying to
    // keep free — so two reads must be able to overlap without deadlocking.
    #[tokio::test]
    async fn two_reads_on_the_same_session_do_not_deadlock() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        state.grid.vt_log_buffers.insert(
            "s1".to_string(),
            parking_lot::Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );

        let (a, b) = tokio::join!(
            vt_read(&state, "s1".to_string(), |vt| vt.grid_total_lines()),
            vt_read(&state, "s1".to_string(), |vt| vt.grid_total_lines()),
        );

        assert_eq!(a.unwrap(), b.unwrap());
    }

    // The point of the whole change: the closure — and therefore the wait for
    // the vt mutex — must not run on the thread that called the command. This
    // is the assertion that fails if someone "simplifies" the helper back into
    // a direct lock.
    #[tokio::test]
    async fn the_read_does_not_run_on_the_calling_thread() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        state.grid.vt_log_buffers.insert(
            "s1".to_string(),
            parking_lot::Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
        let caller = std::thread::current().id();

        let worker = vt_try_read(&state, "s1".to_string(), |_| std::thread::current().id())
            .await
            .unwrap();

        assert_ne!(worker, Some(caller));
        assert!(worker.is_some());
    }

    // `vt_try_read` keeps the distinction the HTTP routes answer 404 with;
    // `vt_read` is the same call with the miss folded into the default.
    #[tokio::test]
    async fn a_missing_session_is_none_rather_than_an_error() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());

        let seen = vt_try_read(&state, "nope".to_string(), |vt| vt.grid_screen_lines())
            .await
            .unwrap();

        assert_eq!(seen, None);
    }
}

#[cfg(test)]
mod grid_mutation_threading_tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context, Waker};

    // A grid mutation that waits for the vt mutex on the thread that called it
    // stalls the macOS main thread for as long as the reader holds that mutex,
    // which under an output flood has no bound.

    fn grid_session(
        state: &Arc<AppState>,
    ) -> tokio::sync::watch::Receiver<crate::grid_watch::GridWatchFrame> {
        state.grid.vt_log_buffers.insert(
            "s1".to_string(),
            Mutex::new(crate::state::VtLogBuffer::new(24, 80, 1000)),
        );
        let tx = crate::grid_watch::new_grid_watch();
        let rx = tx.subscribe();
        state.grid.watch.insert("s1".to_string(), tx);
        rx
    }

    /// Poll `call` once on a fresh caller thread while this thread holds the
    /// session's vt lock, then release it and let the call finish. Returns
    /// whether the first poll came back before the lock was released, and the
    /// call's result.
    fn first_poll_under_held_lock<F, Fut>(state: &Arc<AppState>, call: F) -> (bool, Fut::Output)
    where
        F: FnOnce(Arc<AppState>) -> Fut + Send + 'static,
        Fut: Future + Send + 'static,
        Fut::Output: Send + 'static,
    {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        let vt = state.grid.vt_log_buffers.get("s1").unwrap();
        let held = vt.lock();
        let (polled_tx, polled_rx) = std::sync::mpsc::channel();
        let caller_state = Arc::clone(state);
        let caller = std::thread::spawn(move || {
            let mut call = Box::pin(call(caller_state));
            let first = {
                let _runtime = handle.enter();
                call.as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            };
            polled_tx.send(first).unwrap();
            handle.block_on(call)
        });
        // Outer hang bound only: a correct call returns from its first poll at
        // once, a blocking one never does while the lock is held.
        let returned = polled_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_ok();
        drop(held);
        drop(vt);
        let output = caller.join().unwrap();
        (returned, output)
    }

    // Catches: `terminal_request_frame` taking the vt lock inline on the caller.
    #[test]
    fn request_frame_does_not_block_the_caller_while_vt_is_held() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state);
        rx.mark_unchanged();
        let (returned, result) = first_poll_under_held_lock(&state, |state| async move {
            grid_full_frame(&state, "s1".to_string()).await
        });
        assert!(returned, "the caller waited for the vt lock");
        assert_eq!(result, Ok(true));
        assert!(
            rx.has_changed().unwrap(),
            "the full frame must be published once the lock is released"
        );
    }

    // Catches: `terminal_scroll` taking the vt lock inline on the caller.
    #[test]
    fn scroll_does_not_block_the_caller_while_vt_is_held() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let _rx = grid_session(&state);
        let (returned, result) = first_poll_under_held_lock(&state, |state| async move {
            grid_scroll(&state, "s1".to_string(), 1).await
        });
        assert!(returned, "the caller waited for the vt lock");
        assert_eq!(result, Ok(true));
    }

    // Catches: a missing session reported as a grid the route answers 200 for.
    #[tokio::test]
    async fn grid_mutations_on_a_missing_session_report_no_grid() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        assert_eq!(grid_full_frame(&state, "nope".to_string()).await, Ok(false));
        assert_eq!(grid_scroll(&state, "nope".to_string(), 1).await, Ok(false));
    }
}

#[cfg(all(test, unix))]
mod standby_tests {
    use super::*;

    /// timeout=0 must wake ALL parked sessions. Entries with no live session
    /// (the "killed between listing and wake" case) must not panic — each is
    /// removed from the map before wake_session errors on the missing session.
    #[test]
    fn wake_all_standby_clears_every_parked_session() {
        let state = crate::state::tests_support::make_test_app_state();
        state
            .session_maps
            .standby_sessions
            .insert("gone-1".to_string(), 111);
        state
            .session_maps
            .standby_sessions
            .insert("gone-2".to_string(), 222);
        state
            .session_maps
            .standby_sessions
            .insert("gone-3".to_string(), 333);

        let attempted = wake_all_standby(&state);

        assert_eq!(attempted, 3, "wake attempted for every parked session");
        assert!(
            state.session_maps.standby_sessions.is_empty(),
            "standby map must be empty after wake-all even when the sessions are gone"
        );
    }

    /// Empty standby map is a no-op — no panic, nothing to wake.
    #[test]
    fn wake_all_standby_empty_is_noop() {
        let state = crate::state::tests_support::make_test_app_state();
        assert_eq!(wake_all_standby(&state), 0);
        assert!(state.session_maps.standby_sessions.is_empty());
    }

    /// After a timeout=0 wake-all, standby can re-arm normally when the user
    /// sets a positive timeout again — wake_all_standby sets no persistent
    /// "disabled" flag, it only clears the current standby set.
    #[test]
    fn wake_all_standby_leaves_map_ready_to_rearm() {
        let state = crate::state::tests_support::make_test_app_state();
        state
            .session_maps
            .standby_sessions
            .insert("gone-1".to_string(), 111);
        wake_all_standby(&state);
        assert!(state.session_maps.standby_sessions.is_empty());

        // Re-arming (as the checker would on the next tick with timeout>0) works.
        state
            .session_maps
            .standby_sessions
            .insert("re-armed".to_string(), 444);
        assert_eq!(state.session_maps.standby_sessions.len(), 1);
    }
}

#[cfg(test)]
mod normalize_path_tests {
    use super::normalize_path;
    use std::path::Path;

    #[test]
    fn resolves_parent_segments() {
        let p = normalize_path(Path::new("/a/b/../../c/d"));
        assert_eq!(p, Path::new("/c/d"));
    }

    #[test]
    fn resolves_worktree_relative_plan() {
        let p = normalize_path(Path::new(
            "/home/user/repo__wt/feat/../../repo/plans/foo.md",
        ));
        assert_eq!(p, Path::new("/home/user/repo/plans/foo.md"));
    }

    #[test]
    fn strips_dot_segments() {
        let p = normalize_path(Path::new("/a/./b/./c"));
        assert_eq!(p, Path::new("/a/b/c"));
    }

    #[test]
    fn preserves_clean_path() {
        let p = normalize_path(Path::new("/home/user/plans/bar.md"));
        assert_eq!(p, Path::new("/home/user/plans/bar.md"));
    }
}

#[cfg(test)]
mod grid_delivery_tests {
    use super::*;
    use crate::grid_gate::GridGate;
    use crate::grid_watch::new_grid_watch;

    // --- Frame ordering (670-b9a2) ---
    //
    // Every producer serializes under the vt lock and calls `send_grid_frame`
    // after releasing it, so two of them can reach the transport in the opposite
    // order. The frames are DELTAS whose damage was consumed when they were cut,
    // so the older one carries rows the newer one does not have: painting it last
    // reverts those rows and nothing ever sends them again. The resize path makes
    // it visible — it cuts a FULL frame, and a full frame landing after a delta is
    // the "blank after zoom" the resize flush exists to prevent.
    //
    // These tests inject the reordering directly rather than racing two threads
    // for it: a race that happens to come out in order proves nothing, and one
    // that comes out reversed proves it only on the run where it did.

    /// A session as the spawn paths leave it: a vt buffer, a grid watch and the
    /// ticker's dirty flag. Returns a live watch receiver — without one the watch
    /// has no subscribers and `send_grid_frame` hands it nothing.
    fn grid_session(
        state: &Arc<AppState>,
        session_id: &str,
    ) -> tokio::sync::watch::Receiver<crate::grid_watch::GridWatchFrame> {
        install_test_grid(state, session_id, 24, 80, 1000);
        state.grid.frame_dirty.insert(
            session_id.to_string(),
            Arc::new(crate::pty::frame_priority::FrameDirty::new(false)),
        );
        let tx = new_grid_watch();
        let rx = tx.subscribe();
        state.grid.watch.insert(session_id.to_string(), tx);
        rx
    }

    /// Feed the grid and cut the frame that carries what just changed, exactly as
    /// a producer does inside its own vt critical section.
    fn cut_frame(
        state: &Arc<AppState>,
        session_id: &str,
        text: &str,
    ) -> crate::grid_gate::GridFrame {
        let vt = state
            .grid
            .vt_log_buffers
            .get(session_id)
            .expect("session exists");
        let mut vt = vt.lock();
        vt.process(text.as_bytes());
        vt.serialize_dirty_rows()
    }

    /// Rows a frame carries, off the `row_count` header field.
    fn row_count(frame: &[u8]) -> u16 {
        u16::from_le_bytes([frame[0], frame[1]])
    }

    #[test]
    fn a_frame_that_lost_the_ordering_race_does_not_repaint_the_newer_screen() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let rx = grid_session(&state, "reorder");

        // Two producers, cut in this order under the vt lock.
        let older = cut_frame(&state, "reorder", "first\r\n");
        let newer = cut_frame(&state, "reorder", "second\r\n");
        assert!(!older.is_empty() && !newer.is_empty());

        // Both released the lock before sending, and they arrive reversed.
        send_grid_frame(&state, "reorder", newer.clone());
        send_grid_frame(&state, "reorder", older);

        assert_eq!(
            rx.borrow().frame,
            newer.bytes,
            "a frame cut earlier painted over the newer screen"
        );
    }

    #[test]
    fn the_rows_a_dropped_frame_carried_come_back_as_a_full_repaint() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let _rx = grid_session(&state, "repaint");

        let older = cut_frame(&state, "repaint", "first\r\n");
        let newer = cut_frame(&state, "repaint", "second\r\n");
        send_grid_frame(&state, "repaint", newer);
        send_grid_frame(&state, "repaint", older);

        // Dropping the loser silently is not an option: both frames consumed the
        // damage that produced them, so the rows in the dropped one reach nobody
        // unless the grid is damaged again.
        assert!(
            state
                .grid
                .frame_dirty
                .get("repaint")
                .expect("flag exists")
                .load(Ordering::Relaxed),
            "the repair has to be armed or the dropped rows are lost for good"
        );
        let repaint = {
            let vt = state
                .grid
                .vt_log_buffers
                .get("repaint")
                .expect("session exists");
            let mut vt = vt.lock();
            vt.serialize_dirty_rows()
        };
        assert_eq!(
            row_count(&repaint.bytes),
            24,
            "the repair must be a whole screen — a delta cannot name rows nobody tracked"
        );
    }

    #[test]
    fn frames_arriving_in_the_order_they_were_cut_are_all_delivered() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state, "in-order");

        let first = cut_frame(&state, "in-order", "first\r\n");
        send_grid_frame(&state, "in-order", first.clone());
        assert_eq!(rx.borrow_and_update().frame, first.bytes);

        let second = cut_frame(&state, "in-order", "second\r\n");
        send_grid_frame(&state, "in-order", second.clone());
        assert_eq!(rx.borrow_and_update().frame, second.bytes);

        // The ordering check must not cost a repaint on the path every frame
        // takes: only a genuine reversal may arm one.
        assert!(
            !state
                .grid
                .frame_dirty
                .get("in-order")
                .expect("flag exists")
                .load(Ordering::Relaxed),
            "the ordinary path armed a full repaint it does not need"
        );
    }

    // --- A stalled WebView must not starve the browser (670-b9a2) ---
    //
    // `GridGate` belongs to the desktop IPC channel: it counts frames sent
    // against frames the WebView reported painting. The ticker used to check it
    // before serializing anything, so a WebView blocked on its own main thread
    // stopped the frames going to browser/PWA clients — a different transport,
    // with its own flow control, that had not fallen behind at all.

    /// A reader that keeps the session alive until the test releases it, then
    /// reports EOF so the reader and ticker threads shut down normally.
    struct StopOnFlag(Arc<AtomicBool>);

    impl Read for StopOnFlag {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            while !self.0.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(0)
        }
    }

    /// Start the frame ticker for a session that already has a vt buffer and a
    /// grid watch. Returns the stop flag — set it to tear the threads down.
    fn start_ticker(state: &Arc<AppState>, session_id: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        spawn_reader_thread(
            Box::new(StopOnFlag(stop.clone())),
            Arc::new(AtomicBool::new(false)),
            session_id.to_string(),
            state.clone(),
            None,
        );
        stop
    }

    /// Outer bound only: it answers "did the ticker ever publish", nothing about
    /// how fast. The ticker runs on a 16 ms interval, so any real delivery is
    /// three orders of magnitude inside this; a timeout means no frame was ever
    /// serialized, which is the defect itself.
    const TICKER_LIVENESS_BOUND: std::time::Duration = std::time::Duration::from_secs(10);

    /// Keep the grid changing and the ticker armed, the way a live PTY reader
    /// does. Returns a handle that stops the feed when the test drops it.
    fn feed_continuously(state: &Arc<AppState>, session_id: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let feeder_stop = stop.clone();
        let feeder_state = state.clone();
        let feeder_sid = session_id.to_string();
        std::thread::spawn(move || {
            let mut n = 0u32;
            while !feeder_stop.load(Ordering::Relaxed) {
                if let Some(vt) = feeder_state.grid.vt_log_buffers.get(&feeder_sid) {
                    vt.lock().process(format!("line {n}\r\n").as_bytes());
                }
                if let Some(dirty) = feeder_state.grid.frame_dirty.get(&feeder_sid) {
                    dirty.store(true, Ordering::Relaxed);
                }
                n += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        stop
    }

    struct ChunkReader(std::sync::mpsc::Receiver<Vec<u8>>);
    impl Read for ChunkReader {
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            match self.0.recv() {
                Ok(chunk) => {
                    bytes[..chunk.len()].copy_from_slice(&chunk);
                    Ok(chunk.len())
                }
                Err(_) => Ok(0),
            }
        }
    }
    fn carries_echo(bytes: &[u8]) -> bool {
        frame_carries(bytes, '⑤')
    }
    fn frame_carries(bytes: &[u8], wanted: char) -> bool {
        if bytes.len() < 26 {
            return false;
        }
        let rows = u16::from_le_bytes([bytes[0], bytes[1]]);
        let mut at = 26usize;
        for _ in 0..rows {
            let flagged = u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]);
            at += 4;
            if flagged & 0x4000 != 0 {
                at += 2;
            }
            for _ in 0..(flagged & 0x3fff) {
                let codepoint = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
                if codepoint == wanted as u32 {
                    return true;
                }
                at += 11;
            }
        }
        false
    }

    /// Wait until a frame published to the browser watch carries `wanted`.
    async fn watch_frame_carries(
        rx: &mut tokio::sync::watch::Receiver<crate::grid_watch::GridWatchFrame>,
        wanted: char,
    ) -> bool {
        tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
            while !frame_carries(&rx.borrow_and_update().frame, wanted) {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await
        .is_ok()
    }

    /// Catches: the ticker publishing "no synchronized update" after it
    /// released the vt lock, over the reader's report of an update it opened in
    /// between. Nothing probes the deadline again, so with no further PTY bytes
    /// the second update's rows never reach a frame.
    #[tokio::test(flavor = "current_thread")]
    async fn a_sync_update_opened_during_a_timeout_flush_still_times_out() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "sync-reopened-during-timeout-flush";
        let mut rx = grid_session(&state, sid);
        let (tx, reader) = std::sync::mpsc::channel();
        let reopen = tx.clone();
        let seam_state = state.clone();
        super::ordering_seams::arm(
            super::ordering_seams::Point::SyncTimeoutFlushed,
            sid,
            move || {
                reopen.send("\x1b[?2026h⑦".as_bytes().to_vec()).unwrap();
                // The reader publishes its flag under the vt lock, so seeing the
                // update open through that lock means the flag store is done.
                let deadline = std::time::Instant::now() + TICKER_LIVENESS_BOUND;
                while !seam_state
                    .grid
                    .vt_log_buffers
                    .get(sid)
                    .is_some_and(|vt| vt.lock().is_sync_update_active())
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            },
        );
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.into(),
            state.clone(),
            None,
        );
        // An update whose ESU never comes: only the ticker's deadline ends it.
        tx.send("\x1b[?2026h⑤".as_bytes().to_vec()).unwrap();

        assert!(
            watch_frame_carries(&mut rx, '⑦').await,
            "the update opened during the timeout flush never reached a frame"
        );
        drop(tx);
    }

    /// Catches: the ticker cutting its final frame before the reader applied
    /// the bytes `flush_eof` still held. A process that exits mid-character
    /// leaves a U+FFFD that no frame ever carries.
    #[tokio::test(flavor = "current_thread")]
    async fn the_final_frame_carries_the_bytes_held_at_eof() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "final-frame-after-eof-tail";
        let rx = grid_session(&state, sid);
        let seam_state = state.clone();
        super::ordering_seams::arm(
            super::ordering_seams::Point::ReaderStopped,
            sid,
            move || {
                // Let the ticker finish its teardown before the reader goes on.
                let deadline = std::time::Instant::now() + TICKER_LIVENESS_BOUND;
                while seam_state.grid.frame_dirty.contains_key(sid)
                    && std::time::Instant::now() < deadline
                {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            },
        );
        let (tx, reader) = std::sync::mpsc::channel();
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.into(),
            state.clone(),
            None,
        );
        // The first two bytes of '⑤': the UTF-8 buffer holds them until EOF.
        tx.send(b"x\xe2\x91".to_vec()).unwrap();
        drop(tx);

        let torn_down = tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
            loop {
                let tail_applied = state.grid.vt_log_buffers.get(sid).is_some_and(|vt| {
                    vt.lock()
                        .read_rows_in_range(0, 24)
                        .join("\n")
                        .contains('\u{FFFD}')
                });
                if tail_applied && !state.grid.frame_dirty.contains_key(sid) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        })
        .await;
        assert!(torn_down.is_ok(), "reader and ticker did not finish");
        // The latest watch value is not the proof: the cursor cell is damaged on
        // every cut, so when a regular tick already carried the tail, the
        // teardown frame carries only the cursor. The proof is that no damage
        // for the tail is left on the grid after the ticker is gone.
        assert!(rx.borrow().seq > 0, "no frame was published");
        let undelivered = state
            .grid
            .vt_log_buffers
            .get(sid)
            .expect("the session grid outlives the reader")
            .lock()
            .serialize_dirty_rows()
            .bytes;
        assert!(
            !frame_carries(&undelivered, '\u{FFFD}'),
            "the character flushed at EOF never left in a frame"
        );
    }

    /// Catches: an ordinary desktop receipt manufacturing cursor damage and
    /// keeping an otherwise silent terminal in sustained-output throttling.
    #[cfg(feature = "desktop")]
    #[tokio::test(flavor = "current_thread")]
    async fn desktop_receipts_do_not_generate_output() {
        for missed in [false, true] {
            let state = Arc::new(crate::state::tests_support::make_test_app_state());
            let sid = "receipt-is-not-damage";
            let _rx = grid_session(&state, sid);
            let (gate, frames) = subscribe_a_frozen_webview(&state, sid);
            let (tx, reader) = std::sync::mpsc::channel();
            spawn_reader_thread(
                Box::new(ChunkReader(reader)),
                Arc::new(AtomicBool::new(false)),
                sid.into(),
                state.clone(),
                None,
            );
            tx.send(b"first".to_vec()).unwrap();
            let observed = tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
                while frames.lock().is_empty() {
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                if missed {
                    // Another real producer cuts damage while the desktop is
                    // closed; the browser receives it, so desktop owes one repair.
                    let frame = cut_frame(&state, sid, "missed while gated");
                    send_grid_frame(&state, sid, frame);
                }
                commands::ack_terminal_frame_core(&state, sid, gate.epoch(), 1, None);
                if missed {
                    while frames.lock().len() < 2 {
                        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                    }
                    commands::ack_terminal_frame_core(&state, sid, gate.epoch(), 2, None);
                }
                // This quiet interval is the behavior: a receipt must not produce
                // even one new frame, regardless of the ticker's scheduling phase.
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                let quiet_count = frames.lock().len();
                tx.send("⑤".as_bytes().to_vec()).unwrap();
                loop {
                    if frames.lock().iter().any(|frame| carries_echo(frame)) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
                quiet_count
            })
            .await;
            drop(tx);
            assert_eq!(
                observed.expect("real output did not reach the channel"),
                if missed { 2 } else { 1 },
                "desktop receipt or repair generated another frame without PTY output (missed={missed})"
            );
        }
    }

    /// Catches: retiring a paused tick's dirty hint, then depending on an ACK
    /// to invent damage before a late real receipt can release retained output.
    #[cfg(feature = "desktop")]
    #[tokio::test(flavor = "current_thread")]
    async fn paused_desktop_retains_reader_output_until_late_receipt() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "paused-retained-output";
        let rx = grid_session(&state, sid);
        let (gate, frames) = subscribe_a_frozen_webview(&state, sid);
        drop(rx);
        state.grid.watch.remove(sid);
        for _ in 0..3 {
            let frame = cut_frame(&state, sid, "unreceived");
            send_grid_frame(&state, sid, frame);
            gate.abandon();
        }
        assert!(gate.is_paused());
        let (tx, reader) = std::sync::mpsc::channel();
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.into(),
            state.clone(),
            None,
        );
        tx.send("⑤".as_bytes().to_vec()).unwrap();
        let observed = tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
            loop {
                let applied = state
                    .grid
                    .vt_log_buffers
                    .get(sid)
                    .unwrap()
                    .lock()
                    .read_rows_in_range(0, 24)
                    .join("\n")
                    .contains('⑤');
                if applied {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            let before = frames.lock().len();
            commands::ack_terminal_frame_core(&state, sid, gate.epoch(), 3, None);
            loop {
                if frames.lock().iter().any(|frame| carries_echo(frame)) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            before
        })
        .await;
        drop(tx);
        assert_eq!(
            observed.expect("late receipt lost retained reader output"),
            3,
            "paused desktop received output before a real receipt"
        );
    }

    /// Catches: the ticker rate policy deferring ready input behind the 33/50ms
    /// floor or ignoring its wake between periodic ticks. Use explicit instants:
    /// wall time also includes reader, ticker and watch-task scheduling on CI.
    #[test]
    fn input_echo_reaches_grid_before_animation_floor() {
        use frame_priority::{FrameSend, frame_send};
        let priority = frame_priority::InputFramePriority::default();
        let submitted = std::time::Instant::now();
        priority.arm(submitted);
        priority.applied(priority.generation(), submitted);
        let now = submitted + std::time::Duration::from_millis(8);
        let request = priority.request(now, Some(submitted)).unwrap();
        assert_eq!(request.ready_at, now);
        for typing in [false, true] {
            let floor = grid_send_min_interval_ms(typing, 10);
            let floor_pending = now.duration_since(submitted).as_millis() < floor as u128;
            assert!(floor_pending, "the test must exercise an active rate floor");
            for periodic in [false, true] {
                assert_ne!(
                    frame_send(false, floor_pending, periodic, Some(request), now),
                    FrameSend::Wait,
                    "ready echo was deferred: typing={typing}, periodic={periodic}"
                );
                assert_eq!(
                    frame_send(false, floor_pending, periodic, None, now),
                    FrameSend::Wait
                );
            }
        }
        // Spurious wakes cannot accelerate bulk output, while a normal tick
        // without a pending floor and a protocol expiry must still publish.
        assert_eq!(frame_send(false, false, false, None, now), FrameSend::Wait);
        assert_ne!(frame_send(false, false, true, None, now), FrameSend::Wait);
        assert_ne!(frame_send(true, true, false, None, now), FrameSend::Wait);
    }

    /// Catches: the real reader/ticker losing input echo during sustained output.
    /// The deterministic policy test above owns the floor; this owns delivery.
    #[tokio::test(flavor = "current_thread")]
    async fn reader_input_echo_reaches_grid_during_sustained_output() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "input-priority-echo";
        let mut rx = grid_session(&state, sid);
        let (tx, reader) = std::sync::mpsc::channel();
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.to_string(),
            state.clone(),
            None,
        );
        let stop_feed = feed_continuously(&state, sid);
        let observed = tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
            // Warm through ten actual publications. This guarantees the ticker
            // has crossed six dirty ticks; setup speed is not the assertion.
            for _ in 0..10 {
                rx.changed().await.unwrap();
                rx.borrow_and_update();
            }
            // The last publication just reset last_sent. Submit a controlled
            // PTY chunk through the real reader, not by setting grid damage.
            stamp_input_ms(&state, sid);
            tx.send("⑤".as_bytes().to_vec()).unwrap();
            loop {
                rx.changed().await.unwrap();
                if carries_echo(&rx.borrow_and_update().frame) {
                    break;
                }
            }
        })
        .await;
        stop_feed.store(true, Ordering::Relaxed);
        drop(tx); // EOF stops the owned reader/ticker even when the assertion fails.
        observed.expect("the real reader/ticker never delivered the echo");
    }

    /// Catches: a fast echo arriving before arming, or post-write bookkeeping
    /// replacing its already-applied generation. Exercises both write adapters.
    #[cfg(all(unix, feature = "desktop"))]
    #[tokio::test]
    async fn input_priority_is_armed_before_desktop_and_http_writes() {
        struct ImmediateOutput(Arc<frame_priority::InputFramePriority>);
        impl Write for ImmediateOutput {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                let generation = self.0.generation();
                assert_ne!(generation, 0, "PTY write preceded priority arming");
                self.0.applied(generation, std::time::Instant::now());
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        for desktop in [true, false] {
            let state = Arc::new(crate::state::tests_support::make_test_app_state());
            let sid = "fast-input-arming";
            let priority = Arc::new(frame_priority::InputFramePriority::default());
            state
                .grid
                .input_frame_priority
                .insert(sid.into(), priority.clone());
            insert_session_with_writer(
                &state,
                sid,
                Box::new(ImmediateOutput(priority.clone())),
                TtyMode::Raw,
            );
            if desktop {
                write_pty_parts_off_thread(state.clone(), sid.into(), vec!["x".into()])
                    .await
                    .unwrap();
            } else {
                crate::mcp_http::session::write_pty_input_parts(&state, sid, &["x"]).unwrap();
            }
            let retained = priority.request(std::time::Instant::now(), None).is_some();
            close_pty_core(&state, sid, false);
            assert!(retained, "post-write bookkeeping erased the fast echo hint");
        }
    }

    /// Catches: an input-priority wake flushing DEC-2026 content before ESU.
    #[tokio::test(flavor = "current_thread")]
    async fn input_priority_preserves_synchronized_output_until_esu() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "input-priority-sync";
        let mut rx = grid_session(&state, sid);
        let (tx, reader) = std::sync::mpsc::channel();
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.to_string(),
            state.clone(),
            None,
        );
        stamp_input_ms(&state, sid);
        tx.send("\x1b[?2026h⑤".as_bytes().to_vec()).unwrap();
        // Shorter than the protocol's 150ms safety timeout: no ESU was sent.
        let premature = tokio::time::timeout(std::time::Duration::from_millis(60), async {
            loop {
                rx.changed().await.unwrap();
                if carries_echo(&rx.borrow_and_update().frame) {
                    break;
                }
            }
        })
        .await
        .is_ok();
        tx.send(b"\x1b[?2026l".to_vec()).unwrap();
        let completed = tokio::time::timeout(TICKER_LIVENESS_BOUND, async {
            loop {
                rx.changed().await.unwrap();
                if carries_echo(&rx.borrow_and_update().frame) {
                    break;
                }
            }
        })
        .await;
        drop(tx);
        assert!(
            !premature,
            "input priority exposed a partial synchronized update"
        );
        completed.expect("ESU did not release synchronized content");
    }

    /// Catches: input priority bypassing the desktop receipt gate.
    #[cfg(feature = "desktop")]
    #[tokio::test(flavor = "current_thread")]
    async fn input_priority_cannot_open_a_stalled_desktop_gate() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "input-priority-gate";
        let rx = grid_session(&state, sid);
        let (gate, received) = subscribe_a_frozen_webview(&state, sid);
        let initial = cut_frame(&state, sid, "initial");
        send_grid_frame(&state, sid, initial);
        drop(rx);
        state.grid.watch.remove(sid); // Desktop is the sole subscriber.
        assert!(!gate.is_open());
        let (tx, reader) = std::sync::mpsc::channel();
        spawn_reader_thread(
            Box::new(ChunkReader(reader)),
            Arc::new(AtomicBool::new(false)),
            sid.to_string(),
            state.clone(),
            None,
        );
        stamp_input_ms(&state, sid);
        tx.send("⑤".as_bytes().to_vec()).unwrap();
        let applied = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let applied = state
                    .grid
                    .vt_log_buffers
                    .get(sid)
                    .unwrap()
                    .lock()
                    .read_rows_in_range(0, 24)
                    .join("\n")
                    .contains('⑤');
                if applied {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await;
        // Observe gate behavior only after the controlled reader has applied the echo.
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        let frames = received.lock().len();
        drop(tx);
        applied.expect("the controlled reader did not apply the input echo");
        assert_eq!(
            frames, 1,
            "priority sent through an unacknowledged desktop frame"
        );
    }

    /// Every frame a subscriber was handed, in the order it was handed them.
    #[cfg(feature = "desktop")]
    type RecordedFrames = Arc<Mutex<Vec<Vec<u8>>>>;

    /// A desktop subscriber that records every frame it is handed and acks none —
    /// a WebView whose JS thread is blocked.
    ///
    /// Real, not a stand-in: registering the channel makes the production path
    /// mark the gate sent, so the gate closes the way it closes in the app rather
    /// than being pinned closed by the test, and the recording is what actually
    /// left Rust for that channel.
    #[cfg(feature = "desktop")]
    fn subscribe_a_frozen_webview(
        state: &Arc<AppState>,
        session_id: &str,
    ) -> (Arc<GridGate>, RecordedFrames) {
        let gate = Arc::new(GridGate::new());
        state
            .grid
            .gates
            .insert(session_id.to_string(), gate.clone());
        let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = received.clone();
        state.grid.channels.insert(
            session_id.to_string(),
            crate::state::DesktopGridChannel {
                channel: tauri::ipc::Channel::new(move |body| {
                    if let tauri::ipc::InvokeResponseBody::Raw(bytes) = body {
                        sink.lock().push(bytes);
                    }
                    Ok(())
                }),
                webview_label: "main".to_string(),
                epoch: gate.epoch(),
                visible: AtomicBool::new(true),
            },
        );
        (gate, received)
    }

    /// Catches a deep copy into the watch when desktop also receives the frame.
    #[cfg(feature = "desktop")]
    #[test]
    fn desktop_and_watch_keep_frame_order_and_watch_keeps_producer_allocation() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "desktop-watch-shared-frame";
        let mut watch = grid_session(&state, sid);
        let (gate, desktop) = subscribe_a_frozen_webview(&state, sid);
        let mut seq = watch.borrow_and_update().seq;

        let first = cut_frame(&state, sid, "first");
        let second = cut_frame(&state, sid, "\r\nsecond");
        assert!(first.order < second.order);
        assert_ne!(first.bytes, second.bytes);
        let mut watch_kept_allocation = [false; 2];
        for (index, frame) in [first, second].into_iter().enumerate() {
            let order = frame.order;
            let producer_ptr = frame.bytes.as_ptr();
            let expected = frame.bytes.clone();
            send_grid_frame(&state, sid, frame);

            assert!(watch.has_changed().unwrap());
            seq += 1;
            {
                let watched = watch.borrow_and_update();
                let received = desktop.lock();
                assert_eq!((watched.order, watched.seq), (order, seq));
                assert_eq!(watched.frame.as_ref(), expected.as_slice());
                assert_eq!(received.len(), index + 1);
                assert_eq!(received[index], expected);

                let watch_ptr = watched.frame.as_ptr();
                let desktop_ptr = received[index].as_ptr();
                watch_kept_allocation[index] = watch_ptr == producer_ptr;
                // Report the desktop copy without making it a requirement.
                println!(
                    "frame {index}: watch shares producer={}, desktop shares producer={}, desktop shares watch={}",
                    watch_kept_allocation[index],
                    desktop_ptr == producer_ptr,
                    desktop_ptr == watch_ptr,
                );
            }
            assert!(gate.ack(gate.epoch(), (index + 1) as u64));
        }

        assert_eq!(watch_kept_allocation, [true, true]);
    }

    /// How long the browser is watched for while the desktop never acks.
    ///
    /// This bound IS the subject: the question is not whether a frame ever
    /// arrives, it is at what rate. Stopping the ticker on a closed gate does not
    /// silence the browser forever — the ticker gives the outstanding frame up
    /// after `MAX_IN_FLIGHT_MS` (500 ms) and the next tick sends one, which the
    /// frozen WebView immediately closes the gate with again. So the browser was
    /// throttled from the 16 ms tick to roughly 2 frames a second, and every third
    /// give-up adds a 1 s pause. Measured over this window: 3 frames on that
    /// path, 33 at the tick rate.
    const BROWSER_FEED_WINDOW: std::time::Duration = std::time::Duration::from_millis(1200);

    /// Between the two: twice what the give-up path produced in
    /// `BROWSER_FEED_WINDOW`, a fifth of what the tick rate produced. Sized for
    /// the gap, not for the expected value, so a machine five times slower than
    /// this one still passes.
    const BROWSER_FRAMES_EXPECTED: u64 = 6;

    /// Catches a paused desktop suppressing the independent WS stream.
    #[cfg(feature = "desktop")]
    #[test]
    fn paused_desktop_keeps_browser_damage() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state, "paused-desktop");
        let (gate, received) = subscribe_a_frozen_webview(&state, "paused-desktop");
        for _ in 0..3 {
            gate.mark_sent();
            gate.abandon();
        }
        let frame = cut_frame(&state, "paused-desktop", "browser text");
        send_grid_frame(&state, "paused-desktop", frame);
        assert!(row_count(&rx.borrow_and_update().frame) > 0);
        assert!(received.lock().is_empty());
    }

    /// Catches a hidden terminal's bell being trapped in the grid frame stream.
    #[cfg(feature = "desktop")]
    #[test]
    fn hidden_desktop_bell_reaches_session_event_bus_without_frames() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let _rx = grid_session(&state, "hidden-bell");
        let (_gate, received) = subscribe_a_frozen_webview(&state, "hidden-bell");
        state
            .grid
            .channels
            .get("hidden-bell")
            .unwrap()
            .visible
            .store(false, Ordering::Relaxed);
        let mut events = state.event_bus.subscribe();
        let silence = Arc::new(Mutex::new(SilenceState::new()));
        let mut processor = ChunkProcessor::new(None, None);
        processor.process_chunk("\x07", &silence, "hidden-bell", &state);
        let mut bell = false;
        while let Ok(event) = events.try_recv() {
            if matches!(event, crate::state::AppEvent::PtyBell { session_id } if session_id == "hidden-bell")
            {
                bell = true;
            }
        }
        assert!(
            bell,
            "background bell was not emitted without frame serialization"
        );
        assert!(received.lock().is_empty());
    }

    /// Catches desktop channel admission ignoring hidden viewport state.
    #[cfg(feature = "desktop")]
    #[test]
    fn hidden_desktop_emits_no_frames_and_show_restores_grid_and_scroll() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state, "hidden-desktop");
        let (_gate, received) = subscribe_a_frozen_webview(&state, "hidden-desktop");
        state
            .grid
            .channels
            .get("hidden-desktop")
            .unwrap()
            .visible
            .store(false, Ordering::Relaxed);
        assert!(!desktop_grid_visible(&state, "hidden-desktop"));
        use std::fmt::Write;
        let mut output = String::new();
        for i in 0..40 {
            write!(output, "line {i}\r\n").unwrap();
        }
        let frame = cut_frame(&state, "hidden-desktop", &output);
        send_grid_frame(&state, "hidden-desktop", frame);
        assert!(
            received.lock().is_empty(),
            "hidden desktop received grid bytes"
        );
        assert!(
            row_count(&rx.borrow_and_update().frame) > 0,
            "browser must remain live"
        );
        let expected = {
            let vt = state.grid.vt_log_buffers.get("hidden-desktop").unwrap();
            let mut vt = vt.lock();
            vt.grid_scroll_to_offset(5);
            vt.serialize_full_frame()
        };
        state
            .grid
            .channels
            .get("hidden-desktop")
            .unwrap()
            .visible
            .store(true, Ordering::Relaxed);
        let full = {
            let vt = state.grid.vt_log_buffers.get("hidden-desktop").unwrap();
            let mut vt = vt.lock();
            vt.grid_force_full_damage();
            vt.serialize_dirty_rows()
        };
        send_grid_frame(&state, "hidden-desktop", full);
        assert_eq!(
            received.lock().last().unwrap(),
            &expected,
            "show changed grid or scroll position"
        );
        assert_eq!(u32::from_le_bytes(expected[7..11].try_into().unwrap()), 5);
    }

    /// Catches: synchronous session discovery blocking input and unrelated frame
    /// consumers on the transport thread while a busy terminal keeps redrawing.
    /// The FIFO supplies controlled filesystem backpressure, not agent output.
    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn slow_session_discovery_does_not_stall_input_echo_or_other_frames() {
        use std::io::{Read, Write};
        use std::os::unix::ffi::OsStrExt;
        use std::time::{Duration, Instant};
        use tower::ServiceExt;

        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let _busy_rx = grid_session(&state, "redrawing-agent");
        let mut other_rx = grid_session(&state, "other-terminal");
        let stop_busy = start_ticker(&state, "redrawing-agent");
        let stop_other = start_ticker(&state, "other-terminal");
        let feed_busy = feed_continuously(&state, "redrawing-agent");
        let feed_other = feed_continuously(&state, "other-terminal");
        other_rx.changed().await.unwrap();

        // A real kernel PTY with its slave retained: the line discipline echoes
        // input without a shell, executable scan, or invented application reply.
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let (echo_tx, echo_rx) = tokio::sync::oneshot::channel();
        let echo_thread = std::thread::spawn(move || {
            let mut byte = [0];
            let result = reader.read_exact(&mut byte).map(|()| byte);
            let _ = echo_tx.send(result);
        });

        let dir = tempfile::tempdir_in(crate::test_support::test_temp_root()).unwrap();
        let session_dir = dir
            .path()
            .join("sessions/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        std::fs::create_dir_all(&session_dir).unwrap();
        let lease = session_dir.join("lease");
        let c_path = std::ffi::CString::new(lease.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let (opened_tx, opened_rx) = tokio::sync::oneshot::channel();
        let lease_thread = std::thread::spawn(move || {
            // open() returns only when production discovery reaches this lease.
            let file = std::fs::OpenOptions::new().write(true).open(lease).unwrap();
            let _ = opened_tx.send(Instant::now());
            std::thread::sleep(Duration::from_millis(800));
            drop(file);
        });
        let request = axum::http::Request::builder()
            .method("POST")
            .uri("/agent/discover-session")
            .header("content-type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({
                    "agentType": "ego", "cwd": dir.path(), "claimedIds": [],
                    "agentPid": u32::MAX,
                    "envOverrides": { "EGO_HOME": dir.path() }
                })
                .to_string(),
            ))
            .unwrap();
        let router = crate::mcp_http::build_router(state.clone(), false, true);
        let discovery = tokio::spawn(async move { router.oneshot(request).await.unwrap() });
        let blocked_at = opened_rx.await.expect("discovery must reach the lease");
        other_rx.borrow_and_update();
        let (echo, next_frame) = tokio::join!(
            async {
                run_bounded_pty_input(move || writer.write_all(b"x").map_err(|e| e.to_string()))
                    .await
                    .unwrap();
                let bytes = echo_rx.await.unwrap().unwrap();
                (bytes, blocked_at.elapsed())
            },
            async {
                other_rx.changed().await.unwrap();
                blocked_at.elapsed()
            }
        );
        let response = discovery.await.unwrap();
        for stop in [stop_busy, stop_other, feed_busy, feed_other] {
            stop.store(true, Ordering::Relaxed);
        }
        lease_thread.join().unwrap();
        echo_thread.join().unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&body[..], b"null", "no match must retain the wire response");
        assert_eq!(echo.0, *b"x", "kernel did not echo the submitted byte");
        // This is a transport-service bound, NOT native keyboard-to-paint timing.
        assert!(
            echo.1 < Duration::from_millis(200),
            "input echo waited {:?} behind discovery",
            echo.1
        );
        assert!(
            next_frame < Duration::from_millis(200),
            "other session frame waited {next_frame:?} behind discovery"
        );
    }

    #[cfg(feature = "desktop")]
    #[tokio::test(flavor = "current_thread", start_paused = false)]
    async fn a_stalled_desktop_gate_does_not_stop_the_browser_frames() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state, "stalled-webview");
        let (gate, _received) = subscribe_a_frozen_webview(&state, "stalled-webview");

        let stop = start_ticker(&state, "stalled-webview");
        // `spawn_reader_thread` installs the dirty flag the ticker reads, so the
        // feed can only start once the threads are up.
        let stop_feed = feed_continuously(&state, "stalled-webview");

        let first_seq = rx.borrow_and_update().seq;
        tokio::time::sleep(BROWSER_FEED_WINDOW).await;
        let frames = rx.borrow_and_update().seq - first_seq;

        stop_feed.store(true, Ordering::Relaxed);
        stop.store(true, Ordering::Relaxed);

        assert!(
            !gate.is_open(),
            "the WebView under test has to still be behind, or nothing was throttling"
        );
        assert!(
            frames >= BROWSER_FRAMES_EXPECTED,
            "the browser got {frames} frames in {BROWSER_FEED_WINDOW:?} while the desktop \
             gate was closed; a stalled WebView is still throttling a transport that \
             never fell behind"
        );
    }

    #[cfg(feature = "desktop")]
    #[tokio::test(flavor = "current_thread", start_paused = false)]
    async fn the_desktop_is_owed_a_full_frame_after_it_catches_up() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut rx = grid_session(&state, "caught-up");
        let (gate, received) = subscribe_a_frozen_webview(&state, "caught-up");

        // The WebView has caught up, but frames went out to the WebSocket
        // subscribers while it was behind: those rows left the shared damage
        // without ever reaching its channel, so a delta now would land on a row
        // map with holes in it.
        gate.note_missed();
        assert!(
            gate.is_open(),
            "the debt is only repayable once it catches up"
        );

        // Drain the first frame a fresh grid always owes — it has no previous
        // viewport to diff against, so it is full by construction and would say
        // nothing about the repair below.
        let _ = cut_frame(&state, "caught-up", "already painted\r\n");

        let stop = start_ticker(&state, "caught-up");
        {
            let vt = state
                .grid
                .vt_log_buffers
                .get("caught-up")
                .expect("session exists");
            vt.lock().process(b"one more line\r\n");
        }
        state
            .grid
            .frame_dirty
            .get("caught-up")
            .expect("the ticker owns this flag")
            .store(true, Ordering::Relaxed);

        let delivered = tokio::time::timeout(TICKER_LIVENESS_BOUND, rx.changed()).await;
        stop.store(true, Ordering::Relaxed);
        delivered
            .expect("the frame ticker never took a tick")
            .expect("the watch sender outlives the test");

        // Assert on the FIRST frame the channel got, not the last: the WebView
        // stays frozen, so every later tick finds the gate shut again and the
        // count keeps moving after the assertion is made.
        let first = received
            .lock()
            .first()
            .cloned()
            .expect("the desktop channel got nothing at all");
        assert_eq!(
            row_count(&first),
            24,
            "the desktop's first frame after the gap has to be the whole screen — \
             a delta would paint onto rows it never received"
        );
        // The repair is private to that channel: it consumes no damage, so what
        // the browser got on the same tick is still the ordinary delta.
        assert!(
            row_count(&rx.borrow_and_update().frame) < 24,
            "repairing the desktop must not cost the browser a full frame"
        );
    }
}

// ---------------------------------------------------------------------
// Critic tests for #1312-3ba6: the live-prompt window widened from 3 to 4 rows
// is shared with agy, and the paste-placeholder probe reads 8 bottom rows.
// ---------------------------------------------------------------------

#[test]
fn agy_quote_four_rows_above_the_bottom_is_not_a_ready_prompt() {
    // catches: the widened 4-row window lets a markdown quote in history read
    // as the live agy composer, flipping a working agent to Ready.
    let screen: Vec<String> = ["> quoted user prose", "output a", "output b", "output c"]
        .iter()
        .map(|s| s.to_string())
        .collect();

    assert_eq!(
        detect_agy_screen_activity(&screen),
        AgentScreenActivity::Unknown
    );
}

#[test]
fn codex_old_prompt_four_rows_above_the_bottom_is_not_ready() {
    // catches: a submitted `›` row in history, with no live composer, read as Ready.
    let screen: Vec<String> = ["› earlier prompt", "• Ran ls", "  file_a", "  file_b"]
        .iter()
        .map(|s| s.to_string())
        .collect();

    assert_ne!(
        detect_codex_screen_activity(&screen),
        AgentScreenActivity::Ready
    );
}

fn codex_state_showing(sid: &str, lines: &[&str]) -> crate::state::AppState {
    let state = crate::state::tests_support::make_test_app_state();
    agent_session(&state, sid, SHELL_IDLE);
    set_test_agent(&state, sid, "codex");
    let mut vt = VtLogBuffer::new(24, 100, 2000);
    vt.process(lines.join("\r\n").as_bytes());
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    state
}

#[test]
fn placeholder_in_transcript_history_does_not_trigger_a_retry_enter() {
    // catches: a stale `[Pasted Content` in an already-submitted transcript row
    // within the bottom 8 rows makes composer_retains_text true for an EMPTY
    // composer, so a second Enter is sent for a turn that was already submitted.
    let state = codex_state_showing(
        "crit-history-placeholder",
        &[
            "› [Pasted Content 1967 chars]",
            "",
            "• Ran cargo test",
            "  ok",
            "",
            "› ",
            "",
            "  gpt-5 · ~/repo",
        ],
    );

    assert!(!composer_retains_text(
        &state,
        "crit-history-placeholder",
        "run the next step please"
    ));
}

#[test]
fn placeholder_probe_counts_non_empty_rows_not_screen_rows() {
    // catches: the 8-row bound counting blank padding rows, or off-by-one at the edge.
    let mut inside = vec!["› [Pasted Content 1967 chars]"];
    inside.extend(["r2", "r3", "r4", "r5", "r6", "r7", "r8"]); // placeholder is 8th from bottom
    let state = codex_state_showing("crit-edge-in", &inside);
    assert!(composer_retains_text(&state, "crit-edge-in", "brief"));

    let mut outside = vec!["› [Pasted Content 1967 chars]"];
    outside.extend(["r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9"]); // 9th from bottom
    let state = codex_state_showing("crit-edge-out", &outside);
    assert!(!composer_retains_text(&state, "crit-edge-out", "brief"));
}

// ---- critic-1302: dismissed AskUserQuestion, attack cases -----------------

/// Replays the live Claude Esc capture through the production chunk processor
/// and returns once the whole capture was consumed.
#[cfg(test)]
async fn replay_claude_askuser_esc(
    sid: &str,
) -> (Arc<AppState>, Arc<Mutex<SilenceState>>, ChunkProcessor) {
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(
        "claude-askuser-esc-20260929.tcap",
    ))
    .expect("valid live capture");
    let (rows, cols) = capture.geometry.expect("recorded terminal geometry");
    let (state, silence) = chunk_trace_state(sid);
    set_test_agent(&state, sid, "claude");
    install_test_grid(&state, sid, rows, cols, 2000);
    crate::state::AppState::spawn_session_state_accumulator(state.clone());
    let mut processor = ChunkProcessor::new(None, None);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escape = EscapeAwareBuffer::new();
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            let data = utf8.push(&record.data);
            let data = escape.push(&data);
            let clean: &str = &data;
            processor.process_chunk(clean, &silence, sid, &state);
            // The declined-result branch reads the awaiting state the accumulator
            // owns. On a current-thread runtime it applies nothing until the test
            // yields, so a replay that never yields sees no question to release.
            for _ in 0..200 {
                if state.session_maps.session_state_events.depth() == 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }
    }
    (state, silence, processor)
}

// --- critic-1299: attacks on the OpenCode --mini status-row detector. A false Ready
// feeds auto-standby (SIGSTOP) and the queue drain, so every row below is a live turn
// or a screen that must not be read as idle.

fn opencode_mini_rows(last: &str) -> Vec<String> {
    vec![
        "  I will run the build now.".to_string(),
        last.to_string(),
        String::new(),
    ]
}

/// Catches: a label made only of `-`/`_` reads as an agent label, so a diff header or
/// markdown rule printed by a tool mid-turn flips the session to Ready.
#[test]
fn opencode_mini_dash_run_tool_output_is_not_an_agent_label() {
    assert_opencode_mini_not_ready("--- a/src/lib.rs");
    assert_opencode_mini_not_ready("---");
    assert_opencode_mini_not_ready("___");
}

/// Catches: a digits-only first token satisfies the label rule, so tool output such as a
/// match count reads as an idle status row.
#[test]
fn opencode_mini_numeric_tool_output_is_not_an_agent_label() {
    assert_opencode_mini_not_ready("1234 files matched");
    assert_opencode_mini_not_ready("42");
}

/// Catches: any uppercase first word of the last painted row (test runner `PASS`, `OK`,
/// `NOTE`) is taken for the agent label while the status row is not painted.
#[test]
fn opencode_mini_uppercase_tool_output_is_not_an_agent_label() {
    assert_opencode_mini_not_ready("PASS src/foo.test.ts");
    assert_opencode_mini_not_ready("OK");
    assert_opencode_mini_not_ready("NOTE remember to rebase");
}

/// Catches: at very narrow widths `esc interrupt` is cut mid-word, the contains check
/// misses it and a running turn reads Ready.
#[test]
fn opencode_mini_truncated_interrupt_hint_is_not_ready() {
    assert_opencode_mini_not_ready(
        " BUILD  \u{2B1D}\u{2B1D}\u{25A0}\u{25A0}\u{25A0}\u{25A0} esc inte",
    );
    assert_opencode_mini_not_ready(" BUILD  \u{2B1D}\u{2B1D}\u{25A0}\u{25A0}\u{25A0}\u{25A0} esc");
}

/// Catches: the progress bar is painted before its `esc interrupt` text, so a status row
/// that already shows the running bar but not yet the hint reads Ready.
#[test]
fn opencode_mini_progress_bar_without_hint_is_not_ready() {
    assert_opencode_mini_not_ready(
        " BUILD  \u{2B1D}\u{2B1D}\u{2B1D}\u{25A0}\u{25A0}\u{25A0}\u{25A0}\u{25A0}",
    );
}

/// Catches: a one-letter uppercase token (`A`, `I`) opening the last row passes the label
/// rule.
#[test]
fn opencode_mini_single_letter_token_is_not_an_agent_label() {
    assert_opencode_mini_not_ready("A");
    assert_opencode_mini_not_ready("I think the build passed");
}

/// Catches: the queue drain of a captured OpenCode mini turn happens for a reason other
/// than the Ready classification (silence, a stale epoch), so the drain test passes with
/// the adapter blind. The same replay, but the status row is overwritten by a permission
/// prompt before the timer runs: the screen is not Ready and nothing may be typed.
#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn queued_command_does_not_drain_when_the_captured_mini_screen_is_not_ready() {
    tokio::time::pause();
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(
        "opencode-1.18.30-mini-turn.tcap",
    ))
    .expect("valid live capture");
    let (rows, cols) = capture.geometry.expect("recorded terminal geometry");
    let sid = "opencode-mini-queue-held";
    let (state, silence) = chunk_trace_state(sid);
    set_test_agent(&state, sid, "opencode");
    install_test_grid(&state, sid, rows, cols, 2000);
    let bytes = insert_recording_session(&state, sid);
    state
        .session_maps
        .shell_states
        .get(sid)
        .unwrap()
        .store(SHELL_BUSY, std::sync::atomic::Ordering::Release);
    enqueue_user_command(&state, sid, "resume queued work", None).unwrap();

    let mut processor = ChunkProcessor::new(None, None);
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            processor.process_chunk(
                std::str::from_utf8(&record.data).expect("UTF-8 terminal output"),
                &silence,
                sid,
                &state,
            );
        }
    }
    processor.process_chunk(
        &format!("\x1b[{rows};1H\x1b[2K  Allow once   Allow always   Reject"),
        &silence,
        sid,
        &state,
    );
    assert_ne!(
        silence.lock().cached_screen_activity,
        AgentScreenActivity::Ready,
        "a permission prompt on the last row is not an idle composer"
    );
    let replayed = bytes.lock().unwrap().len();
    {
        let mut session = state.session_maps.session_states.get_mut(sid).unwrap();
        session.background_probe_satisfied_turn_epoch = Some(session.turn_epoch);
    }
    {
        let mut silence = silence.lock();
        let settled = std::time::Instant::now() - std::time::Duration::from_secs(60);
        silence.last_output_at = settled;
        silence.last_chunk_at = settled;
        silence.screen_ready_pending_since = Some(settled);
    }

    let running = Arc::new(AtomicBool::new(true));
    spawn_silence_timer(silence, running.clone(), sid.into(), state.clone());
    tokio::task::yield_now().await;
    tokio::time::advance(SILENCE_CHECK_INTERVAL + std::time::Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    running.store(false, Ordering::Release);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        bytes.lock().unwrap()[replayed..].to_vec(),
        Vec::<u8>::new(),
        "nothing may be typed into a session that is not at an idle composer"
    );
}

fn critic_mini_rows(last: &str) -> Vec<String> {
    vec![
        "some tool output".to_string(),
        String::new(),
        last.to_string(),
    ]
}

/// Below the narrowest width at which OpenCode paints the status row (46 columns) the
/// row is absent (observed at 40), so a bare `BUILD` last line is tool output.
/// Catches: the width never reaching the adapter, so assistant text that happens to end
/// on `BUILD` or `PLAN` reads Ready mid-turn on a narrow pane.
#[test]
fn opencode_mini_bare_label_below_the_narrowest_observed_width_is_tool_output() {
    let rows = vec![
        "  I will run the build now.".to_string(),
        String::new(),
        " BUILD".to_string(),
    ];
    assert_eq!(
        detect_agent_screen_activity_at(Some("opencode"), &rows, Some(40)),
        AgentScreenActivity::Unknown
    );
    assert_eq!(
        detect_agent_screen_activity_at(Some("opencode"), &rows, Some(64)),
        AgentScreenActivity::Ready,
        "the 64-column capture paints exactly this row, and so does every width from 46"
    );
}

/// Same defect through the reader: `process_chunk` must hand the grid width to the
/// adapter, otherwise the unit above passes while production still reads Ready.
#[test]
fn opencode_mini_reader_passes_the_grid_width_to_the_adapter() {
    let sid = "opencode-mini-narrow-reader";
    let (state, silence) = chunk_trace_state(sid);
    set_test_agent(&state, sid, "opencode");
    install_test_grid(&state, sid, 20, 40, 200);
    let mut processor = ChunkProcessor::new(None, None);
    processor.process_chunk(
        "\x1b[2J\x1b[H  I will run the build now.\r\n\r\n BUILD",
        &silence,
        sid,
        &state,
    );
    assert_eq!(
        silence.lock().cached_screen_activity,
        AgentScreenActivity::Unknown,
        "a 40-column screen has no status row"
    );
}

// --- critic-1299 round 4: width gate of the OpenCode --mini status row. Live tmux capture on
// opencode 1.18.30 (fresh screen): the ` BUILD` row is painted from 46 columns up and absent at
// 45 and below, where the placeholder wraps onto a second line.

fn critic4_bare_build_rows() -> Vec<String> {
    vec![
        "  I will run the build now.".to_string(),
        String::new(),
        " BUILD".to_string(),
    ]
}

/// Catches: the width reaching the adapter in the reader as a constant, or as the wrong
/// dimension (rows instead of columns): a 50-column idle pane must reach Ready through
/// `process_chunk`, the path that feeds the queue drain.
#[test]
fn critic4_mini_reader_reads_ready_on_a_fifty_column_screen() {
    let sid = "opencode-mini-mid-width-reader";
    let (state, silence) = chunk_trace_state(sid);
    set_test_agent(&state, sid, "opencode");
    install_test_grid(&state, sid, 20, 50, 200);
    let mut processor = ChunkProcessor::new(None, None);
    processor.process_chunk(
        "\x1b[2J\x1b[H  I will run the build now.\r\n\r\n BUILD",
        &silence,
        sid,
        &state,
    );
    assert_eq!(
        silence.lock().cached_screen_activity,
        AgentScreenActivity::Ready,
        "a 50-column opencode --mini pane paints ` BUILD`"
    );
}

fn rows_of(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_string()).collect()
}

/// Catches: the three mutants of the `take_while` clause that bounds the composer block
/// in `composer_holds_paste_placeholder`.
/// - `||` -> `&&` and delete `!`: the block shrinks to the `›` row, so a placeholder on a
///   continuation row of a wrapped composer is missed and the swallowed Enter is not retried.
/// - `==` -> `!=`: the block no longer stops at the first blank row, so a stale placeholder in
///   the history below the composer draws a second Enter.
#[test]
fn paste_placeholder_detection_each_clause() {
    let on_prompt_row = rows_of(&["› [Pasted Content 1967 chars]", "", "  gpt-5 · ~/repo"]);
    assert!(composer_holds_paste_placeholder(&on_prompt_row));

    let on_continuation_row = rows_of(&[
        "› summarise this",
        "  [Pasted Content 1967 chars]",
        "  gpt-5 · ~/repo",
    ]);
    assert!(
        composer_holds_paste_placeholder(&on_continuation_row),
        "a wrapped composer keeps the placeholder below the › row"
    );

    let behind_a_blank_row = rows_of(&["› run", "", "  [Pasted Content 1967 chars]"]);
    assert!(
        !composer_holds_paste_placeholder(&behind_a_blank_row),
        "the composer block ends at the first blank row"
    );

    let no_prompt_row = rows_of(&["  [Pasted Content 1967 chars]"]);
    assert!(composer_holds_paste_placeholder(&no_prompt_row));
}

#[cfg(unix)]
enum RetryWriterFault {
    None,
    Write,
    Flush,
}

/// A PTY writer that, on Enter, makes the screen show Codex working and the output
/// advance, i.e. everything `wait_for_queued_submission` needs to confirm. Only the
/// `fault` decides whether `retry_enter_for_retained_composer` may reach that wait.
#[cfg(unix)]
struct WorkingOnEnterWriter {
    state: Arc<AppState>,
    sid: &'static str,
    fault: RetryWriterFault,
}

/// Catches: `||` -> `&&` on the write-or-flush failure check of
/// `retry_enter_for_retained_composer`. A failed write (or flush) of the retry Enter must
/// report false at once; with `&&` it falls through and claims the submission was confirmed.
/// The healthy writer proves the fixture does reach the confirmation otherwise.
#[cfg(unix)]
#[test]
fn retry_enter_only_when_composer_retained_and_clause_two() {
    let text = "run the next step please";
    let retry = |sid: &'static str, fault: RetryWriterFault| {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        agent_session(&state, sid, SHELL_IDLE);
        set_test_agent(&state, sid, "codex");
        let mut vt = VtLogBuffer::new(24, 100, 1000);
        vt.process("› run the next step please\r\n\r\n  gpt-5 · ~/repo".as_bytes());
        state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
        state
            .session_maps
            .output_buffers
            .insert(sid.into(), Mutex::new(OutputRingBuffer::new(4096)));
        insert_session_with_writer(
            &state,
            sid,
            Box::new(WorkingOnEnterWriter {
                state: Arc::clone(&state),
                sid,
                fault,
            }),
            TtyMode::Raw,
        );
        retry_enter_for_retained_composer(&state, sid, text, "ready_screen")
    };

    assert!(
        retry("retry-healthy", RetryWriterFault::None),
        "a delivered Enter that makes Codex work is confirmed"
    );
    assert!(
        !retry("retry-write-fails", RetryWriterFault::Write),
        "a failed write is not a confirmed submission"
    );
    assert!(
        !retry("retry-flush-fails", RetryWriterFault::Flush),
        "a failed flush is not a confirmed submission"
    );
}

/// Catches: a headless terminal needs UI polling to discover an agent, or retains
/// a shell-era screen cache after the foreground identity becomes known.
#[cfg(unix)]
#[tokio::test]
async fn headless_foreground_timer_discovers_claude_and_reclassifies_quiet_screen() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "headless-foreground-discovery";
    let _probe = crate::test_support::ForegroundIdentityProbe::new(state.clone(), sid, "claude");
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(
        "claude-askuser-esc-20260929.tcap",
    ))
    .unwrap();
    let (rows, cols) = capture.geometry.unwrap();
    let mut vt = VtLogBuffer::new(rows, cols, 2000);
    state
        .session_maps
        .output_buffers
        .insert(sid.into(), Mutex::new(OutputRingBuffer::new(4096)));
    // Recorded ready composer after Esc, before record 195 paints the next draft.
    for record in capture.records.into_iter().take(195) {
        if record.direction == crate::pty_capture::CaptureDirection::Output {
            vt.process(&record.data);
            state
                .session_maps
                .output_buffers
                .get(sid)
                .unwrap()
                .lock()
                .write(&record.data);
        }
    }
    let output_offset = state
        .session_maps
        .output_buffers
        .get(sid)
        .unwrap()
        .lock()
        .total_written;
    state.grid.vt_log_buffers.insert(sid.into(), Mutex::new(vt));
    let silence = test_session_silence(&state, sid);
    let running = Arc::new(AtomicBool::new(true));
    // Paused Tokio time advances the timer without asserting startup latency.
    tokio::time::pause();
    spawn_silence_timer(silence.clone(), running.clone(), sid.into(), state.clone());
    // Sleeping past the first scheduled tick lets Tokio dispatch its sleeper;
    // advance(interval) followed by yield can inspect before that dispatch.
    tokio::time::sleep(SILENCE_CHECK_INTERVAL * 2).await;
    running.store(false, Ordering::Release);
    assert_eq!(
        state
            .session_state_with_shell(sid)
            .unwrap()
            .agent_state
            .as_deref(),
        Some("idle")
    );
    assert_eq!(
        silence.lock().cached_screen_activity,
        AgentScreenActivity::Ready
    );
    assert_eq!(silence.lock().last_ready_screen_offset, output_offset);
}

/// Catches: a bash-script wrapper is mistaken for the owning shell on macOS,
/// never observed, and leaves its preset armed after returning to the real root.
#[cfg(unix)]
#[test]
fn bash_script_wrapper_is_observed_and_revoked_only_when_its_shell_root_returns() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "bash-script-wrapper-root";
    let mut probe = crate::test_support::ForegroundIdentityProbe::bash_wrapper(
        state.clone(),
        sid,
        crate::state::SpawnRootRole::Shell,
    );
    state
        .session_maps
        .session_states
        .get_mut(sid)
        .unwrap()
        .seed_configured_agent(Some("claude".into()));
    assert_eq!(
        refresh_session_agent(&state, sid).as_deref(),
        Some("claude")
    );
    assert!(
        state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .agent_foreground_observed
    );
    probe.return_to_root();
    assert_eq!(refresh_session_agent(&state, sid), None);
    assert!(!should_inject_now(&state, sid));
    assert!(probe.bytes.lock().unwrap().is_empty());
}

/// Catches: exec into a different shell image at the same root PID is promoted
/// to an agent or retains an old discovered agent's identity.
#[cfg(unix)]
#[test]
fn shell_root_exec_into_another_shell_still_revokes_agent_identity() {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let sid = "exec-root-shell";
    let probe =
        crate::test_support::ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
    set_test_agent(&state, sid, "claude");
    assert_eq!(refresh_session_agent(&state, sid), None);
    assert_eq!(
        state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .agent_type,
        None
    );
    assert!(!should_inject_now(&state, sid));
    assert!(probe.bytes.lock().unwrap().is_empty());
}

/// Catches a watcher batch lost or altered on either shared-bus receive path.
#[test]
fn watcher_line_publication_preserves_payload_for_shared_and_owned_receivers() {
    let state = crate::state::tests_support::make_test_app_state();
    let mut shared = state.event_bus.subscribe_shared();
    let mut owned = state.event_bus.subscribe();
    let sid = "watcher-line";
    let lines = vec![crate::output_watchers::WatcherLine {
        text: "Build finished ".to_owned(),
        matched_ids: vec!["plugin/build".to_owned()],
    }];

    emit_watcher_lines(&state, sid, lines);

    let shared = shared.try_recv().expect("shared watcher batch");
    let owned = owned.try_recv().expect("owned watcher batch");
    for event in [&shared.event, &owned] {
        let crate::state::AppEvent::PluginWatcherLines { session_id, lines } = event else {
            panic!("expected a watcher batch");
        };
        assert_eq!(session_id, sid);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Build finished ");
        assert_eq!(lines[0].matched_ids, ["plugin/build"]);
    }
}

/// Catches a wrong desktop watcher event name or a changed JSON field.
#[cfg(feature = "ipc-mock-test")]
#[test]
fn desktop_watcher_lines_emits_the_expected_event_and_payload() {
    use crate::output_watchers::WatcherLine;
    use tauri::Listener;

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = app.listen_any("pty-watcher-lines-watcher-wire", move |event| {
        tx.send(event.payload().to_owned()).unwrap();
    });
    let lines = [
        WatcherLine {
            text: "Build finished ".into(),
            matched_ids: vec!["client/build".into(), "client/all".into()],
        },
        WatcherLine {
            text: "No Rust match".into(),
            matched_ids: vec![],
        },
    ];
    emit_desktop_watcher_lines(app.handle(), "watcher-wire", &lines).unwrap();
    let payload = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("expected the session-specific desktop watcher event");
    app.unlisten(listener);
    assert_eq!(
        payload.as_bytes(),
        br#"{"session_id":"watcher-wire","lines":[{"text":"Build finished ","matched_ids":["client/build","client/all"]},{"text":"No Rust match","matched_ids":[]}]}"#,
    );
}

/// Catches: OSC titles only emit on AppHandle, leaving headless remote tabs named shell.
///
/// Retargeted from main's raw `PtyTitle` bus event (deleted when OSC-title
/// policy moved to the backend, `osc_title.rs`): the parser path now publishes
/// the cleaned name as `SessionRenamed` on the bus — the event a headless or
/// remote client hears — and an OSC reset restores the captured base name.
#[cfg(unix)]
#[test]
fn remote_title_parser_publishes_title_and_reset() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "remote-title";
    crate::state::tests_support::insert_dummy_session(&state, sid);
    agent_session(&state, sid, SHELL_IDLE);
    assert!(state.set_session_display_name(sid, Some("shell".into()), false));
    install_test_grid(&state, sid, 24, 80, 1000);
    let silence = test_session_silence(&state, sid);
    let mut processor = ChunkProcessor::new(None, None);
    let mut events = state.event_bus.subscribe();
    processor.process_chunk("\x1b]0;Claude Code\x07", &silence, sid, &state);
    processor.process_chunk("\x1b]2;\x07", &silence, sid, &state);
    let names: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            crate::state::AppEvent::SessionRenamed {
                session_id,
                name,
                is_custom,
            } => {
                assert_eq!(session_id, sid);
                assert!(!is_custom, "an OSC title is never a custom rename");
                name
            }
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["Claude Code", "shell"]);
}

#[cfg(unix)]
mod discovery_offsets {
    //! Round-2 critic tests for story 1420-f3de. Child of `pty` so they can read
    //! `SilenceState` offsets that no public accessor exposes.

    use super::*;
    use crate::state::VtLogBuffer;
    use crate::test_support::ForegroundIdentityProbe;

    #[cfg(unix)]
    fn discovered_claude_probe(
        sid: &str,
        screen: &[&str],
    ) -> (Arc<AppState>, ForegroundIdentityProbe) {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let probe = ForegroundIdentityProbe::new(state.clone(), sid, "claude");
        let mut vt = VtLogBuffer::new(24, 80, 1000);
        vt.process(screen.join("\r\n").as_bytes());
        state
            .grid
            .vt_log_buffers
            .insert(sid.to_string(), Mutex::new(vt));
        let mut ring = OutputRingBuffer::new(OUTPUT_RING_BUFFER_CAPACITY);
        ring.write(b"already-seen output");
        state
            .session_maps
            .output_buffers
            .insert(sid.to_string(), Mutex::new(ring));
        (state, probe)
    }

    /// Catches: identity discovery on a quiet WORKING screen caches the verdict
    /// but records no offset, so `fresh_working_transition` (submit ack) never
    /// sees Ready-then-Working and a submit into a working agent is mis-acked.
    #[cfg(unix)]
    #[test]
    fn discovery_on_a_quiet_working_screen_records_the_working_offset() {
        let sid = "critic-1420r2-working";
        let (state, _probe) =
            discovered_claude_probe(sid, &["✻ Cogitating… (3m 47s · ↓ 2.2k tokens)", "", "❯"]);
        assert_eq!(
            refresh_session_agent(&state, sid).as_deref(),
            Some("claude")
        );
        let total = state
            .session_maps
            .output_buffers
            .get(sid)
            .unwrap()
            .lock()
            .total_written;
        let silence = state.session_maps.silence_states.get(sid).unwrap();
        let silence = silence.lock();
        assert_eq!(silence.cached_screen_activity, AgentScreenActivity::Working);
        assert_eq!(silence.last_working_screen_offset, total);
        assert_eq!(silence.last_ready_screen_offset, 0);
    }

    /// Catches: the same for a quiet READY screen (offset left at 0, so a later
    /// submit offset compares as "Ready happened before").
    #[cfg(unix)]
    #[test]
    fn discovery_on_a_quiet_ready_screen_records_the_ready_offset() {
        let sid = "critic-1420r2-ready";
        let (state, _probe) = discovered_claude_probe(sid, &["done", "", "❯"]);
        assert_eq!(
            refresh_session_agent(&state, sid).as_deref(),
            Some("claude")
        );
        let total = state
            .session_maps
            .output_buffers
            .get(sid)
            .unwrap()
            .lock()
            .total_written;
        let silence = state.session_maps.silence_states.get(sid).unwrap();
        let silence = silence.lock();
        assert_eq!(silence.cached_screen_activity, AgentScreenActivity::Ready);
        assert_eq!(silence.last_ready_screen_offset, total);
    }

    /// Catches: a repeated refresh (timer tick every second plus HTTP polls) with
    /// no identity change re-records the offset, moving "Ready at" forward past a
    /// submit that happened in between.
    #[cfg(unix)]
    #[test]
    fn repeat_refresh_does_not_move_the_recorded_offset() {
        let sid = "critic-1420r2-repeat";
        let (state, _probe) = discovered_claude_probe(sid, &["done", "", "❯"]);
        refresh_session_agent(&state, sid);
        let first = state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .last_ready_screen_offset;
        state
            .session_maps
            .output_buffers
            .get(sid)
            .unwrap()
            .lock()
            .write(b"later bytes");
        refresh_session_agent(&state, sid);
        let second = state
            .session_maps
            .silence_states
            .get(sid)
            .unwrap()
            .lock()
            .last_ready_screen_offset;
        assert_eq!(first, second);
    }

    /// Catches: a discovered agent that has exited back to a shell stays
    /// `agent_type=Some` forever, so automated submit/mail writes text into a bare
    /// shell prompt instead of being rejected `not_managed_agent`. (Policy
    /// question for the coordinator: preset run-config sessions also show a shell
    /// foreground while the shell boots, so clearing must not touch them.)
    #[cfg(unix)]
    #[test]
    fn shell_foreground_after_agent_exit_is_not_submittable() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r2-stale";
        let probe = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        // What a previous refresh left behind while claude was foreground.
        set_test_agent(&state, sid, "claude");
        assert_eq!(refresh_session_agent(&state, sid), None);
        assert!(
            matches!(
                write_agent_submission_to_pty(&state, sid, "rm -rf scratch"),
                AgentSubmissionWrite::Rejected {
                    reason: "not_managed_agent",
                    ..
                }
            ),
            "stale agent_type let a submit through to a shell foreground; bytes={:?}",
            probe.bytes.lock().unwrap()
        );
    }

    /// Catches: the `claude/versions/<n>` layout is honoured by the macOS path
    /// lookup only; Linux `/proc/<pid>/comm` yields `2.1.5`, so a claude started
    /// by its versioned path is never classified on the platform the story is about.
    /// Negatives: non-numeric leaf, wrong parent, or missing `versions` segment
    /// must stay unclassified.
    #[cfg(unix)]
    #[test]
    fn versioned_claude_layout_is_classified_and_lookalikes_are_not() {
        use std::process::Stdio;
        let scratch = tempfile::tempdir_in(tuic_test_support::test_temp_root()).unwrap();
        let run = |rel: &str| -> Option<&'static str> {
            // install_identity_probe creates the nested directories.
            let exe = tuic_test_support::install_identity_probe(scratch.path(), rel);
            let mut child = tuic_ipc::process::background_command(&exe)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let mut name = None;
            for _ in 0..200 {
                name = process_name_from_pid(child.id());
                if name.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            child.kill().unwrap();
            child.wait().unwrap();
            classify_agent(&name.expect("process name"))
        };
        assert_eq!(run("claude/versions/2.1.5"), Some("claude"));
        assert_eq!(run("claude/versions/latest"), None);
        assert_eq!(run("xclaude/versions/2.1.5"), None);
        assert_eq!(run("claude/other/2.1.5"), None);
        assert_eq!(run("claude/versions/x/2.1.5"), None);
    }
}

mod identity_provenance {
    //! Round-3 critic tests for story 1420-f3de: provenance of `agent_type`.

    use super::*;
    #[cfg(unix)]
    use crate::test_support::ForegroundIdentityProbe;

    #[cfg(unix)]
    fn set_identity(state: &AppState, sid: &str, agent: Option<&str>, from_run_config: bool) {
        let mut s = state.session_maps.session_states.get_mut(sid).unwrap();
        s.agent_type = agent.map(Arc::from);
        s.agent_type_from_run_config = from_run_config;
    }

    #[cfg(unix)]
    fn identity(state: &AppState, sid: &str) -> Option<Arc<str>> {
        state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .agent_type
            .clone()
    }

    /// Catches: a discovered agent loses its identity whenever the foreground pgid
    /// briefly points at an unrecognised NON-shell program (a `git`/`rg` child of
    /// the agent). Revocation must need positive evidence of a shell, not mere
    /// absence of an agent name; otherwise `suggest:`/`intent:` parsing and submit
    /// flap off while the agent is still alive.
    #[cfg(unix)]
    #[test]
    fn discovered_agent_survives_a_transient_unrecognised_non_shell_foreground() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r3-transient";
        let _probe = ForegroundIdentityProbe::shell_parent(state.clone(), sid, "git");
        set_identity(&state, sid, Some("claude"), false);
        refresh_session_agent(&state, sid);
        assert_eq!(
            identity(&state, sid).as_deref(),
            Some("claude"),
            "a transient non-shell foreground revoked a live agent's identity"
        );
    }

    /// Catches: a run-config preset (claude) overwritten by a hand-launched,
    /// different discovered agent (codex) keeps `agent_type_from_run_config=true`,
    /// so codex becomes unrevocable: after it exits back to a shell the session
    /// still reads `codex` and unattended submit/mail write into the shell.
    #[cfg(unix)]
    #[test]
    fn discovered_agent_replacing_a_preset_is_still_revocable() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r3-replace";
        let probe = ForegroundIdentityProbe::new(state.clone(), sid, "codex");
        set_identity(&state, sid, Some("claude"), true);
        assert_eq!(refresh_session_agent(&state, sid).as_deref(), Some("codex"));
        let flag = state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .agent_type_from_run_config;
        drop(probe);
        let _shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        set_identity(&state, sid, Some("codex"), flag);
        refresh_session_agent(&state, sid);
        assert_eq!(
            identity(&state, sid),
            None,
            "discovered codex stayed pinned by the replaced preset's provenance"
        );
    }

    /// Catches: Linux `/proc/<pid>/exe` of a running native Claude whose version
    /// file was replaced by the updater reads `.../claude/versions/2.1.5 (deleted)`;
    /// the numeric-leaf check rejects the suffix and the agent is never classified.
    #[test]
    fn deleted_versioned_claude_exe_is_still_classified() {
        assert_eq!(
            classify_agent_name_or_path("/home/u/.local/share/claude/versions/2.1.5 (deleted)"),
            Some("claude")
        );
    }
}

mod preset_identity {
    //! Round-4 critic tests for story 1420-f3de: preset arming and revocation.

    use super::*;
    #[cfg(unix)]
    use crate::test_support::ForegroundIdentityProbe;

    #[cfg(unix)]
    fn flags(state: &AppState, sid: &str) -> (Option<Arc<str>>, bool, bool) {
        let s = state.session_maps.session_states.get(sid).unwrap();
        (
            s.agent_type.clone(),
            s.agent_type_from_run_config,
            s.agent_foreground_observed,
        )
    }

    #[cfg(unix)]
    fn restore(state: &AppState, sid: &str, f: (Option<Arc<str>>, bool, bool)) {
        let mut s = state.session_maps.session_states.get_mut(sid).unwrap();
        s.agent_type = f.0;
        s.agent_type_from_run_config = f.1;
        s.agent_foreground_observed = f.2;
    }

    /// Catches: a configured wrapper whose process name `classify_agent` does not
    /// recognise (alias/script/symlink) is never "observed", so the preset stays
    /// armed after the wrapper exits and unattended submit/mail write into the
    /// returned shell. Revocation must treat a non-shell foreground that carried
    /// the preset as evidence the agent started.
    #[cfg(unix)]
    #[test]
    fn unrecognised_configured_wrapper_is_revoked_when_the_shell_returns() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r4-wrapper";
        let probe = ForegroundIdentityProbe::shell_parent(state.clone(), sid, "mywrapper");
        restore(&state, sid, (Some("claude".into()), true, false));
        assert_eq!(
            refresh_session_agent(&state, sid).as_deref(),
            Some("claude")
        );
        let carried = flags(&state, sid);
        drop(probe);
        let _shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        restore(&state, sid, carried);
        refresh_session_agent(&state, sid);
        assert_eq!(
            flags(&state, sid).0,
            None,
            "wrapper exited to a shell but the never-classified preset stayed armed"
        );
    }

    /// Catches: the preset is disarmed during shell startup (first poll sees the
    /// shell before the agent is launched), or revoked on the second shell poll.
    #[cfg(unix)]
    #[test]
    fn preset_survives_repeated_shell_polls_before_the_agent_starts() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r4-startup";
        let _shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        restore(&state, sid, (Some("claude".into()), true, false));
        for _ in 0..3 {
            refresh_session_agent(&state, sid);
        }
        assert_eq!(flags(&state, sid), (Some("claude".into()), true, false));
    }

    /// Catches: after the observed preset agent exits and the identity is revoked,
    /// further shell polls or a hand-launched agent leave stale provenance: the
    /// relaunched agent must be discovered (not preset) and revocable again.
    #[cfg(unix)]
    #[test]
    fn revoked_preset_session_can_rediscover_and_revoke_a_hand_launched_agent() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r4-cycle";
        let agent = ForegroundIdentityProbe::new(state.clone(), sid, "claude");
        restore(&state, sid, (Some("claude".into()), true, false));
        refresh_session_agent(&state, sid);
        let after_agent = flags(&state, sid);
        assert_eq!(after_agent, (Some("claude".into()), true, true));
        drop(agent);

        let shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        restore(&state, sid, after_agent);
        refresh_session_agent(&state, sid);
        refresh_session_agent(&state, sid);
        assert_eq!(flags(&state, sid), (None, false, true));
        let revoked = flags(&state, sid);
        drop(shell);

        let again = ForegroundIdentityProbe::new(state.clone(), sid, "claude");
        restore(&state, sid, revoked);
        assert_eq!(
            refresh_session_agent(&state, sid).as_deref(),
            Some("claude")
        );
        let relaunched = flags(&state, sid);
        assert!(!relaunched.1, "a rediscovered agent must not be a preset");
        drop(again);

        let _shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        restore(&state, sid, relaunched);
        refresh_session_agent(&state, sid);
        assert_eq!(flags(&state, sid).0, None);
    }

    /// Catches: a preset for one agent (codex) replaced by a different discovered
    /// agent (claude) stays flagged as run-config and unrevocable.
    #[cfg(unix)]
    #[test]
    fn different_discovered_agent_drops_preset_and_is_revoked_on_exit() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r4-swap";
        let probe = ForegroundIdentityProbe::new(state.clone(), sid, "claude");
        restore(&state, sid, (Some("codex".into()), true, false));
        refresh_session_agent(&state, sid);
        let seen = flags(&state, sid);
        assert_eq!(seen, (Some("claude".into()), false, true));
        drop(probe);
        let _shell = ForegroundIdentityProbe::shell_root(state.clone(), sid, "bash");
        restore(&state, sid, seen);
        refresh_session_agent(&state, sid);
        assert_eq!(flags(&state, sid).0, None);
    }

    /// Catches: `(deleted)` handling that over-matches (a non-agent or shell path
    /// with the suffix classified as an agent), misses a bare agent path, or only
    /// strips the suffix from the versioned-claude layout.
    #[test]
    fn deleted_suffix_normalisation_is_exact() {
        assert_eq!(
            classify_agent_name_or_path("/usr/local/bin/claude (deleted)"),
            Some("claude")
        );
        assert_eq!(
            classify_agent_name_or_path("/usr/local/bin/codex (deleted)"),
            Some("codex")
        );
        assert_eq!(classify_agent_name_or_path("/usr/bin/bash (deleted)"), None);
        assert_eq!(
            classify_agent_name_or_path("/home/u/claude/versions/not-a-version (deleted)"),
            None
        );
        assert_eq!(
            classify_agent_name_or_path("/home/u/claude/other/2.1.5 (deleted)"),
            None
        );
    }
}

#[cfg(unix)]
mod shell_identity {
    //! Round-5 critic test for story 1420-f3de: shells missing from the shell list.

    use super::*;
    use crate::test_support::ForegroundIdentityProbe;

    type Flags = (Option<Arc<str>>, bool, bool);

    /// Run one `refresh_session_agent` per foreground name, carrying the identity
    /// provenance across the replaced probe PTYs. Returns the stored flags after
    /// each step.
    #[cfg(unix)]
    fn run(sid: &str, initial: Flags, foregrounds: &[&str]) -> Vec<Flags> {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let mut carried = initial;
        let mut out = Vec::new();
        for name in foregrounds {
            let probe = if *name == "ash" {
                ForegroundIdentityProbe::shell_root(state.clone(), sid, name)
            } else {
                ForegroundIdentityProbe::shell_parent(state.clone(), sid, name)
            };
            {
                let mut s = state.session_maps.session_states.get_mut(sid).unwrap();
                s.agent_type = carried.0.clone();
                s.agent_type_from_run_config = carried.1;
                s.agent_foreground_observed = carried.2;
            }
            refresh_session_agent(&state, sid);
            let s = state.session_maps.session_states.get(sid).unwrap();
            carried = (
                s.agent_type.clone(),
                s.agent_type_from_run_config,
                s.agent_foreground_observed,
            );
            drop(s);
            out.push(carried.clone());
            drop(probe);
        }
        out
    }

    /// Catches: a login shell missing from `SHELLS` (busybox/Alpine `ash`, common
    /// on remote Linux) is read as a non-shell helper, so the discovered agent's
    /// identity is retained forever after exit and the returned shell is submittable.
    #[cfg(unix)]
    #[test]
    fn busybox_ash_after_an_agent_revokes_identity() {
        let steps = run(
            "critic-1420r5-ash",
            (None, false, false),
            &["claude", "ash"],
        );
        assert_eq!(
            steps[1].0, None,
            "ash treated as a helper; agent identity stuck"
        );
    }
}

#[cfg(unix)]
mod root_identity {
    //! Round-6 critic tests for story 1420-f3de: spawn-root role contract.

    use super::*;
    use crate::test_support::ForegroundIdentityProbe;

    /// Catches: a Shell-role session whose root process was `exec`'d into the
    /// agent (`exec claude`, same pid, no job-control child) is read as "foreground
    /// == root pid, so the shell returned": the live agent is never detected and
    /// its identity is revoked, so submit/mail and state parsing are refused for a
    /// running agent.
    #[cfg(unix)]
    #[test]
    fn shell_root_exec_ed_into_an_agent_is_still_detected() {
        let state = Arc::new(crate::state::tests_support::make_test_app_state());
        let sid = "critic-1420r6-exec-root";
        let _probe = ForegroundIdentityProbe::shell_root(state.clone(), sid, "claude");
        let returned = refresh_session_agent(&state, sid);
        let stored = state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .agent_type
            .clone();
        assert_eq!(
            (returned.as_deref(), stored.as_deref()),
            (Some("claude"), Some("claude")),
            "a Shell-role root running claude was treated as a returned shell"
        );
    }
}

/// Catches: the coalesced slot loses row zero, uses stale offsets, or reorders tail requests.
#[test]
fn coalesced_scroll_anchor_applies_after_output_and_latest_request_wins() {
    let state = crate::state::tests_support::make_test_app_state();
    let sid = "anchor-1264";
    state
        .grid
        .pending_scroll
        .insert(sid.into(), Arc::new(AtomicI64::new(-1)));
    let mut vt = VtLogBuffer::new(3, 20, 100);
    vt.process(b"l0\r\nl1\r\nl2\r\nl3\r\nl4\r\nl5\r\nl6");
    queue_scroll_anchor(&state, sid, Some(2));
    vt.process(b"\r\nl7\r\nl8\r\nl9\r\nl10\r\nl11");
    apply_scroll_target(&mut vt, take_pending_scroll(&state, sid).unwrap());
    assert_eq!(vt.grid_get_row_text(0), "l2");
    assert!(take_pending_scroll(&state, sid).is_none());
    queue_scroll_anchor(&state, sid, Some(0));
    apply_scroll_target(&mut vt, take_pending_scroll(&state, sid).unwrap());
    assert_eq!(vt.grid_get_row_text(0), "l0");
    queue_scroll_anchor(&state, sid, Some(2));
    queue_scroll_anchor(&state, sid, None);
    apply_scroll_target(&mut vt, take_pending_scroll(&state, sid).unwrap());
    assert_eq!(vt.grid_display_offset(), 0);
    queue_scroll_anchor(&state, sid, Some(usize::MAX));
    apply_scroll_target(&mut vt, take_pending_scroll(&state, sid).unwrap());
    assert_eq!(vt.grid_display_offset(), 0);
}

// Catches: retaining final choices reports completion while Claude's Stop hooks still run.
#[test]
fn recorded_claude_stop_hooks_keep_public_session_working_with_pending_choices() {
    let capture = crate::pty_capture::decode_capture(include_bytes!(
        "../fixtures/agent_prompts/claude-ready-idle-notify.tcap"
    ))
    .unwrap();
    let sid = "claude-stop-hooks-pending-choices";
    let (state, silence) = chunk_trace_state(sid);
    set_test_agent(&state, sid, "claude");
    let mut events = state.event_bus.subscribe();
    let mut processor = ChunkProcessor::new(None, None);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    let mut saw_running_stop_hooks = false;
    for record in capture.records.iter().take(4) {
        if record.direction != crate::pty_capture::CaptureDirection::Output {
            continue;
        }
        let text = utf8.push(&record.data);
        let escaped = escapes.push(&text);
        let clean: &str = &escaped;
        processor.process_chunk(clean, &silence, sid, &state);
        while let Ok(event) = events.try_recv() {
            crate::state::tests_support::apply_replay_event(&state, &event);
            if let crate::state::AppEvent::PtyParsed { parsed, .. } = event {
                saw_running_stop_hooks |= parsed["type"] == "status-line"
                    && parsed["full_line"]
                        .as_str()
                        .is_some_and(|line| line.contains("running stop hooks"));
            }
        }
    }
    assert!(
        saw_running_stop_hooks,
        "recorded active Stop-hook phase must be replayed"
    );
    let snapshot = state.session_state_with_shell(sid).unwrap();
    assert_eq!(
        snapshot.agent_state.as_deref(),
        Some("working"),
        "a retained suggest candidate must not mark running Stop hooks completed"
    );
    assert_eq!(snapshot.shell_state.as_deref(), Some("busy"));
}

fn assert_recorded_claude_suggestions(
    fixture: &str,
    expected: Option<&[&str]>,
) -> (Arc<AppState>, Arc<Mutex<SilenceState>>) {
    let capture = crate::pty_capture::decode_capture(&agent_prompt_fixture(fixture)).unwrap();
    let sid = "claude-suggest-2029";
    let (state, silence) = chunk_trace_state(sid);
    let (rows, cols) = capture.geometry.unwrap();
    install_test_grid(&state, sid, rows, cols, 2000);
    set_test_agent(&state, sid, "claude");
    silence.lock().startup_settled = true;
    let mut events = state.event_bus.subscribe();
    let mut processor = ChunkProcessor::new(None, None);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    let mut trace = Vec::new();
    for (index, record) in capture.records.iter().enumerate() {
        if record.direction == crate::pty_capture::CaptureDirection::Input {
            if record.data == b"\r" {
                note_submitted_input(&state, sid);
            }
            continue;
        }
        let text = utf8.push(&record.data);
        let escaped = escapes.push(&text);
        let clean: &str = &escaped;
        processor.process_chunk(clean, &silence, sid, &state);
        while let Ok(event) = events.try_recv() {
            crate::state::tests_support::apply_replay_event(&state, &event);
        }
        let sl = silence.lock();
        trace.push((
            index,
            sl.pending_suggest_items.clone(),
            sl.completion_declared,
            sl.cached_screen_activity,
        ));
    }
    // Exercise the timer's publication boundary once the real final screen is ready.
    assert_eq!(
        silence.lock().cached_screen_activity,
        AgentScreenActivity::Ready
    );
    let previous = state
        .session_maps
        .shell_states
        .get(sid)
        .unwrap()
        .load(Ordering::Acquire);
    if previous != SHELL_IDLE {
        assert!(try_shell_transition(
            &state, sid, previous, SHELL_IDLE, true
        ));
    }
    emit_pending_suggest_if_idle(&state, &silence, sid);
    while let Ok(event) = events.try_recv() {
        crate::state::tests_support::apply_replay_event(&state, &event);
    }
    let snapshot = state.session_state_with_shell(sid).unwrap();
    assert_eq!(
        snapshot.suggested_actions,
        expected.map(|items| items.iter().map(|item| (*item).to_string()).collect()),
        "parsed choices must survive until REST publication; trace={trace:?}"
    );

    (state, silence)
}

// Catches: known-secret masking exists only on MCP reads, not HTTP or live WS.
#[tokio::test]
async fn task_secret_echo_does_not_leak_http_or_ws_2319() {
    use tower::ServiceExt;
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let form = state
        .secrets
        .open(
            crate::secrets::Form::request(
                vec![crate::secrets::Field {
                    name: "TASK_TOKEN".into(),
                    kind: crate::secrets::FieldKind::Password,
                    display: None,
                }],
                "test output boundary".into(),
            )
            .unwrap(),
        )
        .unwrap();
    state
        .secrets
        .submit(
            &form.nonce,
            crate::secrets::Submission {
                nonce: form.nonce.clone(),
                status: "stored".into(),
                values: std::collections::BTreeMap::from([(
                    "TASK_TOKEN".into(),
                    "canary-secret-2319".into(),
                )]),
                template: None,
            },
        )
        .unwrap();
    let id = "secret-echo-2319";
    state
        .session_maps
        .output_buffers
        .insert(id.into(), Mutex::new(crate::OutputRingBuffer::new(4096)));
    state
        .grid
        .vt_log_buffers
        .insert(id.into(), Mutex::new(VtLogBuffer::new(24, 80, 100)));
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    state.ws_clients.insert(id.into(), vec![tx]);
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    let mut processor = ChunkProcessor::new(None, None);
    processor.process_chunk("before canary-secret-2319 after\r\n", &silence, id, &state);
    let live = rx.try_recv().expect("live WS output");
    let app = crate::mcp_http::build_router(state, false, true);
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .uri(format!("/sessions/{id}/output"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let http = String::from_utf8(body.to_vec()).unwrap();
    assert!(
        !live.contains("canary-secret-2319") && !http.contains("canary-secret-2319"),
        "known secret leaked through HTTP or live WS"
    );
    assert!(live.contains("before") && live.contains("after"));
}

fn secret_output_fixture_2319(value: &str) -> (Arc<AppState>, Arc<Mutex<SilenceState>>) {
    let state = Arc::new(crate::state::tests_support::make_test_app_state());
    let form = state
        .secrets
        .open(
            crate::secrets::Form::request(
                vec![crate::secrets::Field {
                    name: "TASK_TOKEN".into(),
                    kind: crate::secrets::FieldKind::Password,
                    display: None,
                }],
                "stream boundary regression".into(),
            )
            .unwrap(),
        )
        .unwrap();
    state
        .secrets
        .submit(
            &form.nonce,
            crate::secrets::Submission {
                nonce: form.nonce.clone(),
                status: "stored".into(),
                values: std::collections::BTreeMap::from([("TASK_TOKEN".into(), value.into())]),
                template: None,
            },
        )
        .unwrap();
    state.session_maps.output_buffers.insert(
        "secret-boundary-2319".into(),
        Mutex::new(crate::OutputRingBuffer::new(4096)),
    );
    (state, Arc::new(Mutex::new(SilenceState::new())))
}

// Catches: decoder context is published before a split Basic credential is complete.
#[test]
fn task_secret_basic_split_leaks_credential_2319() {
    let (state, silence) = secret_output_fixture_2319("s3cr3t!");
    let id = "secret-boundary-2319";
    for split in 0..=16 {
        let mut processor = ChunkProcessor::new(None, None);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        state.ws_clients.insert(id.into(), vec![tx]);
        let encoded = "dXNlcjpzM2NyM3Qh";
        processor.process_chunk(
            &format!("Authorization: Basic {}", &encoded[..split]),
            &silence,
            id,
            &state,
        );
        processor.process_chunk(&format!("{}!", &encoded[split..]), &silence, id, &state);
        let mut output = String::new();
        while let Ok(chunk) = rx.try_recv() {
            output.push_str(&chunk);
        }
        assert!(
            !output.contains(encoded),
            "Basic credential leaked at split={split}: {output}"
        );
        assert!(
            output.ends_with('!'),
            "safe suffix missing at split={split}: {output}"
        );
    }
}

// Catches: redaction marks on an overlapping secret tail disappear between reads.
#[test]
fn task_secret_overlap_exposes_masked_tail_2319() {
    let (state, silence) = secret_output_fixture_2319("abab");
    let id = "secret-boundary-2319";
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    state.ws_clients.insert(id.into(), vec![tx]);
    let mut processor = ChunkProcessor::new(None, None);
    for chunk in ["abab", "ab", "!"] {
        processor.process_chunk(chunk, &silence, id, &state);
    }
    let mut output = String::new();
    while let Ok(chunk) = rx.try_recv() {
        output.push_str(&chunk);
    }
    assert_eq!(output, "******!", "overlapping secret tail leaked");
}

// Catches: EOF publishes a secret held inside an unfinished OSC without sanitizing.
#[test]
fn task_secret_unfinished_osc_eof_leaks_2319() {
    let (state, silence) = secret_output_fixture_2319("canary-secret-2319");
    let id = "secret-boundary-2319";
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    state.ws_clients.insert(id.into(), vec![tx]);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escape = EscapeAwareBuffer::new();
    assert_eq!(escape.push("\x1b]0;canary-secret-2319"), "");
    let mut processor = ChunkProcessor::new(None, None);
    let remaining = flush_eof(&mut utf8, &mut escape, &mut processor, &silence, id, &state);
    let live = rx.try_recv().expect("EOF WS output");
    assert!(
        !remaining.contains("canary-secret-2319") && !live.contains("canary-secret-2319"),
        "EOF secret leaked to watchers or WS"
    );
}

/// Catches a query stranded behind StreamMask's possible secret prefix. The
/// child has already enabled raw mode: ICANON cannot explain a missing reply.
#[cfg(unix)]
#[test]
fn raw_cursor_reply_does_not_wait_for_a_secret_prefix_to_resolve() {
    let state = crate::state::tests_support::make_test_app_state();
    let session_id = "raw-query-secret-prefix";
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut reader = pair.master.try_clone_reader().unwrap();
    let writer = pair.master.take_writer().unwrap();
    let mut command = CommandBuilder::new("python3");
    command.args([
        "-c",
        r#"import os, select, termios, time, tty
old = termios.tcgetattr(0)
try:
    tty.setraw(0)
    os.write(1, b'p')
    start = time.monotonic()
    os.write(1, b'\x1b[6n')
    ready = select.select([0], [], [], 2.0)[0]
    reply = os.read(0, 64) if ready else b''
    elapsed = time.monotonic() - start
finally:
    termios.tcsetattr(0, termios.TCSANOW, old)
print('\nCURSOR-RESULT:' + reply.hex() + ':' + str(elapsed))
"#,
    ]);
    let child = pair.slave.spawn_command(command).unwrap();
    drop(pair.slave);
    state.session_maps.sessions.insert(
        session_id.into(),
        Mutex::new(PtySession {
            launch_receipt: None,
            writer: Arc::new(Mutex::new(writer)),
            master: pair.master,
            _child: child,
            paused: Arc::new(AtomicBool::new(false)),
            worktree: None,
            initial_cwd: None,
            cwd: None,
            display_name: None,
            display_name_is_custom: false,
            display_name_from_spawn: false,
            is_remote: false,
            shell: "python3".into(),
        }),
    );
    install_test_grid(&state, session_id, 24, 80, 1000);
    let silence = Arc::new(Mutex::new(SilenceState::new()));
    let mut processor = ChunkProcessor::new(None, None);
    // Use the real masking entry point, with a synthetic non-sensitive value.
    processor.secret_mask.push(
        "",
        vec![zeroize::Zeroizing::new("prefix-private-value".into())],
    );
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    let mut output = String::new();
    let mut bytes = [0; 4096];
    loop {
        match reader.read(&mut bytes) {
            Ok(0) => break,
            Ok(count) => {
                let data = escapes.push(utf8.push(&bytes[..count]));
                output.push_str(&data);
                processor.process_chunk(&data, &silence, session_id, &state);
            }
            // Linux reports the final slave close as EIO; macOS returns EOF.
            Err(error) if error.raw_os_error() == Some(libc::EIO) => break,
            Err(error) => panic!("PTY read: {error}"),
        }
    }
    let (_, session) = state.session_maps.sessions.remove(session_id).unwrap();
    let status = session.into_inner()._child.wait().unwrap();
    assert!(status.success(), "{output}");
    let result = output.split("CURSOR-RESULT:").nth(1).unwrap();
    let (reply, elapsed) = result.trim().split_once(':').unwrap();
    assert_eq!(reply, "1b5b313b3252", "{output}");
    let elapsed: f64 = elapsed.parse().unwrap();
    assert!(elapsed < 1.0, "cursor reply took {elapsed}s: {output}");
}

// Catches: an accepted tool still running suppresses a second permission in the same turn.
#[tokio::test]
async fn claude_permission_answer_before_tool_result_allows_next_permission() {
    let sid = "claude-permission-next-before-result";
    let (state, mut processor) = claude_permission_state(sid);
    let receipts = recorded_claude_permissions("accept");
    for receipt in &receipts[1..4] {
        feed_claude_permission(&state, &mut processor, sid, receipt);
    }
    assert!(await_session(&state, sid, |s| s.awaiting_input).await);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    let capture = crate::pty_capture::decode_capture(include_bytes!(
        "../fixtures/agent_prompts/claude-2627-permission-accept.tcap"
    ))
    .unwrap();
    let silence = test_session_silence(&state, sid);
    let mut answered = false;
    for record in capture.records {
        match record.direction {
            crate::pty_capture::CaptureDirection::Output => {
                let data = escapes.push(utf8.push(&record.data));
                let clean: &str = &data;
                processor.process_chunk(clean, &silence, sid, &state);
                tokio::task::yield_now().await;
            }
            crate::pty_capture::CaptureDirection::Input => {
                let input = std::str::from_utf8(&record.data).unwrap();
                if input == "\r" {
                    assert!(await_session(&state, sid, |s| s.choice_prompt.is_some()).await);
                    crate::mcp_http::session::apply_input_bookkeeping(&state, sid, input);
                    answered = true;
                    break;
                }
            }
            // Fixture replays carry no emulator replies.
            crate::pty_capture::CaptureDirection::Reply => {}
        }
    }
    assert!(
        answered,
        "recorded native Enter must resolve the first permission"
    );
    assert!(
        !state
            .session_maps
            .session_states
            .get(sid)
            .unwrap()
            .awaiting_input
    );
    // First tool has started, not finished; the next tool needs a separate decision.
    processor.process_chunk("\x1b[2J\x1b[H", &silence, sid, &state);
    tokio::task::yield_now().await;
    let mut next_tool = receipts[2].clone();
    next_tool["tool_use_id"] = "next-parallel-tool".into();
    next_tool["tool_input"]["command"] = "touch second-proof.txt".into();
    let mut next_permission = receipts[3].clone();
    next_permission["tool_input"] = next_tool["tool_input"].clone();
    feed_claude_permission(&state, &mut processor, sid, &next_tool);
    feed_claude_permission(&state, &mut processor, sid, &next_permission);
    assert!(
        await_session(&state, sid, |s| s.awaiting_input).await,
        "answering first permission must allow the next native permission before first tool completes"
    );
}

// ---- 2634-ea5b: structured question and plan approval owners ---------------

/// The native hook stdin that Claude Code 2.1.316 gave TUIC's hook for `name`.
fn recorded_claude_question_receipts(name: &str) -> Vec<serde_json::Value> {
    let text = match name {
        "ask-multiselect" => {
            include_str!("../fixtures/agent_hook_payload/claude-ask-multiselect-2.1.316.jsonl")
        }
        "plan-approve" => {
            include_str!("../fixtures/agent_hook_payload/claude-plan-approve-2.1.316.jsonl")
        }
        "plan-reject" => {
            include_str!("../fixtures/agent_hook_payload/claude-plan-reject-2.1.316.jsonl")
        }
        _ => panic!("unknown recording {name}"),
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The frames TUIC's generated Claude hook writes for one receipt, from the
/// recorded owner. Same encoding as `claude_hook_frames`, other owner.
fn recorded_owner_hook_frames(event: &serde_json::Value) -> String {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(event.to_string());
    let mut frames = String::new();
    for piece in encoded.as_bytes().chunks(768) {
        let piece = std::str::from_utf8(piece).unwrap();
        frames.push_str(&format!(
            "\x1b]7770;claude-hook=rec-2634-owner:7:{piece}\x1b\\"
        ));
    }
    frames.push_str("\x1b]7770;claude-hook=rec-2634-owner:7:\x1b\\");
    frames
}

/// A recorded `agent` session that owns the recorded TUIC session id. Claude
/// runs with TUIC's hooks; ego writes its own native frames.
fn recorded_question_state(
    sid: &str,
    agent: &str,
    rows: u16,
    cols: u16,
) -> (Arc<AppState>, ChunkProcessor) {
    let state = accumulating_state(sid);
    state.config.write().progress_tracking = false;
    agent_session(&state, sid, SHELL_IDLE);
    {
        let mut session = state.session_maps.session_states.get_mut(sid).unwrap();
        session.agent_type = Some(agent.into());
        session.hook_instrumented = agent == "claude";
    }
    install_test_grid(&state, sid, rows, cols, 1000);
    (
        state,
        ChunkProcessor::new(None, Some("rec-2634-owner".into())),
    )
}

/// Replay a recorded capture through the production reader and the production
/// input bookkeeping. `on_input` runs before each recorded keypress is applied.
async fn replay_recorded_question(
    state: &Arc<AppState>,
    processor: &mut ChunkProcessor,
    sid: &str,
    capture: tuic_terminal::pty_capture::DecodedCapture,
    mut on_input: impl FnMut(&AppState, usize),
) {
    let silence = test_session_silence(state, sid);
    let mut utf8 = Utf8ReadBuffer::new();
    let mut escapes = EscapeAwareBuffer::new();
    let mut inputs = 0;
    for record in capture.records {
        if record.direction == crate::pty_capture::CaptureDirection::Input {
            tokio::task::yield_now().await;
            on_input(state, inputs);
            inputs += 1;
            crate::mcp_http::session::apply_input_bookkeeping(
                state,
                sid,
                std::str::from_utf8(&record.data).unwrap(),
            );
        } else {
            let data = escapes.push(utf8.push(&record.data));
            let clean: &str = &data;
            processor.process_chunk(clean, &silence, sid, state);
            tokio::task::yield_now().await;
        }
    }
    assert!(inputs > 0, "the capture must hold the recorded answer");
}

/// The client snapshot of `sid`, as `GET /sessions` and the desktop poll see it.
fn snapshot(state: &AppState, sid: &str) -> crate::state::SessionState {
    state
        .session_state_with_shell(sid)
        .expect("session snapshot")
}

/// One recorded ego 0.4.3 `agent-event` frame (`ego-question-answer-2634.tcap`).
fn recorded_ego_frame(event: &str) -> String {
    use base64::Engine;
    let capture =
        crate::pty_capture::decode_capture(&agent_prompt_fixture("ego-question-answer-2634.tcap"))
            .unwrap();
    let raw: Vec<u8> = capture.records.into_iter().flat_map(|r| r.data).collect();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    raw.split("\x1b]7770;agent-event=")
        .skip(1)
        .map(|rest| rest.split('\x1b').next().unwrap().to_owned())
        .find(|payload| {
            let json: serde_json::Value = serde_json::from_slice(
                &base64::engine::general_purpose::STANDARD
                    .decode(payload)
                    .unwrap(),
            )
            .unwrap();
            json["event"] == event
        })
        .map(|payload| format!("\x1b]7770;agent-event={payload}\x1b\\"))
        .expect("recorded frame")
}

/// Cursor visibility the next emitted grid frame carries (header byte 6, bit 0).
fn frame_cursor_visible(state: &AppState, session_id: &str) -> bool {
    let frame = state
        .grid
        .vt_log_buffers
        .get(session_id)
        .expect("session grid")
        .lock()
        .serialize_full_frame();
    frame[6] & 0x01 != 0
}

/// An agent CLI mid-redraw: it hid the cursor (DECTCEM) and parked it inside
/// its status text, as a recorded Claude redraw did at row 8, column 69.
#[cfg(unix)]
fn hidden_cursor_grid() -> VtLogBuffer {
    let mut vt = VtLogBuffer::new(24, 80, 1000);
    vt.process(b"\x1b[?25l\x1b[9;1H  Reverting temporary include in core_tests.r\x1b[9;47H");
    vt
}

/// Recorded question captures must reach the shared awaiting state without
/// consulting or regenerating any replay golden.
fn assert_recorded_question_awaits(fixture: &str, agent: &str, title: &str) {
    let mut awaiting = false;
    replay_native_question(fixture, agent, |_, session| {
        awaiting |= session.awaiting_input
            && session.question_confident
            && session
                .question_text
                .as_deref()
                .is_some_and(|text| text.contains(title));
    });
    assert!(
        awaiting,
        "{fixture}: recorded question must reach shared awaiting state"
    );
}
