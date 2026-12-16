import { regionTone, REGION_TONE_COUNT } from "./regionColors";
import { encloses } from "./blockDrawing";
import type { CodeAnchor, PageArea, TheoryLink, TheoryLinksFile, TheoryRegion, TheoryRange } from "./types";

export type BlockRef = { side: "theory" | "code"; id: string };
export type BlockTool = "read" | "draw" | "wire";

export interface BlockPair { paper: string; source: string }
export function selections(file: TheoryLinksFile, picked: BlockRef[]) {
  const paper = [];
  const source = [];
  const codes = new Set<string>();
  for (const face of picked) {
    if (face.side === "theory") {
      const region = file.regions.find(r => r.id === face.id && !r.muted);
      if (region) paper.push(region);
    } else {
      const code = codeFor(file, face.id);
      if (!code || codes.has(codeKey(code))) continue;
      codes.add(codeKey(code));
      const connected = file.links.filter(l => l.role === "implements" && codeKey(l.code) === codeKey(code));
      source.push({ id: face.id, code, existing: connected.map(l => l.regionId) });
    }
  }
  return { paper, source };
}

/** Build a single registry replacement. A bad endpoint rejects the entire edit. */
export function linkSelection(file: TheoryLinksFile, pairs: BlockPair[]) {
  let next = file;
  const links = [];
  for (const { paper, source } of pairs) {
    const result = connectBlocks(next, { side: "theory", id: paper }, { side: "code", id: source });
    links.push(result.link);
    next = result.file;
  }
  if (!links.length) throw new Error("请先选择要保存的配对");
  return { file: next, links };
}

function id(prefix: string) {
  return prefix + crypto.randomUUID().replaceAll("-", "");
}

/** Repeated snippets can have different owners, lines and even columns. */
export function codeKey(code: CodeAnchor): string {
  return JSON.stringify([code.path, code.start, code.end, code.startColumn ?? null,
    code.endColumn ?? null, code.hash]);
}

export function codeFor(file: TheoryLinksFile, key: string) {
  return file.codeBlocks?.find(b => b.id === key)?.code ?? file.links.find(l => l.id === key)?.code;
}

/** Use the least-used available swatch, keeping children distinct from their parent. */
export function nextTone(file: TheoryLinksFile, avoid?: number) {
  const counts = Array<number>(REGION_TONE_COUNT).fill(0);
  for (const r of file.regions) counts[regionTone(r.id, r.color)]++;
  for (const b of file.codeBlocks ?? []) counts[b.color]++;
  if (avoid != null) counts[avoid] = Infinity;
  return counts.indexOf(Math.min(...counts));
}

export function addPaperBlock(file: TheoryLinksFile, theory: TheoryRange, label: string, parentId: string | null) {
  const parent = file.regions.find(r => r.id === parentId && r.theory.path === theory.path);
  const now = new Date().toISOString();
  const block: TheoryRegion = {
    id: id("paper_"), parentId: parent?.id ?? null, theory, label,
    color: nextTone(file, parent && regionTone(parent.id, parent.color)),
    kind: "other", summary: "", source: "user", review: "confirmed", muted: false,
    createdAt: now, updatedAt: now,
  };
  const area = theory.area;
  const regions = file.regions.map(r => {
    const other = r.theory.area;
    if (!area || !other || r.parentId !== block.parentId || r.theory.path !== theory.path ||
        other.digest !== area.digest || other.page !== area.page || r.source !== "user" ||
        !encloses(area, other) || encloses(other, area)) return r;
    return { ...r, parentId: block.id };
  });
  return { block, file: { ...file, regions: [...regions, block] } };
}

export function addCodeBlock(file: TheoryLinksFile, code: CodeAnchor, parentTone?: number) {
  const blocks = file.codeBlocks ?? [];
  const duplicate = [...blocks, ...file.links].some(b => codeKey(b.code) === codeKey(code));
  if (duplicate) throw new Error("这里已有代码块，可以从边缘圆点拖出连线");
  const block = { id: id("code_"), color: nextTone(file, parentTone), code };
  return { block, file: { ...file, codeBlocks: [...blocks, block] } };
}

export function connectBlocks(file: TheoryLinksFile, a: BlockRef, b: BlockRef) {
  if (a.side === b.side) throw new Error("请选择另一侧的块");
  const regionId = a.side === "theory" ? a.id : b.id;
  const codeId = a.side === "code" ? a.id : b.id;
  const region = file.regions.find(r => r.id === regionId && !r.muted);
  const code = codeFor(file, codeId);
  if (!region || !code) throw new Error("块已经变化，请重新选择");
  const key = codeKey(code);
  if (file.links.some(l => l.regionId === regionId && codeKey(l.code) === key && l.role === "implements")) {
    throw new Error("这两个块已经连上了");
  }
  const now = new Date().toISOString();
  const link = {
    id: id("wire_"), regionId, role: "implements" as const,
    theory: { path: region.theory.path, heading: region.theory.heading, quote: region.theory.start },
    code, note: "", source: "user" as const, review: "confirmed" as const,
    muted: false, createdAt: now, updatedAt: now,
  };
  // Keep independently drawn endpoints stable, including their original color.
  return { link, file: { ...file, links: [...file.links, link] } };
}

/** Keep a code endpoint independent when the last wire goes away. */
export function disconnectBlocks(file: TheoryLinksFile, linkId: string, keepOnPaper = false): TheoryLinksFile {
  const link = file.links.find(item => item.id === linkId);
  const region = file.regions.find(r => r.id === link?.regionId);
  if (!link || !region) throw new Error("关联已变化，请重新选择");
  if (file.evidence?.some(item => item.linkId === linkId) || link.note.trim()) {
    if (!keepOnPaper) throw new Error("这条关联有笔记或证据，请在关联详情中先处理");
    const summary = link.note.trim() && link.note.trim() !== region.summary.trim()
      ? [region.summary, link.note].filter(Boolean).join("\n\n") : region.summary;
    if (new TextEncoder().encode(summary).length > 2000) {
      throw new Error("合并后笔记过长，请先整理原文笔记。关联已保留");
    }
    file = {
      ...file,
      regions: file.regions.map(r => r === region ? { ...r, summary, updatedAt:new Date().toISOString() } : r),
      evidence: file.evidence?.map(e => e.linkId === linkId ? {...e, linkId:null, regionId:region.id} : e),
    };
  }
  const links = file.links.filter(l => l !== link);
  const blocks = file.codeBlocks ?? [];
  const key = codeKey(link.code);
  if ([...links, ...blocks].some(b => codeKey(b.code) === key)) return { ...file, links };
  const standalone = { id: id("code_"), color: regionTone(region.id, region.color), code: link.code };
  return { ...file, links, codeBlocks: [...blocks, standalone] };
}

/** Pure validation shared by the live drop hint and the final registry write. */
export function planWireMove(file: TheoryLinksFile, key: string, replacement: BlockRef) {
  const reject = (hint:string, reason:string) => ({ allowed:false as const, hint, reason });
  const previous = file.links.find(item => item.id === key);
  if (!previous?.regionId || previous.review !== "confirmed" || previous.role !== "implements" || previous.muted) {
    return reject("无法改接", "请选择已确认的实现连线");
  }
  const regionId = replacement.side === "theory" ? replacement.id : previous.regionId;
  const code = replacement.side === "code" ? codeFor(file, replacement.id) : previous.code;
  if (!code) return reject("代码块已变化", "找不到要改接的代码块");
  const region = file.regions.find(r => r.id === regionId && !r.muted);
  if (!region) return reject("原文块已变化", "找不到要改接的原文块");
  const sameRegion = regionId === previous.regionId;
  const target = codeKey(code);
  if (sameRegion && target === codeKey(previous.code)) {
    return reject("当前端点", "这已经是当前端点，请选择另一个块");
  }
  if (file.links.some(l => l.role === "implements" && l.regionId === regionId && codeKey(l.code) === target)) {
    return reject("目标已有关联", "目标已有连线，原连线保持不变");
  }
  if (previous.note.trim() || file.evidence?.some(e => e.linkId === key)) {
    return reject(previous.note.trim() ? "请先处理备注" : "请先处理证据", "这条关联有笔记或证据，请在关联详情中先处理");
  }
  return { allowed:true as const, previous, region, regionId, code };
}

/** Replace one end in a single registry write. A detached source remains independently selectable. */
export function moveWire(file: TheoryLinksFile, key: string, replacement: BlockRef) {
  const action = planWireMove(file, key, replacement);
  if (!action.allowed) throw new Error(action.reason);
  const {previous, region, regionId, code} = action;
  const link: TheoryLink = {
    ...previous, regionId, code, source: "user", updatedAt: new Date().toISOString(),
    theory: replacement.side === "code" ? previous.theory :
      { path: region.theory.path, heading: region.theory.heading, quote: region.theory.start },
  };
  const next = replacement.side === "theory" ? file : disconnectBlocks(file,key);
  return { link, file:{ ...next, links:file.links.map(item => item.id === key ? link : item) } };
}

export function changePaperBlock(file: TheoryLinksFile, key: string, fields: { label?: string; color?: number; theory?: TheoryRange }) {
  const region = file.regions.find(r => r.id === key);
  if (!region) throw new Error("原文块已经变化，请重新选择");
  const label = (fields.label ?? region.label).trim();
  if (fields.label !== undefined && (!label || new TextEncoder().encode(label).length > 200)) {
    throw new Error("块名不能为空，最长 200 字节");
  }
  const area = fields.theory?.area;
  if (area) {
    for (const related of file.regions) {
      const box = related.theory.area;
      if (!box || box.page !== area.page || box.digest !== area.digest || related.theory.path !== region.theory.path) continue;
      if (related.id === region.parentId && !encloses(box, area, 1)) throw new Error("子块需要留在外框内");
      if (related.parentId === key && !encloses(area, box, 1)) throw new Error("外框需要包含所有子块");
    }
  }
  const block = { ...region, ...fields, label, updatedAt: new Date().toISOString() };
  return {
    ...file, regions: file.regions.map(r => r.id === key ? block : r),
    links: fields.theory ? file.links.map(link => link.regionId !== key ? link : {
      ...link, theory: { ...link.theory, quote: block.theory.start }, updatedAt: block.updatedAt,
    }) : file.links,
  };
}

/** Move the whole subtree in page units. All quotations, including links,
 * are rebuilt before any of the old anchors can be replaced. */
export async function relocatePaper(
  file:TheoryLinksFile, id:string, previous:PageArea, target:PageArea,
  capture:(area:PageArea)=>Promise<TheoryRange>,
):Promise<TheoryLinksFile> {
  const root=file.regions.find(r=>r.id===id);
  if (!root || previous.digest!==target.digest || previous.page!==target.page ||
      Math.abs(target.right-target.left-previous.right+previous.left)>1 ||
      Math.abs(target.bottom-target.top-previous.bottom+previous.top)>1) throw new Error("页面或范围已变化，请重新选择");
  const dx=target.left-previous.left;
  const dy=target.top-previous.top;
  if (!dx && !dy) throw new Error("已经在边界，位置未改变");
  const family=[root];
  const updates=new Map<string,TheoryRange>();
  const parent=file.regions.find(r=>r.id===root.parentId)?.theory.area;
  for (const member of family) {
    const old=member.theory.area ?? (member===root ? previous : undefined);
    if (!old || old.page!==previous.page || old.digest!==previous.digest ||
      member.theory.path!==root.theory.path || updates.has(member.id) || !encloses(previous,old,1)) {
      throw new Error("请先核对所有子块是否都在同一页的外框内");
    }
    const next={...old,left:old.left+dx,top:old.top+dy,right:old.right+dx,bottom:old.bottom+dy};
    if (next.left<0 || next.right>1_000_000 || next.top<0 || next.bottom>1_000_000 ||
        parent && !encloses(parent,next,1)) throw new Error("请将块留在原页和外框内");
    const theory=await capture(next);
    if (theory.path!==root.theory.path) throw new Error("原文已切换，请重新选择");
    updates.set(member.id,{...theory,area:next,heading:member.theory.heading});
    family.push(...file.regions.filter(r=>r.parentId===member.id));
  }
  const updatedAt=new Date().toISOString();
  return {
    ...file,
    regions:file.regions.map(r=>updates.has(r.id) ? {...r,theory:updates.get(r.id)!,updatedAt} : r),
    links:file.links.map(link=>{
      const theory=updates.get(link.regionId ?? "");
      return theory ? {...link,theory:{...link.theory,quote:theory.start},updatedAt} : link;
    }),
  };
}

/** An imported link may own the only copy of its anchor. Resize all references in one undo step. */
export function resizeCodeBlock(file: TheoryLinksFile, key: string, code: CodeAnchor): TheoryLinksFile {
  const original = codeFor(file, key);
  if (!original || code.path !== original.path) throw new Error("源码已变化，请重新选择");
  const oldKey = codeKey(original);
  const newKey = codeKey(code);
  if (oldKey !== newKey && [...(file.codeBlocks ?? []), ...file.links].some(b => codeKey(b.code) === newKey)) {
    throw new Error("目标位置已有代码块");
  }
  const updatedAt = new Date().toISOString();
  return {
    ...file,
    ...(file.codeBlocks && { codeBlocks: file.codeBlocks.map(b => codeKey(b.code) === oldKey ? { ...b, code } : b) }),
    links: file.links.map(l => codeKey(l.code) === oldKey ? { ...l, code, updatedAt } : l),
  };
}

export function removeBlock(file: TheoryLinksFile, target: BlockRef): TheoryLinksFile {
  if (target.side === "code") {
    const blocks = file.codeBlocks ?? [];
    const block = blocks.find(b => b.id === target.id);
    if (!block || file.links.some(l => codeKey(l.code) === codeKey(block.code))) {
      throw new Error("请先断开这个块的连线");
    }
    return { ...file, codeBlocks: blocks.filter(b => b.id !== target.id) };
  }
  const block = file.regions.find(r => r.id === target.id);
  if (!block || block.summary.trim() || file.evidence?.some(e => e.regionId === target.id)) {
    throw new Error("请在卡片详情中处理有笔记或证据的块");
  }
  if (file.links.some(l => l.regionId === target.id)) throw new Error("请先断开这个块的连线");
  return { ...file, regions: file.regions.filter(r => r !== block)
    .map(r => r.parentId === block.id ? { ...r, parentId: block.parentId } : r) };
}
