import { onBeforeUnmount, shallowRef, watch } from "vue";
import { reduceMotion } from "../lib/deskMotion";
import type { ParameterMark } from "../lib/parameterPairs";
import type { WorkMode } from "./useWorkMode";

type Destination = WorkMode | "both";
interface Request { id:string; side:Destination }

/** Only a deliberate gesture can request a cue. Wait for the real marker
 * after navigation, without replaying the gesture on a later scroll. */
export function useParameterCue(findVisible:(id:string, side:Destination)=>ParameterMark|undefined) {
  const pending = shallowRef<Request>();
  const visible = shallowRef<{ mark:ParameterMark; side:Destination }>();
  const interrupts = ["pointerdown","keydown","wheel","resize","blur"];
  let media:MediaQueryList | undefined;
  let expiry = 0;
  let dwell = 0;
  let hovering = "";
  function leave() {
    window.clearTimeout(dwell);
    hovering = "";
  }
  function finish() {
    pending.value = undefined;
    visible.value = undefined;
    window.clearTimeout(expiry);
    media?.removeEventListener?.("change",cancel);
    for(const event of interrupts) window.removeEventListener(event,cancel,true);
  }
  function cancel() {
    leave();
    finish();
  }
  function listen() {
    media = window.matchMedia?.(reduceMotion);
    if (!media || media.matches || document.hidden) return false;
    media.addEventListener?.("change",cancel);
    for(const event of interrupts) window.addEventListener(event,cancel,{capture:true,passive:true});
    return true;
  }
  function show(id:string, side:Destination) {
    cancel();
    if (!listen()) return;
    pending.value = {id,side};
    expiry = window.setTimeout(cancel,900);
  }
  function hover(event:PointerEvent, id:string | undefined, side:WorkMode) {
    if (!id || event.buttons || event.pointerType!=="mouse") return leave();
    const key=side+":"+id;
    if (hovering===key || pending.value || visible.value?.mark.id===id) return;
    if (!window.matchMedia?.("(hover:hover) and (pointer:fine)")?.matches) return;
    cancel();
    if (!listen()) return;
    hovering=key;
    dwell=window.setTimeout(()=>{
      // Hover never scrolls or waits for an offscreen endpoint.
      if (findVisible(id,side)) pending.value={id,side};
      else finish();
    },155);
    expiry=window.setTimeout(finish,900);
  }
  watch(()=>pending.value && findVisible(pending.value.id,pending.value.side),mark=>{
    if (!pending.value || !mark) return;
    visible.value={mark,side:pending.value.side};
    pending.value=undefined;
    window.clearTimeout(expiry);
    // Leave the dwell key latched until the mouse actually leaves the mark.
    expiry=window.setTimeout(finish,480);
  },{flush:"post"});
  function highlights(mark:ParameterMark | undefined, side:WorkMode) {
    const cue=visible.value;
    return !!cue && !!mark && (cue.side==="both" || cue.side===side) &&
      (side==="code" ? cue.mark.key===mark.key : cue.mark.regionId===mark.regionId && cue.mark.key===mark.key);
  }
  onBeforeUnmount(cancel);
  return {show,hover,leave,cancel,highlights};
}
