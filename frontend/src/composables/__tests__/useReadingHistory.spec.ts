import { afterEach, expect, it, vi } from "vitest";
import { createApp, defineComponent, ref } from "vue";
import { useReadingHistory, type ReadingPosition, type HistoryControls } from "../useReadingHistory";

let stop: (() => void) | undefined;
afterEach(() => { stop?.(); stop = undefined; });
function position(passage: string, root = "book") : ReadingPosition {
  return { root, document: "edition.pdf", passage, link:null, reader:{top:40, left:0} };
}
function setup() {
  const root = ref("book");
  const here = ref(position("origin"));
  const unavailable = vi.fn();
  const restore = vi.fn(async (snapshot: ReadingPosition, current: () => boolean) => {
    if (!current()) return false;
    here.value = snapshot;
    return true;
  });
  let trail!: HistoryControls;
  const app = createApp(defineComponent({
    setup() {
      trail = useReadingHistory({root:()=>root.value,navigation:null,capture:()=>here.value,restore,unavailable});
      return () => null;
    }
  }));
  app.mount(document.createElement("div"));
  stop=()=>app.unmount();
  function jump(label: string) { trail.remember(); here.value = position(label, root.value); }
  return {root, here, trail, jump, restore, unavailable};
}

it("tracks only completed jumps, drops forward references on branching and clears project state", async () => {
  const {trail,jump,here,root} = setup();
  trail.remember();
  jump("second");
  jump("third");
  await trail.go(-1);
  expect(here.value.passage).toBe("second");
  await trail.go(-1);
  expect(here.value.passage).toBe("origin");
  expect(trail.back).toBe(false);
  await trail.go(1);
  jump("fourth");
  expect(trail.forward).toBe(false);
  expect(trail.back).toBe(true);
  root.value = "another";
  expect(trail.back).toBe(false);
  expect(trail.forward).toBe(false);
});

it("restores the current view on a failed jump and leaves that entry available to retry", async () => {
  const {trail,jump,here,unavailable,restore} = setup();
  jump("second");
  restore.mockResolvedValueOnce(false);
  await trail.go(-1);
  expect(here.value.passage).toBe("second");
  expect(unavailable).toHaveBeenCalledTimes(1);
  expect(trail.back).toBe(true);
  expect(trail.forward).toBe(false);
  await trail.go(-1);
  expect(here.value.passage).toBe("origin");
});

it("ignores a late completion after switching projects", async () => {
  const {trail,jump,root,restore,unavailable} = setup();
  jump("second");
  let complete!: () => void;
  restore.mockImplementationOnce(() => new Promise<boolean>(resolve => { complete = () => resolve(false); }));
  const running = trail.go(-1);
  root.value = "changed";
  complete();
  await running;
  expect(restore).toHaveBeenCalledTimes(1);
  expect(unavailable).not.toHaveBeenCalled();
  expect(trail.restoring || trail.forward || trail.back).toBe(false);
});

it("keeps Alt+Arrow in editors", () => {
  const { jump,restore } = setup();
  jump("second");
  const editor = document.createElement("textarea");
  document.body.append(editor);
  try {
    const key = () => new KeyboardEvent("keydown",{key:"ArrowLeft", altKey:true, bubbles:true,cancelable:true});
    expect(editor.dispatchEvent(key())).toBe(true);
    expect(restore).not.toHaveBeenCalled();
    expect(window.dispatchEvent(key())).toBe(false);
    expect(restore).toHaveBeenCalledTimes(1);
  } finally { editor.remove(); }
});

it("limits one session to the most recent 80 positions", async () => {
  const { trail,jump,here } = setup();
  for (let i=1;i<=96;i++) jump(String(i));
  for (let i=0;i<81;i++) await trail.go(-1);
  expect(here.value.passage).toBe("16");
  expect(trail.back).toBe(false);
});
