import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export type HandoffSource = {
  addonId: string;
  declaration: { route:string; folder:string; label:string;open?:{url:string;label:string} };
  strings: {en: Record<string,string>;de:Record<string,string>};
};
export type HandoffProposal = {
  id:string; source:HandoffSource;
  link:{title:string;group:string;groupTitle:string;subgroup:string|null;subgroupLabel:string|null;details:[string,number|null][]};
  status:"waiting"|"ready"|"failed";folder:string;error:string|null;
};
export type HandoffState = {folder:string|null;targets:Record<string,{root:string;groupTitle:string;group?:string;subgroup?:string|null;subgroupLabel?:string|null;notebookTitle?:string}>};
export const handoffAccept = (root:string,proposalId:string,newNotebook=false) => invoke<string>("handoff_accept",{root,proposalId,newNotebook});
export const handoffDismiss = (proposalId:string) => invoke<void>("handoff_dismiss",{proposalId});
export const handoffProposals = () => invoke<HandoffProposal[]>("handoff_proposals");
export const handoffError = () => invoke<string|null>("handoff_error");
export const handoffRegistrationStatus = () => invoke<string|null>("handoff_registration_status");
export type HandoffLookup = {path:string|null;folder:string|null;notebookTitle:string|null;hasGroup:boolean};
export const handoffLinkedNotebook = (addonId:string,group:string,subgroup:string|null) => invoke<HandoffLookup>("handoff_linked_notebook",{addonId,group,subgroup});
export type HandoffDestination = {kind:"new";parent:string;name:string}|{kind:"existing";path:string};
export const handoffForget = (addonId:string,group:string) => invoke<void>("handoff_forget",{addonId,group});
/** Rust stores the folder the user picked; null when the dialog was dismissed. */
export const handoffPickFolder = (addonId:string,uiLanguage:string) => invoke<string|null>("handoff_pick_folder",{addonId,uiLanguage});
export const handoffState = (addonId:string) => invoke<HandoffState>("handoff_state",{addonId});
/** Clears the folder override; only the native picker can set one. */
export const handoffResetFolder = (addonId:string) => invoke<void>("handoff_set_folder",{addonId});
export const handoffSources = () => invoke<HandoffSource[]>("handoff_sources");
export const listenHandoffProposal = (handler:(p:HandoffProposal)=>void) => listen<HandoffProposal>("handoff-proposal",event=>handler(event.payload));
export const listenHandoffError = (handler:(error:string)=>void) => listen<string>("handoff-error",event=>handler(event.payload));
export function handoffDisplayTitle(title:string) { return title.replace(/\.pdf$/i,""); }
export function sourceText(source:HandoffSource,key:string,language:string):string { return (language === "de" ? source.strings.de[key] : source.strings.en[key]) ?? source.strings.en[key] ?? key; }

export const handoffRetry = (proposalId:string) => invoke<void>("handoff_retry",{proposalId});

/** Projection for display only. Rust resolves and admits the selected relative path. */
export function relativeHandoffPath(library:string,root:string):string|null {
  const clean=(value:string)=>value.replaceAll("\\","/").replace(/^\/\/\?\/UNC\//i,"//").replace(/^\/\/\?\//,"").replace(/\/+$/,"");
  const parent=clean(library),path=clean(root);
  if(path.toLowerCase()===parent.toLowerCase()) return "";
  return path.toLowerCase().startsWith(parent.toLowerCase()+"/") ? path.slice(parent.length+1) : null;
}

export const handoffOpenEntries = () => invoke<HandoffSource[]>("handoff_open_entries");
export const handoffOpenSource = (addonId:string,folder:string) => invoke<void>("handoff_open_source",{addonId,folder});
