import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export type HandoffSource = {
  addonId: string;
  declaration: { route:string; folder:string; label:string;open?:{url:string;label:string};followers?:HandoffFollower[] };
  strings: {en: Record<string,string>;de:Record<string,string>};
};
export type HandoffProposal = {
  id:string; source:HandoffSource;
  link:{title:string;group:string;groupTitle:string;subgroup:string|null;subgroupLabel:string|null;details:[string,number|null][]};
  status:"waiting"|"ready"|"failed";folder:string;error:string|null;
};
export type HandoffFollower = {subgroup:string;follows:string;label:string;combinedLabel:string};
export type HandoffTarget = {folder:string|null;groupTitle:string;group?:string;subgroup?:string|null;subgroupLabel?:string|null};
export type HandoffState = {folder:string|null;followers?:Record<string,boolean>;targets:Record<string,HandoffTarget>};
/** `linkFolder` links the proposal's group to that folder, only after the pages are imported. */
export const handoffAccept = (root:string,proposalId:string,linkFolder:string|null) => invoke<string>("handoff_accept",{root,proposalId,linkFolder});
export const handoffUnlock = (proposalId:string,password:string|null) => invoke<boolean>("handoff_unlock",{proposalId,password});
export const handoffDismiss = (proposalId:string) => invoke<void>("handoff_dismiss",{proposalId});
export const handoffProposals = () => invoke<HandoffProposal[]>("handoff_proposals");
export const handoffError = () => invoke<string|null>("handoff_error");
export const handoffRegistrationStatus = () => invoke<string|null>("handoff_registration_status");
/** Suggested folder (exact link, start folder, same group's link, root), all Library-relative. */
export type HandoffLookup = {folder:string;startFolder:string|null;linked:string|null;key:string;linkLabel:string|null};
export const handoffDestination = (proposalId:string) => invoke<HandoffLookup>("handoff_destination",{proposalId});
export const handoffChangeLink = (addonId:string,key:string,folder:string) => invoke<void>("handoff_change_link",{addonId,key,folder});
export const handoffSetFollower = (addonId:string,subgroup:string,enabled:boolean) => invoke<void>("handoff_set_follower",{addonId,subgroup,enabled});
export type HandoffDestination = {kind:"new";parent:string;name:string}|{kind:"existing";path:string};
export const handoffForget = (addonId:string,key:string) => invoke<void>("handoff_forget",{addonId,key});
/** Rust stores the folder the user picked; null when the dialog was dismissed. */
export const handoffPickFolder = (addonId:string,uiLanguage:string) => invoke<string|null>("handoff_pick_folder",{addonId,uiLanguage});
export const handoffState = (addonId:string) => invoke<HandoffState>("handoff_state",{addonId});
/** Clears the folder override; only the native picker can set one. */
export const handoffResetFolder = (addonId:string) => invoke<void>("handoff_set_folder",{addonId});
export const handoffSources = () => invoke<HandoffSource[]>("handoff_sources");
export const listenHandoffProposal = (handler:(p:HandoffProposal)=>void) => listen<HandoffProposal>("handoff-proposal",event=>handler(event.payload));
export const listenHandoffError = (handler:(error:string)=>void) => listen<string>("handoff-error",event=>handler(event.payload));
export function handoffDisplayTitle(title:string) { return title.replace(/\.pdf$/i,""); }
/** "Übung 7" from the subgroup label and the first numbered detail, else the PDF title. */
export function suggestedNotebookName(subgroup:string,details:[string,number|null][],title:string):string {
  const number = details.find(([,n]) => n !== null)?.[1];
  return subgroup && number != null ? `${subgroup} ${number}` : title || subgroup;
}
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
