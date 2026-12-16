import { afterEach, expect, it, vi } from "vitest";
import { createApp, shallowRef } from "vue";
import { useMarginMove } from "../useMarginMove";

let dispose: (()=>void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  vi.unstubAllGlobals();
});

function setup(move=true) {
  const layer=document.createElement("div");
  const note=document.createElement("div");
  const grip=document.createElement("button");
  const paper=new DOMRect(0,0,800,1000);
  layer.append(note);
  note.append(grip);
  note.dataset.noteId="step";
  grip.className="margin-grip";
  layer.getBoundingClientRect=()=>paper;
  note.getBoundingClientRect=()=>new DOMRect(24,100,130,64);
  const capture=new Set<number>();
  grip.setPointerCapture=id=>{capture.add(id);};
  grip.hasPointerCapture=id=>capture.has(id);
  grip.releasePointerCapture=id=>{capture.delete(id);};
  const save=vi.fn();
  const surface={paper,view:paper,page:4,anchor:120,blocked:()=>false};
  let drag!:ReturnType<typeof useMarginMove>;
  const app=createApp({setup(){
    drag=useMarginMove(shallowRef<HTMLElement|null>(layer),()=>surface,save,vi.fn());
    return ()=>null;
  }});
  app.mount(document.createElement("div"));
  dispose=()=>app.unmount();
  let paint:FrameRequestCallback|undefined;
  vi.stubGlobal("requestAnimationFrame",(fn:FrameRequestCallback)=>{paint=fn;return 1;});
  vi.stubGlobal("cancelAnimationFrame",()=>{paint=undefined;});
  note.addEventListener("pointerdown",e=>drag.begin(e,"step"));
  grip.addEventListener("keydown",e=>drag.key(e,"step"));
  const send=(type:string,pointerId=5,clientY=152)=>{
    const target=type==="pointerdown"||type==="lostpointercapture"?grip:window;
    target.dispatchEvent(new PointerEvent(type,{bubbles:true,cancelable:true,pointerId,
      pointerType:"touch",isPrimary:pointerId===5,clientX:30,clientY}));
  };
  const key=(key:string)=>grip.dispatchEvent(new KeyboardEvent("keydown",{key,cancelable:true}));
  note.addEventListener("click",e=>drag.consume(e,"step"),true);
  const click=(detail:number)=>grip.dispatchEvent(new MouseEvent("click",{bubbles:true,cancelable:true,detail}));
  send("pointerdown",5,112);
  if (move) {
    send("pointermove");
    paint?.(0);
    expect(drag.preview.value?.top).toBe(140);
  }
  return {drag,save,send,key,capture,click};
}

it.each(["pointercancel","lostpointercapture","pointerup"])("ignores %s from a second contact",event=>{
  const {drag,save,send,capture}=setup();
  send(event,6);
  expect(capture.has(5)).toBe(true);
  expect(drag.preview.value?.top).toBe(140);
  send("pointerup",5,164);
  expect(drag.positions.value.get("step")?.y).toBeCloseTo(.152);
  expect(save).toHaveBeenCalledTimes(1);
  expect(capture.size).toBe(0);
});

it("keeps Home and arrows from changing the saved position during a drag",()=>{
  const {drag,save,send,key}=setup();
  const previous={page:4,x:.03,y:.1,width:.1625};
  drag.positions.value.set("step",previous);
  expect(key("ArrowDown")).toBe(false);
  expect(key("Home")).toBe(false);
  // The text button and the reset icon call reset directly.
  drag.reset("step");
  expect(save).not.toHaveBeenCalled();
  expect(drag.preview.value?.top).toBe(140);
  send("pointercancel",5);
  expect(drag.positions.value.get("step")).toEqual(previous);
  expect(drag.preview.value).toBeNull();
  expect(key("ArrowDown")).toBe(false);
  expect(drag.positions.value.get("step")?.y).toBeCloseTo(.108);
  expect(key("Home")).toBe(false);
  expect(drag.positions.value.has("step")).toBe(false);
});

it("swallows the release after Escape before travel, then allows ordinary clicks",()=>{
  const {send,click,save}=setup(false);
  window.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",cancelable:true}));
  send("pointerup",5,112);
  expect(click(1)).toBe(false);
  send("pointerdown",5,112);
  send("pointerup",5,112);
  expect(click(1)).toBe(true);
  expect(save).not.toHaveBeenCalled();
});

it("prevents Enter from opening a note mid-drag without losing the pending click guard",()=>{
  const {send,click}=setup();
  expect(click(0)).toBe(false);
  send("pointerup");
  expect(click(1)).toBe(false);
  expect(click(0)).toBe(true);
});
