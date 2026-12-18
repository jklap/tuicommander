import { render, waitFor } from "@solidjs/testing-library";
import { type ComponentProps, createSignal } from "solid-js";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke, registerTauriCommand } from "../mocks/tauri";

// biome-ignore lint/suspicious/noExplicitAny: captured Solid props objects are read lazily by the tests
type Captured = Record<string, any>;

const h = vi.hoisted(() => ({
	captured: {} as Record<string, Record<string, unknown>>,
	confirmFolderDrop: vi.fn().mockResolvedValue(undefined),
	terminals: { state: { activeId: null as string | null }, update: vi.fn() },
	repoGet: vi.fn(),
	prData: vi.fn(),
	connections: vi.fn(),
}));

function spy(name: string) {
	return (props: Record<string, unknown>) => {
		h.captured[name] = props;
		return null;
	};
}

vi.mock("../../hooks/useFileDrop", () => ({ confirmFolderDrop: h.confirmFolderDrop }));
vi.mock("../../stores/terminals", () => ({ terminalsStore: h.terminals }));
vi.mock("../../stores/repositories", () => ({ repositoriesStore: { get: h.repoGet } }));
vi.mock("../../stores/github", () => ({ githubStore: { getBranchPrData: h.prData } }));
vi.mock("../../stores/remoteConnections", () => ({ remoteConnectionsStore: { getConnections: h.connections } }));
vi.mock("../../components/ConfirmDialog", () => ({
	ConfirmDialog: (props: Record<string, unknown>) => {
		h.captured[props.onDiscard ? "ConfirmDialog:state" : "ConfirmDialog:drop"] = props;
		return null;
	},
}));
vi.mock("../../components/ContextMenu", () => ({ ContextMenu: spy("ContextMenu") }));
vi.mock("../../components/McpConfirmHost/McpConfirmHost", () => ({ McpConfirmHost: () => null }));
vi.mock("../../components/WorkflowDesigner/WorkflowApprovalHost", () => ({ WorkflowApprovalHost: () => null }));
vi.mock("../../components/PtyOpenUrlHost/PtyOpenUrlHost", () => ({ PtyOpenUrlHost: () => null }));
vi.mock("../../components/QuitDialog/CloseDialog", () => ({ CloseDialog: () => null }));
vi.mock("../../components/StateExplainModal/StateExplainHost", () => ({ StateExplainHost: () => null }));
vi.mock("../../components/UpdateProgressDialog", () => ({ UpdateProgressDialog: () => null }));
vi.mock("../../components/PostMergeCleanupDialog/PostMergeCleanupDialog", () => ({
	PostMergeCleanupDialog: spy("PostMergeCleanupDialog"),
}));
vi.mock("../../components/PromptDialog", () => ({
	PromptDialog: (props: Record<string, unknown>) => {
		h.captured[`PromptDialog:${props.title}`] = props;
		return null;
	},
}));
vi.mock("../../components/RemoteRepoPicker", () => ({
	RemoteRepoPicker: (props: Record<string, unknown>) => {
		h.captured[props.connectionId ? "RemoteRepoPicker:remote" : "RemoteRepoPicker:local"] = props;
		return null;
	},
}));
vi.mock("../../components/SettingsPanel", () => ({ SettingsPanel: spy("SettingsPanel") }));
vi.mock("../../components/HelpPanel", () => ({ HelpPanel: spy("HelpPanel") }));
vi.mock("../../components/TaskQueuePanel", () => ({ TaskQueuePanel: spy("TaskQueuePanel") }));
vi.mock("../../components/RenameBranchDialog", () => ({ RenameBranchDialog: spy("RenameBranchDialog") }));
vi.mock("../../components/CreateBranchDialog", () => ({ CreateBranchDialog: spy("CreateBranchDialog") }));
vi.mock("../../components/CreateWorktreeDialog", () => ({ CreateWorktreeDialog: spy("CreateWorktreeDialog") }));
vi.mock("../../components/RunCommandDialog", () => ({ RunCommandDialog: spy("RunCommandDialog") }));
vi.mock("../../components/ProcessManagerModal/ProcessManagerModal", () => ({
	ProcessManagerModal: spy("ProcessManagerModal"),
}));
vi.mock("../../components/GeneratorsModal", () => ({ GeneratorsModal: spy("GeneratorsModal") }));
vi.mock("../../components/RemoteQrDialog", () => ({ RemoteQrDialog: spy("RemoteQrDialog") }));
vi.mock("../../components/WhatsNewDialog/WhatsNewDialog", () => ({ WhatsNewDialog: spy("WhatsNewDialog") }));

import { ApplicationOverlays } from "../../components/ApplicationOverlays/ApplicationOverlays";

const cap = (name: string): Captured => h.captured[name] as Captured;

function build() {
	const [renameBranch, setRenameBranch] = createSignal<{ branchName: string } | null>(null);
	const [createBranch, setCreateBranch] = createSignal<{ startPoint?: string } | null>(null);
	const [worktreeState, setWorktreeState] = createSignal<Record<string, unknown> | null>(null);
	const [runCmd, setRunCmd] = createSignal<string | null>(null);
	const [dialogState, setDialogState] = createSignal<Record<string, unknown> | null>(null);
	const [drop, setDrop] = createSignal<{ mode: "copy" | "move"; paths: string[]; destDir: string } | null>(null);
	const [cleanupCtx, setCleanupCtx] = createSignal<Record<string, unknown> | null>(null);
	const [remoteId, setRemoteId] = createSignal<string | null>(null);
	const [whatsNew, setWhatsNew] = createSignal<string | null>(null);
	const [pm, setPm] = createSignal(false);
	const [gen, setGen] = createSignal(false);
	const [qr, setQr] = createSignal(false);
	const fn = vi.fn;
	const props = {
		panels: {
			settingsVisible: () => false,
			closeSettings: fn(),
			settingsInitialTab: () => undefined,
			settingsInitialSection: () => undefined,
			settingsInitialTarget: () => undefined,
			settingsContext: () => ({}),
			taskQueueVisible: () => false,
			closeTaskQueue: fn(),
			helpVisible: () => false,
			closeHelp: fn(),
		},
		contextMenu: { position: () => ({ x: 1, y: 2 }), visible: () => false, close: fn() },
		getContextMenuItems: () => [],
		git: {
			renameVisible: () => false,
			closeRename: fn(),
			branchToRename: renameBranch,
			onRename: fn(),
			createVisible: () => false,
			closeCreate: fn(),
			branchToCreate: createBranch,
			onCreate: fn(),
			worktreeState,
			closeWorktree: fn(),
			onGenerateWorktreeName: fn(),
			onCreateWorktree: fn(),
			runVisible: () => false,
			closeRun: fn(),
			activeRunCommand: runCmd,
			onRun: fn(),
		},
		prompts: {
			terminalRenameVisible: () => false,
			closeTerminalRename: fn(),
			terminalRenameDefault: () => "default-name",
			openPathVisible: () => false,
			resolveOpenPath: fn(),
			repoPathVisible: () => false,
			resolveRepoPath: fn(),
			remotePickerConnectionId: remoteId,
			resolveRemotePicker: fn(),
		},
		confirmations: {
			dialogState,
			onClose: fn(),
			onConfirm: fn(),
			onDiscard: fn(),
			pendingFolderDrop: drop,
			setPendingFolderDrop: setDrop,
		},
		utilities: {
			processManagerVisible: pm,
			closeProcessManager: fn(),
			generatorsVisible: gen,
			closeGenerators: fn(),
			remoteQrVisible: qr,
			closeRemoteQr: fn(),
			whatsNewVersion: whatsNew,
			setWhatsNewVersion: setWhatsNew,
		},
		cleanup: {
			context: cleanupCtx,
			action: () => "archive" as const,
			setAction: fn(),
			executing: () => false,
			stepStatuses: () => ({}),
			stepErrors: () => ({}),
			stepNotes: () => ({}),
			onExecute: fn(),
			onSkip: fn(),
		},
	};
	return {
		props: props as unknown as ComponentProps<typeof ApplicationOverlays>,
		raw: props,
		set: {
			setRenameBranch,
			setCreateBranch,
			setWorktreeState,
			setRunCmd,
			setDialogState,
			setDrop,
			setCleanupCtx,
			setRemoteId,
			setWhatsNew,
			setPm,
			setGen,
			setQr,
		},
	};
}

describe("ApplicationOverlays branches", () => {
	beforeEach(() => {
		vi.clearAllMocks();
		h.captured = {};
		h.terminals.state.activeId = null;
		registerTauriCommand("set_last_seen_version", () => undefined);
		h.repoGet.mockReturnValue(undefined);
		h.prData.mockReturnValue(null);
		h.connections.mockReturnValue({});
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	it("git dialogs fall back to empty values and then forward worktree/branch state", async () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		await waitFor(() => expect(h.captured.RenameBranchDialog).toBeDefined());
		await waitFor(() => expect(h.captured.CreateWorktreeDialog).toBeDefined());
		await waitFor(() => expect(h.captured.RunCommandDialog).toBeDefined());
		expect(cap("RenameBranchDialog").currentName).toBe("");
		expect(cap("CreateBranchDialog").startPoint).toBeUndefined();
		expect(cap("CreateWorktreeDialog").visible).toBe(false);
		expect(cap("CreateWorktreeDialog").suggestedName).toBe("");
		expect(cap("CreateWorktreeDialog").existingBranches).toEqual([]);
		expect(cap("CreateWorktreeDialog").worktreeBranches).toEqual([]);
		expect(cap("CreateWorktreeDialog").worktreesDir).toBe("");
		expect(cap("RunCommandDialog").savedCommand).toBe("");

		b.set.setRenameBranch({ branchName: "feat/x" });
		b.set.setCreateBranch({ startPoint: "main" });
		b.set.setWorktreeState({
			suggestedName: "wt",
			existingBranches: ["a"],
			worktreeBranches: ["b"],
			worktreesDir: "/wts",
			baseRefs: ["main"],
			defaultBaseRef: "main",
			missingBaseBranch: "dev",
		});
		b.set.setRunCmd("npm start");
		expect(cap("RenameBranchDialog").currentName).toBe("feat/x");
		expect(cap("CreateBranchDialog").startPoint).toBe("main");
		const wt = cap("CreateWorktreeDialog");
		expect(wt.visible).toBe(true);
		expect(wt.suggestedName).toBe("wt");
		expect(wt.existingBranches).toEqual(["a"]);
		expect(wt.worktreeBranches).toEqual(["b"]);
		expect(wt.worktreesDir).toBe("/wts");
		expect(wt.defaultBaseRef).toBe("main");
		expect(wt.missingBaseBranch).toBe("dev");
		expect(cap("RunCommandDialog").savedCommand).toBe("npm start");

		cap("RunCommandDialog").onSaveAndRun("echo hi");
		expect(b.raw.git.closeRun).toHaveBeenCalled();
		expect(b.raw.git.onRun).toHaveBeenCalledWith("echo hi");
	});

	it("confirmation dialog forwards dialogState fields, with fallbacks when it is null", () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		const st = () => cap("ConfirmDialog:state");
		expect(st().visible).toBe(false);
		expect(st().title).toBe("");
		expect(st().message).toBe("");
		expect(st().confirmLabel).toBeUndefined();
		expect(cap("ConfirmDialog:drop").visible).toBe(false);
		expect(cap("ConfirmDialog:drop").title).toBe("Move folder(s)?");
		expect(cap("ConfirmDialog:drop").message).toBe("");
		b.set.setDialogState({ title: "T", message: "M", confirmLabel: "Yes", kind: "warning" });
		expect(st().visible).toBe(true);
		expect(st().title).toBe("T");
		expect(st().message).toBe("M");
		expect(st().confirmLabel).toBe("Yes");
		expect(st().kind).toBe("warning");
	});

	it("folder drop confirm: copy vs move labels, confirm runs confirmFolderDrop, close clears", async () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		b.set.setDrop({ mode: "copy", paths: ["/a"], destDir: "/d" });
		expect(cap("ConfirmDialog:drop").title).toBe("Copy folder(s)?");
		expect(cap("ConfirmDialog:drop").confirmLabel).toBe("Copy");
		expect(cap("ConfirmDialog:drop").visible).toBe(true);
		b.set.setDrop({ mode: "move", paths: ["/a", "/b"], destDir: "/d" });
		expect(cap("ConfirmDialog:drop").confirmLabel).toBe("Move");

		const request = { mode: "move" as const, paths: ["/a", "/b"], destDir: "/d" };
		await cap("ConfirmDialog:drop").onConfirm();
		expect(h.confirmFolderDrop).toHaveBeenCalledWith(request);
		expect(cap("ConfirmDialog:drop").visible).toBe(false);

		// Confirm with nothing pending is a no-op.
		h.confirmFolderDrop.mockClear();
		await cap("ConfirmDialog:drop").onConfirm();
		expect(h.confirmFolderDrop).not.toHaveBeenCalled();

		b.set.setDrop(request);
		cap("ConfirmDialog:drop").onClose();
		expect(cap("ConfirmDialog:drop").visible).toBe(false);
	});

	it("terminal rename only updates when there is an active terminal and the name changed", () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		const rename = () => cap("PromptDialog:Terminal Title");
		rename().onConfirm("new-name");
		expect(h.terminals.update).not.toHaveBeenCalled();
		h.terminals.state.activeId = "t1";
		rename().onConfirm("default-name");
		expect(h.terminals.update).not.toHaveBeenCalled();
		rename().onConfirm("new-name");
		expect(h.terminals.update).toHaveBeenCalledWith("t1", { name: "new-name", nameIsCustom: true });
		cap("PromptDialog:Open Path").onClose();
		expect(b.raw.prompts.resolveOpenPath).toHaveBeenCalledWith(null);
		cap("RemoteRepoPicker:local").onClose();
		expect(b.raw.prompts.resolveRepoPath).toHaveBeenCalledWith(null);
	});

	it("remote picker names the connection from the store or falls back to its id", () => {
		h.connections.mockReturnValue({ c1: { connection: { name: "Build Box" } } });
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		expect(h.captured["RemoteRepoPicker:remote"]).toBeUndefined();
		b.set.setRemoteId("c1");
		expect(cap("RemoteRepoPicker:remote").connectionName).toBe("Build Box");
		b.set.setRemoteId("unknown");
		expect(cap("RemoteRepoPicker:remote").connectionName).toBe("unknown");
		cap("RemoteRepoPicker:remote").onClose();
		expect(b.raw.prompts.resolveRemotePicker).toHaveBeenCalledWith(null);
	});

	it("mounts utility modals only while their flag is set", async () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		expect(h.captured.ProcessManagerModal).toBeUndefined();
		b.set.setPm(true);
		b.set.setGen(true);
		b.set.setQr(true);
		await waitFor(() => expect(h.captured.ProcessManagerModal).toBeDefined());
		await waitFor(() => expect(h.captured.GeneratorsModal).toBeDefined());
		await waitFor(() => expect(h.captured.RemoteQrDialog).toBeDefined());
	});

	it("What's New: hidden with no version or unknown version, shown for a real release, and close records it", async () => {
		const b = build();
		render(() => <ApplicationOverlays {...b.props} />);
		await waitFor(() => expect(h.captured.WhatsNewDialog).toBeDefined());
		const dlg = () => cap("WhatsNewDialog");
		expect(dlg().visible).toBe(false);
		expect(dlg().version).toBe("");
		expect(dlg().highlights).toEqual([]);

		b.set.setWhatsNew("0.0.0-does-not-exist");
		expect(dlg().visible).toBe(false);
		expect(dlg().contributions).toEqual([]);

		b.set.setWhatsNew("1.2.1");
		expect(dlg().visible).toBe(true);
		expect((dlg().highlights as string[]).length).toBeGreaterThan(0);

		// Release with no `contributions` key falls back to [].
		b.set.setWhatsNew("1.2.9-nightly");
		expect(dlg().contributions).toEqual([]);

		registerTauriCommand("set_last_seen_version", () => Promise.reject(new Error("x")));
		dlg().onClose();
		expect(mockInvoke).toHaveBeenCalledWith("set_last_seen_version", { version: "1.2.9-nightly" });
		expect(dlg().visible).toBe(false);

		// Closing with no version set does not invoke.
		mockInvoke.mockClear();
		dlg().onClose();
		expect(mockInvoke).not.toHaveBeenCalled();
	});

	describe("cleanup overlay", () => {
		const ctx = {
			repoPath: "/r",
			workspaceId: "w1",
			branchName: "feat",
			baseBranch: "main",
			hasDirtyFiles: false,
			worktreeDirty: false,
			removalWarnings: [],
			submoduleUnpushedCommits: [],
		};

		it("renders nothing without a context", () => {
			const b = build();
			render(() => <ApplicationOverlays {...b.props} />);
			expect(h.captured.PostMergeCleanupDialog).toBeUndefined();
		});

		it("defaults when the repo is unknown", () => {
			const b = build();
			render(() => <ApplicationOverlays {...b.props} />);
			b.set.setCleanupCtx(ctx);
			const d = cap("PostMergeCleanupDialog");
			expect(d.isOnBaseBranch).toBe(false);
			expect(d.isDefaultBranch).toBe(false);
			expect(d.hasTerminals).toBe(false);
			expect(d.isCrossRepository).toBeUndefined();
			expect(d.worktreeAction).toBe("archive");
		});

		it("derives flags from the repo, branch and PR data", () => {
			h.repoGet.mockReturnValue({
				activeWorkspaceId: "main",
				workspaces: { w1: { isMain: true, terminals: ["t1"] } },
			});
			h.prData.mockReturnValue({ is_cross_repository: true });
			const b = build();
			render(() => <ApplicationOverlays {...b.props} />);
			b.set.setCleanupCtx(ctx);
			const d = cap("PostMergeCleanupDialog");
			expect(d.isOnBaseBranch).toBe(true);
			expect(d.isDefaultBranch).toBe(true);
			expect(d.hasTerminals).toBe(true);
			expect(d.isCrossRepository).toBe(true);
		});

		it("treats a missing workspace entry and empty terminals as no terminals", () => {
			h.repoGet.mockReturnValue({ activeWorkspaceId: "other", workspaces: { w1: { isMain: false, terminals: [] } } });
			const b = build();
			render(() => <ApplicationOverlays {...b.props} />);
			b.set.setCleanupCtx(ctx);
			const d = cap("PostMergeCleanupDialog");
			expect(d.isOnBaseBranch).toBe(false);
			expect(d.hasTerminals).toBe(false);
		});
	});
});
