import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import { areaRect, pageArea, resizePoint, boxBetween, encloses, innermost, wireDrop, paperSelection, type Bounds, type Point } from "../lib/blockDrawing";
import {
  addCodeBlock, addPaperBlock, changePaperBlock, codeFor, connectBlocks, disconnectBlocks, moveWire, planWireMove,
  codeKey, relocatePaper, removeBlock, resizeCodeBlock, linkSelection, selections, type BlockPair, type BlockRef, type BlockTool,
} from "../lib/blockMap";
import { moveBox } from "../lib/blockTools";
import { wireAtPointer } from "../lib/wireHit";
import type { SourceCrop } from "../lib/regionFrames";
import { pairParameter } from "../lib/parameterPairs";
import { insertDetail } from "../lib/blockDetail";
import { codeAnchorFromSelection, resolveCodeRange } from "../lib/codeAnchors";
import { displaySource } from "../lib/sourceFolders";
import { wholeIdentifierAt } from "../lib/resolveCodeRange";
import { connectorPath, type AnchorPoint, type RectLike } from "../lib/connectorGeometry";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import type { CodeSelection, TheoryLinksFile, TheoryLinksView, TheoryRange } from "../lib/types";

export interface BlockFace extends BlockRef {
  rect: RectLike;
  tone: number;
  label: string;
  portY?: number;
  precise?: boolean;
}

type BoxSelection=CodeSelection & {crop?:SourceCrop};
interface EditorOptions {
  panes: Ref<HTMLElement | null>;
  registry: Ref<TheoryLinksView | null>;
  faces: Ref<BlockFace[]>;
  context: () => {
    root?: string;
    paper?: string | null;
    path?: string | null;
    saved?: string;
    draft?: string;
  };
  sourceSelection: (box: Bounds, precise: boolean) => {selection:BoxSelection; frame:RectLike|null} | null;
  sourceRect: (selection: BoxSelection) => RectLike | null;
  saveCrop: (key:string,crop:SourceCrop)=>void;
  sourceWord: (p:Point) => CodeSelection | null;
  existingLink: (paper:string,source:string)=>string|undefined;
  pageFor: (id:string) => HTMLElement | null;
  readSource: (path: string) => Promise<string>;
  revealFrames: () => void;
  onChanged: (target: BlockRef | null, linkId: string | null, pairedSource?: string) => Promise<void>;
  jump: (face: BlockFace) => void;
  trace?: (id: string, side: BlockRef["side"]) => void;
}

type Gesture = {
  pointer: number;
  origin: Point;
  resize?: BlockRef;
  translate?: { box:RectLike; outer:Bounds; inline:boolean };
  redirect?: { id:string; paper:BlockFace; code:BlockFace; divide:number };
  edge?: { axis?: "x" | "y"; anchor: Point; outer: Bounds; inner?: Bounds };
  multiple?: boolean;
  chooseColumns?:boolean;
  start: Point;
  pos: Point;
  bounds: DOMRect;
  scope: HTMLElement;
  face?: BlockFace;
  tool: BlockTool;
  precise: boolean;
  didMove: boolean;
};

const same = (a?: BlockRef | null, b?: BlockRef | null) => !!a && a.side === b?.side && a.id === b.id;
const point = (e: PointerEvent) => ({ x: e.clientX, y: e.clientY });
function local(p: Point, origin: DOMRect) {
  return { x: p.x - origin.left, y: p.y - origin.top };
}
function jack(face: BlockFace):AnchorPoint {
  return {
    x: face.side === "code" ? face.rect.left : face.rect.right,
    y: face.portY ?? (face.rect.top + face.rect.bottom) / 2,
    inline: face.side !== "code" || face.precise ? face.rect : undefined,
    visible:true, side:null,
  };
}

export function useBlockEditor(options: EditorOptions) {
  const tool = ref<BlockTool>("read");
  const busy = ref(false);
  const message = ref("");
  const error = ref(false);
  const picked = ref<BlockRef | null>(null);
  const from = ref<BlockRef | null>(null);
  const wire = ref<string | null>(null);
  const moving = ref(false);
  const gesture = ref<Gesture | null>(null);
  const faceFor = (id: BlockRef | null) => options.faces.value.find(f => same(f, id));
  const selected = computed(() => faceFor(picked.value));
  const pending = computed(() => from.value);
  const pinned = ref(false);
  const parameter = ref<string | null>(null);
  const word = ref<CodeSelection | null>(null);
  function clearWord() { word.value = null; }
  type Detail={owner:string; theory:TheoryRange; title:string; hash:string; quoteArea?:TheoryRange["area"]};
  const pendingDetail=ref<Detail>();
  function startParameter(detail?:Detail) {
    const origin = selected.value;
    if (origin?.side !== "theory" || busy.value) return;
    mode("draw");
    picked.value = {side:"theory",id:origin.id};
    parameter.value = origin.id;
    pendingDetail.value=detail;
  }
  const staged = ref<BlockRef[]>([]);
  const review = ref(false);
  // Explicit "开始关联" reuses the staged selection, including when the
  // origin is off screen or a different source tab is selected.
  const guided = ref(false);
  const group = computed(() => {
    const file = options.registry.value?.file;
    return file ? selections(file, staged.value) : { paper: [], source: [] };
  });
  const hit = (p: Point) => innermost(options.faces.value, p);
  const box = computed(() => {
    const g = gesture.value;
    if (!g?.didMove || g.tool !== "draw") return null;
    if (g.translate) {
      const {box,outer}=g.translate;
      const moved=moveBox(box,g.pos.x-g.origin.x,g.pos.y-g.origin.y,outer);
      if (!g.scope.matches(".monaco-editor")) return moved;
      const pad=g.translate.inline ? Math.min(3,box.width/4) : 0;
      return boxBetween({x:moved.left+pad,y:moved.top+2},{x:moved.right-pad,y:moved.bottom-2},outer);
    }
    return boxBetween(g.start, g.pos, g.bounds);
  });
  const resizing = computed(() => box.value ? gesture.value?.resize : undefined);
  const movingPaper = computed(()=>{
    const g=gesture.value;
    return !!g?.translate && g.didMove && g.scope.matches(".pdf-page");
  });
  const redirecting = computed(() => gesture.value?.didMove ? gesture.value.redirect?.id : undefined);
  // Read the workspace origin once for the gesture. Re-evaluate the hit
  // surfaces when the panes reflow, not on every pointer sample.
  const dragSurface=computed(()=>{
    const g=gesture.value, pane=options.panes.value;
    if(!g || !pane)return;
    const faces=options.faces.value;
    const rect=pane.getBoundingClientRect();
    if(g.tool==="draw")return {rect};
    const left=pane.querySelector("#unified-theory-pane")?.getBoundingClientRect().right;
    const right=pane.querySelector("#unified-code-pane")?.getBoundingClientRect().left;
    const targets=faces.filter(f=>f.side!==g.face?.side);
    return {rect,targets,left,right};
  });
  const draftBox = computed(() => {
    const rect = box.value;
    const g = gesture.value;
    if(!rect && (g || !parameter.value || !word.value))return;
    const p = g ? dragSurface.value?.rect : options.panes.value?.getBoundingClientRect();
    if (!p) return;
    if (!g && parameter.value && word.value) {
      const r = options.sourceRect(word.value);
      if (r) return {
        rect: { ...r, left:r.left-p.left, right:r.right-p.left, top:r.top-p.top, bottom:r.bottom-p.top },
        label: word.value.text, tone:selected.value?.tone, word:true,
      };
    }
    if (!rect || !g) return;
    const code = g.scope.matches(".monaco-editor");
    const result = code ? options.sourceSelection(rect, g.precise) : null;
    const selection=result?.selection;
    const measured = result?.frame ?? rect;
    const left = measured.left - p.left, top = measured.top - p.top;
    const localBox = { ...measured, left, top, right: left + measured.width, bottom: top + measured.height };
    if (g.resize && code && !g.precise) {
      const original = faceFor(g.resize)?.rect;
      if (original) Object.assign(localBox,{left:original.left, right:original.right, width:original.width});
    }
    const parent = !g.resize && !code && options.faces.value.some(f => f.side === "theory" && encloses(f.rect,localBox,1));
    const label = selection ? (g.precise && selection.startLine === selection.endLine
      ? selection.text.slice(0, 32) : "L" + selection.startLine + (selection.endLine === selection.startLine ? "" : "–" + selection.endLine))
      : code ? "请选择代码" : g.translate ? "移动原文块" : g.resize ? "调整范围" : parent ? "子块" : "原文块";
    return { rect:localBox, label, tone:g.resize ? faceFor(g.resize)?.tone : parameter.value ? selected.value?.tone : undefined };
  });
  // Once snapped, the target is a stable identity. The path (and Konva
  // layer) stays unchanged until the cursor actually leaves this target.
  const snapped=computed(()=>{
    const g=gesture.value;
    if(!g?.didMove || !g.face || g.tool!=="wire" || moving.value)return;
    const area=dragSurface.value;
    if(!area?.targets)return;
    return wireDrop(area.targets,local(g.pos,area.rect),g.face.side==="code"?"right":"left");
  });
  const preview = computed(() => {
    const g = gesture.value;
    if (moving.value || !g?.face || !g.didMove || g.tool === "draw") return;
    const area=dragSurface.value;
    if(!area)return;
    const {rect:p,left,right}=area;
    const side = g.face.side;
    const target = snapped.value;
    const a = jack(g.face);
    const inline = !!(target?.precise || g.face.precise);
    const existing=target && !g.redirect && !g.multiple && !guided.value && !staged.value.length
      ? options.existingLink(side==="theory"?g.face.id:target.id,side==="code"?g.face.id:target.id) : undefined;
    if (target) {
      const other = jack(target);
      if (left != null && right != null && right > left) {
        const path = connectorPath(side === "code" ? other : a, side === "code" ? a : other, left-p.left, right-p.left);
        return { target, inline, existing, start:g.face, end:other, tone: side === "theory" ? g.face.tone : target.tone, path };
      }
    }
    const b = target ? jack(target) : local(g.pos,p);
    const dx = (b.x - a.x) * .48;
    return { target, inline, existing, start:g.face, end:b, tone: target && side === "code" ? target.tone : g.face.tone, path: `M ${a.x} ${a.y} C ${a.x + dx} ${a.y}, ${b.x - dx} ${b.y}, ${b.x} ${b.y}` };
  });
  // The modifier belongs to the original pointer-down, even when released
  // before pointer-up. Use the same precedence for the hint and the action.
  const multipleDrop = computed(()=>!!gesture.value?.multiple || (!guided.value && !!staged.value.length));
  const refusedDrop = computed(()=>{
    const wire=preview.value;
    if (!wire?.target) return;
    if (redirecting.value) {
      const file=options.registry.value?.file;
      if (!file) return {hint:"无法改接",reason:"请等待关联加载完成"};
      const action=planWireMove(file,redirecting.value,wire.target);
      if (!action.allowed) return action;
    } else if (guided.value && !multipleDrop.value && !same(staged.value[0],wire.start) && !same(staged.value[0],wire.target)) {
      return {hint:"请从起点拖线",reason:"请从已选起点拖线，或直接选择另一端"};
    }
  });
  let timer = 0;
  function notify(text = "", failed = false) {
    clearTimeout(timer);
    message.value = text;
    error.value = failed;
    if (text) timer = window.setTimeout(() => { message.value = ""; }, failed ? 6500 : 2100);
  }
  function release() {
    const g = gesture.value;
    gesture.value = null;
    if (g && options.panes.value?.hasPointerCapture(g.pointer)) options.panes.value.releasePointerCapture(g.pointer);
  }
  function reset() {
    release();
    picked.value = from.value = null;
    parameter.value = null;
    pendingDetail.value=undefined;
    clearWord();
    pinned.value = false;
    cancelSelection();
    wire.value = null;
    moving.value = false;
    notify();
  }
  function mode(next: BlockTool) {
    const keep = next === "read" ? [] : staged.value;
    const resume = guided.value && keep.length > 0;
    reset();
    staged.value = keep;
    guided.value = resume;
    tool.value = next;
    if (next !== "read") options.revealFrames();
  }
  let epoch = 0;
  watch(() => {
    const context = options.context();
    return [context.root, context.paper, context.path, context.saved];
  }, (current, previous) => {
    if (previous && current.every((v, i) => v === previous[i])) return;
    epoch++;
    if (previous?.[0] === current[0] && previous[1] === current[1] &&
        (staged.value.length || from.value || parameter.value) && !busy.value) {
      release();
      clearWord();
      wire.value = null;
      return;
    }
    mode("read");
  });
  function escape(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.isComposing || review.value ||
        (!gesture.value && !picked.value && !wire.value && tool.value === "read")) return;
    if (event.target instanceof Element && event.target.closest('dialog, .block-quick-actions, [role="dialog"], [role="menu"], input, textarea')) return;
    event.preventDefault();
    event.stopPropagation();
    mode("read");
  }
  onMounted(() => {
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", release);
  });
  onBeforeUnmount(() => {
    epoch++;
    window.removeEventListener("keydown", escape, true);
    window.removeEventListener("blur", release);
    reset();
  });

  interface Edit { file: TheoryLinksFile; target?: BlockRef; linkId?: string; from?: BlockRef["side"]; message: string;
    crop?:{key:string;value:SourceCrop} }
  async function edit(create: (file: TheoryLinksFile) => Edit | Promise<Edit>, collect = false, multiple = false) {
    if (busy.value) return;
    const base = options.registry.value;
    const root = options.context().root;
    if (!base || !root) return notify("关联信息还未加载，请稍后重试", true);
    if (base.warnings.length) return notify("关联文件有无效记录，请先处理读取警告", true);
    const generation = epoch;
    busy.value = true;
    try {
      const change = await create(base.file);
      if (epoch !== generation || root !== options.context().root) return;
      if (options.registry.value?.hash !== base.hash) throw new Error("关联已经变化，请重新选择");
      const ok = await saveTheoryRegistry(change.file, root, base);
      if (epoch !== generation) return;
      if (!ok) throw new Error("未保存，请检查关联文件是否已被其他窗口修改");
      if (change.crop) options.saveCrop(change.crop.key,change.crop.value);
      const keep = collect ? [...staged.value] : [];
      const resume = guided.value && collect && !multiple;
      const pairedSource = guided.value && change.linkId ? group.value.source[0]?.id : undefined;
      const sticky = pinned.value && change.linkId ? from.value : null;
      reset();
      if (collect && change.target) {
        if (resume) {
          guided.value = true;
          staged.value = keep;
          chooseEndpoint(change.target);
        } else staged.value = [...keep, change.target];
      }
      picked.value = collect ? null : change.target ?? null;
      wire.value = sticky ? null : change.linkId ?? null;
      if (sticky) {
        from.value = sticky;
        pinned.value = true;
        picked.value = sticky;
      }
      await options.onChanged(change.target ?? null, change.linkId ?? null, pairedSource);
      if (generation === epoch && change.linkId && change.from) options.trace?.(change.linkId, change.from);
      if (generation === epoch && !collect) notify(sticky ? "已连线，起点已固定，可继续选择另一端" : change.message);
    } catch (cause) {
      if (epoch === generation) notify(cause instanceof Error ? cause.message : "未能保存，请重试", true);
    } finally {
      busy.value = false;
    }
  }
  function requireSource() {
    const { saved, draft, path } = options.context();
    if (!path || saved === undefined) throw new Error("请先打开一份源码文件");
    if (draft !== undefined) throw new Error("源码有未保存的编辑，请先保存再建立对应");
    return { saved, path };
  }
  function draw(scope: HTMLElement, rect: RectLike, precise: boolean, resize?: BlockRef, multiple = false,
    exactWord?: BoxSelection, translate?:Gesture["translate"]) {
    const pairing = parameter.value;
    const detail = pendingDetail.value;
    const panes = options.panes.value;
    if (!panes || (!exactWord && !translate && (scope.matches(".monaco-editor")
      ? rect.height < 3 && (!precise || rect.width < 3) : rect.height < 3 || rect.width < 4))) {
      return notify("拖动鼠标框住一块内容", true);
    }
    const p = panes.getBoundingClientRect();
    const relative = { left: rect.left - p.left, right: rect.right - p.left, top: rect.top - p.top, bottom: rect.bottom - p.top };
    const side = scope.matches(".monaco-editor") ? "code" : "theory";
    const parents = options.faces.value.filter(f => f.side === side && encloses(f.rect, relative, 1));
    const parent = innermost(parents, { x: relative.left + rect.width / 2, y: relative.top + rect.height / 2 });
    return edit(async file => {
      if (side === "code") {
        const { saved, path } = requireSource();
        const selection = exactWord ?? options.sourceSelection(rect, precise)?.selection;
        if (pairing && (!selection || selection.startLine !== selection.endLine)) throw new Error("点一个变量，或拖选同一行内的表达式");
        if (!selection?.text.trim() || path !== selection.path) throw new Error("请框住非空代码行");
        if (new TextEncoder().encode(selection.text).length > 4000) throw new Error("选区超过 4000 字节，请拆成较小的代码块");
        // The live editor mirrors drafts to the workspace. Check the actual file too.
        if (await options.readSource(path) !== saved) throw new Error("磁盘源码已变化，请重新打开文件再框选");
        const code = await codeAnchorFromSelection(selection);
        if (resolveCodeRange(saved, code).status !== "exact") throw new Error("源码已变化，请重新框选");
        const enclosing = resize ? codeFor(file, resize.id) : parent ? codeFor(file, parent.id) : undefined;
        if (precise && code.start === code.end && code.startColumn &&
            wholeIdentifierAt(saved.split(/\r?\n/)[code.start - 1], code.startColumn - 1, code.snippet)) {
          code.symbol = code.snippet;
        } else if (enclosing?.symbol && enclosing.path === code.path) {
          const owner = resolveCodeRange(saved, enclosing);
          if ((!precise || code.start!==code.end) && owner.status !== "stale" && (resize || (owner.start <= code.start && code.end <= owner.end))) {
            code.symbol = enclosing.symbol;
          }
        }
        if (pairing) {
          const line = saved.split(/\r?\n/)[code.start - 1];
          if (code.startColumn === 1 && code.endColumn === line.length + 1 && code.symbol !== code.snippet) {
            throw new Error("整行代码请用普通连线，变量只选一部分");
          }
          if (detail && (options.registry.value?.hash!==detail.hash || detail.theory.path!==options.context().paper)) {
            throw new Error("原文已变化，请重新选择符号");
          }
          const part=detail && insertDetail(file,detail.owner,detail.theory,detail.title,detail.quoteArea);
          const owner=part?.block.id ?? pairing;
          const result = pairParameter(part?.file ?? file, owner, code);
          return { file:result.file, target:{ side:"theory", id:owner }, linkId:result.link.id, from:"code",
            message:"已配对 " + code.snippet + " · 指向任一端查看对应位置" };
        }
        const crop = selection.crop ? {key:codeKey(code),value:selection.crop} : undefined;
        if (resize) {
          return { file: resizeCodeBlock(file, resize.id, code), crop, target: resize, message: translate ? "已移动代码块，关联保留" : "已调整代码块范围" };
        }
        const result = addCodeBlock(file, code, parent?.tone);
        return { file: result.file, crop, target: { side, id: result.block.id }, message: "已框选代码 · 从圆点拖到论文块即可连线" };
      }
      const path = options.context().paper;
      if (!path) throw new Error("请先打开论文或原理文档");
      if (resize && translate && scope.matches(".pdf-page")) {
        const bounds=scope.getBoundingClientRect();
        const digest=scope.closest<HTMLElement>(".pdf-reader")?.dataset.digest;
        if (!digest) throw new Error("论文还没有加载完成");
        const page=Number(scope.dataset.page)+1;
        const previous=pageArea(translate.box,bounds,page,digest);
        const moved=await relocatePaper(file,resize.id,previous,pageArea(rect,bounds,page,digest),async area=>{
          const current=scope.getBoundingClientRect();
          if (!scope.isConnected || Math.abs(current.top-bounds.top)>1 || Math.abs(current.width-bounds.width)>1) {
            throw new Error("视图已移动，请重新选择");
          }
          return (await paperSelection(scope,areaRect(area,current),path,true)).theory;
        });
        return {file:moved,target:resize,message:"已移动原文块，关联和子块保留"};
      }
      const { theory, label } = await paperSelection(scope, rect, path);
      if (resize) {
        theory.heading = file.regions.find(r=>r.id===resize.id)?.theory.heading ?? theory.heading;
        return { file: changePaperBlock(file, resize.id, { theory }), target: resize, message: "已调整原文块范围" };
      }
      const result = addPaperBlock(file, theory, label, parent?.id ?? null);
      return { file: result.file, target: { side, id: result.block.id }, message: parent ? "已添加子块" : "已框选原文 · 可继续框选代码" };
    }, multiple || !!staged.value.length, multiple);
  }
  function addDetail(owner: string, theory: TheoryRange, title: string, hash: string, quoteArea?: TheoryRange["area"]) {
    return edit(file => {
      if (options.registry.value?.hash !== hash || options.context().paper !== theory.path) {
        throw new Error("原文或关联已变化，请重新选择");
      }
      const result = insertDetail(file, owner, theory, title, quoteArea);
      return { file: result.file, target: { side: "theory", id: result.block.id },
        message: "已选「" + result.block.label + "」 · 配对变量，或关联代码块" };
    });
  }

  function startPair() {
    const face = selected.value;
    if (!face || busy.value) return;
    mode("draw");
    guided.value = true;
    staged.value = [{ side:face.side, id:face.id }];
  }
  function chooseEndpoint(face: BlockRef) {
    const first = staged.value[0];
    const next = { side:face.side, id:face.id };
    notify();
    if (!first || first.side === next.side) {
      staged.value = [next];
      return;
    }
    staged.value = [first, next];
    review.value = true;
  }
  function reselect() {
    review.value = false;
    if (guided.value) staged.value = staged.value.slice(0,1);
    notify();
  }
  function toggleSelection(face: BlockRef) {
    guided.value = false;
    if (!staged.value.length && from.value && !same(from.value, face)) staged.value.push(from.value);
    from.value = picked.value = null;
    pinned.value = false;
    wire.value = null;
    const index = staged.value.findIndex(f => same(f, face));
    if (index >= 0) staged.value.splice(index, 1);
    else staged.value.push({ id: face.id, side: face.side });
    notify();
  }
  function cancelSelection() {
    guided.value = false;
    staged.value = [];
    review.value = false;
    notify();
  }
  async function checkEndpoint(file: TheoryLinksFile, id: string, checked: Map<string, string>) {
    const code = codeFor(file, id);
    if (!code) throw new Error("找不到已选代码块，请重新选择");
    if (!checked.has(code.path)) checked.set(code.path, await options.readSource(code.path));
    if (resolveCodeRange(checked.get(code.path)!, code).status === "stale") {
      throw new Error("代码已变化，请核对 " + displaySource(code.path) + " L" + code.start);
    }
  }
  function confirmGroup(pairs: BlockPair[], pointer = false) {
    const origin = guided.value ? staged.value[0]?.side : undefined;
    return edit(async file => {
      const checked = new Map<string, string>();
      for (const { source } of pairs) await checkEndpoint(file, source, checked);
      const result = linkSelection(file, pairs);
      return { file: result.file, target: { side: "theory", id: result.links[0].regionId },
        linkId: result.links[0].id, from: pointer ? origin : undefined, message: origin ? "已连线" : `已建立 ${result.links.length} 条连线，可一次撤销` };
    });
  }
  function connect(a: BlockRef, b: BlockRef, drag = false) {
    return edit(async file => {
      await checkEndpoint(file, a.side === "code" ? a.id : b.id, new Map());
      const { link, file: next } = connectBlocks(file, a, b);
      return { file: next, target: { side: "theory", id: link.regionId }, linkId: link.id, from: drag ? a.side : undefined, message: "已连线" };
    });
  }
  function beginMove() {
    const key = wire.value;
    if (!key || busy.value) return;
    mode("wire");
    wire.value = key;
    moving.value = true;
  }
  function finishMove(face: BlockRef, direct?:string) {
    const key = direct ?? wire.value;
    if (!key || (!direct && !moving.value)) return;
    return edit(async file => {
      const result = moveWire(file, key, face);
      await checkEndpoint(file, face.side === "code" ? face.id : key, new Map());
      return {
        file: result.file, target: { side:"theory", id:result.link.regionId! }, linkId:key,
        message: "连线已改接，原来的块仍保留",
      };
    });
  }
  function disconnect(keepOnPaper = false) {
    const key = wire.value;
    if (key) return edit(file => {
      const id=file.links.find(link=>link.id===key)?.regionId;
      return { file:disconnectBlocks(file,key,keepOnPaper),target:id ? {side:"theory",id} : undefined,
        message:"已断开，两个块均保留" };
    });
  }
  function changeTitle(label: string) {
    const face = picked.value;
    if (face?.side !== "theory") return;
    return edit(file => ({ file: changePaperBlock(file, face.id, { label }), target: face, message: "已更新块名" }));
  }
  function color(tone: number) {
    const face = picked.value;
    if (!face) return;
    return edit(file => {
      const regionId = face.side === "theory" ? face.id : file.links.find(l => l.id === face.id)?.regionId;
      const next = regionId ? changePaperBlock(file, regionId, { color: tone }) : {
        ...file, codeBlocks: file.codeBlocks?.map(b => b.id === face.id ? { ...b, color: tone } : b),
      };
      return { file: next, target: face, message: "已更新块颜色" };
    });
  }
  function remove() {
    const face = picked.value;
    if (face) return edit(file => ({ file: removeBlock(file, face), message: "已移除块" }));
  }
  function selectWire(id: string) {
    reset();
    wire.value = id;
  }
  function pick(face:BlockRef) {
    reset();
    picked.value = {side:face.side, id:face.id};
  }
  function clickFace(face: BlockFace, multiple = false) {
    if (moving.value) {
      void finishMove(face);
      return;
    }
    if (guided.value && !multiple) {
      chooseEndpoint(face);
      return;
    }
    if (tool.value !== "read" && (multiple || staged.value.length)) {
      toggleSelection(face);
      return;
    }
    if (tool.value === "wire" && pending.value && pending.value.side !== face.side) {
      void connect(pending.value, face);
      return;
    }
    pick(face);
    if (tool.value === "wire") from.value = face;
    else if (tool.value === "read") options.jump(face);
  }
  function startMove(event:PointerEvent,face:BlockFace) {
    const pane=options.panes.value;
    if (!pane || event.button!==0 || !event.isPrimary || busy.value || gesture.value) return;
    const frame=Array.from(pane.querySelectorAll<HTMLElement>(".region-frame")).find(f=>
      f.dataset.frameKind===face.side && (f.dataset.linkId ?? f.dataset.regionId)===face.id);
    if (frame) startResize(event,frame,pane,true);
  }
  function startResize(event: PointerEvent, handle: Element, pane: HTMLElement, translate=false) {
    const frame = handle.closest<HTMLElement>(".region-frame");
    const file = options.registry.value?.file;
    const side = frame?.dataset.frameKind === "theory" ? "theory" : "code";
    const id = frame?.dataset.linkId ?? frame?.dataset.regionId;
    if (!frame || !file || !id) return;
    const region = side === "theory" ? file.regions.find(r => r.id === id) : undefined;
    const area = region?.theory.area;
    const code = side === "code" && codeFor(file, id);
    const isPdf = region?.theory.path.toLowerCase().endsWith(".pdf");
    const edge = handle.getAttribute("data-resize-edge");
    // Markdown corner padding stays local. Its top/bottom grips edit the text.
    if (!code && !isPdf && !edge && !translate) return;
    event.preventDefault();
    event.stopPropagation();
    if (busy.value) return;
    if (frame.classList.contains("is-clipped")) {
      notify("请先滚动到能看到整个块的位置再调整范围", true);
      return;
    }
    const scope = code ? pane.querySelector<HTMLElement>(".monaco-editor")
      : area ? pane.querySelector<HTMLElement>(`.pdf-page[data-page="${area.page - 1}"]`)
      : isPdf ? options.pageFor(id) : pane.querySelector<HTMLElement>(".doc-markdown");
    if (!scope) {
      notify("请在单页内选定范围再调整", true);
      return;
    }
    const bounds = scope.getBoundingClientRect();
    const box = area ? areaRect(area,bounds) : frame.getBoundingClientRect();
    const digest = scope.closest<HTMLElement>(".pdf-reader")?.dataset.digest;
    if (area && digest !== area.digest) {
      notify("论文版本已变化，请先核对原文位置",true);
      return;
    }
    const family = isPdf ? file.regions.filter(r => r.theory.area?.page === Number(scope.dataset.page)+1 &&
      r.theory.area.digest === digest && r.theory.path === options.context().paper) : [];
    const parent = family.find(r => r.id === region?.parentId)?.theory.area;
    const visibleParent = region?.parentId && isPdf ? faceFor({side:"theory",id:region.parentId}) : undefined;
    const offset = pane.getBoundingClientRect();
    const outer = parent ? areaRect(parent,bounds) : visibleParent ? {
      left:Math.max(bounds.left,visibleParent.rect.left+offset.left), top:Math.max(bounds.top,visibleParent.rect.top+offset.top),
      right:Math.min(bounds.right,visibleParent.rect.right+offset.left), bottom:Math.min(bounds.bottom,visibleParent.rect.bottom+offset.top),
    } : bounds;
    const inner = family.filter(r => r.parentId === id).reduce<Bounds | undefined>((union, child) => {
      const rect = areaRect(child.theory.area!,bounds);
      return union ? { left:Math.min(union.left,rect.left), right:Math.max(union.right,rect.right),
        top:Math.min(union.top,rect.top), bottom:Math.max(union.bottom,rect.bottom) } : rect;
    }, undefined);
    const east = edge ? edge !== "w" : handle.matches(".is-ne, .is-se");
    const north = edge ? edge === "n" : handle.matches(".is-nw, .is-ne");
    const cropped = !!code && frame.dataset.cropped==="true";
    const inline = !!code && frame.dataset.precise==="true";
    const dx = inline ? 3 : 0, dy = code ? 2 : 0;
    const start = {
      x: east ? box.left + dx : box.right - dx,
      y: north ? box.bottom - dy : box.top + dy,
    };
    const axis=inline ? "x" : !edge ? undefined : edge==="n" || edge==="s" ? "y" : "x";
    const precise=inline || cropped || (!!code && !translate && axis==="x");
    const anchor = { x: east ? box.right - dx : box.left + dx, y: north ? box.top + dy : box.bottom - dy };
    const origin = point(event);
    gesture.value = { origin, start, edge: translate ? undefined : {axis, anchor, outer, inner},
      translate:translate ? {box,outer,inline} : undefined, pos:translate?origin:anchor, pointer:event.pointerId,scope,
      chooseColumns:!!code && !translate && !edge && !inline && !cropped && !event.shiftKey,
      bounds, resize: { side, id }, tool: "draw", precise, didMove: false };
    pane.setPointerCapture(event.pointerId);
    notify();
  }

  function redirect(event: PointerEvent, pane:HTMLElement, id:string) {
    const file=options.registry.value?.file;
    const link=file?.links.find(l=>l.id===id);
    if (!file || !link?.regionId || link.review !== "confirmed" || link.role !== "implements") return;
    const paper = faceFor({side:"theory", id:link.regionId});
    // One visible code block may own multiple independent wires.
    const code = options.faces.value.find(face => {
      if (face.side !== "code") return false;
      const anchor = codeFor(file,face.id);
      return anchor && codeKey(anchor) === codeKey(link.code);
    });
    const left = pane.querySelector("#unified-theory-pane")?.getBoundingClientRect().right;
    const right = pane.querySelector("#unified-code-pane")?.getBoundingClientRect().left;
    if (!paper || !code || left == null || right == null) return;
    event.preventDefault();
    event.stopPropagation();
    if (busy.value) return;
    reset();
    const start = point(event);
    gesture.value = { pointer:event.pointerId, origin:start, start, pos:start, scope:pane, tool:"wire",
      bounds:pane.getBoundingClientRect(), precise:false, didMove:false, redirect:{id,paper,code,divide:(left+right)/2} };
    pane.setPointerCapture(event.pointerId);
  }

  function down(event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0 || gesture.value || !(event.target instanceof Element)) return;
    const target = event.target;
    const pane = options.panes.value;
    if (target.closest(".parameter-badge,.block-quick-actions")) return;
    const hitLine = target.closest(".wire-hit")?.getAttribute("data-link-id");
    if (pane && hitLine && tool.value === "wire" && !moving.value && !staged.value.length) {
      redirect(event,pane,wireAtPointer(event,hitLine));
      return;
    }
    if (parameter.value) {
      const scope = target.closest<HTMLElement>(".monaco-editor");
      if (!pane || !scope || target.closest(".scrollbar,button")) return;
      event.preventDefault();
      event.stopPropagation();
      if (busy.value) return;
      const start = point(event);
      gesture.value = { pointer:event.pointerId, origin:start, start, pos:start, scope,
        tool:"draw", bounds:scope.getBoundingClientRect(), precise:true, didMove:false };
      pane.setPointerCapture(event.pointerId);
      notify();
      return;
    }
    const handle = target.closest(".region-frame-handle, [data-resize-edge]");
    if (pane && handle) {
      startResize(event, handle, pane);
      return;
    }
    const tab = target.closest(".region-frame-tab");
    const block = tab?.closest<HTMLElement>(".region-frame")?.dataset;
    if (!tab && tool.value === "read") {
      if (!target.closest(".region-frame-handle,.wire-hit,.rail-wire")) reset();
      return;
    }
    if (!pane || (!tab && target.closest("button,input,select,textarea,[role=separator],.wire-hit,.scrollbar"))) return;
    const scope = tab ? pane : target.closest<HTMLElement>(".pdf-page,.doc-markdown,.monaco-editor");
    if (!scope) return;
    const start = point(event);
    const face = block ? faceFor({ side: block.frameKind as BlockRef["side"], id: (block.linkId ?? block.regionId)! })
      : hit(local(start, pane.getBoundingClientRect()));
    event.preventDefault();
    event.stopPropagation();
    if (busy.value) return;
    if (moving.value) {
      if (!face) return;
      // Moving an existing connection is a deliberate click. Suppress unrelated drags.
      gesture.value = { pointer:event.pointerId, origin:start, start, pos:start, scope, face,
        tool:"wire", bounds:scope.getBoundingClientRect(), precise:false, didMove:false };
      pane.setPointerCapture(event.pointerId);
      notify();
      return;
    }
    if (tool.value === "wire" && !face) {
      if (!staged.value.length && !pinned.value) reset();
      notify("请点选已有的块");
      return;
    }
    gesture.value = { pointer: event.pointerId, origin: start, start, pos: start, scope, face,
      multiple: event.ctrlKey || event.metaKey,
      tool: tab ? "wire" : tool.value, bounds: scope.getBoundingClientRect(), precise: event.altKey,
      chooseColumns:!event.shiftKey && !event.altKey && scope.matches(".monaco-editor"),didMove: false };
    pane.setPointerCapture(event.pointerId);
    notify();
  }
  function move(event: PointerEvent) {
    const g = gesture.value;
    if (parameter.value && !g && !busy.value && event.isPrimary) {
      const hit = event.target instanceof Element && event.target.closest(".monaco-editor")
        ? options.sourceWord(point(event)) : null;
      if (hit?.startLine !== word.value?.startLine || hit?.startColumn !== word.value?.startColumn) word.value = hit;
      return;
    }
    if (!g || event.pointerId !== g.pointer) return;
    event.preventDefault();
    event.stopPropagation();
    const pointer = point(event);
    if (g.chooseColumns) {
      const columns=Math.abs(pointer.x-g.origin.x)>=6;
      // Refining a small variable back through the threshold must never
      // widen a new selection to an entire line. Corner grips stay reversible.
      g.precise = g.edge ? columns : g.precise || columns;
    }
    if (g.redirect) g.face = pointer.x >= g.redirect.divide ? g.redirect.paper : g.redirect.code;
    if (g.edge) {
      const { axis, anchor, outer, inner } = g.edge;
      g.pos = resizePoint(g.start, anchor, g.origin, pointer, outer, axis, inner);
      g.didMove ||= Math.hypot(g.pos.x - anchor.x, g.pos.y - anchor.y) >= 3;
    } else {
      g.pos = pointer;
      // Wait for horizontal intent before ever previewing a whole line.
      const dx = g.pos.x - g.origin.x, dy = g.pos.y - g.origin.y;
      g.didMove ||= g.chooseColumns
        ? g.precise || (Math.abs(dy) >= 4 && Math.abs(dy) > Math.abs(dx))
        : Math.hypot(dx,dy) >= 4;
    }
  }
  function up(event: PointerEvent) {
    const g = gesture.value;
    if (!g || event.pointerId !== g.pointer) return;
    move(event);
    const rect = box.value;
    const { target,existing }=preview.value ?? {};
    const multiple=multipleDrop.value;
    const refused=refusedDrop.value;
    release();
    if (refused) {
      if (g.redirect) selectWire(g.redirect.id);
      notify(refused.reason);
      return;
    }
    if(existing && target && !g.redirect) {
      selectWire(existing);
      return;
    }
    if (g.redirect) {
      if (!g.didMove) selectWire(g.redirect.id);
      else if (target) void finishMove(target, g.redirect.id);
      else notify("未落在其他块上，保留原连线");
      return;
    }
    if (parameter.value && !g.didMove) {
      const selectedWord = options.sourceWord(g.origin);
      clearWord();
      if (!selectedWord) return notify("点在变量名上，或拖选一段表达式", true);
      void draw(g.scope, boxBetween(g.start,g.start,g.bounds), true, undefined, false, selectedWord);
      return;
    }
    if (moving.value && g.didMove) {
      notify("改接时请单击新的原文块或代码块");
      return;
    }
    if (!g.didMove) {
      if (g.resize) {
        reset();
        picked.value = g.resize;
      } else if (g.face) clickFace(g.face, g.multiple);
      else if (!staged.value.length) reset();
    } else if (rect) {
      const now = g.scope.getBoundingClientRect();
      if (!g.scope.isConnected || (["left","top","width","height"] as const).some(key =>
        Math.abs(now[key] - g.bounds[key]) > 1)) {
        notify("视图已移动，请重新框选", true);
        return;
      }
      void draw(g.scope, rect, g.precise, g.resize, g.multiple, undefined, g.translate);
    } else if (g.face && target) {
      if (guided.value && !multiple) {
        const start = staged.value[0];
        if (same(start, g.face)) chooseEndpoint(target);
        else if (same(start, target)) chooseEndpoint(g.face);
        else notify("请从已选起点拖线，或直接选择另一端");
      } else if (multiple) {
        for (const face of [g.face, target]) {
          if (!staged.value.some(f => same(f, face))) toggleSelection(face);
        }
      } else void connect(g.face, target, true);
    } else {
      if (!staged.value.length && !pinned.value) reset();
      notify("松开位置没有对应块，未连线");
    }
  }
  function cancel(event: PointerEvent) {
    if (gesture.value?.pointer === event.pointerId) release();
  }
  const interacting = computed(()=>!!gesture.value);
  function highlight(face: BlockRef) {
    return staged.value.some(f => same(f, face)) || same(face, picked.value) || same(face, preview.value?.target) || same(face, gesture.value?.face);
  }

  return { tool, busy, message, error, notify, selected, pending, wire, draftBox, preview, mode, reset, movingPaper, multipleDrop, refusedDrop,
    pinned, resizing, redirecting, interacting, startMove, parameter, pendingDetail, startParameter, clearWord, staged, group, review, guided, startPair, reselect, confirmGroup, cancelSelection, moving, beginMove,
    addDetail, selectWire, pick, clickFace, changeTitle, color, highlight, down, move, up, cancel, disconnect, remove };
}
