import { render } from "svelte/server";
import { expect, it, vi } from "vitest";
import PageOverview from "./PageOverview.svelte";

const mocks = vi.hoisted(() => ({ mount: vi.fn(), thumbnail: vi.fn() }));
vi.mock("svelte", async original => ({
  ...await original<typeof import("svelte")>(),
  onMount: mocks.mount,
  onDestroy: vi.fn(),
}));
vi.mock("../library/cover", () => ({ pageThumbnail: mocks.thumbnail }));

it("reuses thumbnails only when the baseline grid setting matches", async () => {
  let intersect!: (entries: { isIntersecting: boolean; target: { dataset: { overviewPage: string } } }[]) => void;
  vi.stubGlobal("IntersectionObserver", class {
    constructor(callback: typeof intersect) { intersect = callback; }
  });
  mocks.thumbnail.mockResolvedValue(new Blob(["thumbnail"]));
  const createUrl = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:thumbnail");
  try {
    const open = async (pageTextBaselineGrid: boolean) => {
      void render(PageOverview, { props: {
        id: "overview", root: "notes", pages: [{ id: "p1", widthPt: 595, heightPt: 842, calculation: false }],
        activePageId: "p1", thumbnails: true, pageSaves: {}, pageTextBaselineGrid,
        onOpenPage: vi.fn(), onGoToNumber: vi.fn(), onReorder: vi.fn(), onDelete: vi.fn(), onClose: vi.fn(),
      } }).body;
      mocks.mount.mock.lastCall![0]();
      intersect([{ isIntersecting: true, target: { dataset: { overviewPage: "p1" } } }]);
      await Promise.resolve();
    };

    await open(true);
    await open(true);
    expect(mocks.thumbnail).toHaveBeenCalledExactlyOnceWith("notes", "p1", true);
    await open(false);
    expect(mocks.thumbnail.mock.calls).toEqual([["notes", "p1", true], ["notes", "p1", false]]);
  } finally {
    createUrl.mockRestore();
    vi.unstubAllGlobals();
  }
});
