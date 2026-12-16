import { describe, it, expect } from "vitest";
import { attachCards } from "../paperLibrary";
import { compareCopies } from "../cardSharing";
import { addPaperBlock } from "../blockMap";
import type { Paper } from "../paperLibrary";
import type { PageArea, TheoryRange, TheoryLinksView } from "../types";

const empty: TheoryLinksView = {
  file:{ schema:3, links:[], regions:[] }, hash:"", exists:false, warnings:[], path:"theory/links.yaml",
};
const outer: PageArea = { page:4,digest:"a".repeat(64),left:0,top:200,right:40000,bottom:90000 };
function source(area: PageArea):TheoryRange {
  const quote = {text:"algorithm",ordinal:1,hash:"fixed",prefix:"",suffix:""};
  return { path:"",heading:[],area,start:quote,end:quote };
}
const parent=addPaperBlock(empty.file,source(outer),"Algorithm",null);
const child=addPaperBlock(parent.file,source({...outer,left:500}),"loop",parent.block.id);
const path = "papers/study.pdf";

describe("copying library rectangles into projects", () => {
  it("preserves nested geometry, ids and tones when both are chosen",()=>{
    const both=attachCards(empty,path,[child.block,parent.block])!;
    expect(both.schema).toBe(4);
    expect(both.regions[0]).toMatchObject({
      id:child.block.id, parentId:parent.block.id, color:child.block.color, theory:{path,area:child.block.theory.area},
    });
    expect(attachCards({...empty,file:both},path,both.regions)).toBeNull();
    expect(parent.block.theory.path).toBe("");
  });
  it("does not leak a hidden parent's identity into a child-only copy",()=>{
    const only=attachCards(empty,path,[child.block])!;
    expect(only.regions[0].parentId).toBeNull();
    expect(JSON.stringify(only)).not.toContain(parent.block.id);
    const prior=attachCards(empty,path,[parent.block])!;
    const updated=attachCards({...empty,file:prior},path,[child.block])!;
    expect(updated.regions[1].parentId).toBe(parent.block.id);
  });
  it("does not silently combine two locations with the same text",()=>{
    const prior=attachCards(empty,path,[parent.block])!;
    const moved={...parent.block,theory:source({...outer,page:5})};
    expect(()=>attachCards({...empty,file:prior},path,[moved])).toThrow(/已修改/);
    const paper={cards:[moved]} as Paper;
    expect(compareCopies(paper,"project",path,{...empty,file:prior},{})).toMatchObject([{ moved:true }]);
  });
});
