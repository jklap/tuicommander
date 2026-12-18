import { cleanup, fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { actions, statuses, tunnels } = vi.hoisted(() => ({
	actions: {
		addConnection: vi.fn<(connection: unknown) => Promise<void>>(() => Promise.resolve()),
		setPassword: vi.fn<(id: string, password: string) => Promise<void>>(() => Promise.resolve()),
		setRelayPairing: vi.fn<(id: string, bundle: string) => Promise<void>>(() => Promise.resolve()),
		hasPassword: vi.fn<(id: string) => Promise<boolean>>(() => Promise.resolve(false)),
		disconnect: vi.fn(() => Promise.resolve()),
		testConnection: vi.fn<(req: unknown) => Promise<{ type: string; reason?: string }>>(() =>
			Promise.resolve({ type: "Reachable" }),
		),
	},
	statuses: {} as Record<string, { status: string }>,
	tunnels: {
		createProfile: vi.fn<(data: unknown) => Promise<void>>(() => Promise.resolve()),
		updateProfile: vi.fn<(data: unknown) => Promise<void>>(() => Promise.resolve()),
	},
}));

vi.mock("../../../stores/remoteConnections", () => ({
	remoteConnectionsStore: {
		...actions,
		getConnectionState: (id: string) => statuses[id],
	},
}));
vi.mock("../../../stores/tunnels", () => ({ tunnelsStore: tunnels }));

import { RemoteConnectionEditor } from "../../../components/SettingsPanel/tabs/services/RemoteConnectionEditor";

type Target = Parameters<typeof RemoteConnectionEditor>[0]["target"];

function field(container: HTMLElement, labelText: string): HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement {
	const label = Array.from(container.querySelectorAll("label")).find((el) => el.textContent === labelText);
	const control = label?.parentElement?.querySelector("input, select, textarea");
	if (!control) throw new Error(`no control for label "${labelText}"`);
	return control as HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
}

const ssh = {
	host: "h.local",
	port: 22,
	user: "dev",
	identity_file: null,
	server_alive_interval: 15,
	server_alive_count_max: 3,
	strict_host_key_checking: "AcceptNew" as const,
	compression: false,
};

const base = {
	name: "Box",
	auth_username: null,
	enabled: true,
	deploy: "never" as const,
	survive_secs: 600,
	auto_update: false,
};

function conn(transport: unknown, extra: Record<string, unknown> = {}): Target {
	return { kind: "edit-connection", connection: { id: "c-1", ...base, transport, ...extra } as never };
}

function mount(target: Target, onClose = vi.fn()) {
	const r = render(() => <RemoteConnectionEditor target={target} onClose={onClose} />);
	return { ...r, onClose };
}

describe("RemoteConnectionEditor branches", () => {
	beforeEach(() => {
		for (const a of Object.values(actions)) a.mockClear();
		for (const a of Object.values(tunnels)) a.mockClear();
		actions.addConnection.mockImplementation(() => Promise.resolve());
		actions.setPassword.mockImplementation(() => Promise.resolve());
		actions.hasPassword.mockImplementation(() => Promise.resolve(false));
		actions.testConnection.mockImplementation(() => Promise.resolve({ type: "Reachable" }));
		for (const key of Object.keys(statuses)) delete statuses[key];
	});
	afterEach(() => cleanup());

	describe("SSH tunnel profiles", () => {
		const profile = {
			kind: "edit-tunnel" as const,
			profile: {
				id: "p-1",
				name: "Tunnel A",
				ssh,
				forwards: [{ type: "Local" as const, bind_port: 8080, remote_host: "db", remote_port: 5432 }],
				auto_connect: true,
			},
		};

		it("editing a tunnel keeps its kind fixed and saves through updateProfile with normalized forwards", async () => {
			const { container, getByText, onClose } = mount(profile);
			const kind = field(container, "Kind") as HTMLSelectElement;
			expect(kind.value).toBe("SshTunnel");
			expect(kind.disabled).toBe(true);
			expect(field(container, "Name").value).toBe("Tunnel A");
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(tunnels.updateProfile).toHaveBeenCalledWith({
				id: "p-1",
				name: "Tunnel A",
				ssh: expect.objectContaining({ host: "h.local", strict_host_key_checking: "AcceptNew" }),
				forwards: [{ type: "Local", bind_port: 8080, remote_host: "db", remote_port: 5432 }],
				auto_connect: true,
			});
			expect(tunnels.createProfile).not.toHaveBeenCalled();
		});

		it("a new tunnel saves through createProfile with the default host-key policy Yes", async () => {
			const { container, getByText, onClose } = mount({ kind: "new" });
			fireEvent.input(field(container, "Name"), { target: { value: "  T  " } });
			fireEvent.input(field(container, "Host"), { target: { value: " host " } });
			fireEvent.input(field(container, "User"), { target: { value: "me" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(tunnels.createProfile).toHaveBeenCalledWith(
				expect.objectContaining({
					name: "T",
					auto_connect: false,
					ssh: expect.objectContaining({
						host: "host",
						user: "me",
						strict_host_key_checking: "Yes",
						identity_file: null,
					}),
				}),
			);
		});

		it("picking a host-key policy overrides the kind default", async () => {
			const { container, getByText, onClose } = mount({ kind: "new" });
			fireEvent.input(field(container, "Name"), { target: { value: "T" } });
			fireEvent.input(field(container, "Host"), { target: { value: "h" } });
			fireEvent.input(field(container, "User"), { target: { value: "u" } });
			fireEvent.input(field(container, "Identity / Authentication"), { target: { value: " ~/.ssh/id " } });
			fireEvent.change(field(container, "StrictHostKeyChecking"), { target: { value: "AcceptNew" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(tunnels.createProfile).toHaveBeenCalledWith(
				expect.objectContaining({
					ssh: expect.objectContaining({ strict_host_key_checking: "AcceptNew", identity_file: "~/.ssh/id" }),
				}),
			);
		});

		it("Test Connection on a tunnel sends no credentials", async () => {
			const { container, getByText } = mount(profile);
			void container;
			fireEvent.click(getByText("Test Connection"));
			await waitFor(() => expect(actions.testConnection).toHaveBeenCalled());
			expect(actions.testConnection.mock.calls[0][0]).toMatchObject({
				transport: { type: "Ssh", remote_daemon_port: 0 },
				auth_username: null,
				password: null,
			});
		});

		it("a failing save shows the error message and stays open", async () => {
			tunnels.updateProfile.mockRejectedValueOnce(new Error("disk full"));
			const { getByText, onClose } = mount(profile);
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("disk full")).toBeTruthy());
			expect(onClose).not.toHaveBeenCalled();
		});

		it("a non-Error rejection is stringified", async () => {
			tunnels.updateProfile.mockRejectedValueOnce("plain failure");
			const { getByText } = mount(profile);
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("plain failure")).toBeTruthy());
		});
	});

	describe("validation", () => {
		it("requires a name", async () => {
			const { getByText } = mount({ kind: "new" });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("Name is required")).toBeTruthy());
		});

		it("requires host and user for SSH kinds", async () => {
			const { container, getByText } = mount({ kind: "new" });
			fireEvent.input(field(container, "Name"), { target: { value: "n" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("Host and user are required")).toBeTruthy());
		});

		it("requires a URL for Direct", async () => {
			const { container, getByText } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteDirect" } });
			fireEvent.input(field(container, "Name"), { target: { value: "n" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("URL is required")).toBeTruthy());
		});

		it("requires a pairing bundle for a new Relay", async () => {
			const { container, getByText } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteRelay" } });
			fireEvent.input(field(container, "Name"), { target: { value: "n" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("Pairing bundle is required")).toBeTruthy());
		});

		it("requires an Instance ID in Local instance mode", async () => {
			const { container, getByText, getByLabelText } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteLocal" } });
			fireEvent.input(field(container, "Name"), { target: { value: "n" } });
			fireEvent.click(getByLabelText("Named instance"));
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(getByText("Instance ID is required")).toBeTruthy());
		});
	});

	describe("Local transport", () => {
		it("a new Local connection defaults to a manual port and saves port with no instance id", async () => {
			const { container, getByText, onClose } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteLocal" } });
			fireEvent.input(field(container, "Name"), { target: { value: "loc" } });
			expect(field(container, "Port").value).toBe("9877");
			fireEvent.input(field(container, "Port"), { target: { value: "9000" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: { type: "Local", port: 9000, instance_id: null },
				deploy: "never",
			});
		});

		it("an unparsable port falls back to the default daemon port", async () => {
			const { container, getByText, onClose } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteLocal" } });
			fireEvent.input(field(container, "Name"), { target: { value: "loc" } });
			fireEvent.input(field(container, "Port"), { target: { value: "9000" } });
			fireEvent.input(field(container, "Port"), { target: { value: "" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({ transport: { type: "Local", port: 9877 } });
		});

		it("an edited instance-based Local connection opens in instance mode and saves the trimmed id", async () => {
			const { container, getByText, onClose } = mount(conn({ type: "Local", port: null, instance_id: "dev-box" }));
			expect((field(container, "Kind") as HTMLSelectElement).value).toBe("RemoteLocal");
			expect(field(container, "Instance ID").value).toBe("dev-box");
			fireEvent.input(field(container, "Instance ID"), { target: { value: " other " } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				id: "c-1",
				transport: { type: "Local", port: null, instance_id: "other" },
			});
		});

		it("switching between Named instance and Manual port swaps the field", () => {
			const { container, getByLabelText, queryByText } = mount(conn({ type: "Local", port: null, instance_id: "x" }));
			fireEvent.click(getByLabelText("Manual port"));
			expect(queryByText("Instance ID")).toBeNull();
			expect(field(container, "Port")).toBeTruthy();
		});

		it("a port-only edited Local connection starts in port mode", () => {
			const { container } = mount(conn({ type: "Local", port: 1234, instance_id: null }));
			expect(field(container, "Port").value).toBe("1234");
		});
	});

	describe("Direct transport", () => {
		it("loads URL and saves the trimmed URL, auth username and typed password", async () => {
			const { container, getByText, onClose } = mount(
				conn({ type: "Direct", url: "http://x:1" }, { auth_username: "tuic" }),
			);
			expect((field(container, "Kind") as HTMLSelectElement).value).toBe("RemoteDirect");
			expect(field(container, "Auth username (optional)").value).toBe("tuic");
			fireEvent.input(field(container, "URL"), { target: { value: " http://y:2 " } });
			fireEvent.input(field(container, "Auth username (optional)"), { target: { value: "  " } });
			fireEvent.input(field(container, "Auth password (optional)"), { target: { value: "s3cret" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: { type: "Direct", url: "http://y:2" },
				auth_username: null,
			});
			expect(actions.setPassword).toHaveBeenCalledWith("c-1", "s3cret");
		});

		it("an existing connection without a pin carries none", async () => {
			const { getByText, onClose } = mount(conn({ type: "Direct", url: "http://x:1", tls_fingerprint: null }));
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: { type: "Direct", url: "http://x:1" },
			});
			expect((actions.addConnection.mock.calls[0][0] as { transport: object }).transport).not.toHaveProperty(
				"tls_fingerprint",
			);
		});

		it("shows 'Password stored' when the vault has one", async () => {
			actions.hasPassword.mockResolvedValueOnce(true);
			const { getByPlaceholderText, getByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
			await waitFor(() => expect(getByPlaceholderText("Password stored — leave blank to keep it")).toBeTruthy());
			expect(getByText("Clear stored password")).toBeTruthy();
		});

		it("a vault read failure just hides the clear button", async () => {
			actions.hasPassword.mockRejectedValueOnce(new Error("vault down"));
			const { getByPlaceholderText, queryByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
			await waitFor(() => expect(actions.hasPassword).toHaveBeenCalled());
			expect(getByPlaceholderText("No password set")).toBeTruthy();
			expect(queryByText("Clear stored password")).toBeNull();
		});

		it("a failed Clear stored password surfaces the error", async () => {
			actions.hasPassword.mockResolvedValueOnce(true);
			actions.setPassword.mockRejectedValueOnce(new Error("vault locked"));
			const { getByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
			await waitFor(() => expect(getByText("Clear stored password")).toBeTruthy());
			fireEvent.click(getByText("Clear stored password"));
			await waitFor(() => expect(getByText("vault locked")).toBeTruthy());
		});

		it("a live-but-disconnected-status connection is not disconnected again", async () => {
			statuses["c-1"] = { status: "disconnected" };
			const { getByText, onClose } = mount(conn({ type: "Direct", url: "http://x:1" }));
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.disconnect).not.toHaveBeenCalled();
		});
	});

	describe("Relay transport", () => {
		it("a new Relay saves with the relay username, never a password, and stores the bundle", async () => {
			const { container, getByText, onClose } = mount({ kind: "new" });
			fireEvent.change(field(container, "Kind"), { target: { value: "RemoteRelay" } });
			fireEvent.input(field(container, "Name"), { target: { value: "relay" } });
			fireEvent.input(field(container, "Pairing bundle"), { target: { value: "  BUNDLE  " } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: { type: "Relay" },
				auth_username: "relay",
			});
			expect(actions.setRelayPairing).toHaveBeenCalledWith(expect.any(String), "BUNDLE");
			expect(actions.setPassword).not.toHaveBeenCalled();
		});

		it("an edited Relay may keep its stored pairing (blank bundle) and Test Connection is disabled", async () => {
			const { container, getByText, onClose } = mount(conn({ type: "Relay" }));
			const textarea = field(container, "Pairing bundle") as HTMLTextAreaElement;
			expect(textarea.placeholder).toBe("Leave blank to keep the stored pairing");
			expect((getByText("Test Connection") as HTMLButtonElement).disabled).toBe(true);
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.setRelayPairing).not.toHaveBeenCalled();
		});
	});

	describe("SSH Remote Server", () => {
		const sshConn = (extra: Record<string, unknown> = {}) =>
			conn({ type: "Ssh", ssh, remote_daemon_port: 9876, ...extra });

		it("loads provisioning fields from an edited connection and saves them", async () => {
			const { container, getByText, onClose } = mount(
				sshConn({ start_if_not_running: true, leave_running_on_disconnect: true, instance_id: "dev-box" }),
			);
			expect(field(container, "Instance ID (optional)").value).toBe("dev-box");
			expect(getByText("Leave it running on disconnect")).toBeTruthy();
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: {
					type: "Ssh",
					remote_daemon_port: 9876,
					start_if_not_running: true,
					leave_running_on_disconnect: true,
					instance_id: "dev-box",
				},
				survive_secs: 600,
			});
		});

		it("the leave-running option is hidden until start-if-not-running is on", () => {
			const { getByLabelText, queryByText } = mount({
				kind: "new",
				prefill: { name: "p", ssh: { host: "h", port: 22, user: "u" } },
			});
			expect(queryByText("Leave it running on disconnect")).toBeNull();
			fireEvent.click(getByLabelText("Offer to start the remote daemon if it is not running"));
			expect(queryByText("Leave it running on disconnect")).not.toBeNull();
		});

		it("leave-running is dropped from the saved shape when start-if-not-running is off", async () => {
			const { getByText, onClose } = mount(sshConn({ start_if_not_running: false, leave_running_on_disconnect: true }));
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			const t = (actions.addConnection.mock.calls[0][0] as { transport: object }).transport;
			expect(t).not.toHaveProperty("leave_running_on_disconnect");
			expect(t).not.toHaveProperty("start_if_not_running");
		});

		it("unparsable numeric fields fall back to their defaults", async () => {
			const { container, getByText, onClose } = mount(sshConn());
			fireEvent.input(field(container, "Remote daemon port"), { target: { value: "" } });
			fireEvent.input(field(container, "Keep ephemeral daemon alive (minutes)"), { target: { value: "0" } });
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.addConnection.mock.calls[0][0]).toMatchObject({
				transport: { remote_daemon_port: 9877 },
				survive_secs: 60,
			});
		});

		it("changing the auth switch and Test Connection sends the trimmed username and typed password", async () => {
			const { container, getByText } = mount(sshConn());
			fireEvent.input(field(container, "Auth username (optional)"), { target: { value: " me " } });
			fireEvent.input(field(container, "Auth password (optional)"), { target: { value: "pw" } });
			fireEvent.click(getByText("Test Connection"));
			await waitFor(() => expect(actions.testConnection).toHaveBeenCalled());
			expect(actions.testConnection.mock.calls[0][0]).toMatchObject({ auth_username: "me", password: "pw" });
		});

		it("saving a live connection that has a blank password does not touch the vault", async () => {
			statuses["c-1"] = { status: "connected" };
			const { getByText, onClose } = mount(sshConn());
			fireEvent.click(getByText("Save"));
			await waitFor(() => expect(onClose).toHaveBeenCalled());
			expect(actions.disconnect).toHaveBeenCalledWith("c-1");
			expect(actions.setPassword).not.toHaveBeenCalled();
		});
	});

	describe("Test Connection result messages", () => {
		const cases: Array<[{ type: string; reason?: string }, string]> = [
			[{ type: "Reachable" }, "Reachable"],
			[{ type: "AuthFailed" }, "Reachable, but authentication failed"],
			[{ type: "NotConfigured" }, "Reachable, but not configured yet (no username/password set on the target)"],
			[{ type: "InstanceNotFound" }, "Instance not found"],
			[{ type: "DaemonUnreachable", reason: "no daemon" }, "no daemon"],
			[{ type: "Unreachable", reason: "timeout" }, "Unreachable: timeout"],
		];
		for (const [result, text] of cases) {
			it(`shows "${text}" for ${result.type}`, async () => {
				actions.testConnection.mockResolvedValueOnce(result);
				const { getByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
				fireEvent.click(getByText("Test Connection"));
				await waitFor(() => expect(getByText(text)).toBeTruthy());
			});
		}

		it("a thrown Error becomes the message", async () => {
			actions.testConnection.mockRejectedValueOnce(new Error("boom"));
			const { getByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
			fireEvent.click(getByText("Test Connection"));
			await waitFor(() => expect(getByText("boom")).toBeTruthy());
		});

		it("a thrown non-Error is stringified", async () => {
			actions.testConnection.mockRejectedValueOnce("nope");
			const { getByText } = mount(conn({ type: "Direct", url: "http://x:1" }));
			fireEvent.click(getByText("Test Connection"));
			await waitFor(() => expect(getByText("nope")).toBeTruthy());
		});
	});

	it("Cancel closes without saving", () => {
		const { getByText, onClose } = mount({ kind: "new" });
		fireEvent.click(getByText("Cancel"));
		expect(onClose).toHaveBeenCalled();
		expect(actions.addConnection).not.toHaveBeenCalled();
	});
});
