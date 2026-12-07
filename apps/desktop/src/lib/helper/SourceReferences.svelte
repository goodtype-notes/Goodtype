<script lang="ts">
 import {answerParts} from "./references";
 let {text,canOpen=()=>false,onOpen}: {text:string;canOpen?:(pageId:string,objectId?:string)=>boolean;onOpen?:(pageId:string,objectId?:string)=>void}=$props();
</script>
<span>{#each answerParts(text) as part}{#if part.pageId && canOpen(part.pageId,part.objectId)}<button type="button" onclick={()=>onOpen?.(part.pageId!,part.objectId)}>{part.text}</button>{:else if part.strong}<strong>{part.text}</strong>{:else if part.code}<code>{part.text}</code>{:else}{part.text}{/if}{/each}</span>
<style>
 span {white-space:pre-wrap;overflow-wrap:anywhere;}
 strong {font-weight:600;}
 code {font-family:var(--font-code);font-size:.92em;padding:1px 4px;border-radius:4px;background:var(--inset);}
 button {font:inherit;color:var(--blueprint-light);background:transparent;border:0;text-decoration:underline;cursor:pointer;padding:2px;}
 button:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
</style>
