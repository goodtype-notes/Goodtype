import { expect, it } from "vitest";
import { pdfChoices, relativeNotebook } from "./splitView";
import { activatesOnPointer } from "./splitLayout";
import { placeFloatingToolbar } from "../geometry/placement";

it("keeps the active PDF page one-based and lists each PDF once", () => {
  const pages = [3, 5, 6].map(page => ({page, pageNumber: page+1, pageId: String(page), sourcePath: "references/test.pdf"}));
  expect([...pdfChoices(pages,"5")]).toEqual([["references/test.pdf",5]]);
});

it("only offers recent library descendants through the library picker", () => {
  expect(relativeNotebook("C:\\Uni", "C:\\Uni\\Course\\Book")).toBe("Course/Book");
  expect(relativeNotebook("C:\\Uni", "C:\\University\\Book")).toBeNull();
  expect(relativeNotebook("C:\\Uni", "C:\\Uni\\..\\Book")).toBeNull();
});

it("targets the drawing finger, leaving navigation and read-only input alone", () => {
  expect(activatesOnPointer("touch", 1, false, true)).toBe(true);
  expect(activatesOnPointer("touch", 1, true, true)).toBe(false);
  expect(activatesOnPointer("touch", 1, false)).toBe(false);
});

it("positions a selection in the second pane relative to the single overlay", () => {
  const pane = { left: 600, right: 1100, top: 96, bottom: 700, width: 500, height: 604 };
  const selection = { left: 740, top: 240, right: 760, bottom: 270, width: 20, height: 30 };
  const toolbar = placeFloatingToolbar(selection,{width:200,height:40},pane,10,12,[],{left:10,top:60});
  expect(toolbar).toMatchObject({ left:640, top:130 });
});
