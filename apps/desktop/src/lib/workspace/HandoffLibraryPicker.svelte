<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { t } from "../i18n";
  import { listLibrary } from "../ipc/library";
  import { breadcrumb, type LibraryEntry } from "../library/library";
  let {mode,initialPath="",selected="",disabled=false,onPick}:{mode:"folder"|"notebook";initialPath?:string;selected?:string;disabled?:boolean;onPick:(path:string,name:string)=>void} = $props();
  let path = $state(untrack(()=>initialPath)), entries = $state<LibraryEntry[]>([]), query = $state("");
  let loading = $state(false), failed = $state(false);
  async function open(next:string) {
    loading=true;failed=false;
    try {const listing=await listLibrary(next);path=listing.path;entries=listing.entries;query="";}
    catch {failed=true;entries=[];} finally {loading=false;}
  }
  onMount(()=>{void open(initialPath);});
</script>
<div class="picker" aria-busy={loading}>
  <nav aria-label={$t("handoff.libraryFolder")}>
    {#each breadcrumb(path,$t("library.library")) as crumb}<button type="button" disabled={loading||disabled} onclick={()=>void open(crumb.path)}>{crumb.name}</button>{/each}
  </nav>
  {#if mode==="notebook"}<input {disabled} aria-label={$t("handoff.searchNotebooks")} placeholder={$t("handoff.searchNotebooks")} bind:value={query} />{/if}
  {#if mode==="folder"}<button class="choose" type="button" disabled={loading||failed||disabled} onclick={()=>onPick(path,breadcrumb(path).at(-1)?.name ?? "")}>{$t("handoff.useFolder")}</button>{/if}
  {#if failed}<p role="alert">{$t("handoff.libraryFailed")}</p>{/if}
  <div class="entries">
    {#each entries.filter(e=>e.kind==="folder" || (mode==="notebook" && e.name.toLocaleLowerCase().includes(query.toLocaleLowerCase()))) as entry (entry.path)}
      <button type="button" {disabled} class:selected={selected===entry.path} onclick={()=>entry.kind==="folder" ? void open(entry.path) : onPick(entry.path,entry.name)}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d={entry.kind==="folder" ? "M3 6h7l2 2h9v12H3Z" : "M5 3h14v18H5Zm4 4h6M9 11h6"} /></svg><span>{entry.name}</span>
      </button>
    {/each}
  </div>
</div>
<style>
  .picker {display:grid;gap:8px;margin-top:12px;padding:12px;border:1px solid var(--edge-soft);border-radius:var(--radius);background:var(--inset);}
  nav {display:flex;flex-wrap:wrap;gap:4px;}
  button,input {min-height:var(--control);padding:4px 12px;border:0;border-radius:var(--radius);font:inherit;background:var(--wash);color:var(--text);}
  button {cursor:pointer;text-align:start;}button:hover:enabled {background:var(--wash-strong);}
  button:disabled {opacity:var(--disabled);cursor:default;}
  input {border:1px solid var(--edge);background:var(--panel);min-width:0;}
  .entries {display:grid;gap:4px;max-height:200px;overflow:auto;}
  .entries button {display:flex;align-items:center;gap:8px;}.selected {box-shadow:inset 0 0 0 1px var(--accent-edge);background:var(--accent-fill);}
  svg {width:var(--icon);height:var(--icon);fill:none;stroke:currentColor;stroke-width:1.5;flex:none;}
  button:focus-visible,input:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
</style>
