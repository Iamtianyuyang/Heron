import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { TheoryRegion } from "../../lib/types";
import BlockPairPreview from "../BlockPairPreview.vue";

vi.mock("../SourceExcerpt.vue", () => ({
  default: {props:["text","first"],template:'<pre :data-line="first">{{ text }}</pre>'},
}));
enableAutoUnmount(afterEach);

const dialog = HTMLDialogElement.prototype;
const open = Object.getOwnPropertyDescriptor(dialog,"showModal");
const close = Object.getOwnPropertyDescriptor(dialog,"close");
beforeAll(() => {
  Object.defineProperty(dialog,"showModal",{configurable:true,value(){this.setAttribute("open","");}});
  Object.defineProperty(dialog,"close",{configurable:true,value(){this.removeAttribute("open");}});
});
afterAll(() => {
  if (open) Object.defineProperty(dialog,"showModal",open);
  else Reflect.deleteProperty(dialog,"showModal");
  if (close) Object.defineProperty(dialog,"close",close);
  else Reflect.deleteProperty(dialog,"close");
});

const point = {text:"x plus noise",prefix:"",suffix:"",hash:"h",ordinal:1};
const area = {left:3,top:5,right:330,bottom:155,digest:"abc",page:4};
const paper: TheoryRegion = {
  id:"child",parentId:"base",theory:{area,path:"papers/p.pdf",heading:[],start:point,end:point},
  label:point.text,summary:"",kind:"other",source:"user",review:"confirmed",muted:false,
  color:2,createdAt:"",updatedAt:"",
};
const folder = {id:"a".repeat(64),name:"Another",available:true,path:"D:/local/Another"};
const source = { id:"selected", existing:[] as string[], code:{
  start:18,end:18,startColumn:12,endColumn:17,path:".heron-ref/"+folder.id+"/src/sample.py",
  snippet:"noise",symbol:"noise",hash:"h",language:"python",
}};
const props = {group:{paper:[paper],source:[source]},sourceFolders:[folder],parentLabel:"Reverse",busy:false,error:""};

describe("Confirming a single link",()=>{
  it("uses a readable source label, original column and quote if the crop cannot render",async()=>{
    const view = mount(BlockPairPreview,{props:{...props,render:async()=>{throw new Error("no page");}}});
    await flushPromises();
    expect(view.text()).toContain("Reverse · 局部");
    expect(view.text()).toContain("Another/src/sample.py");
    expect(view.text()).toContain("列 12");
    expect(view.text()).not.toContain(folder.id);
    expect(view.text()).not.toContain("D:/");
    expect(view.get(".paper-excerpt p").text()).toBe(point.text);
    expect(view.get("pre").attributes("data-line")).toBe("18");
    await view.get(".primary-button").trigger("click",{detail:0});
    await view.get(".primary-button").trigger("click",{detail:1});
    const match=[{paper:"child",source:"selected"}];
    expect(view.emitted("confirm")).toEqual([[match,false],[match,true]]);
  });
  it("does not duplicate an existing link, and distinguishes reselection from cancellation",async()=>{
    const view=mount(BlockPairPreview,{props:{...props,group:{paper:[paper],source:[{...source,existing:["child"]}]}}});
    expect(view.text()).toContain("已经关联");
    await view.get(".secondary-button").trigger("click");
    expect(view.emitted("reselect")).toHaveLength(1);
    await view.get(".primary-button").trigger("click");
    expect(view.emitted("confirm")).toBeUndefined();
    expect(view.emitted("close")).toHaveLength(1);
  });
  it("discards a delayed crop when the reader switches to another selection",async()=>{
    let release!: (node:HTMLCanvasElement)=>void;
    let abort!: AbortSignal;
    const render = vi.fn((_box:typeof area, signal:AbortSignal) => {
      abort=signal;
      return new Promise<HTMLCanvasElement>(resolve=>{release=resolve;});
    });
    const view=mount(BlockPairPreview,{props:{...props,render}});
    await flushPromises();
    expect(render).toHaveBeenCalledOnce();
    const other={...paper,label:"A named formula",theory:{...paper.theory,area:undefined}};
    await view.setProps({group:{paper:[other],source:[source]}});
    expect(abort.aborted).toBe(true);
    release(document.createElement("canvas"));
    await flushPromises();
    expect(view.find(".paper-crop canvas").exists()).toBe(false);
    expect(view.get("strong").text()).toBe("A named formula");
    await view.setProps({busy:true});
    await view.get("dialog").trigger("cancel");
    expect(view.emitted("close")).toBeUndefined();
    expect(view.get(".primary-button").attributes("disabled")).toBeDefined();
  });
});
