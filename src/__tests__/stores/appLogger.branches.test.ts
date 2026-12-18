import { describe, expect, it, vi } from "vitest";

vi.unmock("../../stores/appLogger");

import { testInScope, testInScopeAsync } from "../helpers/store";
import { mockInvoke } from "../mocks/tauri";

// rpc() reaches the shared @tauri-apps/api/core invoke mock in Tauri mode.
const mockRpc = mockInvoke;

const { appLogger } = await import("../../stores/appLogger");

const pushedMessages = () =>
	mockRpc.mock.calls.filter((c) => c[0] === "push_log").map((c) => (c[1] as { message: string }).message);

describe("appLogger branches", () => {
	// Order matters: module state (backendReady) starts false and the first test keeps it that way.
	it("caps the pre-ready queue at 200 entries and drains only those once the backend answers", async () => {
		mockRpc.mockRejectedValue(new Error("not ready"));
		testInScope(() => {
			for (let i = 0; i < 205; i++) appLogger.info("app", `m${i}`);
		});
		await new Promise((r) => setTimeout(r, 0));

		mockRpc.mockReset().mockResolvedValue(undefined);
		testInScope(() => appLogger.info("app", "trigger"));
		await vi.waitFor(() => expect(pushedMessages().length).toBeGreaterThanOrEqual(200));
		const sent = pushedMessages();
		expect(sent).toContain("m0");
		expect(sent).toContain("m199");
		expect(sent).not.toContain("m200");
		expect(sent).not.toContain("m204");
	});

	it("skips opaque error fields whose value is undefined", async () => {
		class Opaque {
			get name() {
				return undefined;
			}
			get code() {
				return "E_CODE";
			}
		}
		mockRpc.mockClear();
		testInScope(() => appLogger.error("store", "opaque undefined field", new Opaque()));
		await vi.waitFor(() => expect(pushedMessages()).toContain("opaque undefined field"));
		const call = mockRpc.mock.calls.find((c) => (c[1] as { message?: string }).message === "opaque undefined field");
		const parsed = JSON.parse((call?.[1] as { dataJson: string } | undefined)?.dataJson ?? "null");
		expect(parsed).toEqual({ code: "E_CODE" });
	});

	it("re-mirrors a coalesced SLOW entry with no data and sends a null dataJson", async () => {
		mockRpc.mockClear();
		testInScope(() => {
			appLogger.warn("app", "SLOW git.refreshBatch:/r: 10ms");
			appLogger.warn("app", "SLOW git.refreshBatch:/r: 10ms");
			expect(appLogger.getEntries().find((e) => e.message.startsWith("SLOW"))?.repeatCount).toBe(1);
		});
		await vi.waitFor(() => {
			const calls = mockRpc.mock.calls.filter((c) => (c[1] as { message?: string }).message?.startsWith("SLOW"));
			expect(calls.length).toBe(2);
			expect((calls[1][1] as { dataJson: unknown }).dataJson).toBeNull();
		});
	});

	it("hydrateFromRust adds nothing and keeps the revision when every Rust entry is a duplicate", async () => {
		appLogger.clear();
		testInScope(() => appLogger.info("app", "dup-entry"));
		mockRpc.mockImplementation((cmd: string) =>
			cmd === "get_logs"
				? Promise.resolve([
						{ id: 5000, timestamp_ms: 1, level: "info", source: "app", message: "dup-entry", data_json: null },
					])
				: Promise.resolve(undefined),
		);
		await testInScopeAsync(async () => {
			const before = appLogger.entryCount();
			await appLogger.hydrateFromRust();
			expect(appLogger.entryCount()).toBe(before);
			// nextId was not advanced past the skipped Rust id
			appLogger.info("app", "after-dup");
			const last = appLogger.getEntries().find((e) => e.message === "after-dup");
			expect(last?.id).toBeLessThan(5000);
		});
	});
});
