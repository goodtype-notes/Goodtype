<script lang="ts">
  import { developerMode } from "../settings";
  import HandoffSheet from "../workspace/HandoffSheet.svelte";
  import PdfPasswordDialog from "../workspace/PdfPasswordDialog.svelte";
  import { handoffAccept, type HandoffDestination } from "../ipc/handoff";
  import { createLibraryNotebook as handoffCreate, libraryRoot as handoffLibrary, openLibraryNotebook as handoffOpen } from "../ipc/library";
  import WasmGhost from "./WasmGhost.svelte";
  import { addonPorts } from "./addonPorts";
  import { cancelAddonCommand, dismissAddonProposal, type AddonReview, type PathEdit } from "../ipc/addons";
  import { refreshPageRaster } from "./refreshPageRaster";
  import { createWindowCloseHandler } from "./windowClose";
  import { cellGrant, registerCellApply, type CellEntry } from "../calculation/cellIntent";
  import { editorShare } from "../helper/editorEntry";
  import CodexWorkspace from "../helper/CodexWorkspace.svelte";
  import type { SharePayload } from "../ipc/helper";
  import HelperWorkspace from "../helper/HelperWorkspace.svelte";
  import ProposalPreview from "../helper/ProposalPreview.svelte";
  import ShareChip from "../helper/ShareChip.svelte";
  import { helper, codexStatus } from "../helper/state";
  import { helperShare, helperSelectionNeedsPixels } from "../ipc/helper";
  import { splitSelection } from "../helper/selection";
  import { selectionCrop, pdfRegion, selectedObjectTypes } from "../helper/crop";
  import NotebookPalette from "./NotebookPalette.svelte";
  import { createSession } from "./notebookSession.svelte";
  import { createSelection, createWorkspaceClipboard } from "./selectionEditing.svelte";
  import { createNavigation } from "./viewportNavigation.svelte";
  import { patternLabel, shapeLabel, toolMessage, toolLabel } from "../i18n/labels";
  import { setLanguage, t, locale, formatNumber, displayLocale, notice, renderMessage, type UiText } from "../i18n";
  import { errorDetails, errorReason } from "../ipc/errors";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { type TypstCompileRequest } from "../ipc/typst";
  import { createNotebookPreviews } from "../editor/notebookPreviews";
  import { createTemplateEditing } from "../editor/templateEditing.svelte";
  import { listRecentNotebooks, recordNotebookPage, recordNotebookSession, resumeNotebookSession, writeMetrics } from "../ipc/workspace";
  import { placeFloatingToolbar } from "../geometry/placement";
  import { dismissable } from "../workspace/dismiss";
  import { type PageDefaults, type PagePosition, type ShapeStyle, type ShapeCap, type PageTemplate, type StrokePattern } from "../model";
  import { TYPST_IDLE_DEBOUNCE_MS, type TypstCompileResult } from "../editor/typst";
  import { createTypstPreset, installPageTypstPreset, listenPresetChanges, readTypstPreset, pickTypstPreset, setDefaultTypstPreset } from "../ipc/presets";
  import { presetHeader, presetTargetCurrent, DEFAULT_PRESET_PATH, withPagePreset, type PresetChoice, type PresetTarget } from "../page/presets";
  import { summarizeMetric, type StrokePerformance } from "../ink/metrics";
  import { DEFAULT_POINTER_MAPPING, pointerRole, type InkTool, type PointerMapping } from "../ink/pipeline";
  import { keepsSelection, shared, type Bounds } from "../ink/selection";
  import ColorPanel from "./ColorPanel.svelte";
  import WidthPanel from "./WidthPanel.svelte";
  import PaletteEditor from "./PaletteEditor.svelte";
  import EraserPanel from "./EraserPanel.svelte";
  import ToolCard from "./ToolCard.svelte";
  import ShapeCard from "./ShapeCard.svelte";
  import BackToCellChip from "./BackToCellChip.svelte";
  import PageOverview from "./PageOverview.svelte";
  import PythonInstall from "../calculation/PythonInstall.svelte";
  import CalculationPage from "../calculation/CalculationPage.svelte";
  import { createCalculationWorkspace } from "../calculation/calculationWorkspace.svelte";
  import PageSurface from "./PageSurface.svelte";
  import OverflowMenu from "../workspace/OverflowMenu.svelte";
  import { populated, type MenuSection } from "../workspace/menu";
  import ExportMenu from "../workspace/ExportMenu.svelte";
  import { INCLUDE_EVERYTHING, type ExportChoice } from "../workspace/exportTarget";
  import AddPageMenu from "../workspace/AddPageMenu.svelte";
  import type { AddPageGroup, AddPageSource, AddPageWhere } from "../workspace/addPage";
  import { recolorBackground, templatePreviewSvg } from "../page/template";
  import { PAPER_TONES, paperTones, templateGroups } from "../page/templates";
  import { DEFAULT_PAGE_SIZE, PAGE_SIZES, pageSizes, describeGeometry, geometryOf, type Orientation } from "../page/sizes";
  import SideEditor from "./SideEditor.svelte";
  import SelectionActions from "./SelectionActions.svelte";
  import TypstSizeControls from "./TypstSizeControls.svelte";
  import { blockFont, withBlockFont } from "../editor/blockFont";
  import NotebookHeader from "./NotebookHeader.svelte";
  import WorkspaceStatus from "./WorkspaceStatus.svelte";
  import PaletteTools from "./PaletteTools.svelte";
  import PalettePocket from "./PalettePocket.svelte";
  import { blockViewsFromSnapshot, imageViewsFromSnapshot, pageTypstViewFromSnapshot, shapeViewsFromSnapshot, type BlockView, type ImageView, type PageTypstView, type ShapeView } from "./pageView";
  import { supportsShapeCaps, type ShapeDraft } from "../shape/geometry";
  import LassoPanel from "./LassoPanel.svelte";
  import HelperCrop from "../helper/HelperCrop.svelte";
  import { pageToViewport, viewportToPage } from "../geometry/coordinates";
  import StretchHandles from "./StretchHandles.svelte";
  import type { StretchPreview } from "./stretch";
  import MixedSelection from "./MixedSelection.svelte";
  import { beginPlacementSnap, snapPlacement, sameGuides, type SnapSession, type SnapGuide } from "../geometry/alignSnap";
  import SnapGuides from "./SnapGuides.svelte";
  import { DEFAULT_LASSO_TARGETS } from "./lasso";
  import { addonPaletteId, type PaletteCommand, type PaletteDock } from "./palette";
  import { newInkZIndex } from "./objectOrder";
  import { cycledTab } from "./tabs";
  import { addWidth as addRowWidth, canRemoveWidth, editWidth as editRowWidth, movePattern, moveSpacing, patternForWidth, prunePatterns, pruneSpacings, removeWidth as removeRowWidth, spacingForWidth, withWidthPattern, withWidthSpacing, widthTaken, WIDTH_BOUNDS_MM } from "./widths";
  import ConfirmDialog from "../workspace/ConfirmDialog.svelte";
  import TranscriptionPanel from "./TranscriptionPanel.svelte";
  import AddonForm from "../workspace/addons/AddonForm.svelte";
  import AddonCommandPanel from "./AddonCommandPanel.svelte";
  import { completeSelectedGroups } from "./clipboard";
  import AddonToolSurface from "./AddonToolSurface.svelte";
  import AddonToolOptions from "./AddonToolOptions.svelte";
  import { defaultAddonStrokeSlot, fitsAddonSegments, toolFieldPresentation, type AddonStrokeSlot } from "./addonToolSettings";
  import { ADDON_AVAILABILITY_CHANGED, addonContributions, setAddonField, type AddonValue, addonSelectionCommands, addonText, contributionText, type AddonContribution, type AddonTool, type ContributionEntry, type SelectionCommand } from "../ipc/addons";
  import { recognitionCapabilities, type InkPolylines, type RecognitionCapabilities } from "../ipc/recognition";
  import { inkPolylines, polylineBounds, shapePolylines, transcriptionPlacement } from "./transcription";
  import ConflictDialog from "../workspace/ConflictDialog.svelte";
  import RecoveryDialog from "../workspace/RecoveryDialog.svelte";
  import SearchOverlay from "../workspace/SearchOverlay.svelte";
  import { createHandwritingIndexer } from "./handwritingIndexer";
  import { indexHandwriting } from "../ipc/notebook";
  import ShapePanel from "../workspace/addons/ShapePanel.svelte";
  import PackShapePreview from "../workspace/addons/PackShapePreview.svelte";
  import { applyTheme, contentPacks, installedThemes, packText, shapeLibraries, type ContentPack, type PackShape, type ShapeChoice } from "../workspace/addons/content";
  import { createTapTracker, dropPoint, loadRecent, nextStamp, previewMargin, rememberShape, saveRecent, sameShape, type ShapeDrag } from "../workspace/addons/shapePanel";
  import AddonStore from "../workspace/addons/AddonStore.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import SettingsPanel from "../workspace/SettingsPanel.svelte";
  import LibrarySurface from "../library/LibrarySurface.svelte";
  import { SHELF_ROOT, type ShelfLocation } from "../library/location";
  import { DEFAULT_SETTINGS, loadSettings, saveSettings, ERASER_RADIUS_PT, HIGHLIGHTER_TAPER, MAX_SWATCHES, MAX_WIDTHS, MM_PER_PT, colorName, penType, withRecentColor, type AppSettings, type PenPreset } from "../settings";

  async function insertHandoff(id: string, destination: HandoffDestination, linkFolder: string | null) {
    if (!await handoffLibrary()) throw new Error("handoff.noLibrary");
    const root = destination.kind === "new"
      ? await handoffCreate(destination.parent, destination.name)
      : await handoffOpen(destination.path);
    if (split && !await closeView(root === secondaryBook?.session.root ? 0 : 1)) throw new Error("handoff.openFailed");
    if (!await session.openNotebookAt(root, {createIfMissing:destination.kind === "new"})) throw new Error("handoff.openFailed");
    const reference = await handoffAccept(root,id,linkFolder);
    const starter = destination.kind === "new" ? session.activePageId : undefined;
    const position = starter ? {kind:"before" as const,pageId:starter} : {kind:"last" as const};
    if (!await session.importPdf(position,starter,undefined,reference,id)) throw new Error("handoff.importFailed");
  }

  const tauriAvailable =
    typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  import SplitLayout from "./SplitLayout.svelte";
  import SplitChooser from "./SplitChooser.svelte";
  import SplitPdf from "../pdf/SplitPdf.svelte";
  import type { SplitTarget, Side } from "./splitView";
  type Book = {
    session: ReturnType<typeof createSession>;
    selection: ReturnType<typeof createSelection>;
    compileTypst: (id: string, request: TypstCompileRequest) => Promise<void>;
    activeBlockViews: BlockView[];
    activeResults: Record<string, TypstCompileResult | null>;
    dispose: () => void;
  };
  type View = {
    zoom: number;
    visibleId?: string;
    updateTitle?: () => void;
    workspace?: HTMLElement;
    pageViewport?: HTMLElement;
    pageFrame?: HTMLElement;
    navigation: ReturnType<typeof createNavigation>;
    trackActiveFrame: (node: HTMLElement, active: boolean) => { update(value: boolean): void; destroy(): void };
  };

  function createView(owner: () => Book): View {
    const view = $state<View>({ zoom: 1 } as View);
    const navigation = createNavigation({
      get addPage() { return owner().session.addPage; },
      get busy() { return owner().session.busy; },
      set busy(value) { owner().session.busy = value; },
      get canRedo() { return owner().session.canRedo; },
      get canUndo() { return owner().session.canUndo; },
      get collectMetrics() { return collectMetrics; },
      get directObjectInput() { return owner().selection.directObjectInput; },
      set directObjectInput(value) { owner().selection.directObjectInput = value; },
      get notebookManifest() { return owner().session.notebookManifest; },
      get openContextMenu() { return owner().session.pageInputLocked ? () => {} : owner().selection.openContextMenu; },
      get pageFrame() { return view.pageFrame; },
      set pageFrame(value) { view.pageFrame = value; },
      get pageOpen() { return owner().session.pageOpen; },
      get pageViewport() { return view.pageViewport; },
      set pageViewport(value) { view.pageViewport = value; },
      get routeHistory() { return owner().session.routeHistory; },
      // While stamping, a navigating finger pans or places; it never grabs the object under it.
      get routeObjectPointer() { return shapeStamp || owner().session.pageInputLocked ? () => {} : owner().selection.routeObjectPointer; },
      get scheduleFocus() { return activeView === view ? owner().session.scheduleFocus : () => {}; },
      get scheduleResidency() { return owner().session.scheduleResidency; },
      get settings() { return settings; },
      get tauriAvailable() { return tauriAvailable; },
      get tool() { return tool; },
      get transactionFailed() { return owner().session.transactionFailed; },
      get workspace() { return view.workspace; },
      set workspace(value) { view.workspace = value; },
      get zoom() { return view.zoom; },
      set zoom(value) { view.zoom = value; },
      get zoomFrameMs() { return zoomFrameMs; },
      set zoomFrameMs(value) { zoomFrameMs = value; },
    });

    /// Tracks the frame of whichever page currently has edit focus, so zoom-to-point keeps working
    /// now that every page renders through one structure.
    function trackActiveFrame(node: HTMLElement, isActive: boolean) {
      if (isActive) view.pageFrame = node;
      return {
        update(nextActive: boolean) {
          if (nextActive) view.pageFrame = node;
          else if (view.pageFrame === node) view.pageFrame = undefined;
        },
        destroy() {
          if (view.pageFrame === node) view.pageFrame = undefined;
        },
      };
    }
    view.navigation = navigation;
    view.trackActiveFrame = trackActiveFrame;
    return view;
  }

  // Session, selection, compilation and history have one lifetime per open root.
  // Both viewports of one notebook resolve to this same owner.
  function createBook(): Book {
    function target(): View {
      if (activeBook.session === session) return activeView;
      return secondaryBook?.session === session ? secondView : firstView;
    }
    const previews = createNotebookPreviews(tauriAvailable, ms => { if (collectMetrics) compileMs = ms; });
    const session = createSession({
      flushCalculations: () => calculations.flush(),
      calculationRunning: () => calculations.runningIn(session.root),
      forgetCalculations: (root) => calculations.forgetRoot(root),
      calculationHistory: (undo, pageScope) => session.activeCalculation
        ? calculations.history({ root: session.root, pageId: session.activePageId, reference: session.activeCalculation }, undo, pageScope)
        : Promise.resolve(false),
      calculationHistoryFlags: () => session.activeCalculation ? calculations.historyFor(session.root, session.activeCalculation) : { canUndo: false, canRedo: false },
      get addPageOpen() { return addPageOpen; },
      set addPageOpen(value) { addPageOpen = value; },
      get collectMetrics() { return collectMetrics; },
      get followPageText() { return activeBook.session === session ? followPageText : () => {}; },
      get message() { return message; },
      get moreOpen() { return moreOpen; },
      set moreOpen(value) { moreOpen = value; },
      get navigation() { return target().navigation; },
      get pageViewport() { return target().pageViewport; },
      set pageViewport(value) { target().pageViewport = value; },
      get paletteDragging() { return paletteDragging; },
      get previews() { return previews; },
      get resetWorkspaceEditors() { return activeBook.session === session ? resetWorkspaceEditors : () => {}; },
      get saveTemplate() { return activeBook.session === session ? saveTemplate : async () => true; },
      get selection() { return selection; },
      get settings() { return settings; },
      get shapeView() { return shapeView; },
      get sideEditor() { return sideEditor; },
      get sideEditorOpen() { return sideEditorOpen; },
      get tauriAvailable() { return tauriAvailable; },
      get tool() { return tool; },
      set tool(value) { tool = value; },
      get windowCloseInProgress() { return windowClose.closing; },
    });

    const selection = createSelection({
      get regionBounds() { return region ? {left:region.x,top:region.y,right:region.x+region.width,bottom:region.y+region.height} : null; },
      get activeInkLayerId() { return session.activeInkLayerId; },
      set activeInkLayerId(value) { session.activeInkLayerId = value; },
      get activeInkLayerPath() { return session.activeInkLayerPath; },
      set activeInkLayerPath(value) { session.activeInkLayerPath = value; },
      get activePageId() { return session.activePageId; },
      get activeSnapshot() { return session.activeSnapshot; },
      addCopiedGroups: (groups) => session.addCopiedGroups(groups),
      set activeSnapshot(value) { session.activeSnapshot = value; },
      get changeStrokes() { return session.changeStrokes; },
      get closeToolCard() { return closeToolCard; },
      get editContext() { return session.editContext; },
      get images() { return session.images; },
      set images(value) { session.images = value; },
      get message() { return message; },
      get navigation() { return target().navigation; },
      get nextReadingOrder() { return session.nextReadingOrder; },
      get nextVisualZIndex() { return session.nextVisualZIndex; },
      get pageFrame() { return target().pageFrame; },
      get pageInputLocked() { return session.pageInputLocked; },
      get pointerMapping() { return pointerMapping; },
      get queueCommit() { return session.queueCommit; },
      get root() { return session.root; },
      get scheduleInkCommit() { return session.scheduleInkCommit; },
      get selectedShapes() { return selectedShapes; },
      get settings() { return settings; },
      get shapes() { return session.shapes; },
      set shapes(value) { session.shapes = value; },
      get status() { return session.status; },
      set status(value) { session.status = value; },
      get strokes() { return session.strokes; },
      set strokes(value) { session.strokes = value; },
      get tauriAvailable() { return tauriAvailable; },
      get tool() { return tool; },
      set tool(value) { tool = value; },
      get typstBlocks() { return session.typstBlocks; },
      set typstBlocks(value) { session.typstBlocks = value; },
      get workspace() { return target().workspace; },
      set workspace(value) { target().workspace = value; },
      get zooming() { return target().navigation.zooming; },
      get zoom() { return target().zoom; },
      set zoom(value) { target().zoom = value; },
    }, clipboard);

    // The page being edited renders through the same surface as its neighbours, so its state is
    // projected into the same view model they use.
    const activeBlockViews: BlockView[] = $derived(
      selection.previewBlocks.map(({ transform, result: _result, ...block }) => ({ ...block, ...transform })),
    );

    const activeResults: Record<string, TypstCompileResult | null> = $derived(
      Object.fromEntries([
        ...session.typstBlocks.map((block) => [block.id, block.result] as const),
        ...(session.pageTypst ? [[session.pageTypst.id, session.pageTypst.result] as const] : []),
      ]),
    );


    async function compileTypst(id: string, request: TypstCompileRequest) {
      const requestRoot = session.root, requestGeneration = session.notebookGeneration, pageId = session.activePageId;
      const result = await previews.compile({ root: requestRoot, pageId, blockId: id,
        current: () => session.root === requestRoot && session.notebookGeneration === requestGeneration && session.activePageId === pageId }, request, true);
      if (!result) return;
      if (session.pageTypst?.id === id) session.pageTypst = { ...session.pageTypst, result };
      else session.typstBlocks = session.typstBlocks.map(block => block.id === id ? { ...block, result } : block);
    }

    function shapeView(draft: ShapeDraft, overrides: Partial<ShapeView> = {}): ShapeView {
      return {
        id: crypto.randomUUID(),
        x: draft.x,
        y: draft.y,
        rotation: draft.rotation,
        scale: 1,
        zIndex: session.nextVisualZIndex(),
        readingOrder: session.nextReadingOrder(),
        geometry: draft.geometry,
        style: draft.style,
        ...overrides,
      };
    }

    return {
      session, selection, compileTypst,
      get activeBlockViews() { return activeBlockViews; },
      get activeResults() { return activeResults; },
      dispose() { previews.dispose(); session.dispose(pdf?.root === session.root); selection.dispose(); },
    };
  }

  let side = $state<Side>(0);
  let split = $state(false);
  let pdf = $state<Extract<SplitTarget, {kind: "pdf"}>>();
  import { releasePdfDocuments } from "../pdf/document";
  // A PDF may outlive its notebook when the editable pane changes.
  $effect(() => {
    const owner = pdf?.root;
    return () => {
      if (owner && !bookAt(owner)) void releasePdfDocuments(owner);
    };
  });
  let chooser = $state<Side | null>(null);
  let changingSplit = $state(false);
  let secondaryBook = $state.raw<Book>();
  const firstView: View = createView(() => firstBook);
  const secondView: View = createView(() => secondaryBook ?? firstBook);
  function newBook(): Book {
    let book!: Book;
    const stop = $effect.root(() => { book = createBook(); });
    const dispose = book.dispose;
    book.dispose = () => { stop(); dispose(); };
    return book;
  }
  const clipboard = createWorkspaceClipboard();
  let firstBook = $state.raw<Book>(newBook());
  const activeBook: Book = $derived(side === 1 && secondaryBook ? secondaryBook : firstBook);
  const activeView: View = $derived(side === 1 ? secondView : firstView);
  const session = $derived(activeBook.session);
  const selection = $derived(activeBook.selection);
  // Calculation documents and editor states are already keyed by notebook root.
  const calculations = createCalculationWorkspace(
    (pageId, document, action, root) => bookAt(root)?.session.calculationSaved(pageId, document, action, root),
    (pageId, value, root) => bookAt(root)?.session.calculationHeight(pageId, value, root),
  );
  const mountCalculationEditor = calculations.mountEditor;
  const navigation = $derived(activeView.navigation);
  const pageViewport = $derived(activeView.pageViewport);
  const pageFrame = $derived(activeView.pageFrame);
  const workspace = $derived(activeView.workspace);
  let paletteWorkspace = $state<HTMLElement>();
  function liveBooks() { return secondaryBook ? [firstBook, secondaryBook] : [firstBook]; }
  function bookAt(root: string) { return liveBooks().find(b => b.session.root === root); }
  async function rememberViews() {
    if (!tauriAvailable) return;
    try {
      await recordNotebookSession(firstBook.session.openTabs.map(t => t.root), session.root);
    } catch (error) {
      session.status = notice("workspace.couldNotOpenTheNotebook", {value1: message(error)});
    }
  }

  function pickPane(which: Side | null) {
    if (!changingSplit) chooser = which;
  }
  function inPicker(event: Event) {
    return event.target instanceof Element && !!event.target.closest(".picker-body");
  }
  function pasteIntoActive(event: ClipboardEvent) { if (!inPicker(event)) void selection.handlePaste(event); }
  function resetBookContext() {
    resetWorkspaceEditors();
    aiPanelOpen = false;
    codexSelection = null;
    region = null;
    dismissPath();
  }
  function activateSide(next: Side) {
    if (chooser === next || side === next || !split || pdf || changingSplit) return;
    if (secondaryBook) {
      // No source editor or assistant attachment is transferred to a different root.
      if (sideEditorStyle) {
        session.status = notice("split.finishEditor");
        return;
      }
      resetBookContext();
    }
    side = next;
    selection.scheduleSelectionToolbar();
    navigation.unlockPageFocus();
    session.scheduleFocus(0);
  }

  async function saveAll() {
    let saved = true;
    for (const book of liveBooks()) {
      if (!await book.session.persistForClose()) saved = false;
    }
    return saved;
  }
  function lockBooks() {
    const releases = liveBooks().map(book => book.session.holdPageInput());
    return () => releases.forEach(release => release());
  }
  async function switchView(change: () => Promise<boolean>) {
    if (changingSplit || windowClose.closing || liveBooks().some(b => b.session.busy)) return false;
    if (sideEditorStyle) {
      session.status = notice("split.finishEditor");
      return false;
    }
    const before = activeBook;
    changingSplit = true;
    const unlock = lockBooks();
    try {
      if (tauriAvailable && !await saveAll()) return false;
      const changed = await change();
      if (before !== activeBook) resetBookContext();
      return changed;
    } finally {
      unlock();
      changingSplit = false;
    }
  }
  function watchViewport(node: HTMLElement, view: View) {
    // When the page fits, its frame stays centered in the content box. The pan
    // gutter is still real scrollable space outside that box.
    let width = 0;
    let frame = 0;
    const observer = new ResizeObserver(() => {
      if (!node.clientWidth) return;
      const next = node.clientWidth;
      const paper = node.querySelector<HTMLElement>(".page-frame");
      if (paper && width !== next) {
        const gutter = node.firstElementChild ? parseFloat(getComputedStyle(node.firstElementChild).paddingLeft) : 0;
        const center = (size:number) => gutter + Math.max(0, paper.offsetWidth - size) / 2;
        node.scrollLeft = center(next) + (width ? node.scrollLeft - center(width) : 0);
      }
      width = next;
    });
    observer.observe(node);
    const update = () => {
      if (frame || !split) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        const id = (view === firstView ? firstBook : secondaryBook ?? firstBook).session.centerPage(node);
        if (id) view.visibleId = id;
      });
    };
    view.updateTitle = update;
    node.addEventListener("scroll", update);
    return { destroy() { if (view.updateTitle === update) view.updateTitle = undefined; observer.disconnect(); cancelAnimationFrame(frame); node.removeEventListener("scroll", update); } };
  }
  function reveal(view: View, pageId: string) {
    const page = view.pageViewport?.querySelector<HTMLElement>(`[data-page-id="${CSS.escape(pageId)}"]`);
    if (page) {
      view.visibleId = pageId;
      page.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
    }
  }
  function titleFor(book: Book, view: View) {
    const n = book.session.pageEntries.findIndex(entry => entry.id === view.visibleId);
    const status = book.session.transactionFailed ? $t("workspace.needsAttention") : pending(book.session) ? $t("workspace.localSaving") : "";
    return (status ? status + " · " : "") + book.session.notebookTitle + " · " + $t("workspace.page", { value2: n >= 0 ? n + 1 : book.session.activePageNumber() });
  }

  async function chooseView(target: SplitTarget, destination: Side = chooser ?? 1) {
    return switchView(async () => {
      const current = firstBook;
      const right = secondaryBook ?? current;
      let next = bookAt(target.root);
      if (!next) {
        const candidate = newBook();
        candidate.session.openTabs = [...current.session.openTabs];
        if (!await candidate.session.openNotebookAt(target.root, { skipCurrentPersist: true, background: true })) {
          candidate.dispose();
          return false;
        }
        next = candidate;
        current.session.openTabs = next.session.openTabs;
      }
      const previous = liveBooks();
      if (destination === 0) {
        firstBook = next;
        secondaryBook = pdf || right === next ? undefined : right;
      } else {
        pdf = target.kind === "pdf" ? target : undefined;
        secondaryBook = pdf || next === current ? undefined : next;
        split = true;
      }
      if (secondaryBook) secondaryBook.session.openTabs = firstBook.session.openTabs;
      if (pdf || (side === destination && target.kind === "book")) side = 0;
      chooser = null;
      await tick();
      for (const book of previous) if (!liveBooks().includes(book)) book.dispose();
      if (!pdf || destination === 0) {
        const view = destination === 0 ? firstView : secondView;
        const id = target.kind === "page" ? target.id : next.session.activePageId;
        reveal(view, id);
        if (view === activeView) {
          view.navigation.unlockPageFocus();
          next.session.scheduleFocus(0);
        }
      }
      await rememberViews();
      return true;
    });
  }

  async function closeView(closing: Side) {
    return switchView(async () => {
      const keepRight = closing === 0 && !pdf;
      const scroll = secondView.pageViewport;
      const position = scroll && { top: scroll.scrollTop, left: scroll.scrollLeft };
      const discarded = keepRight && secondaryBook ? firstBook : secondaryBook;
      if (keepRight && secondaryBook) firstBook = secondaryBook;
      secondaryBook = undefined;
      side = 0;
      chooser = null;
      split = false;
      pdf = undefined;
      if (keepRight) {
        firstView.zoom = secondView.zoom;
        firstView.visibleId = secondView.visibleId;
      }
      await tick();
      discarded?.dispose();
      if (keepRight && position) firstView.pageViewport?.scrollTo(position);
      firstView.navigation.unlockPageFocus();
      firstBook.session.scheduleFocus(0);
      await rememberViews();
      return true;
    });
  }

  async function selectTab(root: string) {
    chooser = null;
    if (split) {
      if (root === firstBook.session.root || root === secondaryBook?.session.root) {
        activateSide(root === firstBook.session.root ? 0 : 1);
        return true;
      }
      if (!await closeView(1)) return false;
    }
    return firstBook.session.openNotebookAt(root);
  }
  async function closeTab(root: string) {
    chooser = null;
    if (split && bookAt(root) && !await closeView(root === firstBook.session.root && secondaryBook ? 0 : 1)) return;
    await firstBook.session.closeNotebookTab(root);
    if (secondaryBook) secondaryBook.session.openTabs = firstBook.session.openTabs;
  }
  async function showLibrary() {
    chooser = null;
    if (!split || await closeView(1)) await firstBook.session.showLibrary();
  }


  import { openPage as readHelperPage } from "../ipc/notebook";
  let summaryDraft = $state<{ pageId: string; prompt: string; version: number }>();
  // Raw: these hold whole page snapshots, and the helper preview reads every stroke (see InkSurface).
  let helperPages = $state.raw<import("../helper/PageAttachments.svelte").AttachmentPage[]>([]);
  const helperPageIds = $derived(session.pageEntries.map(entry => entry.id).join("\n"));
  $effect(() => {
    if (!aiPanelOpen) return;
    const root = session.root, entries = helperPageIds;
    const cached = untrack(() => helperPages);
    helperPages = entries.split("\n").filter(Boolean).map((id, index) => ({ ...(cached.find(p => p.id === id && p.root === root && !p.unavailable) ?? { id, root, title: "", calculation: false, loading: true, unavailable: true }), number: index + 1 }));
    let disposed = false;
    void (async () => {
      for (const [index, id] of entries.split("\n").filter(Boolean).entries()) {
        const snapshot = await readHelperPage(root, id).catch(() => null);
        if (disposed || session.root !== root) return;
        const page = { id, snapshot: snapshot ?? undefined, root, number: index + 1, title: snapshot ? withPagePreset(pageTypstViewFromSnapshot(snapshot)?.source ?? blockViewsFromSnapshot(snapshot)[0]?.source ?? "", null).split(/\r?\n/).find(line => line.trim())?.replace(/^=+\s*/, "").trim().slice(0, 80) ?? "" : "", calculation: Boolean(snapshot?.page.calculation), unavailable: !snapshot };
        helperPages = helperPages.map(p => p.id === id ? page : p);
      }
    })();
    return () => { disposed = true; };
  });
  $effect(() => {
    const snapshot = session.activeSnapshot, root = session.root;
    if (!aiPanelOpen || !snapshot) return;
    helperPages = untrack(() => helperPages.map(p => p.id === snapshot.page.id && p.root === root ? { ...p, snapshot } : p));
  });
  /** The toolbar button: opens the panel, starting a chat on the active page when none is open. */
  function toggleAiPanel() {
    if (aiPanelOpen) { aiPanelOpen = false; return; }
    // The button stays while AI is on; a helper that failed to start says why instead of vanishing.
    if (!$helper?.enabled || !$helper.listening) { session.status = notice("codex.helper_unavailable"); return; }
    if (!codexSelection && $codexStatus?.available && !session.pageInputLocked) askAboutPage();
    aiPanelOpen = true;
  }
  /** Opens the assistant with the active page attached; a Python page shares its cells. */
  function askAboutPage() {
    region = null;
    editorEntry = undefined;
    const pageId = session.activePageId;
    codexSelection = { share: { root: session.root, pageId, objectIds: [], strokeIds: [], cropPt: { x: 0, y: 0, width: session.activeGeometry.widthPt, height: session.activeGeometry.heightPt }, sessionIds: null }, anchor: { left: 0, top: 0 } };
    summaryDraft = { pageId, prompt: "", version: (summaryDraft?.version ?? 0) + 1 };
    aiPanelOpen = true;
  }
  let region = $state<import("../ipc/helper").CropPt | null>(null);
  $effect(() => { session.activePageId; session.root; region = null; });
  let cropVersion = $state(0);
  function helperLasso(polygon: import("../geometry/coordinates").Point[], ids: string[]) {
    selection.lassoSelection(polygon, ids);
    region = !ids.length && !selection.lassoObjectIds.length ? pdfRegion(polygon, session.activeGeometry, session.activeBackground.kind === "pdf", session.activeSnapshot?.page.objects ?? []) : null;
    if (aiPanelOpen && !codexSelection) { const share = selectedHelperPayload(); if (share) { codexSelection = {share,anchor:{left:0,top:0}}; cropVersion++; } }
  }
  let activityOpen = $state(false);
  let aiPanelOpen = $state(false);
  let aiWaiting = $state(false);
  $effect(() => { if (!settings.aiHelper.enabled) { aiPanelOpen = false; activityOpen = false; codexSelection = null; } });
  // Background handwriting recognition for search (ADR 0056): one paced indexer per open
  // notebook, held off by any input, so recognition never competes with the pen.
  $effect(() => {
    const root = session.root;
    if (!root || !tauriAvailable || settings.handwritingIndex === "off") return;
    const pluggedOnly = settings.handwritingIndex === "plugged";
    const indexer = createHandwritingIndexer({
      step: (prefer) => indexHandwriting(root, prefer, pluggedOnly),
      preferredPage: () => untrack(() => session.activePageId) || null,
      enabled: () => session.root === root,
    });
    const input = () => indexer.input();
    const listen = { capture: true, passive: true };
    for (const type of ["pointerdown", "pointerup", "keydown"]) window.addEventListener(type, input, listen);
    indexer.start();
    return () => {
      indexer.stop();
      for (const type of ["pointerdown", "pointerup", "keydown"]) window.removeEventListener(type, input, listen);
    };
  });
  function helperError() { session.status = notice("helper.error"); }
  let codexSelection = $state<{ share: SharePayload; anchor: { left: number; top: number } } | null>(null);
  $effect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.ctrlKey && event.shiftKey && event.code === "Space" && (event.target as HTMLElement)?.closest(".cm-editor") && calculations.selected?.root === session.root && calculations.selected.pageId === session.activePageId && session.activeSnapshot?.page.calculation && codexAction) {
        event.preventDefault(); event.stopPropagation();
        const ref = session.activeSnapshot.page.calculation;
        void askCellAI(calculations.selected.cellId, calculations.cellsFor(session.root, ref).map(c => c.id));
      }
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  });
  let cellEntry = $state<CellEntry>();
  $effect(() => {
    if (cellEntry && (cellEntry.root !== session.root ||
      !session.notebookManifest?.pages.some(page => page.id === cellEntry?.pageId) ||
      cellEntry.pageId === session.activePageId && (session.activeSnapshot?.page.calculation?.id !== cellEntry.grant.calculationId || session.activeSnapshot?.page.calculation?.partId !== cellEntry.grant.partId))) cellEntry = undefined;
  });
  function askSelectedCellAI() {
    const ref = session.activeSnapshot?.page.calculation;
    if (!ref || !calculations.selected || calculations.selected.root !== session.root || calculations.selected.pageId !== session.activePageId) return;
    if (!codexAction) { void explainAISetup(); return; }
    void askCellAI(calculations.selected.cellId, calculations.cellsFor(session.root, ref).map(c => c.id));
  }
  async function askCellAI(cellId: string, ordered: string[]) {
    const root = session.root, pageId = session.activePageId;
    const reference = session.activeSnapshot?.page.calculation;
    if (!reference || !await calculations.flush() || root !== session.root || pageId !== session.activePageId) return;
    cellEntry = { root, pageId, grant: cellGrant(reference.id, reference.partId, ordered, cellId), ordered, focus: calculations.cellFocus(), version: (cellEntry?.version ?? 0) + 1 };
    editorEntry = undefined; summaryDraft = undefined;
    codexSelection = { share: { root, pageId, objectIds: [], strokeIds: [], cropPt: { x: 0, y: 0, width: 1, height: 1 }, sessionIds: null }, anchor: { left: 0, top: 0 } };
    aiPanelOpen = true;
  }
  $effect(() => registerCellApply(async (proposal, result, run) => {
    const reference = session.activeSnapshot?.page.calculation;
    if (!reference || proposal.root !== session.root || proposal.pageId !== session.activePageId) throw new Error("cell_proposal_destination");
    const target = { root: session.root, pageId: session.activePageId, reference };
    if (!calculations.accept(target, result.result)) throw new Error("cell_proposal_stale");
    if (run) await calculations.runCell({ ...target, cellId: result.cellId });
  }, id => {
    const reference = session.activeSnapshot?.page.calculation;
    const index = reference ? calculations.cellsFor(session.root, reference).findIndex(c => c.id === id) : -1;
    return index >= 0 ? $t("calculation.cell", { number: index + 1 }) : id;
  }, async proposal => {
    if (session.root !== proposal.root || session.activePageId !== proposal.pageId || session.pageInputLocked) throw new Error("cell_proposal_destination");
    if (!await calculations.flush()) throw new Error("cell_proposal_persist_failed");
    if (session.root !== proposal.root || session.activePageId !== proposal.pageId) throw new Error("cell_proposal_destination");
  }));
  let editorReturn: (() => void) | undefined;
  let editorEntry = $state<{ focus: import("../helper/editorEntry").EditorFocus | null; pageId?: string; version: number }>();
  async function askEditorAI(focus: import("../helper/editorEntry").EditorFocus | null, inlineId?: string, restore?: () => void) {
    cellEntry = undefined;
    const block = inlineId ? session.typstBlocks.find(b => b.id === inlineId) : sideEditorBlock;
    if (!codexAction || (!inlineId && sideEditorMode !== "edit") || !block || session.pageInputLocked) return;
    const pageText = !inlineId && sideEditorPageText;
    const root = session.root, pageId = session.activePageId, id = block.id;
    try {
      if (!await session.persist()) return;
      if (root !== session.root || pageId !== session.activePageId || (inlineId ? !session.typstBlocks.some(b => b.id === id) : id !== sideEditorBlock?.id) || !codexAction) return;
      const share = editorShare(root, pageId, "edit", inlineId ? session.typstBlocks.find(b => b.id === id) ?? null : sideEditorBlock, pageText,
        { x: 0, y: 0, width: session.activeGeometry.widthPt, height: session.activeGeometry.heightPt });
      if (!share) return;
      summaryDraft = undefined;
      editorEntry = { focus, pageId: pageText ? pageId : undefined, version: (editorEntry?.version ?? 0) + 1 };
      codexSelection = { share, anchor: { left: 0, top: 0 } };
      editorReturn = restore ?? (() => sideEditor?.focus());
      aiPanelOpen = true;
    } catch { helperError(); }
  }
  function selectedHelperPayload(): SharePayload | null {
    const ids = [...new Set([...selection.selectedStrokeIds, ...selection.groupedStrokeIds, ...selection.lassoObjectIds, selection.selectedTypstId, selection.selectedImageId, selection.selectedShapeId].filter((id): id is string => Boolean(id)))];
    const cropPt = selectionCrop(ids, session.strokes, session.images, session.shapes, session.typstBlocks, session.activeGeometry, session.activeSnapshot?.page.objects ?? []) ?? region;
    return cropPt ? { root: session.root, pageId: session.activePageId, ...splitSelection(ids, session.strokes), cropPt, sessionIds: null } : null;
  }
  async function shareWithHelper() {
    const payload = selectedHelperPayload();
    if (!payload) return;
    try { const share = await helperShare(payload); helper.update(s => s ? { ...s, share } : s); }
    catch { helperError(); }
  }
  const codexAction = $derived($helper?.enabled && $codexStatus?.available ? (anchor: { left: number; top: number }) => {
    cellEntry = undefined;
    editorEntry = undefined;
    summaryDraft = undefined;
    const share = selectedHelperPayload();
    if (share && !session.pageInputLocked) { codexSelection = { share, anchor }; aiPanelOpen = true; }
  } : undefined);
  async function explainAISetup() { settingsInitialGroup = "aiHelper"; settingsOpen = true; }
  const shareAction = $derived($helper?.enabled && $helper.listening && $helper.sessions.some(s => s.approved) ? () => void shareWithHelper() : undefined);
  const helperSourceSnapshot = $derived(codexSelection?.share.root === session.root ? codexSelection.share.pageId === session.activePageId ? session.activeSnapshot : helperPages.find(p => p.id === codexSelection?.share.pageId)?.snapshot : null);
  const codexSelectionLabel = $derived(codexSelection?.share.objectIds.length === 1 && !codexSelection.share.strokeIds.length
    ? session.typstBlocks.find(block => block.id === codexSelection?.share.objectIds[0])?.source.replace(/\s+/g, " ").trim().slice(0, 120)
    : undefined);

  // Preview requests and template drafts have instance-local owners in lib/editor.

  const ERASER_SIZE_OPTIONS = $derived([
    { id: "small" as const, label: $t("workspace.small"), diameter: 12 },
    { id: "medium" as const, label: $t("workspace.medium"), diameter: 18 },
    { id: "large" as const, label: $t("workspace.large"), diameter: 26 },
  ]);
  const collectMetrics = $derived($developerMode);
  let presetBusy = $state(false);
  /** What Windows can recognize here; null until asked, or outside the desktop app. */
  let recognition = $state<RecognitionCapabilities | null>(null);
  /** The ink under review, pinned to the page it came from (ADR 0040). */
  let transcribing = $state<{ root: string; pageId: string; polylines: InkPolylines; bounds: Bounds } | null>(null);
  /** Installed addons' ink-selection commands (ADR 0045), refreshed when availability changes. */
  let addonCommands = $state<SelectionCommand[]>([]);
  /** One explicit addon run, pinned to the page and committed strokes it was started on. */
  let addonRun = $state<{ key: number; root: string; pageId: string; strokeIds: string[]; command: SelectionCommand } | null>(null);
  let addonRuns = 0;
  let contributions = $state.raw<AddonContribution[]>([]);
  let moreTrigger = $state<HTMLButtonElement>();
  let formRun = $state<{ entries: ContributionEntry[]; position?: PagePosition; pageId: string; root: string }>();
  $effect(() => {
    if (formRun && !session.isReviewOnActivePage(formRun)) formRun = undefined;
  });
  function openSettingsFromMenu() {
    moreTrigger?.focus();
    settingsOpen = true;
  }

  const entries = (surface: ContributionEntry["command"]["surface"]) =>
    contributions.filter(addon => addon.enabled).flatMap(addon =>
      addon.commands.filter(command => command.surface === surface).map(command => ({ addon, command })));
  let addonCommandRequest = 0;
  const loadAddonCommands = () => {
    const request = ++addonCommandRequest;
    void addonSelectionCommands().then(found => {
      if (request === addonCommandRequest) addonCommands = found;
    }).catch(() => { /* Keep the last successful list. */ });
    void addonContributions().then(found => {
      if (request === addonCommandRequest) contributions = found;
    }).catch(() => { /* Keep the last successful list. */ });
  };
  let zoom = $derived(activeView.zoom);
  let tool = $state<InkTool>("pen");
  let activeAddonTool = $state<{ addonId: string; toolId: string } | null>(null);
  const addonTools = $derived(contributions.filter((addon) => addon.enabled)
    .flatMap((addon) => (addon.tools ?? []).map((tool) => ({ addon, tool }))));
  const visibleAddonTools = $derived(addonTools.filter(({ addon, tool }) =>
    !settings.hiddenTools.includes(addonPaletteId(addon.addonId, tool.id))));
  const selectedAddonTool = $derived(visibleAddonTools.find(({ addon, tool }) =>
    addon.addonId === activeAddonTool?.addonId && tool.id === activeAddonTool.toolId));
  const toolSettings = $derived(selectedAddonTool && {
    ...selectedAddonTool.addon,
    settings: selectedAddonTool.addon.settings.filter((field) => selectedAddonTool.tool.settings.includes(field.id)),
  });
  let addonCard = $state<HTMLElement | null>(null);
  let addonSettingPending = $state(false);
  let addonRailWidth = $state(0);
  let workspaceWidth = $state(0);
  let addonSegmentsWidth = $state(0);
  const horizontalPalette = $derived.by(() => paletteDock === "top" || paletteDock === "bottom");
  const addonSlotId = $derived(selectedAddonTool?.tool.stroke
    ? addonPaletteId(selectedAddonTool.addon.addonId, selectedAddonTool.tool.id) : null);
  const addonSlot = $derived.by(() => addonSlotId ? settings.addonStrokeSlots?.[addonSlotId] : undefined);
  const addonSegments = $derived(toolSettings?.settings.filter(field => {
    const mode = toolFieldPresentation(toolSettings, field, $locale);
    return mode === "icons" || mode === "text-segments";
  }) ?? []);
  // Reserve room for the history controls in a narrow canvas, even when they can be relocated.
  const addonSegmentsInRail = $derived.by(() =>
    fitsAddonSegments(paletteDock, workspaceWidth, addonRailWidth, addonSegmentsWidth));
  const addonCardFields = $derived(toolSettings?.settings.filter(field =>
    !addonSegmentsInRail || !addonSegments.includes(field)) ?? []);

  $effect(() => {
    if (activeAddonTool && (!selectedAddonTool || session.activeCalculation)) {
      activeAddonTool = null;
      closeToolCard();
    }
  });

  function updateAddonSlot(slot: AddonStrokeSlot, recentColors = settings.recentColors) {
    if (!addonSlotId) return;
    changeSettings({ ...settings, recentColors,
      addonStrokeSlots: { ...settings.addonStrokeSlots, [addonSlotId]: slot } });
  }

  async function updateAddonToolField(id: string, value: AddonValue) {
    if (!toolSettings || addonSettingPending) return;
    const addonId = toolSettings.addonId;
    addonSettingPending = true;
    try {
      await setAddonField(addonId, id, value);
      contributions = contributions.map(addon => addon.addonId === addonId
        ? { ...addon, values: { ...addon.values, [id]: value } } : addon);
    } catch {
      session.status = notice("addons.manager.policyFailed");
    } finally {
      addonSettingPending = false;
    }
  }

  function closeAddonCard() {
    const trigger = addonCard;
    closeToolCard();
    trigger?.focus();
  }

  function selectAddonTool(addon: AddonContribution, chosen: AddonTool, tile: HTMLElement) {
    if (activeAddonTool?.addonId === addon.addonId && activeAddonTool.toolId === chosen.id) {
      const open = !addonCard;
      closeToolCard();
      if (open && (chosen.stroke || chosen.settings.length)) {
        addonCard = tile;
      }
      return;
    }
    activateTool("pen");
    closeToolCard();
    const id = addonPaletteId(addon.addonId, chosen.id);
    if (chosen.stroke && !settings.addonStrokeSlots?.[id]) {
      changeSettings({ ...settings, addonStrokeSlots: {
        ...settings.addonStrokeSlots, [id]: defaultAddonStrokeSlot(settings, penPreset - 1),
      } });
    }
    activeAddonTool = { addonId: addon.addonId, toolId: chosen.id };
    session.status = notice("workspace.active", { value1: contributionText(addon, chosen.label, $locale) });
  }
  let strokeMetrics = $state<StrokePerformance[]>([]);
  let compileMs = $state<number | null>(null);
  let zoomFrameMs = $state<number | null>(null);
  let paletteElement = $state<HTMLElement>();
  // Full-height source view beside the canvas. It is a sibling of the canvas region rather than
  // an overlay, so the canvas genuinely narrows — and the palette, which is positioned inside
  // that region, follows the paper instead of colliding with the panel.
  let sideEditorOpen = $state(false);
  /// The page overview and the side editor share the right side of the window, so they never
  /// stack: opening one closes the other.
  let overviewOpen = $state(false);
  const OVERVIEW_ID = "page-overview";
  $effect(() => { if (sideEditorOpen) untrack(() => { overviewOpen = false; }); });

  async function toggleOverview() {
    if (overviewOpen) { overviewOpen = false; return; }
    if (sideEditorOpen) await closeSideEditor();
    if (!sideEditorOpen) overviewOpen = true;
  }

  function closeOverview() {
    overviewOpen = false;
    void tick().then(() => document.getElementById("page-overview-toggle")?.focus());
  }
  let sideEditorStyle = $state(false);
  /// A page template open in the side editor (style mode), instead of the shared notebook style.
  const templateEditor = createTemplateEditing({
    context: () => ({ root: session.root, generation: session.notebookGeneration }),
    show: () => { sideEditorStyle = true; sideEditorOpen = true; void tick().then(() => sideEditor?.focus()); },
    // Rust's preset change notice refreshes previews and the list; only the name is local.
    saved: (template) => {
      session.presets = session.presets.map(preset => preset.importPath === template.path ? { ...preset, name: template.name } : preset);
    },
    report: (message) => { session.status = message; },
  });
  const { open: openTemplate, update: updateTemplate, flush: saveTemplate, close: closeTemplate } = templateEditor;
  function pending(owner: Book["session"]) {
    return owner.pendingTransactions > 0 || owner.inkPending || owner.typstDirty || owner.pendingNeighborPages.size > 0;
  }
  const saveNeedsAttention = $derived(liveBooks().some(book => book.session.transactionFailed) || templateEditor.error !== "");
  const savePending = $derived(liveBooks().some(book => pending(book.session)) || !!templateEditor.draft?.dirty);
  let sideEditorBlockId = $state<string | null>(null);
  let sideEditorPageText = $state(false);
  /// The page a pinned movable block belongs to. Page text instead follows the active page.
  let sideEditorPageId = $state<string | null>(null);
  let sideEditor = $state<{ focus: () => void }>();

  const sideEditorBlock = $derived(
    session.typstBlocks.find((block) => block.id === sideEditorBlockId) ??
      (session.pageTypst?.id === sideEditorBlockId ? session.pageTypst : null),
  );
  const editingPageText = $derived(
    sideEditorOpen && sideEditorPageText && session.pageTypst?.id === sideEditorBlockId,
  );
  /// `edit` when the target is on the page in view, `away` when a movable block is held on
  /// another page, and `none` when the active page has no Page text or no target was picked.
  const sideEditorMode = $derived<"edit" | "style" | "away" | "none">(
    sideEditorStyle ? "style" : sideEditorBlock ? "edit" : sideEditorBlockId ? "away" : "none",
  );
  const sideEditorPageNumber = $derived(
    sideEditorPageId
      ? (session.notebookManifest?.pages.findIndex((page) => page.id === sideEditorPageId) ?? 0) + 1
      : null,
  );

  async function openSideEditor(blockId?: string) {
    if (!(await closeTemplate())) return;
    sideEditorStyle = false;
    if (session.activeCalculation) { await calculations.preparePlacement(); sideEditorOpen = true; return; }
    // An explicit canvas edit still wins. The generic button/shortcut starts with the sustained
    // Page text surface, then falls back to the same movable-block choices as before.
    const remembered = session.typstBlocks.some((block) => block.id === sideEditorBlockId)
      ? sideEditorBlockId
      : null;
    const target = blockId ?? session.pageTypst?.id ?? remembered ?? selection.selectedTypstId ?? session.typstBlocks[0]?.id ?? null;
    sideEditorOpen = true;
    if (target) {
      if (target !== sideEditorBlockId) sideEditorPageId = session.activePageId;
      sideEditorBlockId = target;
      sideEditorPageText = session.pageTypst?.id === target;
      if (session.typstBlocks.some((block) => block.id === target)) {
        selection.selectedTypstId = target;
        selection.selectedImageId = null;
        selection.selectedShapeId = null;
        selection.editingShapeId = null;
      } else if (session.pageTypst?.id === target) {
        selection.selectedTypstId = null;
        selection.selectedImageId = null;
        selection.selectedShapeId = null;
        selection.editingShapeId = null;
      }
    } else if (sideEditorPageText) {
      sideEditorBlockId = null;
      sideEditorPageId = null;
      sideEditorPageText = false;
    }
    // The panel mounts this tick; take the caret once it exists.
    void tick().then(() => sideEditor?.focus());
  }

  function openPageText() {
    if (!session.pageTypst) {
      const hasDefault = session.presets.some((preset) => preset.kind === "default");
      session.pageTypst = {
        id: `${session.activePageId}-page-text`,
        path: `blocks/${session.activePageId}-page.typ`,
        source: hasDefault ? presetHeader() : "",
        result: null,
        zIndex: 0,
        readingOrder: 0,
      };
      session.queueCommit(notice("workspace.createdPageText"));
      session.status = notice("workspace.createdPageText");
    }
    openSideEditor(session.pageTypst.id);
  }

  async function changePagePreset(action: string) {
    const target = session.pageTypst;
    if (!session.root || !target || presetBusy) return;
    // Everything the result may touch is captured before the first await. A page, Page text or
    // notebook switch while a dialog or Rust call is pending aborts the page change; it is
    // never redirected to whatever page is in view by then.
    const captured: PresetTarget = {
      root: session.root, generation: session.notebookGeneration, pageId: session.activePageId,
      pageTextId: target.id, source: target.source,
    };
    const requestedRoot = captured.root;
    const current = () => session.root === requestedRoot && session.notebookGeneration === captured.generation;
    const applyToCapturedPage = (path: string | null) => {
      if (!presetTargetCurrent(captured, { root: session.root, generation: session.notebookGeneration,
        pageId: session.activePageId, pageText: session.pageTypst })) {
        if (current()) session.status = notice("workspace.presetPageChanged");
        return false;
      }
      session.updateTypstSource(captured.pageTextId, withPagePreset(captured.source, path));
      return true;
    };
    presetBusy = true;
    try {
      if (action === "none" || action.startsWith("path:")) {
        applyToCapturedPage(action === "none" ? null : action.slice(5));
      } else if (action === "page:new") {
        const created = await createTypstPreset(requestedRoot);
        if (!current()) return;
        await session.refreshPresets();
        if (created.importPath && applyToCapturedPage(created.importPath)) {
          await openTemplate(created.importPath, created.name);
          session.status = notice("workspace.createdEditItInTheSidePanel", { "name": created.name });
        }
        return;
      } else if (action.startsWith("edit:")) {
        const path = action.slice(5);
        await openTemplate(path, session.presets.find((preset) => preset.importPath === path)?.name ?? $t("workspace.template"));
        return;
      } else if (action === "page:import" || action.startsWith("page:")) {
        const choice = action === "page:import"
          ? await pickTypstPreset()
          : { kind: "builtin", id: action.slice(5) } as PresetChoice;
        if (choice && current()) {
          const installed = await installPageTypstPreset(requestedRoot, choice);
          if (!current()) return;
          await session.refreshPresets();
          if (installed?.importPath) applyToCapturedPage(installed.importPath);
        }
      } else if (action === "default:import" || action.startsWith("default:")) {
        const expectedDefault = session.presets.some((preset) => preset.kind === "default")
          ? await readTypstPreset(requestedRoot, DEFAULT_PRESET_PATH)
          : null;
        const choice = action === "default:import"
          ? await pickTypstPreset()
          : { kind: "builtin", id: action.slice(8) } as PresetChoice;
        if (choice && current()) {
          await setDefaultTypstPreset(requestedRoot, choice, expectedDefault);
          if (!current()) return;
          // Previews refresh through Rust's change notice; the list is awaited for the menu.
          await session.refreshPresets();
          session.status = notice("workspace.updatedTheNotebookTypstPreset");
        }
      }
    } catch (error) {
      if (current()) session.status = notice("workspace.couldNotChangeTheTypstPreset", { "value1": message(error) });
    } finally {
      presetBusy = false;
      void tick().then(() => sideEditor?.focus());
    }
  }

  async function closeSideEditor() {
    if (!(await closeTemplate())) return;
    if (session.activeCalculation) await calculations.preparePlacement();
    sideEditorOpen = false;
  }

  /**
   * Page templates are edited in the side panel's style mode. A template is a notebook file of
   * its own (`styles/…`), shared by every page that imports it, so it is saved straight to that
   * file — debounced while typing — and every page using it re-renders. A half-written template
   * is saved too; pages keep their last good render until it compiles again.
   */

  function toggleSideEditor() {
    if (sideEditorOpen) closeSideEditor();
    else openSideEditor();
  }

  async function openSharedStyle() {
    if (!session.notebookManifest) return;
    if (!(await closeTemplate())) return;
    if (!session.notebookManifest.sharedStylePath) {
      session.notebookManifest = { ...session.notebookManifest, sharedStylePath: "style.typ" };
      session.queueCommit(notice("workspace.createdSharedTypstStyle"));
    }
    sideEditorStyle = true;
    sideEditorOpen = true;
    moreOpen = false;
    void tick().then(() => sideEditor?.focus());
  }

  let paletteDock = $state<PaletteDock>("bottom");
  let paletteDragging = $state(false);
  let penPreset = $state<1 | 2>(1);
  // Tool-specific behaviour, anchored to the selected tool.
  let toolCard = $state<{
    kind: "pen" | "highlighter";
    slot: number;
    anchor: number;
  } | null>(null);
  let shapeCard = $state<{ anchor: number; trigger: HTMLElement } | null>(null);
  let eraserEditor = $state<HTMLElement | null>(null);
  let lassoEditor = $state<HTMLElement | null>(null);
  let paletteEditor = $state<{ kind: "width" | "color"; index: number; anchor: HTMLElement; adding?: boolean } | null>(null);

  function closePaletteEditor() {
    const anchor = paletteEditor?.anchor;
    const kind = paletteEditor?.kind;
    paletteEditor = null;
    void tick().then(() => {
      const fallback = paletteElement?.querySelector<HTMLElement>(kind === "width" ? ".widths button.current" : ".colors button.current");
      (anchor?.isConnected ? anchor : fallback)?.focus();
    });
  }

  function openPaletteEditor(kind: "width" | "color", index: number, anchor: HTMLElement, adding = false) {
    const same = paletteEditor?.kind === kind && paletteEditor.anchor === anchor;
    closeToolCard();
    if (!same) paletteEditor = { kind, index, anchor, adding };
  }

  function closeToolCard() {
    addonCard = null;
    toolCard = null;
    shapeCard = null;
    paletteEditor = null;
    eraserEditor = null;
    lassoEditor = null;
  }

  function closeEraserEditor() {
    const anchor = eraserEditor;
    closeToolCard();
    void tick().then(() => anchor?.isConnected && anchor.focus());
  }

  /// First press selects the tool; pressing the one already held opens its card — the same
  /// select-then-edit gesture the swatches use. Nothing opens by accident mid-sentence.
  /// Picking any tool, even the one already in hand, ends stamping.
  function stopStamp() {
    if (!shapeStamp) return;
    shapeStamp = nextStamp(shapeStamp, { type: "tool" });
    hideShapeGhost();
  }

  function selectOrOpenTool(kind: "pen" | "highlighter", slot: number, tile: HTMLElement) {
    stopStamp();
    const alreadyActive = !activeAddonTool &&
      (kind === "highlighter" ? tool === "highlighter" : tool === "pen" && penPreset === slot);
    if (!alreadyActive) {
      closeToolCard();
      if (kind === "pen") activateTool("pen", slot as 1 | 2);
      else activateTool("highlighter");
      return;
    }
    paletteEditor = null;
    toolCard = toolCard ? null : { kind, slot, anchor: swatchAnchor(tile) };
  }

  function selectEraser(tile: HTMLElement) {
    stopStamp();
    if (tool !== "eraser") {
      closeToolCard();
      activateTool("eraser");
      return;
    }
    const alreadyOpen = eraserEditor === tile;
    closeToolCard();
    if (!alreadyOpen) eraserEditor = tile;
  }

  function selectLasso(tile: HTMLElement) {
    stopStamp();
    if (!keepsSelection(tool)) { closeToolCard(); activateTool("lasso"); return; }
    const alreadyOpen = lassoEditor === tile;
    closeToolCard();
    if (!alreadyOpen) lassoEditor = tile;
  }

  function closeLassoEditor() {
    const anchor = lassoEditor;
    closeToolCard();
    void tick().then(() => anchor?.isConnected && anchor.focus());
  }

  function selectOrOpenShape(tile: HTMLElement) {
    stopStamp();
    paletteEditor = null;
    if (tool !== "shape") {
      closeToolCard();
      activateTool("shape");
      return;
    }
    shapeCard = shapeCard ? null : { anchor: swatchAnchor(tile), trigger: tile };
    toolCard = null;
  }

  function selectPlainTool(activate: () => void) {
    stopStamp();
    closeToolCard();
    activeAddonTool = null;
    activate();
  }

  const paletteCommands: Record<PaletteCommand, (tile: HTMLElement) => void> = {
    "pen-1": (tile) => selectOrOpenTool("pen", 1, tile),
    "pen-2": (tile) => selectOrOpenTool("pen", 2, tile),
    highlighter: (tile) => selectOrOpenTool("highlighter", 1, tile),
    shape: selectOrOpenShape,
    eraser: selectEraser,
    lasso: selectLasso,
    "page-text": () => selectPlainTool(() => editingPageText ? closeSideEditor() : openPageText()),
    "typst-block": () => selectPlainTool(session.addTypstBlock),
  };

  function activePaletteCommand(): PaletteCommand {
    if (tool === "pen") return penPreset === 1 ? "pen-1" : "pen-2";
    if (tool === "highlighter" || tool === "shape" || tool === "eraser") return tool;
    return "lasso";
  }

  const activePaletteCommands = $derived<PaletteCommand[]>([
    activePaletteCommand(),
    ...(editingPageText ? (["page-text"] as const) : []),
  ]);
  const expandedPaletteCommand = $derived<PaletteCommand | null>(
    toolCard || shapeCard || eraserEditor || lassoEditor ? activePaletteCommand() : null,
  );

  /// Which quick controls the pocket carries for the tool in hand. Absent for tools that have
  /// nothing to set, so the rail shrinks back to bare tiles rather than showing an empty tray.
  const selectedShape = $derived(session.shapes.find((shape) => shape.id === selection.selectedShapeId) ?? null);
  const selectedShapeCaps = $derived(selectedShape && supportsShapeCaps(selectedShape.geometry) ? {
    startCap: selectedShape.style.startCap,
    endCap: selectedShape.style.endCap,
    onChange: changeSelectedShapeCap,
  } : undefined);

  function changeSelectedShapeCap(end: "startCap" | "endCap", cap: ShapeCap) {
    if (!selectedShape || !supportsShapeCaps(selectedShape.geometry)) return;
    const style = { ...selectedShape.style };
    if (cap === "none") delete style[end];
    else style[end] = cap;
    session.changeShape({ ...selectedShape, style });
  }

  const selectedShapes = $derived(session.shapes.filter(shape => shape.id === selection.selectedShapeId || selection.lassoObjectIds.includes(shape.id)));
  /// Whether the pocket edits a selection rather than the pen (specs/qol-wave.md section 2).
  const restyling = $derived(!activeAddonTool && (selection.selectedInk.length > 0 || selectedShapes.length > 0));
  const paletteContext = $derived<"ink" | "eraser" | null>(
    restyling || tool === "pen" || tool === "highlighter" || tool === "shape"
      ? "ink"
      : tool === "eraser"
        ? "eraser"
        : null,
  );

  function swatchAnchor(chip: HTMLElement): number {
    const bar = chip.closest(".instrument-palette");
    if (!bar) return 0;
    const chipBox = chip.getBoundingClientRect();
    const barBox = bar.getBoundingClientRect();
    const vertical = paletteDock === "left" || paletteDock === "right";
    return vertical
      ? chipBox.top + chipBox.height / 2 - barBox.top
      : chipBox.left + chipBox.width / 2 - barBox.left;
  }
  let moreOpen = $state(false);
  let inheritedPaper = $state<PageDefaults | null>(null);
  let addPageToneChanged = $state(false);
  $effect(() => {
    if (!addPageOpen) { addPageToneChanged = false; return; }
    inheritedPaper = null;
    const pageId = session.activePageId;
    const position: PagePosition = addPageWhere === "last" ? { kind: "last" } : { kind: addPageWhere, pageId };
    let cancelled = false;
    void session.paperBefore(position).then(paper => { if (!cancelled) inheritedPaper = paper; }).catch(() => {});
    return () => { cancelled = true; };
  });
  let backgroundOpen = $state(false);
  let backgroundToneChanged = $state(false);
  function toggleBackground() {
    addPageOpen = false;
    backgroundToneChanged = false;
    const background = session.activeBackground;
    const color = background.kind === "template" ? background.template.backgroundColor : background.kind === "plain" ? background.color : "";
    addPageToneId = PAPER_TONES.find(tone => tone.backgroundColor.toLowerCase() === color.toLowerCase())?.id ?? PAPER_TONES[0].id;
    backgroundOpen = !backgroundOpen;
  }
  let backgroundTrigger = $state<HTMLButtonElement>();
  function closeBackground() {
    backgroundOpen = false;
  }
  let addPageOpen = $state(false);
  let addPageTrigger = $state<HTMLButtonElement>();
  let exportOpen = $state(false);
  let exportTrigger = $state<HTMLButtonElement>();
  // Remembered across openings for the session, so a repeated export is the button plus Enter.
  let exportChoice = $state<ExportChoice>({ scope: "notebook", pages: "", include: { ...INCLUDE_EVERYTHING }, splitCalculationsA4: false });
  // Remembered across openings: inserting a run of pages before the current one should not mean
  // re-picking "Before" every single time.
  let addPageWhere = $state<AddPageWhere>("after");
  /** Paper colour the picker is showing. Remembered for the same reason the position is. */
  let addPageToneId = $state(PAPER_TONES[0].id);
  let addPageSizeId = $state(DEFAULT_PAGE_SIZE.id);
  let addPageOrientation = $state<Orientation>("portrait");
  const addPageGeometry = $derived(
    geometryOf(
      PAGE_SIZES.find((size) => size.id === addPageSizeId) ?? DEFAULT_PAGE_SIZE,
      addPageOrientation,
    ),
  );
  let metricsOpen = $state(false);

  let settings = $state<AppSettings>(structuredClone(DEFAULT_SETTINGS));

  const toolCardPreset = $derived(
    toolCard?.kind === "highlighter"
      ? settings.highlighter
      : settings.penPresets[(toolCard?.slot ?? 1) - 1],
  );

  function updateToolPreset(next: PenPreset) {
    if (!toolCard) return;
    const slot = toolCard.slot;
    if (toolCard.kind === "highlighter") changeSettings({ ...settings, highlighter: next });
    else
      changeSettings({
        ...settings,
        penPresets: settings.penPresets.map((preset, index) =>
          index === slot - 1 ? next : preset,
        ),
      });
  }
  let addonsOpen = $state(false);
  let shapePanelOpen = $state(false);
  let shapePanelTrigger = $state<HTMLButtonElement>();
  /** The tile being stamped: every tap on a page places one copy until this is cleared. */
  let shapeStamp = $state<ShapeChoice | null>(null);
  let shapeRecent = $state<string[]>(loadRecent());
  let shapeFailure = $state<UiText | null>(null);
  let packs = $state.raw<ContentPack[]>([]);
  let packsLoaded = $state(false);
  let packRequest = 0;
  const themes = $derived(installedThemes(packs, $locale));
  const themeTokens = $derived(themes.find(theme => theme.value === settings.themeId)?.tokens);
  const packPalettes = $derived(packs.flatMap(pack => pack.palettes.map(palette => ({
    name: packText(pack, palette.label, $locale), colors: palette.colors,
  }))));

  async function loadPacks() {
    const request = ++packRequest;
    try {
      const found = await contentPacks();
      if (request !== packRequest) return;
      packs = found;
      packsLoaded = true;
    } catch { /* Keep the last successful view during a transient IPC failure. */ }
  }

  $effect(() => {
    if (themeTokens) return applyTheme(document.documentElement.style, themeTokens);
  });
  $effect(() => {
    if (settingsReady && packsLoaded && settings.themeId && !themeTokens) {
      changeSettings({ ...settings, themeId: "" });
    }
  });

  const shapeShelves = $derived(shapeLibraries(packs, $locale));
  const shapePanelAvailable = $derived(shapeShelves.length > 0 && session.pageOpen && Boolean(session.root));
  const shapePen = () => settings.penPresets[penPreset - 1] ?? DEFAULT_SETTINGS.penPresets[0];
  const stampItem = $derived(shapeStamp
    ? shapeShelves.flatMap(shelf => shelf.items).find(row => sameShape(row.choice, shapeStamp))?.item ?? null
    : null);

  function toggleShapePanel() {
    if (shapePanelOpen) { closeShapePanel(); return; }
    addPageOpen = false;
    closeToolCard();
    shapeFailure = null;
    shapePanelOpen = true;
  }

  function closeShapePanel() {
    shapePanelOpen = false;
    shapeStamp = nextStamp(shapeStamp, { type: "close" });
    hideShapeGhost();
    void tick().then(() => shapePanelTrigger?.focus());
  }

  $effect(() => {
    if (!shapePanelAvailable && shapePanelOpen) { shapePanelOpen = false; shapeStamp = null; hideShapeGhost(); }
  });
  $effect(() => { if (session.activeCalculation || (shapeStamp && !stampItem)) shapeStamp = null; });

  /// Docked above or below the palette's band, never over the palette itself.
  let shapePanelInset = $state({ top: 12, bottom: 12 });
  function measureShapePanelInset() {
    const area = workspace?.getBoundingClientRect();
    const bar = paletteElement?.getBoundingClientRect();
    if (!area || !bar || paletteDock === "left" || paletteDock === "right") shapePanelInset = { top: 12, bottom: 12 };
    else if (paletteDock === "bottom") shapePanelInset = { top: 12, bottom: Math.max(12, area.bottom - bar.top + 12) };
    else shapePanelInset = { top: Math.max(12, bar.bottom - area.top + 12), bottom: 12 };
  }
  $effect(() => {
    if (!shapePanelOpen || paletteDragging) return;
    void paletteDock;
    void session.activeCalculation;
    void tick().then(measureShapePanelInset);
    window.addEventListener("resize", measureShapePanelInset);
    return () => window.removeEventListener("resize", measureShapePanelInset);
  });

  /// The visible part of the active page, for a placement made from the keyboard.
  function visiblePageCentre() {
    const view = pageViewport?.getBoundingClientRect();
    const frame = pageFrame?.getBoundingClientRect();
    const left = view && frame ? Math.max(view.left, frame.left) : 0;
    const right = view && frame ? Math.min(view.right, frame.right) : 0;
    const top = view && frame ? Math.max(view.top, frame.top) : 0;
    const bottom = view && frame ? Math.min(view.bottom, frame.bottom) : 0;
    return right > left && bottom > top ? navigation.pagePointAt((left + right) / 2, (top + bottom) / 2) : null;
  }

  /// One placement is one Rust insertion and one undo step. `at` is a client point on page
  /// `pageId`; without it the item lands in the middle of what is visible.
  async function placePackShape(choice: ShapeChoice, at: { x: number; y: number; pageId: string } | null, select: boolean, alt = false) {
    if (session.pageInputLocked || !session.root) return;
    shapeFailure = null;
    try {
      if (at && at.pageId !== session.activePageId) {
        await session.activatePage(at.pageId);
        await tick();
        if (session.activePageId !== at.pageId) return;
      }
      if (session.activeCalculation) return;
      let point = at ? dropPoint(navigation, pageFrame?.getBoundingClientRect(), at.x, at.y) : visiblePageCentre();
      if (at && !point) return;
      const item = shapeShelves.flatMap(shelf => shelf.items).find(row => sameShape(row.choice, choice))?.item;
      if (at && point && item) point = placementPoint(item, point, alt).point;
      hideShapeGhost();
      const pen = shapePen();
      await session.insertContentShape({ ...choice, scale: 1, point: point ?? undefined, penColor: pen.color, penWidthPt: pen.widthPt }, select);
      shapeRecent = rememberShape(shapeRecent, choice);
      saveRecent(shapeRecent);
    } catch {
      shapeFailure = notice("contentPacks.insertFailed");
    }
  }

  // The ghost follows hover and drags through its style directly, so moving the pointer never
  // touches reactive state or IPC; only which item it shows is state.
  let shapeGhost = $state.raw<PackShape | null>(null);
  let shapeGhostElement = $state<HTMLElement>();
  let shapeGhostAt = { x: 0, y: 0 };
  let shapeDragging = false;
  let shapeDragCancelled = false;
  const placeGhost = (element: HTMLElement | undefined) => {
    if (element) element.style.transform = `translate(${shapeGhostAt.x}px, ${shapeGhostAt.y}px) translate(-50%, -50%)`;
  };
  let placementGuides = $state.raw<SnapGuide[]>([]);
  let placementCache: { item: PackShape; pageId: string; revision: number | undefined; snap: SnapSession } | null = null;
  let ghostFrame = 0;
  function clearPlacementSnap() {
    placementCache = null;
    if (placementGuides.length) placementGuides = [];
  }
  function placementPoint(item: PackShape, point: { x: number; y: number }, alt: boolean) {
    const pageId = session.activePageId, revision = session.activeSnapshot?.page.revision;
    if (!placementCache || placementCache.item !== item || placementCache.pageId !== pageId || placementCache.revision !== revision) {
      placementCache = { item, pageId, revision, snap: beginPlacementSnap(selection.placementSnapFrames(), item) };
    }
    return snapPlacement(placementCache.snap, point, zoom, settings.snapToObjects !== false, alt);
  }
  $effect(() => { session.activePageId; session.root; untrack(hideShapeGhost); return hideShapeGhost; });
  function showShapeGhost(item: PackShape, x: number, y: number, alt = false) {
    cancelAnimationFrame(ghostFrame);
    ghostFrame = requestAnimationFrame(() => {
      ghostFrame = 0;
      shapeGhostAt = { x, y };
      const overActive = stampPage(document.elementFromPoint(x, y)) === session.activePageId;
      const point = overActive ? dropPoint(navigation, pageFrame?.getBoundingClientRect(), x, y) : null;
      if (point) {
        const snapped = placementPoint(item, point, alt);
        const offset = pageToViewport({ x: snapped.point.x - point.x, y: snapped.point.y - point.y }, { pageOriginX: 0, pageOriginY: 0, zoom });
        shapeGhostAt = { x: x + offset.x, y: y + offset.y };
        if (!sameGuides(placementGuides, snapped.guides)) placementGuides = snapped.guides;
      } else clearPlacementSnap();
      if (shapeGhost !== item) shapeGhost = item;
      placeGhost(shapeGhostElement);
    });
  }
  function hideShapeGhost() {
    cancelAnimationFrame(ghostFrame);
    ghostFrame = 0;
    clearPlacementSnap();
    if (shapeGhost) shapeGhost = null;
  }

  /// The page a stamp press lands on, or null when it is on chrome, a control or a cell page.
  function stampPage(target: EventTarget | null): string | null {
    if (!(target instanceof Element) || !target.closest(".page-frame")) return null;
    if (target.closest(".shape-panel, .selection-actions, .page-number, .calculation-stack-item, button, input, textarea, [contenteditable=true], .cm-editor")) return null;
    return target.closest<HTMLElement>("[data-page-id]")?.dataset.pageId ?? null;
  }
  const stampTaps = createTapTracker();
  let stampPointer: number | null = null;
  let stretchPreview = $state.raw<StretchPreview | null>(null);
  const presentedShapes = $derived.by(() => {
    if (!stretchPreview || stretchPreview.group.id !== selection.selectedGroup?.id) return selection.previewShapes;
    const parts = new Map(stretchPreview.shapes.map(shape => [shape.id, shape]));
    return selection.previewShapes.map(shape => parts.get(shape.id) ?? shape);
  });
  let groupPointer: { id: number; x: number; y: number; frame: number; moved: boolean; selected: boolean } | null = null;

  function groupChildAt(event: PointerEvent) {
    const hit = document.elementsFromPoint(event.clientX, event.clientY)
      .map(element => element.closest<HTMLElement | SVGElement>(".active-page .shape-hit, .active-page .typst-block, .active-page .image-object"))
      .find(Boolean);
    return hit?.closest<HTMLElement | SVGElement>("[data-object-id]")?.dataset.objectId ??
      hit?.querySelector<HTMLElement>("[data-object-id]")?.dataset.objectId ?? null;
  }

  function enterSelectedGroup(event?: PointerEvent) {
    const group = selection.selectedGroup;
    if (!group) return false;
    const hit = event ? groupChildAt(event) : group.childIds[0];
    const id = hit && group.childIds.includes(hit) ? hit : undefined;
    if (!selection.enterGroup(id)) return false;
    if (id) void tick().then(() => {
      workspaceElement?.querySelector<SVGElement>(
        `.active-page [data-object-id="${CSS.escape(id)}"] .shape-hit, .active-page .typst-block[data-object-id="${CSS.escape(id)}"] .preview`,
      )?.focus({ preventScroll: true });
    });
    return true;
  }

  function previewGroupPointer(event: PointerEvent) {
    if (!groupPointer) return;
    const dx = event.clientX - groupPointer.x, dy = event.clientY - groupPointer.y;
    if (Math.hypot(dx, dy) >= 4) groupPointer.moved = true;
    if (!groupPointer.moved) return;
    selection.previewMixedTransform(viewportToPage({ x: dx, y: dy }, {
      pageOriginX: 0, pageOriginY: 0, zoom,
    }), 1, { x: 0, y: 0 }, 0, { altKey: event.altKey });
  }

  function surroundPointerDown(event: PointerEvent) {
    // A failed save leaves the page read-only until Retry save or Reopen: a navigating finger
    // still pans and pinches, every other press stops here. Wheel, scroll bars and zoom stay.
    if (session.transactionFailed) {
      if (event.pointerType === "touch" && !navigation.fingerDraws(event)) navigation.workspacePointerDown(event);
      else event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.target instanceof Element && event.target.closest(".stretch-handles")) return;
    selection.noteCanvasPointer(event);
    if (groupPointer) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    const pageId = shapeStamp ? stampPage(event.target) : null;
    if (pageId && (event.pointerType !== "mouse" || event.button === 0)) {
      stampTaps.down(event.pointerId, event.clientX, event.clientY, event.timeStamp, pageId);
      // Pen, mouse and a drawing finger would otherwise write or grab objects. A finger that only
      // navigates keeps its pan, pinch and history taps; it places on lift if it stayed put.
      if (event.pointerType !== "touch" || navigation.fingerDraws(event)) {
        stampPointer = event.pointerId;
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    } else if (shapeStamp && event.pointerType === "touch") stampTaps.cancel();
    const role = pointerRole(event, tool, pointerMapping);
    if (!shapeStamp && !selectedAddonTool && !session.pageInputLocked && event.button === 0 &&
      event.target instanceof Element && event.target.closest(".active-page") &&
      !event.target.closest(".mixed-selection, .control-hit, .helper-crop, .addon-tool-surface") &&
      tool !== "shape" && tool !== "eraser" && tool !== "lasso" &&
      role !== "lasso" && role !== "erase" && (role !== "ignore" || event.pointerType === "touch") &&
      ((event.pointerType !== "pen" && !navigation.fingerDraws(event)) || keepsSelection(tool))) {
      const group = selection.shapeGroupFor(groupChildAt(event));
      if (group && group.id !== selection.enteredGroup?.id) {
        event.preventDefault();
        event.stopPropagation();
        const selected = selection.selectedGroup?.id === group.id;
        navigation.stopTouchInertia();
        selection.selectGroup(group);
        selection.beginMixedTransform();
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        groupPointer = { id: event.pointerId, x: event.clientX, y: event.clientY, frame: 0, moved: false, selected };
        return;
      }
    }
    navigation.workspacePointerDown(event);
  }

  /// An in-page editor that kept focus through a failed save still reads, selects and copies, but
  /// takes no typing, cut, paste or drop until Retry save or Reopen.
  const READING_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown",
    "Tab", "Escape", "Shift", "Control", "Alt", "Meta"]);
  function blockFailedSaveTyping(event: Event) {
    if (!session.transactionFailed) return;
    if (!(event.target instanceof Element) || !event.target.closest(".cm-editor, input, textarea, [contenteditable=true]")) return;
    if (event instanceof KeyboardEvent && (READING_KEYS.has(event.key) ||
      ((event.ctrlKey || event.metaKey) && !event.altKey && ["c", "a"].includes(event.key.toLowerCase())))) return;
    event.preventDefault();
    event.stopPropagation();
  }

  /// A click follows even a prevented press, so the page's own buttons (selection actions, page
  /// arrows, cell controls) stop here too while a failed save is unresolved.
  function blockFailedSaveClick(event: MouseEvent) {
    if (!session.transactionFailed) return;
    event.preventDefault();
    event.stopPropagation();
  }

  function surroundPointerMove(event: PointerEvent) {
    if (event.target instanceof Element && event.target.closest(".stretch-handles")) return;
    if (groupPointer?.id === event.pointerId) {
      event.stopPropagation();
      cancelAnimationFrame(groupPointer.frame);
      groupPointer.frame = requestAnimationFrame(() => previewGroupPointer(event));
      return;
    }
    if (shapeStamp) {
      stampTaps.move(event.pointerId, event.clientX, event.clientY);
      if (!shapeDragging) {
        if (stampItem && event.pointerType !== "touch" && stampPage(event.target)) showShapeGhost(stampItem, event.clientX, event.clientY, event.altKey);
        else hideShapeGhost();
      }
      if (stampPointer === event.pointerId) { event.stopPropagation(); return; }
    }
    navigation.workspacePointerMove(event);
  }

  function surroundPointerEnd(event: PointerEvent) {
    if (event.target instanceof Element && event.target.closest(".stretch-handles")) return;
    if (groupPointer?.id === event.pointerId) {
      event.stopPropagation();
      cancelAnimationFrame(groupPointer.frame);
      const cancelled = event.type !== "pointerup";
      if (!cancelled) previewGroupPointer(event);
      const enter = !cancelled && !groupPointer.moved && groupPointer.selected;
      groupPointer = null;
      selection.endMixedTransform(cancelled);
      if (enter) enterSelectedGroup(event);
      return;
    }
    if (event.type !== "pointerup") hideShapeGhost();
    if (stampTaps.owns(event.pointerId)) {
      const tap = stampTaps.up(event.pointerId, event.clientX, event.clientY, event.timeStamp, event.type !== "pointerup");
      if (tap && shapeStamp) void placePackShape(shapeStamp, { ...tap, x: event.clientX, y: event.clientY }, false, event.altKey);
    }
    if (stampPointer === event.pointerId) {
      stampPointer = null;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    navigation.workspacePointerEnd(event);
  }

  function dragPackShape(drag: ShapeDrag) {
    if (drag.phase === "move") {
      if (shapeDragCancelled) return;
      shapeDragging = true;
      showShapeGhost(drag.row.item, drag.x, drag.y, drag.alt);
      return;
    }
    shapeDragging = false;
    hideShapeGhost();
    const cancelled = shapeDragCancelled;
    shapeDragCancelled = false;
    if (cancelled || drag.phase !== "drop") return;
    const pageId = stampPage(document.elementFromPoint(drag.x, drag.y));
    if (pageId) void placePackShape(drag.row.choice, { x: drag.x, y: drag.y, pageId }, true, drag.alt);
  }
  let addonReturn: HTMLElement | null = null;
  let workspaceElement: HTMLElement;
  function openAddons(fromSettings = false) {
    addonReturn = !fromSettings && document.activeElement instanceof HTMLElement ? document.activeElement : null;
    settingsOpen = false;
    settingsInitialGroup = "appearance";
    addonsOpen = true;
  }
  async function closeAddons() {
    addonsOpen = false;
    await tick();
    (addonReturn?.isConnected ? addonReturn : workspaceElement)?.focus();
  }

  let settingsOpen = $state(false);
  let settingsInitialGroup = $state("appearance");
  let settingsReady = $state(false);
  let settingsSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let settingsSaveQueue: Promise<void> = Promise.resolve();
  let settingsNeedSave = false;
  let settingsVersion = 0;
  let searchOpen = $state(false);
  let showInitialSetup = $state(false);

  /**
   * Where the shelf was when a notebook was opened from it.
   *
   * Held here because `LibrarySurface` is unmounted for as long as a notebook is open. Closing
   * one should return you to the folder you opened it from, not to the library root three levels
   * up — the notebook you just closed is the thing you are most likely to want next to.
   */
  let shelfLocation = $state<ShelfLocation>(SHELF_ROOT);
  let metricsTimer: ReturnType<typeof setTimeout> | undefined;
  let removeCloseListener: (() => void) | undefined;
  let removePresetListener: (() => void) | undefined;
  // Size/reflow/compile updates must not move the controls underneath repeated clicks.
  const typstToolbarAnchor = $derived.by(() => {
    const block = session.typstBlocks.find(candidate => candidate.id === selection.selectedTypstId);
    return block ? `${block.id}:${block.transform.x}:${block.transform.y}:${block.transform.rotation ?? 0}` : null;
  });
  let { onAppNotice }: { onAppNotice?: (message: UiText) => void } = $props();

  async function restartForUpdate() {
    await windowClose.handle({ preventDefault() {} }, async () => {
      await invoke("arm_app_restart", { armed: true });
      try { await getCurrentWindow().destroy(); }
      catch (error) { await invoke("arm_app_restart", { armed: false }); throw error; }
    });
  }

  async function checkUpdatesOnStartup() {
    if (!tauriAvailable || !settings.autoCheckAppReleases) return;
    try {
      const channel = settings.includeBetaReleases;
      const key = channel ? "goodtype.update-check.beta" : "goodtype.update-check.stable";
      const now = Date.now();
      const last = Number(localStorage.getItem(key));
      if (last <= now && now - last < 86_400_000) return;
      localStorage.setItem(key, String(now));
      const offer = await invoke<{ version: string } | null>("check_app_release", { beta: channel });
      if (offer && !destroyed && settings.autoCheckAppReleases && channel === settings.includeBetaReleases) {
        onAppNotice?.(notice("appUpdates.notice", { version: offer.version }));
      }
    } catch { /* Offline startup continues. Manual checks report the error. */ }
  }

  let destroyed = false;
  const windowClose = createWindowCloseHandler({
    saveSettings: flushSettings,
    saveNotebook: saveAll,
    rememberPage: async () => {
      for (const {session: owner} of liveBooks()) {
        if (owner.notebookChosen && owner.root) await recordNotebookPage(owner.root, owner.activePageId).catch(() => {});
      }
      if (split) await rememberViews();
    },
    destroy: async () => { await getCurrentWindow().destroy(); },
    failed: error => { session.status = notice("workspace.theNotebookIsSafeButTheWindow", { value1: message(error) }); },
    holdInput: lockBooks,
    unsaved: () => liveBooks().some(book => book.session.unsavedEdits),
  });

  onMount(() => {
    void initialize();
    window.addEventListener("keydown", historyShortcut);
    // On the window, not on <main>: with focus on the body a paste never reaches <main>.
    window.addEventListener("paste", pasteIntoActive);
    window.addEventListener("resize", onResizeToolbar);
    if (tauriAvailable) {
      void listenPresetChanges(change => { firstBook.session.presetChanged(change); secondaryBook?.session.presetChanged(change); })
        .then(remove => {
          if (destroyed) remove();
          else removePresetListener = remove;
        })
        .catch(() => {});
      void recognitionCapabilities().then(found => (recognition = found)).catch(() => {});
      loadAddonCommands();
      window.addEventListener(ADDON_AVAILABILITY_CHANGED, loadAddonCommands);
      window.addEventListener(ADDON_AVAILABILITY_CHANGED, loadPacks);
      void loadPacks();
      const appWindow = getCurrentWindow();
      void appWindow
        .onCloseRequested(windowClose.handle)
        .then(remove => {
          if (destroyed) remove();
          else removeCloseListener = remove;
        })
        .catch((error) => {
          session.status = notice("workspace.couldNotInstallTheWindowCloseHandler", { "value1": message(error) });
        });
    }
  });
  onDestroy(() => {
    dismissPath();
    destroyed = true;
    clearTimeout(settingsSaveTimer);
    templateEditor.dispose();
    calculations.dispose();
    pdf = undefined;
    for (const book of liveBooks()) book.dispose();
    firstView.navigation.dispose();
    secondView.navigation.dispose();
    if (metricsTimer) clearTimeout(metricsTimer);
    removeCloseListener?.();
    removePresetListener?.();
    window.removeEventListener("keydown", historyShortcut);
    window.removeEventListener("paste", pasteIntoActive);
    window.removeEventListener("resize", onResizeToolbar);
    window.removeEventListener(ADDON_AVAILABILITY_CHANGED, loadAddonCommands);
    window.removeEventListener(ADDON_AVAILABILITY_CHANGED, loadPacks);
  });

  $effect(() => {
    if (!collectMetrics || !tauriAvailable || !session.root || !session.notebookChosen) return;
    const metrics = metricsPayload();
    // Metrics are dev telemetry; batching writes keeps them off the per-stroke path.
    if (metricsTimer) clearTimeout(metricsTimer);
    metricsTimer = setTimeout(() => {
      void writeMetrics(session.root, metrics).catch(() => {});
    }, 1000);
  });

  $effect(() => {
    const selected = region || selection.selectedObjectId() || selection.lassoObjectIds.length > 0 || selection.selectedStrokeIds.length > 0 || selection.groupedStrokeIds.length > 0;
    void typstToolbarAnchor;
    if (!selection.selectedTypstId) {
      void session.images;
      void session.shapes;
      void session.strokes;
    }
    void $t;
    if (navigation.zooming) {
      selection.selectionToolbarPosition = { left: 0, top: 0, ready: false };
      return;
    }
    void zoom;
    void session.activePageId;
    void sideEditorOpen;
    void settings.sideEditorWidth;
    selection.selectionToolbarPosition = { left: 0, top: 0, ready: false };
    if (selected) void tick().then(() => selection.scheduleSelectionToolbar());
  });

  async function initialize() {
    settings = await loadSettings(tauriAvailable);
    setLanguage(settings.uiLanguage);
    settingsReady = true;
    void checkUpdatesOnStartup();
    paletteDock = settings.paletteDock;
    if (!tauriAvailable) {
      session.root = "Browser preview (persistence and real Typst compilation require Tauri)";
      session.applySnapshot(session.buildSnapshot());
      session.openTabs = [{ root: session.root, title: session.notebookTitle }];
      session.notebookChosen = true;
      session.pageOpen = true;
      session.busy = false;
      session.status = notice("workspace.browserPreviewReady");
      return;
    }

    try {
      const [restored, recents] = await Promise.all([
        resumeNotebookSession(),
        listRecentNotebooks(),
      ]);
      session.openTabs = restored.openRoots.map((knownRoot) => ({
        root: knownRoot,
        title: recents.find((entry) => entry.root === knownRoot)?.title ?? session.titleFromRoot(knownRoot),
      }));
      const candidates = [restored.activeRoot, ...restored.openRoots].filter(
        (candidate, index, roots): candidate is string =>
          Boolean(candidate) && roots.indexOf(candidate) === index,
      );
      for (const candidate of candidates) {
        if (await session.openNotebookAt(candidate, { skipCurrentPersist: true })) return;
        session.openTabs = session.openTabs.filter((tab) => tab.root !== candidate);
      }
      await recordNotebookSession(session.openTabs.map((tab) => tab.root), null);
    } catch (error) {
      session.status = notice("workspace.theLastNotebookCouldNotBeReopened", { "value1": message(error) });
    }

    try {
      const recents = await listRecentNotebooks();
      showInitialSetup = recents.length === 0;
    } catch {
      // The recents list is a convenience; failing to read it falls through to the start surface.
    }
    session.busy = false;
  }

  function resetWorkspaceEditors() {
    transcribing = null;
    addonRun = null;
    formRun = undefined;
    templateEditor.reset();
    sideEditorStyle = false;
    sideEditorOpen = false;
    sideEditorBlockId = null;
    sideEditorPageText = false;
    sideEditorPageId = null;
    searchOpen = false;
  }

  function followPageText(id: string | null) {
    if (sideEditorOpen && sideEditorPageText && !sideEditorStyle) {
      sideEditorBlockId = id;
      sideEditorPageId = session.activePageId;
    }
  }

  function changeSettings(next: AppSettings) {
    settings = next;
    setLanguage(next.uiLanguage);
    paletteDock = next.paletteDock;
    const version = ++settingsVersion;
    settingsNeedSave = true;
    if (settingsSaveTimer) clearTimeout(settingsSaveTimer);
    settingsSaveTimer = setTimeout(() => {
      settingsSaveTimer = undefined;
      queueSettingsSave(settings, version);
    }, 400);
  }

  function changeInlineFont(font: string) {
    const block = session.typstBlocks.find(candidate => candidate.id === selection.selectedTypstId);
    if (block) session.updateTypstSource(block.id, withBlockFont(block.source, font));
    changeSettings({ ...settings, inlineTextFont: font });
  }

  function queueSettingsSave(pending: AppSettings, version: number) {
    settingsSaveQueue = settingsSaveQueue.then(async () => {
      try {
        const sanitized = await saveSettings(tauriAvailable, pending);
        if (version === settingsVersion) {
          settings = sanitized;
          setLanguage(sanitized.uiLanguage);
          settingsNeedSave = false;
        }
      } catch (error) {
        session.status = notice("errors.settingsSession", { details: message(error) });
      }
    });
  }

  async function flushSettings(): Promise<boolean> {
    if (settingsSaveTimer) clearTimeout(settingsSaveTimer);
    settingsSaveTimer = undefined;
    if (settingsNeedSave) queueSettingsSave(settings, settingsVersion);
    await settingsSaveQueue;
    return !settingsNeedSave;
  }

  /**
   * The overflow menu, described as data. A new page-level feature — a template picker, a
   * bookmark, rotation — is an entry in this list rather than another branch of markup, which
   * is the point: this menu is where all of them have to surface.
   */
  function menuSections(): MenuSection[] {
    const many = session.pageCount > 1;
    const paper = session.activeBackground;
    if (!session.pageOpen) {
      return [
        {
          title: $t("workspace.notebook"),
          entries: [
            { kind: "action", id: "reopen", label: $t("workspace.reopenNotebook"), icon: "M4 12a8 8 0 1 1 2.3 5.6M4 12V6M4 12h6", onSelect: session.reopen },
            { kind: "action", id: "settings", label: $t("library.settings"), icon: "M4 8h8M17 8h3M4 16h3M12 16h8M14.5 5.8v4.4M9.5 13.8v4.4", hint: "Ctrl+,", onSelect: openSettingsFromMenu },
          ],
        },
      ];
    }
    return populated([
      {
        // Only actions with no other home belong here. Adding a page has its header button;
        // moving one has the arrows beside its number and Ctrl Shift PgUp/PgDn; jumping to one is
        // the page count in the status bar; search, saving and closing live in the header, the
        // status bar and the tab.
        entries: [
          ...(entries("insert-form").length && !session.activeSnapshot?.page.calculation ? [{
            kind: "action" as const, id: "addon-insert", label: $t("addons.contributions.insertTitle"),
            icon: "M12 5v14M5 12h14",
            onSelect: () => { formRun = { entries: entries("insert-form"), pageId: session.activePageId, root: session.root }; },
          }] : []),
          ...(paper.kind === "pdf" && session === firstBook.session ? [{
            kind: "action" as const, id: "pdf-beside", label: $t("split.openPdf"),
            icon: "M3 4h18v16H3zM12 4v16",
            onSelect: () => void chooseView({kind:"pdf",root:session.root,sourcePath:paper.sourcePath,initialPage:paper.page}),
          }] : []),
          { kind: "action", id: "duplicate", label: $t("workspace.duplicatePage"), icon: "M9 9h10v12H9zM5 15V3h10v2", onSelect: session.duplicateActivePage },
        ],
      },
      {
        entries: [
          { kind: "action", id: "clear", label: $t("workspace.clearPage"), icon: "M6 6.5h12M9.5 6.5V4h5v2.5M8 10v7M12 10v7M16 10v7M6.5 6.5 7.5 20h9l1-13.5", destructive: true, onSelect: session.clearActivePage },
          // Undo covers this: deleting drops the manifest reference and the page's own files stay
          // on disk. That is why there is no trash bin.
          { kind: "action", id: "delete", label: $t("workspace.deletePage"), icon: "M5 4.5h14v15H5zM9 9l6 6M15 9l-6 6", destructive: true, disabled: !many, onSelect: session.deleteActivePage },
        ],
      },
      {
        entries: [
          { kind: "action", id: "style", label: $t("workspace.editSharedTypstStyle"), icon: "M5 4.5h14M12 4.5v15M8 19.5h8", onSelect: openSharedStyle },
          { kind: "action", id: "settings", label: $t("library.settings"), hint: "Ctrl+,", icon: "M4 8h8M17 8h3M4 16h3M12 16h8M14.5 5.8v4.4M9.5 13.8v4.4", onSelect: openSettingsFromMenu },
        ],
      },
    ]);
  }

  /**
   * What a new page can be made from, on the shelves the picker shows. One entry per source,
   * which is the extension point: an image and PDF import arrive here rather than in the menu's
   * markup.
   *
   * A template's definition is copied onto the page rather than referenced, so the notebook
   * still looks like itself on a machine that never had this build's library — the same rule a
   * stroke follows when it stores its resolved nib parameters instead of a pen name.
   */
  function addPageGroups(editBackground = false): AddPageGroup[] {
    // Previews are drawn at the size the new page will be, so a swatch of A5 squared paper shows
    // the same 5mm cells at A5's proportions rather than A4's.
    const geometry = editBackground ? session.activeGeometry : addPageGeometry;
    const template = (source: PageTemplate): AddPageSource => ({
      id: source.id,
      label: source.name,
      preview: templatePreviewSvg(source, geometry),
      onSelect: (position, count) =>
        editBackground
          ? void session.changeBackground({ kind: "template", template: source })
          : void session.addPage(position, { kind: "template", template: source }, geometry, count),
    });
    // Preview the inherited paper; Rust resolves it again at commit time.
    const current = session.activeBackground;
    const color = (PAPER_TONES.find(tone => tone.id === addPageToneId) ?? PAPER_TONES[0]).backgroundColor;
    const background = backgroundToneChanged ? recolorBackground(current, color) : current;
    const base = inheritedPaper ?? session.notebookManifest?.defaultPage ?? null;
    const next = editBackground ? { background, geometry } : base && addPageToneChanged
      ? { ...base, background: recolorBackground(base.background, color) } : base;
    const nextUsable = next && next.background.kind !== "pdf" ? next : null;
    const paperPreview = (paper: PageDefaults) =>
      paper.background.kind === "template"
        ? templatePreviewSvg(paper.background.template, paper.geometry)
        : paper.background.kind === "plain"
          ? templatePreviewSvg(
              { id: "next-plain", name: $t("workspace.plain"), backgroundColor: paper.background.color, elements: [] },
              paper.geometry,
            )
          : undefined;
    const paperName = (paper: PageDefaults) =>
      paper.background.kind === "template" ? paper.background.template.name : $t("workspace.plain");
    return [
      {
        id: "import",
        title: $t("library.import"),
        lane: "import",
        sources: [
          {
            id: "calculation", kind: "calculation",
            label: $t("calculation.newPage"),
            detail: $t("calculation.independent"),
            compact: true,
            disabled: !tauriAvailable,
            onSelect: (position) => void session.addCalculation(position),
          },
          ...(session.activeCalculation ? [{
            id: "calculation-part", kind: "calculation" as const, label: $t("calculation.continuePage"), detail: $t("calculation.shared"),
            compact: true, onSelect: (position: PagePosition) => void session.addCalculation(position, true),
          }] : []),
          {
            id: "jupyter-import", kind: "calculation-import", label: $t("calculation.import"), detail: $t("calculation.importHint"),
            compact: true, disabled: !tauriAvailable, onSelect: (position) => void session.importCalculation(position),
          },
          {
            id: "pdf", kind: "pdf",
            label: $t("workspace.importPDF"),
            detail: $t("workspace.bringsInEveryPage"),
            disabled: !tauriAvailable,
            compact: true,
            preview:
              '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><rect x="8" y="5" width="29" height="38" rx="3" fill="#fff" stroke="#9aa3ad"/><path d="M29 5v10h8" fill="none" stroke="#9aa3ad"/><rect x="12" y="25" width="29" height="13" rx="3" fill="#d85b55"/><text x="26.5" y="34.5" fill="#fff" font-size="8" font-family="sans-serif" font-weight="700" text-anchor="middle">PDF</text></svg>',
            onSelect: (position, _count, options) => void session.importPdf(position, undefined, options?.pdfPages),
          },
        ],
      },
      {
        id: "current",
        title: $t(editBackground ? "workspace.currentBackground" : "workspace.inheritedBackground"),
        lane: "current",
        sources: [
          ...(nextUsable
            ? [
                {
                  id: "next",
                  label: $t(editBackground ? "workspace.currentBackground" : "workspace.inheritedBackground"),
                  detail: `${paperName(nextUsable)}, ${describeGeometry(nextUsable.geometry, $t)}`,
                  preview: paperPreview(nextUsable),
                  onSelect: (position: PagePosition, count: number) =>
                    editBackground ? void session.changeBackground(nextUsable.background) : void session.addPage(position, addPageToneChanged ? nextUsable.background : null, nextUsable.geometry, count),
                } satisfies AddPageSource,
              ]
            : []),
        ],
      },
      ...templateGroups(PAPER_TONES.find((paper) => paper.id === addPageToneId) ?? PAPER_TONES[0], $t).map((group) => ({
        id: group.id,
        title: group.title,
        sources: group.templates.map(template),
      })),
      ...packs.filter(pack => pack.templates.length).map(pack => ({
        id: pack.id,
        title: packText(pack, "name", $locale),
        sources: pack.templates.map(item => ({
          ...template(item.template), label: packText(pack, item.label, $locale),
        })),
      })),
    ];
  }

  /** Where "Eraser goes back to your pen" returns to. Only an eraser picked by hand sets it. */
  let toolBeforeEraser: { tool: InkTool; preset: 1 | 2 } | null = null;

  const pointerMapping = $derived<PointerMapping>({
    ...DEFAULT_POINTER_MAPPING,
    sideButton: settings.penSideButton,
    fingerDraws: settings.drawWithFinger,
  });

  /// The pen's eraser end and side button switch to the eraser like the tile does, so all three
  /// come back here: with the setting on, each erase hands the page back to the tool before it.
  function returnFromEraser() {
    if (!settings.eraserReturns || tool !== "eraser" || !toolBeforeEraser) return;
    const { tool: previous, preset } = toolBeforeEraser;
    activateTool(previous, previous === "pen" ? preset : undefined);
  }

  function activateTool(next: InkTool, preset?: 1 | 2) {
    if (activeAddonTool) closeToolCard();
    activeAddonTool = null;
    stopStamp();
    if (next === "eraser" && tool !== "eraser") toolBeforeEraser = { tool, preset: penPreset };
    if (next !== tool || (next === "pen" && preset !== undefined && preset !== penPreset)) {
      closeToolCard();
    }
    if (preset) penPreset = preset;
    tool = next;
    selection.selectionReturnTo = null;
    // A brush owns the page, so anything still selected would sit there showing handles and
    // refusing to move. Dropping it is the honest half of that: the selection is gone because
    // the tool that acted on it is.
    if (!keepsSelection(next)) {
      region = null;
      selection.exitGroup();
      selection.lassoObjectIds = [];
      selection.updateInkSelection([]);
      selection.selectedTypstId = null;
      selection.selectedImageId = null;
      selection.selectedShapeId = null;
      selection.editingShapeId = null;
    }
    session.status = notice("workspace.active", { "value1": next === "pen" ? notice("workspace.pen2", { "penPreset": penPreset }) : toolMessage(next) });
  }

  // The palette carries inline stroke sizes and colors, contextual to the active tool, so the
  // everyday change is a single tap on the bar rather than a submenu. Pressure/calibration
  // stay in the Settings window.
  // Chips now read from the writer's curated rows rather than frozen constants, which is what
  // makes a colour or width added here actually appear — and stay — on the bar.
  /**
   * Restyling a selection (specs/qol-wave.md section 2). While ink or a shape is selected the
   * pocket edits that selection instead of the pen: it shows what the selection shares, and every
   * pick changes the selection while the pen keeps its own settings.
   */
  const selectionStyle = $derived.by(() => {
    const ink = selection.selectedInk;
    const shape = selectedShapes;
    const widths = [...ink.map((stroke) => stroke.widthPt), ...shape.map(shape => shape.style.strokeWidthPt)];
    const colors = [...ink.map((stroke) => stroke.color.toLowerCase()), ...shape.map(shape => shape.style.strokeColor.toLowerCase())];
    const pens = ink.filter((stroke) => stroke.tool === "pen");
    const patterns = [...pens.map((stroke) => stroke.pattern ?? "solid"), ...shape.map(shape => shape.style.pattern ?? "solid")];
    const spacings = [...pens.map((stroke) => stroke.patternSpacing ?? 1), ...shape.map(shape => shape.style.patternSpacing ?? 1)];
    return {
      widthPt: shared(widths),
      color: shared(colors),
      pattern: shared(patterns) ?? "solid",
      spacing: shared(spacings) ?? 1,
    };
  });

  const activeWidthChips = $derived(
    addonSlot?.widths ?? (tool === "highlighter" && !restyling ? settings.highlighterWidths : settings.penWidths),
  );
  const activeColorChips = $derived(
    addonSlot?.colors ?? (tool === "highlighter" && !restyling ? settings.highlighterSwatches : settings.penSwatches),
  );
  // A mixed selection shares no width or colour, so nothing on the row reads as selected.
  const activeWidth = $derived(
    addonSlot?.style.strokeWidthPt ?? (restyling
      ? (selectionStyle.widthPt ?? Number.NaN)
      : tool === "highlighter"
        ? settings.highlighter.widthPt
        : settings.penPresets[penPreset - 1].widthPt),
  );
  const activeInkColor = $derived(
    addonSlot?.style.strokeColor ?? (restyling
      ? (selectionStyle.color ?? "")
      : tool === "highlighter"
        ? settings.highlighter.color
        : settings.penPresets[penPreset - 1].color),
  );

  function nearestChip(chips: readonly number[], value: number): number {
    return chips.reduce((best, chip) =>
      Math.abs(chip - value) < Math.abs(best - value) ? chip : best,
    );
  }

  /// Picking a pen chip takes its pattern too: the pattern belongs to that width, not the pen.
  function setActiveWidth(widthPt: number) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, style: { ...addonSlot.style, strokeWidthPt: widthPt } });
      return;
    }
    if (restyling) {
      // A chip is a whole stroke — width, pattern and spacing — so picking it hands all three to
      // the selection, as it does to the pen.
      selection.restyleSelection({
        widthPt,
        pattern: patternForWidth(settings.penWidthPatterns, widthPt),
        patternSpacing: spacingForWidth(settings.penWidthSpacings, widthPt),
      });
      return;
    }
    if (tool === "highlighter") {
      changeSettings({ ...settings, highlighter: { ...settings.highlighter, widthPt } });
    } else {
      const pattern = patternForWidth(settings.penWidthPatterns, widthPt);
      changeSettings({
        ...settings,
        penPresets: settings.penPresets.map((preset, index) =>
          index === penPreset - 1 ? { ...preset, widthPt, pattern } : preset,
        ),
      });
    }
  }

  /// The gap factor of the chip in hand. A custom width off the row has no chip, so it uses 1.
  function inkPatternSpacing(): number {
    return tool === "pen" ? spacingForWidth(settings.penWidthSpacings, activeWidth) : 1;
  }

  function setActiveSpacing(spacing: number) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, style: { ...addonSlot.style, patternSpacing: spacing } });
      return;
    }
    if (restyling) {
      selection.restyleSelection({ patternSpacing: spacing });
      return;
    }
    if (!settings.penWidths.some((width) => Math.abs(width - activeWidth) < 0.001)) return;
    changeSettings({
      ...settings,
      penWidthSpacings: withWidthSpacing(settings.penWidthSpacings, activeWidth, spacing),
    });
  }

  /// Sets the pattern of the chip being edited and draws with it, leaving the other widths alone.
  function setActivePattern(pattern: StrokePattern) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, style: { ...addonSlot.style, pattern } });
      return;
    }
    if (restyling) {
      selection.restyleSelection({ pattern });
      return;
    }
    const onRow = settings.penWidths.some((width) => Math.abs(width - activeWidth) < 0.001);
    changeSettings({
      ...settings,
      penWidthPatterns: onRow
        ? withWidthPattern(settings.penWidthPatterns, activeWidth, pattern)
        : settings.penWidthPatterns,
      penPresets: settings.penPresets.map((preset, index) =>
        index === penPreset - 1 ? { ...preset, pattern } : preset,
      ),
    });
  }

  /// Point the active tool at a colour, and remember it as recently used. This changes which
  /// colour the pen writes with; it does not touch the swatch row.
  function setActiveColor(color: string) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, style: { ...addonSlot.style, strokeColor: color } },
        withRecentColor(settings.recentColors, color));
      return;
    }
    if (restyling) {
      changeSettings({ ...settings, recentColors: withRecentColor(settings.recentColors, color) });
      selection.restyleSelection({ color });
      return;
    }
    const next = { ...settings, recentColors: withRecentColor(settings.recentColors, color) };
    if (tool === "highlighter") {
      changeSettings({ ...next, highlighter: { ...settings.highlighter, color } });
    } else {
      changeSettings({
        ...next,
        penPresets: settings.penPresets.map((preset, index) =>
          index === penPreset - 1 ? { ...preset, color } : preset,
        ),
      });
    }
  }

  /// Replace the swatch at `index` for the active tool, and follow it with the active colour so
  /// editing the chip you are drawing with changes your ink immediately.
  function editSwatch(index: number, color: string) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, colors: addonSlot.colors.map((swatch, i) => i === index ? color : swatch),
        style: { ...addonSlot.style, strokeColor: color } }, withRecentColor(settings.recentColors, color));
      return;
    }
    const key = tool === "highlighter" ? "highlighterSwatches" : "penSwatches";
    const swatches = settings[key].map((existing, position) =>
      position === index ? color : existing,
    );
    const wasActive = settings[key][index]?.toLowerCase() === activeInkColor.toLowerCase();
    const next = { ...settings, [key]: swatches } as AppSettings;
    changeSettings(next);
    if (wasActive) setActiveColor(color);
  }

  /// Append a colour to the active tool's swatch row and select it.
  function addSwatch(color: string) {
    if (addonSlot) {
      const colors = addonSlot.colors.some(swatch => swatch.toLowerCase() === color.toLowerCase())
        ? addonSlot.colors : [...addonSlot.colors, color].slice(0, MAX_SWATCHES);
      updateAddonSlot({ ...addonSlot, colors, style: { ...addonSlot.style, strokeColor: color } },
        withRecentColor(settings.recentColors, color));
      return;
    }
    const key = tool === "highlighter" ? "highlighterSwatches" : "penSwatches";
    if (settings[key].some((existing) => existing.toLowerCase() === color.toLowerCase())) {
      setActiveColor(color);
      return;
    }
    if (settings[key].length >= MAX_SWATCHES) {
      session.status = notice("workspace.thePaletteHoldsAtMostColors", { "MAX_SWATCHES": MAX_SWATCHES });
      return;
    }
    changeSettings({ ...settings, [key]: [...settings[key], color] } as AppSettings);
    setActiveColor(color);
  }

  /**
   * The width row, edited the same way the colour row is.
   *
   * Widths are stored per tool, sorted, and de-duplicated: the row is a ladder, so an entry out
   * of order or repeated makes it read as a list of numbers instead. Selecting the committed
   * width is what makes the panel feel like it did something.
   */
  function widthKey() {
    return tool === "highlighter" ? "highlighterWidths" : "penWidths";
  }

  function putWidths(
    widths: number[],
    select: number,
    patterns = settings.penWidthPatterns,
    spacings = settings.penWidthSpacings,
  ) {
    const key = widthKey();
    if (tool === "highlighter") {
      changeSettings({
        ...settings,
        [key]: widths,
        highlighter: { ...settings.highlighter, widthPt: select },
      } as AppSettings);
    } else {
      const penWidthPatterns = prunePatterns(patterns, widths);
      const pattern = patternForWidth(penWidthPatterns, select);
      changeSettings({
        ...settings,
        [key]: widths,
        penWidthPatterns,
        penWidthSpacings: pruneSpacings(spacings, widths),
        penPresets: settings.penPresets.map((preset, index) =>
          index === penPreset - 1 ? { ...preset, widthPt: select, pattern } : preset,
        ),
      } as AppSettings);
    }
  }

  /**
   * A backstop rather than a path anyone walks: the add tile is not rendered once the row is
   * full, so a refusal here is only reachable from a settings file already carrying the maximum.
   * The width is still taken for the current stroke — a full row is no reason to refuse a nib.
   */
  /// A new chip arrives whole: its width, and for a pen its pattern and spacing, in one write.
  function addWidth(widthPt: number, pattern: StrokePattern = "solid", spacing = 1) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, widths: addRowWidth(addonSlot.widths, widthPt, MAX_WIDTHS),
        style: { ...addonSlot.style, strokeWidthPt: widthPt, pattern, patternSpacing: spacing } });
      return;
    }
    const widths = settings[widthKey()];
    const next = addRowWidth(widths, widthPt, MAX_WIDTHS);
    if (next === widths) session.status = notice("workspace.thePaletteHoldsAtMostWidths", { "MAX_WIDTHS": MAX_WIDTHS });
    putWidths(
      next,
      widthPt,
      withWidthPattern(settings.penWidthPatterns, widthPt, pattern),
      withWidthSpacing(settings.penWidthSpacings, widthPt, spacing),
    );
  }

  function editWidth(index: number, widthPt: number) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, widths: editRowWidth(addonSlot.widths, index, widthPt, MAX_WIDTHS),
        style: { ...addonSlot.style, strokeWidthPt: widthPt } });
      return;
    }
    const previous = settings[widthKey()][index];
    const moves = tool !== "highlighter" && previous !== undefined;
    const patterns = moves
      ? movePattern(settings.penWidthPatterns, previous, widthPt)
      : settings.penWidthPatterns;
    const spacings = moves
      ? moveSpacing(settings.penWidthSpacings, previous, widthPt)
      : settings.penWidthSpacings;
    putWidths(
      editRowWidth(settings[widthKey()], index, widthPt, MAX_WIDTHS),
      widthPt,
      patterns,
      spacings,
    );
  }

  function removeWidth(index: number) {
    if (addonSlot) {
      const widths = removeRowWidth(addonSlot.widths, index);
      updateAddonSlot({ ...addonSlot, widths, style: { ...addonSlot.style, strokeWidthPt: nearestChip(widths, activeWidth) } });
      return;
    }
    const widths = settings[widthKey()];
    const remaining = removeRowWidth(widths, index);
    if (remaining === widths) {
      session.status = notice("workspace.thePaletteKeepsAtLeastOneWidth");
      return;
    }
    putWidths(remaining, nearestChip(remaining, activeWidth));
  }

  function removeSwatch(index: number) {
    if (addonSlot) {
      updateAddonSlot({ ...addonSlot, colors: addonSlot.colors.filter((_, position) => position !== index) });
      return;
    }
    const key = tool === "highlighter" ? "highlighterSwatches" : "penSwatches";
    if (settings[key].length <= 1) {
      session.status = notice("workspace.thePaletteKeepsAtLeastOneColor");
      return;
    }
    changeSettings({
      ...settings,
      [key]: settings[key].filter((_, position) => position !== index),
    } as AppSettings);
  }

  function setEraserSize(size: "small" | "medium" | "large") {
    changeSettings({ ...settings, eraserSize: size });
  }

  $effect(() => {
    settings.touchHistory;
    session.root;
    session.activePageId;
    navigation.touchTaps.reset();
    navigation.tapScrollOrigin = null;
  });

  /// The context bar is the selection toolbar, opened at the pointer instead of over the
  /// selection, so right-click and the lasso offer the same controls in the same place style.
  $effect(() => {
    const menu = selection.contextMenu;
    const bar = selection.contextBarElement;
    if (!menu || !bar || !workspace) {
      selection.contextBarPosition = { left: 0, top: 0, ready: false };
      return;
    }
    const placed = placeFloatingToolbar(
      { left: menu.x, top: menu.y, right: menu.x, bottom: menu.y, width: 0, height: 0 },
      bar.getBoundingClientRect(),
      workspace.getBoundingClientRect(), 10, 12, [], paletteWorkspace?.getBoundingClientRect(),
    );
    selection.contextBarPosition = { left: placed.left, top: placed.top, ready: true };
  });

  /// Used by the Shapes tool and by draw-and-hold. A held figure keeps the pattern of the pen that
  /// drew it, so a dotted mark becomes a dotted shape; the Shapes tool has its own choice.
  function currentShapeStyle(): ShapeStyle {
    const preset = settings.penPresets[penPreset - 1];
    const strokeColor = preset?.color ?? "#1e232b";
    return {
      strokeColor,
      strokeWidthPt: preset?.widthPt ?? 1.6,
      fillColor: settings.shapeFill ? `${strokeColor}24` : null,
      opacity: 1,
      pattern: tool === "shape" ? settings.shapePattern : tool === "pen" ? inkPattern() : "solid",
      patternSpacing: tool === "shape" ? settings.shapePatternSpacing : inkPatternSpacing(),
      ...(tool === "shape" && settings.shapeKind === "line" && settings.shapeEndCap !== "none"
        ? { endCap: settings.shapeEndCap } : {}),
    };
  }

  const onResizeToolbar = () => selection.scheduleSelectionToolbar();

  /** Ink and shape lines are read; anything else a lasso caught (images, blocks) is left out. */
  function transcriptionLines(): InkPolylines {
    return [
      ...inkPolylines(session.strokes, selection.selectedStrokeIds),
      ...shapePolylines(session.shapes, selection.lassoObjectIds),
    ];
  }

  function canTranscribe(): boolean {
    return !!recognition && (recognition.recognizers.length > 0 || recognition.math.platformSupported)
      && (selection.selectedStrokeIds.length > 0 || session.shapes.some(shape => selection.lassoObjectIds.includes(shape.id)));
  }

  function openTranscription() {
    const polylines = transcriptionLines();
    const bounds = polylineBounds(polylines);
    if (!bounds) return;
    transcribing = { root: session.root, pageId: session.activePageId, polylines, bounds };
  }

  let pathRequest = $state<{ id: string; pageId: string; objectId: string; root: string } | null>(null);
  let pathReview = $state<AddonReview | null>(null);
  let pathUndo = $state<{ root: string; pageId: string; revision: number; addon: string } | null>(null);
  let pathAccepting = $state(false);
  const pathObject = $derived(
    session.activeSnapshot?.page.objects.find((object) => object.id === selectedShape?.id)
  );
  const pathChoices = $derived.by(() => {
    if (!tauriAvailable || !pathObject || pathObject.type !== "shape" || selection.lassoObjectIds.length ||
      selection.selectedStrokeIds.length || selection.selectedImageId || selection.selectedTypstId ||
      !(pathObject.geometry.kind === "line" || pathObject.geometry.kind === "spline" && !pathObject.geometry.closed)) return [];
    const owners = Object.keys(pathObject.addonData ?? {});
    const capped = [pathObject.style.startCap, pathObject.style.endCap].some((cap) => cap && cap !== "none");
    return contributions.filter((addon) => addon.enabled && (owners.length ? owners.includes(addon.addonId) : capped))
      .flatMap((addon) => addon.commands.flatMap((command) => {
        if (command.surface !== "own-object" || !command.pathEdit) return [];
        const field = addon.settings.find((field) => field.id === command.pathEdit?.choice);
        return field?.type === "choice" ? [{ addon, command, field }] : [];
      }));
  });
  const endpointEdit = $derived.by(() => {
    if (pathChoices.length !== 1 || !pathObject || pathRequest || pathReview) return undefined;
    const choice = pathChoices[0];
    const { addon } = choice;
    const objectId = pathObject.id;
    const revision = session.activeSnapshot?.page.revision;
    return {
      name: contributionText(addon, "name", $locale),
      owned: Boolean(pathObject.addonData?.[addon.addonId]),
      ports: addonPorts(session.activeSnapshot?.page.objects ?? [], objectId),
      pointAt: navigation.pagePointAt,
      apply: (edit: PathEdit) => {
        if (revision !== session.activeSnapshot?.page.revision || !pathChoices.some((current) =>
          current.addon.addonId === choice.addon.addonId && current.command.id === choice.command.id)) {
          pathFailed(contributionText(addon, "name", $locale), "addon-stale-page");
          return;
        }
        void runPathEdit(choice, objectId, edit);
      },
    };
  });
  const pathPreviewShapes = $derived(presentedShapes.map((shape) => {
    const replacement = pathReview?.items[0]?.object;
    return replacement?.type === "shape" && replacement.id === shape.id ? { ...shape, ...replacement } : shape;
  }));

  function dismissPath() {
    if (pathRequest) void cancelAddonCommand(pathRequest.id).catch(() => {});
    pathRequest = null;
    if (pathReview) void dismissAddonProposal(pathReview.id).catch(() => {});
    pathReview = null;
  }

  $effect(() => {
    if (pathRequest && (pathRequest.root !== session.root || pathRequest.pageId !== session.activePageId ||
        pathRequest.objectId !== selection.selectedShapeId)) dismissPath();
  });

  function pathFailed(addon: string, error: unknown) {
    const field = (key: string) => typeof error === "object" && error && key in error
      ? String((error as Record<string, unknown>)[key]) : undefined;
    const problem = errorReason(error);
    if (problem === "addon-needs-update") window.dispatchEvent(new Event(ADDON_AVAILABILITY_CHANGED));
    const code = field("code");
    const reason = problem === "addon-needs-update" ? "addons.pathNeedsUpdate"
      : problem === "addon-stale-page" || problem === "proposal_changed" || code === "proposal_stale" ||
        code === "revision_conflict" || problem.startsWith("proposal dependencies changed") ||
        problem.startsWith("revision conflict") ? "addons.pathStale"
      : problem === "addon-timeout" ? "addons.pathTimeout"
      : problem === "Legacy connector upgrade requires review" ? "addons.pathLegacyReview"
      : problem === "addon-does-not-fit" || problem === "The connector does not fit the page" ||
        problem === "The connector caps do not fit the page" ? "addons.pathDoesNotFit" : "addons.pathRejected";
    session.status = notice("addons.pathFailed", { addon, reason: notice(reason) });
  }

  function pathApplied(addon: string) {
    if (!session.root || !session.activeSnapshot) return;
    pathUndo = { root: session.root, pageId: session.activePageId, revision: session.activeSnapshot.page.revision, addon };
    session.status = notice("addons.objectActionApplied", { label: addon });
  }

  async function runPathEdit(choice: (typeof pathChoices)[number], objectId: string, edit: PathEdit) {
    if (pathRequest || !session.root || !choice) return;
    const { addon, command } = choice;
    const name = contributionText(addon, "name", $locale);
    const id = crypto.randomUUID();
    pathRequest = { id, objectId, pageId: session.activePageId, root: session.root };
    const current = () => pathRequest?.id === id;
    try {
      const result = await session.runAddonPathEdit(addon.addonId,
        { kind: "pathEdit", id: command.id, objectId, edit }, id, current);
      if (!current()) {
        if (result && "review" in result) await dismissAddonProposal(result.review.id);
        return;
      }
      if (!result) return;
      if ("review" in result) {
        if (result.direct && await session.insertAddonProposal(result.review, true)) pathApplied(name);
        else if (current()) pathReview = result.review;
        else await dismissAddonProposal(result.review.id);
      } else pathApplied(name);
    } catch (error) {
      if (current()) pathFailed(name, error);
    } finally {
      if (current() && !pathReview) pathRequest = null;
    }
  }

  async function acceptPath() {
    const review = pathReview;
    if (!review || pathAccepting) return;
    const addon = addonText(review.addon, $locale);
    pathAccepting = true;
    try {
      if (await session.insertAddonProposal(review, false)) pathApplied(addon);
    } catch (error) {
      pathFailed(addon, error);
    } finally {
      pathAccepting = false;
      dismissPath();
    }
  }

  /** Ink-only selections on a canvas page; lassoed objects are never sent to an addon. */
  function selectionAddonCommands() {
    if (!tauriAvailable || session.activeCalculation) return [];
    const ids = [...selection.lassoObjectIds, selection.selectedShapeId, selection.selectedImageId, selection.selectedTypstId]
      .filter((id): id is string => id !== null);
    const objects = session.activeSnapshot?.page.objects ?? [];
    ids.push(...completeSelectedGroups(objects, new Set(ids)).map(({ id }) => id));
    const selected = new Set(ids);
    const owners = new Set(session.activeSnapshot?.page.objects
      .filter((object) => selected.has(object.id))
      .flatMap((object) => Object.keys(object.addonData ?? {})));
    const routing = pathChoices.flatMap((choice) => choice.field.choices.map((option) => {
      const addon = contributionText(choice.addon, "name", $locale);
      const label = contributionText(choice.addon, option.label, $locale);
      return { id: `${choice.addon.addonId}-${choice.command.id}-${option.value}`,
        label: $t("addons.pathChoice", { addon, choice: label }), icon: option.icon?.paths.join(" "),
        onSelect: () => pathObject && void runPathEdit(choice, pathObject.id, { kind: "choice", value: option.value }) };
    }));
    if (owners.size || routing.length) return [...routing, ...contributions.filter((addon) => addon.enabled && owners.has(addon.addonId))
      .flatMap((addon) => addon.commands.filter((command) => command.surface === "own-object" && !command.pathEdit).map((command) => {
        const label = contributionText(addon, command.label, $locale);
        return { id: `${addon.addonId}-${command.id}`, label,
          onSelect: () => void session.applyAddonObjectAction(addon.addonId,
            { kind: "command", id: command.id, selected: ids }, label) };
      })), ...[...owners].map((addon) => {
      const contribution = contributions.find((item) => item.addonId === addon);
      const name = contribution ? contributionText(contribution, "name", $locale)
        : addon === "connectors" ? $t("addons.connectors.label") : addon;
      return {
        id: `detach-${addon}`,
        label: $t("addons.detach", { addon: name }),
        onSelect: () => void session.detachAddon(addon, ids, name),
      };
    })];
    if (!selection.selectedStrokeIds.length || ids.length) return [];
    return addonCommands.map(command => ({
      id: `${command.addonId}-${command.command}`,
      label: addonText(command.label, $locale),
      onSelect: () => {
        transcribing = null;
        addonRun = { key: ++addonRuns, root: session.root, pageId: session.activePageId, strokeIds: [...selection.selectedStrokeIds], command };
      },
    }));
  }

  $effect(() => {
    if (addonRun && !session.isReviewOnActivePage(addonRun)) addonRun = null;
  });

  function insertTranscription(source: string, label: UiText) {
    const review = transcribing;
    transcribing = null;
    if (!review) return;
    session.addTranscribedBlock(source, transcriptionPlacement(review.bounds, session.activeGeometry), label, review);
  }

  $effect(() => {
    if (transcribing && !session.isReviewOnActivePage(transcribing)) transcribing = null;
  });

  function historyShortcut(event: KeyboardEvent) {
    if (chooser !== null && !event.defaultPrevented && event.key === "Escape") {
      pickPane(null);
      return;
    }
    if (inPicker(event) || changingSplit || formRun || event.defaultPrevented || addonsOpen) return;
    if (event.key === "Escape" && activeAddonTool) {
      if (addonCard) closeAddonCard();
      else activateTool(tool);
      event.preventDefault();
      return;
    }
    if (event.key === "Escape" && shapeDragging) {
      event.preventDefault();
      shapeDragCancelled = true;
      hideShapeGhost();
      return;
    }
    if (event.key === "Escape" && shapeStamp) {
      event.preventDefault();
      shapeStamp = nextStamp(shapeStamp, { type: "escape" });
      hideShapeGhost();
      return;
    }
    // Every shortcut below edits, navigates or replaces the page; none may race a replacing reply.
    if (session.pageReplacing) return;
    // After a failed save only reading shortcuts stay: tabs, zoom, settings, search and copy.
    const readOnly = session.transactionFailed;
    if (event.ctrlKey || event.metaKey) {
      if (event.key === "Tab") {
        const next = cycledTab(session.openTabs, session.root, event.shiftKey ? -1 : 1);
        if (next) {
          event.preventDefault();
          void selectTab(next);
        }
        return;
      }
      if (event.key.toLowerCase() === "w" && session.openTabs.length > 0) {
        event.preventDefault();
        void closeTab(session.root);
        return;
      }
      const zoomShortcuts: Record<string, () => void> = {
        "+": () => navigation.changeZoom(zoom + 0.1),
        "=": () => navigation.changeZoom(zoom + 0.1),
        "-": () => navigation.changeZoom(zoom - 0.1),
        "0": () => navigation.changeZoom(1),
      };
      if (zoomShortcuts[event.key]) {
        event.preventDefault();
        zoomShortcuts[event.key]();
        return;
      }
      if (event.key === ",") {
        event.preventDefault();
        settingsOpen = !settingsOpen;
        return;
      }
    }
    if (readOnly) {
      const key = event.key.toLowerCase();
      const inText = event.target instanceof Element &&
        event.target.closest(".cm-editor, input, textarea, select, [contenteditable=true]");
      if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey || inText) return;
      if (key === "f") {
        event.preventDefault();
        searchOpen = true;
      } else if (key === "c" && selection.hasCopyableSelection()) {
        event.preventDefault();
        void selection.copySelection();
      }
      return;
    }
    // Deliberately above the text-editing guard: promoting an in-canvas edit to the full-height
    // source view has to work while the caret is inside the editor, which is exactly when the
    // ten-line cap starts to bite.
    if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === "e") {
      event.preventDefault();
      toggleSideEditor();
      return;
    }
    if (event.key === "Escape" && (toolCard || shapeCard || lassoEditor)) {
      event.preventDefault();
      closeToolCard();
      return;
    }
    const editingText =
      event.target instanceof Element &&
      event.target.closest(".cm-editor, input, textarea, select, [contenteditable=true]");
    if (editingText) return;
    if (event.key === "Escape") {
      if (groupPointer) {
        cancelAnimationFrame(groupPointer.frame);
        groupPointer = null;
        selection.endMixedTransform(true);
      }
      if (selection.exitGroup(true)) {
        event.preventDefault();
        return;
      }
      region = null;
      selection.lassoObjectIds = [];
      selection.updateInkSelection([]);
      searchOpen = false;
      settingsOpen = false;
      moreOpen = false;
      addPageOpen = false;
      metricsOpen = false;
      selection.selectedTypstId = null;
      selection.selectedImageId = null;
      selection.selectedShapeId = null;
      selection.editingShapeId = null;
      selection.directObjectInput = false;
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      searchOpen = true;
      return;
    }
    if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey) {
      const key = event.key.toLowerCase();
      if ((key === "c" || key === "x" || key === "d") && selection.hasCopyableSelection()) {
        event.preventDefault();
        if (key === "d") void selection.duplicateSelection();
        else void selection.copySelection(key === "x");
        return;
      }
    }
    if (
      (event.ctrlKey || event.metaKey) &&
      event.shiftKey &&
      (event.key === "PageUp" || event.key === "PageDown")
    ) {
      event.preventDefault();
      void session.moveActivePage(event.key === "PageUp" ? -1 : 1);
      return;
    }
    if (!event.ctrlKey && !event.metaKey && !event.altKey) {
      if (event.key === "Enter" && enterSelectedGroup()) {
        event.preventDefault();
        return;
      }
      if (event.key === "Enter" && selection.selectedShapeId) {
        event.preventDefault();
        selection.editingShapeId = selection.editingShapeId === selection.selectedShapeId ? null : selection.selectedShapeId;
        session.status = selection.editingShapeId ? notice("workspace.editingShapeAnchorPoints") : notice("workspace.shapeSelected");
        return;
      }
      if (event.key === "Delete" || event.key === "Backspace") {
        if (selection.deleteSelection()) event.preventDefault();
        return;
      }
      const arrows: Record<string, [number, number]> = {
        ArrowLeft: [-1, 0],
        ArrowRight: [1, 0],
        ArrowUp: [0, -1],
        ArrowDown: [0, 1],
      };
      if (arrows[event.key]) {
        const step = event.shiftKey ? 10 : 1;
        if (selection.nudgeSelection(arrows[event.key][0] * step, arrows[event.key][1] * step)) {
          event.preventDefault();
          return;
        }
      }
      const shortcuts: Record<string, () => void> = {
        "1": () => activateTool("pen", 1),
        "2": () => activateTool("pen", 2),
        "3": () => activateTool("highlighter"),
        "4": () => activateTool("eraser"),
        "5": () => activateTool("lasso"),
        "6": () => activateTool("shape"),
        t: session.addTypstBlock,
      };
      if (shortcuts[event.key]) {
        event.preventDefault();
        shortcuts[event.key]();
      }
      return;
    }
    if (!(event.ctrlKey || event.metaKey)) return;
    // Decide the direction from the keys first: Ctrl+Shift+Z with nothing to redo does nothing.
    const key = event.key.toLowerCase();
    const redo = key === "y" || (key === "z" && event.shiftKey);
    if (redo && session.canRedo) {
      event.preventDefault();
      session.redo();
    } else if (key === "z" && !event.shiftKey && session.canUndo) {
      event.preventDefault();
      session.undo();
    }
  }

  /**
   * One press of + or −, as a ratio rather than an amount.
   *
   * Zoom is perceived multiplicatively: the step from 25% to 35% is the same visual jump as 200%
   * to 280%, while a fixed ±0.1 is imperceptible at the top of the range and a third of the page
   * at the bottom. With a ceiling of 8 a linear tenth would also want seventy presses to cross
   * the range.
   */
  const ZOOM_STEP = 1.4;

  function currentToolLabel() {
    if (selectedAddonTool) return contributionText(selectedAddonTool.addon, selectedAddonTool.tool.label, $locale);
    if (tool === "pen") return $t("workspace.pen2", { "penPreset": penPreset });
    if (tool === "select") return $t("workspace.inkSelection");
    return toolLabel(tool, $t);
  }

  /// Read from the live preset, never written by hand. These used to be three fixed strings, so
  /// the strip kept claiming "0.35 mm · graphite" after the writer had changed both, and the
  /// widths it named did not match the defaults either.
  function nibDetail(preset: PenPreset) {
    const pattern = preset.pattern && preset.pattern !== "solid" ? ` · ${patternLabel(preset.pattern, $t)}` : "";
    return $t("workspace.mm", { "value1": formatNumber(preset.widthPt * MM_PER_PT, { minimumFractionDigits: 2, maximumFractionDigits: 2 }, $displayLocale), "value2": colorName(preset.color, $t).toLowerCase(), "pattern": pattern });
  }

  function currentToolDetail() {
    if (selectedAddonTool) return "";
    if (tool === "pen") return nibDetail(settings.penPresets[penPreset - 1]);
    if (tool === "highlighter") return nibDetail(settings.highlighter);
    if (tool === "eraser") return $t(settings.eraserMode === "precise" ? "workspace.preciseErasing" : "workspace.wholeStrokes");
    if (tool === "shape") return settings.shapeKind === "ellipse" ? $t("workspace.circleEllipse") : shapeLabel(settings.shapeKind, $t);
    if (tool === "lasso" || tool === "select") return $t("workspace.selected", { "value1": selection.selectedStrokeIds.length + selection.lassoObjectIds.length });
    return "";
  }

  function inkColor() {
    if (tool === "highlighter") return settings.highlighter.color;
    return settings.penPresets[penPreset - 1]?.color ?? "#1e232b";
  }

  function inkWidthPt() {
    if (tool === "highlighter") return settings.highlighter.widthPt;
    return settings.penPresets[penPreset - 1]?.widthPt ?? 1.6;
  }

  /** The palette slot in use, whichever tool is active. */
  function activePreset(): PenPreset {
    if (tool === "highlighter") return settings.highlighter;
    return settings.penPresets[penPreset - 1] ?? DEFAULT_SETTINGS.penPresets[0];
  }

  /**
   * A stroke records the nib it was drawn with, so these are resolved once here rather than
   * re-derived at render or export time — that re-derivation is how pressure and translucency
   * used to end up different in the PDF than they were on the page.
   */
  function inkPressure() {
    return settings.pressureEnabled && activePreset().pressure;
  }

  /// The highlighter has no nib picker, so it must not inherit a taper from whichever nib type
  /// its stored preset happens to carry; whether its ends narrow is its own explicit switch.
  function inkTaper() {
    if (tool === "highlighter") return settings.highlighterTaper ? HIGHLIGHTER_TAPER : 0;
    return penType(activePreset().type).taper;
  }

  function inkPattern(): StrokePattern {
    return tool === "pen" ? (activePreset().pattern ?? "solid") : "solid";
  }

  function inkOpacity() {
    return tool === "highlighter" ? settings.highlighterOpacity : 1;
  }

  /**
   * Highlighter only, and deliberately so: an underline is meant to be straight, whereas snapping
   * a pen stroke would quietly rewrite handwriting.
   */
  function inkStraighten() {
    return tool === "highlighter" && settings.highlighterStraighten;
  }

  function recordStrokeMetrics(metrics: StrokePerformance) {
    if (!collectMetrics) return;
    strokeMetrics = [...strokeMetrics.slice(-19), metrics];
  }

  function timingSummary(
    key: keyof Omit<StrokePerformance, "sampleCount">,
  ): string {
    const summary = summarizeMetric(strokeMetrics, key);
    return summary
      ? $t("workspace.ms", { "value1": summary.median.toFixed(1), "value2": summary.p95.toFixed(1), "value3": summary.worst.toFixed(1) })
      : $t("workspace.notMeasured");
  }

  function milliseconds(value: number | null): string {
    return value === null ? $t("workspace.notMeasured") : $t("workspace.ms2", { "value1": value.toFixed(1) });
  }

  function metricsPayload() {
    return {
      schemaVersion: 1,
      updatedAt: new Date().toISOString(),
      strokes: {
        count: strokeMetrics.length,
        activeFeedbackMs: summarizeMetric(strokeMetrics, "activeFeedbackMs"),
        maximumSampleGapMs: summarizeMetric(strokeMetrics, "maxSampleGapMs"),
        commitMs: summarizeMetric(strokeMetrics, "commitMs"),
      },
      latestMs: {
        typstSubprocess: compileMs,
        typstIdleDebounce: TYPST_IDLE_DEBOUNCE_MS,
        zoomFrame: zoomFrameMs,
        save: session.saveMs,
        reopen: session.reopenMs,
        export: session.exportMs,
      },
    };
  }

  function message(error: unknown) {
    return errorDetails(error);
  }

</script>

<HandoffSheet current={session.root} currentTitle={session.notebookManifest?.title ?? ""} onInsert={insertHandoff} />
<PdfPasswordDialog />

{#snippet typstSizeControls()}
  {#if sideEditorBlockId}
    {@const block = session.typstBlocks.find(candidate => candidate.id === sideEditorBlockId)}
    {#if block}
      {#key block.id}
        <TypstSizeControls scale={block.transform.scale} layoutWidthPt={block.transform.layoutWidthPt}
          onChange={change => session.updateTypstTransform(block.id, { ...block.transform, ...change })} />
      {/key}
    {/if}
  {/if}
{/snippet}

{#snippet canvas(book: Book, view: View, index: Side)}
  {@const session = book.session}
  {@const selection = book.selection}
  {@const navigation = view.navigation}
  {@const zoom = view.zoom}
  {@const focused = side === index}
  {@const trackActiveFrame = view.trackActiveFrame}
  {@const observePage = (node: HTMLElement, id: string) => session.observePage(node, id, node.closest<HTMLElement>(".page-scroll-content") ?? undefined, () => view.updateTitle?.())}
    <section
      class="pane-canvas" onwheel={navigation.wheelZoom}
      bind:this={view.workspace}
      aria-label={$t("workspace.fixedPageWorkspace")}
      onpointerdowncapture={event => {
        if (event.pointerType === "touch" && !navigation.fingerDraws(event)) navigation.workspacePointerDown(event);
        else if (side === index) surroundPointerDown(event);
        else event.stopPropagation();
      }}
      oncontextmenu={event => { if (session.transactionFailed) event.preventDefault(); else selection.canvasContextMenu(event); }}
      onkeydowncapture={blockFailedSaveTyping}
      onbeforeinputcapture={blockFailedSaveTyping}
      oncutcapture={blockFailedSaveTyping}
      onpastecapture={blockFailedSaveTyping}
      ondropcapture={blockFailedSaveTyping}
      onclickcapture={blockFailedSaveClick}
      ondblclickcapture={blockFailedSaveClick}
      onpointermovecapture={event => focused ? surroundPointerMove(event) : navigation.workspacePointerMove(event)}
      onpointerupcapture={event => focused ? surroundPointerEnd(event) : navigation.workspacePointerEnd(event)}
      onpointercancelcapture={event => focused ? surroundPointerEnd(event) : navigation.workspacePointerEnd(event)}
      onpointerleave={() => { if (!shapeDragging) hideShapeGhost(); }}
      onlostpointercapture={event => {
        if (groupPointer?.id === event.pointerId) surroundPointerEnd(event);
        navigation.releasePagePointer(event);
      }}
    >
      <div class="page-scroll-content" use:watchViewport={view} bind:this={view.pageViewport} onscroll={() => { if (focused) { session.lastScrollAt = performance.now(); selection.scheduleSelectionToolbar(); session.scheduleFocus(session.FOCUS_SETTLE_MS); } }}>
        <div
          class="page-pan-field"
          class:pulling={navigation.pull !== null}
          style:transform={navigation.pullShift > 0 ? `translateY(${-navigation.pullShift}px)` : undefined}
        >
        {#each session.pageEntries as entry, index (entry.id)}
          {@const active = entry.id === session.activePageId}
          <!-- The active page's own state wins; a neighbour that has loaded knows its real size,
               and one that has not falls back to the manifest's hint so the scroller still
               reserves the right amount of room for it. -->
          {@const box = active ? session.activeGeometry : (entry.snapshot?.page.geometry ?? entry.geometry)}
          <article
            class:active-page={active}
            class:calculation-stack-item={Boolean(entry.snapshot?.page.calculation)}
            class="page-stack-item"
            style:--page-zoom={zoom}
            data-page-id={entry.id}
            aria-label={$t("workspace.page4", { "value1": index + 1 })}
            aria-current={active ? "page" : undefined}
            use:observePage={entry.id}
          >
            <!-- The arrows sit on every page rather than only the one in view. They used to be
                 mounted when a page became active, which made them pop in mid-scroll and — because
                 this row is anchored by its right edge — shove the page number leftwards as they
                 arrived. Two inert buttons cost less than that, and only the page you are on can
                 be moved, so elsewhere they are disabled rather than absent. -->
            <div class="page-number" class:idle={!active}>
              <span>{$t("workspace.page", { "value2": index + 1 })}</span>
              {#if !split && session.pageCount > 1}
                <button type="button" title={$t("split.open")} aria-label={$t("split.beside", {number:index+1})}
                  onclick={() => void chooseView({kind:"page", root:session.root, id:entry.id},1)}>◫</button>
              {/if}
              {#if session.pageCount > 1}
                <button
                  type="button"
                  aria-label={$t("workspace.movePageUp2", { "value1": index + 1 })}
                  title={active ? $t("workspace.movePageUpCtrlShiftPageUp") : $t("workspace.scrollToThisPageToMoveIt")}
                  disabled={!active || index === 0 || session.busy}
                  onclick={() => void session.moveActivePage(-1)}
                >&uarr;</button>
                <button
                  type="button"
                  aria-label={$t("workspace.movePageDown2", { "value1": index + 1 })}
                  title={active ? $t("workspace.movePageDownCtrlShiftPageDown") : $t("workspace.scrollToThisPageToMoveIt")}
                  disabled={!active || index === session.pageCount - 1 || session.busy}
                  onclick={() => void session.moveActivePage(1)}
                >&darr;</button>
              {/if}
            </div>
            <div class="page-frame" use:trackActiveFrame={active} style:--page-zoom={zoom} style:--page-width={`${box.widthPt}px`} style:--page-height={`${box.heightPt}px`} style:width="calc(var(--page-width) * var(--page-zoom))" style:height="calc(var(--page-height) * var(--page-zoom))">
              <ProposalPreview root={session.root} pageId={entry.id} width={box.widthPt} height={box.heightPt} {zoom} />
              <ShareChip pageId={entry.id} width={box.widthPt} height={box.heightPt} onError={helperError} />
              <div class="page" use:refreshPageRaster={navigation.zooming} class:computational={Boolean(entry.snapshot?.page.calculation)} style:width={`${box.widthPt}px`} style:height={`${box.heightPt}px`} style:--page-zoom={zoom} style:transform="scale(var(--page-zoom))">
                {#if entry.snapshot?.page.calculation}
                  <CalculationPage root={session.root} pageId={entry.id} snapshot={entry.snapshot}
                    workspace={calculations} active={active && focused} sideOpen={sideEditorOpen} onAskAI={settings.aiHelper.enabled ? codexAction ? askCellAI : explainAISetup : undefined}
                    activate={() => session.activatePage(entry.id)} openSide={() => void openSideEditor()} />
                {:else if active || entry.snapshot}
                  <PageSurface
                    pageId={entry.id}
                    zooming={navigation.zooming}
                    blocks={active ? book.activeBlockViews : blockViewsFromSnapshot(entry.snapshot!)}
                    pageTypst={active
                      ? session.pageTypst
                      : pageTypstViewFromSnapshot(entry.snapshot!)}
                    images={active ? selection.previewImages : imageViewsFromSnapshot(entry.snapshot!, session.assetUrls(entry.id))}
                    shapes={active ? (focused ? pathPreviewShapes : selection.previewShapes) : shapeViewsFromSnapshot(entry.snapshot!)}
                    shapeEndpointEdit={active && focused ? endpointEdit : undefined}
                    results={active ? book.activeResults : (session.neighborResults[entry.id] ?? {})}
                    strokes={active ? session.strokes : session.neighborStrokesFor(entry)}
                    newStrokeZIndex={newInkZIndex(
                      active ? [...session.typstBlocks, ...session.images, ...session.shapes].map((object) => object.zIndex)
                        : entry.snapshot!.page.objects.map((object) => object.zIndex),
                      active ? session.strokes : session.neighborStrokesFor(entry),
                      tool === "highlighter" && settings.highlighterBehindInk,
                    )}
                    selectedStrokeIds={active ? selection.selectedStrokeIds : []}
                    strokePreview={active ? selection.mixedStrokePreview : null}
                    materials={entry.snapshot?.page.objects ?? []}
                    lassoTargets={settings.lassoTargets ?? DEFAULT_LASSO_TARGETS}
                    onLassoSelect={active ? helperLasso : undefined}
                    showSelectionBounds={!active || selection.lassoObjectIds.length === 0}
                    background={active ? session.activeBackground : (entry.snapshot?.page.background ?? { kind: "plain", color: "#ffffff" })}
                    pageWidthPt={box.widthPt}
                    pageHeightPt={box.heightPt}
                    {zoom}
                    interactive={active && !activeAddonTool}
                    root={session.root}
                    sharedStyle={session.sharedStyleSource}
                    pageTextBaselineGrid={settings.pageTextBaselineGrid}
                    presetRevision={session.presetRevision}
                    inlineEditing={focused && !sideEditorOpen}
                    onAskAI={active && settings.aiHelper.enabled ? codexAction ? (id, focus, restore) => void askEditorAI(focus, id, restore) : explainAISetup : undefined}
                    onRequestEdit={(id) => openSideEditor(id)}
                    {tool}
                    color={inkColor()}
                    widthPt={inkWidthPt()}
                    pressure={inkPressure()}
                    taper={inkTaper()}
                    taperLengthWidths={activePreset().taperLengthWidths ?? 3}
                    pattern={inkPattern()}
                    patternSpacing={inkPatternSpacing()}
                    opacity={inkOpacity()}
                    straighten={inkStraighten()}
                    shapeKind={settings.shapeKind}
                    shapeStyle={currentShapeStyle()}
                    shapeConstrain={settings.shapeConstrain}
                    shapeEndSnap={settings.shapeEndSnap}
                    drawAndHoldShapes={settings.drawAndHoldShapes}
                    heldLineMinimumPt={settings.heldLineMinimumPt}
                    eraseRadiusPt={ERASER_RADIUS_PT[settings.eraserSize]}
                    eraserReach={settings.eraserReach}
                    eraserMode={settings.eraserMode}
                    erasable={(stroke) => !stroke.groupId || (active && stroke.groupId === selection.mixedGroup?.inkGroupId)}
                    calibration={settings.calibration}
                    {pointerMapping}
                    onEraseEnd={returnFromEraser}
                    onEraserEngaged={() => activateTool("eraser")}
                    directObjectInput={active && selection.directObjectInput}
                    selectedBlockId={active ? selection.selectedTypstId : null}
                    selectedImageId={active ? selection.selectedImageId : null}
                    selectedShapeId={active ? selection.selectedShapeId : null}
                    shapesGrabbable={tool !== "eraser"}
                    moveSnap={active ? selection.moveSnap : undefined}
                    dimmedGroupChildIds={active && selection.enteredGroup
                      ? selection.enteredGroup.childIds.filter(id => id !== selection.selectedShapeId && id !== selection.selectedTypstId)
                      : []}
                    editingShapeId={active ? selection.editingShapeId : null}
                    onCompile={(id, request) =>
                      active
                        ? book.compileTypst(id, request)
                        : session.compileNeighborTypst(entry.id, id, request)}
                    onSourceChange={(id, source) => session.updateTypstSource(id, source)}
                    onTransform={(id, transform) => {
                      const group = selection.shapeGroupFor(id);
                      if (!group || group.id === selection.enteredGroup?.id) session.updateTypstTransform(id, transform);
                    }}
                    onSelectBlock={(id) => {
                      const group = selection.shapeGroupFor(id);
                      if (group && group.id !== selection.enteredGroup?.id) {
                        selection.selectGroup(group);
                        return;
                      }
                      selection.selectedTypstId = id;
                      selection.selectedImageId = null;
                      selection.selectedShapeId = null;
                      selection.editingShapeId = null;
                    }}
                    onDeselectBlock={() => (selection.selectedTypstId = null)}
                    onSelectImage={(id) => {
                      selection.selectedImageId = id;
                      selection.selectedTypstId = null;
                      selection.selectedShapeId = null;
                      selection.editingShapeId = null;
                    }}
                    onMoveImage={(id, position) => session.changeImage(id, position)}
                    onScaleImage={(id, scale) => session.changeImage(id, { scale })}
                    onSelectShape={selection.selectShape}
                    onShapeGhost={active ? selection.previewShapeGhost : undefined}
                    onChangeShape={active ? (shape, commit) => {
                      const group = selection.shapeGroupFor(shape.id);
                      if (!group || group.id === selection.enteredGroup?.id) session.changeShape(shape, commit);
                    } : undefined}
                    onEditShape={(id, editing) => {
                      selection.selectShape(id);
                      if (selection.selectedGroup) {
                        enterSelectedGroup();
                        return;
                      }
                      selection.editingShapeId = editing ? id : null;
                      session.status = notice(editing ? "workspace.editingShapeAnchorPoints" : "workspace.shapeSelected");
                    }}
                    onDrawingStart={active ? undefined : (pointerId, current) =>
                      void session.activatePage(entry.id, false, { pointerId, current })}
                    onStrokeFinalized={(stroke) =>
                      active
                        ? session.addStroke(stroke)
                        : session.commitNeighborInk(entry.id, [...session.neighborStrokesFor(entry), stroke], $t("workspace.addedInk"))}
                    onShapesErased={active ? session.replaceErasedShapes : undefined}
                    onShapeFinalized={active ? session.addShape : undefined}
                    onInkShapeRecognized={active ? session.promoteHeldInk : undefined}
                    onStrokesChange={(next, replaced) => {
                      const label = notice(replaced ? "workspace.erasedInk" : "workspace.updatedInk");
                      if (active) session.changeStrokes(next, label, replaced);
                      else session.commitNeighborInk(entry.id, next, label);
                    }}
                    onSelectionChange={(next) => {
                      if (active) selection.updateInkSelection(next);
                    }}
                    onStrokeMetrics={collectMetrics
                      ? (metrics) => {
                          if (active) recordStrokeMetrics(metrics);
                        }
                      : undefined}
                  />
                  {#if active && focused && selectedAddonTool}
                    {@const activeTool = selectedAddonTool}
                    {@const label = contributionText(activeTool.addon, activeTool.tool.label, $locale)}
                    {#key `${entry.id}/${activeTool.addon.addonId}/${activeTool.tool.id}`}
                      <AddonToolSurface tool={activeTool.tool} {label} {zoom} style={addonSlot?.style}
                        objects={session.activeSnapshot?.page.objects ?? []}
                        pointAt={navigation.pagePointAt}
                        onApply={(points) => {
                          if (session.pageInputLocked) return;
                          const pen = shapePen();
                          void session.applyAddonObjectAction(activeTool.addon.addonId,
                            { kind: "tool", id: activeTool.tool.id, points, ...(addonSlot ? { style: addonSlot.style }
                              : { pen: { strokeColor: pen.color, strokeWidthPt: pen.widthPt } }) }, label);
                        }} />
                    {/key}
                  {/if}
                  {#if active && focused && (region || (aiPanelOpen && codexSelection?.share.root === session.root && codexSelection.share.pageId === session.activePageId && !summaryDraft && !editorEntry))}
                    <HelperCrop crop={aiPanelOpen && codexSelection ? codexSelection.share.cropPt : region!} page={session.activeGeometry} {zoom} editable={aiPanelOpen}
                      onCommit={crop => { if (codexSelection) codexSelection = {...codexSelection, share: {...codexSelection.share, cropPt:crop}}; if(region) region=crop; cropVersion++; }} />
                  {/if}
                  {#if active && selection.wasmMarks.length}
                    <WasmGhost marks={selection.wasmMarks} owner={selection.wasmOwner} />
                  {/if}
                  {#if active && selection.mixedSelectionBounds}
                    <MixedSelection bounds={selection.mixedSelectionBounds} {zoom}
                      onStart={selection.beginMixedTransform} onPreview={selection.previewMixedTransform} onEnd={selection.endMixedTransform}
                      onEnter={selection.selectedGroup ? enterSelectedGroup : undefined} />
                  {/if}
                  {#if active && focused && placementGuides.length}
                    <SnapGuides guides={placementGuides} {zoom} />
                  {/if}
                  {#if active && selection.snapGuides.length}
                    <SnapGuides guides={selection.snapGuides} {zoom} />
                  {/if}
                  {#if active && keepsSelection(tool) && !shapeStamp && !selectedAddonTool && selection.selectedGroup?.stretch && session.activeSnapshot}
                    {@const group = selection.previewGroup ?? selection.selectedGroup}
                    {@const page = session.activeSnapshot.page}
                    {#key `${session.root}/${page.id}/${group.id}`}
                      <StretchHandles {group} {zoom} shapes={selection.previewShapes} pageId={page.id} revision={page.revision}
                        disabled={Boolean(selection.mixedStrokePreview)}
                        onPreview={value => stretchPreview = value} onCommit={session.stretchGroup} />
                    {/key}
                  {/if}
                {:else}
                  <span class="page-loading">{$t("workspace.loadingPage")}</span>
                {/if}
              </div>
            </div>
          </article>
        {/each}
        </div>
      </div>

    </section>
{/snippet}

<main bind:this={workspaceElement} inert={addonsOpen} tabindex="-1" class="workspace-app" class:ai-open={aiPanelOpen} onpointerdowncapture={event => {
    if (event.target instanceof Element && event.target.closest(".stretch-handles")) return;
    if (event.target instanceof Element && event.target.closest(".active-page") && !event.target.closest(".helper-crop, .selection-actions") && tool !== "lasso") region = null;
    if (groupPointer) return;
    const group = selection.enteredGroup ?? selection.selectedGroup;
    if (group && event.target instanceof Element && event.target.closest(".page-frame")) {
      const part = event.target.closest<HTMLElement | SVGElement>("[data-object-id]")?.dataset.objectId ?? groupChildAt(event);
      if (part && group.childIds.includes(part)) return;
      if (selection.enteredGroup) selection.exitGroup();
    }
    selection.closeObjectSelection(event);
  }} onkeydowncapture={event => {
    if (event.key === "Escape" && (pathRequest || pathReview) && !pathAccepting) {
      dismissPath();
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.key === "Escape" && event.target instanceof Element && event.target.closest(".shape-object") && selection.exitGroup(true)) {
      event.preventDefault();
      event.stopPropagation();
    }
  }} onfocusout={() => session.scheduleFocus()}>
<HelperWorkspace pages={helperPages} {session} bind:activityOpen bind:panelOpen={aiPanelOpen} bind:waiting={aiWaiting} hasConversation={Boolean(codexSelection && $codexStatus)} available={tauriAvailable} onError={helperError}>
{#snippet conversation(review)}
{#if codexSelection && $codexStatus}
  <CodexWorkspace {cellEntry} active={aiPanelOpen} entry={editorEntry} pages={helperPages} summary={summaryDraft} share={codexSelection.share} status={$codexStatus}
    needsPixels={helperSelectionNeedsPixels([...selectedObjectTypes(helperSourceSnapshot?.page.objects ?? [], codexSelection.share.objectIds), ...(codexSelection.share.strokeIds.length ? ["ink_group"] : [])], helperSourceSnapshot?.page.background.kind === "pdf", !codexSelection.share.objectIds.length && !codexSelection.share.strokeIds.length)} selectionLabel={!summaryDraft && !editorEntry && !codexSelection.share.objectIds.length && !codexSelection.share.strokeIds.length ? $t("codex.pdfRegion", {page: session.pageEntries.findIndex(e => e.id === codexSelection?.share.pageId)+1}) : codexSelectionLabel} cropVersion={cropVersion} defaults={settings.aiHelper} {session} {review} onHide={() => { aiPanelOpen=false; if (editorEntry) void tick().then(() => editorReturn?.()); }} onClose={() => codexSelection = null}>
    {#snippet thumbnail()}
      {#if codexSelection && helperSourceSnapshot}
        {#await import("../helper/PageAttachmentPreview.svelte")}<p>{$t("codex.readingPages")}</p>{:then module}{@const Preview = module.default}<Preview snapshot={helperSourceSnapshot} root={session.root} selection={codexSelection.share} />{/await}
      {:else}<p>{$t("codex.pageUnavailable")}</p>{/if}
    {/snippet}
  </CodexWorkspace>
{/if}
{/snippet}
</HelperWorkspace>
  {#if settingsReady}
  {#if !session.notebookChosen}
    <div class="start-slot">
      <LibrarySurface
        {tauriAvailable}
        onSettings={() => (settingsOpen = true)}
        onAddons={() => openAddons()}
        coverRevision={session.coverRevision}
        showNotebookSetup={showInitialSetup}
        location={shelfLocation}
        onOpen={(nextRoot) => void session.openNotebookAt(nextRoot)}
        onCreate={(nextRoot, setup) => {
          showInitialSetup = false;
          void session.openNotebookAt(nextRoot, { createIfMissing: true, setup }).then((opened) => {
            const starter = session.activePageId;
            if (opened && setup.fromPdf) void session.importPdf({ kind: "before", pageId: starter }, starter, setup.pdfPages);
          });
        }}
        onMove={session.moveLibrarySelection}
        returnLabel={session.openTabs.find((tab) => tab.root === session.root)?.title}
        onReturn={session.openTabs.length > 0 ? session.returnToNotebook : undefined}
        onLocationChange={(next) => (shelfLocation = next)}
        onStatus={(next) => (session.status = next)}
      />
    </div>
  {:else}
  <NotebookHeader tabs={session.openTabs} activeRoot={session.root} switchingRoot={session.switchingRoot} busy={session.busy} saving={savePending}
    warning={saveNeedsAttention} onSelect={selectTab} onClose={closeTab}
    onBeside={root => void chooseView({kind:"book",root})}
    onLibrary={() => void showLibrary()}>
    {#snippet actions()}
    <div class="command-actions">
      {#if session.pageOpen}
        <button class="icon-button" class:active={split} type="button" aria-label={$t("split.title")}
          title={$t("split.title")} aria-expanded={chooser !== null} disabled={changingSplit || session.busy || sideEditorStyle}
          onclick={() => pickPane(chooser === null ? 1 : null)}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M12 4v16"/></svg>
        </button>
        <div class="export-anchor">
          <button bind:this={exportTrigger} class="icon-button" class:active={exportOpen} type="button" aria-label={$t("workspace.exportPDF")} aria-expanded={exportOpen} title={$t("workspace.exportPDF")} onclick={() => (exportOpen = !exportOpen)} disabled={session.busy}>
            <!-- Arrow up and out of the tray: the page leaves Goodtype. Down read as "download",
                 which is the one thing this button never does. -->
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 15V4m0 0-4 4m4-4 4 4M5 17v2a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2" /></svg>
          </button>
          {#if exportOpen}
            <ExportMenu
              formats={entries("export")}
              onAddonExport={(entry, current) => void session.exportAddon(entry, current)}
              choice={exportChoice}
              pageNumber={session.pageNumber}
              pageCount={session.pageCount}
              trigger={exportTrigger}
              onChange={(next) => (exportChoice = next)}
              onExport={(next) => void session.exportPdf(next)}
              onClose={() => (exportOpen = false)}
            />
          {/if}
        </div>
      {:else}
        <button class="text-action" type="button" onclick={session.reopen} disabled={session.busy}>{$t("workspace.reopenNotebook")}</button>
      {/if}
      {#if shapePanelAvailable}
        <button bind:this={shapePanelTrigger} class="icon-button" class:active={shapePanelOpen} type="button"
          aria-label={$t("contentPacks.shapes")} aria-pressed={shapePanelOpen} title={$t("contentPacks.shapes")}
          disabled={session.busy} onclick={toggleShapePanel}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="7.5" cy="7.5" r="3.5" /><path d="M13.5 4h6.5v6.5h-6.5z" /><path d="m7.5 13.5 4 6.5h-8z" /><path d="M14 17h6M17 14v6" /></svg>
        </button>
      {/if}
      {#if session.pageOpen}
        {#if session.activeBackground.kind !== "pdf" && !session.activeCalculation}
          <button bind:this={backgroundTrigger} class="icon-button" class:active={backgroundOpen} type="button" aria-label={$t("workspace.pageBackground")} aria-expanded={backgroundOpen} title={$t("workspace.pageBackground")} disabled={session.busy} onclick={toggleBackground}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="3.5" width="14" height="17" rx="2" /><path class="paper-dots" d="M9 8.5h.01M12 8.5h.01M15 8.5h.01M9 12h.01M12 12h.01M15 12h.01M9 15.5h.01M12 15.5h.01M15 15.5h.01" /></svg>
          </button>
          {#if backgroundOpen}
            {#key session.activePageId}<AddPageMenu editBackground trigger={backgroundTrigger}
              where="after" groups={addPageGroups(true).filter(group => group.lane !== "import")}
              tones={paperTones($t)} toneId={addPageToneId}
              sizes={pageSizes($t)} sizeId={addPageSizeId} orientation={addPageOrientation}
              previewAspect={session.activeGeometry.widthPt / session.activeGeometry.heightPt}
              geometry={session.activeGeometry} currentPageId={session.activePageId}
              pageNumber={session.pageNumber} pageCount={session.pageCount} canPlaceRelative={false}
              onWhereChange={() => {}} onSizeChange={() => {}} onOrientationChange={() => {}}
              onToneChange={next => { addPageToneId = next; backgroundToneChanged = true; }} onClose={closeBackground}
            />{/key}
          {/if}
        {/if}
        <div class="add-page-anchor">
          <button bind:this={addPageTrigger} class="icon-button" class:active={addPageOpen} type="button" aria-label={$t("workspace.addPage")} aria-expanded={addPageOpen} title={$t("workspace.addPage")} disabled={session.busy} onclick={() => (addPageOpen = !addPageOpen)}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M13 3.5H7a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h6"></path><path d="M18 9.5v9"></path><path d="M13.5 14h9"></path></svg>
          </button>
          {#if addPageOpen}
            <AddPageMenu
              trigger={addPageTrigger}
              where={addPageWhere}
              groups={addPageGroups()}
              tones={paperTones($t)}
              toneId={addPageToneId}
              sizes={pageSizes($t)}
              sizeId={addPageSizeId}
              orientation={addPageOrientation}
              previewAspect={addPageGeometry.widthPt / addPageGeometry.heightPt}
              currentPageId={session.activePageId}
              pageNumber={session.pageNumber}
              pageCount={session.pageCount}
              geometry={addPageGeometry}
              canPlaceRelative={session.pageCount > 0 && Boolean(session.activePageId)}
              onWhereChange={(next) => (addPageWhere = next)}
              onToneChange={(next) => { addPageToneId = next; addPageToneChanged = true; }}
              onSizeChange={(next) => (addPageSizeId = next)}
              onOrientationChange={(next) => (addPageOrientation = next)}
              onClose={() => (addPageOpen = false)}
              generators={entries("page-generator").length ? generatorButtons : undefined}
            />
          {/if}
        </div>
      {/if}
      <button class="icon-button" class:active={searchOpen} type="button" aria-label={$t("workspace.searchTypedContent")} title={$t("workspace.searchCtrlF")} onclick={() => (searchOpen = !searchOpen)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"></circle><path d="m20 20-3.6-3.6"></path></svg>
      </button>
      <button class="icon-button" class:active={sideEditorOpen} type="button" aria-label={$t("workspace.pageTextAndTypstSourceView")} aria-pressed={sideEditorOpen} title={$t("workspace.editorViewCtrlShiftE")} onclick={toggleSideEditor}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="4.5" width="17" height="15" rx="2"></rect><path d="M10 4.5v15"></path></svg>
      </button>
      {#if settings.aiHelper.enabled}
        <!-- The AI panel's one way in and back: a toggle beside the other panel toggles, shown while AI
             helpers are on. If the helper is not running, a click says why. A dot shows while a
             conversation or an unreviewed proposal waits behind it. -->
        <button class="icon-button ai-toggle" class:active={aiPanelOpen} type="button" data-preserve-selection
          aria-label={aiWaiting && !aiPanelOpen ? $t("codex.panelWaiting") : $t("codex.panelTitle")}
          aria-pressed={aiPanelOpen} title={$t("codex.panelTitle")} onclick={toggleAiPanel}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5h14v10H10l-5 4Z"></path></svg>
          {#if aiWaiting && !aiPanelOpen}<span class="waiting-dot" aria-hidden="true"></span>{/if}
        </button>
      {/if}
      <button class="icon-button" class:active={moreOpen} bind:this={moreTrigger} type="button" aria-label={$t("workspace.moreNotebookActions")} aria-expanded={moreOpen} data-preserve-selection data-helper-activity-trigger onclick={() => (moreOpen = !moreOpen)}>
        <svg class="solid-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1.7"></circle><circle cx="12" cy="12" r="1.7"></circle><circle cx="19" cy="12" r="1.7"></circle></svg>
      </button>
    </div>
    {/snippet}
  </NotebookHeader>

  {#if moreOpen}
    <OverflowMenu
      title={session.pageOpen ? $t("workspace.pageOf2", { "pageNumber": session.pageNumber, "pageCount": session.pageCount }) : $t("workspace.notebook")}
      subtitle={session.root ? session.notebookTitle : $t("workspace.opening")}
      sections={menuSections()}
      trigger={moreTrigger}
      onClose={() => (moreOpen = false)}
    />
  {/if}

  <PythonInstall workspace={calculations} />
  {#if session.pageOpen}
    <div class="workspace-split" class:panel-right={settings.sideEditorDock === "right"} inert={session.pageReplacing}>
    {#if sideEditorOpen}
      <!-- Typst source is locked with every other edit while a failed save is unresolved. -->
      <div class="side-editor-lock" inert={session.pageInputLocked}>
      {#snippet calculationEditor()}
        {#if calculations.selected?.root === session.root && calculations.selected.pageId === session.activePageId}
          <div use:mountCalculationEditor></div>
        {:else}<p>{$t("calculation.selectCell")}</p>{/if}
      {/snippet}
      <SideEditor
        customEditor={session.activeCalculation ? calculationEditor : undefined}
        customTitle={session.activeCalculation ? $t("calculation.page") : undefined}
        bind:this={sideEditor}
        onAskAI={settings.aiHelper.enabled && !templateEditor.draft ? session.activeCalculation ? calculations.selected?.root === session.root && calculations.selected.pageId === session.activePageId ? askSelectedCellAI : undefined : codexAction ? askEditorAI : explainAISetup : undefined}
        mode={sideEditorMode}
        source={templateEditor.draft ? templateEditor.draft.source : sideEditorStyle ? session.sharedStyleSource : (sideEditorBlock?.source ?? "")}
        styleTitle={templateEditor.draft ? $t("workspace.template2", { "name": templateEditor.draft.name }) : $t("workspace.notebookStyle")}
        blockLabel={sideEditorPageText
          ? $t("workspace.pageText")
          : sideEditorBlockId
            ? $t("workspace.typstBlock", { "sideEditorBlockId": sideEditorBlockId })
            : ""}
        pageNumber={sideEditorPageNumber}
        hasAnyBlock={Boolean(session.pageTypst) || session.typstBlocks.length > 0}
        root={session.root}
        dock={settings.sideEditorDock}
        width={settings.sideEditorWidth}
        diagnostics={templateEditor.draft
          ? (session.presets.find((preset) => preset.importPath === templateEditor.draft?.path)?.diagnostics ?? [])
          : (sideEditorBlock?.result?.diagnostics ?? [])}
        pageText={sideEditorPageText}
        pageTextLineWrap={settings.pageTextLineWrap}
        presets={session.presets}
        {presetBusy}
        blockControls={typstSizeControls}
        onChange={(next) =>
          templateEditor.draft
            ? (session.markCanonicalEdit(), updateTemplate(next))
            : sideEditorStyle
            ? session.updateSharedStyle(next)
            : sideEditorBlock && session.updateTypstSource(sideEditorBlock.id, next)}
        onClose={closeSideEditor}
        onDockChange={(dock) => changeSettings({ ...settings, sideEditorDock: dock })}
        onWidthChange={(next) => changeSettings({ ...settings, sideEditorWidth: next })}
        onGoToBlock={() => {
          if (sideEditorMode === "away" && sideEditorPageId) session.scrollToPage(sideEditorPageId);
          else if (session.typstBlocks[0]) openSideEditor(session.typstBlocks[0].id);
        }}
        onCreatePageText={openPageText}
        onCreateBlock={() => {
          session.addTypstBlock();
          void tick().then(() => {
            const added = session.typstBlocks.at(-1);
            if (added) openSideEditor(added.id);
          });
        }}
        onPresetAction={(action) => void changePagePreset(action)}
        onPageTextLineWrapChange={(pageTextLineWrap) =>
          changeSettings({ ...settings, pageTextLineWrap })}
      />
      </div>
    {/if}
    <div class="workspace-surround" class:divided={split || chooser !== null} class:palette-top={paletteDock==="top"} bind:this={paletteWorkspace}>
      <SplitLayout split={split || chooser !== null} choosing={chooser} fingerDraws={settings.drawWithFinger} pdf={Boolean(pdf)} active={side}
        titles={[titleFor(firstBook,firstView),pdf ? pdf.sourcePath.split("/").at(-1) ?? $t("split.pdf") : titleFor(secondaryBook ?? firstBook,secondView)]}
        onChoose={pickPane} onClose={which=>chooser !== null ? pickPane(null) : void closeView(which)} onActivate={activateSide}>
        {#snippet picker()}
          {@const choosing = chooser === 1 && secondaryBook ? secondaryBook.session : firstBook.session}
          <SplitChooser root={choosing.root} tabs={choosing.openTabs} pages={choosing.pageEntries}
            current={choosing.activePageId} pdfAllowed={chooser === 1}
            materials={choosing.activeSnapshot?.page.objects.flatMap(o=>o.type === "pdf_material" ? [o] : []) ?? []}
            location={shelfLocation} coverRevision={choosing.coverRevision} onStatus={message=>choosing.status=message}
            onChoose={target => chooseView(target)}/>
        {/snippet}
        {#snippet primary()}{#key firstBook}{@render canvas(firstBook,firstView,0)}{/key}{/snippet}
        {#snippet secondary()}
          {#if split && pdf}
            <SplitPdf root={pdf.root} sourcePath={pdf.sourcePath} initialPage={pdf.initialPage} touchGlide={settings.touchGlide} reducedMotion={settings.reducedMotion}/>
          {:else if split}
            {#key secondaryBook}
              {@render canvas(secondaryBook ?? firstBook,secondView,1)}
            {/key}
          {/if}
        {/snippet}
      </SplitLayout>
      {#if overviewOpen && session.notebookManifest}
        <PageOverview
          id={OVERVIEW_ID}
          pages={session.pageEntries.map((entry) => {
            const geometry = entry.id === session.activePageId ? session.activeGeometry : (entry.snapshot?.page.geometry ?? entry.geometry);
            return { id: entry.id, widthPt: geometry.widthPt, heightPt: geometry.heightPt, calculation: Boolean(entry.snapshot?.page.calculation) };
          })}
          activePageId={session.activePageId}
          root={session.root}
          thumbnails={tauriAvailable}
          pageTextBaselineGrid={settings.pageTextBaselineGrid}
          pageSaves={session.pageSaves}
          reducedMotion={settings.reducedMotion}
          onOpenPage={(pageId) => session.scrollToPage(pageId)}
          onBeside={id => {
            overviewOpen = false;
            void chooseView({ kind: "page", root: session.root, id }, 1);
          }}
          onGoToNumber={(number) => void session.goToPageNumber(number)}
          onReorder={(order) => void session.reorderTo(order)}
          onDelete={(ids) => void session.deletePages(ids)}
          onClose={closeOverview}
        />
      {/if}

      <BackToCellChip
        viewport={pageViewport}
        pageNumber={(pageId) => session.pageEntries.findIndex((entry) => entry.id === pageId) + 1}
        overPalette={paletteDock === "bottom"}
        reducedMotion={settings.reducedMotion}
      />

      {#if navigation.touchHistoryToast}
        {#key navigation.touchHistoryToast}
          <div class="touch-history-toast" class:below-palette={paletteDock === "top"}
            class:reduced-motion={settings.reducedMotion} role="status" aria-live="polite">
            {renderMessage(navigation.touchHistoryToast.label, $t)}
          </div>
        {/key}
      {/if}

      {#if navigation.pull}
        <!-- Above the palette when it is docked at the bottom, so the bar never hides the ring. -->
        <div
          class="pull-badge"
          class:ready={navigation.pullFill >= 1}
          class:over-palette={paletteDock === "bottom"}
          style:opacity={Math.min(1, navigation.pullFill * 3)}
          role="status"
          aria-live="polite"
        >
          <svg viewBox="0 0 40 40" aria-hidden="true">
            <circle class="track" cx="20" cy="20" r="17" />
            <circle
              class="fill"
              cx="20"
              cy="20"
              r="17"
              pathLength="100"
              stroke-dasharray={`${navigation.pullFill * 100} 100`}
              transform="rotate(-90 20 20)"
            />
            {#if navigation.pullFill >= 1}
              <path class="mark" d="M13 20.5l5 5 9-10" />
            {:else}
              <path class="mark" d="M20 13v14M13 20h14" />
            {/if}
          </svg>
          <span>
            {navigation.pullFill >= 1
              ? $t("workspace.releaseToAdd", { "value1": navigation.pullPaper ? (navigation.pullPaper.background.kind === "template" ? navigation.pullPaper.background.template.name : $t("workspace.plain")) : $t("workspace.newPage") })
              : $t("workspace.pullToAddAPage")}
          </span>
        </div>
      {/if}

      {#if shapePanelOpen && !session.activeCalculation}
        <ShapePanel libraries={shapeShelves} recent={shapeRecent} stamp={shapeStamp} failure={shapeFailure}
          dock={paletteDock === "right" ? "left" : "right"}
          --shape-panel-top={`${shapePanelInset.top}px`} --shape-panel-bottom={`${shapePanelInset.bottom}px`}
          onStamp={choice => { shapeFailure = null; shapeStamp = nextStamp(shapeStamp, { type: "tile", choice }); if (!shapeStamp) hideShapeGhost(); }}
          onPlace={choice => void placePackShape(choice, null, true)}
          onDrag={dragPackShape} onClose={closeShapePanel} />
      {/if}

      {#if !session.activeCalculation}
      <NotebookPalette workspace={paletteWorkspace} {settings} {changeSettings} onStatus={next => { session.status = next; }}
        bind:paletteDock bind:paletteElement bind:paletteDragging bind:baseRailWidth={addonRailWidth} bind:railAvailableWidth={workspaceWidth} {closeToolCard}
        onUndo={session.undo} onRedo={session.redo}
        undoDisabled={session.busy || session.pendingTransactions > 0 || !session.canUndo}
        redoDisabled={session.busy || session.pendingTransactions > 0 || !session.canRedo}>
        {#snippet cards()}
        {#if eraserEditor}
          <PaletteEditor title={$t("workspace.eraser")} anchor={eraserEditor} dock={paletteDock}
            onClose={closeEraserEditor} onDismiss={closeToolCard}>
            <EraserPanel precise={settings.eraserMode === "precise"}
              onPreciseChange={(enabled) => changeSettings({ ...settings, eraserMode: enabled ? "precise" : "stroke" })}
              highlightsOnly={settings.eraserReach === "highlighter"} returns={settings.eraserReturns}
              onHighlightsChange={(enabled) => changeSettings({ ...settings, eraserReach: enabled ? "highlighter" : "everything" })}
              onReturnsChange={(eraserReturns) => changeSettings({ ...settings, eraserReturns })} />
          </PaletteEditor>
        {/if}
        {#if lassoEditor}
          <PaletteEditor title={$t("workspace.lasso")} anchor={lassoEditor} dock={paletteDock} onClose={closeLassoEditor} onDismiss={closeToolCard}>
            <LassoPanel targets={settings.lassoTargets ?? DEFAULT_LASSO_TARGETS}
              onChange={lassoTargets => changeSettings({ ...settings, lassoTargets })} />
          </PaletteEditor>
        {/if}
        {#if paletteEditor}
          {#key paletteEditor.anchor}
            <PaletteEditor title={paletteEditor.kind === "width" ? (paletteEditor.adding ? $t("workspace.addStroke") : $t("workspace.stroke")) : paletteEditor.adding ? $t("workspace.addColour") : $t("workspace.colour")}
              anchor={paletteEditor.anchor} dock={paletteDock} onClose={closePaletteEditor} onDismiss={closeToolCard}>
              {#if paletteEditor.kind === "width"}
                {@const penLike = tool === "pen" || restyling}
                <WidthPanel embedded widthPt={Number.isFinite(activeWidth) ? activeWidth : settings.penWidths[0]} kind={tool === "highlighter" && !restyling ? "highlighter" : "pen"}
                  minimumMm={WIDTH_BOUNDS_MM[tool === "highlighter" && !restyling ? "highlighter" : "pen"].minimum}
                  maximumMm={WIDTH_BOUNDS_MM[tool === "highlighter" && !restyling ? "highlighter" : "pen"].maximum}
                  pattern={addonSlot?.style.pattern ?? (restyling ? selectionStyle.pattern : inkPattern())}
                  onPatternChange={penLike ? setActivePattern : undefined}
                  spacing={addonSlot?.style.patternSpacing ?? (restyling ? selectionStyle.spacing : inkPatternSpacing())}
                  onSpacingChange={penLike ? setActiveSpacing : undefined}
                  canRemove={!restyling && paletteEditor.index >= 0 && canRemoveWidth(activeWidthChips)}
                  adding={paletteEditor.adding}
                  taken={(width) => !restyling && widthTaken(activeWidthChips, width, paletteEditor?.index ?? -1)}
                  onCommit={(width) => { if (!paletteEditor) return; if (restyling) setActiveWidth(width); else if (paletteEditor.index < 0) addWidth(width); else editWidth(paletteEditor.index, width); closePaletteEditor(); }}
                  onAdd={(width, pattern, spacing) => { addWidth(width, pattern, spacing); closePaletteEditor(); }}
                  onRemove={() => { if (paletteEditor) removeWidth(paletteEditor.index); closePaletteEditor(); }}
                  onClose={closePaletteEditor} />
              {:else}
                <ColorPanel embedded value={activeInkColor} recent={settings.recentColors} palettes={packPalettes}
                  mode={paletteEditor.adding ? "add" : "edit"}
                  canRemove={paletteEditor.index >= 0 && activeColorChips.length > 1}
                  onPick={(color) => { if (!paletteEditor) return; if (paletteEditor.adding) addSwatch(color); else if (paletteEditor.index >= 0) editSwatch(paletteEditor.index, color); else setActiveColor(color); closePaletteEditor(); }}
                  onChange={paletteEditor.adding ? undefined : (color) => { if (!paletteEditor) return; if (paletteEditor.index >= 0) editSwatch(paletteEditor.index, color); else setActiveColor(color); }}
                  onRemove={() => { if (!paletteEditor) return; const index = paletteEditor.index; removeSwatch(index); setActiveColor(activeColorChips[Math.min(index, activeColorChips.length - 1)]); closePaletteEditor(); }}
                  onClose={closePaletteEditor} />
              {/if}
            </PaletteEditor>
          {/key}
        {/if}
        {#if shapeCard}
          <div class="palette-panel-anchor card" style:--anchor={`${shapeCard.anchor}px`}>
            <ShapeCard
              dock={paletteDock}
              kind={settings.shapeKind}
              fill={settings.shapeFill}
              constrain={settings.shapeConstrain}
              endSnap={settings.shapeEndSnap}
              drawAndHold={settings.drawAndHoldShapes}
              minimumLineLengthPt={settings.heldLineMinimumPt}
              onMinimumLineLengthChange={(heldLineMinimumPt) => changeSettings({ ...settings, heldLineMinimumPt })}
              strokeColor={currentShapeStyle().strokeColor}
              strokeWidthPt={currentShapeStyle().strokeWidthPt}
              endCap={settings.shapeEndCap}
              onEndCapChange={(shapeEndCap) => changeSettings({ ...settings, shapeEndCap })}
              pattern={settings.shapePattern}
              onPatternChange={(shapePattern) => changeSettings({ ...settings, shapePattern })}
              spacing={settings.shapePatternSpacing}
              onSpacingChange={(shapePatternSpacing) =>
                changeSettings({ ...settings, shapePatternSpacing })}
              onKindChange={(shapeKind) => changeSettings({ ...settings, shapeKind })}
              onFillChange={(shapeFill) => changeSettings({ ...settings, shapeFill })}
              onConstrainChange={(shapeConstrain) =>
                changeSettings({ ...settings, shapeConstrain })}
              onEndSnapChange={(shapeEndSnap) => changeSettings({ ...settings, shapeEndSnap })}
              onDrawAndHoldChange={(drawAndHoldShapes) =>
                changeSettings({ ...settings, drawAndHoldShapes })}
              onClose={closeToolCard}
            />
          </div>
        {/if}
        {#if addonCard && selectedAddonTool && toolSettings}
            <ToolCard dock={paletteDock} tool="addon" anchor={addonCard}
              label={contributionText(toolSettings, selectedAddonTool.tool.label, $locale)}
              addonStyle={addonSlot?.style}
              onPatternChange={setActivePattern} onSpacingChange={setActiveSpacing}
              onOpacityChange={(opacity) => { if (addonSlot) updateAddonSlot({ ...addonSlot, style: { ...addonSlot.style, opacity } }); }}
              onClose={closeAddonCard}>
              <AddonToolOptions addon={toolSettings} fields={addonCardFields}
                disabled={addonSettingPending} onChange={updateAddonToolField} />
            </ToolCard>
        {/if}
        {#if toolCard && toolCardPreset}
          <div class="palette-panel-anchor card" style:--anchor={`${toolCard.anchor}px`}>
            <ToolCard
              dock={paletteDock}
              tool={toolCard.kind}
              label={toolCard.kind === "highlighter" ? $t("workspace.highlighter") : $t("workspace.pen5", { "slot": toolCard.slot })}
              preset={toolCardPreset}
              smoothing={settings.calibration.smoothing}
              opacity={settings.highlighterOpacity}
              straighten={settings.highlighterStraighten}
              behindInk={settings.highlighterBehindInk}
              taperEnds={settings.highlighterTaper}
              onChange={updateToolPreset}
              onSmoothingChange={(smoothing) =>
                changeSettings({ ...settings, calibration: { ...settings.calibration, smoothing } })}
              onOpacityChange={(highlighterOpacity) =>
                changeSettings({ ...settings, highlighterOpacity })}
              onStraightenChange={(highlighterStraighten) =>
                changeSettings({ ...settings, highlighterStraighten })}
              onBehindInkChange={(highlighterBehindInk) =>
                changeSettings({ ...settings, highlighterBehindInk })}
              onTaperEndsChange={(highlighterTaper) => changeSettings({ ...settings, highlighterTaper })}
              onClose={closeToolCard}
            />
          </div>
        {/if}
        {/snippet}
        {#snippet tools()}

          <PaletteTools
            {settings}
            activeCommands={activePaletteCommands}
            expandedCommand={expandedPaletteCommand}
            horizontal={paletteDock === "top" || paletteDock === "bottom"}
            onActivate={(command, tile) => paletteCommands[command](tile)}
            addonTools={visibleAddonTools} {activeAddonTool} addonCardOpen={!!addonCard} onAddonTool={selectAddonTool}
          />

          {#if toolSettings && addonSegments.length && horizontalPalette}
            <div class="addon-segments" class:measuring={!addonSegmentsInRail} inert={!addonSegmentsInRail}>
              <div class="addon-tracks" bind:clientWidth={addonSegmentsWidth}>
                <AddonToolOptions addon={toolSettings} fields={addonSegments} rail
                  disabled={addonSettingPending} onChange={updateAddonToolField} />
              </div>
            </div>
          {/if}
          {#if addonSlot || (!activeAddonTool && paletteContext)}
            <PalettePocket
              kind={addonSlot ? "ink" : paletteContext ?? "ink"}
              horizontal={paletteDock === "top" || paletteDock === "bottom"}
              widths={activeWidthChips}
              {activeWidth}
              colors={activeColorChips}
              activeColor={activeInkColor}
              opacity={addonSlot?.style.opacity ?? (tool === "highlighter" ? settings.highlighterOpacity : 1)}
              eraserSizes={ERASER_SIZE_OPTIONS}
              eraserSize={settings.eraserSize}
              pattern={addonSlot?.style.pattern ?? (restyling ? selectionStyle.pattern : inkPattern())}
              patternOf={!addonSlot && (tool === "pen" || restyling) ? (width) => patternForWidth(settings.penWidthPatterns, width) : undefined}
              forSelection={restyling}
              matchPattern={restyling}
              expandedEditor={paletteEditor?.adding ? null : paletteEditor?.kind ?? null}
              addingColor={paletteEditor?.kind === "color" && paletteEditor.adding}
              addingWidth={paletteEditor?.kind === "width" && paletteEditor.adding}
              onPickWidth={(width) => { closeToolCard(); setActiveWidth(width); }}
              onPickColor={(color) => { closeToolCard(); setActiveColor(color); }}
              onEditWidth={(index, tile) => openPaletteEditor("width", index, tile)}
              onEditColor={(index, tile) => openPaletteEditor("color", index, tile)}
              onPickEraserSize={setEraserSize}
              canAddColor={activeColorChips.length < MAX_SWATCHES}
              onAddColor={(tile) => openPaletteEditor("color", -1, tile, true)}
              canAddWidth={activeWidthChips.length < MAX_WIDTHS}
              onAddWidth={(tile) => openPaletteEditor("width", -1, tile, true)}
            />
          {/if}        {/snippet}

      {#if !activeAddonTool}
      {#if selection.contextMenu}
        <div class="context-actions" use:dismissable={{ onClose: () => (selection.contextMenu = null), swallow: true }}>
          {#if selection.selectedStrokeIds.length > 0 || selection.groupedStrokeIds.length > 0 || selection.lassoObjectIds.length > 0}
            <SelectionActions
              bind:element={selection.contextBarElement}
              subject={selection.lassoObjectIds.length ? "items" : "ink"}
              left={selection.contextBarPosition.left}
              top={selection.contextBarPosition.top}
              ready={selection.contextBarPosition.ready}
              canMoveBack={selection.canMoveInkVisual(-1)}
              canMoveForward={selection.canMoveInkVisual(1)}
              onMove={(direction) => selection.fromContext(() => selection.changeInkVisualOrder(direction))()}
              onCut={selection.fromContext(() => selection.copySelection(true))}
              onShare={shareAction}
          onAI={settings.aiHelper.enabled ? codexAction ?? explainAISetup : undefined}
              onCopy={selection.fromContext(() => selection.copySelection())}
              onPaste={selection.fromContext((at) => selection.clipboard && selection.pasteBundle(selection.clipboard, at))}
              pasteDisabled={!selection.clipboard}
              onDuplicate={selection.fromContext(selection.duplicateSelection)}
              onDelete={selection.fromContext(() => selection.deleteSelection())}
              onTranscribe={canTranscribe() ? selection.fromContext(openTranscription) : undefined}
              addonCommands={selectionAddonCommands().map(command => ({ ...command, onSelect: selection.fromContext(command.onSelect) }))}
              align={selection.lassoObjectIds.length && selection.alignCount >= 2 ? {
                count: selection.alignCount,
                onAlign: (mode) => selection.fromContext(() => selection.alignSelection(mode))(),
                onDistribute: (axis) => selection.fromContext(() => selection.distributeSelection(axis))(),
              } : undefined}
            />
          {:else if selection.selectedImageId || selection.selectedTypstId || selection.selectedShapeId}
            <SelectionActions
              bind:element={selection.contextBarElement}
              subject={selection.selectedImageId ? "image" : selection.selectedShapeId ? "shape" : "Typst block"}
              shapeCaps={selectedShapeCaps}
              left={selection.contextBarPosition.left}
              top={selection.contextBarPosition.top}
              ready={selection.contextBarPosition.ready}
              canMoveBack={selection.canMoveVisual(-1)}
              canMoveForward={selection.canMoveVisual(1)}
              onMove={(direction) => selection.fromContext(() => selection.changeVisualOrder(direction < 0 ? "backward" : "forward"))()}
              canArrangeBack={selection.canMoveVisual(-1)}
              canArrangeFront={selection.canMoveVisual(1)}
              onArrange={(edge) => selection.fromContext(() => selection.changeVisualOrder(edge))()}
              canReadEarlier={selection.canMoveReading(-1)}
              canReadLater={selection.canMoveReading(1)}
              onReadingOrder={(direction) => selection.fromContext(() => selection.changeReadingOrder(direction))()}
              onCut={selection.fromContext(() => selection.copySelection(true))}
              onShare={shareAction}
          onAI={settings.aiHelper.enabled ? codexAction ?? explainAISetup : undefined}
              onCopy={selection.fromContext(() => selection.copySelection())}
              onPaste={selection.fromContext((at) => selection.clipboard && selection.pasteBundle(selection.clipboard, at))}
              pasteDisabled={!selection.clipboard}
              onDuplicate={selection.fromContext(selection.duplicateSelection)}
              onDelete={selection.fromContext(() => selection.deleteSelection())}
              addonCommands={selectionAddonCommands().map(command => ({ ...command, onSelect: selection.fromContext(command.onSelect) }))}
            />
          {:else}
            <SelectionActions
              bind:element={selection.contextBarElement}
              subject="page"
              left={selection.contextBarPosition.left}
              top={selection.contextBarPosition.top}
              ready={selection.contextBarPosition.ready}
              onPaste={selection.fromContext((at) => selection.clipboard && selection.pasteBundle(selection.clipboard, at))}
              pasteDisabled={!selection.clipboard}
            />
          {/if}
        </div>
      {:else if region}
        <SelectionActions bind:element={selection.selectionToolbarElement} subject="items" left={selection.selectionToolbarPosition.left} top={selection.selectionToolbarPosition.top} ready={selection.selectionToolbarPosition.ready} onAI={settings.aiHelper.enabled ? codexAction ?? explainAISetup : undefined} onShare={shareAction} />
      {:else if selection.selectedStrokeIds.length > 0 || selection.groupedStrokeIds.length > 0 || selection.lassoObjectIds.length > 0}
        <SelectionActions
          bind:element={selection.selectionToolbarElement}
          subject={selection.lassoObjectIds.length ? "items" : "ink"}
          left={selection.selectionToolbarPosition.left}
          top={selection.selectionToolbarPosition.top}
          ready={selection.selectionToolbarPosition.ready}
          canMoveBack={selection.canMoveInkVisual(-1)}
          canMoveForward={selection.canMoveInkVisual(1)}
          onMove={selection.changeInkVisualOrder}
          grouped={Boolean(selection.selectedGroup) || selection.groupedStrokeIds.length > 0}
          onGroup={selection.selectedGroup ? selection.ungroupShapes : selection.lassoObjectIds.length ? undefined : selection.groupedStrokeIds.length > 0
            ? selection.ungroupInk
            : selection.selectedTypstId
              ? selection.groupSelectedInk
              : undefined}
          onConvert={!selection.lassoObjectIds.length && selection.selectedStrokeIds.length === 1 ? session.convertSelectedInkToShape : undefined}
          onTranscribe={canTranscribe() ? openTranscription : undefined}
          addonCommands={selectionAddonCommands()}
          align={selection.lassoObjectIds.length && selection.alignCount >= 2 ? {
            count: selection.alignCount, onAlign: selection.alignSelection, onDistribute: selection.distributeSelection,
          } : undefined}
          onShare={shareAction}
          onAI={settings.aiHelper.enabled ? codexAction ?? explainAISetup : undefined}
          onCopy={() => void selection.copySelection()}
          onDuplicate={() => void selection.duplicateSelection()}
          onDelete={selection.hasCopyableSelection() ? () => void selection.deleteSelection() : undefined}
        />
      {:else if selection.selectedImageId || selection.selectedTypstId || selection.selectedShapeId}
        <SelectionActions
          bind:element={selection.selectionToolbarElement}
          subject={selection.selectedImageId ? "image" : selection.selectedShapeId ? "shape" : "Typst block"}
          shapeCaps={selectedShapeCaps}
          left={selection.selectionToolbarPosition.left}
          top={selection.selectionToolbarPosition.top}
          ready={selection.selectionToolbarPosition.ready}
          canMoveBack={selection.canMoveVisual(-1)}
          canMoveForward={selection.canMoveVisual(1)}
          onMove={(direction) => selection.changeVisualOrder(direction < 0 ? "backward" : "forward")}
          canArrangeBack={selection.canMoveVisual(-1)}
          canArrangeFront={selection.canMoveVisual(1)}
          onArrange={(edge) => selection.changeVisualOrder(edge)}
          canReadEarlier={selection.canMoveReading(-1)}
          canReadLater={selection.canMoveReading(1)}
          onReadingOrder={(direction) => selection.changeReadingOrder(direction)}
          onShare={shareAction}
          onAI={settings.aiHelper.enabled ? codexAction ?? explainAISetup : undefined}
          onCopy={() => void selection.copySelection()}
          onDuplicate={() => void selection.duplicateSelection()}
          onDelete={() => void selection.deleteSelection()}
          addonCommands={selectionAddonCommands()}
        />
      {/if}

      {/if}
      </NotebookPalette>
      {/if}
    </div>
    </div>
  {:else}
    <section class="closed-state">
      <span class="closed-mark" aria-hidden="true"></span><h1>{$t("workspace.notebookClosed")}</h1>
      <p>{$t("workspace.theConfirmedLocalFilesAreStillSafe")}</p>
      <button type="button" onclick={session.reopen} disabled={session.busy}>{$t("workspace.reopenNotebook")}</button>
    </section>
  {/if}

  {#if pathReview}
    <div class="path-review" role="group" aria-label={$t("addons.pathReview", { addon: addonText(pathReview.addon, $locale) })}>
      <span>{$t("addons.pathReview", { addon: addonText(pathReview.addon, $locale) })}
        {$t(pathReview.kind === "pathStart" ? "addons.pathStart" : pathReview.kind === "pathEnd" ? "addons.pathEnd" : "addons.pathBoth")}</span>
      <button type="button" disabled={pathAccepting} onclick={() => void acceptPath()}>{$t("addons.pathAccept")}</button>
      <button type="button" disabled={pathAccepting} onclick={dismissPath}>{$t("addons.pathDismiss")}</button>
    </div>
  {:else if pathUndo && pathUndo.root === session.root && pathUndo.pageId === session.activePageId &&
    pathUndo.revision === session.activeSnapshot?.page.revision && session.canUndo}
    <div class="path-review" role="status">
      <span>{$t("addons.objectActionApplied", { label: pathUndo.addon })}</span>
      <button type="button" disabled={session.pendingTransactions > 0} onclick={() => { pathUndo = null; void session.undo(); }}>{$t("addons.pathUndo")}</button>
    </div>
  {/if}
  <WorkspaceStatus toolLabel={currentToolLabel()} toolDetail={currentToolDetail()} status={session.status} transactionFailed={session.transactionFailed}
    pageNumber={session.activePageNumber()} pageCount={session.notebookManifest?.pages.length ?? 1} {zoom}
    {saveNeedsAttention} {savePending} onZoom={navigation.changeZoom}
    {overviewOpen} overviewId={OVERVIEW_ID} onToggleOverview={() => void toggleOverview()}
    onSave={() => void saveAll()}
    canRetrySave={session.canRetrySave} onRetrySave={() => void session.retrySave()} />

  {#if searchOpen}
    <SearchOverlay
      root={session.root}
      {tauriAvailable}
      onNavigate={(hit) => void session.navigateToSearchHit(hit)}
      onClose={() => (searchOpen = false)}
    />
  {/if}

  {#if session.conflictDetail}
    <ConflictDialog
      detail={session.conflictDetail}
      onReload={() => {
        session.conflictDetail = null;
        void session.reopen();
      }}
      onCancel={() => (session.conflictDetail = null)}
    />
  {/if}
  {#if transcribing && session.isReviewOnActivePage(transcribing)}
    <TranscriptionPanel
      polylines={transcribing.polylines}
      bounds={transcribing.bounds}
      context={{ root: transcribing.root, page: { widthPt: session.activeGeometry.widthPt, heightPt: session.activeGeometry.heightPt } }}
      recognizers={recognition?.recognizers ?? []}
      math={recognition?.math ?? null}
      mathAddon={recognition?.mathAddon ?? null}
      onInsert={insertTranscription}
      onClose={() => (transcribing = null)}
    />
  {/if}
  {#if formRun && session.isReviewOnActivePage(formRun)}
    {@const run = formRun}
    <AddonForm entries={run.entries} root={run.root} pageId={run.pageId}
      geometry={run.position ? addPageGeometry : null} flush={session.persist}
      commit={(preview, direct) => session.commitAddonForm(preview.id, direct, run.position)}
      trigger={run.position ? addPageTrigger : moreTrigger}
      onClose={() => (formRun = undefined)} />
  {/if}
  {#if addonRun && session.isReviewOnActivePage(addonRun)}
    {#key addonRun.key}
      <AddonCommandPanel
        root={addonRun.root}
        pageId={addonRun.pageId}
        strokeIds={addonRun.strokeIds}
        command={addonRun.command}
        flush={session.persist}
        insert={session.insertAddonProposal}
        changeMark={() => `${session.revision}:${session.editGeneration}`}
        undo={session.undo}
        onClose={() => (addonRun = null)}
      />
    {/key}
  {/if}
  {#if session.confirmingPageDelete !== null}
    <ConfirmDialog
      title={$t("workspace.deletePage3", { "confirmingPageDelete": session.confirmingPageDelete })}
      detail={$t("workspace.itsFilesAreKeptForRecoveryBut")}
      confirmLabel={$t("workspace.deletePage2")}
      onConfirm={() => void session.confirmDeleteActivePage()}
      onCancel={() => (session.confirmingPageDelete = null)}
    />
  {/if}

  {#if session.recoveryOpen && session.recoveryCandidates.length > 0}
    <RecoveryDialog
      candidates={session.recoveryCandidates}
      busy={session.recoveryBusy}
      onRestore={(fileName) => void session.restoreRecovery(fileName)}
      onDiscard={(fileName) => void session.discardRecovery(fileName)}
      onClose={() => (session.recoveryOpen = false)}
    />
  {/if}
  {/if}

  {#if settingsOpen}
    <SettingsPanel
      initialGroup={settingsInitialGroup}
      {themes}
      selectedBlockFont={selection.selectedTypstId ? blockFont(session.typstBlocks.find(block => block.id === selection.selectedTypstId)?.source ?? "") : null}
      onFontChange={changeInlineFont}
      {settings}
      actions={{ restartForUpdate, browseAddons: () => openAddons(true), openMetrics: () => (metricsOpen = true), changePython: () => { settingsOpen = false; void calculations.changePython(); } }}
      onChange={changeSettings}
      onClose={() => { settingsOpen = false; settingsInitialGroup = "appearance"; }}
    />
  {/if}

  {#if collectMetrics && metricsOpen}
    <div class="panel-scrim" role="presentation">
      <aside class="diagnostics-panel" aria-label={$t("workspace.timingEvidence")}>
        <div class="panel-heading">
          <div><span>{$t("workspace.localDiagnostics")}</span><h2>{$t("workspace.timingEvidence")}</h2></div>
          <button class="icon-button" type="button" aria-label={$t("workspace.closeTimingEvidence")} onclick={() => (metricsOpen = false)}>×</button>
        </div>
        <p class="diagnostic-path">{session.root}\.goodtype\phase0-metrics.json</p>
        <dl>
          <dt>{$t("workspace.recordedStrokes")}</dt><dd>{strokeMetrics.length}</dd>
          <dt>{$t("workspace.activeFeedbackMedianPWorst")}</dt><dd>{timingSummary("activeFeedbackMs")}</dd>
          <dt>{$t("workspace.maximumSampleGapMedianPWorst")}</dt><dd>{timingSummary("maxSampleGapMs")}</dd>
          <dt>{$t("workspace.strokeCommitMedianPWorst")}</dt><dd>{timingSummary("commitMs")}</dd>
          <dt>{$t("workspace.latestTypstCompile")}</dt><dd>{$t("workspace.msDebounce", { "value1": milliseconds(compileMs), "TYPST_IDLE_DEBOUNCE_MS": TYPST_IDLE_DEBOUNCE_MS })}</dd>
          <dt>{$t("workspace.latestZoomFrame")}</dt><dd>{milliseconds(zoomFrameMs)}</dd>
          <dt>{$t("workspace.zoomIntervalAverage")}</dt><dd>{milliseconds(navigation.zoomIntervals?.average ?? null)}</dd>
          <dt>{$t("workspace.zoomIntervalWorst")}</dt><dd>{milliseconds(navigation.zoomIntervals?.worst ?? null)}</dd>
          <dt>{$t("workspace.saveReopenExport")}</dt><dd>{milliseconds(session.saveMs)} / {milliseconds(session.reopenMs)} / {milliseconds(session.exportMs)}</dd>
        </dl>
      </aside>
    </div>
  {/if}
  <p class="screen-reader-status" aria-live="polite">{renderMessage(session.status, $t)}</p>
  {/if}
</main>
{#snippet generatorButtons(position: PagePosition)}
  {#each contributions.filter(addon => addon.enabled && addon.commands.some(command => command.surface === "page-generator")) as addon (addon.addonId)}
    <div class="generator-group" role="group" aria-label={contributionText(addon, "name", $locale)}>
      <span>{contributionText(addon, "name", $locale)}</span>
      {#each addon.commands.filter(command => command.surface === "page-generator") as command (command.id)}
        <button type="button" onclick={() => {
          formRun = { entries: [{ addon, command }], position, pageId: session.activePageId, root: session.root };
          addPageOpen = false;
        }}>{contributionText(addon, command.label, $locale)}</button>
      {/each}
    </div>
  {/each}
{/snippet}
{#if addonsOpen}<AddonStore onClose={closeAddons} beta={settings.includeBetaReleases} onUpdateApp={async () => { await closeAddons(); settingsInitialGroup = "updates"; settingsOpen = true; }} />{/if}
{#if shapeGhost}
  {@const pen = shapePen()}
  {@const margin = previewMargin(shapeGhost, pen.widthPt)}
  <div class="shape-ghost" aria-hidden="true" bind:this={shapeGhostElement} use:placeGhost
    style:width={`${(shapeGhost.widthPt + 2 * margin) * zoom}px`} style:height={`${(shapeGhost.heightPt + 2 * margin) * zoom}px`}>
    <PackShapePreview item={shapeGhost} color={pen.color} width={pen.widthPt} />
  </div>
{/if}

<style>
  .path-review { position: absolute; z-index: 10; inset-inline-end: 1rem; bottom: 3rem; display: flex; gap: 0.5rem; align-items: center; background: var(--paper); color: var(--ink); border: 1px solid var(--blueprint); padding: 0.5rem; }
  :global(*) { box-sizing: border-box; }
  :global(button), :global(input), :global(textarea) { font: inherit; }

  /* Tokens live in src/theme.css; the rules for them in apps/desktop/DESIGN.md. */
  .workspace-app {
    position: relative;
    display: grid;
    grid-template-rows: 58px minmax(0, 1fr) 34px;
    /* Pin the single column to the window so no row can widen the app. */
    grid-template-columns: minmax(0, 1fr);
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: var(--surround);
    font-family: var(--font-ui);
  }

  .start-slot {
    grid-row: 1 / -1;
    min-height: 0;
    color: var(--text);
  }

  button { border: 0; }
  button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  button:disabled { cursor: not-allowed; opacity: var(--disabled); }

  .command-actions { display: flex; align-items: center; flex: none; gap: 4px; }

  /* Only shown when no notebook is open, so it never sits in the icon row and can stay worded. */
  .text-action {
    height: var(--control);
    padding: 0 14px;
    border: 0;
    border-radius: var(--radius);
    background: var(--wash);
    color: var(--text);
    font-size: var(--text-md);
    cursor: pointer;
  }

  .icon-button {
    display: grid;
    width: var(--control);
    height: var(--control);
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    place-items: center;
  }

  .ai-toggle { position: relative; }
  /* A live state, not decoration: something waits in the hidden AI panel. */
  .waiting-dot {
    position: absolute;
    top: 7px;
    right: 7px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--blueprint-light);
    box-shadow: 0 0 0 2px var(--panel);
  }

  .command-actions svg { width: var(--icon); height: var(--icon); }
  /* Round caps on zero-length strokes draw the paper dots; a heavier weight keeps them legible. */
  .command-actions .paper-dots { stroke-width: calc(var(--stroke) * 1.25); }
  /* Filled glyphs — the overflow dots, the pen nib — are shapes, not line drawings; everything
     else is a stroke at the one weight. */
  .command-actions svg:not(.solid-icon) {
    fill: none;
    stroke: currentColor;
    stroke-width: var(--stroke);
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .command-actions svg.solid-icon { fill: currentColor; }
  .text-action:hover { background: var(--wash-strong); }
  .icon-button:hover, .icon-button.active { background: var(--wash); color: var(--text); }
  .icon-button:disabled { opacity: var(--disabled); cursor: default; }

  /* The add-page popout hangs off its own button rather than the strip's right edge, so the
     button can move without the menu drifting away from it. */
  .add-page-anchor, .export-anchor { position: relative; display: flex; }

  /* The source view is a sibling of the canvas, not an overlay on it, so opening the panel
     genuinely narrows the canvas. Everything positioned inside the canvas — the palette above
     all — then follows the paper instead of colliding with the panel. */
  .workspace-split {
    margin-right: 0;
    display: flex;
    /* Grid items default to `min-width: auto`, which refuses to shrink below the content's
       intrinsic width. Without this the widening panel stretches the whole app grid past the
       window, dragging the footer and the canvas chrome off screen with it. */
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  @media (min-width: 900px) { .workspace-app.ai-open .workspace-split { margin-right: 400px; } }

  .side-editor-lock { display: contents; }

  .workspace-split.panel-right {
    flex-direction: row-reverse;
  }

  .shape-ghost {
    position: fixed;
    z-index: 60;
    top: 0;
    left: 0;
    opacity: 0.5;
    pointer-events: none;
  }

  .workspace-surround {
    position: relative;
    min-width: 0;
    min-height: 0;
    flex: 1;
    overflow: hidden;
    background: var(--surround);
  }

  .divided :global(.workspace-chrome) { top: var(--control); }
  .divided :global(.page-number) { right: 0; top: -36px; }
  .palette-top :global(.split-pdf .bar) { order: 1; }
  .pane-canvas { position: relative; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; }
  .page-scroll-content {
    width: 100%;
    height: 100%;
    overflow: auto;
    scrollbar-width: none;
    touch-action: none;
  }
  .page-scroll-content::-webkit-scrollbar { display: none; }
  .page-pan-field {
    --page-pan-gutter: min(40vw, 480px);
    display: flex;
    width: calc(100% + var(--page-pan-gutter) + var(--page-pan-gutter));
    min-height: 100%;
    padding: 46px var(--page-pan-gutter) 58px;
    /* Its content box is one viewport wide. Equal outer padding therefore creates real positive
       scroll range on both sides even when a zoomed-out page would otherwise fit completely. */
    align-items: safe center;
    flex-direction: column;
    gap: 46px;
  }
  /* Not inherited: each element that scales with zoom sets it itself. Inherited from the pan
     field, every zoom frame recalculated the style of every node on every page (about 12 ms on
     an ink-heavy page in a WebView2 trace). */
  @property --page-zoom { syntax: "<number>"; inherits: false; initial-value: 1; }
  .page-stack-item { position: relative; flex: none; }
  .calculation-stack-item {
    margin-top: calc(var(--calculation-top-space, 32px) * var(--page-zoom));
    margin-bottom: calc(var(--calculation-bottom-space, 30px) * var(--page-zoom));
  }
  /* Settles back when a pull is let go (no overshoot); follows the finger while it lasts. */
  .page-pan-field { transition: transform 220ms cubic-bezier(0.2, 0.9, 0.3, 1); }
  .page-pan-field.pulling { transition: none; }
  .touch-history-toast {
    position: absolute;
    top: 16px;
    left: 50%;
    z-index: 20;
    transform: translateX(-50%);
    padding: 8px 18px;
    border: 1px solid var(--edge);
    border-radius: var(--radius-pill);
    background: var(--panel);
    color: var(--text);
    box-shadow: var(--shadow-menu);
    font-size: var(--text-md);
    pointer-events: none;
    animation: touch-history-fade 1s ease-out;
  }
  .touch-history-toast.below-palette { top: 90px; }
  .touch-history-toast.reduced-motion { animation: none; }
  @media (prefers-reduced-motion: reduce) { .touch-history-toast { animation: none; } }
  @keyframes touch-history-fade { 0%, 75% { opacity: 1; } 100% { opacity: 0; } }
  .pull-badge {
    position: absolute;
    left: 50%;
    bottom: 28px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 14px 6px 6px;
    border: 1px solid var(--edge);
    border-radius: var(--radius-pill);
    background: var(--panel);
    box-shadow: var(--shadow-menu);
    color: var(--text);
    font-size: var(--text-md);
    pointer-events: none;
    transform: translateX(-50%);
  }
  .pull-badge.over-palette { bottom: 104px; }
  .pull-badge svg { width: 30px; height: 30px; fill: none; stroke-linecap: round; stroke-linejoin: round; }
  .pull-badge .track { stroke: var(--wash-strong); stroke-width: 3; }
  .pull-badge .fill { stroke: var(--blueprint); stroke-width: 3; }
  .pull-badge .mark { stroke: var(--text); stroke-width: 2; }
  .pull-badge.ready { border-color: var(--blueprint); }
  .pull-badge.ready .mark { stroke: var(--blueprint-light); }
  .page-stack-item.active-page .page-number { color: var(--blueprint-light); }
  .page-number {
    position: absolute;
    top: 0;
    right: calc(100% + 12px);
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--quiet);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .page-number button {
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius);
    background: var(--panel);
    color: var(--muted);
    cursor: pointer;
  }
  .page-number button:hover:not(:disabled) {
    background: var(--wash);
    color: var(--text);
  }
  .page-number button:focus-visible {
    color: var(--text);
    outline: 2px solid var(--blueprint-light);
    outline-offset: 2px;
  }
  .page-number button { cursor: pointer; }
  .page-number button:disabled { cursor: default; }
  /* The arrows look the same on every page. Dimming them on the pages you are not on was the
     same disappearance the mounting fix was meant to remove — a fade instead of a pop, but still
     something arriving and leaving as the canvas scrolls. Which page is live is already said by
     the number beside them turning blue, so the buttons need not say it a second time.
     The one real dimming left is a page that genuinely cannot move that way: the first page has
     nowhere to go up, and that is a fact about the page rather than about where you are. */
  .page-number:not(.idle) button:disabled { opacity: var(--disabled); }
  @media (pointer: coarse) {
    .page-number button { width: 40px; height: 40px; touch-action: manipulation; }
  }
  .page-frame { position: relative; flex: none; }
  .page {
    position: relative;
    overflow: hidden;
    background: var(--paper);
    box-shadow: var(--shadow-page);
    transform-origin: top left;
  }
  /* Keep promotion ready for pinches, but refresh its fixed-resolution bitmap after settle.
     Computational pages are left out because their content overflows the page box. */
  .page:not(.computational) { will-change: var(--page-layer-hint, transform); }
  .page.computational { overflow: visible; background: var(--charcoal); }
  .page-loading { display: grid; height: 100%; color: var(--quiet); font-size: var(--text-md); place-items: center; }

  /* The object and ink layer rules now live with the renderer, in PageSurface.svelte. */

  /* Where a popout from the bar hangs. `--anchor` is the tapped tile's centre within the bar;
     this knows only the four docks, and the thing it holds knows only its own contents. */
  .addon-segments {
    flex: none;
    margin-left: 3px;
  }

  .addon-tracks {
    display: flex;
    align-items: center;
    gap: 6px;
    width: max-content;
    padding-left: 7px;
    border-left: 1px solid var(--edge);
  }

  .addon-segments.measuring {
    position: absolute;
    inset: 0 auto auto 0;
    width: 0;
    overflow: clip;
    visibility: hidden;
  }

  .palette-panel-anchor {
    position: absolute;
    bottom: calc(100% + 10px);
    left: clamp(0px, calc(var(--anchor) - 108px), calc(100vw - 240px));
    z-index: 60;
  }

  /* The card is 296px rather than 216px, so it centres on its own half-width. `--arrow` is the
     tapped tile's centre expressed inside the card, so the pointer still lands on the tile after
     the clamp has slid the card back inside the window. */
  .palette-panel-anchor.card {
    --card-left: clamp(0px, calc(var(--anchor) - 148px), calc(100vw - 320px));
    --arrow: calc(var(--anchor) - var(--card-left));
    left: var(--card-left);
  }
  :global(.instrument-palette.dock-top) .palette-panel-anchor { top: calc(100% + 10px); bottom: auto; }
  /* Centred on the chip; the panel itself measures and nudges back inside the window, so no
     height is guessed here. */
  :global(.instrument-palette.dock-left) .palette-panel-anchor,
  :global(.instrument-palette.dock-right) .palette-panel-anchor {
    top: calc(var(--anchor) - 130px);
    bottom: auto;
    left: auto;
  }
  /* Side docks: the card cannot track the tile vertically. The rail is nearly as tall as the
     workspace, so a card anchored to a tile near its foot would hang off the bottom, and CSS
     cannot know how far down the page the rail actually starts. The rail is centred in the
     chrome, so centring the card on the rail centres it in the workspace — the one placement
     that always fits. The pointer sits at the card's middle, and the lit tile says which tool. */
  :global(.instrument-palette.dock-left) .palette-panel-anchor.card,
  :global(.instrument-palette.dock-right) .palette-panel-anchor.card {
    --arrow: 50%;
    top: 50%;
    bottom: auto;
    transform: translateY(-50%);
  }
  :global(.instrument-palette.dock-left) .palette-panel-anchor { left: calc(100% + 10px); }
  :global(.instrument-palette.dock-right) .palette-panel-anchor { right: calc(100% + 10px); }

  .closed-state { display: grid; align-content: center; justify-items: center; padding: 2rem; background: var(--surround); text-align: center; }
  .closed-mark { width: 34px; height: 42px; border: 1px solid var(--edge-strong); border-radius: 3px; background: var(--panel); }
  .closed-state h1 { margin: 16px 0 8px; font-family: var(--font-display); font-size: var(--text-xl); font-weight: 600; line-height: 1.25; }
  .closed-state p { margin: 0; color: var(--muted); font-size: var(--text-md); line-height: 1.5; }
  .closed-state button { min-height: var(--control); margin-top: 24px; padding: 0 16px; border: 0; border-radius: var(--radius); background: var(--blueprint); color: var(--on-accent); font-size: var(--text-md); font-weight: 600; cursor: pointer; }
  .closed-state button:hover { background: var(--blueprint-hover); }
  .closed-state button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }

  .workspace-app:has(:global(.typst-block.editing)) :global(.selection-actions) { visibility: hidden; pointer-events: none; }
  .panel-scrim { position: absolute; z-index: 70; inset: 58px 0 34px; display: grid; padding: 24px; background: rgb(8 10 12 / 60%); place-items: start end; }
  .diagnostics-panel {
    width: min(620px, 100%);
    max-height: 100%;
    overflow: auto;
    padding: 24px;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--panel);
    box-shadow: var(--shadow-modal);
  }

  .panel-heading { display: flex; align-items: flex-start; justify-content: space-between; }
  .panel-heading span { color: var(--muted); font-size: var(--text-sm); font-weight: 600; }
  .panel-heading h2 { margin: 4px 0 0; font-family: var(--font-display); font-size: var(--text-xl); font-weight: 600; line-height: 1.25; }
  .diagnostic-path { overflow-wrap: anywhere; color: var(--quiet); font: var(--text-sm) var(--font-code); }
  .diagnostics-panel dl { display: grid; grid-template-columns: minmax(210px, 1fr) 1fr; gap: 8px 16px; margin: 16px 0 0; padding-top: 16px; border-top: 1px solid var(--edge-soft); font-size: var(--text-md); }
  .diagnostics-panel dt { color: var(--muted); }
  .diagnostics-panel dd { margin: 0; color: var(--text); font-family: var(--font-code); font-variant-numeric: tabular-nums; }

  .screen-reader-status { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); clip-path: inset(50%); white-space: nowrap; }
  @media (max-width: 800px) {

  }
</style>
