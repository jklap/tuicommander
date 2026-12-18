import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { store, toastAdd, logger } = vi.hoisted(() => ({
	store: {
		profiles: [] as unknown[],
		statuses: {} as Record<string, { type: string } | undefined>,
		getProfiles: () => store.profiles,
		getTunnelStatus: (id: string) => store.statuses[id],
		deleteProfile: vi.fn<(id: string) => Promise<void>>(() => Promise.resolve()),
		startTunnel: vi.fn<(id: string) => Promise<void>>(() => Promise.resolve()),
		stopTunnel: vi.fn<(id: string) => Promise<void>>(() => Promise.resolve()),
	},
	toastAdd: vi.fn(),
	logger: { error: vi.fn(), warn: vi.fn(), info: vi.fn(), debug: vi.fn() },
}));

vi.mock("../../stores/tunnels", () => ({ tunnelsStore: store }));
vi.mock("../../stores/toasts", () => ({ toastsStore: { add: toastAdd } }));
vi.mock("../../stores/appLogger", () => ({ appLogger: logger }));
vi.mock("../../components/TunnelsPanel/TunnelStatusBadge", () => ({ TunnelStatusBadge: () => <span /> }));

import { TunnelProfileList } from "../../components/TunnelsPanel/TunnelProfileList";
import { mockInvoke as invokeMock } from "../mocks/tauri";

function profile(id: string) {
	return {
		id,
		name: `n-${id}`,
		ssh: { host: "h", port: 22, user: "u" },
		forwards: [],
		auto_connect: false,
	};
}

describe("TunnelProfileList branches", () => {
	beforeEach(() => {
		store.profiles = [profile("a"), profile("b")];
		store.statuses = {};
		store.deleteProfile.mockImplementation(() => Promise.resolve());
		store.startTunnel.mockImplementation(() => Promise.resolve());
		store.stopTunnel.mockImplementation(() => Promise.resolve());
		invokeMock.mockReset();
		invokeMock.mockResolvedValue([]);
		vi.clearAllMocks();
	});
	afterEach(() => cleanup());

	it("shows the empty-state message with no profiles", () => {
		store.profiles = [];
		const { getByText } = render(() => <TunnelProfileList />);
		expect(getByText(/No tunnel profiles yet/)).toBeTruthy();
	});

	it("Start for a stopped/errored/unknown tunnel starts it; a live one is stopped", async () => {
		store.statuses = { a: { type: "stopped" }, b: { type: "connected" } };
		const { getAllByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Start")[0]);
		await waitFor(() => expect(store.startTunnel).toHaveBeenCalledWith("a"));
		fireEvent.click(getAllByText("Stop")[0]);
		await waitFor(() => expect(store.stopTunnel).toHaveBeenCalledWith("b"));
	});

	it("an errored tunnel offers Start", () => {
		store.statuses = { a: { type: "error" } };
		const { getAllByText } = render(() => <TunnelProfileList />);
		expect(getAllByText("Start").length).toBe(2);
	});

	it("logs a failing start/stop and a failing delete instead of throwing", async () => {
		store.startTunnel.mockRejectedValueOnce(new Error("x"));
		store.deleteProfile.mockRejectedValueOnce(new Error("y"));
		const { getAllByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Start")[0]);
		await waitFor(() =>
			expect(logger.error).toHaveBeenCalledWith("store", expect.stringContaining("toggle"), expect.any(Error)),
		);
		fireEvent.click(getAllByText("Del")[0]);
		await waitFor(() =>
			expect(logger.error).toHaveBeenCalledWith("store", expect.stringContaining("delete"), expect.any(Error)),
		);
	});

	it("Log expands the audit timeline with entries and Hide collapses it", async () => {
		invokeMock.mockResolvedValue([
			{ tunnel_id: "a", timestamp: "2026-01-01T00:00:00Z", kind: "started", message: "hello" },
			{ tunnel_id: "a", timestamp: "2026-01-01T00:00:01Z", kind: "stopped", message: null },
		]);
		const { getAllByText, getByText, queryByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Log")[0]);
		await waitFor(() => expect(getByText("started")).toBeTruthy());
		expect(invokeMock).toHaveBeenCalledWith("get_tunnel_audit", { id: "a", limit: 20 });
		expect(getByText("hello")).toBeTruthy();
		expect(getByText("stopped")).toBeTruthy();
		fireEvent.click(getByText("Hide"));
		expect(queryByText("started")).toBeNull();
	});

	it("an empty or null audit result shows the placeholder", async () => {
		invokeMock.mockResolvedValue(null);
		const { getAllByText, findByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Log")[0]);
		expect(await findByText("No audit entries")).toBeTruthy();
	});

	it("a failed audit load toasts and logs", async () => {
		invokeMock.mockRejectedValue(new Error("db locked"));
		const { getAllByText, findByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Log")[0]);
		expect(await findByText("No audit entries")).toBeTruthy();
		// The real invoke wrapper adds async hops, so the toast lands after the empty state renders.
		await waitFor(() =>
			expect(toastAdd).toHaveBeenCalledWith(
				"Could not load tunnel audit",
				expect.stringContaining("db locked"),
				"error",
				true,
			),
		);
		expect(logger.error).toHaveBeenCalledWith("app", "Failed to load tunnel audit", expect.any(Error));
	});

	it("a stale audit response for a row that was collapsed/switched is discarded", async () => {
		let release: (v: unknown) => void = () => {};
		invokeMock.mockImplementationOnce(
			() =>
				new Promise((res) => {
					release = res;
				}),
		);
		const { getAllByText, getByText, queryByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Log")[0]);
		fireEvent.click(getByText("Hide"));
		release([{ tunnel_id: "a", timestamp: "2026-01-01T00:00:00Z", kind: "late", message: null }]);
		await Promise.resolve();
		await Promise.resolve();
		expect(queryByText("late")).toBeNull();
	});

	it("a stale audit failure for a collapsed row is swallowed without a toast", async () => {
		let fail: (e: unknown) => void = () => {};
		invokeMock.mockImplementationOnce(
			() =>
				new Promise((_, rej) => {
					fail = rej;
				}),
		);
		const { getAllByText, getByText } = render(() => <TunnelProfileList />);
		fireEvent.click(getAllByText("Log")[0]);
		fireEvent.click(getByText("Hide"));
		fail(new Error("late"));
		await Promise.resolve();
		await Promise.resolve();
		expect(toastAdd).not.toHaveBeenCalled();
	});
});
