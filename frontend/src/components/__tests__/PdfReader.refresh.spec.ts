import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import PdfReader from "../PdfReader.vue";

const start = vi.hoisted(() => vi.fn());
vi.mock("pdfjs-dist", () => ({
  getDocument: start,
  GlobalWorkerOptions: {},
  TextLayer: class { async render() {} },
}));

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
  start.mockReset();
});

it("keeps only visible citations in the tab order and releases observation on exit", async () => {
  vi.stubGlobal("crypto", { subtle: { digest: async () => new ArrayBuffer(32) } });
  const watchers = new Map<Element, { show: (ratio: number) => void; disconnect: ReturnType<typeof vi.fn> }>();
  vi.stubGlobal("IntersectionObserver", class {
    update;
    constructor(update: (entries: Partial<IntersectionObserverEntry>[]) => void) { this.update = update; }
    disconnect = vi.fn();
    observe(target: Element) {
      watchers.set(target, {
        show: ratio => this.update([{ target, isIntersecting: ratio > 0, intersectionRatio: ratio }]),
        disconnect: this.disconnect,
      });
    }
  });
  const pdf = {
    numPages: 1,
    getPage: async () => ({
      getViewport: () => ({ width: 600, height: 800, convertToViewportPoint: (x:number,y:number) => [x,y] }),
      getAnnotations: async () => [{ subtype: "Link", rect: [15,25,80,40], dest: "footnote" }],
      getTextContent: async () => ({}),
    }),
    getOutline: async () => [],
  };
  start.mockReturnValue({ promise: Promise.resolve(pdf), destroy: vi.fn() });
  const reader = mount(PdfReader, { props: { data: "", name: "citations.pdf" } });
  try {
    await flushPromises();
    const citation = reader.get("button.pdf-link").element as HTMLButtonElement;
    const visibility = watchers.get(citation)!;
    expect(citation.tabIndex).toBe(-1);
    visibility.show(.01);
    expect(citation.tabIndex).toBe(-1);
    visibility.show(.8);
    expect(citation.tabIndex).toBe(0);
    visibility.show(0);
    expect(citation.tabIndex).toBe(-1);
    expect(visibility.disconnect).not.toHaveBeenCalled();
  } finally {
    reader.unmount();
  }
  const target = [...watchers].find(([element]) => element.classList.contains("pdf-link"));
  expect(target?.[1].disconnect).toHaveBeenCalledOnce();
});

it("keeps exactly one wrapper per page when the pane changes width during initial pagination", async () => {
  vi.useFakeTimers({toFake:["setTimeout","clearTimeout"]});
  vi.stubGlobal("crypto",{subtle:{digest:async()=>new ArrayBuffer(32)}});
  vi.stubGlobal("IntersectionObserver",class {
    observe() {}
    disconnect() {}
  });
  const pdfPage = {
    getViewport: ({scale}:{scale:number})=>({width:600*scale,height:800*scale}),
    getAnnotations: async()=>[],
    getTextContent: async()=>({}),
  };
  let finish!: () => void;
  let pending = true;
  const pdf = {
    numPages: 3,
    getPage: (n:number) => {
      if (n===2 && pending) {
        pending=false;
        return new Promise<typeof pdfPage>(resolve=>{ finish=()=>resolve(pdfPage); });
      }
      return Promise.resolve(pdfPage);
    },
    getOutline: vi.fn(async()=>[]),
  };
  start.mockReturnValue({promise:Promise.resolve(pdf),destroy:vi.fn()});
  const reader = mount(PdfReader,{props:{data:"",name:"delayed.pdf"}});
  try {
    await flushPromises();
    expect(reader.findAll(".pdf-page")).toHaveLength(1);
    const scroller = reader.get(".pdf-reader");
    Object.defineProperty(scroller.element,"clientWidth",{value:800});
    window.dispatchEvent(new Event("resize"));
    await vi.advanceTimersByTimeAsync(260);
    finish();
    await flushPromises();
    await vi.advanceTimersByTimeAsync(280);
    await flushPromises();
    const pages = reader.findAll(".pdf-page");
    expect(pages.map(p => p.attributes("data-page"))).toEqual(["0","1","2"]);
    expect(new Set(pages.map(p => p.attributes("data-scale"))).size).toBe(1);
    expect(scroller.attributes("data-text-ready")).toBe("true");
    expect(reader.emitted("page")?.[0]).toEqual([{page:1,count:3}]);
    expect(pdf.getOutline).toHaveBeenCalledOnce();
    // A pinned margin can make a complete page and the bottom of the
    // preceding page visible together. The index should follow the full page.
    vi.spyOn(scroller.element, "getBoundingClientRect").mockReturnValue(new DOMRect(0,0,550,850));
    pages.forEach((page,i) => vi.spyOn(page.element,"getBoundingClientRect")
      .mockReturnValue(new DOMRect(0, -566 + i*664, 510, 648)));
    (reader.vm as unknown as { restorePosition(a:{index:number;offset:number}):void })
      .restorePosition({index:1,offset:-98/648});
    expect(reader.emitted("page")?.at(-1)).toEqual([{page:2,count:3}]);
  } finally {
    reader.unmount();
  }
});

it("fits a settled pane on the next frame, but coalesces a native window resize", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
  vi.stubGlobal("crypto", { subtle: { digest: async () => new ArrayBuffer(32) } });
  vi.stubGlobal("IntersectionObserver", class { observe() {} disconnect() {} });
  let paneChanged!: () => void;
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback: () => void) { paneChanged = callback; }
    observe() {}
    disconnect() {}
  });
  const pdf = {
    numPages: 1,
    getPage: async () => ({
      getViewport: () => ({ width: 600, height: 800 }),
      getAnnotations: async () => [],
      getTextContent: async () => ({}),
    }),
    getOutline: async () => [],
  };
  start.mockReturnValue({ promise: Promise.resolve(pdf), destroy: vi.fn() });
  const reader = mount(PdfReader, { props: { data: "", name: "columns.pdf" } });
  let width = 616;
  Object.defineProperty(reader.get(".pdf-reader").element, "clientWidth", { get: () => width });
  try {
    await flushPromises();
    const page = reader.get(".pdf-page").element as HTMLElement;
    width = 676;
    paneChanged();
    width = 736;
    paneChanged();
    await vi.advanceTimersByTimeAsync(20);
    expect(page.style.width).toBe("720px");
    width = 796;
    paneChanged();
    window.dispatchEvent(new Event("resize"));
    await vi.advanceTimersByTimeAsync(40);
    width = 856;
    window.dispatchEvent(new Event("resize"));
    paneChanged();
    await vi.advanceTimersByTimeAsync(80);
    expect(page.style.width).toBe("720px");
    await vi.advanceTimersByTimeAsync(30);
    expect(page.style.width).toBe("840px");
    width = 916;
    paneChanged();
    await vi.advanceTimersByTimeAsync(20);
    expect(page.style.width).toBe("900px");
  } finally {
    reader.unmount();
  }
});

it("refreshes visible paper first and promotes a prefetched page on scroll", async () => {
  vi.useFakeTimers({toFake:["setTimeout","clearTimeout","requestAnimationFrame","cancelAnimationFrame"]});
  vi.stubGlobal("crypto", { subtle: { digest: async () => new ArrayBuffer(32) } });
  const context = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({} as CanvasRenderingContext2D);
  const visible = new Map<HTMLElement, (show: boolean) => void>();
  vi.stubGlobal("IntersectionObserver", class {
    constructor(private update: (entries: Partial<IntersectionObserverEntry>[]) => void) {}
    disconnect() {}
    observe(target: HTMLElement) {
      if (target.classList.contains("pdf-page")) {
        visible.set(target, show => this.update([{target,isIntersecting:show}]));
      }
    }
  });
  const draws: number[] = [];
  const pdf = {
    numPages: 3,
    getPage: async (id:number) => ({
      getViewport: ({scale}:{scale:number}) => ({width:600*scale,height:800*scale}),
      getAnnotations: async () => [],
      getTextContent: async () => ({}),
      render() {
        draws.push(id);
        return { promise: Promise.resolve(), cancel: vi.fn() };
      },
    }),
    getOutline: async () => [],
  };
  start.mockReturnValue({promise:Promise.resolve(pdf),destroy:vi.fn()});
  const reader=mount(PdfReader,{props:{data:"",name:"prefetch.pdf"}});
  const scroll=reader.get(".pdf-reader");
  let width=616, current=1;
  Object.defineProperty(scroll.element, "clientWidth", { get:()=>width });
  vi.spyOn(scroll.element,"getBoundingClientRect").mockImplementation(()=>new DOMRect(0,0,width,720));
  try {
    await flushPromises();
    const pages=[...visible.keys()];
    pages.forEach((el,i)=>{
      vi.spyOn(el,"getBoundingClientRect").mockImplementation(()=>new DOMRect(0,820*(i-current),width-16,800));
      visible.get(el)!(true);
    });
    await flushPromises();
    expect(draws.splice(0)).toEqual([1,2,3]);
    const firstImage=pages[0].querySelector("canvas");
    width=706;
    window.dispatchEvent(new Event("resize"));
    await vi.advanceTimersByTimeAsync(110);
    expect(draws).toEqual([2]);
    expect(pages[0].querySelector("canvas")).toBe(firstImage);
    expect(pages[2].querySelector("canvas")?.dataset.paperReady).toBe("true");
    current=2;
    await scroll.trigger("scroll");
    await vi.advanceTimersByTimeAsync(24);
    expect(draws).toEqual([2,3]);
    visible.get(pages[0])!(false);
    await vi.advanceTimersByTimeAsync(200);
    expect(draws).toEqual([2,3]);
    expect(firstImage?.width).toBe(0);
    width=816;
    window.dispatchEvent(new Event("resize"));
    await vi.advanceTimersByTimeAsync(110);
    expect(draws.slice(2)).toEqual([3]);
    await vi.advanceTimersByTimeAsync(200);
    expect(draws.slice(2)).toEqual([3,2]);
  } finally {
    reader.unmount();
    context.mockRestore();
  }
});

it("keeps the readable raster during resize and discards cancelled or failed renders", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout","clearTimeout"] });
  vi.stubGlobal("crypto", { subtle: { digest: async () => new ArrayBuffer(32) } });
  const context = vi.spyOn(HTMLCanvasElement.prototype, "getContext")
    .mockReturnValue({} as CanvasRenderingContext2D);
  let visible!: (show: boolean) => void;
  vi.stubGlobal("IntersectionObserver", class {
    constructor(private update: (entries: Partial<IntersectionObserverEntry>[]) => void) {}
    disconnect() {}
    observe(target: Element) {
      if (target.classList.contains("pdf-page")) {
        visible = show => this.update([{ target, isIntersecting: show }]);
      }
    }
  });
  const draws: Array<{
    canvas: HTMLCanvasElement;
    finish: () => void;
    fail: () => void;
    cancel: ReturnType<typeof vi.fn>;
  }> = [];
  const content = vi.fn(async () => ({}));
  const annotations = vi.fn(async () => [{ subtype:"Link", rect:[60,80,120,96], dest:"footnote" }]);
  const page = {
    getViewport: ({ scale }: { scale:number }) => ({
      width: 600*scale, height: 800*scale,
      convertToViewportPoint: (x:number,y:number) => [x*scale,y*scale],
    }),
    getTextContent: content,
    getAnnotations: annotations,
    render({ canvas }: { canvas:HTMLCanvasElement }) {
      const cancel = vi.fn();
      const promise = new Promise<void>((finish, reject) =>
        draws.push({ canvas, finish, fail:() => reject(new Error("cancelled")), cancel }));
      return { promise, cancel };
    },
  };
  const pdf = { numPages:1, getPage:async () => page, getOutline:async () => [] };
  start.mockReturnValue({ promise:Promise.resolve(pdf), destroy:vi.fn() });
  const reader = mount(PdfReader, { props:{ data:"", name:"resize.pdf" } });
  const scroll = reader.get(".pdf-reader").element;
  let width = 616;
  Object.defineProperty(scroll,"clientWidth",{get:()=>width});
  const resize = async (next: number) => {
    width = next;
    window.dispatchEvent(new Event("resize"));
    await vi.advanceTimersByTimeAsync(260);
    await flushPromises();
  };
  try {
    await flushPromises();
    const pageElement = reader.get(".pdf-page").element;
    const text = reader.get(".pdf-text").element;
    const link = reader.get("button.pdf-link").element as HTMLElement;
    const current = () => reader.get(".pdf-page canvas").element;
    visible(true);
    await flushPromises();
    draws[0].finish();
    await flushPromises();
    expect(current().getAttribute("data-paper-ready")).toBe("true");
    await resize(916);
    expect(current()).toBe(draws[0].canvas);
    expect(draws[1].canvas.parentNode).toBeNull();
    await resize(736);
    expect(draws[1].cancel).toHaveBeenCalledOnce();
    // An old renderer can settle after its replacement.
    draws[2].finish();
    await flushPromises();
    draws[1].finish();
    await flushPromises();
    expect(current()).toBe(draws[2].canvas);
    expect(draws[0].canvas.width).toBe(0);
    expect(draws[1].canvas.width).toBe(0);
    await resize(636);
    draws[3].fail();
    await flushPromises();
    expect(current()).toBe(draws[2].canvas);
    expect(current().getAttribute("data-paper-ready")).toBe("true");
    expect(reader.get(".pdf-page").element).toBe(pageElement);
    expect(reader.get(".pdf-text").element).toBe(text);
    expect(reader.get("button.pdf-link").element).toBe(link);
    expect(link.style.left).toBe("10%");
    expect(link.style.height).toBe("2%");
    expect(content).toHaveBeenCalledOnce();
    expect(annotations).toHaveBeenCalledOnce();
    await resize(656);
    visible(false);
    expect(draws[4].cancel).toHaveBeenCalledOnce();
    draws[4].finish();
    await flushPromises();
    expect(draws[4].canvas.width).toBe(0);
    expect(draws[2].canvas.width).toBe(0);
    expect(current().hasAttribute("data-paper-ready")).toBe(false);
  } finally {
    reader.unmount();
    context.mockRestore();
  }
});

