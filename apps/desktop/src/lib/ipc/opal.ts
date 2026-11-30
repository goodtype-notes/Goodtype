import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppSettings } from "../settings";
export type OpalProposal = {
  id: string;
  link: { title: string; course: string; courseTitle: string; category: "lecture" | "exercise" | "solution" | "exam" | "other" | null; item: number | null };
  status: "waiting" | "ready" | "failed";
  folder: string;
  error: string | null;
};
export const opalAccept = (root: string, proposalId: string, remember: boolean) => invoke<string>("opal_accept", {root, proposalId, remember});
export const opalDismiss = (proposalId: string) => invoke<void>("opal_dismiss", {proposalId});
export const opalProposals = () => invoke<OpalProposal[]>("opal_proposals");
export const opalError = () => invoke<string | null>("opal_error");
export const opalRegistrationStatus = () => invoke<string | null>("opal_registration_status");
export const opalLinkedNotebook = (course: string) => invoke<string | null>("opal_linked_notebook", {course});
export const opalForget = (course: string) => invoke<void>("opal_forget", {course});
export const opalPickFolder = (uiLanguage: string) => invoke<string | null>("opal_pick_folder", {uiLanguage});
export const listenOpalProposal = (handler: (proposal: OpalProposal) => void) => listen<OpalProposal>("opal-proposal", event => handler(event.payload));
export const listenOpalError = (handler: (error: string) => void) => listen<string>("opal-error", event => handler(event.payload));
export type OpalCourses = AppSettings["opalCourses"];

export function opalDisplayTitle(title: string): string { return title.replace(/\.pdf$/i, ""); }

