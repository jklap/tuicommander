import { render } from "@solidjs/testing-library";
import { describe, expect, it, vi } from "vitest";
import { SessionPicker } from "../../components/SessionDiffTab/SessionPicker";
import type { SessionSummary } from "../../types/sessionDiff";

function summary(overrides: Partial<SessionSummary>): SessionSummary {
	return {
		session_id: "abcdef1234567890",
		transcript_path: "/x.jsonl",
		cwd: "/repo",
		git_branch: "main",
		started_at: null,
		ended_at: null,
		title: null,
		last_prompt: null,
		size_bytes: 100,
		edit_count: null,
		file_count: null,
		has_subagents: false,
		tuic_session_id: null,
		...overrides,
	};
}

const TRIGGER = "Choose which Claude Code session to review";

function renderPicker(sessions: SessionSummary[], selectedId: string | null, liveId: string | null = null) {
	return render(() => (
		<SessionPicker
			sessions={sessions}
			selectedId={selectedId}
			liveId={liveId}
			loading={false}
			onSelect={vi.fn()}
			onRefresh={vi.fn()}
		/>
	));
}

describe("SessionPicker label fallbacks", () => {
	it("falls back to the first 8 chars of the session id when there is no title or prompt", () => {
		const { getByTitle } = renderPicker([summary({})], "abcdef1234567890");
		expect(getByTitle(TRIGGER).textContent).toContain("abcdef12");
		expect(getByTitle(TRIGGER).textContent).not.toContain("abcdef1234");
	});

	it("uses the last prompt (truncated to 60 chars) when there is no title", () => {
		const long = "x".repeat(100);
		const { getByTitle } = renderPicker([summary({ title: "   ", last_prompt: long })], "abcdef1234567890");
		const text = getByTitle(TRIGGER).textContent ?? "";
		expect(text).toContain("x".repeat(60));
		expect(text).not.toContain("x".repeat(61));
	});

	it("omits the counts when edit_count is null, and defaults file_count to 0 when only that is null", () => {
		const a = renderPicker([summary({ title: "T" })], "abcdef1234567890");
		expect(a.getByTitle(TRIGGER).textContent).not.toContain("edits");
		a.unmount();
		const b = renderPicker([summary({ title: "T", edit_count: 4, file_count: null })], "abcdef1234567890");
		expect(b.getByTitle(TRIGGER).textContent).toContain("0 files, 4 edits");
	});

	it("shows a relative time when started_at is set", () => {
		const started = new Date(Date.now() - 5 * 60_000).toISOString();
		const { getByTitle } = renderPicker([summary({ title: "T", started_at: started })], "abcdef1234567890");
		expect(getByTitle(TRIGGER).textContent).toMatch(/T · .+/);
	});

	it("prompts to select when sessions exist but the selected id is unknown or null", () => {
		const a = renderPicker([summary({ title: "T" })], "nope");
		expect(a.getByTitle(TRIGGER).textContent).toContain("Select a session");
		a.unmount();
		const b = renderPicker([summary({ title: "T" })], null);
		expect(b.getByTitle(TRIGGER).textContent).toContain("Select a session");
	});

	it("does not render the dropdown when there are no sessions", () => {
		const { container } = renderPicker([], null);
		expect(container.querySelector("[role=listbox], [role=menu]")).toBeNull();
	});

	it("only dots the live session, not the others", () => {
		const a = summary({ session_id: "a", title: "Alpha" });
		const b = summary({ session_id: "b", title: "Beta" });
		const { getByTitle, getAllByTestId } = renderPicker([a, b], "a", "b");
		getByTitle(TRIGGER).click();
		const labels = getAllByTestId("dropdown-item-label").map((l) => l.textContent);
		expect(labels).toEqual(["Alpha", "● Beta"]);
	});
});
