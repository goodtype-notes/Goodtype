<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { t } from "../i18n";
  import { listLibrary } from "../ipc/library";
  import { breadcrumb, type LibraryFolder } from "../library/library";
  /**
   * Folder browser for the handoff sheet and its settings. The folder on screen IS the choice: the
   * one primary names it, so browsing somewhere and confirming can never pick a different folder.
   */
  let {initialPath="",disabled=false,onPick,onCancel}:{initialPath?:string;disabled?:boolean;onPick:(path:string)=>void;onCancel:()=>void} = $props();
  let path = $state(untrack(()=>initialPath)), folders = $state<LibraryFolder[]>([]);
  let loading = $state(false), failed = $state(false);
  const crumbs = $derived(breadcrumb(path,$t("library.library")));
  const here = $derived(crumbs.at(-1)!.name);
  async function open(next:string) {
    loading=true;failed=false;
    try {const listing=await listLibrary(next);path=listing.path;folders=listing.entries.filter((e):e is LibraryFolder=>e.kind==="folder");}
    catch {failed=true;folders=[];} finally {loading=false;}
  }
  onMount(()=>{void open(initialPath).then(()=>{if(failed && initialPath) void open("");});});
</script>
<div class="browser" aria-busy={loading}>
  <nav aria-label={$t("handoff.browseTitle")}>
    {#each crumbs as crumb, index}
      {#if index}<span class="sep" aria-hidden="true">›</span>{/if}
      <button type="button" class="crumb" disabled={loading||disabled||index===crumbs.length-1} aria-current={index===crumbs.length-1 ? "location" : undefined} onclick={()=>void open(crumb.path)}>{crumb.name}</button>
    {/each}
  </nav>
  <div class="list">
    {#if failed}<p role="alert" class="problem">{$t("handoff.libraryFailed")}</p>
    {:else if !loading && !folders.length}<p class="hint">{$t("handoff.noSubfolders")}</p>{/if}
    {#each folders as folder (folder.path)}
      <button type="button" class="row" disabled={loading||disabled} onclick={()=>void open(folder.path)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6.5h6.5l2 2H21V19H3Z" /></svg>
        <span>{folder.name}</span>
        <svg class="chevron" viewBox="0 0 24 24" aria-hidden="true"><path d="m10 7 5 5-5 5" /></svg>
      </button>
    {/each}
  </div>
  <div class="actions">
    <button type="button" class="control" disabled={disabled} onclick={onCancel}>{$t("handoff.back")}</button>
    <button type="button" class="primary" disabled={loading||failed||disabled} onclick={()=>onPick(path)}>{$t("handoff.useFolder",{name:here})}</button>
  </div>
</div>
<style>
  .browser { display: grid; gap: 12px; min-width: 0; }
  nav { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; min-width: 0; }
  .sep { color: var(--quiet); padding: 0 2px; }
  .crumb { min-height: var(--control-dense); padding: 0 8px; border: 0; border-radius: var(--radius); background: transparent; color: var(--blueprint-light); font: inherit; font-size: var(--text-md); cursor: pointer; overflow-wrap: anywhere; text-align: start; }
  .crumb:hover:enabled { background: var(--wash); }
  .crumb[aria-current] { color: var(--text); font-weight: 600; opacity: 1; cursor: default; }
  .list { display: grid; gap: 2px; max-height: min(320px, 45vh); overflow: auto; padding: 4px; border: 1px solid var(--edge-soft); border-radius: var(--radius); background: var(--inset); }
  .row { display: flex; min-height: var(--control); align-items: center; gap: 10px; padding: 0 10px; border: 0; border-radius: var(--radius); background: transparent; color: var(--text); font: inherit; font-size: var(--text-md); text-align: start; cursor: pointer; }
  .row span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .row:hover:enabled { background: var(--wash); }
  .row:disabled { opacity: var(--disabled); cursor: default; }
  .list .hint, .list .problem { padding: 8px 10px; }
  svg { width: 16px; height: 16px; flex: none; fill: none; stroke: currentColor; stroke-width: var(--stroke-dense); stroke-linecap: round; stroke-linejoin: round; color: var(--muted); }
  button:focus-visible { outline: 2px solid var(--blueprint-light); outline-offset: -2px; }
  @media (pointer: coarse) { .row { min-height: var(--control-touch); } }
</style>
