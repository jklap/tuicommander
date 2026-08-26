import { describe, expect, it } from "vitest";

import { decodeBinaryFrame, resolveCursorShape } from "../canvasTerminalUtils";

/**
 * Regression coverage for the "cursor caught before the last character" bug:
 * DECCKM (application cursor keys, `appCursorKeys`) rides in `cursor_flags` bit1,
 * DECSCUSR's steady flag (`cursorSteady`) in `cursor_flags` bit2, and the
 * cursor-shape "app has not requested a shape" sentinel in `frame_flags` bits 1-2
 * value 3.
 */
function header(opts: { cursorFlags?: number; keyboardFlags?: number; frameFlags?: number }): ArrayBuffer {
	const buf = new ArrayBuffer(26);
	const view = new DataView(buf);
	let offset = 0;
	view.setUint16(offset, 0, true); // row_count
	offset += 2;
	view.setUint16(offset, 0, true); // cursor_row
	offset += 2;
	view.setUint16(offset, 0, true); // cursor_col
	offset += 2;
	view.setUint8(offset, opts.cursorFlags ?? 0x01); // cursor_flags (bit0 = visible)
	offset += 1;
	view.setUint32(offset, 0, true); // display_offset
	offset += 4;
	view.setUint32(offset, 0, true); // history_size
	offset += 4;
	view.setUint8(offset, 0); // has_selection
	offset += 1;
	view.setUint8(offset, opts.keyboardFlags ?? 0);
	offset += 1;
	view.setUint8(offset, opts.frameFlags ?? 0);
	offset += 1;
	view.setUint16(offset, 24, true); // num_lines
	offset += 2;
	view.setUint16(offset, 80, true); // num_cols
	offset += 2;
	view.setUint32(offset, 0, true); // history_base
	return buf;
}

describe("decodeBinaryFrame — DECCKM (application cursor keys)", () => {
	it("reports appCursorKeys=false by default", () => {
		expect(decodeBinaryFrame(header({}))?.appCursorKeys).toBe(false);
	});

	it("reports appCursorKeys=true when cursor_flags bit1 is set", () => {
		expect(decodeBinaryFrame(header({ cursorFlags: 0x03 }))?.appCursorKeys).toBe(true);
	});

	it("keeps the keyboard byte (kitty bits, alt-screen, modifyOtherKeys) independent of appCursorKeys", () => {
		const frame = decodeBinaryFrame(header({ keyboardFlags: 0xff }));
		expect(frame?.keyboardFlags).toBe(0x1f);
		expect(frame?.altScreen).toBe(true);
		expect(frame?.appCursorKeys).toBe(false);
		expect(frame?.cursorSteady).toBe(false);
	});
});

describe("decodeBinaryFrame — cursor steady (DECSCUSR blinking bit)", () => {
	it("reports cursorSteady=false by default (today's always-blink behavior)", () => {
		expect(decodeBinaryFrame(header({}))?.cursorSteady).toBe(false);
	});

	it("reports cursorSteady=true when cursor_flags bit2 is set", () => {
		expect(decodeBinaryFrame(header({ cursorFlags: 0x05 }))?.cursorSteady).toBe(true);
	});

	it("keeps visible/app-cursor/steady bits independent of each other", () => {
		const frame = decodeBinaryFrame(header({ cursorFlags: 0x07 }));
		expect(frame?.cursorVisible).toBe(true);
		expect(frame?.appCursorKeys).toBe(true);
		expect(frame?.cursorSteady).toBe(true);
		const hidden = decodeBinaryFrame(header({ cursorFlags: 0x04 }));
		expect(hidden?.cursorVisible).toBe(false);
		expect(hidden?.appCursorKeys).toBe(false);
		expect(hidden?.cursorSteady).toBe(true);
	});
});

describe("decodeBinaryFrame — cursor shape", () => {
	it("decodes shape bits 0-2 as block/underline/beam", () => {
		expect(decodeBinaryFrame(header({ frameFlags: 0x00 }))?.cursorShape).toBe("block");
		expect(decodeBinaryFrame(header({ frameFlags: 0x02 }))?.cursorShape).toBe("underline");
		expect(decodeBinaryFrame(header({ frameFlags: 0x04 }))?.cursorShape).toBe("beam");
	});

	it('decodes shape bits value 3 as "default" (no DECSCUSR seen)', () => {
		expect(decodeBinaryFrame(header({ frameFlags: 0x06 }))?.cursorShape).toBe("default");
	});
});

describe("resolveCursorShape", () => {
	it("falls back to the user's setting when the app never sent DECSCUSR", () => {
		expect(resolveCursorShape("default", "beam")).toBe("beam");
		expect(resolveCursorShape("default", "block")).toBe("block");
		expect(resolveCursorShape("default", "underline")).toBe("underline");
	});

	it("honors an explicit app-requested shape over the setting — including block", () => {
		// This is the bug: an app requesting a block cursor (e.g. zsh vi-mode's
		// vicmd DECSCUSR) must win even when the user's setting is "bar" (beam).
		expect(resolveCursorShape("block", "beam")).toBe("block");
		expect(resolveCursorShape("beam", "block")).toBe("beam");
		expect(resolveCursorShape("underline", "beam")).toBe("underline");
	});
});
