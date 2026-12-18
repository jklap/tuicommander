import { EditorView } from "@codemirror/view";
import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { ComposePanel } from "../../components/ComposePanel/ComposePanel";
import type { QueuedCommand } from "../../hooks/usePty";

beforeAll(async () => {
	const { activityStore } = await import("../../stores/activityStore");
	await activityStore.hydrate();
});

afterEach(async () => {
	cleanup();
	await new Promise<void>((resolve) => setImmediate(resolve));
	await new Promise<void>((resolve) => setTimeout(resolve, 20));
});

function typeIntoEditor(container: HTMLElement, text: string): void {
	const view = EditorView.findFromDOM(container.querySelector(".cm-editor") as HTMLElement);
	if (!view) throw new Error("no view");
	view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
}

const ITEMS: QueuedCommand[] = [
	{ id: 1, text: "run the tests", kind: "user_command", send_now: true } as unknown as QueuedCommand,
	{ id: 2, text: "then push", kind: "user_command" },
];

function renderPanel(overrides: Partial<Parameters<typeof ComposePanel>[0]> = {}) {
	const [isOpen] = createSignal(true);
	const [queued, setQueued] = createSignal(0);
	const props = {
		isOpen,
		initialText: () => "",
		onClose: vi.fn(),
		onSend: vi.fn(),
		onEnqueue: vi.fn(),
		canEnqueue: () => true,
		queuedCount: queued,
		onClearQueue: vi.fn(),
		onLoadQueue: vi.fn(async (): Promise<QueuedCommand[]> => ITEMS),
		onRemoveQueued: vi.fn(),
		pinned: () => false,
		onTogglePin: vi.fn(),
		onDismiss: vi.fn(),
		focusRequest: () => 0,
		...overrides,
	};
	const rendered = render(() => <ComposePanel {...props} />);
	return { ...rendered, props, setQueued };
}

async function openQueue(r: ReturnType<typeof renderPanel>) {
	await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
	r.setQueued(2);
	await waitFor(() => expect(r.getByText(/2 queued/)).toBeTruthy());
	fireEvent.click(r.getByText(/2 queued/));
	await waitFor(() => expect(r.getByText("then push")).toBeTruthy());
}

describe("ComposePanel queue action branches", () => {
	it("surfaces an Error thrown while cancelling and re-enables the buttons", async () => {
		const r = renderPanel({
			onRemoveQueued: vi.fn(async () => {
				throw new Error("remove failed");
			}),
		});
		await openQueue(r);
		fireEvent.click(r.getAllByTitle("Cancel queued prompt")[0]);
		await waitFor(() => expect(r.getByRole("alert").textContent).toBe("remove failed"));
		await waitFor(() => expect((r.getAllByTitle("Cancel queued prompt")[0] as HTMLButtonElement).disabled).toBe(false));
	});

	it("stringifies a non-Error rejection", async () => {
		const r = renderPanel({
			onRemoveQueued: vi.fn(async () => {
				throw "plain string failure";
			}),
		});
		await openQueue(r);
		fireEvent.click(r.getAllByTitle("Cancel queued prompt")[1]);
		await waitFor(() => expect(r.getByRole("alert").textContent).toBe("plain string failure"));
	});

	it("reports a failure to reload the queue after an action", async () => {
		const onLoadQueue = vi.fn(async (): Promise<QueuedCommand[]> => ITEMS);
		const r = renderPanel({ onLoadQueue });
		await openQueue(r);
		onLoadQueue.mockRejectedValueOnce(new Error("reload failed"));
		fireEvent.click(r.getAllByTitle("Cancel queued prompt")[0]);
		await waitFor(() => expect(r.getByRole("alert").textContent).toBe("reload failed"));
		onLoadQueue.mockRejectedValueOnce("reload string");
		fireEvent.click(r.getAllByTitle("Cancel queued prompt")[0]);
		await waitFor(() => expect(r.getByRole("alert").textContent).toBe("reload string"));
	});

	it("ignores a second action while one is pending and refreshes the list afterwards", async () => {
		let release: () => void = () => {};
		const onRemoveQueued = vi.fn(
			() =>
				new Promise<void>((resolve) => {
					release = resolve;
				}),
		);
		const r = renderPanel({ onRemoveQueued });
		await openQueue(r);
		const buttons = r.getAllByTitle("Cancel queued prompt");
		fireEvent.click(buttons[0]);
		fireEvent.click(buttons[1]);
		expect(onRemoveQueued).toHaveBeenCalledTimes(1);
		release();
		await waitFor(() => expect((r.getAllByTitle("Cancel queued prompt")[0] as HTMLButtonElement).disabled).toBe(false));
	});

	it("steers a send-now entry through onSteerQueued and hides Steer when it is not allowed", async () => {
		const onSteerQueued = vi.fn();
		const r = renderPanel({ onSteerQueued });
		await openQueue(r);
		expect(r.getAllByText("Steer")).toHaveLength(1);
		fireEvent.click(r.getByText("Steer"));
		expect(onSteerQueued).toHaveBeenCalledWith(1);
		r.unmount();

		const blocked = renderPanel({ onSteerQueued, canSteerQueued: () => false });
		await openQueue(blocked);
		expect(blocked.queryByText("Steer")).toBeNull();
	});
});

describe("ComposePanel send guards", () => {
	it("does not send or enqueue whitespace-only text", async () => {
		const r = renderPanel();
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		typeIntoEditor(r.container, "   ");
		const content = r.container.querySelector(".cm-content") as HTMLElement;
		fireEvent.keyDown(content, { key: "Enter" });
		fireEvent.keyDown(content, { key: "Enter", shiftKey: true, ctrlKey: true });
		expect(r.props.onSend).not.toHaveBeenCalled();
		expect(r.props.onEnqueue).not.toHaveBeenCalled();
	});
});

const docOf = (c: HTMLElement) =>
	EditorView.findFromDOM(c.querySelector(".cm-editor") as HTMLElement)?.state.doc.toString() ?? "";

describe("ComposePanel external requests", () => {
	it("appends below an existing draft with a blank line, replaces an empty doc, and ignores empty text", async () => {
		const [req, setReq] = createSignal<{ text: string; seq: number } | null>(null);
		const r = renderPanel({ appendRequest: req });
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		setReq({ text: "first", seq: 1 });
		await waitFor(() => expect(docOf(r.container)).toBe("first"));
		setReq({ text: "second", seq: 2 });
		await waitFor(() => expect(docOf(r.container)).toBe("first\n\nsecond"));
		setReq({ text: "", seq: 3 });
		setReq(null);
		expect(docOf(r.container)).toBe("first\n\nsecond");
	});

	it("replaces the draft with initialText when a text request arrives", async () => {
		const [seq, setSeq] = createSignal(0);
		const [text, setText] = createSignal("");
		const r = renderPanel({ textRequest: seq, initialText: text });
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		typeIntoEditor(r.container, "old draft");
		setText("restored");
		setSeq(1);
		await waitFor(() => expect(docOf(r.container)).toBe("restored"));
	});

	it("registers an insert handler that inserts at the selection and unregisters on unmount", async () => {
		let insert: ((t: string) => boolean) | undefined;
		const onInsertText = vi.fn((fn: ((t: string) => boolean) | undefined) => {
			insert = fn;
		});
		const r = renderPanel({ onInsertText });
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		expect(insert?.("hello")).toBe(true);
		expect(docOf(r.container)).toBe("hello");
		r.unmount();
		expect(insert).toBeUndefined();
	});
});

describe("ComposePanel queue recall and submit hooks", () => {
	async function mounted(overrides: Partial<Parameters<typeof ComposePanel>[0]>) {
		const r = renderPanel(overrides);
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		r.setQueued(1);
		return r;
	}
	const arrowUp = (c: HTMLElement) =>
		fireEvent.keyDown(c.querySelector(".cm-content") as HTMLElement, { key: "ArrowUp", keyCode: 38 });

	it("recalls the last queued text into an empty editor", async () => {
		const onRecallQueued = vi.fn(async () => "recalled");
		const r = await mounted({ onRecallQueued });
		arrowUp(r.container);
		await waitFor(() => expect(docOf(r.container)).toBe("recalled"));
	});

	it("does nothing when the queue yields no text, or when the editor already has content", async () => {
		const onRecallQueued = vi.fn(async () => null);
		const r = await mounted({ onRecallQueued });
		arrowUp(r.container);
		await waitFor(() => expect(onRecallQueued).toHaveBeenCalledOnce());
		expect(docOf(r.container)).toBe("");
		typeIntoEditor(r.container, "typing");
		arrowUp(r.container);
		expect(onRecallQueued).toHaveBeenCalledOnce();
	});

	it("hands the remaining draft to onSubmitted instead of editing the editor", async () => {
		const onSubmitted = vi.fn();
		const r = renderPanel({ onSubmitted });
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		typeIntoEditor(r.container, "ship it");
		fireEvent.keyDown(r.container.querySelector(".cm-content") as HTMLElement, { key: "Enter", keyCode: 13 });
		await waitFor(() => expect(onSubmitted).toHaveBeenCalledWith(""));
		expect(r.props.onSend).toHaveBeenCalledWith("ship it");
	});

	it("releases the in-flight guard when the send handler throws", async () => {
		const onSend = vi.fn(() => {
			throw new Error("nope");
		});
		const r = renderPanel({ onSend });
		await waitFor(() => expect(r.container.querySelector(".cm-content")).not.toBeNull());
		typeIntoEditor(r.container, "again");
		const content = r.container.querySelector(".cm-content") as HTMLElement;
		fireEvent.keyDown(content, { key: "Enter", keyCode: 13 });
		await new Promise((resolve) => setTimeout(resolve, 0));
		fireEvent.keyDown(content, { key: "Enter", keyCode: 13 });
		await waitFor(() => expect(onSend).toHaveBeenCalledTimes(2));
	});
});
