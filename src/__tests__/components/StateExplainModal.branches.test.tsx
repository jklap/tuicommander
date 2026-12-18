import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke } from "../mocks/tauri";
import "../mocks/tauri";

const writeClipboard = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
vi.mock("../../utils/clipboard", () => ({ writeClipboard }));

import { type SessionStateExplain, StateExplainModal } from "../../components/StateExplainModal/StateExplainModal";
import type { TerminalActivity } from "../../utils/terminalVisualState";

const BASE: SessionStateExplain = {
	session_id: "abc12345-def6-7890",
	captured_at_ms: 1,
	agent: {
		agent_type: null,
		agent_type_from_run_config: false,
		agent_foreground_observed: false,
		spawn_root_role: "unknown",
		foreground_input_blocked: false,
		hook_instrumented: false,
		hook_state_seen: false,
		has_ready_screen_adapter: false,
	},
	visible: {
		shell_state: null,
		agent_state: null,
		agent_state_rung: "no_agent_type",
		awaiting_input: false,
		question_confident: false,
		choice_prompt_present: false,
		background_work: false,
		declared_background_work: false,
		rate_limited: false,
		queued_commands: 0,
		turn_epoch: 0,
		active_sub_tasks: 0,
	},
	evidence: {
		busy: null,
		idle: null,
		awaiting: null,
		activity_seen: false,
		idle_confirmed: false,
		shell_is_busy: false,
		decide_now: "idle",
	},
	screen: {
		cached_activity: "none",
		screen_ready_pending_since_ms: null,
		skipped_by_protocol_authority: false,
		no_adapter_for_agent: true,
	},
	silence: {
		last_output_ms_ago: null,
		last_chunk_ms_ago: 10,
		threshold_ms: 5,
		threshold_reason: "x",
		remaining_before_fire_ms: null,
		startup_settled: true,
		last_status_line_ms_ago: null,
	},
	notification: null,
	trail: [
		{ seq: 0, age_ms: 5, kind: "busy", rank: null, source: null, accepted: true, forced: true, outranked_by: null },
		{
			seq: 1,
			age_ms: 5,
			kind: "idle",
			rank: "screen",
			source: "s",
			accepted: false,
			forced: false,
			outranked_by: null,
		},
	],
};

const DECLARED = {
	declared: true,
	declared_turn_epoch: 2,
	applies_now: true,
	age_ms: 2500,
	breakdown_source: "summary" as const,
	non_teammate_running: 1,
	teammate_running: 2,
	teammates_busy: true,
	unlinked_teammates: 3,
	consistent_with_visible: false,
	counts_now: true,
};

function renderModal(
	ex: SessionStateExplain | null,
	opts: { activity?: TerminalActivity; isRateLimited?: boolean } = {},
) {
	mockInvoke.mockResolvedValue(ex);
	return render(() => (
		<StateExplainModal
			sessionId="abc12345-def6-7890"
			activity={opts.activity ?? "default"}
			isRateLimited={opts.isRateLimited ?? false}
			onClose={vi.fn()}
		/>
	));
}

describe("StateExplainModal branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
	});
	afterEach(() => {
		cleanup();
		vi.useRealTimers();
	});

	it("renders null/empty fields with fallbacks", async () => {
		const { container } = renderModal(BASE);
		await waitFor(() => expect(container.textContent).toContain("Decision trail (2)"));
		expect(container.textContent).not.toContain("none (no transition proposed)");
		expect(container.textContent).toContain("this agent can never go idle from a screen adapter alone");
		expect(container.textContent).toContain("(forced)");
		expect(container.textContent).not.toContain("rejected, outranked by");
	});

	it("renders declared background work with unlinked teammates and mid-change banner", async () => {
		const { container } = renderModal({
			...BASE,
			epoch_flags: { declared_background_work: DECLARED },
			visible: { ...BASE.visible, awaiting_input: true, choice_prompt_present: true, rate_limited: true },
		});
		await waitFor(() => expect(container.textContent).toContain("Declared background work"));
		expect(container.textContent).toContain("Captured mid-change");
		expect(container.textContent).toContain("holds the session working");
		expect(container.textContent).toContain("no linked pane accounts for them");
		expect(container.textContent).toContain("(choice prompt)");
		expect(container.textContent).toContain("(low-confidence)");
		expect(container.textContent).toContain("orthogonal to agent_state");
	});

	it("renders declared work with null counts and counts_now false", async () => {
		const { container } = renderModal({
			...BASE,
			epoch_flags: {
				declared_background_work: {
					...DECLARED,
					consistent_with_visible: true,
					counts_now: false,
					age_ms: null,
					non_teammate_running: null,
					teammate_running: null,
					unlinked_teammates: null,
				},
			},
		});
		await waitFor(() => expect(container.textContent).toContain("Declared background work"));
		expect(container.textContent).not.toContain("Captured mid-change");
		expect(container.textContent).toContain("does not hold it working");
		expect(container.textContent).not.toContain("no linked pane accounts");
	});

	it("omits declared section when not declared", async () => {
		const { container } = renderModal({
			...BASE,
			epoch_flags: { declared_background_work: { ...DECLARED, declared: false } },
		});
		await waitFor(() => expect(container.textContent).toContain("Decision trail"));
		expect(container.textContent).not.toContain("Declared background work");
	});

	it("renders swarm with lead and teammates (closed and open)", async () => {
		const { container } = renderModal({
			...BASE,
			swarm: {
				lead_session_id: "leadlead-1234",
				teammates: [
					{ session_id: "mate0001-aaaa", shell_state: null, busy: false },
					{ session_id: "mate0002-bbbb", shell_state: "busy", busy: true },
				],
			},
		});
		await waitFor(() => expect(container.textContent).toContain("Swarm"));
		expect(container.textContent).toContain("leadlead");
		expect(container.textContent).toContain("closed");
		expect(container.textContent).toContain("busy");
	});

	it("renders swarm without a lead", async () => {
		const { container } = renderModal({ ...BASE, swarm: { lead_session_id: null, teammates: [] } });
		await waitFor(() => expect(container.textContent).toContain("Swarm"));
		expect(container.textContent).not.toContain("lead");
	});

	it("renders notification classification with null and set values", async () => {
		const first = renderModal({
			...BASE,
			notification: {
				notification_type: null,
				has_message: false,
				shell_already_idle: false,
				confident: null,
				suppressed: false,
				age_ms: 2000,
			},
		});
		await waitFor(() => expect(first.container.textContent).toContain("Last notification classification"));
		expect(first.container.textContent).toContain("2.0s ago");
		cleanup();
		const second = renderModal({
			...BASE,
			notification: {
				notification_type: "permission_prompt",
				has_message: true,
				shell_already_idle: true,
				confident: true,
				suppressed: true,
				age_ms: 10,
			},
		});
		await waitFor(() => expect(second.container.textContent).toContain("permission_prompt"));
		expect(second.container.textContent).toContain("10ms ago");
	});

	it("does not flag a mismatch for activities without a ladder counterpart", async () => {
		const { container } = renderModal(
			{ ...BASE, visible: { ...BASE.visible, agent_state: "idle", agent_state_rung: "x" } },
			{ activity: "error" },
		);
		await waitFor(() => expect(container.textContent).toContain("Decision trail"));
		expect(container.textContent).not.toContain("disagrees with backend");
	});

	it("does not flag a mismatch for plain shells (no_agent_type rung)", async () => {
		const { container } = renderModal(BASE, { activity: "busy" });
		await waitFor(() => expect(container.textContent).toContain("Decision trail"));
		expect(container.textContent).not.toContain("disagrees with backend");
	});

	it("flags mismatch when backend agent_state is null for a ladder activity", async () => {
		const { container } = renderModal(
			{ ...BASE, visible: { ...BASE.visible, agent_state: null, agent_state_rung: "x" } },
			{ activity: "question" },
		);
		await waitFor(() => expect(container.textContent).toContain("disagrees with backend"));
		expect(container.textContent).toContain("null");
	});

	it("idle badge with working backend and background_work is a carve-out", async () => {
		const { container } = renderModal(
			{ ...BASE, visible: { ...BASE.visible, agent_state: "working", agent_state_rung: "x", background_work: true } },
			{ activity: "idle" },
		);
		await waitFor(() => expect(container.textContent).toContain("Decision trail"));
		expect(container.textContent).not.toContain("disagrees with backend");
	});

	it("shows an error and logs when the invoke rejects", async () => {
		mockInvoke.mockRejectedValue("boom");
		const { container } = render(() => (
			<StateExplainModal sessionId="abc12345" activity="default" isRateLimited={false} onClose={vi.fn()} />
		));
		await waitFor(() => expect(container.textContent).toContain("boom"));
	});

	it("copy button is a no-op until loaded, then writes JSON and resets label", async () => {
		vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
		const { container, getByText } = renderModal(BASE);
		await vi.waitFor(() => expect(container.textContent).toContain("Decision trail"));
		fireEvent.click(getByText("Copy as JSON"));
		await vi.waitFor(() => expect(getByText("Copied")).not.toBeNull());
		expect(writeClipboard).toHaveBeenCalledTimes(1);
		fireEvent.click(getByText("Copied"));
		await vi.waitFor(() => expect(writeClipboard).toHaveBeenCalledTimes(2));
		vi.advanceTimersByTime(1600);
		await vi.waitFor(() => expect(getByText("Copy as JSON")).not.toBeNull());
	});
});
