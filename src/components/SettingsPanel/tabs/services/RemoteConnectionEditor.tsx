import { type Component, createSignal, For, onMount, Show } from "solid-js";
import { settingOptions } from "../../../../services/settingsCatalogue";
import type {
	DeployMode,
	DiscoveredSshHost,
	RemoteConnection,
	RemoteTransport,
	TestConnectionRequest,
} from "../../../../stores/remoteConnections";
import { remoteConnectionsStore } from "../../../../stores/remoteConnections";
import type { ForwardSpec, SshConnectionParams, TunnelProfile } from "../../../../stores/tunnels";
import { tunnelsStore } from "../../../../stores/tunnels";
import { randomUuid } from "../../../../utils/randomId";
import { SshConnectionFields } from "../../../shared/SshConnectionFields";
import { normalizeForwardForType, PortForwardsEditor } from "../../../TunnelsPanel/PortForwardsEditor";
import { Button } from "../../../ui/Button";
import { Input } from "../../../ui/Input";
import { Select } from "../../../ui/Select";
import { Switch } from "../../../ui/Switch";
import s from "../../Settings.module.css";

export type ConnectionKind = "SshTunnel" | "RemoteSsh" | "RemoteDirect" | "RemoteLocal" | "RemoteRelay";

/** A new connection prefilled from a discovered SSH host (Remote Server — SSH). */
export interface ConnectionPrefill {
	name: string;
	ssh: Pick<SshConnectionParams, "host" | "port" | "user">;
}

export type EditorTarget =
	| { kind: "new"; prefill?: ConnectionPrefill }
	| { kind: "edit-tunnel"; profile: TunnelProfile }
	| { kind: "edit-connection"; connection: RemoteConnection };

export interface RemoteConnectionEditorProps {
	target: EditorTarget;
	onClose: () => void;
}

/** New-SSH defaults. `strict_host_key_checking` is a tunnel profile's default;
 * a new Remote Server starts at `AcceptNew` until the user picks (see `hostKeyFor`). */
export function defaultSsh(): SshConnectionParams {
	return {
		host: "",
		port: 22,
		user: "",
		identity_file: null,
		server_alive_interval: 15,
		server_alive_count_max: 3,
		strict_host_key_checking: "Yes",
		compression: true,
	};
}

/** `RemoteConnection::new_ssh`'s Rust default / what a freshly-started
 * `tuic-remote` binary actually listens on (`TUIC_PORT` fallback). */
export const DEFAULT_REMOTE_DAEMON_PORT = 9877;

/** A new connection's defaults for the Remote Server fields the SSH form does not cover. */
export const DEFAULT_DEPLOY: DeployMode = "never";
export const DEFAULT_SURVIVE_MINUTES = 30;

/** Editor prefill for a discovered SSH host — matched by the name to connect with. */
export function prefillFromDiscoveredHost(host: DiscoveredSshHost): ConnectionPrefill {
	return { name: host.host, ssh: { host: host.host, port: host.port ?? 22, user: host.user ?? "" } };
}

/** What `tuic-remote --instance` accepts: a lowercase DNS label other than "default". */
export function isRemoteInstanceId(id: string): boolean {
	return id !== "default" && id.length <= 63 && /^[a-z0-9]([a-z0-9-]*[a-z0-9])?$/.test(id);
}

/**
 * The host-key policy the form shows and saves. Both kinds honour the stored
 * value at runtime (`remote_runtime::ssh_profile` keeps it), so whatever the
 * user picked — or what an edited item already stores — wins. Until a NEW
 * connection's user picks, the kind's own default applies: `Yes` for a tunnel
 * profile, `AcceptNew` for a Remote Server (`RemoteConnection::new_ssh`), whose
 * first Connect would otherwise fail on any host not yet in known_hosts.
 */
export function hostKeyFor(
	kind: ConnectionKind,
	picked: SshConnectionParams["strict_host_key_checking"] | null,
): SshConnectionParams["strict_host_key_checking"] {
	return picked ?? (kind === "SshTunnel" ? "Yes" : "AcceptNew");
}

function initialKind(target: EditorTarget): ConnectionKind {
	if (target.kind === "edit-tunnel") return "SshTunnel";
	if (target.kind === "edit-connection") {
		switch (target.connection.transport.type) {
			case "Ssh":
				return "RemoteSsh";
			case "Direct":
				return "RemoteDirect";
			case "Local":
				return "RemoteLocal";
			case "Relay":
				return "RemoteRelay";
		}
	}
	return target.prefill ? "RemoteSsh" : "SshTunnel";
}

function initialSsh(target: EditorTarget): SshConnectionParams {
	if (target.kind === "edit-tunnel") return target.profile.ssh;
	if (target.kind === "edit-connection" && target.connection.transport.type === "Ssh") {
		return target.connection.transport.ssh;
	}
	if (target.kind === "new" && target.prefill) return { ...defaultSsh(), ...target.prefill.ssh };
	return defaultSsh();
}

function initialName(target: EditorTarget): string {
	if (target.kind === "edit-tunnel") return target.profile.name;
	if (target.kind === "edit-connection") return target.connection.name;
	return target.prefill?.name ?? "";
}

/**
 * The merged connection editor — one form, "Name" + a "Kind" dropdown with
 * exactly four options ("SSH Tunnel" / "Remote Server — SSH" /
 * "Remote Server — Direct" / "Remote Server — Local"); the rest of the form
 * swaps based on Kind, sharing `SshConnectionFields` between "SSH Tunnel" and
 * "Remote Server — SSH". Saves to `tunnels/*.toml` (via `tunnelsStore`) or
 * `connections.json` (via `remoteConnectionsStore`) depending on Kind — an
 * implementation detail invisible to the user.
 *
 * Story: SSH Tunnels + Remote Servers consolidation, "Merged connection model".
 *
 * Editing an existing item fixes the Kind (switching an existing tunnel
 * profile's Kind to a Remote Server kind, or vice versa, doesn't map cleanly
 * onto "Save" — they're different backing stores/id spaces). "Add Connection"
 * always starts fresh with Kind selectable, defaulting to "SSH Tunnel".
 *
 * A Remote Server keeps every field the connection list can act on: the
 * deployment mode and ephemeral-daemon lifetime (SSH only), auto-update, and
 * the vault password (blank keeps the stored one; "Clear stored password"
 * forgets it). Saving an edited connection that is live disconnects it first,
 * then stores the password once the connection exists — the vault key is its id.
 */
export const RemoteConnectionEditor: Component<RemoteConnectionEditorProps> = (props) => {
	const target = props.target;
	const isEdit = target.kind !== "new";
	const existingProfileId = target.kind === "edit-tunnel" ? target.profile.id : null;
	const existingConnection = target.kind === "edit-connection" ? target.connection : null;

	const [kind, setKind] = createSignal<ConnectionKind>(initialKind(target));
	const [name, setName] = createSignal(initialName(target));
	const [ssh, setSsh] = createSignal<SshConnectionParams>(initialSsh(target));
	// The host-key policy the user (or the stored item) chose; `null` on a new
	// connection until the select changes, so the kind's default applies.
	const [pickedHostKey, setPickedHostKey] = createSignal<SshConnectionParams["strict_host_key_checking"] | null>(
		isEdit ? initialSsh(target).strict_host_key_checking : null,
	);
	const shownSsh = (): SshConnectionParams => ({
		...ssh(),
		strict_host_key_checking: hostKeyFor(kind(), pickedHostKey()),
	});
	const [forwards, setForwards] = createSignal<ForwardSpec[]>(
		target.kind === "edit-tunnel" ? target.profile.forwards : [],
	);
	const [autoConnect, setAutoConnect] = createSignal(
		target.kind === "edit-tunnel" ? target.profile.auto_connect : false,
	);
	const [remoteDaemonPort, setRemoteDaemonPort] = createSignal(
		existingConnection?.transport.type === "Ssh"
			? existingConnection.transport.remote_daemon_port
			: DEFAULT_REMOTE_DAEMON_PORT,
	);
	const existingSsh = existingConnection?.transport.type === "Ssh" ? existingConnection.transport : null;
	const [startIfNotRunning, setStartIfNotRunning] = createSignal(existingSsh?.start_if_not_running ?? false);
	const [leaveRunningOnDisconnect, setLeaveRunningOnDisconnect] = createSignal(
		existingSsh?.leave_running_on_disconnect ?? false,
	);
	const [sshInstanceId, setSshInstanceId] = createSignal(existingSsh?.instance_id ?? "");
	const [directUrl, setDirectUrl] = createSignal(
		existingConnection?.transport.type === "Direct" ? existingConnection.transport.url : "",
	);
	// Never typed here: set only by Connect's certificate confirmation. Carried
	// through Save so editing another field does not un-pin; cleared when the
	// URL changes (a pin belongs to the target it was captured from) or on
	// "Forget pinned certificate" (the next Connect asks again).
	const [directTlsFingerprint, setDirectTlsFingerprint] = createSignal<string | null>(
		existingConnection?.transport.type === "Direct" ? (existingConnection.transport.tls_fingerprint ?? null) : null,
	);
	const initialLocal = existingConnection?.transport.type === "Local" ? existingConnection.transport : null;
	const [localMode, setLocalMode] = createSignal<"instance" | "port">(initialLocal?.instance_id ? "instance" : "port");
	const [localInstanceId, setLocalInstanceId] = createSignal(initialLocal?.instance_id ?? "");
	const [localPort, setLocalPort] = createSignal(initialLocal?.port ?? DEFAULT_REMOTE_DAEMON_PORT);
	// Transient import draft: Save sends it to the credential vault, never to
	// connections.json. Blank on edit keeps the stored pairing.
	const [relayBundle, setRelayBundle] = createSignal("");
	const [deploy, setDeploy] = createSignal<DeployMode>(existingConnection?.deploy ?? DEFAULT_DEPLOY);
	const [surviveMinutes, setSurviveMinutes] = createSignal(
		existingConnection ? Math.max(1, Math.round(existingConnection.survive_secs / 60)) : DEFAULT_SURVIVE_MINUTES,
	);
	const [autoUpdate, setAutoUpdate] = createSignal(existingConnection?.auto_update ?? false);
	const [authUsername, setAuthUsername] = createSignal(existingConnection?.auth_username ?? "");
	// Plaintext, in-progress only — never pre-filled from a saved connection
	// (the password is never round-tripped out of the vault for display).
	const [password, setPassword] = createSignal("");
	const [passwordExists, setPasswordExists] = createSignal(false);

	const [saving, setSaving] = createSignal(false);
	const [error, setError] = createSignal("");
	const [testing, setTesting] = createSignal(false);
	const [testResult, setTestResult] = createSignal<{ ok: boolean; text: string } | null>(null);

	onMount(async () => {
		if (existingConnection) {
			// Best-effort: a vault read failure only hides "Clear stored password".
			setPasswordExists(await remoteConnectionsStore.hasPassword(existingConnection.id).catch(() => false));
		}
	});

	const patchSsh = (patch: Partial<SshConnectionParams>) => {
		if (patch.strict_host_key_checking) setPickedHostKey(patch.strict_host_key_checking);
		setSsh((cur) => ({ ...cur, ...patch }));
	};

	const trimmedSsh = (): SshConnectionParams => ({
		...ssh(),
		host: ssh().host.trim(),
		user: ssh().user.trim(),
		identity_file: ssh().identity_file?.trim() || null,
		strict_host_key_checking: hostKeyFor(kind(), pickedHostKey()),
	});

	/** Build the `RemoteTransport` the current form describes, for both Save
	 * and Test Connection. For `SshTunnel`, `remote_daemon_port` is unused by
	 * either caller (`test_connection_impl`'s `Ssh` arm ignores it; Save never
	 * reads this return value for that Kind at all) — 0 is a safe placeholder. */
	function buildTransport(): RemoteTransport {
		if (kind() === "SshTunnel") {
			return { type: "Ssh", ssh: trimmedSsh(), remote_daemon_port: 0 };
		}
		if (kind() === "RemoteSsh") {
			// The provisioning fields are sent only when set, the way the backend
			// writes them, so an unused feature leaves the saved shape unchanged.
			const instanceId = sshInstanceId().trim();
			return {
				type: "Ssh",
				ssh: trimmedSsh(),
				remote_daemon_port: remoteDaemonPort(),
				...(startIfNotRunning() ? { start_if_not_running: true } : {}),
				...(startIfNotRunning() && leaveRunningOnDisconnect() ? { leave_running_on_disconnect: true } : {}),
				...(instanceId ? { instance_id: instanceId } : {}),
			};
		}
		if (kind() === "RemoteDirect") {
			// The pin is sent only when there is one, like the backend writes it.
			const pin = directTlsFingerprint();
			return { type: "Direct", url: directUrl().trim(), ...(pin ? { tls_fingerprint: pin } : {}) };
		}
		if (kind() === "RemoteRelay") return { type: "Relay" };
		return {
			type: "Local",
			port: localMode() === "port" ? localPort() : null,
			instance_id: localMode() === "instance" ? localInstanceId().trim() || null : null,
		};
	}

	/** The form's validation error for the current Kind, or null. */
	function validationError(): string | null {
		if (!name().trim()) return "Name is required";
		if (kind() === "SshTunnel" || kind() === "RemoteSsh") {
			const ssh_ = trimmedSsh();
			if (!ssh_.host || !ssh_.user) return "Host and user are required";
		}
		if (kind() === "RemoteSsh") {
			const instanceId = sshInstanceId().trim();
			if (instanceId && !isRemoteInstanceId(instanceId)) {
				return 'Instance ID must be a lowercase DNS label (letters, digits, hyphens; not "default")';
			}
		}
		if (kind() === "RemoteDirect" && !directUrl().trim()) return "URL is required";
		if (kind() === "RemoteRelay" && !existingConnection && !relayBundle().trim()) {
			return "Pairing bundle is required";
		}
		if (kind() === "RemoteLocal" && localMode() === "instance" && !localInstanceId().trim()) {
			return "Instance ID is required";
		}
		return null;
	}

	const handleClearPassword = async () => {
		if (!existingConnection) return;
		try {
			// An empty password is the vault's "forget it" request.
			await remoteConnectionsStore.setPassword(existingConnection.id, "");
			setPasswordExists(false);
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		}
	};

	const handleTest = async () => {
		setTesting(true);
		setTestResult(null);
		try {
			const isRemoteKind = kind() !== "SshTunnel";
			const request: TestConnectionRequest = {
				transport: buildTransport(),
				auth_username: isRemoteKind ? authUsername().trim() || null : null,
				password: isRemoteKind ? password() || null : null,
			};
			const result = await remoteConnectionsStore.testConnection(request);
			setTestResult(describeTestResult(result));
		} catch (err) {
			setTestResult({ ok: false, text: err instanceof Error ? err.message : String(err) });
		} finally {
			setTesting(false);
		}
	};

	const handleSave = async () => {
		const invalid = validationError();
		if (invalid) {
			setError(invalid);
			return;
		}

		setSaving(true);
		setError("");
		try {
			if (kind() === "SshTunnel") {
				const data = {
					name: name().trim(),
					ssh: trimmedSsh(),
					forwards: forwards().map(normalizeForwardForType),
					auto_connect: autoConnect(),
				};
				if (existingProfileId) {
					await tunnelsStore.updateProfile({ id: existingProfileId, ...data });
				} else {
					await tunnelsStore.createProfile(data);
				}
			} else {
				const isSsh = kind() === "RemoteSsh";
				const isRelay = kind() === "RemoteRelay";
				const conn: RemoteConnection = {
					// Edit keeps every field this form does not own (e.g. `enabled`).
					...(existingConnection ?? { enabled: true }),
					// No prefix: the backend's `validate()` requires `id` to be a bare
					// UUID (`Uuid::parse_str`), rejecting anything else.
					id: existingConnection?.id ?? randomUuid(),
					name: name().trim(),
					transport: buildTransport(),
					// The relay channel delivers the daemon token itself; no password is traded.
					auth_username: isRelay ? "relay" : authUsername().trim() || null,
					auto_update: autoUpdate(),
					deploy: isSsh ? deploy() : "never",
					survive_secs: Math.max(60, Math.round(surviveMinutes() * 60)),
				};
				if (existingConnection) {
					const live = remoteConnectionsStore.getConnectionState(existingConnection.id)?.status;
					if (live && live !== "disconnected") await remoteConnectionsStore.disconnect(existingConnection.id);
				}
				await remoteConnectionsStore.addConnection(conn);
				// After the connection exists: the vault key is its id. Blank means
				// "keep what is in the vault" — the field can never show it.
				if (password() && !isRelay) await remoteConnectionsStore.setPassword(conn.id, password());
				if (isRelay && relayBundle().trim()) {
					await remoteConnectionsStore.setRelayPairing(conn.id, relayBundle().trim());
				}
			}
			props.onClose();
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		} finally {
			setSaving(false);
		}
	};

	const AuthFields: Component = () => (
		<>
			<label style={{ display: "flex", gap: "8px", "align-items": "center" }}>
				Auto-update remote daemons
				<Switch
					role="checkbox"
					data-setting-id="connections.connections.{id}.auto_update"
					class={s.leadingControl}
					checked={autoUpdate()}
					onChange={(e) => setAutoUpdate(e.currentTarget.checked)}
				/>
			</label>
			<div class={s.group}>
				<label>Auth username (optional)</label>
				<Input
					data-setting-id="connections.connections.{id}.auth_username"
					type="text"
					autocomplete="off"
					autocorrect="off"
					autocapitalize="off"
					spellcheck={false}
					value={authUsername()}
					onInput={(e) => setAuthUsername(e.currentTarget.value)}
				/>
			</div>
			<div class={s.group}>
				<label>Auth password (optional)</label>
				<Input
					data-setting-id="connections.{id}.credential"
					type="password"
					autocomplete="off"
					value={password()}
					onInput={(e) => setPassword(e.currentTarget.value)}
					placeholder={passwordExists() ? "Password stored — leave blank to keep it" : "No password set"}
				/>
				<Show when={passwordExists()}>
					<Button
						data-setting-id="connections.{id}.credential"
						size="compact"
						style={{ "margin-top": "6px" }}
						onClick={handleClearPassword}
					>
						Clear stored password
					</Button>
				</Show>
				<p class={s.hint} style={{ margin: "4px 0 0" }}>
					The password is kept in the OS credential vault, never in connections.json. It is traded for the daemon's
					session token on every connect — <code>tuic-remote</code> authenticates every request, so a connection without
					one reaches only <code>/health</code>.
				</p>
			</div>
		</>
	);

	return (
		<div
			class={s.group}
			style={{ background: "var(--bg-secondary, rgba(255,255,255,0.03))", padding: "12px", "border-radius": "6px" }}
		>
			<div style={{ display: "grid", gap: "8px" }}>
				<div class={s.group}>
					<label>Name</label>
					<Input
						data-setting-id="connections.connections.{id}.name"
						type="text"
						value={name()}
						onInput={(e) => setName(e.currentTarget.value)}
					/>
				</div>

				<div class={s.group}>
					<label>Kind</label>
					<Select
						data-non-setting="Chooses which editor form (SSH tunnel profile or Remote Server transport) is shown; Save writes the record's type"
						value={kind()}
						disabled={isEdit}
						onChange={(e) => setKind(e.currentTarget.value as ConnectionKind)}
					>
						<option value="SshTunnel">SSH Tunnel</option>
						<option value="RemoteSsh">Remote Server — SSH</option>
						<option value="RemoteDirect">Remote Server — Direct</option>
						<option value="RemoteLocal">Remote Server — Local</option>
						<option value="RemoteRelay">Remote Server — Relay</option>
					</Select>
				</div>

				<Show when={kind() === "SshTunnel"}>
					<SshConnectionFields
						value={shownSsh()}
						onChange={patchSsh}
						settingIdPrefix="tunnels.profiles.{id}.ssh"
						fieldClass={s.editorField}
					/>
					<PortForwardsEditor forwards={forwards()} onChange={setForwards} defaultRemoteHost={ssh().host.trim()} />
					<label class={s.toggle}>
						<Switch
							role="checkbox"
							data-setting-id="tunnels.profiles.{id}.auto_connect"
							checked={autoConnect()}
							onChange={(e) => setAutoConnect(e.currentTarget.checked)}
						/>
						<span>Connect automatically on startup</span>
					</label>
				</Show>

				<Show when={kind() === "RemoteSsh"}>
					<SshConnectionFields
						value={shownSsh()}
						onChange={patchSsh}
						settingIdPrefix="connections.connections.{id}.transport.ssh"
						fieldClass={s.editorField}
					/>
					<p class={s.hint} style={{ margin: 0 }}>
						StrictHostKeyChecking applies to every SSH command run for this server (Connect's tunnel, Test Connection,
						deploy). AcceptNew pins a new host's key on first contact and refuses a changed one; Yes refuses any host
						whose key is not already in ~/.ssh/known_hosts — connect once with plain ssh first.
					</p>
					<div class={s.group}>
						<label>Remote daemon port</label>
						<Input
							data-setting-id="connections.connections.{id}.transport.remote_daemon_port"
							type="number"
							min={1}
							max={65535}
							value={remoteDaemonPort()}
							onInput={(e) =>
								setRemoteDaemonPort(Number.parseInt(e.currentTarget.value, 10) || DEFAULT_REMOTE_DAEMON_PORT)
							}
						/>
					</div>
					<div class={s.group}>
						<label>Deployment</label>
						<Select
							data-setting-id="connections.connections.{id}.deploy"
							value={deploy()}
							onChange={(e) => setDeploy(e.currentTarget.value as DeployMode)}
						>
							<For
								each={settingOptions("connections.connections.{id}.deploy", {
									never: "Never deploy",
									on_connect: "Deploy on connect",
									installed: "Installed service",
								})}
							>
								{(option) => <option value={option.value}>{option.label}</option>}
							</For>
						</Select>
					</div>
					<div class={s.group}>
						<label>Keep ephemeral daemon alive (minutes)</label>
						<Input
							data-setting-id="connections.connections.{id}.survive_secs"
							type="number"
							min={1}
							value={surviveMinutes()}
							onInput={(e) => setSurviveMinutes(Math.max(1, Number.parseInt(e.currentTarget.value, 10) || 1))}
						/>
					</div>
					<div class={s.group}>
						<label>Instance ID (optional)</label>
						<Input
							data-setting-id="connections.connections.{id}.transport.instance_id"
							type="text"
							placeholder="e.g. dev-box"
							value={sshInstanceId()}
							onInput={(e) => setSshInstanceId(e.currentTarget.value)}
						/>
						<p class={s.hint} style={{ margin: "4px 0 0" }}>
							Passed as <code>--instance</code> when this app starts the remote daemon or sets its password. It is never
							used to discover a port.
						</p>
					</div>
					{/* Text before the switch (`leadingControl` puts it first), as the
					    auto-update toggle does, so the search index can read the label. */}
					<label style={{ display: "flex", gap: "8px", "align-items": "center" }}>
						Offer to start the remote daemon if it is not running
						<Switch
							role="checkbox"
							data-setting-id="connections.connections.{id}.transport.start_if_not_running"
							class={s.leadingControl}
							checked={startIfNotRunning()}
							onChange={(e) => setStartIfNotRunning(e.currentTarget.checked)}
						/>
					</label>
					<Show when={startIfNotRunning()}>
						<label style={{ display: "flex", gap: "8px", "align-items": "center" }}>
							Leave it running on disconnect
							<Switch
								role="checkbox"
								data-setting-id="connections.connections.{id}.transport.leave_running_on_disconnect"
								class={s.leadingControl}
								checked={leaveRunningOnDisconnect()}
								onChange={(e) => setLeaveRunningOnDisconnect(e.currentTarget.checked)}
							/>
						</label>
					</Show>
					<p class={s.hint} style={{ margin: "0" }}>
						With "Never deploy", a Connect that finds no daemon offers to start one; you see every remote command before
						anything runs.
					</p>
					<AuthFields />
				</Show>

				<Show when={kind() === "RemoteDirect"}>
					<div class={s.group}>
						<label>URL</label>
						<Input
							data-setting-id="connections.connections.{id}.transport.url"
							type="text"
							placeholder="http://192.168.1.100:9877"
							value={directUrl()}
							onInput={(e) => {
								setDirectUrl(e.currentTarget.value);
								// A pin belongs to the URL it was captured from.
								setDirectTlsFingerprint(null);
							}}
						/>
						<Show when={directTlsFingerprint()}>
							<p class={s.hint}>
								Certificate pinned: <code>{directTlsFingerprint()}</code>{" "}
								<Button
									data-setting-id="connections.connections.{id}.transport.tls_fingerprint"
									variant="ghost"
									size="compact"
									onClick={() => setDirectTlsFingerprint(null)}
								>
									Forget pinned certificate
								</Button>
							</p>
						</Show>
					</div>
					<AuthFields />
				</Show>

				<Show when={kind() === "RemoteLocal"}>
					<div class={s.group}>
						<label>Target</label>
						<div style={{ display: "flex", gap: "16px", "align-items": "center" }}>
							<label style={{ display: "flex", gap: "4px", "align-items": "center" }}>
								<input
									data-non-setting="Chooses which Local target field is shown; Save writes the instance id or the port"
									type="radio"
									name="remote-local-mode"
									checked={localMode() === "instance"}
									onChange={() => setLocalMode("instance")}
								/>
								Named instance
							</label>
							<label style={{ display: "flex", gap: "4px", "align-items": "center" }}>
								<input
									data-non-setting="Chooses which Local target field is shown; Save writes the instance id or the port"
									type="radio"
									name="remote-local-mode"
									checked={localMode() === "port"}
									onChange={() => setLocalMode("port")}
								/>
								Manual port
							</label>
						</div>
					</div>
					<Show when={localMode() === "instance"}>
						<div class={s.group}>
							<label>Instance ID</label>
							<Input
								data-setting-id="connections.connections.{id}.transport.instance_id"
								type="text"
								placeholder="e.g. dev-box"
								value={localInstanceId()}
								onInput={(e) => setLocalInstanceId(e.currentTarget.value)}
							/>
						</div>
					</Show>
					<Show when={localMode() === "port"}>
						<div class={s.group}>
							<label>Port</label>
							<Input
								data-setting-id="connections.connections.{id}.transport.port"
								type="number"
								value={localPort()}
								onInput={(e) => setLocalPort(Number.parseInt(e.currentTarget.value, 10) || DEFAULT_REMOTE_DAEMON_PORT)}
							/>
						</div>
					</Show>
					<AuthFields />
				</Show>

				<Show when={kind() === "RemoteRelay"}>
					<div class={s.group}>
						<label>Pairing bundle</label>
						<textarea
							data-non-setting="Transient pairing-bundle import draft; Save sends it to the credential vault, not connection configuration"
							rows={3}
							autocomplete="off"
							spellcheck={false}
							placeholder={
								existingConnection
									? "Leave blank to keep the stored pairing"
									: "Paste the bundle printed by tuic-remote --relay-pair (stored in the OS vault)"
							}
							value={relayBundle()}
							onInput={(e) => setRelayBundle(e.currentTarget.value)}
						/>
						<p class={s.hint} style={{ margin: "4px 0 0" }}>
							Run <code>tuic-remote --relay-pair wss://your-relay --relay-register</code> on the remote machine, paste
							its output here, and delete any file you saved it to. The bundle holds a secret the relay never sees.
						</p>
					</div>
					<label style={{ display: "flex", gap: "8px", "align-items": "center" }}>
						Auto-update remote daemons
						<Switch
							role="checkbox"
							data-setting-id="connections.connections.{id}.auto_update"
							class={s.leadingControl}
							checked={autoUpdate()}
							onChange={(e) => setAutoUpdate(e.currentTarget.checked)}
						/>
					</label>
				</Show>

				<div style={{ display: "flex", gap: "8px", "align-items": "center" }}>
					<Button
						data-non-setting="Explicit SSH discovery or authentication probe; not configuration persistence"
						onClick={handleTest}
						disabled={testing() || kind() === "RemoteRelay"}
					>
						{testing() ? "Testing..." : "Test Connection"}
					</Button>
					<Show when={testResult()}>
						{(result) => (
							<span
								style={{
									"font-size": "var(--font-sm)",
									color: result().ok ? "var(--success)" : "var(--error, #e06c75)",
								}}
							>
								{result().text}
							</span>
						)}
					</Show>
				</div>

				<div style={{ display: "flex", gap: "8px", "justify-content": "flex-end" }}>
					<Button
						data-non-setting="Create, update or remove a stable connection through the existing owner"
						variant="primary"
						onClick={handleSave}
						disabled={saving()}
					>
						{saving() ? "Saving..." : "Save"}
					</Button>
					<Button data-non-setting="Open, prefill, cancel or close the connection editor" onClick={props.onClose}>
						Cancel
					</Button>
				</div>
				<Show when={error()}>
					<p class={s.hint} style={{ color: "var(--error, #e06c75)" }}>
						{error()}
					</p>
				</Show>
			</div>
		</div>
	);
};

/** Human-readable classification of a `ConnectionTestResult` for the UI —
 * mirrors `ConnectionTestResult`'s Rust variants exactly (Phase 2's design). */
function describeTestResult(result: Awaited<ReturnType<typeof remoteConnectionsStore.testConnection>>): {
	ok: boolean;
	text: string;
} {
	switch (result.type) {
		case "Reachable":
			return { ok: true, text: "Reachable" };
		case "AuthFailed":
			return { ok: false, text: "Reachable, but authentication failed" };
		case "NotConfigured":
			return { ok: false, text: "Reachable, but not configured yet (no username/password set on the target)" };
		case "PasswordRequired":
			return { ok: false, text: "Reachable, but it requires a password — enter it above to test it" };
		case "InstanceNotFound":
			return { ok: false, text: "Instance not found" };
		case "DaemonUnreachable":
			return { ok: false, text: result.reason };
		default:
			return { ok: false, text: `Unreachable: ${result.reason}` };
	}
}
