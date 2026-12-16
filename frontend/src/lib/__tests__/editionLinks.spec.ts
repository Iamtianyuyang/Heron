import {describe,it,expect} from "vitest";
import {diffPage,pagePairs,relocate} from "../editionDiff";
import {affectedImplementations,migratedPaper,planEditions,relatedExplanations} from "../editionLinks";
import {captureRegionAnchors} from "../theoryAnchors";
import {libraryLocation} from "../paperAdaptation";
import type {Paper} from "../paperLibrary";
import type {TheoryRegion,TheoryLinksView} from "../types";

function paper(ch:string) {
  return {id:ch.repeat(64),title:ch,cards:[]} as unknown as Paper;
}
function card(id:string,summary="first") {
  const anchor={text:"KL",hash:"h",prefix:"",suffix:"",ordinal:1};
  return {id,summary,label:"KL",theory:{path:"",start:anchor,end:anchor},updatedAt:"one",review:"confirmed"} as TheoryRegion;
}
function setup(){
  const old=paper("a");
  old.cards=[card("a")];
  const options={shared:true,translated:true,route:"selection" as const};
  const current=migratedPaper(old,paper("b"),old.cards[0],card("b"),options,"2");
  const third=migratedPaper(current,paper("c"),current.cards[0],card("c"),options,"3");
  return {old,current,third,library:[old,current,third]};
}
describe("side-by-side paper comparison",()=>{
  it("marks individual Greek symbols and signs, including several separate changes",()=>{
    const a="第 1 步 · β(t) = 1 + λ · μ(x) · 10", b="第 2 步 · σ(t) = 1 − λ · μ(x) · 10";
    const change=diffPage(a,b);
    expect(change.old.filter(p=>p.changed).map(p=>p.text)).toEqual(["1","β","+"]);
    expect(change.current.filter(p=>p.changed).map(p=>p.text)).toEqual(["2","σ","−"]);
    expect(change.old.map(p=>p.text).join("")).toBe(a);
    expect(change.current.map(p=>p.text).join("")).toBe(b);
    expect(diffPage("α".repeat(5000),"β".repeat(5000)).limited).toBe(true);
    expect(diffPage("","∫").current).toEqual([{text:"∫",changed:true}]);
  });
  it("resynchronizes after an inserted page without claiming empty scans match",()=>{
    expect(pagePairs(["a","b","c",""],["intro","a","b","x",""])).toEqual([
      {old:0,current:1,same:false},{old:1,current:2,same:true},{old:2,current:3,same:true},
      {old:3,current:4,same:false},{old:4,current:5,same:false}
    ]);
    expect(pagePairs(["Body 1","Appendix 2"],["Body 1","Insert 2","Appendix 3"])[2])
      .toEqual({old:2,current:3,same:false});
    expect(pagePairs(["A","A"],["A"])).toEqual([{old:1,current:1,same:true},{old:2,current:0,same:false}]);
  });
  it("checks the full quotation between anchors, not just its edges",()=>{
    const old=document.createElement("div"),next=document.createElement("div");
    const c=card("x");
    const full="begin "+"a".repeat(70)+" x = a + b "+"b".repeat(70)+" end";
    old.textContent=full;
    const range=document.createRange();
    range.selectNodeContents(old);
    const {start,end}=captureRegionAnchors(old,range)!;
    c.theory.start={...start,hash:"h"};c.theory.end={...end,hash:"j"};
    next.textContent="preface "+full;
    expect(relocate(old,next,c)?.quote.text).toBe(full);
    next.textContent=full.replace("+","-");
    expect(relocate(old,next,c)).toBeUndefined();
    next.textContent=full+full;
    expect(relocate(old,next,c)).toBeUndefined();
  });
  it("propagates a confirmed explanation in either direction, preserving location and identity",()=>{
    const {old,current,third,library}=setup();
    expect(relatedExplanations(library,third.id,"c")).toHaveLength(2);
    const updated={...current,cards:[card("b","next")]};
    const plan=planEditions(library,updated,"4");
    expect(plan.writes).toHaveLength(3);
    for(const p of [old,third]){
      const replacement=plan.writes.find(w=>w.id===p.id)!.cards[0];
      expect(replacement.id).toBe(p.cards[0].id);
      expect(replacement.theory).toBe(p.cards[0].theory);
      expect(replacement.summary).toBe("next");
      expect(p.cards[0].summary).toBe("first");
    }
    expect(plan.events.filter(e=>e.action==="同步解释")).toHaveLength(2);
    expect(planEditions([old,paper("b")],current,"2").events[0].action).toBe("共享解释");
  });
  it("breaks only the affected connections if an anchor or audience changes",()=>{
    const {old,current,third,library}=setup();
    const plan=planEditions(library,{...old,scope:{a:[]},cards:[card("a","restricted")]},"4");
    expect(plan.writes.find(p=>p.id===current.id)?.origins?.b.shared).toBe(false);
    expect(plan.writes.find(p=>p.id===current.id)?.cards[0].summary).toBe("first");
    expect(plan.writes.some(p=>p.id===third.id)).toBe(false);
    const moved=card("b","new location");
    moved.theory={...moved.theory,start:{...moved.theory.start,hash:"other"}};
    const after=planEditions(library,{...current,cards:[moved]},"5");
    expect(after.events.filter(e=>e.action==="独立保留")).toHaveLength(2);
    expect(after.events.some(e=>e.action==="同步解释")).toBe(false);
    expect(current.origins.b.shared).toBe(true);
  });
  it("does not overwrite a divergent explanation or make two copies of the same origin",()=>{
    const {old,current,third,library}=setup();
    third.cards[0].summary="other";
    expect(()=>planEditions(library,{...current,cards:[card("b","new")]},"4")).toThrow(/分开修改/);
    expect(()=>migratedPaper(old,current,old.cards[0],card("d"),{shared:false,translated:false,route:"quote"},"5")).toThrow(/已迁入/);
  });
  it("lists only same-project confirmed matches within the source edition’s sharing scope",()=>{
    const {old}=setup();
    const path=libraryLocation(old.id);
    const region={...old.cards[0],theory:{...old.cards[0].theory,path}};
    const link={id:"one",theory:{path},regionId:region.id,role:"implements",review:"confirmed",code:{path:"code/x.py",start:1,end:4}};
    const view={file:{regions:[region],links:[link,{...link,id:"two",muted:true},{...link,review:"candidate"},
      {...link,regionId:"b"}]},warnings:[]} as unknown as TheoryLinksView;
    old.scope={a:["owner"]};
    expect(affectedImplementations(old,"owner",view)).toEqual([{id:"one",path:"code/x.py",card:"a",start:1,end:4}]);
    expect(affectedImplementations(old,"other",view)).toEqual([]);
    region.theory.path="papers/elsewhere.pdf";
    expect(affectedImplementations(old,"owner",view)).toEqual([]);
  });
});

