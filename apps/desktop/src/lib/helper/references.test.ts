import {expect,it} from "vitest";
import {sourceReferences} from "./references";
it("parses internal references without interpreting external links or HTML",()=>{
 expect(sourceReferences("See [Lecture](goodtype-source:page-004#block-2). ")).toEqual([{text:"See "},{text:"Lecture",pageId:"page-004",objectId:"block-2"},{text:". "}]);
 for(const text of ["[x](javascript:alert(1))","<img src=x>","[x](goodtype-source:../secret)"]) expect(sourceReferences(text)).toEqual([{text}]);
});
