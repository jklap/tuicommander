import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { saveField, clipboard, logger } = vi.hoisted(() => ({
	saveField: vi.fn<(updater: (c: Record<string, unknown>) => void) => Promise<boolean>>(),
	clipboard: vi.fn<(text: string) => Promise<void>>(),
	logger: { warn: vi.fn(), error: vi.fn(), info: vi.fn(), debug: vi.fn() },
}));

vi.mock("../../../stores/ui", async () => {
	const { createStore } = await import("solid-js/store");
	const [state, setState] = createStore({ settingsExpertMode: true });
	return {
		uiStore: { state, setSettingsExpertMode: vi.fn((e: boolean) => setState("settingsExpertMode", e)) },
	};
});
vi.mock("../../../stores/appLogger", () => ({ appLogger: logger }));
vi.mock("../../../utils/clipboard", () => ({ writeClipboard: clipboard }));
vi.mock("qrcode", () => ({ default: { toDataURL: vi.fn().mockResolvedValue("data:image/png;base64,AA==") } }));
vi.mock("../../../components/SettingsPanel/tabs/services/servicesShared", async (importOriginal) => ({
	...(await importOriginal<typeof import("../../../components/SettingsPanel/tabs/services/servicesShared")>()),
	saveConfigField: saveField,
}));

import {
	copyConnectUrl,
	normalizeAuthUsername,
	RemoteAccessPanel,
} from "../../../components/SettingsPanel/tabs/services/RemoteAccessPanel";
import { rpc as transportRpc } from "../../../transport";
// Backend replies go through the shared Tauri seam: in Tauri mode rpc() reaches mockInvoke.
import { registerTauriCommand, mockInvoke as rpc } from "../../mocks/tauri";

type Opts = {
	server?: Record<string, unknown>;
	auth?: Record<string, unknown>;
	relay?: Record<string, unknown>;
	status?: Record<string, unknown>;
	tailscale?: unknown;
	selfSigned?: unknown;
	ips?: Array<{ ip: string; label: string }>;
	relayConnected?: boolean;
	loadConfigFails?: boolean;
	extra?: (command: string, args: unknown) => unknown | undefined;
};

function setup(o: Opts = {}) {
	vi.mocked(rpc).mockImplementation((command: string, args?: unknown) => {
		const extra = o.extra?.(command, args);
		if (extra !== undefined) return extra instanceof Error ? Promise.reject(extra) : Promise.resolve(extra);
		switch (command) {
			case "get_mcp_status":
				return Promise.resolve({ running: true, remote_port: 9876, tls_active: false, ...o.status });
			case "get_relay_status":
				return Promise.resolve({ connected: o.relayConnected ?? false });
			case "load_config":
				if (o.loadConfigFails) return Promise.reject(new Error("cfg"));
				return Promise.resolve({
					services: {
						server: { enabled: true, port: 9876, ipv6_enabled: false, ...o.server },
						auth: { username: "", password_hash: "", session_token_duration_secs: 86400, ...o.auth },
						relay: { enabled: false, url: "", session_id: "", ...o.relay },
					},
				});
			case "get_local_ips":
				return Promise.resolve(o.ips ?? []);
			case "get_connect_url":
				return Promise.resolve(`http://${(args as { ip: string }).ip}:9876/c`);
			case "get_tailscale_status":
				return o.tailscale instanceof Error
					? Promise.reject(o.tailscale)
					: Promise.resolve(o.tailscale ?? { state: "NotInstalled" });
			case "get_self_signed_cert_status":
				return o.selfSigned instanceof Error
					? Promise.reject(o.selfSigned)
					: Promise.resolve(o.selfSigned ?? undefined);
			default:
				return Promise.resolve(undefined);
		}
	});
}

async function mount() {
	const view = render(() => <RemoteAccessPanel />);
	await vi.advanceTimersByTimeAsync(0);
	await vi.advanceTimersByTimeAsync(0);
	return view;
}

function applied(call = 0) {
	const cfg = { services: { server: {}, auth: {}, relay: {} } } as {
		services: Record<string, Record<string, unknown>>;
	};
	saveField.mock.calls[call][0](cfg);
	return cfg.services;
}

describe("pure helpers", () => {
	beforeEach(() => vi.clearAllMocks());
	it("normalizeAuthUsername trims and defaults to admin", () => {
		expect(normalizeAuthUsername("  bob ")).toBe("bob");
		expect(normalizeAuthUsername("   ")).toBe("admin");
	});
	it("copyConnectUrl reports success and failure", async () => {
		clipboard.mockResolvedValueOnce();
		expect(await copyConnectUrl("u")).toBe(true);
		clipboard.mockRejectedValueOnce(new Error("x"));
		expect(await copyConnectUrl("u")).toBe(false);
	});
});

describe("RemoteAccessPanel branches", () => {
	// transport caches @tauri-apps/api/core from a dynamic import on its first rpc(); resolve it once
	// under real timers so a fake-timer mount sees its replies on the first ticks.
	beforeAll(async () => {
		registerTauriCommand("remote_access_warmup", () => undefined);
		await transportRpc("remote_access_warmup");
	});
	beforeEach(() => {
		vi.useFakeTimers();
		vi.clearAllMocks();
		saveField.mockResolvedValue(true);
		clipboard.mockResolvedValue();
	});
	afterEach(() => {
		cleanup();
		vi.clearAllTimers();
		vi.useRealTimers();
	});

	describe("Tailscale status", () => {
		it("not checked when the status call fails", async () => {
			setup({ tailscale: new Error("x") });
			const view = await mount();
			expect(view.getByText("Tailscale status not checked.")).toBeTruthy();
			view.unmount();
		});

		it("Not running and Not installed", async () => {
			setup({ tailscale: { state: "NotRunning" } });
			let view = await mount();
			expect(view.getByText("Not running")).toBeTruthy();
			view.unmount();
			setup({ tailscale: { state: "NotInstalled" } });
			view = await mount();
			expect(view.getByText("Not installed")).toBeTruthy();
			view.unmount();
		});

		it("Running with HTTPS disabled shows the enable hint", async () => {
			setup({ tailscale: { state: "Running", fqdn: "h.ts.net", https_enabled: false } });
			const view = await mount();
			expect(view.getByText("Running (HTTPS not enabled)")).toBeTruthy();
			expect(view.getByText(/Enable HTTPS certificates in your Tailscale admin console/)).toBeTruthy();
			view.unmount();
		});

		it("Running with HTTPS enabled but the listener not on TLS says unavailable and points at the logs", async () => {
			setup({ tailscale: { state: "Running", fqdn: "h.ts.net", https_enabled: true } });
			const view = await mount();
			expect(view.getByText("Running (HTTPS unavailable)")).toBeTruthy();
			expect(view.getByText(/check the Tailscale/)).toBeTruthy();
			view.unmount();
		});

		it("Running with TLS active shows the fqdn and hides the self-signed card", async () => {
			setup({
				tailscale: { state: "Running", fqdn: "h.ts.net", https_enabled: true },
				status: { tls_active: true },
				selfSigned: { active: true, generated: true, not_after_unix: null, fingerprint_sha256: null },
			});
			const view = await mount();
			expect(view.getByText("HTTPS active (h.ts.net)")).toBeTruthy();
			expect(view.queryByText("Self-Signed HTTPS")).toBeNull();
			view.unmount();
		});

		it("Recheck updates the status, and a failure is logged", async () => {
			setup({
				tailscale: { state: "NotRunning" },
				extra: (c) => (c === "recheck_tailscale_status" ? { state: "NotInstalled" } : undefined),
			});
			const view = await mount();
			fireEvent.click(view.getByText("Recheck"));
			await vi.advanceTimersByTimeAsync(0);
			expect(view.getByText("Not installed")).toBeTruthy();
			view.unmount();

			setup({
				tailscale: { state: "NotRunning" },
				extra: (c) => (c === "recheck_tailscale_status" ? new Error("boom") : undefined),
			});
			const v2 = await mount();
			fireEvent.click(v2.getByText("Recheck"));
			await vi.advanceTimersByTimeAsync(0);
			expect(logger.error).toHaveBeenCalledWith("tailscale", "Recheck failed", expect.any(Error));
			v2.unmount();
		});
	});

	describe("self-signed HTTPS card", () => {
		const base = { active: false, generated: false, not_after_unix: null, fingerprint_sha256: null };

		it("not generated", async () => {
			setup({ selfSigned: base });
			const view = await mount();
			expect(view.getByText("Not yet generated")).toBeTruthy();
			view.unmount();
		});

		it("generated but inactive", async () => {
			setup({ selfSigned: { ...base, generated: true } });
			const view = await mount();
			expect(view.getByText("Generated, not yet active")).toBeTruthy();
			view.unmount();
		});

		it("active without an expiry", async () => {
			setup({ selfSigned: { ...base, active: true, generated: true } });
			const view = await mount();
			expect(view.getByText(/^Active$/)).toBeTruthy();
			view.unmount();
		});

		it("active with an expiry and a colon-separated fingerprint", async () => {
			setup({
				selfSigned: {
					...base,
					active: true,
					generated: true,
					not_after_unix: 1893456000,
					fingerprint_sha256: "abcdef01",
				},
			});
			const view = await mount();
			expect(view.getByText(/Active \(expires/)).toBeTruthy();
			expect(view.getByText("ab:cd:ef:01")).toBeTruthy();
			view.unmount();
		});

		it("is hidden when status is unavailable or remote access is off", async () => {
			setup({ selfSigned: new Error("none") });
			let view = await mount();
			expect(view.queryByText("Self-Signed HTTPS")).toBeNull();
			view.unmount();
			setup({ server: { enabled: false }, selfSigned: base });
			view = await mount();
			expect(view.queryByText("Self-Signed HTTPS")).toBeNull();
			view.unmount();
		});

		it("Regenerate calls the backend, then refreshes after a delay; failure is logged", async () => {
			setup({ selfSigned: base });
			let view = await mount();
			fireEvent.click(view.getByText("Regenerate"));
			await vi.advanceTimersByTimeAsync(0);
			expect(rpc).toHaveBeenCalledWith("regenerate_self_signed_cert");
			const before = vi.mocked(rpc).mock.calls.filter(([c]) => c === "get_mcp_status").length;
			await vi.advanceTimersByTimeAsync(500);
			expect(vi.mocked(rpc).mock.calls.filter(([c]) => c === "get_mcp_status").length).toBeGreaterThan(before);
			view.unmount();

			setup({ selfSigned: base, extra: (c) => (c === "regenerate_self_signed_cert" ? new Error("no") : undefined) });
			view = await mount();
			fireEvent.click(view.getByText("Regenerate"));
			await vi.advanceTimersByTimeAsync(0);
			expect(logger.error).toHaveBeenCalledWith(
				"tailscale",
				expect.stringContaining("regenerate failed"),
				expect.any(Error),
			);
			expect(view.getByText("Regenerate")).toBeTruthy();
			view.unmount();
		});
	});

	describe("connection URL", () => {
		it("shows one IP as plain text and the firewall/reachable hints", async () => {
			setup({ ips: [{ ip: "10.0.0.2", label: "LAN" }], status: { reachable: false } });
			let view = await mount();
			expect(view.getByText("10.0.0.2")).toBeTruthy();
			expect(view.getByText("Port may be blocked by a firewall")).toBeTruthy();
			view.unmount();
			setup({ ips: [{ ip: "10.0.0.2", label: "LAN" }], status: { reachable: true } });
			view = await mount();
			expect(view.getByText("Server is reachable from the network")).toBeTruthy();
			view.unmount();
		});

		it("says Not available with no addresses", async () => {
			setup({ ips: [] });
			const view = await mount();
			expect(view.getByText("Not available")).toBeTruthy();
			view.unmount();
		});

		it("offers a selector with several IPs and re-fetches the URL for the chosen one", async () => {
			setup({
				ips: [
					{ ip: "10.0.0.2", label: "LAN" },
					{ ip: "10.0.0.3", label: "Wifi" },
				],
			});
			const view = await mount();
			const select = view.getByLabelText("Network Interface") as HTMLSelectElement;
			fireEvent.change(select, { target: { value: "10.0.0.3" } });
			await vi.advanceTimersByTimeAsync(0);
			expect(rpc).toHaveBeenCalledWith("get_connect_url", { ip: "10.0.0.3" });
			expect(view.getByText("http://10.0.0.3:9876/c")).toBeTruthy();
			view.unmount();
		});

		it("Copy URL shows the check icon only after a successful copy, then reverts", async () => {
			setup({ ips: [{ ip: "10.0.0.2", label: "LAN" }] });
			const view = await mount();
			const btn = view.getByTitle("Copy URL to clipboard");
			const idle = btn.innerHTML;
			clipboard.mockRejectedValueOnce(new Error("denied"));
			fireEvent.click(btn);
			await vi.advanceTimersByTimeAsync(0);
			expect(btn.innerHTML).toBe(idle);
			fireEvent.click(btn);
			await vi.advanceTimersByTimeAsync(0);
			expect(clipboard).toHaveBeenLastCalledWith("http://10.0.0.2:9876/c");
			expect(btn.innerHTML).not.toBe(idle);
			await vi.advanceTimersByTimeAsync(2000);
			expect(btn.innerHTML).toBe(idle);
			view.unmount();
		});

		it("a failing connect-url fetch hides the QR block", async () => {
			setup({
				ips: [{ ip: "10.0.0.2", label: "LAN" }],
				extra: (c) => (c === "get_connect_url" ? new Error("x") : undefined),
			});
			const view = await mount();
			expect(view.queryByText("Scan to connect")).toBeNull();
			view.unmount();
		});
	});

	describe("credentials", () => {
		it("a load_config failure is logged and defaults stay", async () => {
			setup({ loadConfigFails: true });
			const view = await mount();
			expect(logger.warn).toHaveBeenCalledWith(
				"config",
				expect.stringContaining("remote access config"),
				expect.any(Error),
			);
			view.unmount();
		});

		it("an existing password changes the placeholder; show/hide flips the input type", async () => {
			setup({ auth: { username: "u", password_hash: "hash" } });
			const view = await mount();
			const pw = view.getByLabelText("Password") as HTMLInputElement;
			expect(pw.placeholder).toBe("Password set — enter to change");
			expect(pw.type).toBe("password");
			fireEvent.click(view.getByTitle("Show password"));
			expect(pw.type).toBe("text");
			fireEvent.click(view.getByTitle("Hide password"));
			expect(pw.type).toBe("password");
			view.unmount();
		});

		it("saving a password hashes it, persists username and hash, clears the field", async () => {
			setup({ extra: (c) => (c === "hash_password" ? "HASHED" : undefined) });
			const view = await mount();
			const pw = view.getByLabelText("Password") as HTMLInputElement;
			fireEvent.input(pw, { target: { value: "secret" } });
			fireEvent.change(pw);
			await vi.advanceTimersByTimeAsync(0);
			expect(rpc).toHaveBeenCalledWith("hash_password", { password: "secret" });
			expect(applied()).toMatchObject({ auth: { username: "admin", password_hash: "HASHED" } });
			expect(pw.value).toBe("");
			expect((view.getByLabelText("Username") as HTMLInputElement).value).toBe("admin");
			view.unmount();
		});

		it("an empty password change does nothing", async () => {
			setup();
			const view = await mount();
			fireEvent.change(view.getByLabelText("Password"));
			await vi.advanceTimersByTimeAsync(0);
			expect(rpc).not.toHaveBeenCalledWith("hash_password", expect.anything());
			view.unmount();
		});

		it("a hashing failure is logged and nothing is saved", async () => {
			setup({ extra: (c) => (c === "hash_password" ? new Error("hash") : undefined) });
			const view = await mount();
			const pw = view.getByLabelText("Password") as HTMLInputElement;
			fireEvent.input(pw, { target: { value: "x" } });
			fireEvent.change(pw);
			await vi.advanceTimersByTimeAsync(0);
			expect(logger.error).toHaveBeenCalledWith("config", "Failed to hash password", expect.any(Error));
			expect(saveField).not.toHaveBeenCalled();
			view.unmount();
		});

		it("a rejected save keeps the typed password", async () => {
			setup({ extra: (c) => (c === "hash_password" ? "H" : undefined) });
			saveField.mockResolvedValueOnce(false);
			const view = await mount();
			const pw = view.getByLabelText("Password") as HTMLInputElement;
			fireEvent.input(pw, { target: { value: "x" } });
			fireEvent.change(pw);
			await vi.advanceTimersByTimeAsync(0);
			expect(pw.value).toBe("x");
			view.unmount();
		});

		it("username edits normalize to admin when a password is set, else only trim", async () => {
			setup({ auth: { username: "u", password_hash: "hash" } });
			let view = await mount();
			let user = view.getByLabelText("Username") as HTMLInputElement;
			fireEvent.input(user, { target: { value: "   " } });
			fireEvent.change(user);
			expect(applied().auth.username).toBe("admin");
			view.unmount();

			saveField.mockClear();
			setup({ auth: { username: "u", password_hash: "" } });
			view = await mount();
			user = view.getByLabelText("Username") as HTMLInputElement;
			fireEvent.input(user, { target: { value: "  " } });
			fireEvent.change(user);
			expect(applied().auth.username).toBe("");
			view.unmount();
		});
	});

	describe("expert controls", () => {
		it("port input falls back to 9876 on garbage and saves on change", async () => {
			setup({ server: { port: 8000 } });
			const view = await mount();
			const port = view.getByLabelText("Port") as HTMLInputElement;
			fireEvent.input(port, { target: { value: "9999" } });
			fireEvent.change(port);
			expect(applied().server.port).toBe(9999);
			saveField.mockClear();
			fireEvent.input(port, { target: { value: "" } });
			fireEvent.change(port);
			expect(applied().server.port).toBe(9876);
			view.unmount();
		});

		it("token duration and IPv6 persist", async () => {
			setup();
			const view = await mount();
			fireEvent.change(view.getByLabelText("Session Token Duration"), { target: { value: "3600" } });
			expect(applied().auth.session_token_duration_secs).toBe(3600);
			saveField.mockClear();
			fireEvent.click(view.getByRole("switch", { name: "Enable IPv6 (dual-stack)" }));
			expect(applied().server.ipv6_enabled).toBe(true);
			view.unmount();
		});

		it("the enable toggle persists and hides the body when off", async () => {
			setup();
			const view = await mount();
			fireEvent.click(view.getByRole("switch", { name: "Enable remote access" }));
			expect(applied().server.enabled).toBe(false);
			expect(view.queryByText("Danger zone")).toBeNull();
			view.unmount();
		});
	});

	describe("regenerate token", () => {
		it("a backend failure is logged and the button recovers", async () => {
			setup({ extra: (c) => (c === "regenerate_session_token" ? new Error("no") : undefined) });
			const view = await mount();
			fireEvent.click(view.getByText("Regenerate Token"));
			await vi.advanceTimersByTimeAsync(0);
			fireEvent.click(await view.findByText("Regenerate token"));
			await vi.advanceTimersByTimeAsync(0);
			expect(logger.error).toHaveBeenCalledWith("config", "Failed to regenerate token", expect.any(Error));
			expect(view.getByText("Regenerate Token")).toBeTruthy();
			view.unmount();
		});
	});

	describe("cloud relay", () => {
		it("enabling with no session id generates and saves one", async () => {
			setup();
			const view = await mount();
			fireEvent.click(view.getByRole("switch", { name: "Enable cloud relay" }));
			await vi.advanceTimersByTimeAsync(0);
			const relay = applied().relay;
			expect(relay.enabled).toBe(true);
			expect(relay.session_id).toMatch(/^[0-9a-f-]{36}$/);
			expect((view.container.querySelector("input[readonly]") as HTMLInputElement).value).toBe(relay.session_id);
			view.unmount();
		});

		it("enabling with an existing session id keeps it", async () => {
			setup({ relay: { session_id: "existing" } });
			const view = await mount();
			fireEvent.click(view.getByRole("switch", { name: "Enable cloud relay" }));
			expect(applied().relay).toEqual({ enabled: true });
			view.unmount();
		});

		it("disabling saves enabled=false", async () => {
			setup({ relay: { enabled: true, session_id: "s" } });
			const view = await mount();
			fireEvent.click(view.getByRole("switch", { name: "Enable cloud relay" }));
			expect(applied().relay).toEqual({ enabled: false });
			view.unmount();
		});

		it("shows Disconnected/Connected and regenerates the session id", async () => {
			setup({ relay: { enabled: true, session_id: "old" }, relayConnected: false });
			let view = await mount();
			expect(view.getByText("Disconnected")).toBeTruthy();
			fireEvent.click(view.getByTitle("Generate new session ID"));
			expect(applied().relay.session_id).not.toBe("old");
			view.unmount();

			setup({ relay: { enabled: true, session_id: "old" }, relayConnected: true });
			view = await mount();
			expect(view.getByText("Connected")).toBeTruthy();
			view.unmount();
		});

		it("URL and token edits save, and the token marks token_exists", async () => {
			setup({ relay: { url: "wss://x" } });
			const view = await mount();
			fireEvent.input(view.getByLabelText("Relay Server URL"), { target: { value: "wss://y" } });
			expect(applied(0).relay.url).toBe("wss://y");
			fireEvent.input(view.getByLabelText("Bearer Token"), { target: { value: "tok" } });
			expect(applied(1).relay).toMatchObject({ token: "tok", token_exists: true });
			fireEvent.input(view.getByLabelText("Bearer Token"), { target: { value: "" } });
			expect(applied(2).relay).toMatchObject({ token: "", token_exists: false });
			view.unmount();
		});
	});
});
