import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
export type HandoffSource = {
  addonId: string;
  declaration: { route:string; folder:string; label:string };
  strings: {en: Record<string,string>;de:Record<string,string>};
};
export type HandoffProposal = {
  id:string; source:HandoffSource;
  link:{title:string;group:string;groupTitle:string;details:[string,number|null][]};
  status:"waiting"|"ready"|"failed";folder:string;error:string|null;
};
export type HandoffState = {folder:string|null;targets:Record<string,{root:string;groupTitle:string;notebookTitle?:string}>};
export const handoffAccept = (root:string,proposalId:string,remember:boolean) => invoke<string>("handoff_accept",{root,proposalId,remember});
export const handoffDismiss = (proposalId:string) => invoke<void>("handoff_dismiss",{proposalId});
export const handoffProposals = () => invoke<HandoffProposal[]>("handoff_proposals");
export const handoffError = () => invoke<string|null>("handoff_error");
export const handoffRegistrationStatus = () => invoke<string|null>("handoff_registration_status");
export const handoffLinkedNotebook = (addonId:string,group:string) => invoke<string|null>("handoff_linked_notebook",{addonId,group});
export const handoffForget = (addonId:string,group:string) => invoke<void>("handoff_forget",{addonId,group});
export const handoffPickFolder = (uiLanguage:string) => invoke<string|null>("handoff_pick_folder",{uiLanguage});
export const handoffState = (addonId:string) => invoke<HandoffState>("handoff_state",{addonId});
export const handoffSetFolder = (addonId:string,folder:string|null) => invoke<void>("handoff_set_folder",{addonId,folder});
export const handoffSources = () => invoke<HandoffSource[]>("handoff_sources");
export const listenHandoffProposal = (handler:(p:HandoffProposal)=>void) => listen<HandoffProposal>("handoff-proposal",event=>handler(event.payload));
export const listenHandoffError = (handler:(error:string)=>void) => listen<string>("handoff-error",event=>handler(event.payload));
export function handoffDisplayTitle(title:string) { return title.replace(/\.pdf$/i,""); }
export function sourceText(source:HandoffSource,key:string,language:string):string { return (language === "de" ? source.strings.de[key] : source.strings.en[key]) ?? source.strings.en[key] ?? key; }

export const handoffRetry = (proposalId:string) => invoke<void>("handoff_retry",{proposalId});
