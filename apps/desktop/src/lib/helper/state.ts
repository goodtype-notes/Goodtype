import { writable } from "svelte/store";
import type { HelperStatus } from "../ipc/helper";
export const helper = writable<HelperStatus | null>(null);

export const proposalPreview = writable<import("../ipc/helper").Proposal | null>(null);

export const codexStatus = writable<import("../ipc/helper").CodexStatus | null>(null);

/** Actions for the proposal previewed on the page; `apply` is missing when it needs the full review. */
export const proposalPreviewActions = writable<{ apply?: () => void; dismiss: () => void; review: () => void; busy: boolean } | null>(null);
