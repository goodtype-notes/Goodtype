<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import { errorReason } from "../ipc/errors";
  import { isSheetCommitKey } from "./focus";
  import HandoffLibraryPicker from "./HandoffLibraryPicker.svelte";
  import { libraryRoot, listLibrary } from "../ipc/library";
  import { breadcrumb, type LibraryNotebook } from "../library/library";
  import { onMount } from "svelte";
  import { pdfPrompt, withPdfPassword } from "../pdf/password.svelte";
  import { t, locale, formatNumber, notice, renderMessage, type UiText } from "../i18n";
  import { handoffRetry, handoffDisplayTitle, sourceText, handoffDismiss, handoffUnlock, handoffProposals, handoffError, handoffDestination, listenHandoffProposal, listenHandoffError, relativeHandoffPath, suggestedNotebookName, type HandoffDestination, type HandoffLookup, type HandoffProposal } from "../ipc/handoff";
  let { current, currentTitle, onInsert }: {current:string;currentTitle:string;onInsert:(id:string,target:HandoffDestination,linkFolder:string|null)=>Promise<void>} = $props();
  let proposal = $state<HandoffProposal>();
  let error = $state<UiText>();
  let library = $state<string|null>(null);
  let lookup = $state<HandoffLookup>();
  /** link: first import from a start folder; destination: the form; browse: choosing a folder. */
  let step = $state<"link"|"destination"|"browse">("destination");
  let folder = $state(""), mode = $state<"new"|"existing">("new");
  let name = $state(""), nameEdited = $state(false), existing = $state("");
  let link = $state(false);
  let notebooks = $state<LibraryNotebook[]>([]), listing = $state(false);
  let busy = $state(false);

  const title = $derived(handoffDisplayTitle(proposal?.link.title ?? "") || $t("handoff.file"));
  const course = $derived(proposal?.link.groupTitle || proposal?.link.group || "");
  const subgroup = $derived(proposal?.link.subgroupLabel ? sourceText(proposal.source,proposal.link.subgroupLabel,$locale) : "");
  /** What a link covers: "Aerodynamik · Exercises and solutions" while solutions follow. */
  const linkLabel = $derived(proposal ? [course, lookup?.linkLabel ? sourceText(proposal.source,lookup.linkLabel,$locale) : subgroup].filter(Boolean).join(" · ") : "");
  const meta = $derived(proposal ? [course, ...proposal.link.details.map(([label,n]) => sourceText(proposal!.source,label,$locale) + (n === null ? "" : ` ${formatNumber(n)}`))].filter(Boolean).join(" · ") : "");
  const currentPath = $derived(library && current ? relativeHandoffPath(library,current) : null);
  const currentHere = $derived(currentPath !== null && parent(currentPath) === folder);
  const choices = $derived([
    ...(currentPath !== null && !currentHere ? [{path:currentPath,name:currentTitle || currentPath.split("/").pop()!,open:true}] : []),
    ...notebooks.map(n => ({path:n.path,name:n.name,open:n.path === currentPath})),
  ]);
  const linked = $derived(lookup?.linked ?? null);
  const ready = $derived(proposal?.status === "ready" && !busy && (mode === "new" ? name.trim() !== "" : existing !== ""));
  $effect(() => { if (!nameEdited && proposal) name = suggestedNotebookName(subgroup, proposal.link.details, handoffDisplayTitle(proposal.link.title)); });

  function parent(path:string) { const i = path.lastIndexOf("/"); return i < 0 ? "" : path.slice(0,i); }
  function trail(path:string) { return breadcrumb(path,$t("library.library")).map(c => c.name).join(" › "); }

  async function list(path:string) {
    listing = true;
    try {
      const entries = (await listLibrary(path)).entries;
      if (path !== folder) return;
      notebooks = entries.filter((e):e is LibraryNotebook => e.kind === "notebook").sort((a,b) => (b.modifiedMs ?? 0) - (a.modifiedMs ?? 0));
    } catch { notebooks = []; } finally { listing = false; }
    if (existing && !choices.some(c => c.path === existing)) existing = "";
  }
  function useFolder(path:string, keepLink:boolean) {
    folder = path; step = "destination";
    // Only the folder named in the link step keeps that choice; any other folder starts unlinked.
    if (!keepLink) link = false;
    existing = ""; void list(path);
  }

  function failed(raw:unknown) {
    const [key,where] = errorReason(raw).split("|");
    if (key === "pdf.unlockFailed") { error = notice("handoff.unlockFailed"); return; }
    const known = ["outsideLibrary","pdfUnreadable","openFailed","importFailed","unlockFailed","rememberFailed","noLibrary","invalid","version","noOwner","missing","timeout","pdf","large","expired","foreign","busy"] as const;
    const found = known.find(name => key === `handoff.${name}`);
    error = found ? notice(`handoff.${found}`,{folder:where ?? proposal?.folder ?? ""}) : notice("handoff.error",{error:errorReason(raw)});
  }
  async function receive(next:HandoffProposal) {
    if (proposal?.id === next.id) { proposal = next; if (next.error) failed(next.error); return; }
    if (proposal && proposal.status !== "failed") return;
    proposal = next; error = undefined; lookup = undefined;
    nameEdited = false; existing = ""; mode = "new"; link = false; notebooks = []; step = "destination";
    try {
      library = await libraryRoot();
      if (!library) throw new Error("handoff.noLibrary");
      const found = await handoffDestination(next.id);
      if (proposal?.id !== next.id) return;
      lookup = found;
      useFolder(found.folder, false);
      // A new course + category opened from a Library folder: ask once whether to link it.
      if (found.linked === null && found.startFolder !== null) step = "link";
    } catch (raw) { failed(raw); }
    if (next.error) failed(next.error);
  }
  function answerLink(keep:boolean) {
    link = keep;
    useFolder(lookup?.startFolder ?? folder, keep);
  }
  async function nextProposal() {
    const all = await handoffProposals();
    const next = all.find(p => p.status !== "failed") ?? all[0];
    if (next) await receive(next);
  }
  async function dismiss() {
    if (busy) return;
    const id = proposal?.id; proposal = undefined; error = undefined;
    if (id) await handoffDismiss(id);
    await nextProposal();
  }
  async function retry() {
    if (!proposal || busy) return;
    const id = proposal.id; proposal = undefined; error = undefined; busy = true;
    try { await handoffRetry(id); } catch (raw) { failed(raw); } finally { busy = false; }
  }
  async function insert() {
    if (!proposal || !ready || step !== "destination") return;
    busy = true; error = undefined;
    try {
      const destination:HandoffDestination = mode === "new" ? {kind:"new",parent:folder,name:name.trim()} : {kind:"existing",path:existing};
      const id = proposal.id;
      // Asked first, so cancelling the password leaves no empty notebook behind.
      if (!await withPdfPassword(() => handoffUnlock(id,null), password => handoffUnlock(id,password))) return;
      await onInsert(id,destination,link && folder !== linked ? folder : null);
      await handoffDismiss(proposal.id); proposal = undefined; await nextProposal();
    } catch (raw) { failed(raw); } finally { busy = false; }
  }
  function keydown(event:KeyboardEvent) {
    if ((!proposal && !error) || pdfPrompt.current) return;
    if (event.key === "Escape") { event.preventDefault(); if (step === "browse") step = "destination"; else void dismiss(); }
    else if (step === "destination" && isSheetCommitKey(event)) { event.preventDefault(); void insert(); }
  }
  onMount(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const events = [listenHandoffProposal(p => {void receive(p);}),listenHandoffError(failed)];
    void Promise.all(events).then(async () => {await nextProposal(); const raw = await handoffError(); if (raw) failed(raw);}).catch(failed);
    return () => { for (const event of events) void event.then(stop => stop()); };
  });
</script>
<svelte:window onkeydown={keydown} />
<!-- Hidden under the password prompt: this sheet uses a modal dialog and window keys. -->
{#if (proposal || error) && !pdfPrompt.current}
<!-- Backdrop and Escape are handled here, not by the dialog: a stray click must never discard the PDF. -->
<Dialog title={proposal ? title : $t("handoff.label")} lead={meta || undefined} size="lg" dismissible={false} closeButton closeTitle={$t("handoff.cancel")} onClose={()=>void dismiss()}>
  {#if proposal}
    {#if proposal.status === "waiting"}
      <div class="waiting" role="status"><span>{$t("handoff.waiting")}</span><div class="progress indeterminate"><span></span></div></div>
    {/if}

    {#if step === "link" && lookup?.startFolder != null}
      <section class="link" aria-labelledby="handoff-link-question">
        <p class="hint">{$t("handoff.linkFrom",{source:sourceText(proposal.source,proposal.source.declaration.label,$locale)})}</p>
        <p class="path"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6.5h6.5l2 2H21V19H3Z" /></svg><span>{trail(lookup.startFolder)}</span></p>
        <p id="handoff-link-question" class="question">{$t("handoff.linkQuestion",{label:linkLabel})}</p>
        <div class="actions">
          <button type="button" class="control" onclick={()=>answerLink(false)}>{$t("handoff.justOnce")}</button>
          <button type="button" class="primary" onclick={()=>answerLink(true)}>{$t("handoff.linkFolder")}</button>
        </div>
      </section>
    {:else if step === "browse"}
      <HandoffLibraryPicker initialPath={folder} disabled={busy} onPick={path=>useFolder(path, link && path === folder)} onCancel={()=>step="destination"} />
    {:else}
      <div class="field">
        <span class="label" id="handoff-save-in">{$t("handoff.saveIn")}</span>
        <div class="where">
          <p class="path"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6.5h6.5l2 2H21V19H3Z" /></svg><span>{trail(folder)}</span></p>
          <button type="button" class="text" disabled={busy || !library} aria-describedby="handoff-save-in" onclick={()=>step="browse"}>{$t("handoff.change")}</button>
        </div>
        {#if linked !== null && folder === linked}
          <p class="hint">{$t("handoff.linkedTo",{label:linkLabel})}</p>
        {:else}
          <label class="check"><input type="checkbox" bind:checked={link} disabled={busy} /><span>{$t(linked === null ? "handoff.alwaysUse" : "handoff.moveLink",{label:linkLabel})}</span></label>
        {/if}
      </div>

      <div class="segmented" role="radiogroup" aria-label={$t("handoff.saveAs")}>
        <button type="button" role="radio" aria-checked={mode === "new"} class:on={mode === "new"} disabled={busy} onclick={()=>mode="new"}>{$t("handoff.newNotebook")}</button>
        <button type="button" role="radio" aria-checked={mode === "existing"} class:on={mode === "existing"} disabled={busy} onclick={()=>mode="existing"}>{$t("handoff.existingNotebook")}</button>
      </div>

      {#if mode === "new"}
        <label class="field"><span class="label">{$t("handoff.notebookName")}</span>
          <input value={name} disabled={busy} oninput={event=>{nameEdited=true;name=event.currentTarget.value;}} /></label>
      {:else}
        <div class="notebooks" role="radiogroup" aria-label={$t("handoff.existingNotebook")} aria-busy={listing}>
          {#each choices as choice (choice.path)}
            <button type="button" role="radio" aria-checked={existing === choice.path} class:on={existing === choice.path} disabled={busy} onclick={()=>existing=choice.path}>
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3h12v18H6Zm4 4h5M10 11h5" /></svg>
              <span>{choice.name}</span>{#if choice.open}<em>{$t("handoff.openNow")}</em>{/if}
            </button>
          {:else}
            {#if !listing}<p class="hint">{$t("handoff.noNotebooks")}</p>{/if}
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
  {#if error}<p role="alert" class="problem">{renderMessage(error,$t)}</p>{/if}

  {#snippet actions()}
    {#if step !== "link" && step !== "browse"}
      <span class="keys">{$t("handoff.keyHints")}</span><span class="spacer"></span>
      <button type="button" class="control" disabled={busy} onclick={()=>void dismiss()}>{$t("handoff.cancel")}</button>
      {#if proposal?.status === "failed"}
        <button type="button" class="primary" disabled={busy} onclick={()=>void retry()}>{$t("handoff.retry")}</button>
      {:else}
        <button type="button" class="primary" disabled={!ready} onclick={()=>void insert()}>{$t("handoff.import")}</button>
      {/if}
    {/if}
  {/snippet}
</Dialog>
{/if}
<style>
  .waiting { display: grid; gap: 8px; color: var(--muted); font-size: var(--text-sm); }
  .link { display: grid; gap: 8px; }
  .question { margin-top: 8px !important; font-weight: 600; }
  .link .actions { margin-top: 8px; }
  .field { display: grid; gap: 8px; }
  .label { color: var(--muted); font-size: var(--text-sm); font-weight: 600; }
  .where { display: flex; align-items: center; gap: 8px; min-height: var(--control); padding: 0 4px 0 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--inset); }
  .where .path { flex: 1; }
  .path { display: flex; align-items: center; gap: 8px; min-width: 0; overflow-wrap: anywhere; }
  .link .path { padding: 8px 12px; border-radius: var(--radius); background: var(--inset); }
  .text { min-height: var(--control-dense); padding: 0 10px; border: 0; border-radius: var(--radius); background: transparent; color: var(--blueprint-light); font: inherit; font-size: var(--text-md); cursor: pointer; }
  .text:hover:enabled { background: var(--wash); }
  .check { display: flex; align-items: flex-start; gap: 8px; color: var(--text); font-size: var(--text-sm); line-height: 1.45; cursor: pointer; }
  .check input { width: 16px; height: 16px; margin: 1px 0 0; accent-color: var(--blueprint); }
  .segmented { display: flex; height: var(--control); padding: 3px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--inset); gap: 3px; }
  .segmented button { flex: 1; border: 0; border-radius: var(--radius); background: transparent; color: var(--muted); font: inherit; font-size: var(--text-md); cursor: pointer; }
  .segmented button:hover:enabled:not(.on) { background: var(--wash); color: var(--text); }
  .segmented .on { background: var(--accent-fill); box-shadow: inset 0 0 0 1px var(--accent-edge); color: var(--text); font-weight: 600; }
  input:not([type]) { min-height: var(--control); padding: 0 12px; border: 1px solid var(--edge); border-radius: var(--radius); background: var(--inset); color: var(--text); font: inherit; min-width: 0; }
  input:not([type]):hover:enabled { border-color: var(--edge-strong); }
  .notebooks { display: grid; gap: 2px; max-height: min(260px, 40vh); overflow: auto; padding: 4px; border: 1px solid var(--edge-soft); border-radius: var(--radius); background: var(--inset); }
  .notebooks button { display: flex; min-height: var(--control); align-items: center; gap: 10px; padding: 0 10px; border: 0; border-radius: var(--radius); background: transparent; color: var(--text); font: inherit; font-size: var(--text-md); text-align: start; cursor: pointer; }
  .notebooks button span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .notebooks button:hover:enabled:not(.on) { background: var(--wash); }
  .notebooks .on { background: var(--accent-fill); box-shadow: inset 0 0 0 1px var(--accent-edge); font-weight: 600; }
  .notebooks em { color: var(--quiet); font-size: var(--text-sm); font-style: normal; font-weight: 400; }
  .notebooks .hint { padding: 8px 10px; }
  .keys { color: var(--quiet); font-size: var(--text-sm); }
  svg { width: 16px; height: 16px; flex: none; fill: none; stroke: currentColor; stroke-width: var(--stroke-dense); stroke-linecap: round; stroke-linejoin: round; color: var(--muted); }
  button:disabled, input:disabled { opacity: var(--disabled); cursor: default; }
  :is(button, input):focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: 2px; }
  .notebooks button:focus-visible, .segmented button:focus-visible { outline-offset: -2px; }
  @media (pointer: coarse) { .notebooks button { min-height: var(--control-touch); } .segmented { height: var(--control-touch); } }
  @media (max-width: 520px) { .keys { display: none; } }
</style>
