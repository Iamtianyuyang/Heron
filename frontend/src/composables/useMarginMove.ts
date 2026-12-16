import { onBeforeUnmount, shallowRef, type Ref } from "vue";
import type { Bounds } from "../lib/blockDrawing";
import { fitNoteAt, noteHeight, saveMarginPosition, type MarginPosition, type NoteSurface } from "../lib/notePlacement";

interface MoveStart {
  id:string;
  area:NoteSurface;
  from:Bounds;
  others:Bounds[];
  layer:DOMRect;
  lines:number;
}
interface Gesture extends MoveStart {
  x:number; y:number; dx:number; dy:number; pointer:number; target:HTMLElement;
  active:boolean;
}

export function useMarginMove(layer:Ref<HTMLElement|null>, surface:(id:string)=>NoteSurface|undefined,
  remember:()=>void, refresh:()=>void) {
  const positions=shallowRef(new Map<string,MarginPosition>());
  const preview=shallowRef<{id:string;left:number;top:number;width:number;lines:number;valid:boolean;inline:boolean;
    cue?:{x:number;y:number;angle:number}}|null>(null);
  let gesture:Gesture|undefined;
  let suppress="";
  let frame=0;
  function start(el:HTMLElement,id:string):MoveStart|undefined {
    const area=surface(id);
    const container=layer.value;
    if (!area || !container) return;
    const others=Array.from(container.querySelectorAll<HTMLElement>(".margin-note"))
      .filter(n=>n.dataset.noteId!==id).map(n=>n.getBoundingClientRect());
    const from=el.getBoundingClientRect();
    const lines=Number(el.style.getPropertyValue("--note-lines"))||4;
    return {area,id,others,from,layer:container.getBoundingClientRect(),lines};
  }
  function fit(s:MoveStart,dx:number,dy:number) {
    const {from,area,others,lines}=s;
    const width=area.inline ? from.right-from.left : Math.min(204,from.right-from.left);
    const left=from.left+dx;
    const top=from.top+dy;
    return fitNoteAt(area,others,{left,top,width},lines,{width:from.right-from.left,height:from.bottom-from.top});
  }
  function commit(s:MoveStart,box:Bounds) {
    positions.value=new Map(positions.value).set(s.id,saveMarginPosition(box,s.area));
    remember();
    refresh();
  }
  function reset(id:string) {
    if (gesture) return;
    const next=new Map(positions.value);
    if(!next.delete(id))return;
    positions.value=next;
    remember();
    refresh();
  }
  function key(event:KeyboardEvent,id:string) {
    if(!["Home","ArrowLeft","ArrowRight","ArrowUp","ArrowDown"].includes(event.key))return;
    event.preventDefault();
    event.stopPropagation();
    if(gesture)return;
    if(event.key==="Home"){reset(id);return;}
    const el=(event.currentTarget as HTMLElement).closest<HTMLElement>("[data-note-id]");
    const s=el && start(el,id);
    if(!s)return;
    const step=event.shiftKey?24:8;
    const dx=event.key==="ArrowLeft"?-step:event.key==="ArrowRight"?step:0;
    const dy=event.key==="ArrowUp"?-step:event.key==="ArrowDown"?step:0;
    const box=fit(s,dx,dy);
    if(box)commit(s,box);
  }
  function begin(event:PointerEvent,id:string) {
    if(gesture || event.button!==0 || !event.isPrimary || !(event.target instanceof Element))return;
    suppress="";
    const target=event.target.closest<HTMLElement>("button");
    if(!target || target.matches(".margin-reset,.margin-note-more"))return;
    if(event.pointerType==="touch" && !target.matches(".margin-grip"))return;
    const s=start(event.currentTarget as HTMLElement,id);
    if(!s)return;
    // A full-width fallback row can be much wider than a margin note.
    // Keep its compact preview under the pointer when dragging it back.
    if (target.closest(".note-foot")) {
      const left=event.clientX-72, top=event.clientY-12;
      s.from={left,top,right:left+144,bottom:top+noteHeight(s.lines,!!s.area.inline)};
    }
    // Keep ordinary button clicks intact until the mouse has actually travelled.
    gesture={...s,x:event.clientX,y:event.clientY,dx:0,dy:0,pointer:event.pointerId,active:false,target};
    target.setPointerCapture(event.pointerId);
    target.addEventListener("lostpointercapture",cancelPointer);
    window.addEventListener("pointermove",move,true);
    window.addEventListener("pointerup",release,true);
    window.addEventListener("pointercancel",cancelPointer,true);
    window.addEventListener("keydown",escape,true);
    window.addEventListener("blur",cancel);
    window.addEventListener("resize",cancel);
    window.addEventListener("wheel",cancel,true);
    window.addEventListener("scroll",cancel,true);
  }
  function move(event:PointerEvent) {
    const s=gesture;
    if (!s || event.pointerId!==s.pointer) return;
    const dx=event.clientX-s.x,dy=event.clientY-s.y;
    if(!s.active && Math.hypot(dx,dy)<4)return;
    event.preventDefault();
    s.active=true;
    suppress=s.id;
    s.dx=dx;
    s.dy=dy;
    if(frame)return;
    frame=requestAnimationFrame(()=>{
      frame=0;
      if (gesture!==s)return;
      const box=fit(s,s.dx,s.dy);
      // The note itself shows the real landing point. Only add a pointer
      // hint when the nearest clear slot is visibly away from the drag.
      const x=s.x+s.dx, y=s.y+s.dy;
      const dx=box ? Math.max(box.left,Math.min(box.right,x))-x : 0;
      const dy=box ? Math.max(box.top,Math.min(box.bottom,y))-y : 0;
      const cue=!box || Math.hypot(dx,dy)>22 ? {
        x:Math.max(4,Math.min(x-s.layer.left+14,s.layer.width-119)),
        y:Math.max(4,Math.min(y-s.layer.top-32,s.layer.height-30)),
        angle:Math.atan2(dy,dx)
      }:undefined;
      const next={id:s.id,cue,valid:!!box,lines:box?.lines??s.lines,inline:box?.inline===true,
        left:(box?.left ?? s.from.left)-s.layer.left,top:(box?.top ?? s.from.top)-s.layer.top,
        width:box ? box.right-box.left : s.from.right-s.from.left};
      const last=preview.value;
      if(!last || cue || last.cue || last.left!==next.left || last.top!==next.top || last.width!==next.width ||
          last.lines!==next.lines || last.valid!==next.valid || last.inline!==next.inline)preview.value=next;
    });
  }
  function release(event:PointerEvent) {
    const s=gesture;
    if(!s || event.pointerId!==s.pointer)return;
    if(s.active){
      const box=fit(s,event.clientX-s.x,event.clientY-s.y);
      if(box)commit(s,box);
    }
    finish(s);
  }
  function cancelPointer(event:PointerEvent) {
    if (event.pointerId === gesture?.pointer) cancel();
  }
  function escape(e:KeyboardEvent) {
    if(e.key!=="Escape")return;
    e.stopImmediatePropagation();
    e.preventDefault();
    cancel();
  }
  function cancel() {
    const s=gesture;
    if(!s)return;
    // Escape can precede the first move. Releasing on the original text
    // button can still produce a native click after capture was released.
    suppress=s.id;
    finish(s);
  }
  function finish(s:Gesture) {
    gesture=undefined;
    cancelAnimationFrame(frame);
    frame=0;
    preview.value=null;
    s.target.removeEventListener("lostpointercapture",cancelPointer);
    if(s.target.hasPointerCapture(s.pointer))s.target.releasePointerCapture(s.pointer);
    window.removeEventListener("pointermove",move,true);
    window.removeEventListener("pointerup",release,true);
    window.removeEventListener("pointercancel",cancelPointer,true);
    window.removeEventListener("keydown",escape,true);
    window.removeEventListener("blur",cancel);
    window.removeEventListener("resize",cancel);
    window.removeEventListener("wheel",cancel,true);
    window.removeEventListener("scroll",cancel,true);
  }
  function consume(event:MouseEvent,id:string) {
    // A keyboard activation on the focused button must not start editing
    // under a live drag or consume its pending pointer click.
    if(!gesture){
      if(suppress!==id || !event.detail)return;
      suppress="";
    }
    event.preventDefault();
    event.stopImmediatePropagation();
  }
  onBeforeUnmount(cancel);
  return {positions,preview,begin,consume,key,reset,cancel};
}
