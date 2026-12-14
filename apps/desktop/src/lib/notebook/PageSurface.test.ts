import { render } from "svelte/server";
import type { ComponentProps } from "svelte";
import { beforeEach, expect, it, vi } from "vitest";
import type InkSurface from "./InkSurface.svelte";
import PageSurface from "./PageSurface.svelte";

const receiveInkProps = vi.hoisted(() => vi.fn<(props: ComponentProps<typeof InkSurface>) => void>());
vi.mock("pdfjs-dist", () => ({ GlobalWorkerOptions: {} }));
vi.mock("./InkSurface.svelte", () => ({
  default: (_renderer: unknown, props: ComponentProps<typeof InkSurface>) => receiveInkProps(props),
}));

const page = { pageWidthPt: 100, pageHeightPt: 100, tool: "pen" as const, onCompile: vi.fn() };

beforeEach(() => receiveInkProps.mockClear());

// A neighbour page has no shape handlers. InkSurface keeps a held stroke as ink and refuses the
// Shape tool only when it can see that, so PageSurface must not wrap an absent handler.
it("passes no shape handlers to the ink layer of a page that cannot hold shapes", () => {
  expect(render(PageSurface, { props: { ...page, onStrokeFinalized: vi.fn() } }).body).toContain("ink-layer");
  const props = receiveInkProps.mock.calls[0][0];
  expect(props.onInkShapeRecognized).toBeUndefined();
  expect(props.onShapeFinalized).toBeUndefined();
});

it("passes the active page's shape handlers through unchanged", () => {
  const promote = vi.fn();
  const addShape = vi.fn();
  expect(render(PageSurface, { props: { ...page, onInkShapeRecognized: promote, onShapeFinalized: addShape } }).body)
    .toContain("ink-layer");
  const props = receiveInkProps.mock.calls[0][0];
  expect(props.onInkShapeRecognized).toBe(promote);
  expect(props.onShapeFinalized).toBe(addShape);
});
