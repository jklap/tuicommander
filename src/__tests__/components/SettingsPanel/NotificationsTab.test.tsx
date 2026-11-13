import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockInvoke } from "../../mocks/tauri";

const {
	mockSetEnabled,
	mockSetVolume,
	mockSetAudioDevice,
	mockSetSilenceRemoteCompletions,
	mockSetToastsInBell,
	mockSetSoundEnabled,
	mockSetSoundPreset,
	mockSetSoundFile,
	mockTestSound,
	mockReset,
} = vi.hoisted(() => ({
	mockSetEnabled: vi.fn(),
	mockSetVolume: vi.fn(),
	mockSetAudioDevice: vi.fn(),
	mockSetSilenceRemoteCompletions: vi.fn(),
	mockSetToastsInBell: vi.fn(),
	mockSetSoundEnabled: vi.fn(),
	mockSetSoundPreset: vi.fn(),
	mockSetSoundFile: vi.fn(),
	mockTestSound: vi.fn(),
	mockReset: vi.fn(),
}));

vi.mock("../../../stores/notifications", () => ({
	notificationsStore: {
		state: {
			isAvailable: true,
			config: {
				enabled: true,
				volume: 0.5,
				audio_device: null,
				silence_remote_completions: false,
				toasts_in_bell: true,
				sounds: {
					question: true,
					error: true,
					completion: true,
					warning: false,
					info: true,
					attention: true,
				},
				sound_files: {},
				sound_presets: {},
			},
		},
		setEnabled: mockSetEnabled,
		setVolume: mockSetVolume,
		setAudioDevice: mockSetAudioDevice,
		setSilenceRemoteCompletions: mockSetSilenceRemoteCompletions,
		setToastsInBell: mockSetToastsInBell,
		setSoundEnabled: mockSetSoundEnabled,
		setSoundPreset: mockSetSoundPreset,
		setSoundFile: mockSetSoundFile,
		testSound: mockTestSound,
		reset: mockReset,
	},
}));

import { NotificationsTab } from "../../../components/SettingsPanel/tabs/NotificationsTab";
import { settingControl } from "../../helpers/settingControl";

describe("NotificationsTab", () => {
	beforeEach(() => {
		vi.clearAllMocks();
	});

	it("renders the Notification Settings heading and per-event sound rows", () => {
		const { container, getByText } = render(() => <NotificationsTab />);
		expect(getByText("Notification Settings")).toBeTruthy();
		const soundLabels = ["Question", "Error", "Completion", "Warning", "Info", "Attention (agent needs you)"];
		for (const label of soundLabels) {
			expect(getByText(label)).toBeTruthy();
		}
		// One enable switch per event, bound to that event's catalogue id.
		for (const key of ["question", "error", "completion", "warning", "info", "attention"]) {
			expect(settingControl(container, `notifications.sounds.${key}`).type).toBe("checkbox");
		}
	});

	it("calls setEnabled when the master toggle changes", () => {
		const { container } = render(() => <NotificationsTab />);
		const master = container.querySelector('input[type="checkbox"]') as HTMLInputElement;
		fireEvent.change(master, { target: { checked: false } });
		expect(mockSetEnabled).toHaveBeenCalledWith(false);
	});

	it("calls setSoundEnabled with the right sound key when a per-event toggle changes", () => {
		const { container } = render(() => <NotificationsTab />);
		const checkboxes = Array.from(container.querySelectorAll('input[type="checkbox"]'));
		// checkboxes[0] is the master toggle; the six sound rows follow in declared order.
		fireEvent.change(checkboxes[4], { target: { checked: false } }); // "warning"
		expect(mockSetSoundEnabled).toHaveBeenCalledWith("warning", false);
	});

	it("calls testSound when a sound row's preview button is clicked", () => {
		const { getByLabelText } = render(() => <NotificationsTab />);
		fireEvent.click(getByLabelText("Preview Question"));
		expect(mockTestSound).toHaveBeenCalledWith("question");
	});

	it("calls setSilenceRemoteCompletions when the orchestration toggle changes", () => {
		const { container } = render(() => <NotificationsTab />);
		const checkbox = settingControl(container, "notifications.silence_remote_completions");
		fireEvent.change(checkbox, { target: { checked: true } });
		expect(mockSetSilenceRemoteCompletions).toHaveBeenCalledWith(true);
	});

	it("calls setToastsInBell when the bell toggle changes, and renders it outside the audio-availability gate", () => {
		const { container } = render(() => <NotificationsTab />);
		const checkbox = settingControl(container, "notifications.toasts_in_bell");
		fireEvent.change(checkbox, { target: { checked: false } });
		expect(mockSetToastsInBell).toHaveBeenCalledWith(false);
	});

	it("calls reset when Reset Defaults is clicked", () => {
		const { getByText } = render(() => <NotificationsTab />);
		fireEvent.click(getByText("Reset Defaults"));
		expect(mockReset).toHaveBeenCalledOnce();
	});

	it("calls setVolume with a 0-1 fraction as the slider is dragged", () => {
		const { container } = render(() => <NotificationsTab />);
		const slider = container.querySelector('input[type="range"]') as HTMLInputElement;
		fireEvent.input(slider, { target: { value: "80" } });
		expect(mockSetVolume).toHaveBeenCalledWith(0.8);
	});

	it("plays an 'info' preview once the volume slider is released", () => {
		const { container } = render(() => <NotificationsTab />);
		const slider = container.querySelector('input[type="range"]') as HTMLInputElement;
		fireEvent.change(slider, { target: { value: "80" } });
		expect(mockTestSound).toHaveBeenCalledWith("info");
		// Releasing the slider must not also fire setVolume a second time —
		// that already happened live via onInput.
		expect(mockSetVolume).not.toHaveBeenCalled();
	});

	describe("audio output device picker", () => {
		beforeEach(() => {
			mockInvoke.mockReset();
		});

		it("lazily loads devices only when 'Choose output device…' is clicked, not on mount", () => {
			render(() => <NotificationsTab />);
			expect(mockInvoke).not.toHaveBeenCalled();
		});

		/** Per-sound preset pickers are also plain `<select>`s now, so a bare
		 *  `container.querySelector("select")` is ambiguous — scope to the
		 *  device control specifically via its setting id. */
		function findDeviceSelect(getByText: (text: string) => HTMLElement): HTMLSelectElement {
			const label = getByText("Audio Output Device");
			const el = label.ownerDocument.querySelector('select[data-setting-id="notifications.audio_device"]');
			if (!el) throw new Error("device select not yet rendered");
			return el as HTMLSelectElement;
		}

		it("lists devices returned by list_audio_output_devices, marking the default", async () => {
			mockInvoke.mockResolvedValueOnce([
				{ name: "Built-in Speakers", is_default: true },
				{ name: "USB Headset", is_default: false },
			]);
			const { getByText } = render(() => <NotificationsTab />);
			fireEvent.click(getByText("Choose output device…"));

			expect(mockInvoke).toHaveBeenCalledWith("list_audio_output_devices");
			const select = await waitFor(() => findDeviceSelect(getByText));
			const options = Array.from(select.querySelectorAll("option")).map((o) => o.textContent);
			expect(options).toEqual(["System Default", "Built-in Speakers (current default)", "USB Headset"]);
		});

		it("calls setAudioDevice with the selected device name", async () => {
			mockInvoke.mockResolvedValueOnce([{ name: "USB Headset", is_default: false }]);
			const { getByText } = render(() => <NotificationsTab />);
			fireEvent.click(getByText("Choose output device…"));

			const select = await waitFor(() => findDeviceSelect(getByText));
			fireEvent.change(select, { target: { value: "USB Headset" } });
			expect(mockSetAudioDevice).toHaveBeenCalledWith("USB Headset");
		});

		it("calls setAudioDevice with null when 'System Default' is re-selected", async () => {
			mockInvoke.mockResolvedValueOnce([{ name: "USB Headset", is_default: false }]);
			const { getByText } = render(() => <NotificationsTab />);
			fireEvent.click(getByText("Choose output device…"));

			const select = await waitFor(() => findDeviceSelect(getByText));
			fireEvent.change(select, { target: { value: "" } });
			expect(mockSetAudioDevice).toHaveBeenCalledWith(null);
		});

		// Main's contract (a failed scan can be the microphone prompt still waiting): a failure keeps
		// the previous list, never "no devices", and one more try picks up a late answer.
		it("retries once when enumeration fails and never replaces the picker with an empty list", async () => {
			mockInvoke.mockRejectedValueOnce(new Error("mic permission denied"));
			mockInvoke.mockRejectedValueOnce(new Error("mic permission denied"));
			const { getByText } = render(() => <NotificationsTab />);
			fireEvent.click(getByText("Choose output device…"));

			await waitFor(() => expect(mockInvoke).toHaveBeenCalledTimes(2));
			expect(document.querySelector('select[data-setting-id="notifications.audio_device"]')).toBeNull();
		});
	});

	describe("per-sound preset picker", () => {
		function presetSelectFor(container: HTMLElement, label: string): HTMLSelectElement {
			const row = Array.from(container.querySelectorAll<HTMLElement>("div")).find(
				(div) => div.textContent?.includes(label) && div.querySelector("select"),
			);
			const el = row?.querySelector("select");
			if (!el) throw new Error(`preset select for "${label}" not found`);
			return el as HTMLSelectElement;
		}

		it("offers the own tone, every OTHER sound's tone and a file, but not its own tone twice", () => {
			const { container } = render(() => <NotificationsTab />);
			const options = Array.from(presetSelectFor(container, "Question").querySelectorAll("option"));
			expect(options.map((o) => o.textContent)).toEqual([
				"Built-in tone",
				"Low Tone",
				"Arpeggio",
				"Double-Tap",
				"Pluck",
				"Callback",
				"Choose file…",
			]);
		});

		it("borrows another sound's tone, and returns to the own tone", () => {
			const { container } = render(() => <NotificationsTab />);
			const select = presetSelectFor(container, "Question");
			fireEvent.change(select, { target: { value: "attention" } });
			expect(mockSetSoundPreset).toHaveBeenCalledWith("question", "attention");
			fireEvent.change(select, { target: { value: "" } });
			expect(mockSetSoundPreset).toHaveBeenLastCalledWith("question", null);
		});

		it("stores the picked file", async () => {
			const { openDialog: open } = await import("../../../utils/nativeDialog");
			vi.mocked(open).mockResolvedValueOnce("/Users/me/sounds/ding.mp3");
			const { container } = render(() => <NotificationsTab />);
			fireEvent.change(presetSelectFor(container, "Question"), { target: { value: "choose" } });
			await waitFor(() => expect(mockSetSoundFile).toHaveBeenCalledWith("question", "/Users/me/sounds/ding.mp3"));
		});

		it("keeps the current choice when the picker is cancelled or fails", async () => {
			const { openDialog: open } = await import("../../../utils/nativeDialog");
			vi.mocked(open).mockResolvedValueOnce(null).mockRejectedValueOnce(new Error("dialog plugin unavailable"));
			const { container } = render(() => <NotificationsTab />);
			const select = presetSelectFor(container, "Question");
			for (const calls of [1, 2]) {
				fireEvent.change(select, { target: { value: "choose" } });
				await waitFor(() => expect(vi.mocked(open)).toHaveBeenCalledTimes(calls));
				expect(select.value).toBe("");
			}
			expect(mockSetSoundFile).not.toHaveBeenCalled();
			expect(mockSetSoundPreset).not.toHaveBeenCalled();
		});
	});
});

describe("NotificationsTab (platform without audio)", () => {
	let NotificationsTabUnavailable: typeof import("../../../components/SettingsPanel/tabs/NotificationsTab").NotificationsTab;

	beforeEach(async () => {
		vi.resetModules();
		vi.doMock("../../../stores/notifications", () => ({
			notificationsStore: {
				state: { isAvailable: false, config: { sounds: {}, toasts_in_bell: true } },
				setEnabled: vi.fn(),
				setVolume: vi.fn(),
				setAudioDevice: vi.fn(),
				setSilenceRemoteCompletions: vi.fn(),
				setToastsInBell: vi.fn(),
				setSoundEnabled: vi.fn(),
				testSound: vi.fn(),
				reset: vi.fn(),
			},
		}));
		const mod = await import("../../../components/SettingsPanel/tabs/NotificationsTab");
		NotificationsTabUnavailable = mod.NotificationsTab;
	});

	it("shows the not-available warning and hides the audio controls, but keeps the bell toggle reachable", () => {
		const { getByText, queryByText } = render(() => <NotificationsTabUnavailable />);
		expect(getByText("Audio notifications are not available on this platform")).toBeTruthy();
		expect(queryByText("Enable audio notifications")).toBeNull();
		expect(queryByText("Reset Defaults")).toBeNull();
		// The bell setting lives outside the audio Show gate deliberately (it's visual, not audio).
		expect(getByText("Keep toasts in the bell")).toBeTruthy();
	});
});

describe("NotificationsTab (a sound already has a custom file configured)", () => {
	const mockSetPresetWithFile = vi.fn();
	let NotificationsTabCustom: typeof import("../../../components/SettingsPanel/tabs/NotificationsTab").NotificationsTab;

	beforeEach(async () => {
		vi.resetModules();
		mockSetPresetWithFile.mockClear();
		vi.doMock("../../../stores/notifications", () => ({
			notificationsStore: {
				state: {
					isAvailable: true,
					config: {
						enabled: true,
						volume: 0.5,
						audio_device: null,
						silence_remote_completions: false,
						toasts_in_bell: true,
						sounds: { question: true, error: true, completion: true, warning: true, info: true, attention: true },
						sound_files: { question: "/Users/me/sounds/ding.wav" },
						sound_presets: {},
					},
				},
				setEnabled: vi.fn(),
				setVolume: vi.fn(),
				setAudioDevice: vi.fn(),
				setSilenceRemoteCompletions: vi.fn(),
				setToastsInBell: vi.fn(),
				setSoundEnabled: vi.fn(),
				setSoundPreset: mockSetPresetWithFile,
				testSound: vi.fn(),
				reset: vi.fn(),
			},
		}));
		const mod = await import("../../../components/SettingsPanel/tabs/NotificationsTab");
		NotificationsTabCustom = mod.NotificationsTab;
	});

	it("shows the file name and lets the user return to the built-in tone", () => {
		const { getByText } = render(() => <NotificationsTabCustom />);
		const select = getByText("ding.wav").closest("select") as HTMLSelectElement;
		expect(select.value).toBe("file");
		fireEvent.change(select, { target: { value: "" } });
		expect(mockSetPresetWithFile).toHaveBeenCalledWith("question", null);
	});
});

describe("NotificationsTab (browser mode with a sound file chosen on desktop)", () => {
	// Desktop and a browser-mode dev instance share config.json (see AGENTS.md's
	// isolation caveat), so a sound already set to "custom" on desktop is a real
	// state a browser client can observe, even though it can't set or use one.
	const originalTauriShim = (globalThis as Record<string, unknown>).__TAURI_SHIM__;
	let NotificationsTabBrowser: typeof import("../../../components/SettingsPanel/tabs/NotificationsTab").NotificationsTab;

	beforeEach(async () => {
		(globalThis as Record<string, unknown>).__TAURI_SHIM__ = true; // forces isTauri() === false
		vi.resetModules();
		vi.doMock("../../../stores/notifications", () => ({
			notificationsStore: {
				state: {
					isAvailable: true,
					config: {
						enabled: true,
						volume: 0.5,
						audio_device: null,
						silence_remote_completions: false,
						toasts_in_bell: true,
						sounds: { question: true, error: true, completion: true, warning: true, info: true, attention: true },
						sound_files: { question: "/Users/me/sounds/ding.wav" },
						sound_presets: {},
					},
				},
				setEnabled: vi.fn(),
				setVolume: vi.fn(),
				setAudioDevice: vi.fn(),
				setSilenceRemoteCompletions: vi.fn(),
				setToastsInBell: vi.fn(),
				setSoundEnabled: vi.fn(),
				setSoundPreset: vi.fn(),
				testSound: vi.fn(),
				reset: vi.fn(),
			},
		}));
		const mod = await import("../../../components/SettingsPanel/tabs/NotificationsTab");
		NotificationsTabBrowser = mod.NotificationsTab;
	});

	afterEach(() => {
		if (originalTauriShim === undefined) {
			delete (globalThis as Record<string, unknown>).__TAURI_SHIM__;
		} else {
			(globalThis as Record<string, unknown>).__TAURI_SHIM__ = originalTauriShim;
		}
	});

	it("offers tones only and shows the tone that the browser plays", () => {
		const { getByLabelText, queryByText } = render(() => <NotificationsTabBrowser />);
		expect((getByLabelText("Sound for Question") as HTMLSelectElement).value).toBe("");
		expect(queryByText("ding.wav")).toBeNull();
		expect(queryByText("Choose file…")).toBeNull();
	});
});
