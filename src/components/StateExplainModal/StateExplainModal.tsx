import { type Component, createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "../../invoke";
import { appLogger } from "../../stores/appLogger";
import { registerModal } from "../../stores/modalStack";
import { writeClipboard } from "../../utils/clipboard";
import type { TerminalActivity } from "../../utils/terminalVisualState";
import { Button } from "../ui/Button";
import s from "./StateExplainModal.module.css";

interface RankedSource {
	rank: string;
	source: string;
}
interface EvidenceSnapshot {
	rank: string;
	source: string;
	age_ms: number;
}
interface AgentExplain {
	agent_type: string | null;
	/** Foreground-ownership model (#f3de): where the identity came from and
	 *  who owns the terminal now. */
	agent_type_from_run_config: boolean;
	agent_foreground_observed: boolean;
	spawn_root_role: "unknown" | "shell" | "direct_program";
	foreground_input_blocked: boolean;
	hook_instrumented: boolean;
	hook_state_seen: boolean;
	has_ready_screen_adapter: boolean;
}
interface VisibleExplain {
	shell_state: string | null;
	agent_state: string | null;
	agent_state_rung: string;
	awaiting_input: boolean;
	question_confident: boolean;
	choice_prompt_present: boolean;
	background_work: boolean;
	declared_background_work: boolean;
	rate_limited: boolean;
	queued_commands: number;
	turn_epoch: number;
	active_sub_tasks: number;
}
interface EvidenceExplain {
	busy: EvidenceSnapshot | null;
	idle: EvidenceSnapshot | null;
	awaiting: EvidenceSnapshot | null;
	activity_seen: boolean;
	idle_confirmed: boolean;
	shell_is_busy: boolean;
	decide_now: string | null;
}
interface ScreenExplain {
	cached_activity: string;
	screen_ready_pending_since_ms: number | null;
	skipped_by_protocol_authority: boolean;
	no_adapter_for_agent: boolean;
}
interface SilenceExplain {
	last_output_ms_ago: number | null;
	last_chunk_ms_ago: number;
	threshold_ms: number;
	threshold_reason: string;
	remaining_before_fire_ms: number | null;
	startup_settled: boolean;
	last_status_line_ms_ago: number | null;
}
interface NotificationExplain {
	notification_type: string | null;
	has_message: boolean;
	shell_already_idle: boolean;
	confident: boolean | null;
	suppressed: boolean;
	age_ms: number;
}
/** `epoch_flags.declared_background_work`: the raw declaration plus what the state
 *  ladder actually did with it (see `pty/explain.rs`'s `DeclaredWorkExplain`). */
interface DeclaredWorkExplain {
	declared: boolean;
	declared_turn_epoch: number;
	applies_now: boolean;
	age_ms: number | null;
	breakdown_source: "summary" | "statuses_only" | "none";
	non_teammate_running: number | null;
	teammate_running: number | null;
	teammates_busy: boolean;
	unlinked_teammates: number | null;
	consistent_with_visible: boolean;
	counts_now: boolean;
}
interface TeammateExplain {
	session_id: string;
	shell_state: string | null;
	busy: boolean;
}
/** The recorded lead/teammate linkage, in both directions. */
interface SwarmExplain {
	lead_session_id: string | null;
	teammates: TeammateExplain[];
}
interface TrailEntryExplain {
	seq: number;
	age_ms: number;
	kind: string;
	rank: string | null;
	source: string | null;
	accepted: boolean;
	forced: boolean;
	outranked_by: RankedSource | null;
}

/** Backend `explain_session_state` response — mirrors `pty/explain.rs`'s
 *  `SessionStateExplain` verbatim, snake_case, on both transports. Some
 *  sections (`holds`, `epoch_flags.completion_declared`) aren't rendered here
 *  yet; add fields as the modal grows rather than widening this interface
 *  speculatively. `epoch_flags`/`swarm` are optional: a payload from a backend
 *  that predates them must still render. */
export interface SessionStateExplain {
	session_id: string;
	captured_at_ms: number;
	agent: AgentExplain;
	visible: VisibleExplain;
	evidence: EvidenceExplain;
	epoch_flags?: { declared_background_work: DeclaredWorkExplain };
	swarm?: SwarmExplain | null;
	screen: ScreenExplain;
	silence: SilenceExplain;
	notification: NotificationExplain | null;
	trail: TrailEntryExplain[];
}

function fmtMs(ms: number | null | undefined): string {
	if (ms == null) return "—";
	if (ms < 1000) return `${ms}ms`;
	return `${(ms / 1000).toFixed(1)}s`;
}

function fmtBool(b: boolean): string {
	return b ? "true" : "false";
}

function fmtEvidence(e: EvidenceSnapshot | null): string {
	if (!e) return "none";
	return `${e.rank} · ${e.source} (${fmtMs(e.age_ms)} ago)`;
}

/** Troubleshooting dump: why a session's status badge is what it is.
 *  Fetches `explain_session_state` on mount and renders the chain top to
 *  bottom — evidence/decision, agent & screen bookkeeping, the silence
 *  timer, the last notification classification, then the raw decision
 *  trail — ending with an explicit check of whether the frontend's own
 *  badge (the projected `terminalActivityOf` value the real badge renders)
 *  agrees with the backend's `agent_state`. That disagreement is sometimes
 *  by design (a stale snapshot, the OS-heuristic background carve-out), not
 *  a bug, but is exactly the kind of thing worth surfacing rather than
 *  hiding when someone is staring at a badge that looks wrong. */
export const StateExplainModal: Component<{
	sessionId: string;
	/** What the terminal's badge renders (`terminalActivityOf`). */
	activity: TerminalActivity;
	isRateLimited: boolean;
	onClose: () => void;
}> = (props) => {
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);
	const [explain, setExplain] = createSignal<SessionStateExplain | null>(null);
	const [copied, setCopied] = createSignal(false);

	onMount(async () => {
		try {
			const result = await invoke<SessionStateExplain | null>("explain_session_state", {
				sessionId: props.sessionId,
			});
			if (!result) {
				setError("Session not found — it may have exited.");
			} else {
				setExplain(result);
			}
		} catch (e) {
			setError(String(e));
			appLogger.error("state-explain", "explain_session_state failed", { error: String(e) });
		} finally {
			setLoading(false);
		}
	});

	const frontendBadge = (): string => (props.isRateLimited ? "rate_limited" : props.activity);

	/** The `agent_state` values each rendered activity stands for. */
	const AGENT_STATES_FOR: Partial<Record<TerminalActivity, readonly string[]>> = {
		busy: ["working"],
		background: ["working"],
		stalled: ["working"],
		question: ["awaiting_input"],
		// The badge maps a completed turn to the idle dot.
		idle: ["idle", "completed"],
	};

	/** Whether the frontend badge and the backend `agent_state` disagree in a
	 *  way that ISN'T a documented carve-out. `rate_limited`/`"error"` are
	 *  orthogonal axes `agent_state`
	 *  has no concept of at all (rate-limiting and API errors aren't part of
	 *  the busy/idle/awaiting ladder), so they must never read as a
	 *  disagreement — code review caught that every rate-limited session
	 *  previously showed a false-positive mismatch banner. The remaining
	 *  carve-out is idle-with-background-work collapsing "working" to "idle"
	 *  for a ready composer. */
	const disagrees = (ex: SessionStateExplain): boolean => {
		if (props.isRateLimited) return false;
		const fe = props.activity;
		const expected = AGENT_STATES_FOR[fe];
		// `error` and `default` (no snapshot yet) have no ladder counterpart.
		if (!expected) return false;
		// A plain shell has no agent_type, so agent_state is legitimately
		// null (see agent_state_rung: "no_agent_type") while the frontend
		// badge still reports a normal shell idle/working state — the two
		// axes aren't comparable here at all, not disagreeing. Without this,
		// every non-agent terminal would show the mismatch banner.
		if (ex.visible.agent_state_rung === "no_agent_type") return false;
		const be = ex.visible.agent_state;
		if (be !== null && expected.includes(be)) return false;
		if (fe === "idle" && be === "working" && ex.visible.background_work) return false;
		return true;
	};

	let copiedTimeout: ReturnType<typeof setTimeout> | undefined;
	onCleanup(() => clearTimeout(copiedTimeout));

	const handleCopy = async () => {
		const ex = explain();
		if (!ex) return;
		await writeClipboard(JSON.stringify(ex, null, 2));
		setCopied(true);
		clearTimeout(copiedTimeout);
		copiedTimeout = setTimeout(() => setCopied(false), 1500);
	};

	registerModal(props.onClose);

	return (
		<div class={s.overlay} onClick={props.onClose}>
			<div class={s.modal} onClick={(e) => e.stopPropagation()}>
				<div class={s.header}>
					<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
						<path d="M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1Zm0 1.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11ZM7.25 7h1.5v5h-1.5V7Zm0-2.5h1.5V6h-1.5V4.5Z" />
					</svg>
					<span class={s.title}>Explain state — {props.sessionId.slice(0, 8)}</span>
					<Button size="compact" class={s.copyBtn} onClick={handleCopy} disabled={!explain()}>
						{copied() ? "Copied" : "Copy as JSON"}
					</Button>
					<Button shape="icon" variant="ghost" class={s.close} onClick={props.onClose} title="Close" aria-label="Close">
						&times;
					</Button>
				</div>

				<div class={s.body}>
					<Show when={loading()}>
						<div class={s.loading}>
							<span class={s.spinner} />
							Loading…
						</div>
					</Show>
					<Show when={error()}>{(msg) => <div class={s.error}>{msg()}</div>}</Show>
					<Show when={explain()}>
						{(exAccessor) => {
							const ex = exAccessor();
							// A memo, not a const: the badge inputs are props that keep changing
							// while the modal is open, and the banner must follow them.
							const mismatch = createMemo(() => disagrees(ex));
							const declared = () => ex.epoch_flags?.declared_background_work;
							return (
								<>
									<Show when={mismatch()}>
										<div class={s.banner}>
											Frontend badge (<strong>{frontendBadge()}</strong>) disagrees with backend{" "}
											<code>agent_state</code> (<strong>{ex.visible.agent_state ?? "null"}</strong>). Check{" "}
											<code>agent_state_rung</code> below — this can be by design, but is worth double-checking.
										</div>
									</Show>

									<div class={s.section}>
										<div class={s.sectionTitle}>Visible</div>
										<dl class={s.grid}>
											<dt>shell_state</dt>
											<dd>{ex.visible.shell_state ?? "—"}</dd>
											<dt>agent_state</dt>
											<dd>{ex.visible.agent_state ?? "—"}</dd>
											<dt>agent_state_rung</dt>
											<dd>{ex.visible.agent_state_rung}</dd>
											<dt>frontend badge</dt>
											<dd class={mismatch() ? s.badgeMismatch : undefined}>{frontendBadge()}</dd>
											<dt>awaiting_input</dt>
											<dd>
												{fmtBool(ex.visible.awaiting_input)}
												{ex.visible.choice_prompt_present ? " (choice prompt)" : ""}
												{ex.visible.awaiting_input && !ex.visible.question_confident ? " (low-confidence)" : ""}
											</dd>
											<dt>background_work / declared</dt>
											<dd>
												{fmtBool(ex.visible.background_work)} / {fmtBool(ex.visible.declared_background_work)}
											</dd>
											<dt>rate_limited</dt>
											<dd>
												{fmtBool(ex.visible.rate_limited)}
												{ex.visible.rate_limited
													? ' — orthogonal to agent_state; frontend badge always reads "rate_limited" here, not a mismatch'
													: ""}
											</dd>
											<dt>turn_epoch</dt>
											<dd>{ex.visible.turn_epoch}</dd>
										</dl>
									</div>

									<Show when={declared()?.declared}>
										{(_) => {
											const d = () => declared() as DeclaredWorkExplain;
											return (
												<div class={s.section}>
													<div class={s.sectionTitle}>Declared background work</div>
													<Show when={!d().consistent_with_visible}>
														<div class={s.banner}>
															Captured mid-change: a teammate changed state between two reads, so{" "}
															<code>counts_now</code> and the visible value disagree. Re-open this dialog.
														</div>
													</Show>
													<dl class={s.grid}>
														<dt>counts_now</dt>
														<dd class={d().counts_now ? s.badgeMismatch : undefined}>
															{fmtBool(d().counts_now)}
															{d().counts_now ? " — holds the session working" : " — does not hold it working"}
														</dd>
														<dt>applies_now / epoch</dt>
														<dd>
															{fmtBool(d().applies_now)} (declared for epoch {d().declared_turn_epoch})
														</dd>
														<dt>declared</dt>
														<dd>{fmtMs(d().age_ms)} ago</dd>
														<dt>breakdown</dt>
														<dd>{d().breakdown_source}</dd>
														<dt>running (other / teammates)</dt>
														<dd>
															{d().non_teammate_running ?? "—"} / {d().teammate_running ?? "—"}
														</dd>
														<dt>teammates_busy</dt>
														<dd>{fmtBool(d().teammates_busy)}</dd>
														<dt>unlinked_teammates</dt>
														<dd class={(d().unlinked_teammates ?? 0) > 0 ? s.badgeMismatch : undefined}>
															{d().unlinked_teammates ?? "—"}
															{(d().unlinked_teammates ?? 0) > 0
																? " — declared running but no linked pane accounts for them (counts as working)"
																: ""}
														</dd>
													</dl>
												</div>
											);
										}}
									</Show>

									<Show when={ex.swarm}>
										{(swarmAccessor) => {
											const swarm = swarmAccessor();
											return (
												<div class={s.section}>
													<div class={s.sectionTitle}>Swarm</div>
													<dl class={s.grid}>
														<Show when={swarm.lead_session_id}>
															<dt>lead</dt>
															<dd>{swarm.lead_session_id?.slice(0, 8)}</dd>
														</Show>
														<For each={swarm.teammates}>
															{(t) => (
																<>
																	<dt>teammate {t.session_id.slice(0, 8)}</dt>
																	<dd>{t.shell_state ?? "closed"}</dd>
																</>
															)}
														</For>
													</dl>
												</div>
											);
										}}
									</Show>

									<div class={s.section}>
										<div class={s.sectionTitle}>Evidence &amp; decision</div>
										<dl class={s.grid}>
											<dt>busy</dt>
											<dd>{fmtEvidence(ex.evidence.busy)}</dd>
											<dt>idle</dt>
											<dd>{fmtEvidence(ex.evidence.idle)}</dd>
											<dt>awaiting</dt>
											<dd>{fmtEvidence(ex.evidence.awaiting)}</dd>
											<dt>decide_now</dt>
											<dd>{ex.evidence.decide_now ?? "none (no transition proposed)"}</dd>
											<dt>idle_confirmed</dt>
											<dd>{fmtBool(ex.evidence.idle_confirmed)}</dd>
										</dl>
									</div>

									<div class={s.section}>
										<div class={s.sectionTitle}>Agent &amp; screen</div>
										<dl class={s.grid}>
											<dt>agent_type</dt>
											<dd>{ex.agent.agent_type ?? "—"}</dd>
											<dt>from run config / fg observed</dt>
											<dd>
												{fmtBool(ex.agent.agent_type_from_run_config)} / {fmtBool(ex.agent.agent_foreground_observed)}
											</dd>
											<dt>spawn root / input blocked</dt>
											<dd>
												{ex.agent.spawn_root_role} / {fmtBool(ex.agent.foreground_input_blocked)}
											</dd>
											<dt>hook_instrumented / seen</dt>
											<dd>
												{fmtBool(ex.agent.hook_instrumented)} / {fmtBool(ex.agent.hook_state_seen)}
											</dd>
											<dt>has_ready_screen_adapter</dt>
											<dd class={!ex.agent.has_ready_screen_adapter ? s.badgeMismatch : undefined}>
												{fmtBool(ex.agent.has_ready_screen_adapter)}
												{!ex.agent.has_ready_screen_adapter
													? " — this agent can never go idle from a screen adapter alone"
													: ""}
											</dd>
											<dt>cached screen activity</dt>
											<dd>{ex.screen.cached_activity}</dd>
											<dt>skipped_by_protocol_authority</dt>
											<dd>{fmtBool(ex.screen.skipped_by_protocol_authority)}</dd>
										</dl>
									</div>

									<div class={s.section}>
										<div class={s.sectionTitle}>Silence timer</div>
										<dl class={s.grid}>
											<dt>last_output</dt>
											<dd>{fmtMs(ex.silence.last_output_ms_ago)} ago</dd>
											<dt>threshold</dt>
											<dd>
												{fmtMs(ex.silence.threshold_ms)} ({ex.silence.threshold_reason})
											</dd>
											<dt>remaining_before_fire</dt>
											<dd>{fmtMs(ex.silence.remaining_before_fire_ms)}</dd>
										</dl>
									</div>

									<Show when={ex.notification}>
										{(nAccessor) => {
											const n = nAccessor();
											return (
												<div class={s.section}>
													<div class={s.sectionTitle}>Last notification classification</div>
													<dl class={s.grid}>
														<dt>notification_type</dt>
														<dd>{n.notification_type ?? "—"}</dd>
														<dt>confident</dt>
														<dd>{n.confident === null ? "—" : fmtBool(n.confident)}</dd>
														<dt>suppressed</dt>
														<dd>{fmtBool(n.suppressed)}</dd>
														<dt>age</dt>
														<dd>{fmtMs(n.age_ms)} ago</dd>
													</dl>
												</div>
											);
										}}
									</Show>

									<div class={s.section}>
										<div class={s.sectionTitle}>Decision trail ({ex.trail.length})</div>
										<div class={s.trailList}>
											<For each={ex.trail}>
												{(entry) => (
													<div class={`${s.trailEntry} ${!entry.accepted ? s.rejected : ""}`}>
														<span class={s.trailAge}>{fmtMs(entry.age_ms)} ago</span>
														<span class={s.trailKind}>{entry.kind}</span>
														<span class={s.trailDetail}>
															{entry.rank ?? ""} {entry.source ?? ""}
															{entry.forced ? " (forced)" : ""}
															{!entry.accepted && entry.outranked_by
																? ` — rejected, outranked by ${entry.outranked_by.rank} ${entry.outranked_by.source}`
																: ""}
														</span>
													</div>
												)}
											</For>
										</div>
									</div>
								</>
							);
						}}
					</Show>
				</div>

				<div class={s.footer}>captured {new Date().toLocaleTimeString()}</div>
			</div>
		</div>
	);
};
