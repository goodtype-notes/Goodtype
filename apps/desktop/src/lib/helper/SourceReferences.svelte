<script lang="ts">
 import {answerBlocks,answerParts} from "./references";
 let {text,canOpen=()=>false,onOpen}: {text:string;canOpen?:(pageId:string,objectId?:string)=>boolean;onOpen?:(pageId:string,objectId?:string)=>void}=$props();
</script>
{#snippet inline(value:string)}{#each answerParts(value) as part}{#if part.pageId && canOpen(part.pageId,part.objectId)}<button type="button" onclick={()=>onOpen?.(part.pageId!,part.objectId)}>{part.text}</button>{:else if part.strong}<strong>{part.text}</strong>{:else if part.code}<code>{part.text}</code>{:else}{part.text}{/if}{/each}{/snippet}
<div class="answer-text">{#each answerBlocks(text) as block}{#if block.kind==="table"}<div class="table"><table><thead><tr>{#each block.head as cell}<th>{@render inline(cell)}</th>{/each}</tr></thead><tbody>{#each block.rows as row}<tr>{#each row as cell}<td>{@render inline(cell)}</td>{/each}</tr>{/each}</tbody></table></div>{:else}<span>{@render inline(block.text)}</span>{/if}{/each}</div>
<style>
 span {white-space:pre-wrap;overflow-wrap:anywhere;}
 strong {font-weight:600;}
 code {font-family:var(--font-code);font-size:.92em;padding:1px 4px;border-radius:4px;background:var(--inset);}
 .table {overflow-x:auto;margin:8px 0;}
 table {border-collapse:collapse;font-size:var(--text-md);line-height:1.4;}
 th,td {padding:6px 10px;border:1px solid var(--edge);text-align:left;vertical-align:top;}
 th {font-weight:600;background:var(--inset);}
 button {font:inherit;color:var(--blueprint-light);background:transparent;border:0;text-decoration:underline;cursor:pointer;padding:2px;}
 button:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
</style>
