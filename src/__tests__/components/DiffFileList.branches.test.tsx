import { fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installVirtualLayout, uninstallVirtualLayout } from "../helpers/virtualLayout";

vi.mock("../../components/ui/DiffViewer", async (importOriginal) => {
	const actual = await importOriginal<typeof import("../../components/ui/DiffViewer")>();
	return {
		...actual,
		DiffViewer: (props: { diff: string }) => <div data-testid="diff-stub">{props.diff}</div>,
	};
});

import { DiffFileList, fileRowKeys } from "../../components/shared/DiffFileList";
import { type DiffFileSection, parseDiffFiles } from "../../components/ui/DiffViewer";

function section(path: string, body = "-old\n+new"): DiffFileSection {
	return parseDiffFiles(`diff --git a/${path} b/${path}\n@@ -1,1 +1,1 @@\n${body}`)[0];
}

describe("fileRowKeys", () => {
	it("falls back to an empty path for sections without one", () => {
		const f = { ...section("a.ts"), path: undefined } as unknown as DiffFileSection;
		expect(fileRowKeys([f, f])).toEqual(["#0", "#1"]);
	});
});

describe("DiffFileList branches", () => {
	beforeEach(() => installVirtualLayout());
	afterEach(() => uninstallVirtualLayout());

	it("clicking the path opens the file and does not toggle collapse", () => {
		const onOpenFile = vi.fn();
		const { getByText, queryByTestId } = render(() => (
			<DiffFileList files={[section("a.ts")]} mode="unified" onOpenFile={onOpenFile} />
		));
		const path = getByText("a.ts");
		expect(path.style.cursor).toBe("pointer");
		fireEvent.click(path);
		expect(onOpenFile).toHaveBeenCalledWith("a.ts");
		expect(queryByTestId("diff-stub")).not.toBeNull();
	});

	it("without onOpenFile a path click collapses the file via the header", () => {
		const { getByText, queryByTestId } = render(() => <DiffFileList files={[section("a.ts")]} mode="unified" />);
		const path = getByText("a.ts");
		expect(path.style.cursor).toBe("");
		fireEvent.click(path);
		expect(queryByTestId("diff-stub")).toBeNull();
	});

	it("parent-owned collapse state: toggling reports the key and does not change internal state", () => {
		const onToggle = vi.fn();
		const { getByText, queryByTestId } = render(() => (
			<DiffFileList files={[section("a.ts")]} mode="unified" collapsedKeys={new Set()} onToggleCollapsed={onToggle} />
		));
		fireEvent.click(getByText("a.ts"));
		expect(onToggle).toHaveBeenCalledWith("a.ts#0");
		expect(queryByTestId("diff-stub")).not.toBeNull();
	});

	it("collapsedByDefault files start collapsed and a click expands them; second click re-collapses", () => {
		const { getByText, queryByTestId } = render(() => (
			<DiffFileList files={[section("a.ts")]} mode="unified" collapsedByDefault={() => true} />
		));
		expect(queryByTestId("diff-stub")).toBeNull();
		fireEvent.click(getByText("a.ts"));
		expect(queryByTestId("diff-stub")).not.toBeNull();
		fireEvent.click(getByText("a.ts"));
		expect(queryByTestId("diff-stub")).toBeNull();
	});

	it("flashKeys adds the flash class only to the matching row", () => {
		const { container } = render(() => (
			<DiffFileList files={[section("a.ts"), section("b.ts")]} mode="unified" flashKeys={new Set(["b.ts#0"])} />
		));
		const sections = Array.from(container.querySelectorAll("[role='button']")).map(
			(h) => h.parentElement as HTMLElement,
		);
		expect(sections[0].className).not.toContain("flash");
		expect(sections[1].className).toContain("flash");
	});

	it("renders fileExtras and omits +/- stats that are zero", () => {
		const addOnly = section("a.ts", "+only");
		const { getByText, queryByText } = render(() => (
			<DiffFileList files={[addOnly]} mode="unified" fileExtras={() => <div>EXTRA</div>} headerHeight={40} />
		));
		expect(getByText("EXTRA")).toBeTruthy();
		expect(getByText("+1")).toBeTruthy();
		expect(queryByText(/^-\d/)).toBeNull();
	});

	it("keyboard activation on the header toggles collapse and scrollRef receives the container", () => {
		const scrollRef = vi.fn();
		const { getByText, queryByTestId } = render(() => (
			<DiffFileList files={[section("a.ts")]} mode="unified" scrollRef={scrollRef} />
		));
		expect(scrollRef).toHaveBeenCalled();
		const header = getByText("a.ts").closest("[role='button']") as HTMLElement;
		fireEvent.keyDown(header, { key: "Enter" });
		expect(queryByTestId("diff-stub")).toBeNull();
	});
});
