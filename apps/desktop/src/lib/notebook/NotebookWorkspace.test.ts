import { expect, it, vi } from "vitest";
import workspace from "./NotebookWorkspace.svelte?raw";

it("keeps the latest successful addon lists through stale replies and failed refreshes", async () => {
  const selectionCommands = vi.fn();
  const contributions = vi.fn();
  let finishOldRequest!: () => void;
  const oldRequest = new Promise<void>(resolve => { finishOldRequest = resolve; });
  selectionCommands.mockReturnValueOnce(oldRequest.then(() => ["old command"])).mockResolvedValueOnce(["new command"]);
  contributions.mockReturnValueOnce(oldRequest.then(() => ["old contribution"])).mockResolvedValueOnce(["new contribution"]);

  // The node test environment cannot mount a reactive workspace. Run its actual refresh
  // callback with local state and controlled IPC replies.
  const loader = workspace.match(/(?:  let addonCommandRequest[^\n]*\n)?  const loadAddonCommands[\s\S]*?(?=  let zoom =)/)![0];
  const { loadAddonCommands, lists } = new Function("addonSelectionCommands", "addonContributions", `
    let addonCommands = [], contributions = [];
    ${loader}
    return { loadAddonCommands, lists: () => [addonCommands, contributions] };
  `)(selectionCommands, contributions);
  const flush = () => new Promise(resolve => setTimeout(resolve, 0));

  loadAddonCommands();
  loadAddonCommands();
  await flush();
  expect(lists()).toEqual([["new command"], ["new contribution"]]);
  finishOldRequest();
  await flush();
  const afterStaleReplies = lists();

  selectionCommands.mockRejectedValueOnce(new Error("IPC unavailable"));
  contributions.mockRejectedValueOnce(new Error("IPC unavailable"));
  loadAddonCommands();
  await flush();
  expect.soft(afterStaleReplies).toEqual([["new command"], ["new contribution"]]);
  expect(lists()).toEqual([["new command"], ["new contribution"]]);
});

it.each([
  { key: "Z", shiftKey: true, canUndo: true, canRedo: false, called: [] },
  { key: "Z", shiftKey: true, canUndo: true, canRedo: true, called: ["redo"] },
  { key: "z", shiftKey: false, canUndo: true, canRedo: true, called: ["undo"] },
  { key: "y", shiftKey: false, canUndo: true, canRedo: false, called: [] },
])("decodes $key with shift $shiftKey before checking availability", ({ key, shiftKey, canUndo, canRedo, called }) => {
  // Run the shortcut's actual history tail against a stub session.
  const tail = workspace.match(/    if \(!\(event\.ctrlKey \|\| event\.metaKey\)\) return;[\s\S]*?(?=\r?\n  }\r?\n)/)![0];
  const calls: string[] = [];
  const session = { canUndo, canRedo, undo: () => calls.push("undo"), redo: () => calls.push("redo") };
  new Function("event", "session", tail)({ key, shiftKey, ctrlKey: true, metaKey: false, preventDefault: () => {} }, session);
  expect(calls).toEqual(called);
});
