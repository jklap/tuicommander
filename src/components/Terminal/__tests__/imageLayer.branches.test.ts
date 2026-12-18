import { afterEach, describe, expect, it, vi } from "vitest";
import type { CellMetrics, DecodedFrame } from "../canvasTerminalUtils";
import { ImageLayer } from "../imageLayer";

const frame = { screenRows: 24, screenCols: 80, historyBase: 0, historySize: 0, displayOffset: 0 } as DecodedFrame;
const metrics = { cellWidth: 9, cellHeight: 18 } as CellMetrics;
const ctx = () => ({ drawImage: vi.fn() }) as unknown as CanvasRenderingContext2D;

function layerWith(bytes: ArrayBuffer, meta: unknown) {
	const invoke = vi.fn(async (cmd: string) => {
		if (cmd === "terminal_image_bytes") return bytes;
		if (cmd === "terminal_image_meta") return meta;
		return [];
	});
	const onSettled = vi.fn();
	const layer = new ImageLayer("s", invoke, onSettled);
	layer.upsert({ placementId: 1, imageId: 1, absRow: 0, col: 0, rows: 1, cols: 1, zIndex: 0 });
	return { layer, onSettled, invoke };
}

afterEach(() => vi.unstubAllGlobals());

describe("ImageLayer branches", () => {
	it("decodes a raw RGBA payload by copying the pixels straight through", async () => {
		let captured: ImageData | undefined;
		vi.stubGlobal(
			"createImageBitmap",
			vi.fn(async (arg: ImageData) => {
				captured = arg;
				return {} as ImageBitmap;
			}),
		);
		const { layer, onSettled } = layerWith(new Uint8Array([1, 2, 3, 4]).buffer, ["raw-rgba", 1, 1]);
		layer.paintAboveText(ctx(), frame, metrics);
		await vi.waitFor(() => expect(onSettled).toHaveBeenCalledTimes(1));
		expect(Array.from(captured?.data ?? [])).toEqual([1, 2, 3, 4]);
	});

	it("treats a raw payload with zero dimensions as undecodable", async () => {
		const create = vi.fn(async () => ({}) as ImageBitmap);
		vi.stubGlobal("createImageBitmap", create);
		const { layer, onSettled } = layerWith(new Uint8Array([1, 2, 3, 4]).buffer, ["raw-rgba", 0, 1]);
		const c = ctx();
		layer.paintAboveText(c, frame, metrics);
		await vi.waitFor(() => expect(onSettled).toHaveBeenCalledTimes(1));
		layer.paintAboveText(c, frame, metrics);
		expect(create).not.toHaveBeenCalled();
		expect(c.drawImage).not.toHaveBeenCalled();
	});

	it("verifyOverlapping returns false with no placements or no dirty rows", async () => {
		const empty = new ImageLayer("s", vi.fn(), vi.fn());
		expect(await empty.verifyOverlapping(new Set([1]), frame)).toBe(false);
		const { layer } = layerWith(new ArrayBuffer(0), null);
		expect(await layer.verifyOverlapping(new Set(), frame)).toBe(false);
	});

	it("falls back to browser decoding when image metadata cannot be fetched", async () => {
		const create = vi.fn(async () => ({}) as ImageBitmap);
		vi.stubGlobal("createImageBitmap", create);
		const invoke = vi.fn(async (cmd: string) => {
			if (cmd === "terminal_image_meta") throw new Error("no meta");
			if (cmd === "terminal_image_bytes") return new Uint8Array([0x89, 0x50]).buffer;
			return [];
		});
		const onSettled = vi.fn();
		const layer = new ImageLayer("s", invoke, onSettled);
		layer.upsert({ placementId: 1, imageId: 1, absRow: 0, col: 0, rows: 1, cols: 1, zIndex: 0 });
		const c = ctx();
		layer.paintAboveText(c, frame, metrics);
		await vi.waitFor(() => expect(onSettled).toHaveBeenCalledTimes(1));
		layer.paintAboveText(c, frame, metrics);
		expect(c.drawImage).toHaveBeenCalled();
	});
});
