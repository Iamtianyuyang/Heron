import { afterEach, expect, it, vi } from "vitest";
import { createApp, nextTick, ref } from "vue";
import { reduceMotion } from "../../lib/deskMotion";
import { useParameterCue } from "../useParameterCue";

const mark = { id:"steps", key:"steps:194", regionId:"T", name:"num_timesteps", line:194, tone:5, number:1 };
let stop: (()=>void) | undefined;
afterEach(() => {
  stop?.();
  stop = undefined;
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function setup() {
  vi.useFakeTimers({ toFake:["setTimeout","clearTimeout"] });
  const motion = Object.assign(new EventTarget(), { matches:false });
  vi.stubGlobal("matchMedia", (query:string) => query === reduceMotion ? motion : { matches:true });
  const inView = ref(true);
  let cue!: ReturnType<typeof useParameterCue>;
  const app = createApp({
    setup() {
      cue = useParameterCue(id => inView.value && id === mark.id ? mark : undefined);
      return () => null;
    },
  });
  app.mount(document.createElement("div"));
  stop = () => app.unmount();
  const hover = () => cue.hover(new PointerEvent("pointerenter",{pointerType:"mouse"}), mark.id, "code");
  const advance = async (ms:number) => { vi.advanceTimersByTime(ms); await nextTick(); };
  return { cue, inView, motion, hover, advance };
}

it("distinguishes a new pair from a jump and leaves other paper occurrences alone", async () => {
  const {cue} = setup();
  cue.show(mark.id,"both");
  await nextTick();
  expect(cue.highlights(mark,"theory")).toBe(true);
  expect(cue.highlights(mark,"code")).toBe(true);
  expect(cue.highlights({...mark,regionId:"T2"},"theory")).toBe(false);
  cue.show(mark.id,"code");
  await nextTick();
  expect(cue.highlights(mark,"theory")).toBe(false);
  expect(cue.highlights(mark,"code")).toBe(true);
});

it("waits for the jump destination once and discards stale navigation", async () => {
  const {cue,inView,advance} = setup();
  inView.value = false;
  cue.show(mark.id,"theory");
  await advance(500);
  expect(cue.highlights(mark,"theory")).toBe(false);
  inView.value = true;
  await nextTick();
  expect(cue.highlights(mark,"theory")).toBe(true);
  inView.value = false;
  cue.show(mark.id,"theory");
  await advance(901);
  inView.value = true;
  await nextTick();
  expect(cue.highlights(mark,"theory")).toBe(false);
});

it("ignores a passing pointer, dwells once and never scrolls a delayed hover into a cue", async () => {
  const {cue,inView,hover,advance} = setup();
  hover();
  await advance(140);
  cue.leave();
  await advance(120);
  expect(cue.highlights(mark,"code")).toBe(false);
  hover();
  await advance(160);
  expect(cue.highlights(mark,"code")).toBe(true);
  await advance(500);
  hover();
  await advance(200);
  expect(cue.highlights(mark,"code")).toBe(false);
  cue.leave();
  inView.value = false;
  hover();
  await advance(180);
  inView.value = true;
  await advance(80);
  expect(cue.highlights(mark,"code")).toBe(false);
});

it("cancels on wheel input and respects a change in motion preference mid-cue", async () => {
  const {cue,motion} = setup();
  cue.show(mark.id,"code");
  await nextTick();
  expect(cue.highlights(mark,"code")).toBe(true);
  window.dispatchEvent(new Event("wheel"));
  expect(cue.highlights(mark,"code")).toBe(false);
  cue.show(mark.id,"both");
  await nextTick();
  motion.matches = true;
  motion.dispatchEvent(new Event("change"));
  expect(cue.highlights(mark,"code")).toBe(false);
  cue.show(mark.id,"theory");
  await nextTick();
  expect(cue.highlights(mark,"theory")).toBe(false);
});

it("drops pending hover timers when leaving the workspace", () => {
  const { hover } = setup();
  hover();
  expect(vi.getTimerCount()).toBeGreaterThan(0);
  stop?.();
  stop = undefined;
  expect(vi.getTimerCount()).toBe(0);
});
