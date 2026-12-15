import { createCalculationPage, importCalculationNotebook } from "../ipc/calculation";
import { exportTarget, INCLUDE_EVERYTHING, parsePageList, type ExportChoice } from "../workspace/exportTarget";
import { acceptProposal, validateProposalPlacement } from "../helper/proposal";
import { helperInsertProposal, helperCreatePage, helperApplyBatch } from "../ipc/helper";
import type { Proposal } from "../ipc/helper";
import { insertContentShape as saveContentShape, type ShapePlacement } from "../workspace/addons/content";
import { ADDON_AVAILABILITY_CHANGED, addonObjectAction, applyAddonReaction, prepareAddonReactions, type AddonObjectAction, addGeneratedPages, exportWithAddon, insertAddonForm, type ContributionEntry, addonText, insertAddonProposal as addonInsertProposal, type AddonReview } from "../ipc/addons";
import type { createSelection } from "./selectionEditing.svelte";
import type { createNavigation } from "./viewportNavigation.svelte";
import { shapeMessage } from "../i18n/labels";
import { translate, notice, locale, type UiText } from "../i18n";
import { errorReason, notebookFailureCode } from "../ipc/errors";
import { tick } from "svelte";
import { get } from "svelte/store";

import { commitGroupStretch, type StretchRequest, commitNotebook, createNotebook, createPage, deletePage, deletePages as deletePagesIpc, duplicatePage, focusPage, importPdfPages, openNotebook, openPage, pickPdfReference, unlockPdfReference, reorderPages, runHistory, runStructureHistory } from "../ipc/notebook";
import { discardRecoveryCandidate, listRecoveryCandidates, restoreRecoveryCandidate } from "../ipc/recovery";
import { moveLibraryEntries } from "../ipc/library";
import { type TypstCompileRequest } from "../ipc/typst";
import type { createNotebookPreviews } from "../editor/notebookPreviews";

import type { NotebookSnapshot } from "../ipc/types";
import { closeNotebookSession, exportNotebookPdf, listRecentNotebooks, recordNotebookOpened, recordNotebookPage, recordNotebookSession, writeNotebookCover } from "../ipc/workspace";
import { pageAtViewportCenter } from "../geometry/coordinates";

import { DEFAULT_INK_Z_INDEX, SCHEMA_VERSION, type NotebookManifest, type PageBackground, type PageGeometry, type PageObject, type PagePosition, type ShapeStyle, type Stroke } from "../model";
import { type TypstCompileResult } from "../editor/typst";
import { clearTypstCache } from "../editor/typstCache";
import { listTypstPresets } from "../ipc/presets";
import { type NotebookSetup, type PresetChange, type PresetSummary } from "../page/presets";

import { type InkTool } from "../ink/pipeline";
import { moveSelected, scaleSelected, transformedPoint } from "../ink/selection";

import { pdfPageGeometries, releasePdfDocuments } from "../pdf/document";
import { withPdfPassword } from "../pdf/password.svelte";

import { withBlockFont } from "../editor/blockFont";

import { AssetUrlCache, blockViewsFromSnapshot, imageViewsFromSnapshot, pageTypstViewFromSnapshot, shapeViewsFromSnapshot, strokesFromSnapshot, inkLayersWithStrokes, reuseStrokeObjects, type TypstBlockState, type ImageView, type PageTypstView, type ShapeEditCommit, type ShapeView, type TypstTransform } from "./pageView";
import type { ShapeDraft } from "../shape/geometry";
import { recognizeHeldShape } from "../shape/recognize";
import { createCommitTimer } from "./commitTimer";

import { blankNotebookSnapshot } from "./newNotebook";
import { createInkCommitter, type InkCommitter } from "./inkCommitter";
import { createPageLoader, retainedPageIds } from "./pageCache";
import { projectSnapshot } from "./snapshot";

import { closedTab, openedTab, type NotebookTab } from "./tabs";

import { notebookCover } from "../library/cover";
import { type AppSettings, type RecoveryCandidate, type SearchHit } from "../settings";
type PageEntry = {
    id: string;
    path: string;
    /** From the manifest's hint until the page loads, then from the page itself. */
    geometry: PageGeometry;
    snapshot: NotebookSnapshot | null;
  };

type PageTypstBlockState = PageTypstView & {
    result: TypstCompileResult | null;
  };

type NotebookAction =
    | { kind: "page"; pageId: string }
    | { kind: "structure" }
    | { kind: "calculation"; pageId: string; calculationId: string };

export type SessionEnvironment = {
  addPageOpen: boolean;
  readonly collectMetrics: boolean;
  readonly followPageText: (id: string | null) => void;
  readonly message: (error: unknown) => string;
  moreOpen: boolean;
  readonly navigation: Pick<ReturnType<typeof createNavigation>, "announceTouchHistory" | "automaticPageFocusLocked" | "lockPageFocus" | "pagePointers" | "panFrom" | "pinchStart" | "stopTouchInertia" | "touchInertiaFrame" | "touchPanStart">;
  pageViewport: HTMLElement | undefined;
  readonly paletteDragging: boolean;
  readonly previews: Pick<ReturnType<typeof createNotebookPreviews>, "compile" | "reset">;
  readonly resetWorkspaceEditors: () => void;
  readonly saveTemplate: () => Promise<boolean>;
  readonly flushCalculations?: () => Promise<boolean>;
  readonly calculationRunning?: () => boolean;
  readonly forgetCalculations?: (root: string) => void;
  readonly calculationHistory?: (undo: boolean, pageScope: boolean) => Promise<boolean>;
  readonly calculationHistoryFlags?: () => { canUndo: boolean; canRedo: boolean };
  readonly selection: Pick<ReturnType<typeof createSelection>, "editingShapeId" | "endMixedTransform" | "enteredGroup" | "exitGroup" | "groupEdits" | "groupedStrokeIds" | "lassoObjectIds" | "mixedGroup" | "selectedImageId" | "selectedShapeId" | "selectedStrokeIds" | "selectedTypstId" | "updateInkSelection">;
  readonly settings: AppSettings;
  readonly shapeView: (draft: ShapeDraft, overrides?: Partial<ShapeView>) => ShapeView;
  readonly sideEditor: { focus: () => void } | undefined;
  readonly sideEditorOpen: boolean;
  tauriAvailable: boolean;
  tool: InkTool;
  windowCloseInProgress: boolean;
};

/** Instance-owned session state and operations. Callers supply live values at the boundary. */
export function createSession(env: SessionEnvironment) {
  let disposed = false;
  let focusRetryTimer: ReturnType<typeof setTimeout> | undefined;

  // A4 exactly: 210mm x 297mm at 72pt/inch. It was rounded to 595x842, which is a tenth of a
  // millimetre narrow — invisible on its own, and wrong the moment a template promises 5mm
  // squares measured against it.
  const PAGE_WIDTH_PT = 595.2756;

  const PAGE_HEIGHT_PT = 841.8898;

  const MAIN_TYPST_ID = "typst-001";

  const BLOCK_PATH = "blocks/equation.typ";

  const INK_LAYER_ID = "ink-layer-001";

  const TYPST_SAVE_DEBOUNCE_MS = 250;

  let root = $state("");

  let notebookTitle = $state("Goodtype");

  let notebookManifest = $state<NotebookManifest | null>(null);

  let openTabs = $state<NotebookTab[]>([]);

  let switchingRoot = $state<string | null>(null);

  let notebookGeneration = 0;

  let pageSession = 0;

  function editContext() {
    const requestedRoot = root;
    const pageId = activePageId;
    const generation = notebookGeneration;
    const session = pageSession;
    return { root: requestedRoot, pageId, current: () => root === requestedRoot &&
      activePageId === pageId && notebookGeneration === generation && pageSession === session &&
      !disposed && notebookChosen && pageOpen && !busy && !switchingRoot && !env.windowCloseInProgress };
  }

  let sharedStyleSource = $state("");

  let presets = $state<PresetSummary[]>([]);

  let presetRevision = $state(0);

  let activeSnapshot = $state.raw<NotebookSnapshot | null>(null);
  let copiedGroups: Extract<PageObject, { type: "group" }>[] = [];

  let activePageId = $state("page-001");

  let activeInkLayerId = $state(INK_LAYER_ID);

  let activeInkLayerPath = $state("ink/page-001-layer-001.ink");

  /** The paper under the active page, kept so committing does not overwrite it. */
  let activeBackground = $state<PageBackground>({ kind: "plain", color: "#ffffff" });

  /** The active page's own size. Same reason: committing used to write one fixed geometry back. */
  let activeGeometry = $state<PageGeometry>({ widthPt: PAGE_WIDTH_PT, heightPt: PAGE_HEIGHT_PT });

  let pageEntries = $state.raw<PageEntry[]>([]);

  let pageOpen = $state(false);

  let busy = $state(true);

  /** Operations in flight whose reply replaces the active page; see `replacingPage`. */
  let replacingPageCount = $state(0);

  let transactionFailed = $state(false);

  // A failed save is resolved only by Reopen, which replaces the page, so no new input may
  // land in a state that will be thrown away. The save warning stays visible meanwhile.
  const pageInputLocked = $derived(replacingPageCount > 0 || transactionFailed);

  /**
   * Bumped by every local edit, so an operation that awaited Rust can tell whether the writer
   * changed anything meanwhile. Plain, not reactive: nothing renders from it.
   */
  let editVersion = 0;
  // Helper freshness: queueCommit is the immediate-edit choke point. Debounced ink/source
  // count at scheduling, not flush, so persist cannot manufacture an edit during a read.
  // Neighbor ink, held-shape promotion, structure and history bypass that queue.
  let editGeneration = 0;

  let status = $state<UiText>(notice("workspace.openingTheNotebook"));

  let revision = $state(1);

  let createdAt = $state(new Date().toISOString());

  let strokes = $state.raw<Stroke[]>([]);

  let typstBlocks = $state.raw<TypstBlockState[]>([
    {
      id: MAIN_TYPST_ID,
      path: BLOCK_PATH,
      source: "= Newton's second law\n\n$ F = m a $",
      transform: { x: 96, y: 120, layoutWidthPt: 230, scale: 1 },
      result: null,
      zIndex: 1,
      readingOrder: 0,
    },
  ]);

  let pageTypst = $state<PageTypstBlockState | null>(null);

  let images = $state.raw<ImageView[]>([]);

  let shapes = $state.raw<ShapeView[]>([]);

  let saveMs = $state<number | null>(null);

  let reopenMs = $state<number | null>(null);

  let exportMs = $state<number | null>(null);

  let canUndo = $state(false);

  let canRedo = $state(false);

  let pendingTransactions = $state(0);

  /// Set while saving is blocked only by unresolved recovered work. Resolving it resumes saving
  /// and retries the refused local edit, if there was one.
  let recoveryBlock: { retry?: () => void } | null = null;

  /// Set while saving is blocked by an ordinary failure (`operation_failed`, which includes IO
  /// errors) that Retry save can resolve, holding how to resend the refused edit if it is known.
  let retryableFailure = $state<{ retry?: () => void } | null>(null);

  let transactionQueue: Promise<void> = Promise.resolve();

  let typstCommitTimer: ReturnType<typeof setTimeout> | undefined;

  let inkCommitLabel: UiText = notice("workspace.updatedInk");

  // The active page shares its timing with neighbouring pages but not its payload: the snapshot
  // is built when the timer fires, so it picks up whatever else changed in the meantime.
  const inkCommitTimer = createCommitTimer(() => queueCommit(inkCommitLabel, false));

  // Debounced ink is real unsaved work; the save indicator must not read "Saved" while it waits.
  let inkPending = $state(false);

  let typstDirty = $state(false);

  let pendingNeighborPages = $state(new Set<string>());

  // Per-page state for the pages that are rendered but not being edited. It lives here rather
  // than inside the renderer so a page keeps its component instance — and its painted Typst
  // SVGs — when edit focus moves onto it.
  let neighborStrokes = $state.raw<Record<string, Stroke[]>>({});

  let neighborResults = $state.raw<
    Record<string, Record<string, TypstCompileResult | null>>
  >({});

  const neighborUrls = new Map<string, AssetUrlCache>();

  const neighborCommitters = new Map<string, InkCommitter>();

  let activating = false;

  let focusTimer: ReturnType<typeof setTimeout> | undefined;

  /// When the page stack last moved. Making a page active loads and re-renders it, which stalls
  /// the main thread that finger scrolling and the glide run on; doing that mid-scroll was felt
  /// as a hitch at every page boundary. So edit focus waits until the view has settled.
  let lastScrollAt = 0;

  const FOCUS_SETTLE_MS = 300;

  const loadPage = createPageLoader(openPage);

  let pageLoadGeneration = 0;

  const nearPageIds = new Set<string>();

  /**
   * Calculation pages are stored with a placeholder height; the real one is measured after an
   * async layout. Every fresh snapshot of such a page carries the placeholder again, so the last
   * measured height is kept here and put back, or the page collapses and the view jumps.
   */
  const measuredCalculationHeights = new Map<string, number>();

  // Both viewports may mount the same page. Only the focused viewport chooses
  // edit focus, but either viewport keeps a nearby page resident.
  const visibleNodes = new Map<HTMLElement, string>();
  function markNear(node: HTMLElement, id: string, near: boolean) {
    if (near) {
      visibleNodes.set(node, id);
      nearPageIds.add(id);
    } else {
      visibleNodes.delete(node);
      if (![...visibleNodes.values()].includes(id)) nearPageIds.delete(id);
    }
  }

  let residencyFrame = 0;

  let conflictDetail = $state<string | null>(null);

  let recoveryCandidates = $state<RecoveryCandidate[]>([]);

  let recoveryOpen = $state(false);

  let recoveryBusy = $state(false);

  let notebookChosen = $state(false);

  let coverRevision = $state(0);
  /** How many times each page has saved this session; the page overview redraws a tile on change. */
  let pageSaves = $state<Record<string, number>>({});

  // Session-local order of committed changes across pages, so notebook-scoped undo can route
  // Ctrl+Z to the page that changed most recently.
  let notebookUndoOrder: NotebookAction[] = [];

  let notebookRedoOrder: NotebookAction[] = [];

  function titleFromRoot(path: string) {
    return path.split(/[\\/]/).filter(Boolean).at(-1) ?? translate("workspace.goodtypeNotebook");
  }

  function clearNotebookCaches() {
    measuredCalculationHeights.clear();
    env.resetWorkspaceEditors();
    env.navigation.stopTouchInertia();
    clearTypstCache();
    env.previews.reset();
    env.navigation.pagePointers.clear();
    const releasedRoot = root;
    void tick().then(() => {
      if (releasedRoot && releasedRoot !== root) void releasePdfDocuments(releasedRoot);
    });
    for (const urls of neighborUrls.values()) urls.dispose();
    neighborUrls.clear();
    for (const committer of neighborCommitters.values()) committer.dispose();
    neighborCommitters.clear();
    neighborStrokes = {};
    neighborResults = {};
    pendingNeighborPages = new Set();
    recoveryCandidates = [];
    recoveryOpen = false;
  }

  async function rememberNotebookSession(): Promise<boolean> {
    if (!env.tauriAvailable) return true;
    try {
      await recordNotebookSession(openTabs.map((tab) => tab.root), root || null);
      return true;
    } catch {
      return false;
    }
  }

  async function openNotebookAt(
    nextRoot: string,
    options: {
      createIfMissing?: boolean;
      skipCurrentPersist?: boolean;
      background?: boolean;
      stayInLibrary?: boolean;
      setup?: NotebookSetup;
    } = {},
  ): Promise<boolean> {
    if (disposed) return false;
    if (nextRoot === root && activeSnapshot) {
      notebookChosen = !options.stayInLibrary;
      pageOpen = true;
      void writeCover();
      if (!options.stayInLibrary && !options.background) {
        await tick();
        scrollToPage(activePageId, "auto");
      }
      status = notice("workspace.notebookReady");
      return true;
    }
    busy = true;
    replacingPageCount += 1;
    switchingRoot = nextRoot;
    try {
      if (activeSnapshot && root && !options.skipCurrentPersist) {
        if (!(await persist())) return false;
        await recordNotebookPage(root, activePageId).catch(() => {});
      }
      let snapshot: NotebookSnapshot;
      let createdNew = false;
      try {
        snapshot = await openNotebook(nextRoot);
      } catch (error) {
        if (!options.createIfMissing) throw error;
        const setup: NotebookSetup = options.setup ?? {
          name: titleFromRoot(nextRoot),
          geometry: { widthPt: PAGE_WIDTH_PT, heightPt: PAGE_HEIGHT_PT },
          background: { kind: "plain", color: "#ffffff" },
          preset: { kind: "none" },
        };
        snapshot = blankNotebookSnapshot(setup);
        await createNotebook(nextRoot, snapshot, setup.preset);
        createdNew = true;
      }
      const resume = (await listRecentNotebooks().catch(() => [])).find(
        (entry) => entry.root === nextRoot,
      )?.lastPageId;
      if (
        resume &&
        resume !== snapshot.page.id &&
        snapshot.manifest.pages.some((page) => page.id === resume)
      ) {
        snapshot = await openPage(nextRoot, resume);
      }
      if (disposed) return false;
      notebookGeneration += 1;
      clearNotebookCaches();
      root = nextRoot;
      transactionFailed = false;
      recoveryBlock = null;
      retryableFailure = null;
      conflictDetail = null;
      notebookUndoOrder = [];
      notebookRedoOrder = [];
      resetPageEntries();
      applySnapshot(snapshot);
      if (createdNew) env.tool = "pen";
      await refreshPresets();
      notebookTitle = snapshot.manifest.title || titleFromRoot(nextRoot);
      openTabs = openedTab(openTabs, { root: nextRoot, title: notebookTitle });
      let sessionRemembered = true;
      try {
        await recordNotebookOpened(
          root,
          snapshot.manifest.title || translate("workspace.goodtypeNotebook"),
          new Date().toISOString(),
        );
        await recordNotebookPage(root, snapshot.page.id);
        if (!options.background && !(await rememberNotebookSession())) sessionRemembered = false;
      } catch {
        sessionRemembered = false;
      }
      notebookChosen = !options.stayInLibrary;
      pageOpen = true;
      if (!options.stayInLibrary && !options.background) {
        await tick();
        scrollToPage(snapshot.page.id, "auto");
      }
      status = sessionRemembered
        ? notice("workspace.notebookReady")
        : notice("workspace.notebookReadyButItsReopeningPositionCould");
      await refreshRecoveryCandidates();
      void writeCover();
      return true;
    } catch (error) {
      status = notice("workspace.couldNotOpenTheNotebook", { "value1": env.message(error) });
      return false;
    } finally {
      busy = false;
      replacingPageCount -= 1;
      switchingRoot = null;
    }
  }

  async function refreshPresets() {
    const requested = root;
    if (!requested || !env.tauriAvailable) {
      presets = [];
      return;
    }
    try {
      const listed = await listTypstPresets(requested);
      if (root === requested) presets = listed;
    } catch {
      // An externally damaged optional style must not prevent the canonical notebook opening.
      if (root === requested) presets = [];
    }
  }

  /**
   * Rust wrote a preset file. Every preview that may read it — Page text on that preset, blocks
   * or Page text importing styles, a shared style or default importing it, transitively — is
   * recompiled against fresh bytes, and the menu lists the new state. A compile that fails keeps
   * the last valid preview, as any failing compile does.
   */
  function presetChanged(change: PresetChange) {
    if (!root || change.root !== root) return;
    clearTypstCache(root);
    presetRevision += 1;
    void refreshPresets();
  }

  async function refreshRecoveryCandidates() {
    if (!env.tauriAvailable || !root) return;
    try {
      recoveryCandidates = await listRecoveryCandidates(root);
      recoveryOpen = recoveryCandidates.length > 0;
    } catch {
      // A recovery listing failure must not block opening; candidates stay on disk.
    }
  }

  function buildSnapshot(): NotebookSnapshot {
    if (activeSnapshot?.page.calculation) return activeSnapshot;
    const now = new Date().toISOString();
    const manifest = notebookManifest ?? {
      schemaVersion: SCHEMA_VERSION,
      id: `notebook-${Date.now().toString(36)}`,
      title: notebookTitle,
      pages: [{ id: activePageId, path: "pages/page-001.json", geometry: activeGeometry }],
      defaultPage: {
        geometry: activeGeometry,
        background: activeBackground,
      },
      sharedStylePath: null,
      createdAt,
      modifiedAt: now,
    };

    return projectSnapshot({
      base: activeSnapshot,
      manifest,
      pageId: activePageId,
      revision,
      geometry: activeGeometry,
      background: activeBackground,
      inkLayerId: activeInkLayerId,
      inkLayerPath: activeInkLayerPath,
      strokes,
      typst: typstBlocks.map((block) => {
        // Without a compile result (not compiled yet, or the source is invalid) keep the last
        // measured size rather than recording a guess as a measurement.
        const stored = activeSnapshot?.page.objects.find((object) => object.id === block.id);
        const measured = stored?.type === "typst" ? stored : null;
        return {
          id: block.id,
          path: block.path,
          source: block.source,
          addonData: block.addonData,
          groupId: block.groupId,
          x: block.transform.x,
          y: block.transform.y,
          layoutWidthPt: block.transform.layoutWidthPt,
          scale: block.transform.scale,
          rotation: block.transform.rotation,
          measuredWidthPt: block.result?.widthPt ?? measured?.measuredWidthPt ?? block.transform.layoutWidthPt,
          measuredHeightPt: block.result?.heightPt ?? measured?.measuredHeightPt ?? 48,
          zIndex: block.zIndex,
          readingOrder: block.readingOrder,
        };
      }),
      pageTypst: pageTypst
        ? {
            id: pageTypst.id,
            path: pageTypst.path,
            source: pageTypst.source,
            zIndex: pageTypst.zIndex,
            readingOrder: pageTypst.readingOrder,
          }
        : null,
      images,
      shapes,
      copiedGroups,
      groupEdits: env.selection.groupEdits,
      sharedStyle: manifest.sharedStylePath
        ? { path: manifest.sharedStylePath, source: sharedStyleSource }
        : null,
      mixedGroup: env.selection.mixedGroup,
      groupedStrokeIds: env.selection.groupedStrokeIds,
      now,
    });
  }

  function snapshotWithReusedStrokes(snapshot: NotebookSnapshot, previous: Stroke[]): NotebookSnapshot {
    if (!previous.length) return snapshot;
    const reused = reuseStrokeObjects(strokesFromSnapshot(snapshot), previous);
    let offset = 0;
    const inkLayers = snapshot.inkLayers.map(layer => {
      const end = offset + layer.strokes.length;
      const strokes = reused.slice(offset, end);
      offset = end;
      return { ...layer, strokes };
    });
    return { ...snapshot, inkLayers };
  }

  function applySnapshot(incoming: NotebookSnapshot) {
    copiedGroups = [];
    env.selection.endMixedTransform(true);
    env.selection.exitGroup();
    env.selection.groupEdits = new Map();
    pageSession += 1;
    if (activeSnapshot) notePageSaved(activeSnapshot, incoming);
    const previousEntry = pageEntries.find(entry => entry.id === incoming.page.id);
    const previousStrokes = incoming.page.id === activePageId ? strokes : previousEntry ? neighborStrokesFor(previousEntry) : [];
    // The save baseline and the renderer must share the same stroke objects.
    const snapshot = snapshotWithReusedStrokes(incoming, previousStrokes);
    env.selection.lassoObjectIds = [];
    // Whatever was scheduled describes the page being replaced, so it must not fire against the
    // one arriving.
    inkCommitTimer.cancel();
    inkPending = false;
    if (typstCommitTimer) clearTimeout(typstCommitTimer);
    typstCommitTimer = undefined;
    typstDirty = false;
    revokeImageUrl();
    notebookManifest = snapshot.manifest;
    notebookTitle = snapshot.manifest.title || notebookTitle;
    const style = snapshot.manifest.sharedStylePath
      ? snapshot.blocks.find((file) => file.path === snapshot.manifest.sharedStylePath)
      : undefined;
    sharedStyleSource = style
      ? new TextDecoder().decode(new Uint8Array(style.bytes))
      : "";
    activeSnapshot = snapshot;
    activePageId = snapshot.page.id;
    // The active page's state below is now the single source of truth for this page; drop the
    // copy it carried while it was a neighbour so the two can never disagree.
    dropNeighborStrokes(snapshot.page.id);
    const activeInk = snapshot.page.inkLayers[0];
    activeInkLayerId = activeInk?.id ?? `${activePageId}-ink-001`;
    activeInkLayerPath = activeInk?.path ?? `ink/${activePageId}-layer-001.ink`;
    // Carried through so `buildSnapshot` can put them back. It used to write a hardcoded white
    // A4 page, which meant the first stroke on a template erased the paper it was drawn on and
    // flattened any page that was not A4.
    activeBackground = snapshot.page.background;
    // Only the frame takes the measured height; the active snapshot stays as stored, because a
    // calculation page commits it unchanged.
    activeGeometry = withMeasuredHeight(snapshot).page.geometry;
    const previousPages = new Map(pageEntries.map((entry) => [entry.id, entry]));
    pageEntries = snapshot.manifest.pages.map((page) => ({
      ...page,
      geometry: measuredCalculationHeights.has(page.id)
        ? { ...page.geometry, heightPt: measuredCalculationHeights.get(page.id)! }
        : page.geometry,
      snapshot:
        page.id === snapshot.page.id
          ? snapshot
          : previousPages.get(page.id)?.snapshot ?? null,
    }));
    // A structural change (move, duplicate, delete, add) clears the loaded neighbours first. Their
    // page elements stay mounted, so the visibility observer never fires again and they would sit
    // on "Loading page…" until scrolled away and back. Reload whatever is already near the view.
    for (const pageId of nearPageIds) {
      if (pageId !== snapshot.page.id && !pageEntries.find((entry) => entry.id === pageId)?.snapshot) {
        void ensurePageLoaded(pageId, true);
      }
    }
    revision = snapshot.page.revision;
    createdAt = snapshot.manifest.createdAt;
    strokes = strokesFromSnapshot(snapshot);
    env.selection.lassoObjectIds = [];
    env.selection.selectedStrokeIds = [];
    shapes = shapeViewsFromSnapshot(snapshot);
    env.selection.selectedShapeId = null;
    env.selection.editingShapeId = null;

    typstBlocks = blockViewsFromSnapshot(snapshot).map(({ x, y, layoutWidthPt, scale, rotation, ...block }) => ({
      ...block, transform: { x, y, layoutWidthPt, scale, rotation }, result: null,
    }));
    const storedPageTypst = pageTypstViewFromSnapshot(snapshot);
    pageTypst = storedPageTypst ? { ...storedPageTypst, result: null } : null;

    // A movable block stays pinned when the writer scrolls away. Page text is different: it is
    // the current page's writing surface, so an already-open Page text editor follows page focus.
    // Keeping the flag true when there is no surface lets the next page retarget automatically
    // and gives this page the dedicated "Write Page text" empty state.
    env.followPageText(pageTypst?.id ?? null);

    const inkGroup = snapshot.page.objects.find(
      (object): object is Extract<PageObject, { type: "ink_group" }> =>
        object.type === "ink_group",
    );
    const group = inkGroup
      ? snapshot.page.objects.find(
          (object): object is Extract<PageObject, { type: "group" }> =>
            object.type === "group" &&
            object.childIds.length === 2 &&
            object.childIds.includes(inkGroup.id) &&
            inkGroup.groupId === object.id,
        )
      : undefined;
    const groupedTypstId = group?.childIds.find((id) =>
      snapshot.page.objects.some(
        (object) =>
          object.type === "typst" &&
          object.id === id &&
          object.groupId === group.id,
      ),
    );
    env.selection.mixedGroup =
      inkGroup && group && groupedTypstId
        ? {
            inkGroupId: inkGroup.id,
            groupId: group.id,
            typstId: groupedTypstId,
            active: true,
          }
        : null;
    env.selection.groupedStrokeIds = env.selection.mixedGroup ? inkGroup!.strokeIds : [];
    if (env.selection.mixedGroup && inkGroup) {
      const layer = snapshot.page.inkLayers.find(layer => layer.id === inkGroup.inkLayerId);
      if (layer) { activeInkLayerId = layer.id; activeInkLayerPath = layer.path; }
    }

    images = imageViewsFromSnapshot(snapshot, new AssetUrlCache());
    env.selection.selectedImageId = null;
    env.selection.selectedTypstId = null;
  }

  async function ensurePageLoaded(pageId: string, prefetch = false) {
    const entry = pageEntries.find((page) => page.id === pageId);
    if (!entry || entry.snapshot) return entry?.snapshot ?? null;
    const requestRoot = root;
    const requestGeneration = notebookGeneration;
    const loadGeneration = pageLoadGeneration;
    try {
      const snapshot = await loadPage(requestRoot, loadGeneration, pageId);
      if (requestRoot !== root || requestGeneration !== notebookGeneration || loadGeneration !== pageLoadGeneration) return null;
      if (prefetch && !pagesToRetain().has(pageId)) return null;
      const current = pageEntries.find((page) => page.id === pageId);
      if (!current) return null;
      if (!current.snapshot) replacePageSnapshot(pageId, snapshot);
      scheduleResidency();
      return current.snapshot ?? snapshot;
    } catch (error) {
      if (requestRoot !== root || requestGeneration !== notebookGeneration || loadGeneration !== pageLoadGeneration) return null;
      status = notice("workspace.couldNotLoadPage", { "value1": env.message(error) });
      return null;
    }
  }

  function resetPageEntries() {
    pageLoadGeneration += 1;
    pageEntries = [];
  }

  function replacePageSnapshot(pageId: string, snapshot: NotebookSnapshot | null) {
    const previous = pageEntries.find((entry) => entry.id === pageId)?.snapshot;
    if (previous && snapshot) notePageSaved(previous, snapshot);
    const next = snapshot && withMeasuredHeight(snapshot);
    pageEntries = pageEntries.map((entry) => entry.id === pageId ? { ...entry, snapshot: next } : entry);
  }

  function withMeasuredHeight(snapshot: NotebookSnapshot): NotebookSnapshot {
    const heightPt = snapshot.page.calculation ? measuredCalculationHeights.get(snapshot.page.id) : undefined;
    if (heightPt === undefined || snapshot.page.geometry.heightPt === heightPt) return snapshot;
    return { ...snapshot, page: { ...snapshot.page, geometry: { ...snapshot.page.geometry, heightPt } } };
  }

  /** A new revision of a loaded page means it saved; loading or evicting it is not a change. */
  function notePageSaved(previous: NotebookSnapshot, next: NotebookSnapshot) {
    if (previous.page.id !== next.page.id || previous.page.revision === next.page.revision) return;
    pageSaves = { ...pageSaves, [next.page.id]: (pageSaves[next.page.id] ?? 0) + 1 };
  }

  function dropNeighborStrokes(pageId: string) {
    const next = { ...neighborStrokes };
    delete next[pageId];
    neighborStrokes = next;
  }

  function scheduleResidency() {
    if (disposed) return;
    if (!residencyFrame) residencyFrame = requestAnimationFrame(() => {
      residencyFrame = 0;
      void evictDistantPages();
    });
  }

  function observePage(node: HTMLElement, pageId: string, viewport = env.pageViewport, onVisibility?: () => void) {
    // One loose observer preloads neighbors well before they enter view.
    const preload = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          markNear(node, pageId, true);
          const index = pageEntries.findIndex((page) => page.id === pageId);
          for (const page of pageEntries.slice(Math.max(0, index - 1), index + 2)) {
            void ensurePageLoaded(page.id, true);
          }
        } else {
          markNear(node, pageId, false);
        }
        scheduleResidency();
      },
      { root: viewport, rootMargin: "100% 0px" },
    );
    // A second, tight observer tracks how much of each page is actually visible so the most
    // centered page can take edit focus — this is what makes undo, New Typst, and paste act on
    // the page you are looking at rather than a page pinned at open.
    const focus = new IntersectionObserver(
      () => {
        onVisibility?.();
        if (viewport === env.pageViewport) scheduleFocus();
      },
      { root: viewport, threshold: [0, 0.25, 0.5, 0.75, 1] },
    );
    preload.observe(node);
    focus.observe(node);
    return {
      destroy: () => {
        preload.disconnect();
        focus.disconnect();
        markNear(node, pageId, false);
        scheduleResidency();
      },
    };
  }

  function centerPage(viewport: HTMLElement) {
      return pageAtViewportCenter(
        [...visibleNodes].filter(([node]) => viewport.contains(node)).map(([node, id]) => ({ id, bounds: node.getBoundingClientRect() })),
        viewport.getBoundingClientRect(),
      );
  }

  function scheduleFocus(delay = 150) {
    if (disposed) return;
    if (focusTimer) clearTimeout(focusTimer);
    focusTimer = setTimeout(() => {
      if (env.navigation.automaticPageFocusLocked || env.navigation.pinchStart) return;
      const still = performance.now() - lastScrollAt;
      if (env.navigation.panFrom || env.navigation.touchPanStart || env.navigation.touchInertiaFrame || env.navigation.pagePointers.size > 0 || still < FOCUS_SETTLE_MS) {
        scheduleFocus(Math.max(FOCUS_SETTLE_MS - still, 50));
        return;
      }
      if (!env.pageViewport || typingOnActivePage()) return;
      const bestId = centerPage(env.pageViewport);
      if (bestId && bestId !== activePageId) {
        if (activating || busy || pendingTransactions > 0) scheduleFocus();
        else void activatePage(bestId, true);
      }
    }, delay);
  }

  /**
   * A caret in an editor on the active page (a Python cell, a title being renamed) pins that
   * page: scrolling away to look something up must not take the editor away mid-sentence.
   * Clicking anywhere else moves the focus, and the focusout that follows lets focus catch up.
   */
  function typingOnActivePage() {
    const focused = globalThis.document?.activeElement;
    if (!(focused instanceof HTMLElement)) return false;
    if (!focused.isContentEditable && !(focused instanceof HTMLTextAreaElement) && !(focused instanceof HTMLInputElement)) return false;
    if (env.pageViewport?.querySelector(".active-page")?.contains(focused)) return true;
    return Boolean(activeSnapshot?.page.calculation && focused.closest(".side-editor"));
  }

  async function activatePage(pageId: string, automatic = false, drawing?: { pointerId: number; current: () => boolean }) {
    if (!automatic && !drawing) env.navigation.lockPageFocus();
    if (
      !env.tauriAvailable ||
      disposed ||
      pageId === activePageId ||
      activating ||
      busy ||
      pendingTransactions > 0 ||
      env.paletteDragging ||
      transactionFailed
    ) {
      return;
    }
    activating = true;
    const outgoing = activePageId;
    const requestRoot = root;
    const generation = notebookGeneration;
    const loadGeneration = pageLoadGeneration;
    const current = () => requestRoot === root && generation === notebookGeneration && loadGeneration === pageLoadGeneration;
    let retry = false;
    try {
      if (!((await env.flushCalculations?.() ?? true))) return;
      // Land every pending edit on the outgoing page, then flush the incoming page's neighbor
      // renderer, so focus_page reads a current revision instead of racing a debounced commit.
      flushInkCommit();
      flushTypstCommit();
      // Writing continues while Rust reads the pages. Anything edited from here on is not in the
      // snapshot focus_page returns, and applying that snapshot would discard it, so the switch
      // backs off and tries again once the edit has saved.
      const editsAtStart = editVersion;
      await transactionQueue;
      if (transactionFailed || !current()) return;
      await flushNeighbor(pageId);
      if (transactionFailed || !current()) return;

      // Refresh the outgoing page's cached bundle so it renders its just-committed state once it
      // becomes a neighbor rather than the stale bundle it was activated with.
      const outgoingEntry = pageEntries.find((page) => page.id === outgoing);
      if (outgoingEntry) {
        try {
          const snapshot = await openPage(requestRoot, outgoing);
          if (!current()) return;
          replacePageSnapshot(outgoing, snapshotWithReusedStrokes(snapshot, strokes));
          // It renders as a neighbour from here on, so let it derive from the fresh bundle.
          dropNeighborStrokes(outgoing);
        } catch {
          // A neighbor that fails to reload simply shows a loading state; it is not fatal.
        }
      }

      const result = await focusPage(requestRoot, pageId);
      if (!current()) return;
      if (editVersion !== editsAtStart) {
        retry = true;
        return;
      }
      // A new contact or scroll may begin while Rust reads the page. Never retarget that gesture.
      // A drawing that requested its own page can continue on that same keyed surface.
      // Pointer IDs can be reused, so require the original gesture as well as the page.
      const pointers = env.navigation.pagePointers;
      const ownDrawing = drawing && drawing.current() && pointers.size === 1 && pointers.get(drawing.pointerId) === pageId;
      if ((pointers.size && !ownDrawing) || env.navigation.panFrom || env.navigation.touchPanStart || env.navigation.pinchStart || env.navigation.touchInertiaFrame ||
        (automatic && (env.navigation.automaticPageFocusLocked || typingOnActivePage() || performance.now() - lastScrollAt < FOCUS_SETTLE_MS))) {
        scheduleFocus();
        return;
      }
      if (drawing) env.navigation.lockPageFocus();
      applySnapshot(result.snapshot);
      void recordNotebookPage(root, pageId).catch(() => {});
      canUndo = result.canUndo;
      canRedo = result.canRedo;
      await evictDistantPages();
      status = notice("workspace.editingPage", { "value1": activePageNumber() });
    } catch (error) {
      if (current()) status = notice("workspace.couldNotSwitchToThatPage", { "value1": env.message(error) });
    } finally {
      activating = false;
      if (retry) {
        if (automatic || drawing) scheduleFocus(FOCUS_SETTLE_MS);
        else focusRetryTimer = setTimeout(() => {
          if (generation === notebookGeneration) void activatePage(pageId);
        }, FOCUS_SETTLE_MS);
      }
    }
  }

  function updateLoadedPage(pageId: string, snapshot: NotebookSnapshot) {
    replacePageSnapshot(pageId, snapshot);
    notebookManifest = snapshot.manifest;
    recordNotebookAction(pageId);
  }

  function assetUrls(pageId: string): AssetUrlCache {
    let urls = neighborUrls.get(pageId);
    if (!urls) {
      urls = new AssetUrlCache();
      neighborUrls.set(pageId, urls);
    }
    return urls;
  }

  /// Strokes a non-active page currently shows: local edits while the writer is drawing on it,
  /// otherwise whatever its last loaded bundle holds.
  function neighborStrokesFor(entry: PageEntry): Stroke[] {
    const local = neighborStrokes[entry.id];
    if (local) return local;
    return entry.snapshot ? strokesFromSnapshot(entry.snapshot) : [];
  }

  function neighborCommitter(pageId: string): InkCommitter {
    let committer = neighborCommitters.get(pageId);
    if (committer) return committer;
    const requestRoot = root;
    const generation = notebookGeneration;
    committer = createInkCommitter({
      save: async (strokes, label) => {
        if (root !== requestRoot || notebookGeneration !== generation || transactionFailed) return;
        // A page list reload drops loaded bundles; reload this one instead of dropping the ink.
        const loaded = pageEntries.find((page) => page.id === pageId)?.snapshot ?? await ensurePageLoaded(pageId);
        const entry = loaded && root === requestRoot && notebookGeneration === generation
          ? pageEntries.find((page) => page.id === pageId)
          : undefined;
        if (!entry?.snapshot) {
          pendingNeighborPages = new Set(
            [...pendingNeighborPages].filter((id) => id !== pageId),
          );
          if (root === requestRoot && notebookGeneration === generation) {
            status = notice("workspace.wasNotSavedThatPageIsNo", { "label": label });
          }
          return;
        }
        const drawingLayerId = entry.snapshot.inkLayers[0]?.id ?? `${pageId}-ink-001`;
        const references = entry.snapshot.page.inkLayers.length ? entry.snapshot.page.inkLayers
          : [{ id: drawingLayerId, path: `ink/${pageId}-layer-001.ink` }];
        const originalLayers = entry.snapshot.inkLayers.length ? entry.snapshot.inkLayers
          : [{ id: drawingLayerId, pageId, schemaVersion: entry.snapshot.page.schemaVersion, strokes: [] }];
        const inkLayers = inkLayersWithStrokes(originalLayers, strokes, drawingLayerId);
        const number =
          (notebookManifest?.pages.findIndex((page) => page.id === pageId) ?? 0) + 1;
        try {
          // Originals already exist on disk; a commit references them by path.
          const result = await commitNotebook(requestRoot, {
            ...entry.snapshot,
            page: { ...entry.snapshot.page, inkLayers: references },
            assets: [],
            inkLayers,
          }, entry.snapshot);
          if (root !== requestRoot || notebookGeneration !== generation) return;
          updateLoadedPage(pageId, result.snapshot);
          if (neighborStrokes[pageId] === strokes) {
            neighborStrokes = { ...neighborStrokes, [pageId]: strokesFromSnapshot(result.snapshot) };
          }
          status = notice("workspace.onPage", { "label": label, "number": number });
        } catch (error) {
          reportCommitFailure(notice("workspace.onPage", { "label": label, "number": number }), error);
          rememberRetry(() => commitNeighborInk(pageId, neighborStrokes[pageId] ?? strokes, label));
        } finally {
          if (!transactionFailed && !committer?.pending()) {
            pendingNeighborPages = new Set(
              [...pendingNeighborPages].filter((id) => id !== pageId),
            );
          }
          scheduleResidency();
        }
      },
    });
    neighborCommitters.set(pageId, committer);
    return committer;
  }

  /** Refresh the first-page shelf cover on entry and close, without blocking notebook entry. */
  async function writeCover() {
    if (!env.tauriAvailable || !root) return;
    const coverRoot = root;
    const generation = notebookGeneration;
    if (!notebookManifest?.pages[0]) return;
    try {
      const png = await notebookCover(coverRoot, env.settings.pageTextBaselineGrid);
      if (!png || coverRoot !== root || generation !== notebookGeneration) return;
      await writeNotebookCover(coverRoot, png);
      coverRevision += 1;
    } catch {
      // A cover is a nicety. A notebook that saved correctly must never report a failure
      // because its thumbnail could not be drawn.
    }
  }

  function commitNeighborInk(pageId: string, strokes: Stroke[], label: UiText) {
    editVersion += 1;
    editGeneration += 1;
    neighborStrokes = { ...neighborStrokes, [pageId]: strokes };
    const committer = neighborCommitter(pageId);
    pendingNeighborPages = new Set(pendingNeighborPages).add(pageId);
    committer.commit(strokes, label);
  }

  async function compileNeighborTypst(pageId: string, blockId: string, request: TypstCompileRequest) {
    const requestRoot = root, requestGeneration = notebookGeneration;
    const result = await env.previews.compile({ root: requestRoot, pageId, blockId,
      current: () => root === requestRoot && notebookGeneration === requestGeneration && !!pageEntries.find(page => page.id === pageId)?.snapshot }, request, false);
    if (result) neighborResults = { ...neighborResults, [pageId]: { ...neighborResults[pageId], [blockId]: result } };
  }

  /// Land a non-active page's debounced ink before it is promoted to the active editor, so
  /// focus_page reads a current revision instead of racing the pending commit.
  function flushNeighbor(pageId: string): Promise<void> {
    return neighborCommitters.get(pageId)?.flush() ?? Promise.resolve();
  }

  async function releaseNeighbor(pageId: string): Promise<boolean> {
    const generation = notebookGeneration;
    const loadGeneration = pageLoadGeneration;
    await flushNeighbor(pageId);
    if (transactionFailed || generation !== notebookGeneration || loadGeneration !== pageLoadGeneration || pagesToRetain().has(pageId)) return false;
    neighborUrls.get(pageId)?.dispose();
    neighborUrls.delete(pageId);
    neighborCommitters.get(pageId)?.dispose();
    neighborCommitters.delete(pageId);
    dropNeighborStrokes(pageId);
    const results = { ...neighborResults };
    delete results[pageId];
    neighborResults = results;
    replacePageSnapshot(pageId, null);
    return true;
  }

  function pagesToRetain() {
    const keep = retainedPageIds(pageEntries.map((page) => page.id), nearPageIds, activePageId);
    for (const id of env.navigation.pagePointers.values()) keep.add(id);
    for (const id of pendingNeighborPages) keep.add(id);
    return keep;
  }

  /// Viewport residency must not wait for edit focus, which is deferred throughout a pan.
  async function evictDistantPages() {
    const generation = notebookGeneration;
    const loadGeneration = pageLoadGeneration;
    const keep = pagesToRetain();
    for (const entry of pageEntries) {
      if (generation !== notebookGeneration || loadGeneration !== pageLoadGeneration) return;
      if (!keep.has(entry.id) && entry.snapshot) {
        await releaseNeighbor(entry.id);
      }
    }
  }

  /**
   * Run an operation whose reply replaces the active page wholesale (structure changes, history,
   * recovery, reopen). `applySnapshot` discards whatever the page holds locally, so page input is
   * locked from the save that precedes the operation until its reply has landed: a touch in that
   * window visibly does nothing instead of drawing ink that silently disappears.
   */
  async function replacingPage<T>(work: () => Promise<T>): Promise<T> {
    replacingPageCount += 1;
    try {
      return await work();
    } finally {
      replacingPageCount -= 1;
    }
  }

  async function duplicateActivePage() {
    env.moreOpen = false;
    if (!env.tauriAvailable) return;
    await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        const result = await duplicatePage(root, activePageId, new Date().toISOString());
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(result.snapshot.page.id);
        status = notice("workspace.duplicatedIntoPage", { "value1": activePageNumber() });
      } catch (error) {
        status = notice("workspace.couldNotDuplicateThePage", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  /** The page number a pending delete asks about; null while nothing is being asked. */
  let confirmingPageDelete = $state<number | null>(null);

  async function deleteActivePage() {
    env.moreOpen = false;
    if (!env.tauriAvailable || !(await persist())) return;
    confirmingPageDelete = activePageNumber();
  }

  async function confirmDeleteActivePage() {
    const deletedNumber = confirmingPageDelete;
    confirmingPageDelete = null;
    await replacingPage(async () => {
      // Edits made while the question was open belong to the page's history too, so undoing the
      // delete brings them back.
      if (!(await persist())) return;
      busy = true;
      try {
        const result = await deletePage(root, activePageId, new Date().toISOString());
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(result.snapshot.page.id);
        status = notice("workspace.deletedPage", { "deletedNumber": deletedNumber });
      } catch (error) {
        status = notice("workspace.couldNotDeleteThePage", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  /**
   * Empty the page without removing it.
   *
   * A page always carries at least one Typst block — `buildSnapshot` groups against
   * `MAIN_TYPST_ID` and the reading order references it — so clearing resets that block to empty
   * rather than deleting every object. Removing it outright would produce a snapshot the storage
   * layer rejects.
   *
   * This goes through the ordinary commit path, so it lands in history and undo covers it. That
   * is the whole reason there is no trash: the recovery mechanism already exists.
   */
  function clearActivePage() {
    env.moreOpen = false;
    if (!pageOpen) return;
    typstBlocks = [
      {
        id: MAIN_TYPST_ID,
        path: BLOCK_PATH,
        source: "",
        transform: { x: 96, y: 120, layoutWidthPt: 230, scale: 1 },
        result: null,
        zIndex: 1,
        readingOrder: 0,
      },
    ];
    pageTypst = null;
    strokes = [];
    shapes = [];
    env.selection.exitGroup();
    env.selection.lassoObjectIds = [];
    env.selection.selectedStrokeIds = [];
    env.selection.groupedStrokeIds = [];
    revokeImageUrl();
    images = [];
    activeSnapshot = activeSnapshot
      ? {
          ...activeSnapshot,
          page: { ...activeSnapshot.page, objects: [], readingOrder: [] },
          blocks: [],
        }
      : null;
    env.selection.selectedTypstId = null;
    env.selection.selectedImageId = null;
    env.selection.selectedShapeId = null;
    env.selection.editingShapeId = null;
    env.selection.mixedGroup = null;
    queueCommit(notice("workspace.clearedPage"));
  }

  /** Jump straight to a page number, one-based as the writer sees it. */
  async function goToPageNumber(number: number) {
    const pages = notebookManifest?.pages ?? [];
    const target = pages[number - 1];
    if (target && target.id !== activePageId) await activatePage(target.id);
  }

  const pageCount = $derived(notebookManifest?.pages.length ?? 1);

  const pageNumber = $derived(
    (notebookManifest?.pages.findIndex((page) => page.id === activePageId) ?? 0) + 1,
  );

  async function moveActivePage(direction: -1 | 1) {
    env.moreOpen = false;
    const manifest = notebookManifest;
    if (busy || !env.tauriAvailable || !manifest) return;
    const order = manifest.pages.map((page) => page.id);
    const index = order.indexOf(activePageId);
    const target = index + direction;
    if (index < 0 || target < 0 || target >= order.length) return;
    [order[index], order[target]] = [order[target], order[index]];
    busy = true;
    await replacingPage(async () => {
      try {
        if (!(await persist())) return;
        const result = await reorderPages(
          root,
          order,
          new Date().toISOString(),
          activePageId,
        );
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(activePageId);
        status = notice("workspace.movedPageToPosition", { "value1": target + 1 });
      } catch (error) {
        status = notice("workspace.couldNotReorderPages", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  /** Put the pages in `order`, a permutation of the current ones, as one undoable step. */
  async function reorderTo(order: string[]) {
    const manifest = notebookManifest;
    if (busy || !env.tauriAvailable || !manifest) return;
    if (order.every((id, index) => manifest.pages[index]?.id === id)) return;
    busy = true;
    await replacingPage(async () => {
      try {
        if (!(await persist())) return;
        const result = await reorderPages(root, order, new Date().toISOString(), activePageId);
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(activePageId);
        status = notice("workspace.reorderedPages");
      } catch (error) {
        status = notice("workspace.couldNotReorderPages", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  /** Remove several pages in one undoable step. A notebook always keeps at least one page. */
  async function deletePages(ids: string[]) {
    const manifest = notebookManifest;
    if (busy || !env.tauriAvailable || !manifest || ids.length === 0) return;
    if (ids.length >= manifest.pages.length) return;
    await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        const result = await deletePagesIpc(root, ids, new Date().toISOString(), activePageId);
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(result.snapshot.page.id);
        status = notice("counts.deletedPages", { count: ids.length });
      } catch (error) {
        status = notice("workspace.couldNotDeleteThePage", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  async function navigateToHelperSource(pageId: string, objectId?: string) {
    if (!pageEntries.some(page => page.id === pageId)) return;
    const sourceRoot = root;
    await ensurePageLoaded(pageId);
    if (sourceRoot !== root) return;
    await activatePage(pageId);
    if (sourceRoot !== root || activePageId !== pageId) return;
    scrollToPage(pageId);
    if (!objectId) return;
    await tick();
    const element = env.pageViewport?.querySelector(
      `[data-page-id="${CSS.escape(pageId)}"] [data-object-id="${CSS.escape(objectId)}"]`,
    );
    if (!element) return;
    env.navigation.lockPageFocus();
    element.scrollIntoView({ block: "center", inline: "center", behavior: env.settings.reducedMotion ? "auto" : "smooth" });
    element.animate([{ outline: "3px solid Highlight" }, { outline: "3px solid Highlight" }], 1600);
  }

  async function navigateToSearchHit(hit: SearchHit) {
    const entry = pageEntries.find((page) => page.id === hit.pageId);
    if (!entry) return;
    await ensurePageLoaded(hit.pageId);
    scrollToPage(hit.pageId);
    await activatePage(hit.pageId);
    if (activePageId === hit.pageId) {
      env.selection.selectedTypstId = typstBlocks.some((block) => block.id === hit.objectId)
        ? hit.objectId
        : null;
      env.selection.selectedImageId = null;
      env.selection.selectedShapeId = null;
      env.selection.editingShapeId = null;
      status = notice("workspace.foundOnPage", { "pageNumber": hit.pageNumber });
    }
    if (!hit.pdf) return;
    // The match itself, which on a zoomed-in page can be far from the page's centre.
    await tick();
    const mark = env.pageViewport?.querySelector(`[data-page-id="${hit.pageId}"] [data-search-active]`);
    if (!mark) return;
    env.navigation.lockPageFocus();
    mark.scrollIntoView({
      behavior: env.settings.reducedMotion ? "auto" : "smooth",
      block: "center",
      inline: "center",
    });
  }

  async function restoreRecovery(fileName: string) {
    recoveryBusy = true;
    await replacingPage(async () => {
      try {
        // Pending edits land first, so restoring replaces confirmed state that undo can return to.
        // A save blocked by unresolved recovery is exactly what restoring resolves; skip it then.
        if (env.tauriAvailable && activeSnapshot && !transactionFailed && !(await persist())) return;
        const result = await restoreRecoveryCandidate(root, fileName);
        editGeneration += 1;
        resetPageEntries();
        applySnapshot(result.snapshot);
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        // The restored state replaces the refused edit, so saving resumes without a retry.
        if (recoveryBlock) {
          recoveryBlock = null;
          transactionFailed = false;
        }
        const reference = result.snapshot.page.calculation;
        if (reference) {
          notebookUndoOrder = notebookUndoOrder.filter(action => action.kind !== "calculation" || action.calculationId !== reference.id);
          notebookUndoOrder.push({ kind: "calculation", pageId: result.snapshot.page.id, calculationId: reference.id });
          notebookRedoOrder = [];
        }
        status = notice("workspace.restoredRecoveredWorkOnPage", { "value1": activePageNumber() });
        recoveryCandidates = recoveryCandidates.filter(
          (candidate) => candidate.fileName !== fileName,
        );
        recoveryOpen = recoveryCandidates.length > 0;
      } catch (error) {
        status = notice("workspace.couldNotRestoreTheRecoveredWork", { "value1": env.message(error) });
      } finally {
        recoveryBusy = false;
      }
    });
  }

  async function discardRecovery(fileName: string) {
    recoveryBusy = true;
    try {
      await discardRecoveryCandidate(root, fileName);
      recoveryCandidates = recoveryCandidates.filter(
        (candidate) => candidate.fileName !== fileName,
      );
      recoveryOpen = recoveryCandidates.length > 0;
      status = notice("workspace.discardedTheRecoveredCopy");
      const block = recoveryBlock;
      if (block) {
        recoveryBlock = null;
        transactionFailed = false;
        block.retry?.();
      }
    } catch (error) {
      status = notice("workspace.couldNotDiscardTheRecoveredCopy", { "value1": env.message(error) });
    } finally {
      recoveryBusy = false;
    }
  }

  async function paperBefore(position: PagePosition) {
    const manifest = notebookManifest;
    if (!manifest) return null;
    const index = position.kind === "last" ? manifest.pages.length :
      manifest.pages.findIndex(page => page.id === position.pageId) + (position.kind === "after" ? 1 : 0);
    for (const page of manifest.pages.slice(0, index).reverse()) {
      const snapshot = page.id === activePageId ? buildSnapshot() : await openPage(root, page.id);
      if (snapshot.page.background.kind !== "pdf") return { background: snapshot.page.background, geometry: snapshot.page.geometry };
    }
    return manifest.defaultPage;
  }

  async function changeBackground(background: PageBackground) {
    if (busy || transactionFailed || !pageOpen || activeSnapshot?.page.calculation ||
        activeBackground.kind === "pdf" || background.kind === "pdf") return;
    await replacingPage(async () => {
      if (!(await persist())) return;
      activeBackground = background;
      queueCommit(notice("workspace.changedBackground"));
      await transactionQueue;
    });
  }

  /**
   * Add one page, or a run of them.
   *
   * A run is written one page at a time, each placed after the one before it rather than at the
   * original position: asking for three pages "before page 4" has to leave them in the order they
   * were asked for, not stacked in reverse. Each is its own transaction, so an interrupted run
   * leaves the pages it managed rather than nothing.
   */
  async function addPage(
    position: PagePosition,
    background: PageBackground | null = null,
    geometry: PageGeometry | null = null,
    count = 1,
  ) {
    env.moreOpen = false;
    await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        let at = position;
        let last = "";
        for (let made = 0; made < Math.max(1, count); made += 1) {
          const result = await createPage(
            root,
            new Date().toISOString(),
            at,
            background,
            geometry,
            activePageId,
          );
          resetPageEntries();
          applySnapshot(result.snapshot);
          recordStructureAction();
          last = result.snapshot.page.id;
          at = { kind: "after", pageId: last };
        }
        // Load whatever now sits above the last page so the scroll lands with context above it
        // rather than against the top of an otherwise empty run.
        const pages = notebookManifest?.pages ?? [];
        const index = pages.findIndex((page) => page.id === last);
        const above = index > 0 ? pages[index - 1] : undefined;
        if (above) await ensurePageLoaded(above.id);
        await tick();
        if (last) scrollToPage(last);
        status =
          count > 1 ? notice("workspace.addedPages", { "count": count }) : notice("workspace.addedPage", { "value1": activePageNumber() });
      } catch (error) {
        status = notice("workspace.couldNotAddPage", { "value1": env.message(error) });
      } finally {
        busy = false;
      }
    });
  }

  function calculationHeight(pageId: string, heightPt: number, originRoot = root) {
    if (originRoot !== root) return;
    const entry = pageEntries.find(entry => entry.id === pageId);
    measuredCalculationHeights.set(pageId, heightPt);
    // The active page and its entry can disagree while a fresh snapshot is being installed, so
    // both must already hold this height before there is nothing to do.
    const same = (value: number | undefined) => value !== undefined && Math.abs(value - heightPt) < 0.01;
    if ((pageId !== activePageId || same(activeGeometry.heightPt)) && (!entry || same(entry.snapshot?.page.geometry.heightPt ?? entry.geometry.heightPt))) return;
    const anchor = env.pageViewport?.querySelector<HTMLElement>("[data-calculation-cell].selected");
    const top = anchor?.getBoundingClientRect().top;
    if (pageId === activePageId) activeGeometry = { ...activeGeometry, heightPt };
    pageEntries = pageEntries.map(entry => entry.id !== pageId ? entry : {
      ...entry, geometry: { ...entry.geometry, heightPt }, snapshot: entry.snapshot ? {
        ...entry.snapshot, page: { ...entry.snapshot.page, geometry: { ...entry.snapshot.page.geometry, heightPt } },
      } : null,
    });
    if (anchor && top !== undefined) void tick().then(() => {
      if (env.pageViewport && anchor.isConnected) env.pageViewport.scrollTop += anchor.getBoundingClientRect().top - top;
    });
  }

  async function addCalculation(position: PagePosition, continuation = false) {
    env.moreOpen = false;
    await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        const result = await createCalculationPage(root, activePageId, position,
          translate(continuation ? "calculation.nextPart" : "calculation.newTitle"), continuation ? activePageId : null);
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction(continuation ? result.snapshot.page.calculation?.id : undefined);
        await tick();
        scrollToPage(result.snapshot.page.id);
      } catch (error) {
        status = notice("calculation.failed", { detail: env.message(error) });
      } finally { busy = false; }
    });
  }

  function calculationSaved(pageId: string, document: import("../ipc/calculation").CalculationDocument,
    action: "change" | "undo" | "redo" | "observe" = "change", originRoot = root) {
    if (originRoot !== root) return;
    const bytes = Array.from(new TextEncoder().encode(JSON.stringify(document)));
    const update = (snapshot: NotebookSnapshot): NotebookSnapshot => snapshot.page.calculation?.id === document.metadata.goodtype.id
      ? { ...snapshot, calculations: [{ path: snapshot.page.calculation.sourcePath, bytes }] } : snapshot;
    if (activeSnapshot) activeSnapshot = update(activeSnapshot);
    pageEntries = pageEntries.map(entry => entry.snapshot ? { ...entry, snapshot: update(entry.snapshot) } : entry);
    if (action === "observe") return;
    const change = { kind: "calculation" as const, pageId, calculationId: document.metadata.goodtype.id };
    if (action === "change") {
      notebookUndoOrder = [...notebookUndoOrder, change];
      notebookRedoOrder = [];
    } else {
      const from = action === "undo" ? notebookUndoOrder : notebookRedoOrder;
      let index = -1;
      for (let at = from.length - 1; at >= 0; at -= 1) {
        const item = from[at];
        if (item.kind === "calculation" && item.calculationId === change.calculationId) { index = at; break; }
      }
      if (index >= 0) from.splice(index, 1);
      if (action === "undo") notebookRedoOrder = [...notebookRedoOrder, change];
      else notebookUndoOrder = [...notebookUndoOrder, change];
    }

  }

  async function importCalculation(position: PagePosition) {
    env.moreOpen = false;
    await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        const result = await importCalculationNotebook(root, activePageId, position, translate("calculation.newTitle"));
        if (!result) return;
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        await tick();
        scrollToPage(result.snapshot.page.id);
      } catch (error) { status = notice("calculation.importFailed", { detail: env.message(error) }); }
      finally { busy = false; }
    });
  }

  /** `replacing` names a page the PDF takes the place of: a new notebook's blank first page. */
  /** `pageList` picks PDF pages in print-dialog form ("1-3, 7"); empty or absent takes them all. */
  async function importPdf(position: PagePosition, replacing?: string, pageList?: string, referencePath?: string, handoffProposalId?: string) {
    env.moreOpen = false;
    if (!env.tauriAvailable) return;
    return await replacingPage(async () => {
      if (!(await persist())) return;
      busy = true;
      try {
        const sourcePath = referencePath ?? await withPdfPassword(
          () => pickPdfReference(root),
          password => unlockPdfReference(root, password),
        );
        if (!sourcePath) {
          // Also forgets a PDF whose password prompt was cancelled.
          if (sourcePath === undefined) await unlockPdfReference(root, null);
          if (replacing) status = notice("workspace.noPdfChosen");
          return;
        }
        status = notice("workspace.readingPDFPages");
        const every = await pdfPageGeometries(root, sourcePath).catch(error => {
          if (referencePath) throw new Error("handoff.pdfUnreadable");
          throw error;
        });
        const chosen = pageList?.trim() ? parsePageList(pageList, every.length) : undefined;
        if (chosen === null) {
          status = notice("counts.pdfHasPagesChangeList", { count: every.length });
          return;
        }
        const geometries = chosen ? chosen.map((number) => every[number - 1]!) : every;
        const result = await importPdfPages(
          root,
          new Date().toISOString(),
          position,
          sourcePath,
          geometries,
          activePageId,
          replacing,
          chosen,
          handoffProposalId,
        );
        resetPageEntries();
        applySnapshot(result.snapshot);
        recordStructureAction();
        const index = result.snapshot.manifest.pages.findIndex(
          (page) => page.id === result.snapshot.page.id,
        );
        const above = index > 0 ? result.snapshot.manifest.pages[index - 1] : undefined;
        if (above) await ensurePageLoaded(above.id);
        await tick();
        scrollToPage(result.snapshot.page.id);
        status = notice("counts.importedPdf", { count: geometries.length });
        if (replacing) void writeCover();
        return true;
      } catch (error) {
        const detail = env.message(error);
        status = detail === "pdf.unlockFailed"
          ? notice("pdfPassword.unlockFailed")
          : notice("workspace.couldNotImportPDF", { "value1": detail });
        if (referencePath) throw error;
      } finally {
        busy = false;
      }
    });
  }

  function activePageNumber() {
    const index = notebookManifest?.pages.findIndex((page) => page.id === activePageId) ?? 0;
    return Math.max(0, index) + 1;
  }

  function updateTypstTransform(id: string, next: TypstTransform) {
    const previous = typstBlocks.find((block) => block.id === id)?.transform;
    if (!previous) return;
    if (env.selection.mixedGroup?.active && id === env.selection.mixedGroup.typstId && env.selection.groupedStrokeIds.length > 0) {
      let nextStrokes = strokes;
      const scaleRatio = next.scale / Math.max(previous.scale, 0.05);
      if (scaleRatio !== 1) {
        nextStrokes = scaleSelected(
          nextStrokes,
          env.selection.groupedStrokeIds,
          { x: previous.x, y: previous.y },
          scaleRatio,
        );
      }
      const delta = {
        x: next.x - previous.x,
        y: next.y - previous.y,
      };
      if (delta.x !== 0 || delta.y !== 0) {
        nextStrokes = moveSelected(nextStrokes, env.selection.groupedStrokeIds, delta);
      }
      strokes = nextStrokes;
    }
    typstBlocks = typstBlocks.map((block) =>
      block.id === id ? { ...block, transform: next } : block,
    );
    queueCommit(notice("workspace.updatedTypstBlock"));
  }

  function updateTypstSource(id: string, source: string) {
    if (pageTypst?.id === id) pageTypst = { ...pageTypst, source };
    else {
      typstBlocks = typstBlocks.map((block) =>
        block.id === id ? { ...block, source } : block,
      );
    }
    editVersion += 1;
    editGeneration += 1;
    typstDirty = true;
    if (typstCommitTimer) clearTimeout(typstCommitTimer);
    typstCommitTimer = setTimeout(flushTypstCommit, TYPST_SAVE_DEBOUNCE_MS);
  }

  function updateSharedStyle(source: string) {
    sharedStyleSource = source;
    editVersion += 1;
    editGeneration += 1;
    typstDirty = true;
    if (typstCommitTimer) clearTimeout(typstCommitTimer);
    typstCommitTimer = setTimeout(flushTypstCommit, TYPST_SAVE_DEBOUNCE_MS);
  }

  function addTypstBlock() {
    if (activeSnapshot?.page.calculation) return;
    insertTypstBlock("= New block\n\nType here", {
      x: 150 + (typstBlocks.length % 4) * 20,
      y: 220 + (typstBlocks.length % 6) * 28,
      layoutWidthPt: 230,
    });
    status = notice("workspace.createdANewTypstBlock");
    queueCommit(notice("workspace.createdTypstBlock"));
  }

  /**
   * A confirmed handwriting transcription (ADR 0040): an ordinary new block beside the ink. The
   * ink stays, so undoing this one commit returns the page exactly as it was.
   */
  async function insertHelperProposal(proposal: Proposal) {
    await acceptProposal(proposal, {
      current: () => ({root: root ?? "", pageId: activePageId}), persist,
      submit: async (captured) => {
        const requestRoot = root, pageId = captured.pageId, generation = notebookGeneration;
        if (!requestRoot) throw new Error("no_notebook");
        replacingPageCount += 1; pendingTransactions += 1;
        let failure: unknown;
        transactionQueue = transactionQueue.then(async () => {
          if (!requestRoot || root !== requestRoot || notebookGeneration !== generation || transactionFailed) { failure = new Error("wrong_page"); return; }
          try {
            if (captured.batch) {
              const result = await helperApplyBatch(requestRoot, activePageId, captured.id, captured.version, captured.batch.items.map(item => item.id));
              if (root !== requestRoot || notebookGeneration !== generation) return;
              resetPageEntries(); applySnapshot(result.snapshot); recordStructureAction();
              return;
            }
            if (captured.newPage) {
              const result = await helperCreatePage(requestRoot, captured.id, captured.version, captured.newPage.position);
              if (root !== requestRoot || notebookGeneration !== generation) return;
              if (result.calculation) calculationSaved(result.snapshot.page.id,result.calculation.document,"change",requestRoot);
              resetPageEntries(); applySnapshot(result.snapshot); if (!result.calculation) recordStructureAction();
              await tick(); scrollToPage(result.snapshot.page.id); return;
            }
            const target = await ensurePageLoaded(pageId);
            if (!target) throw new Error("wrong_page");
            validateProposalPlacement(captured, target.page.geometry);
            // Rust builds and checks the candidate from the committed page (ADR 0041).
            const result = await helperInsertProposal(requestRoot, pageId, captured.id, captured.version);
            if (root !== requestRoot || notebookGeneration !== generation) return;
            if (activePageId === pageId) applySnapshot(result.snapshot);
            else replacePageSnapshot(pageId, result.snapshot);
            if (activePageId === pageId) revision = result.snapshot.page.revision;
            if (pageId === activePageId || env.settings.undoScope === "notebook") {
              canUndo = result.canUndo; canRedo = result.canRedo;
            }
            recordNotebookAction(pageId); editGeneration += 1;
          } catch(error) { failure = error; }
        }).finally(() => { pendingTransactions -= 1; replacingPageCount -= 1; });
        await transactionQueue;
        if(failure) throw failure;
      },
    });
  }

  /**
   * Commit an addon proposal (ADR 0045) through the same ordered transaction as an AI insert.
   * Rust rebuilds and checks the candidate under the notebook lock; `direct` asks Rust to apply
   * without review, which it declines (returning false) unless both opt-ins still hold.
   */
  async function insertAddonProposal(review: AddonReview, direct: boolean): Promise<boolean> {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration, version = review.version;
    if (!requestRoot || review.root !== requestRoot || review.pageId !== pageId) throw new Error("wrong_page");
    if (!await persist()) throw new Error("flush_failed");
    replacingPageCount += 1; pendingTransactions += 1;
    let failure: unknown;
    let inserted = false;
    transactionQueue = transactionQueue.then(async () => {
      if (root !== requestRoot || activePageId !== pageId || notebookGeneration !== generation || transactionFailed) { failure = new Error("wrong_page"); return; }
      try {
        const result = await addonInsertProposal(requestRoot, pageId, review.id, version, direct);
        if (!result) return;
        inserted = true;
        if (root !== requestRoot || notebookGeneration !== generation) return;
        if (activePageId !== pageId) {
          // A direct apply landed after the writer left; say where, since no panel shows it.
          const pageNumber = (notebookManifest?.pages.findIndex((page) => page.id === pageId) ?? -1) + 1;
          status = notice("addonCommand.appliedElsewhere", { addon: addonText(review.addon, get(locale)), pageNumber: pageNumber || "?" });
          editGeneration += 1;
          return;
        }
        applySnapshot(result.snapshot);
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo; canRedo = result.canRedo;
        recordNotebookAction(pageId); editGeneration += 1;
        env.selection.updateInkSelection([]);
      } catch (error) { failure = error; }
    }).finally(() => { pendingTransactions -= 1; replacingPageCount -= 1; });
    await transactionQueue;
    if (failure) throw failure;
    return inserted;
  }

  async function applyAddonObjectAction(addonId: string, action: AddonObjectAction, label: string) {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration;
    if (!requestRoot || !await persist()) return;
    replacingPageCount += 1;
    pendingTransactions += 1;
    transactionQueue = transactionQueue.then(async () => {
      if (root !== requestRoot || pageId !== activePageId || generation !== notebookGeneration || transactionFailed) return;
      try {
        const result = await addonObjectAction(requestRoot, pageId, revision, addonId, action);
        if (!result || "review" in result || root !== requestRoot || generation !== notebookGeneration) return;
        recordNotebookAction(pageId);
        editGeneration += 1;
        if (activePageId !== pageId) return;
        applySnapshot(result.snapshot);
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        status = notice("addons.objectActionApplied", { label });
      } catch (error) {
        if (error && typeof error === "object" && "message" in error && error.message === "addon-needs-update") {
          window.dispatchEvent(new Event(ADDON_AVAILABILITY_CHANGED));
        }
        if (root === requestRoot && activePageId === pageId && generation === notebookGeneration) {
          status = notice("addons.objectActionFailed", { label });
        }
      }
    }).finally(() => {
      pendingTransactions -= 1;
      replacingPageCount -= 1;
    });
    await transactionQueue;
  }

  async function stretchGroup(request: StretchRequest) {
    const requestRoot = root, generation = notebookGeneration;
    const current = () => root === requestRoot && notebookGeneration === generation && activePageId === request.pageId;
    if (!requestRoot || !current() || !await persist() || !current() || transactionFailed) return;
    replacingPageCount += 1;
    pendingTransactions += 1;
    transactionQueue = transactionQueue.then(async () => {
      if (!current() || transactionFailed) return;
      try {
        const result = await commitGroupStretch(requestRoot, request);
        if (!current() || result.snapshot.page.revision === request.revision) return;
        applySnapshot(result.snapshot);
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        const group = result.snapshot.page.objects.find(object => object.id === request.groupId);
        if (group?.type === "group") env.selection.lassoObjectIds = [...group.childIds];
        status = notice("workspace.savedRevision", { label: notice("workspace.stretchedShapeGroup"), revision });
        editGeneration += 1;
        recordNotebookAction(request.pageId);
      } catch (error) {
        if (current()) reportCommitFailure(notice("workspace.stretchedShapeGroup"), error);
      }
    }).finally(() => {
      replacingPageCount -= 1;
      pendingTransactions -= 1;
    });
    await transactionQueue;
  }

  /** One path-edit request. Page input waits for the reply, as for own-object commands, so no
   *  local snapshot built before it can overwrite the addon's committed path. */
  async function runAddonPathEdit(addonId: string, action: AddonObjectAction, requestId: string,
    current: () => boolean): Promise<Awaited<ReturnType<typeof addonObjectAction>>> {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration;
    if (!requestRoot || !await persist() || !current()) return null;
    // Assigned inside the queued callback, so it must not narrow to its initial null.
    let outcome = null as Awaited<ReturnType<typeof addonObjectAction>>;
    let failure: unknown;
    replacingPageCount += 1;
    pendingTransactions += 1;
    transactionQueue = transactionQueue.then(async () => {
      if (root !== requestRoot || activePageId !== pageId || generation !== notebookGeneration || transactionFailed
        || !current()) return;
      try {
        const result = await addonObjectAction(requestRoot, pageId, revision, addonId, action, requestId);
        outcome = result;
        if (!result || "review" in result || root !== requestRoot || generation !== notebookGeneration) return;
        recordNotebookAction(pageId);
        editGeneration += 1;
        if (activePageId !== pageId) return;
        applySnapshot(result.snapshot);
        // The edited path stays selected so its routing and Detach controls remain at hand.
        if (action.kind === "pathEdit" && shapes.some((shape) => shape.id === action.objectId)) {
          env.selection.selectedShapeId = action.objectId;
        }
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        scheduleAddonReactions(pageId);
      } catch (error) { failure = error; }
    }).finally(() => {
      pendingTransactions -= 1;
      replacingPageCount -= 1;
    });
    await transactionQueue;
    if (failure) throw failure;
    return outcome;
  }

  async function detachAddon(addon: string, ids: string[], name = addon) {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration;
    if (!requestRoot || !await persist()) return;
    const selected = new Set(ids);
    const label = notice("addons.detached", { addon: name });
    replacingPageCount += 1;
    pendingTransactions += 1;
    transactionQueue = transactionQueue.then(async () => {
      if (root !== requestRoot || pageId !== activePageId || generation !== notebookGeneration || transactionFailed) return;
      const before = activeSnapshot;
      if (!before) return;
      let changed = false;
      const objects = before.page.objects.map((object) => {
        if (!selected.has(object.id) || !object.addonData || !Object.hasOwn(object.addonData, addon)) return object;
        const { [addon]: _, ...remaining } = object.addonData;
        const { addonData: _previous, ...fields } = object;
        changed = true;
        return Object.keys(remaining).length ? { ...fields, addonData: remaining } : fields;
      });
      if (!changed) return;
      try {
        const result = await commitNotebook(requestRoot, { ...before, page: { ...before.page, objects } }, before);
        if (root !== requestRoot || generation !== notebookGeneration) return;
        recordNotebookAction(pageId);
        editGeneration += 1;
        if (activePageId !== pageId) return;
        applySnapshot(result.snapshot);
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        status = label;
      } catch (error) {
        reportCommitFailure(label, error);
      }
    }).finally(() => {
      pendingTransactions -= 1;
      replacingPageCount -= 1;
    });
    await transactionQueue;
  }

  /** `select: false` leaves nothing selected, so stamping can keep placing copies. */
  async function insertContentShape(request: ShapePlacement, select = true) {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration;
    if (!requestRoot || !await persist()) throw new Error("flush_failed");
    replacingPageCount += 1;
    pendingTransactions += 1;
    let failure: unknown;
    transactionQueue = transactionQueue.then(async () => {
      try {
        if (root !== requestRoot || activePageId !== pageId || notebookGeneration !== generation || transactionFailed) {
          throw new Error("wrong_page");
        }
        const result = await saveContentShape(requestRoot, pageId, { ...request, revision });
        if (root !== requestRoot || notebookGeneration !== generation) return;
        recordNotebookAction(pageId);
        editGeneration += 1;
        if (activePageId !== pageId) return;
        applySnapshot(result.snapshot);
        revision = result.snapshot.page.revision;
        canUndo = result.canUndo;
        canRedo = result.canRedo;
        env.selection.updateInkSelection([]);
        env.selection.lassoObjectIds = select ? result.selectedIds : [];
      } catch (error) { failure = error; }
    }).finally(() => { pendingTransactions -= 1; replacingPageCount -= 1; });
    await transactionQueue;
    if (failure) throw failure;
  }

  async function commitAddonForm(id: string, direct: boolean, position?: PagePosition): Promise<boolean> {
    const requestRoot = root, pageId = activePageId, generation = notebookGeneration;
    if (!requestRoot || !await persist()) throw new Error("flush_failed");
    replacingPageCount += 1; pendingTransactions += 1;
    let failure: unknown;
    let committed = false;
    transactionQueue = transactionQueue.then(async () => {
      if (root !== requestRoot || activePageId !== pageId || notebookGeneration !== generation || transactionFailed) {
        failure = new Error("wrong_page");
        return;
      }
      try {
        const result = position ? await addGeneratedPages(requestRoot, id, position)
          : await insertAddonForm(requestRoot, pageId, id, direct);
        if (!result) return;
        committed = true;
        if (root !== requestRoot || notebookGeneration !== generation) return;
        if (position) {
          resetPageEntries();
          applySnapshot(result.snapshot);
          recordStructureAction();
          await tick();
          scrollToPage(result.snapshot.page.id);
        } else if (activePageId === pageId) {
          applySnapshot(result.snapshot);
          canUndo = result.canUndo;
          canRedo = result.canRedo;
          recordNotebookAction(pageId);
          editGeneration += 1;
        }
      } catch (error) { failure = error; }
    }).finally(() => { replacingPageCount -= 1; pendingTransactions -= 1; });
    await transactionQueue;
    if (failure) throw failure;
    return committed;
  }

  async function exportAddon(entry: ContributionEntry, current: boolean) {
    const requestRoot = root, page = activePageId;
    if (!requestRoot || !await persist() || root !== requestRoot) return;
    busy = true;
    try {
      if (await exportWithAddon(requestRoot, current ? page : null, entry, get(locale))) {
        status = notice("addons.contributions.exported");
      }
    } catch {
      status = notice("addons.contributions.exportFailed");
    } finally {
      busy = false;
    }
  }

  function isReviewOnActivePage(review: { root: string; pageId: string }): boolean {
    return review.root === root && review.pageId === activePageId;
  }

  function addTranscribedBlock(source: string, placement: { x: number; y: number; layoutWidthPt: number }, label: UiText, review: { root: string; pageId: string }) {
    // The block belongs next to its ink. If the writer has moved to another page or notebook, nothing lands.
    if (!isReviewOnActivePage(review) || activeSnapshot?.page.calculation) return;
    insertTypstBlock(source, placement);
    env.selection.updateInkSelection([]);
    status = label;
    queueCommit(notice("transcription.inserted"));
  }

  function insertTypstBlock(source: string, placement: { x: number; y: number; layoutWidthPt: number }) {
    let number = typstBlocks.length + 1;
    while (typstBlocks.some((block) => block.id === `typst-${String(number).padStart(3, "0")}`)) number += 1;
    const id = `typst-${String(number).padStart(3, "0")}`;
    typstBlocks = [
      ...typstBlocks,
      {
        id,
        path: `blocks/${activePageId}-${id}.typ`,
        source: withBlockFont(source, env.settings.inlineTextFont),
        transform: { ...placement, scale: 1 },
        result: null,
        zIndex: nextVisualZIndex(),
        readingOrder: nextReadingOrder(),
      },
    ];
    env.selection.selectedTypstId = id;
    env.selection.selectedImageId = null;
    env.selection.selectedShapeId = null;
    env.selection.editingShapeId = null;
  }

  function nextVisualZIndex(): number {
    return Math.max(
      0,
      ...(activeSnapshot?.page.objects.map((object) => object.zIndex) ?? []),
      ...typstBlocks.map((block) => block.zIndex),
      ...images.map((image) => image.zIndex),
      ...shapes.map((shape) => shape.zIndex),
      ...strokes.map((stroke) => stroke.zIndex ?? DEFAULT_INK_Z_INDEX),
    ) + 1;
  }

  function nextReadingOrder(): number {
    return Math.max(
      -1,
      ...(pageTypst ? [pageTypst.readingOrder] : []),
      ...typstBlocks.map((block) => block.readingOrder),
      ...images.map((image) => image.readingOrder),
      ...shapes.map((shape) => shape.readingOrder),
    ) + 1;
  }

  function flushTypstCommit() {
    if (typstCommitTimer) clearTimeout(typstCommitTimer);
    typstCommitTimer = undefined;
    if (!typstDirty) return;
    typstDirty = false;
    queueCommit(notice("workspace.updatedTypstSource"), false);
  }

  function scheduleInkCommit(label: UiText) {
    editVersion += 1;
    editGeneration += 1;
    inkCommitLabel = label;
    inkPending = true;
    inkCommitTimer.arm();
  }

  function flushInkCommit() {
    inkCommitTimer.flush();
  }

  function queueCommit(label: UiText, newEdit = true) {
    if (activeSnapshot?.page.calculation) return;
    // Any commit builds a snapshot from current state, so it already carries pending ink.
    editVersion += 1;
    if (newEdit) editGeneration += 1;
    inkCommitTimer.cancel();
    inkPending = false;
    if (!env.tauriAvailable || !root || transactionFailed) return;
    enqueueSnapshot(label, buildSnapshot());
  }

  function enqueueSnapshot(label: UiText, snapshot: NotebookSnapshot) {
    const requestRoot = root;
    const generation = notebookGeneration;
    const groupEdits = env.selection.groupEdits;
    pendingTransactions += 1;
    transactionQueue = transactionQueue
      .then(async () => {
        if (root !== requestRoot || notebookGeneration !== generation || transactionFailed) return;
        snapshot.page.revision = revision;
        try {
          const result = await commitNotebook(requestRoot, snapshot, activeSnapshot);
          if (root !== requestRoot || notebookGeneration !== generation) return;
          activeSnapshot = result.snapshot;
          if (groupEdits?.size) {
            const pending = new Map(env.selection.groupEdits);
            for (const [id, edit] of groupEdits) {
              if (pending.get(id) === edit) pending.delete(id);
            }
            env.selection.groupEdits = pending;
          }
          if (copiedGroups.length) {
            const savedIds = new Set(result.snapshot.page.objects.map(({ id }) => id));
            copiedGroups = copiedGroups.filter(({ id }) => !savedIds.has(id));
          }
          notebookManifest = result.snapshot.manifest;
          replacePageSnapshot(result.snapshot.page.id, result.snapshot);
          revision = result.snapshot.page.revision;
          canUndo = result.canUndo;
          canRedo = result.canRedo;
          recordNotebookAction(snapshot.page.id);
          status = notice("workspace.savedRevision", { "label": label, "revision": revision });
        } catch (error) {
          reportCommitFailure(label, error);
          rememberRetry(() => queueCommit(label));
        }
      })
      .finally(() => {
        pendingTransactions -= 1;
      });
  }

  /// A refused commit is either an external change/conflict — the user chooses reload or
  /// cancel — or an ordinary failure that blocks saving until reopen. Never a silent latch.
  function reportCommitFailure(label: UiText, error: unknown) {
    transactionFailed = true;
    const detail = env.message(error);
    const code = notebookFailureCode(error);
    recoveryBlock = code === "recovery_limit" ? {} : null;
    retryableFailure = code === "operation_failed" ? {} : null;
    if (code === "external_change" || code === "revision_conflict") {
      conflictDetail = detail;
      status = notice("workspace.wasNotSavedTheNotebookChangedOutside", { "label": label });
    } else if (code === "recovery_limit") {
      status = notice("workspace.wasNotSavedUnresolvedRecoveredWorkMust", { "label": label });
      void refreshRecoveryCandidates();
    } else {
      status = notice("workspace.couldNotBeSavedReopenToRestore", { "label": label, "detail": detail });
    }
  }

  /** How the failure just reported resends its refused edit, for Retry save or a resolved recovery. */
  function rememberRetry(retry: () => void) {
    if (recoveryBlock) recoveryBlock.retry = retry;
    if (retryableFailure) retryableFailure.retry = retry;
  }

  /// Retry after an ordinary save failure: resend the refused edit, or the current page when the
  /// failure did not say which, against the last confirmed revision. A new failure latches again
  /// with the same notice; conflicts and the recovery limit keep their own paths.
  async function retrySave(): Promise<boolean> {
    const failure = retryableFailure;
    if (!failure || !transactionFailed || busy || replacingPageCount > 0) return false;
    retryableFailure = null;
    transactionFailed = false;
    if (failure.retry) failure.retry();
    else queueCommit(notice("workspace.retrySave"), false);
    return persist();
  }

  let reactionTimer: ReturnType<typeof setTimeout> | undefined;
  let reactionGeneration = 0;
  let reactionBase: { root: string; pageId: string; revision: number } | undefined;

  function scheduleAddonReactions(pageId: string) {
    if (!env.tauriAvailable || pageId !== activePageId) return;
    clearTimeout(reactionTimer);
    const serial = ++reactionGeneration;
    const context = editContext();
    const committedEdit = editVersion;
    const committedRevision = revision;
    const baseRevision = reactionBase?.root === context.root && reactionBase.pageId === pageId
      ? reactionBase.revision : committedRevision - 1;
    reactionBase = { root: context.root, pageId, revision: baseRevision };
    const isCurrent = () => serial === reactionGeneration && context.current() &&
      editVersion === committedEdit && revision === committedRevision && !transactionFailed;

    async function run(retry: boolean) {
      if (!isCurrent() || pendingTransactions > 0) return;
      if (!activeSnapshot?.page.objects.some((object) => object.addonData !== undefined)) {
        reactionBase = undefined;
        return;
      }
      try {
        const prepared = await prepareAddonReactions(context.root, pageId, committedRevision, baseRevision, retry);
        if (!isCurrent() || pendingTransactions > 0) return;
        let retryNeeded = prepared.retry;
        if (prepared.failed) status = notice("addons.reactionFailed", { addon: addonText(prepared.failed, get(locale)), count: prepared.count });
        if (prepared.token) {
          const token = prepared.token;
          replacingPageCount += 1;
          pendingTransactions += 1;
          transactionQueue = transactionQueue.then(async () => {
            if (!isCurrent()) return;
            const [result, late, failed, count] = await applyAddonReaction(token);
            if (failed) status = notice("addons.reactionFailed", { addon: addonText(failed, get(locale)), count });
            else if (!result && !late && prepared.owner) status = notice("addons.reactionFailed", { addon: addonText(prepared.owner, get(locale)), count: prepared.count });
            retryNeeded ||= late;
            if (!result || !context.current()) return;
            applySnapshot(result.snapshot);
            revision = result.snapshot.page.revision;
            canUndo = result.canUndo;
            canRedo = result.canRedo;
            editGeneration += 1;
          }).catch(() => {
            if (prepared.owner) status = notice("addons.reactionFailed", { addon: addonText(prepared.owner, get(locale)), count: prepared.count });
          }).finally(() => {
            pendingTransactions -= 1;
            replacingPageCount -= 1;
          });
          await transactionQueue;
        }
        if (serial !== reactionGeneration) return;
        if (!retry && retryNeeded && isCurrent()) reactionTimer = setTimeout(() => void run(true), 1050);
        else reactionBase = undefined;
      } catch {
        // The user's commit already succeeded. A failed background response changes nothing.
      }
    }

    reactionTimer = setTimeout(() => void run(false), 0);
  }

  function recordNotebookAction(pageId: string) {
    notebookUndoOrder.push({ kind: "page", pageId });
    if (notebookUndoOrder.length > 200) notebookUndoOrder.shift();
    notebookRedoOrder = [];
    if (pageId === activePageId || env.settings.undoScope === "notebook") {
      canUndo = true;
      canRedo = false;
    }
    queueMicrotask(() => scheduleAddonReactions(pageId));
  }

  function recordStructureAction(resetCalculationId?: string) {
    editGeneration += 1;
    // A manifest change invalidates page snapshots retained by Rust, but older manifest states
    // remain replayable because page files are kept. Drop only the page entries from the route.
    notebookUndoOrder = notebookUndoOrder.filter((action) => action.kind === "structure" ||
      (action.kind === "calculation" && action.calculationId !== resetCalculationId));
    notebookUndoOrder.push({ kind: "structure" });
    notebookRedoOrder = [];
    canUndo = true;
    canRedo = false;
    if (env.tauriAvailable && root) void recordNotebookPage(root, activePageId).catch(() => {});
  }

  /**
   * `replaced` comes from the precise eraser: each cut stroke and the fragments now standing for
   * it. A fragment keeps its stroke's group, so it takes the stroke's place in the group too.
   */
  function changeStrokes(next: Stroke[], label: UiText, replaced?: ReadonlyMap<string, string[]>) {
    if (replaced) env.selection.groupedStrokeIds = env.selection.groupedStrokeIds.flatMap((id) => replaced.get(id) ?? [id]);
    const nextIds = new Set(next.map((stroke) => stroke.id));
    const protectedGrouped = strokes.filter(
      (stroke) =>
        !nextIds.has(stroke.id) &&
        stroke.groupId &&
        stroke.groupId !== env.selection.mixedGroup?.inkGroupId,
    );
    if (protectedGrouped.length > 0) next = [...next, ...protectedGrouped];
    const remaining = new Set(next.map((stroke) => stroke.id));
    env.selection.groupedStrokeIds = env.selection.groupedStrokeIds.filter((id) => remaining.has(id));
    strokes = next;
    scheduleInkCommit(label);
  }

  function addStroke(stroke: Stroke) {
    changeStrokes([...strokes, stroke], notice("workspace.addedStroke", { "tool": stroke.tool }));
    // Annotating the page must not cost the writer their place in the source: the canvas takes
    // focus to receive the pen, so the side view takes it back once the stroke has landed.
    if (env.sideEditorOpen) env.sideEditor?.focus();
  }

  function addShape(draft: ShapeDraft) {
    const added = env.shapeView(draft);
    shapes = [...shapes, added];
    status = notice("workspace.addedShapeToolStaysActive", { "kind": shapeMessage(draft.geometry.kind) });
    queueCommit(notice("workspace.added", { "kind": shapeMessage(draft.geometry.kind) }));
  }

  /**
   * A held pen mark is committed once as raw ink and once as its promoted shape. That creates
   * an honest undo boundary: one Undo restores the exact samples instead of approximating them
   * from the fitted geometry.
   */
  function promoteHeldInk(stroke: Stroke, draft: ShapeDraft) {
    editGeneration += 1;
    inkCommitTimer.cancel();
    inkPending = false;
    const originalStrokes = strokes;
    const originalShapes = shapes;
    strokes = [...originalStrokes, stroke];
    const rawSnapshot = buildSnapshot();
    strokes = originalStrokes;
    shapes = [
      ...originalShapes,
      env.shapeView(draft, { zIndex: stroke.zIndex ?? DEFAULT_INK_Z_INDEX }),
    ];
    const shapeSnapshot = buildSnapshot();
    if (env.tauriAvailable && root && !transactionFailed) {
      enqueueSnapshot(notice("workspace.addedStroke", { "tool": stroke.tool }), rawSnapshot);
      enqueueSnapshot(notice("workspace.convertedHeldInkTo", { "kind": shapeMessage(draft.geometry.kind) }), shapeSnapshot);
    }
    status = notice("workspace.convertedHeldInkToUndoRestoresThe", { "kind": shapeMessage(draft.geometry.kind) });
  }

  function convertSelectedInkToShape() {
    if (env.selection.selectedStrokeIds.length !== 1) return;
    const stroke = strokes.find((candidate) => candidate.id === env.selection.selectedStrokeIds[0]);
    if (!stroke || stroke.groupId) {
      status = notice("workspace.ungroupThisInkBeforeConvertingItTo");
      return;
    }
    const style: ShapeStyle = {
      strokeColor: stroke.color,
      strokeWidthPt: stroke.widthPt,
      fillColor: null,
      opacity: stroke.opacity,
      pattern: stroke.pattern ?? "solid",
      patternSpacing: stroke.patternSpacing ?? 1,
    };
    const draft = recognizeHeldShape(
      stroke.points.map((point) => ({ ...point, ...transformedPoint(stroke, point) })),
      style,
      { snapDegrees: env.settings.shapeConstrain ? 15 : 0 },
    )?.draft;
    if (!draft) {
      status = notice("workspace.thatStrokeIsNotCloseEnoughTo");
      return;
    }
    strokes = strokes.filter((candidate) => candidate.id !== stroke.id);
    shapes = [
      ...shapes,
      env.shapeView(draft, {
        zIndex: stroke.zIndex ?? DEFAULT_INK_Z_INDEX,
        readingOrder: nextReadingOrder(),
      }),
    ];
    env.selection.updateInkSelection([]);
    queueCommit(notice("workspace.convertedInkTo", { "kind": shapeMessage(draft.geometry.kind) }));
    status = notice("workspace.convertedInkTo", { "kind": shapeMessage(draft.geometry.kind) });
  }

  /// A finished drag is one decision and is written straight away. A held arrow or bracket key
  /// is one continuous adjustment, and settles first so a nudge across the page is a single undo
  /// step rather than one transaction per repeat.
  /**
   * An erase gesture's shapes, landing on pen-up: the precise eraser's pieces, or no pieces for a
   * shape the whole-mark eraser took. They go through the same ink commit as the gesture's ink,
   * so the whole erase is one undo step; nothing reaches the session while the pen is down.
   */
  function replaceErasedShapes(replaced: ReadonlyMap<string, ShapeView[]>) {
    shapes = shapes.flatMap((shape) => replaced.get(shape.id) ?? [shape]);
    if (env.selection.selectedShapeId && !shapes.some((shape) => shape.id === env.selection.selectedShapeId)) {
      env.selection.selectedShapeId = null;
      env.selection.editingShapeId = null;
    }
    env.selection.lassoObjectIds = env.selection.lassoObjectIds.filter(id => !replaced.has(id));
    if (!env.selection.enteredGroup) env.selection.exitGroup();
    const taken = [...replaced.values()].every((pieces) => pieces.length === 0);
    scheduleInkCommit(notice(taken ? "workspace.erasedShape" : "workspace.erasedInk"));
    if (taken) status = notice("workspace.erasedTheShape");
  }

  function changeShape(next: ShapeView, commit: ShapeEditCommit = "now") {
    if (!shapes.some((shape) => shape.id === next.id)) return;
    shapes = shapes.map((shape) => (shape.id === next.id ? next : shape));
    if (commit === "settled") scheduleInkCommit(notice("workspace.updatedShape"));
    else queueCommit(notice("workspace.updatedShape"));
  }

  function changeImage(id: string, next: Partial<Pick<ImageView, "x" | "y" | "scale">>) {
    if (!images.some((image) => image.id === id)) return;
    images = images.map((image) => (image.id === id ? { ...image, ...next } : image));
    queueCommit(notice("workspace.updatedImage"));
  }

  function undo() {
    void routeHistory("undo_notebook", notice("workspace.undidChange"));
  }

  function redo() {
    void routeHistory("redo_notebook", notice("workspace.redidChange"));
  }

  /// Page scope targets the page in view. Notebook scope replays the session's commit order:
  /// undo jumps to the page that changed most recently, wherever it is.
  async function routeHistory(
    command: "undo_notebook" | "redo_notebook",
    label: UiText,
    announce = false,
  ) {
    if (!(await persist())) return;
    // Saving the pending edit can clear Redo, so availability is decided after it, not before.
    if (!(command === "undo_notebook" ? undoAvailable() : redoAvailable())) return;
    const order = command === "undo_notebook" ? notebookUndoOrder : notebookRedoOrder;
    const target = order.at(-1);
    if (target?.kind === "structure") {
      queueStructureHistory(
        command === "undo_notebook" ? "undo_page_structure" : "redo_page_structure",
        label,
        announce,
      );
      return;
    }
    if (env.settings.undoScope === "notebook" && target?.kind === "calculation") {
      if (target.pageId !== activePageId) {
        await activatePage(target.pageId);
        if (target.pageId !== activePageId) return;
        scrollToPage(target.pageId);
      }
      await env.calculationHistory?.(command === "undo_notebook", false);
      return;
    }
    if (activeSnapshot?.page.calculation) {
      await env.calculationHistory?.(command === "undo_notebook", true);
      return;
    }
    if (env.settings.undoScope === "notebook") {
      if (target?.kind === "page" && target.pageId !== activePageId) {
        await activatePage(target.pageId);
        if (activePageId !== target.pageId) return;
        scrollToPage(target.pageId);
      }
    }
    queueHistory(command, label, announce);
  }

  function lastPageActionIndex(actions: NotebookAction[], pageId: string): number {
    for (let index = actions.length - 1; index >= 0; index -= 1) {
      const action = actions[index];
      if (action.kind === "page" && action.pageId === pageId) return index;
    }
    return -1;
  }

  function lastStructureActionIndex(actions: NotebookAction[]): number {
    for (let index = actions.length - 1; index >= 0; index -= 1) {
      if (actions[index].kind === "structure") return index;
    }
    return -1;
  }

  /// Rust's refusal when the requested history stack is empty. It changes nothing on disk.
  function nothingToReplay(error: unknown): boolean {
    return /^nothing to undo or redo( in page structure)?$/.test(errorReason(error));
  }

  function undoAvailable() {
    return (env.settings.undoScope === "notebook" && notebookUndoOrder.length > 0) || (activeSnapshot?.page.calculation ? Boolean(env.calculationHistoryFlags?.().canUndo) : canUndo);
  }

  function redoAvailable() {
    return (env.settings.undoScope === "notebook" && notebookRedoOrder.length > 0) || (activeSnapshot?.page.calculation ? Boolean(env.calculationHistoryFlags?.().canRedo) : canRedo);
  }

  function queueHistory(command: "undo_notebook" | "redo_notebook", label: UiText, announce = false) {
    if (!env.tauriAvailable || transactionFailed) return;
    flushInkCommit();
    flushTypstCommit();
    pendingTransactions += 1;
    // The reply replaces the page, so input waits for it rather than being discarded by it.
    replacingPageCount += 1;
    transactionQueue = transactionQueue
      .then(async () => {
        try {
          const result = await runHistory(root, command, activePageId);
          const pageId = result.snapshot.page.id;
          if (command === "undo_notebook") {
            const index = lastPageActionIndex(notebookUndoOrder, pageId);
            if (index >= 0) notebookUndoOrder.splice(index, 1);
            notebookRedoOrder.push({ kind: "page", pageId });
          } else {
            const index = lastPageActionIndex(notebookRedoOrder, pageId);
            if (index >= 0) notebookRedoOrder.splice(index, 1);
            notebookUndoOrder.push({ kind: "page", pageId });
          }
          editGeneration += 1;
          applySnapshot(result.snapshot);
          // Page-local flags; the notebook-scope getters add the notebook order themselves.
          canUndo = result.canUndo;
          canRedo = result.canRedo;
          status = notice("workspace.savedRevision", { "label": label, "revision": revision });
          if (announce) env.navigation.announceTouchHistory(command === "undo_notebook" ? notice("workspace.undo") : notice("workspace.redo"));
        } catch (error) {
          if (!nothingToReplay(error)) {
            reportCommitFailure(label, error);
            return;
          }
          // Rust has no step left for this page: nothing changed, so refresh the flags instead.
          const order = command === "undo_notebook" ? notebookUndoOrder : notebookRedoOrder;
          const index = lastPageActionIndex(order, activePageId);
          if (index >= 0) order.splice(index, 1);
          if (command === "undo_notebook") canUndo = false;
          else canRedo = false;
        }
      })
      .finally(() => {
        pendingTransactions -= 1;
        replacingPageCount -= 1;
      });
  }

  function queueStructureHistory(
    command: "undo_page_structure" | "redo_page_structure",
    label: UiText,
    announce = false,
  ) {
    if (!env.tauriAvailable || transactionFailed) return;
    flushInkCommit();
    flushTypstCommit();
    pendingTransactions += 1;
    replacingPageCount += 1;
    transactionQueue = transactionQueue
      .then(async () => {
        try {
          // A page-list change invalidates every page's save baseline in Rust, so neighbor saves
          // must land before it rather than be refused after it.
          await Promise.all([...neighborCommitters.values()].map((committer) => committer.flush()));
          if (transactionFailed) return;
          const result = await runStructureHistory(
            root,
            command,
            new Date().toISOString(),
          );
          if (command === "undo_page_structure") {
            const index = lastStructureActionIndex(notebookUndoOrder);
            if (index >= 0) notebookUndoOrder.splice(index, 1);
            notebookRedoOrder.push({ kind: "structure" });
          } else {
            const index = lastStructureActionIndex(notebookRedoOrder);
            if (index >= 0) notebookRedoOrder.splice(index, 1);
            notebookUndoOrder.push({ kind: "structure" });
          }
          // Rust drops every page history on each page-list change, as it did when it was made.
          notebookUndoOrder = notebookUndoOrder.filter((action) => action.kind !== "page");
          notebookRedoOrder = notebookRedoOrder.filter((action) => action.kind !== "page");
          resetPageEntries();
          editGeneration += 1;
          applySnapshot(result.snapshot);
          void recordNotebookPage(root, result.snapshot.page.id).catch(() => {});
          canUndo = result.canUndo || notebookUndoOrder.length > 0;
          canRedo = result.canRedo || notebookRedoOrder.length > 0;
          await tick();
          scrollToPage(result.snapshot.page.id);
          status = notice("workspace.pageListChange", { "label": label });
          if (announce) env.navigation.announceTouchHistory(command === "undo_page_structure" ? notice("workspace.undo") : notice("workspace.redo"));
        } catch (error) {
          if (!nothingToReplay(error)) {
            reportCommitFailure(label, error);
            return;
          }
          const order = command === "undo_page_structure" ? notebookUndoOrder : notebookRedoOrder;
          const index = lastStructureActionIndex(order);
          if (index >= 0) order.splice(index, 1);
          canUndo = notebookUndoOrder.length > 0;
          canRedo = notebookRedoOrder.length > 0;
        }
      })
      .finally(() => {
        pendingTransactions -= 1;
        replacingPageCount -= 1;
      });
  }

  function scrollToPage(pageId: string, behavior?: ScrollBehavior) {
    env.navigation.lockPageFocus();
    env.pageViewport
      ?.querySelector<HTMLElement>(`[data-page-id="${pageId}"]`)
      ?.scrollIntoView({
        behavior: behavior ?? (env.settings.reducedMotion ? "auto" : "smooth"),
        block: "center",
        inline: "center",
      });
  }

  async function persist(): Promise<boolean> {
    if (!env.tauriAvailable) {
      status = notice("workspace.browserPreviewCannotWriteFilesLaunchThe");
      return false;
    }
    const startedAt = performance.now();
    if (!(await env.saveTemplate())) return false;
    if (!((await env.flushCalculations?.() ?? true))) return false;
    flushInkCommit();
    flushTypstCommit();
    await transactionQueue;
    await Promise.all([...neighborCommitters.values()].map((committer) => committer.flush()));
    if (env.collectMetrics) saveMs = performance.now() - startedAt;
    if (transactionFailed) return false;
    status = notice("workspace.allChangesSavedAtRevision", { "revision": revision });
    return true;
  }

  /** True when an edit finished after the last flush is not yet confirmed by Rust. */
  function unsavedEdits() {
    // A calculation page never commits through queueCommit, so its ink flag cannot clear.
    return (inkPending && !activeSnapshot?.page.calculation) || typstDirty || pendingTransactions > 0 ||
      [...neighborCommitters.values()].some((committer) => committer.pending());
  }

  /** Close's final save: repeat while an edit that finished during the save is still unsaved. */
  async function persistForClose(): Promise<boolean> {
    do {
      if (!(await persist())) return false;
    } while (unsavedEdits());
    return true;
  }

  /** Lock page input until the returned release runs; a close holds it through teardown. */
  function holdPageInput() {
    replacingPageCount += 1;
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      replacingPageCount -= 1;
    };
  }

  async function exportPdf(choice: ExportChoice = { scope: "notebook", pages: "", include: INCLUDE_EVERYTHING, splitCalculationsA4: false }) {
    if (env.calculationRunning?.()) {
      status = notice("calculation.exportRunning");
      return;
    }
    if (!(await persist())) return;
    busy = true;
    const startedAt = performance.now();
    try {
      // Rust builds the ordered multi-page PDF from the canonical files, so the export
      // matches what is saved, not what this view holds.
      const target = exportTarget(choice, notebookManifest?.pages.map((page) => page.id) ?? [], activePageId);
      if (!target) return;
      const path = await exportNotebookPdf(
        root,
        target.outputName,
        env.settings.pageTextBaselineGrid,
        choice.splitCalculationsA4 && choice.include.calculations,
        target.pageIds,
        choice.include,
      );
      if (env.collectMetrics) exportMs = performance.now() - startedAt;
      status = notice("workspace.exportedPDFTo", { "path": path });
    } catch (error) {
      status = notice("workspace.pdfExportFailed", { "value1": env.message(error) });
    } finally {
      busy = false;
    }
  }

  async function closePage() {
    await closeNotebookTab(root);
  }

  async function showLibrary() {
    if (env.tauriAvailable && activeSnapshot && !(await persist())) return;
    if (env.tauriAvailable && root) await recordNotebookPage(root, activePageId).catch(() => {});
    env.moreOpen = false;
    env.addPageOpen = false;
    notebookChosen = false;
    status = notice("workspace.chooseANotebookOrReturnToAn");
  }

  /**
   * Save the live notebook, let Rust move the filesystem entries, then retarget every affected
   * tab and reload the active one from its new root without leaving the library surface.
   */
  async function moveLibrarySelection(
    paths: string[],
    destination: string,
  ): Promise<string | null> {
    if (activeSnapshot && !(await persist())) {
      throw new Error(translate("workspace.theOpenNotebookCouldNotBeSaved"));
    }
    if (root) await recordNotebookPage(root, activePageId).catch(() => {});

    const previousRoot = root;
    const previousTabs = openTabs;
    const result = await moveLibraryEntries(paths, destination);
    if (result.rootMoves.length === 0) return result.warning;

    const relocated = new Map(result.rootMoves.map((move) => [move.from, move.to]));
    openTabs = openTabs.map((tab) => ({
      ...tab,
      root: relocated.get(tab.root) ?? tab.root,
    }));

    const nextRoot = relocated.get(previousRoot);
    if (nextRoot) {
      env.forgetCalculations?.(previousRoot);
      const history = { undo: notebookUndoOrder, redo: notebookRedoOrder, canUndo, canRedo };
      const reopened = await openNotebookAt(nextRoot, {
        skipCurrentPersist: true,
        stayInLibrary: true,
      });
      // Relocation keeps Rust's history; reloading the same notebook must keep its routing too.
      notebookUndoOrder = history.undo;
      notebookRedoOrder = history.redo;
      canUndo = history.canUndo;
      canRedo = history.canRedo;
      if (!reopened) {
        // The canonical data was confirmed before the move and remains the same directory at a
        // new root. Keep that in-memory snapshot usable even if a fresh read hit a transient
        // failure, and make the unusual state explicit rather than pretending the move failed.
        root = nextRoot;
        openTabs = previousTabs.map((tab) => ({
          ...tab,
          root: relocated.get(tab.root) ?? tab.root,
        }));
        notebookChosen = false;
        await rememberNotebookSession();
        return translate("workspace.movedButTheOpenNotebookCouldNot");
      }
    } else if (!(await rememberNotebookSession())) {
      return translate("workspace.movedButTheUpdatedTabListCould");
    }

    return result.warning;
  }

  function returnToNotebook() {
    if (!activeSnapshot || !root) return;
    void openNotebookAt(root);
  }

  async function closeNotebookTab(tabRoot: string) {
    const closed = closedTab(openTabs, tabRoot);
    if (closed.tabs === openTabs) return;
    if (tabRoot !== root) {
      if (env.tauriAvailable) {
        if (!((await env.flushCalculations?.() ?? true))) return;
        try { await closeNotebookSession(tabRoot); }
        catch (error) { status = notice("workspace.theNotebookWasSavedButCouldNot", { value1: env.message(error) }); return; }
      }
      env.forgetCalculations?.(tabRoot);
      openTabs = closed.tabs;
      status = (await rememberNotebookSession())
        ? notice("workspace.closedNotebookTab")
        : notice("workspace.closedNotebookTabButTheRestoredTab");
      return;
    }
    // The close owns the page from here: input stays locked through the final save, the cover
    // and the switch, so no stroke can finish into a state that is about to be torn down.
    const release = holdPageInput();
    try { await closeActiveNotebookTab(tabRoot, closed); } finally { release(); }
  }

  async function closeActiveNotebookTab(tabRoot: string, closed: ReturnType<typeof closedTab>) {
    if (env.tauriAvailable && !(await persistForClose())) return;
    if (env.tauriAvailable) await recordNotebookPage(root, activePageId).catch(() => {});
    await writeCover();
    if (env.tauriAvailable && unsavedEdits() && !(await persistForClose())) return;

    const previousTabs = openTabs;
    openTabs = closed.tabs;
    if (closed.nextRoot) {
      const opened = await openNotebookAt(closed.nextRoot, { skipCurrentPersist: true });
      if (!opened) {
        openTabs = previousTabs;
        notebookChosen = true;
        pageOpen = true;
      } else {
        if (env.tauriAvailable) await closeNotebookSession(tabRoot).catch(error => {
          status = notice("workspace.theNotebookWasSavedButCouldNot", { value1: env.message(error) });
        });
        env.forgetCalculations?.(tabRoot);
      }
      return;
    }

    if (env.tauriAvailable && root) {
      try {
        await closeNotebookSession(root);
        env.forgetCalculations?.(root);
      } catch (error) {
        openTabs = previousTabs;
        status = notice("workspace.theNotebookWasSavedButCouldNot", { "value1": env.message(error) });
        return;
      }
    }
    notebookGeneration += 1;
    clearNotebookCaches();
    revokeImageUrl();
    root = "";
    notebookManifest = null;
    activeSnapshot = null;
    resetPageEntries();
    pageOpen = false;
    notebookChosen = false;
    status = notice("workspace.notebookClosedTheConfirmedLocalFilesAre");
  }

  async function reopen() {
    if (!env.tauriAvailable) {
      pageOpen = true;
      status = notice("workspace.browserPreviewReopenedItsInMemoryPage");
      return;
    }
    busy = true;
    replacingPageCount += 1;
    const startedAt = performance.now();
    try {
      await transactionQueue;
      const snapshot = await openNotebook(root);
      applySnapshot(snapshot);
      if (transactionFailed) {
        canUndo = false;
        canRedo = false;
      }
      transactionFailed = false;
      recoveryBlock = null;
      retryableFailure = null;
      if (env.collectMetrics) reopenMs = performance.now() - startedAt;
      pageOpen = true;
      status = notice("workspace.reopenedSavedRevision", { "revision": revision });
      void writeCover();
    } catch (error) {
      status = notice("workspace.reopenFailed", { "value1": env.message(error) });
    } finally {
      busy = false;
      replacingPageCount -= 1;
    }
  }

  function revokeImageUrl() {
    for (const image of images) {
      if (image.url.startsWith("blob:")) URL.revokeObjectURL(image.url);
    }
  }
  /** The close path flushes first. Unmount only releases this instance's resources. */
  function dispose(keepPdfDocuments = false) {
    clearTimeout(reactionTimer);
    reactionGeneration += 1;
    disposed = true;
    notebookGeneration += 1;
    pageLoadGeneration += 1;
    inkCommitTimer.cancel();
    clearTimeout(typstCommitTimer);
    clearTimeout(focusTimer);
    clearTimeout(focusRetryTimer);
    if (residencyFrame) cancelAnimationFrame(residencyFrame);
    for (const committer of neighborCommitters.values()) committer.dispose();
    for (const urls of neighborUrls.values()) urls.dispose();
    neighborCommitters.clear();
    neighborUrls.clear();
    revokeImageUrl();
    if (root && !keepPdfDocuments) void releasePdfDocuments(root);
  }
  return {
    dispose,
    editContext,
    titleFromRoot,
    openNotebookAt,
    refreshPresets,
    presetChanged,
    buildSnapshot,
    applySnapshot,
    scheduleResidency,
    observePage,
    centerPage,
    scheduleFocus,
    activatePage,
    assetUrls,
    neighborStrokesFor,
    commitNeighborInk,
    compileNeighborTypst,
    duplicateActivePage,
    deleteActivePage,
    confirmDeleteActivePage,
    clearActivePage,
    goToPageNumber,
    navigateToHelperSource,
    moveActivePage,
    navigateToSearchHit,
    restoreRecovery,
    discardRecovery,
    addPage,
    addCalculation,
    importCalculation,
    calculationSaved,
    calculationHeight,
    importPdf,
    reorderTo,
    deletePages,
    activePageNumber,
    updateTypstTransform,
    updateTypstSource,
    updateSharedStyle,
    addTypstBlock,
    isReviewOnActivePage,
    addTranscribedBlock,
    insertHelperProposal,
    insertAddonProposal,
    insertContentShape,
    commitAddonForm,
    exportAddon,
    nextVisualZIndex,
    nextReadingOrder,
    scheduleInkCommit,
    queueCommit,
    addCopiedGroups: (groups: typeof copiedGroups) => { copiedGroups = [...copiedGroups, ...groups]; },
    detachAddon,
    applyAddonObjectAction,
    stretchGroup,
    runAddonPathEdit,
    changeStrokes,
    addStroke,
    addShape,
    promoteHeldInk,
    convertSelectedInkToShape,
    replaceErasedShapes,
    changeShape,
    changeImage,
    undo,
    redo,
    routeHistory,
    scrollToPage,
    persist,
    persistForClose,
    holdPageInput,
    changeBackground,
    paperBefore,
    exportPdf,
    closePage,
    showLibrary,
    moveLibrarySelection,
    returnToNotebook,
    closeNotebookTab,
    reopen,
    retrySave,
    markCanonicalEdit() { editGeneration += 1; },
    get editGeneration() { return editGeneration; },
    get revision() { return revision; },
    get root() { return root; },
    set root(value: typeof root) { root = value; },
    get notebookTitle() { return notebookTitle; },
    get notebookManifest() { return notebookManifest; },
    set notebookManifest(value: typeof notebookManifest) { notebookManifest = value; },
    get openTabs() { return openTabs; },
    set openTabs(value: typeof openTabs) { openTabs = value; },
    get switchingRoot() { return switchingRoot; },
    get notebookGeneration() { return notebookGeneration; },
    get sharedStyleSource() { return sharedStyleSource; },
    get presets() { return presets; },
    set presets(value: typeof presets) { presets = value; },
    get presetRevision() { return presetRevision; },
    set presetRevision(value: typeof presetRevision) { presetRevision = value; },
    get activeSnapshot() { return activeSnapshot; },
    set activeSnapshot(value: typeof activeSnapshot) { activeSnapshot = value; },
    get activeCalculation() { return activeSnapshot?.page.calculation ?? null; },
    get activePageId() { return activePageId; },
    get activeInkLayerId() { return activeInkLayerId; },
    set activeInkLayerId(value: typeof activeInkLayerId) { activeInkLayerId = value; },
    get activeInkLayerPath() { return activeInkLayerPath; },
    set activeInkLayerPath(value: typeof activeInkLayerPath) { activeInkLayerPath = value; },
    get activeBackground() { return activeBackground; },
    get activeGeometry() { return activeGeometry; },
    get pageEntries() { return pageEntries; },
    get pageOpen() { return pageOpen; },
    set pageOpen(value: typeof pageOpen) { pageOpen = value; },
    get busy() { return busy; },
    set busy(value: typeof busy) { busy = value; },
    get pageInputLocked() { return pageInputLocked; },
    /** Only a page replacement or a close; a failed save alone leaves the page readable. */
    get pageReplacing() { return replacingPageCount > 0; },
    get status() { return status; },
    set status(value: typeof status) { status = value; },
    get strokes() { return strokes; },
    set strokes(value: typeof strokes) { strokes = value; },
    get typstBlocks() { return typstBlocks; },
    set typstBlocks(value: typeof typstBlocks) { typstBlocks = value; },
    get pageTypst() { return pageTypst; },
    set pageTypst(value: typeof pageTypst) { pageTypst = value; },
    get images() { return images; },
    set images(value: typeof images) { images = value; },
    get shapes() { return shapes; },
    set shapes(value: typeof shapes) { shapes = value; },
    get canUndo() { return undoAvailable(); },
    get canRedo() { return redoAvailable(); },
    get pendingTransactions() { return pendingTransactions; },
    get unsavedEdits() { return unsavedEdits(); },
    get transactionFailed() { return transactionFailed; },
    get canRetrySave() { return transactionFailed && retryableFailure !== null; },
    get inkPending() { return inkPending; },
    get typstDirty() { return typstDirty; },
    get pendingNeighborPages() { return pendingNeighborPages; },
    get neighborResults() { return neighborResults; },
    get lastScrollAt() { return lastScrollAt; },
    set lastScrollAt(value: typeof lastScrollAt) { lastScrollAt = value; },
    get FOCUS_SETTLE_MS() { return FOCUS_SETTLE_MS; },
    get conflictDetail() { return conflictDetail; },
    set conflictDetail(value: typeof conflictDetail) { conflictDetail = value; },
    get recoveryCandidates() { return recoveryCandidates; },
    get recoveryOpen() { return recoveryOpen; },
    set recoveryOpen(value: typeof recoveryOpen) { recoveryOpen = value; },
    get recoveryBusy() { return recoveryBusy; },
    get notebookChosen() { return notebookChosen; },
    set notebookChosen(value: typeof notebookChosen) { notebookChosen = value; },
    get coverRevision() { return coverRevision; },
    get pageSaves() { return pageSaves; },
    get confirmingPageDelete() { return confirmingPageDelete; },
    set confirmingPageDelete(value: typeof confirmingPageDelete) { confirmingPageDelete = value; },
    get pageCount() { return pageCount; },
    get pageNumber() { return pageNumber; },
    get saveMs() { return saveMs; },
    get reopenMs() { return reopenMs; },
    get exportMs() { return exportMs; },
  };
}
