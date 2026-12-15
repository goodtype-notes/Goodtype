import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSession, type SessionEnvironment } from "./notebookSession.svelte";
import { blankNotebookSnapshot } from "./newNotebook";
import { DEFAULT_SETTINGS } from "../settings";
import { notice } from "../i18n";
import type { NotebookSnapshot } from "../ipc/types";
import type { Proposal } from "../ipc/helper";
import { pageDelta } from "../ipc/pageDelta";
import * as outline from "../ink/outline";
import { preparedStrata } from "../ink/prepare";
import type { Stroke } from "../model";
import type { ShapeView } from "./pageView";
import { TakenShapes } from "./InkSurface.svelte";

const ipc = vi.hoisted(() => ({
  open: vi.fn(), page: vi.fn(), focus: vi.fn(), commit: vi.fn(), history: vi.fn(), structure: vi.fn(),
  move: vi.fn(), add: vi.fn(), close: vi.fn(), reorder: vi.fn(), presets: vi.fn(),
  prepareReaction: vi.fn(), applyReaction: vi.fn(),
  insertProposal: vi.fn(), restore: vi.fn(), discard: vi.fn(), cover: vi.fn(),
}));
vi.mock("../ipc/helper", async original => ({ ...await original<typeof import("../ipc/helper")>(),
  helperInsertProposal: ipc.insertProposal,
}));
vi.mock("../ipc/notebook", async original => ({ ...await original<typeof import("../ipc/notebook")>(),
  openNotebook: ipc.open, openPage: ipc.page, focusPage: ipc.focus, commitNotebook: ipc.commit,
  runHistory: ipc.history, runStructureHistory: ipc.structure, createPage: ipc.add, reorderPages: ipc.reorder,
}));
vi.mock("../ipc/addons", async original => ({ ...await original<typeof import("../ipc/addons")>(),
  prepareAddonReactions: ipc.prepareReaction, applyAddonReaction: ipc.applyReaction,
}));
vi.mock("../ipc/library", () => ({ moveLibraryEntries: ipc.move }));
vi.mock("../ipc/workspace", () => ({
  listRecentNotebooks: async () => [], recordNotebookOpened: async () => {},
  recordNotebookPage: async () => {}, recordNotebookSession: async () => {},
  closeNotebookSession: ipc.close,
}));
vi.mock("../ipc/presets", () => ({ listTypstPresets: ipc.presets }));
vi.mock("../ipc/recovery", () => ({ listRecoveryCandidates: async () => [],
  restoreRecoveryCandidate: ipc.restore, discardRecoveryCandidate: ipc.discard }));
vi.mock("../library/cover", () => ({ notebookCover: ipc.cover }));
vi.mock("../pdf/document", () => ({ releasePdfDocuments: async () => {} }));

const sessions: ReturnType<typeof createSession>[] = [];
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("document", { querySelector: () => null });
  vi.stubGlobal("requestAnimationFrame", vi.fn(() => 1));
  vi.stubGlobal("cancelAnimationFrame", vi.fn());
  ipc.move.mockResolvedValue({ rootMoves: [{ from: "old", to: "new" }], warning: null });
  ipc.open.mockResolvedValue(snapshot());
  ipc.page.mockImplementation(async (_root, id) => snapshot(id));
  ipc.focus.mockImplementation(async (_root, id) => result(snapshot(id)));
  ipc.history.mockImplementation(async (_root, _command, id) => result(snapshot(id)));
  ipc.structure.mockResolvedValue(result(snapshot()));
  ipc.add.mockResolvedValue(result(snapshot()));
  ipc.close.mockResolvedValue(undefined);
  ipc.presets.mockResolvedValue([]);
  ipc.cover.mockResolvedValue(null);
  ipc.commit.mockImplementation(async (_root, value) => result(value));
});
afterEach(() => {
  for (const session of sessions.splice(0)) session.dispose();
  vi.useRealTimers(); vi.restoreAllMocks(); vi.resetAllMocks(); vi.unstubAllGlobals();
});

function snapshot(pageId = "page-001"): NotebookSnapshot {
  const value = blankNotebookSnapshot({ name: "Notes", geometry: { widthPt: 595, heightPt: 842 },
    background: { kind: "plain", color: "#ffffff" }, preset: { kind: "none" } });
  value.manifest.pages = ["page-001", "page-002", "page-003"].map(id => ({
    id, path: `pages/${id}.json`, geometry: value.page.geometry,
  }));
  value.page.id = pageId;
  value.inkLayers.forEach(layer => { layer.pageId = pageId; });
  return value;
}
function connectedPage(): NotebookSnapshot {
  const value = snapshot();
  const now = value.manifest.createdAt;
  const shape = (id: string, x: number, readingOrder: number) => ({
    id, x, y: 30, zIndex: readingOrder, readingOrder, scale: 1, rotation: 0, groupId: null,
    createdAt: now, modifiedAt: now, type: "shape" as const,
    geometry: { kind: "line" as const, start: { x: 0, y: 0 }, end: { x: 20, y: 0 } },
    style: { strokeColor: "#123456", strokeWidthPt: 1, fillColor: null, opacity: 1 },
  });
  value.page.objects = [shape("part", 20, 0), {
    ...shape("connector", 40, 1),
    addonData: { connectors: { refs: ["part"], data: { route: "straight" } } },
  }];
  value.page.readingOrder = ["part", "connector"];
  value.page.schemaVersion = value.manifest.schemaVersion = 5;
  return value;
}

function result(value: NotebookSnapshot) { return { snapshot: value, canUndo: false, canRedo: false }; }
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
function workspace() {
  const env = {
    addPageOpen: false, collectMetrics: false, followPageText: vi.fn(), message: String, moreOpen: false,
    navigation: { stopTouchInertia: vi.fn(), lockPageFocus: vi.fn(), pagePointers: new Map(), announceTouchHistory: vi.fn() },
    pageViewport: undefined, paletteDragging: false, previews: { reset: vi.fn() }, resetWorkspaceEditors: vi.fn(),
    saveTemplate: vi.fn(async () => true),
    selection: { endMixedTransform: vi.fn(), exitGroup: vi.fn(), groupEdits: new Map(), groupedStrokeIds: [], updateInkSelection: vi.fn() },
    settings: { ...DEFAULT_SETTINGS, undoScope: "notebook" }, shapeView: vi.fn(), sideEditor: undefined,
    sideEditorOpen: false, tauriAvailable: true, tool: "pen", windowCloseInProgress: false,
  } as unknown as SessionEnvironment;
  const session = createSession(env);
  sessions.push(session);
  session.root = "old";
  session.applySnapshot(snapshot());
  session.busy = false; session.pageOpen = true; session.notebookChosen = true;
  session.openTabs = [{ root: "old", title: "Notes" }];
  return { session, env };
}

describe("split views", () => {
  it("keeps revisions and pending edits separate for identical page IDs across roots", async () => {
    const a = workspace().session, b = workspace().session;
    b.root = "other";
    const started = deferred<void>();
    const gate = deferred<void>();
    ipc.commit.mockImplementation(async (root, value: NotebookSnapshot) => {
      if (root === a.root && value.page.revision === 1) { started.resolve(); await gate.promise; }
      return result({ ...value, page: { ...value.page, revision: value.page.revision + 1 } });
    });
    a.addTypstBlock();
    await started.promise;
    b.addTypstBlock();
    a.addTypstBlock();
    expect(await b.persist()).toBe(true);
    expect(a.unsavedEdits).toBe(true);
    expect(b.unsavedEdits).toBe(false);
    gate.resolve();
    expect(await a.persistForClose()).toBe(true);
    expect(ipc.commit.mock.calls.map(([root, next]) => [root, next.page.revision, next.blocks.length]))
      .toEqual([["old", 1, 1], ["other", 1, 1], ["old", 2, 2]]);
    expect(a.activeSnapshot?.page.revision).toBe(3);
    expect(b.activeSnapshot?.page.revision).toBe(2);
  });

  it("disconnecting one observer keeps the other view of the same page resident", () => {
    const { session } = workspace();
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
      observe() { this.callback([{ isIntersecting: true }]); }
      disconnect() {}
    });
    const bounds = () => ({ top: 0, bottom: 500, left: 0, right: 400 });
    const first = { getBoundingClientRect: bounds } as HTMLElement;
    const second = { getBoundingClientRect: bounds } as HTMLElement;
    const pane = (page: HTMLElement) => ({ contains: (node: HTMLElement) => node === page, getBoundingClientRect: bounds }) as HTMLElement;
    const one = session.observePage(first, "page-001", pane(first));
    const two = session.observePage(second, "page-001", pane(second));
    one.destroy();
    expect(session.centerPage(pane(second))).toBe("page-001");
    expect(session.centerPage(pane(first))).toBeNull();
    two.destroy();
    expect(session.centerPage(pane(second))).toBeNull();
  });
});

describe("notebook session coordination", () => {
  it("previews inherited paper across PDF pages and uses the default before page one", async () => {
    const { session } = workspace();
    const value = snapshot();
    session.applySnapshot(value);
    ipc.page.mockImplementation(async (_root, id) => {
      const page = snapshot(id);
      page.page.background = id === "page-003"
        ? { kind: "pdf", sourcePath: "references/test.pdf", page: 1 }
        : { kind: "plain", color: "#f4efe3" };
      return page;
    });
    expect((await session.paperBefore({ kind: "last" }))?.background).toEqual({ kind: "plain", color: "#f4efe3" });
    expect(await session.paperBefore({ kind: "before", pageId: "page-001" })).toEqual(value.manifest.defaultPage);
  });

  it("changes paper in one canonical commit and refuses PDF replacement", async () => {
    const { session } = workspace();
    session.applySnapshot(snapshot());
    const background = { kind: "plain" as const, color: "#f4efe3" };
    await session.changeBackground(background);
    expect(ipc.commit).toHaveBeenCalledTimes(1);
    expect(ipc.commit.mock.calls[0][1].page.background).toEqual(background);
    expect(session.activeSnapshot?.page.background).toEqual(background);
    const pdf = snapshot();
    pdf.page.background = { kind: "pdf", sourcePath: "references/test.pdf", page: 1 };
    session.applySnapshot(pdf);
    await session.changeBackground(background);
    expect(ipc.commit).toHaveBeenCalledTimes(1);
  });

  it("rejects a transcription pinned to another notebook with the same page ID", async () => {
    const { session } = workspace();
    const review = { root: session.root, pageId: session.activePageId };
    await session.openNotebookAt("other");
    expect(session.root).toBe("other");
    expect(session.activePageId).toBe(review.pageId);

    session.addTranscribedBlock("hello", { x: 12, y: 12, layoutWidthPt: 120 }, notice("transcription.inserted"), review);
    expect(session.typstBlocks).toEqual([]);
  });

  it("rejects free-positioned block insertion on a calculation page", () => {
    const { session } = workspace();
    const value = snapshot();
    value.page.calculation = { id: "calc-001", sourcePath: "calculations/calc-001.ipynb", partId: "part-001" };
    session.applySnapshot(value);
    session.addTypstBlock();
    session.addTranscribedBlock("hello", { x: 12, y: 12, layoutWidthPt: 120 }, notice("transcription.inserted"),
      { root: session.root, pageId: session.activePageId });
    expect(session.typstBlocks).toEqual([]);
    expect(ipc.commit).not.toHaveBeenCalled();
  });

  it("detaches just the selected entry in one commit even when its addon is unavailable", async () => {
    const { session } = workspace();
    const value = connectedPage();
    value.page.objects[1].addonData!.uninstalled = { refs: [], data: 1 };
    session.applySnapshot(value);

    await session.detachAddon("uninstalled", ["connector"]);

    expect(ipc.commit).toHaveBeenCalledTimes(1);
    expect(session.activeSnapshot?.page.objects[1].addonData).toEqual({
      connectors: { refs: ["part"], data: { route: "straight" } },
    });
  });

  it("discards a late response and only re-requests once after idle", async () => {
    const { session } = workspace();
    const value = connectedPage();
    session.applySnapshot(value);
    ipc.commit.mockImplementation(async (_root, next: NotebookSnapshot) =>
      result({ ...next, page: { ...next.page, revision: next.page.revision + 1 } }));
    ipc.prepareReaction.mockResolvedValueOnce({ token: null, retry: true })
      .mockResolvedValueOnce({ token: "idle", retry: false });
    ipc.applyReaction.mockResolvedValue([null, false]);
    session.queueCommit(notice("workspace.updatedShape"));
    await session.persist();
    await vi.advanceTimersByTimeAsync(1);
    expect(ipc.prepareReaction).toHaveBeenCalledTimes(1);
    expect(ipc.applyReaction).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(999);
    expect(ipc.prepareReaction).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(100);
    expect(ipc.prepareReaction.mock.calls[1].at(-1)).toBe(true);
    expect(ipc.applyReaction).toHaveBeenCalledExactlyOnceWith("idle");
    await vi.advanceTimersByTimeAsync(2000);
    expect(ipc.prepareReaction).toHaveBeenCalledTimes(2);
  });

  it("reports a second stale application without retrying again", async () => {
    const { session } = workspace();
    session.applySnapshot(connectedPage());
    ipc.commit.mockImplementation(async (_root, next: NotebookSnapshot) =>
      result({ ...next, page: { ...next.page, revision: next.page.revision + 1 } }));
    const owner = { en: "Connectors", de: "Connectors" };
    ipc.prepareReaction.mockResolvedValueOnce({ token: "first", retry: false, owner, count: 33 })
      .mockResolvedValueOnce({ token: "fresh", retry: false, owner, count: 33 });
    ipc.applyReaction.mockResolvedValueOnce([null, true, owner, 33])
      .mockResolvedValueOnce([null, false, owner, 33]);
    session.queueCommit(notice("workspace.updatedShape"));
    await session.persist();
    await vi.advanceTimersByTimeAsync(1);
    expect(session.activeSnapshot?.page.objects[1].x).toBe(40);
    await vi.advanceTimersByTimeAsync(1100);
    expect(ipc.applyReaction.mock.calls).toEqual([["first"], ["fresh"]]);
    expect(ipc.prepareReaction.mock.calls[1].at(-1)).toBe(true);
    expect(session.activeSnapshot?.page.objects[1].x).toBe(40);
    expect(session.status).toEqual(notice("addons.reactionFailed", { addon: "Connectors", count: 33 }));
    await vi.advanceTimersByTimeAsync(5000);
    expect(ipc.prepareReaction).toHaveBeenCalledTimes(2);
  });

  it("drops a prepared reply when the writer commits another edit", async () => {
    const { session } = workspace();
    session.applySnapshot(connectedPage());
    ipc.commit.mockImplementation(async (_root, next: NotebookSnapshot) =>
      result({ ...next, page: { ...next.page, revision: next.page.revision + 1 } }));
    const first = deferred<{token: string; retry: boolean}>();
    ipc.prepareReaction.mockReturnValueOnce(first.promise).mockResolvedValue({ token: null, retry: false });
    session.queueCommit(notice("workspace.updatedShape"));
    await session.persist();
    await vi.advanceTimersByTimeAsync(1);
    session.queueCommit(notice("workspace.updatedShape"));
    await session.persist();
    first.resolve({ token: "old", retry: false });
    await vi.advanceTimersByTimeAsync(1);
    expect(ipc.applyReaction).not.toHaveBeenCalled();
    expect(ipc.prepareReaction).toHaveBeenCalledTimes(2);
  });

  it("ignores late calculation saves and heights from another notebook", () => {
    const { session } = workspace();
    const height = session.activeGeometry.heightPt;
    session.calculationHeight("page-001", 300, "another-root");
    session.calculationSaved("page-001", {
      nbformat: 4, nbformat_minor: 5, cells: [],
      metadata: { goodtype: { id: "calc-a", title: "Task", revision: 20, parts: [] } },
    }, "change", "another-root");
    expect(session.activeGeometry.heightPt).toBe(height);
    expect(session.canUndo).toBe(false);
  });
  it("ends a background notebook's sessions when its tab closes", async () => {
    const { session, env } = workspace();
    const forget = vi.fn();
    Object.assign(env, { forgetCalculations: forget });
    session.openTabs = [...session.openTabs, { root: "background", title: "Other" }];
    await session.closeNotebookTab("background");
    expect(ipc.close).toHaveBeenCalledWith("background");
    expect(forget).toHaveBeenCalledWith("background");
    expect(session.root).toBe("old");
  });
  it("keeps calculation Undo after an unrelated page is added and undone", async () => {
    const { session, env } = workspace();
    const calculationHistory = vi.fn(async () => true);
    Object.assign(env, { calculationHistory });
    session.calculationSaved("page-001", {
      nbformat: 4, nbformat_minor: 5, cells: [],
      metadata: { goodtype: { id: "calc-a", title: "Task", revision: 2, parts: [{ id: "part-a", title: "Task" }] } },
    });
    await session.addPage({ kind: "last" });
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    await session.routeHistory("undo_notebook", "Undo");
    expect(calculationHistory).toHaveBeenCalledWith(true, false);
    expect(ipc.history).not.toHaveBeenCalled();
  });
  it("keeps export from starting while a calculation is running", async () => {
    const { session, env } = workspace();
    Object.assign(env, { calculationRunning: () => true });
    await session.exportPdf();
    expect(env.saveTemplate).not.toHaveBeenCalled();
    expect(session.busy).toBe(false);
  });
  it("keeps an explicitly selected short page active until navigation resumes", async () => {
    const { session, env } = workspace();
    await session.activatePage("page-002");
    expect(env.navigation.lockPageFocus).toHaveBeenCalledOnce();
    expect(session.activePageId).toBe("page-002");
  });
  it.each([true, false])("preserves structural Undo across relocation, reopen=%s", async reopened => {
    const { session } = workspace();
    await session.addPage({ kind: "last" });
    if (!reopened) ipc.open.mockRejectedValueOnce(new Error("temporarily unreadable"));
    await session.moveLibrarySelection(["Notes"], "Archive");
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.structure).toHaveBeenCalledWith("new", "undo_page_structure", expect.any(String));
    expect(ipc.history).not.toHaveBeenCalled();
    expect(session.transactionFailed).toBe(false);
    expect(session.root).toBe("new");
  });

  it("keeps notebook-wide Undo and Redo on the page that changed after a move", async () => {
    const { session } = workspace();
    await session.activatePage("page-002");
    session.queueCommit("Ink"); await session.persist();
    await session.activatePage("page-001");
    await session.moveLibrarySelection(["Notes"], "Archive");
    await session.routeHistory("undo_notebook", "Undo"); await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("new", "undo_notebook", "page-002");
    await session.activatePage("page-001");
    await session.routeHistory("redo_notebook", "Redo"); await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("new", "redo_notebook", "page-002");
    expect(session.transactionFailed).toBe(false);
  });

  it("undoes neighboring ink before older notebook edits and clears notebook redo", async () => {
    const { session } = workspace();
    session.queueCommit("Edit A");
    await session.persist();
    await session.activatePage("page-003");
    session.queueCommit("Edit C");
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    await session.activatePage("page-001");
    expect(session.canRedo).toBe(true);

    const first = [{ id: "a", points: [] } as unknown as Stroke];
    session.commitNeighborInk("page-002", first, "Ink");
    session.commitNeighborInk("page-002", [...first, { id: "b", points: [] } as unknown as Stroke], "Ink");
    await session.persist();
    expect(ipc.commit).toHaveBeenCalledTimes(3);
    expect(ipc.commit.mock.lastCall?.[1].inkLayers[0].strokes).toHaveLength(2);
    expect(session.canRedo).toBe(false);

    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("old", "undo_notebook", "page-002");
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("old", "undo_notebook", "page-001");
  });

  it("preserves active-page undo and redo availability after neighboring ink saves", async () => {
    const { session, env } = workspace();
    env.settings.undoScope = "page";
    await session.activatePage("page-003");
    ipc.focus.mockResolvedValueOnce({ ...result(snapshot()), canRedo: true });
    await session.activatePage("page-001");
    expect(session.canUndo).toBe(false);
    expect(session.canRedo).toBe(true);

    session.commitNeighborInk("page-002", [{ id: "a", points: [] } as unknown as Stroke], "Ink");
    await session.persist();
    expect(session.canUndo).toBe(false);
    expect(session.canRedo).toBe(true);
    await session.routeHistory("redo_notebook", "Redo");
    await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("old", "redo_notebook", "page-001");
  });

  it("enables notebook Undo for neighboring ink with no prior history", async () => {
    const { session } = workspace();
    expect(session.canUndo).toBe(false);
    session.commitNeighborInk("page-002", [{ id: "ink", points: [] } as unknown as Stroke], "Ink");
    await session.persist();
    expect(session.canUndo).toBe(true);
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("old", "undo_notebook", "page-002");
  });

  it.each(["page", "notebook"] as const)("keeps %s-scope undo flags correct after a neighboring helper proposal", async undoScope => {
    const { session, env } = workspace();
    env.settings.undoScope = undoScope;
    await session.activatePage("page-003");
    ipc.focus.mockResolvedValueOnce({ ...result(snapshot()), canRedo: true });
    await session.activatePage("page-001");
    const proposal: Proposal = {
      id: "proposal", sessionId: "helper", root: "old", pageId: "page-002", version: 1,
      anchor: { x: 0, y: 0, width: 0, height: 0 }, status: "pending", text: null,
      changed: [], summary: "", assumptions: [], edit: true, items: [],
    };
    ipc.insertProposal.mockResolvedValue({ ...result(snapshot(proposal.pageId)), canUndo: true });

    await session.insertHelperProposal(proposal);

    expect(ipc.insertProposal).toHaveBeenCalledWith("old", "page-002", "proposal", 1);
    expect(session.activePageId).toBe("page-001");
    expect(session.canUndo).toBe(undoScope === "notebook");
    expect(session.canRedo).toBe(undoScope === "page");
  });

  it("keeps newer neighbor ink visible while an older save is in flight", async () => {
    const { session } = workspace();
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
      observe() { this.callback([{ isIntersecting: true }]); }
      disconnect() {}
    });
    const observer = session.observePage({} as HTMLElement, "page-002");
    await vi.waitFor(() => expect(session.pageEntries.find(page => page.id === "page-002")?.snapshot).not.toBeNull());
    observer.destroy();
    const first = [{ id: "a", points: [] } as unknown as Stroke];
    const second = [...first, { id: "b", points: [] } as unknown as Stroke];
    const saving = deferred<ReturnType<typeof result>>();
    const started = deferred<void>();
    ipc.commit.mockImplementationOnce(() => { started.resolve(); return saving.promise; });
    session.commitNeighborInk("page-002", first, "Ink");
    const flush = session.persist(); await started.promise;
    session.commitNeighborInk("page-002", second, "Ink");
    saving.resolve(result(ipc.commit.mock.calls[0][1])); await flush;
    const entry = session.pageEntries.find(page => page.id === "page-002")!;
    expect(session.neighborStrokesFor(entry)).toBe(second);
    expect(session.pendingNeighborPages.has("page-002")).toBe(true);
    await session.persist();
    expect(ipc.commit.mock.calls[1][1].inkLayers[0].strokes).toHaveLength(2);
  });

  it("reloads visible neighbours after a page move instead of leaving them on Loading", async () => {
    const { session } = workspace();
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
      observe() { this.callback([{ isIntersecting: true }]); }
      disconnect() {}
    });
    // The page element stays mounted through the move, exactly as the keyed page list keeps it.
    const observer = session.observePage({} as HTMLElement, "page-002");
    await vi.waitFor(() => expect(session.pageEntries.find(page => page.id === "page-002")?.snapshot).not.toBeNull());
    const moved = snapshot("page-001");
    moved.manifest.pages = [moved.manifest.pages[1], moved.manifest.pages[0], moved.manifest.pages[2]];
    ipc.reorder.mockResolvedValue(result(moved));
    await session.moveActivePage(1);
    await vi.waitFor(() => expect(session.pageEntries.find(page => page.id === "page-002")?.snapshot).not.toBeNull());
    observer.destroy();
  });

  it("activates only the page under the original drawing and saves ink before its shape", async () => {
    const { session, env } = workspace();
    const pointers = env.navigation.pagePointers;
    pointers.set(7, "page-002");
    await session.activatePage("page-002", false, { pointerId: 7, current: () => false });
    expect(session.activePageId).toBe("page-001");
    await session.activatePage("page-003", false, { pointerId: 7, current: () => true });
    expect(session.activePageId).toBe("page-001");
    await session.activatePage("page-002", false, { pointerId: 7, current: () => true });
    expect(session.activePageId).toBe("page-002");
    pointers.clear();
    const shape = connectedPage().page.objects[0] as ShapeView;
    vi.mocked(env.shapeView).mockReturnValue(shape);
    session.promoteHeldInk(stroke, shape);
    await session.persist();
    expect(ipc.commit).toHaveBeenCalledTimes(2);
    const [raw, promoted] = ipc.commit.mock.calls.map(call => call[1]);
    expect(raw.page.id).toBe("page-002");
    expect(raw.inkLayers[0].strokes[0].id).toBe(stroke.id);
    expect(promoted.page.id).toBe("page-002");
    expect(promoted.inkLayers[0].strokes).toHaveLength(0);
    expect(promoted.page.objects.some((o: ShapeView) => o.id === shape.id)).toBe(true);
  });

  it("does not apply a focus reply over typing that happened during the request", async () => {
    const { session } = workspace();
    const focusing = deferred<ReturnType<typeof result>>(), started = deferred<void>();
    ipc.focus.mockImplementationOnce(() => { started.resolve(); return focusing.promise; });
    const activation = session.activatePage("page-002", true); await started.promise;
    session.updateSharedStyle("new local source");
    focusing.resolve(result(snapshot("page-002"))); await activation;
    expect(session.activePageId).toBe("page-001");
    expect(session.sharedStyleSource).toBe("new local source");
    await session.persist();
    expect(ipc.commit).toHaveBeenCalled();
  });

  it("refuses close or switching when the template buffer cannot save", async () => {
    const { session, env } = workspace();
    vi.mocked(env.saveTemplate).mockResolvedValue(false);
    await session.closeNotebookTab("old");
    expect(session.openTabs).toHaveLength(1);
    expect(await session.openNotebookAt("other")).toBe(false);
    expect(ipc.open).not.toHaveBeenCalled();
    expect(session.root).toBe("old");
  });
});

describe("preset change notices (P2)", () => {
  const listed = (name: string) => [{ id: "styles/a.typ", name, description: "", importPath: "/styles/a.typ", kind: "custom" as const }];

  it("refreshes previews and the list only for the open notebook", async () => {
    const { session } = workspace();
    ipc.presets.mockResolvedValue(listed("Fresh"));
    const before = session.presetRevision;
    session.presetChanged({ root: "elsewhere", path: "/styles/a.typ", revision: "1" });
    await vi.runAllTimersAsync();
    expect(session.presetRevision).toBe(before);
    expect(ipc.presets).not.toHaveBeenCalled();
    session.presetChanged({ root: "old", path: "/styles/a.typ", revision: "2" });
    expect(session.presetRevision).toBe(before + 1);
    await vi.runAllTimersAsync();
    expect(ipc.presets).toHaveBeenCalledWith("old");
    expect(session.presets.map(preset => preset.name)).toEqual(["Fresh"]);
  });

  it("never stores a list read for a notebook that is no longer open", async () => {
    const { session } = workspace();
    const pending = deferred<ReturnType<typeof listed>>();
    ipc.presets.mockReturnValue(pending.promise);
    const refresh = session.refreshPresets();
    session.root = "other";
    pending.resolve(listed("Stale"));
    await refresh;
    expect(session.presets).toEqual([]);
  });
});

const stroke: Stroke = {
    id: "ink-1", zIndex: 1, tool: "pen", color: "#000000", widthPt: 2, pattern: "solid", pressure: false,
    taper: 0, opacity: 1, groupId: null,
    points: [{ x: 10, y: 10, pressure: 0.5, timeMs: 0, tiltX: 0, tiltY: 0 }, { x: 40, y: 10, pressure: 0.5, timeMs: 8, tiltX: 0, tiltY: 0 }],
    transform: { translateX: 0, translateY: 0, scaleX: 1, scaleY: 1, rotation: 0 },
};

describe("ink across page replacement", () => {
  function keepFirstPageNearby(session: ReturnType<typeof createSession>) {
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
      observe() { this.callback([{ isIntersecting: true }]); }
      disconnect() {}
    });
    session.observePage({} as HTMLElement, "page-001");
  }

  it.each(["page switch", "undo"])("preserves the first delta after %s", async (action) => {
    const { session } = workspace();
    const page = snapshot();
    const layer = page.inkLayers[0];
    layer.strokes = [structuredClone(stroke)];
    page.inkLayers.push({ ...layer, id: "ink-002",
      strokes: [{ ...structuredClone(stroke), id: "other-layer" }] });
    page.page.inkLayers.push({ id: "ink-002", path: "ink/page-001-layer-002.ink" });
    session.applySnapshot(page);
    const confirmation = structuredClone(page);
    if (action === "page switch") {
      ipc.page.mockImplementation(async (_root, id) => id === page.page.id ? structuredClone(page) : snapshot(id));
      keepFirstPageNearby(session);
      await session.activatePage("page-002");
      expect(session.activePageId).toBe("page-002");
      const neighbor = session.pageEntries.find(entry => entry.id === page.page.id)!;
      expect(session.neighborStrokesFor(neighbor)).toHaveLength(2);
      ipc.focus.mockResolvedValueOnce(result(confirmation));
      await session.activatePage("page-001");
      expect(session.activePageId).toBe("page-001");
    } else {
      session.queueCommit("Edit");
      await session.persist();
      ipc.history.mockResolvedValueOnce(result(confirmation));
      await session.routeHistory("undo_notebook", "Undo");
      await session.persist();
      expect(ipc.history).toHaveBeenCalledOnce();
    }

    const appended = { ...structuredClone(stroke), id: "new-ink" };
    session.changeStrokes([...session.strokes, appended], "Ink");
    await session.persist();
    const [, saved, base] = ipc.commit.mock.lastCall!;
    const delta = pageDelta(saved, base);
    expect(delta.inkLayers.map(layer => layer.strokes)).toEqual([
      [{ kind: "reuse", id: stroke.id }, { kind: "put", stroke: appended }],
      [{ kind: "reuse", id: "other-layer" }],
    ]);
    expect(JSON.stringify(delta)).toBe(JSON.stringify(pageDelta(saved, structuredClone(confirmation))));
    for (const [index, layer] of base.inkLayers.entries()) {
      expect(layer.strokes[0]).toBe(saved.inkLayers[index].strokes[0]);
    }
  });

  it("only rebuilds outlines for changed ink when switching away and back", async () => {
    const { session } = workspace();
    const page = snapshot();
    page.inkLayers[0].strokes = [structuredClone(stroke), { ...structuredClone(stroke), id: "edited" }];
    session.applySnapshot(page);
    ipc.page.mockImplementation(async (_root, id) => id === page.page.id ? structuredClone(page) : snapshot(id));
    keepFirstPageNearby(session);
    const build = vi.spyOn(outline, "outlinePath");
    const original = await preparedStrata(session.strokes, [], 0);
    const buildsPerStroke = build.mock.calls.length / 2;
    expect(buildsPerStroke).toBeGreaterThan(0);
    build.mockClear();

    await session.activatePage("page-002");
    const neighbor = session.pageEntries.find(entry => entry.id === page.page.id)!;
    expect(await preparedStrata(session.neighborStrokesFor(neighbor), [], 0)).toEqual(original);
    expect(build).not.toHaveBeenCalled();

    const edited = structuredClone(page);
    edited.inkLayers[0].strokes[1].points[1].y += 15;
    ipc.focus.mockResolvedValueOnce(result(edited));
    await session.activatePage(page.page.id);
    const updated = await preparedStrata(session.strokes, [], 0);
    expect(build).toHaveBeenCalledTimes(buildsPerStroke);
    expect(updated).not.toEqual(original);
    expect(updated).toEqual(await preparedStrata(structuredClone(edited.inkLayers[0].strokes), [], 0));
  });
});

describe("whole-shape erasing", () => {
  const shape = (id: string, zIndex: number): ShapeView => ({
    id, x: 100, y: 100, rotation: 0, scale: 1, zIndex, readingOrder: zIndex,
    geometry: { kind: "line", start: { x: 0, y: 0 }, end: { x: 50, y: 0 } },
    style: { strokeColor: "#000000", strokeWidthPt: 2, fillColor: null, opacity: 1 },
  });

  /** A page holding one stroke and two shapes, already saved, with the commit spy reset. */
  async function erasablePage() {
    const context = workspace();
    context.session.strokes = [stroke];
    context.session.shapes = [shape("shape-a", 2), shape("shape-b", 3)];
    context.session.queueCommit("Setup");
    await context.session.persist();
    ipc.commit.mockClear();
    return context;
  }

  it("hides taken shapes locally and changes nothing canonical while the pen is down", async () => {
    const { session } = await erasablePage();
    const shapesBefore = session.shapes;
    const previews: (ReadonlyMap<string, ShapeView[]> | null)[] = [];
    const taken = new TakenShapes(preview => previews.push(preview));
    expect(taken.take("shape-b")).toBe(true);
    await vi.advanceTimersByTimeAsync(1500); // a pause past the 500 ms ink debounce
    expect(taken.take("shape-b")).toBe(false);
    expect(taken.take("shape-a")).toBe(true);
    await vi.advanceTimersByTimeAsync(3000); // past the 2 s maximum
    expect(previews.map(preview => preview && [...preview.keys()])).toEqual([["shape-b"], ["shape-b", "shape-a"]]);
    expect(session.shapes).toBe(shapesBefore);
    expect(session.inkPending).toBe(false);
    expect(ipc.commit).not.toHaveBeenCalled();
  });

  it("lands taken shapes with the gesture's ink as one commit that one Undo restores", async () => {
    const { session } = await erasablePage();
    const taken = new TakenShapes(() => {});
    taken.take("shape-b");
    // Release, in InkSurface's order: the shapes, then the ink, in the same tick.
    session.replaceErasedShapes(taken.removal());
    taken.clear();
    session.changeStrokes([], notice("workspace.updatedInk"));
    expect(ipc.commit).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2500);
    await session.persist();
    expect(ipc.commit).toHaveBeenCalledOnce();
    const [, committed, previous] = ipc.commit.mock.calls[0] as [string, NotebookSnapshot, NotebookSnapshot];
    const ids = (value: NotebookSnapshot) => [
      ...value.page.objects.map(object => object.id),
      ...value.inkLayers.flatMap(layer => layer.strokes.map(item => item.id)),
    ].sort();
    expect(ids(committed)).toEqual(["shape-a"]);
    expect(ids(previous)).toEqual(["ink-1", "shape-a", "shape-b"]);

    ipc.history.mockImplementation(async () => result(previous));
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.history).toHaveBeenCalledOnce();
    expect(session.strokes.map(item => item.id)).toEqual(["ink-1"]);
    expect(session.shapes.map(item => item.id).sort()).toEqual(["shape-a", "shape-b"]);
  });

  it("brings taken shapes back and changes nothing when the gesture is cancelled", async () => {
    const { session } = await erasablePage();
    const shapesBefore = session.shapes;
    const previews: (ReadonlyMap<string, ShapeView[]> | null)[] = [];
    const taken = new TakenShapes(preview => previews.push(preview));
    taken.take("shape-a");
    taken.clear(); // pointercancel / lost capture
    await vi.advanceTimersByTimeAsync(3000);
    expect(previews.at(-1)).toBeNull();
    expect(taken.ids.size).toBe(0);
    expect(session.shapes).toBe(shapesBefore);
    expect(session.inkPending).toBe(false);
    expect(ipc.commit).not.toHaveBeenCalled();
  });
});

describe("history that Rust has run out of", () => {
  /** Rust's answer when the requested stack is empty (history.rs). */
  const nothingLeft = () => Promise.reject({ code: "operation_failed", details: "invalid notebook: nothing to undo or redo" });

  it("keeps page-scope Undo off on a page whose own history is used up", async () => {
    const { session, env } = workspace();
    env.settings.undoScope = "page";
    session.queueCommit("Edit A");
    await session.persist();
    await session.activatePage("page-002");
    session.queueCommit("Edit B");
    await session.persist();
    expect(session.canUndo).toBe(true);

    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.history).toHaveBeenLastCalledWith("old", "undo_notebook", "page-002");
    expect(session.canUndo).toBe(false);

    ipc.history.mockImplementation(nothingLeft);
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(session.transactionFailed).toBe(false);
  });

  it("does nothing when Redo meets a stroke that has not been saved yet", async () => {
    const { session } = workspace();
    session.queueCommit("Edit 1");
    session.queueCommit("Edit 2");
    await session.persist();
    ipc.history.mockImplementation(async (_root, _command, id) => ({ ...result(snapshot(id)), canUndo: true, canRedo: true }));
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(session.canRedo).toBe(true);

    ipc.history.mockImplementation(nothingLeft);
    session.addStroke({ ...stroke, id: "late" });
    await session.routeHistory("redo_notebook", "Redo");
    await session.persist();
    expect(session.transactionFailed).toBe(false);
    expect(ipc.history).toHaveBeenCalledTimes(1);
    expect(session.canRedo).toBe(false);
    const commits = ipc.commit.mock.calls.length;
    session.queueCommit("Edit 3");
    expect(await session.persist()).toBe(true);
    expect(ipc.commit).toHaveBeenCalledTimes(commits + 1);
  });

  it("treats Rust's empty history as a no-op that turns the flags off", async () => {
    const { session, env } = workspace();
    env.settings.undoScope = "page";
    ipc.focus.mockResolvedValueOnce({ ...result(snapshot("page-002")), canUndo: true });
    await session.activatePage("page-002");
    ipc.history.mockImplementation(nothingLeft);
    await session.routeHistory("undo_notebook", "Undo");
    expect(await session.persist()).toBe(true);
    expect(session.transactionFailed).toBe(false);
    expect(session.canUndo).toBe(false);
  });

  it("drops page entries from Redo when the page list is undone and redone", async () => {
    const { session } = workspace();
    const moved = snapshot("page-001");
    moved.manifest.pages = [moved.manifest.pages[1], moved.manifest.pages[0], moved.manifest.pages[2]];
    ipc.reorder.mockResolvedValue(result(moved));
    await session.moveActivePage(1);
    session.queueCommit("Draw on A");
    await session.persist();
    ipc.history.mockImplementation(async (_root, _command, id) => ({ ...result(snapshot(id)), canRedo: true }));
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    ipc.structure.mockResolvedValue({ ...result(snapshot()), canRedo: true });
    await session.routeHistory("undo_notebook", "Undo");
    await session.persist();
    expect(ipc.structure).toHaveBeenLastCalledWith("old", "undo_page_structure", expect.any(String));

    ipc.structure.mockResolvedValue(result(moved));
    await session.routeHistory("redo_notebook", "Redo");
    await session.persist();
    expect(ipc.structure).toHaveBeenLastCalledWith("old", "redo_page_structure", expect.any(String));
    expect(session.canRedo).toBe(false);

    ipc.history.mockImplementation(nothingLeft);
    const historyCalls = ipc.history.mock.calls.length;
    await session.routeHistory("redo_notebook", "Redo");
    await session.persist();
    expect(ipc.history).toHaveBeenCalledTimes(historyCalls);
    expect(session.transactionFailed).toBe(false);
  });

  it.each(["discard", "restore"] as const)("resumes saving after the user resolves a recovery limit by %s", async action => {
    const { session } = workspace();
    ipc.commit.mockRejectedValueOnce({ code: "recovery_limit", details: "recovered work must be handled first" });
    session.queueCommit("Edit A");
    expect(await session.persist()).toBe(false);
    expect(session.transactionFailed).toBe(true);

    ipc.discard.mockResolvedValue(undefined);
    ipc.restore.mockResolvedValue(result(snapshot()));
    if (action === "discard") await session.discardRecovery("copy.json");
    else await session.restoreRecovery("copy.json");
    await session.persist();
    expect(session.transactionFailed).toBe(false);
    if (action === "discard") expect(ipc.commit).toHaveBeenCalledTimes(2);

    const commits = ipc.commit.mock.calls.length;
    session.queueCommit("Edit B");
    expect(await session.persist()).toBe(true);
    expect(ipc.commit).toHaveBeenCalledTimes(commits + 1);
  });
});

describe("measured calculation page heights", () => {
  function calculationPage(id: string): NotebookSnapshot {
    const value = snapshot(id);
    if (id === "page-002") {
      value.page.calculation = { id: "calc-001", sourcePath: "calculations/calc-001.ipynb", partId: "part-001" };
      value.page.geometry = { ...value.page.geometry, heightPt: 84 };
    }
    value.manifest.pages = value.manifest.pages.map(page => page.id === "page-002"
      ? { ...page, geometry: { ...page.geometry, heightPt: 84 } } : page);
    return value;
  }
  const height = (session: ReturnType<typeof createSession>) => {
    const entry = session.pageEntries.find(page => page.id === "page-002")!;
    return { entry: entry.geometry.heightPt, snapshot: entry.snapshot?.page.geometry.heightPt };
  };

  /** Keeps the calculation page in view, so it stays loaded as the neighbour of the page above. */
  function inView(session: ReturnType<typeof createSession>) {
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private callback: (entries: { isIntersecting: boolean }[]) => void) {}
      observe() { this.callback([{ isIntersecting: true }]); }
      disconnect() {}
    });
    session.observePage({} as HTMLElement, "page-002");
  }

  beforeEach(() => {
    ipc.page.mockImplementation(async (_root, id) => calculationPage(id));
    ipc.focus.mockImplementation(async (_root, id) => result(calculationPage(id)));
  });

  it("keeps the measured height when focus moves to the page above", async () => {
    const { session } = workspace();
    session.applySnapshot(calculationPage("page-001"));
    inView(session);
    await session.activatePage("page-002");
    session.calculationHeight("page-002", 900);
    // The outgoing page is re-opened with its stored 84 pt and re-reports what it measured while
    // it is still active, before Rust answers the focus request. Nothing re-reports after that.
    ipc.focus.mockImplementationOnce(async (_root, id) => {
      session.calculationHeight("page-002", 900);
      return result(calculationPage(id));
    });
    await session.activatePage("page-001");
    expect(session.activePageId).toBe("page-001");
    expect(height(session)).toEqual({ entry: 900, snapshot: 900 });
  });

  it("keeps the measured height for an evicted page across a page switch", async () => {
    const { session } = workspace();
    session.applySnapshot(calculationPage("page-001"));
    await session.activatePage("page-002");
    session.calculationHeight("page-002", 900);
    await session.activatePage("page-001");
    expect(height(session).snapshot).toBeUndefined();
    await session.activatePage("page-003");
    expect(height(session).entry).toBe(900);
  });

  it("shows the measured height on return but leaves the stored page unchanged", async () => {
    const { session } = workspace();
    session.applySnapshot(calculationPage("page-001"));
    await session.activatePage("page-002");
    session.calculationHeight("page-002", 900);
    await session.activatePage("page-001");
    await session.activatePage("page-002");
    expect(session.activeGeometry.heightPt).toBe(900);
    expect(session.activeSnapshot?.page.geometry.heightPt).toBe(84);
  });

  it("still applies a height that really changed", async () => {
    const { session } = workspace();
    session.applySnapshot(calculationPage("page-001"));
    inView(session);
    await session.activatePage("page-002");
    session.calculationHeight("page-002", 900);
    await session.activatePage("page-001");
    session.calculationHeight("page-002", 400);
    expect(height(session)).toEqual({ entry: 400, snapshot: 400 });
  });
});

describe("page input around a failed save and a close", () => {
  it("locks page input while a failed save waits for Reopen", async () => {
    const { session } = workspace();
    ipc.commit.mockRejectedValueOnce({ code: "operation_failed", details: "disk busy" });
    session.queueCommit("Edit A");
    expect(await session.persist()).toBe(false);
    expect(session.transactionFailed).toBe(true);
    expect(session.pageInputLocked).toBe(true);
    // Edits are locked, but the page is not being replaced, so reading stays possible.
    expect(session.pageReplacing).toBe(false);

    await session.reopen();
    expect(session.transactionFailed).toBe(false);
    expect(session.pageInputLocked).toBe(false);
  });

  const savedStrokeIds = (call: unknown[]) => (call[1] as NotebookSnapshot).inkLayers
    .flatMap(layer => layer.strokes.map(({ id }) => id));

  it("retries a failed save with the current page against the last confirmed revision", async () => {
    const { session } = workspace();
    const confirmed = session.revision;
    ipc.commit.mockRejectedValueOnce({ code: "operation_failed", details: "disk busy" });
    session.addStroke(stroke);
    expect(await session.persist()).toBe(false);
    expect(session.canRetrySave).toBe(true);
    expect(session.pageInputLocked).toBe(true);

    expect(await session.retrySave()).toBe(true);
    expect(ipc.commit).toHaveBeenCalledTimes(2);
    expect(savedStrokeIds(ipc.commit.mock.calls[1])).toContain("ink-1");
    expect((ipc.commit.mock.calls[1][1] as NotebookSnapshot).page.revision).toBe(confirmed);
    expect(session.transactionFailed).toBe(false);
    expect(session.canRetrySave).toBe(false);
    expect(session.pageInputLocked).toBe(false);
  });

  it("locks again with the same notice when the retried save fails", async () => {
    const { session } = workspace();
    ipc.commit.mockRejectedValueOnce({ code: "operation_failed", details: "disk busy" });
    session.queueCommit("Edit A");
    expect(await session.persist()).toBe(false);
    const failed = session.status;
    ipc.commit.mockRejectedValueOnce({ code: "operation_failed", details: "disk busy" });
    expect(await session.retrySave()).toBe(false);
    expect(session.transactionFailed).toBe(true);
    expect(session.pageInputLocked).toBe(true);
    expect(session.canRetrySave).toBe(true);
    expect(session.status).toEqual(failed);
  });

  it("offers no retry for a conflict, which keeps the reopen path", async () => {
    const { session } = workspace();
    ipc.commit.mockRejectedValueOnce({ code: "revision_conflict", details: "changed outside" });
    session.queueCommit("Edit A");
    expect(await session.persist()).toBe(false);
    expect(session.canRetrySave).toBe(false);
    expect(await session.retrySave()).toBe(false);
    expect(ipc.commit).toHaveBeenCalledTimes(1);
    expect(session.transactionFailed).toBe(true);
  });

  it("locks input and saves a stroke finished while the active tab closes", async () => {
    const { session } = workspace();
    const cover = deferred<null>();
    session.openTabs = [...session.openTabs, { root: "next", title: "Next" }];
    ipc.cover.mockReturnValueOnce(cover.promise);
    const closing = session.closeNotebookTab("old");
    await vi.waitFor(() => expect(ipc.cover).toHaveBeenCalled());
    expect(session.pageInputLocked).toBe(true);
    expect(session.pageReplacing).toBe(true);
    session.addStroke({ ...stroke, id: "late" });
    cover.resolve(null);
    await closing;
    const saved = ipc.commit.mock.calls.map(([, value]) => (value as NotebookSnapshot).inkLayers
      .flatMap(layer => layer.strokes.map(({ id }) => id))).flat();
    expect(saved).toContain("late");
  });
});
