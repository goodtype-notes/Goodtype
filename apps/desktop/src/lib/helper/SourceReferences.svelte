<script lang="ts">
 import {sourceReferences} from "./references";
 let {text,canOpen=()=>false,onOpen}: {text:string;canOpen?:(pageId:string,objectId?:string)=>boolean;onOpen?:(pageId:string,objectId?:string)=>void}=$props();
</script>
<span>{#each sourceReferences(text) as part}{#if part.pageId && canOpen(part.pageId,part.objectId)}<button type="button" onclick={()=>onOpen?.(part.pageId!,part.objectId)}>{part.text}</button>{:else}{part.text}{/if}{/each}</span>
<style>
 span {white-space:pre-wrap;overflow-wrap:anywhere;}
 button {font:inherit;color:var(--blueprint-light);background:transparent;border:0;text-decoration:underline;cursor:pointer;padding:2px;}
 button:focus-visible {outline:2px solid var(--blueprint-light);outline-offset:2px;}
</style>
