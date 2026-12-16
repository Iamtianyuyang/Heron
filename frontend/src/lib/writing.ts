import { digest } from "./researchStore";
import { blockMarkers,readReferences } from "./writingFormat";
import type { Bridge } from "./types";
import { writeAssets,type Figures,type Figure } from "./writingAssets";
import { writeProjectText } from "./projectText";

export interface Reference {
  type: "card" | "quote" | "source" | "history" | "selection" | "diff";
  id: string;
  title: string;
  text: string;
  path: string;
  version: string;
  excerpt?: import("./writingLocation").Excerpt;
}
export type Policy = "review" | "pin" | "sync";
export interface Block { id: string; text: string; ref?: Reference; policy: Policy;figure?:Figure }
export function paragraph(text = "", ref?: Reference): Block {
  return { id: crypto.randomUUID(), text, ref, policy: "review" };
}
export function asMarkdown(blocks: Block[], clean = false) {
  return blocks.map(b => (clean ? "" : "<!-- heron:block " + b.id + " -->\n") + b.text).join("\n\n") + "\n";
}
export function parseBlocks(text: string, refs: Block[]) {
  text = text.replace(/^<!-- heron:refs [0-9a-f]{64} -->\r?\n/,"");
  const matches = blockMarkers(text);
  if(matches.length>10000)throw new Error("请将超长文档分篇保存。");
  if (!matches.length) {
    if (refs.some(b => b.ref)) throw new Error("引用标记缺失，请检查 Markdown 源码。");
    return [paragraph(text)];
  }
  const ids = new Set(matches.map(m => m[1]));
  if (ids.size !== matches.length || refs.some(b => b.ref && !ids.has(b.id)))
    throw new Error("引用标记重复或缺失，请恢复标记或先解除引用。");
  const result: Block[] = [];
  const byId=new Map(refs.map(b=>[b.id,b]));
  if (matches[0].index) result.push(paragraph(text.slice(0,matches[0].index).replace(/\r?\n\r?\n$/, "")));
  matches.forEach((m,i) => {
    const previous = byId.get(m[1]);
    const body = text.slice(m.index! + m[0].length,matches[i+1]?.index ?? text.length);
    const content = body.replace(i+1 < matches.length ? /\r?\n\r?\n$/ : /\r?\n$/, "");
    result.push({ ...(previous ?? paragraph()), id:m[1],text:content });
  });
  return result;
}
export function updateSource(block: Block, latest?: Reference) {
  if (!latest || !block.ref || block.ref.type !== latest.type || block.ref.id !== latest.id ||
      block.ref.path !== latest.path || block.policy === "pin" || block.ref.text === latest.text) return "keep";
  return block.policy === "sync" && block.text === block.ref.text ? "sync" : "review";
}
export function draftPath(title: string) {
  const name = title.trim().replace(/\.md$/i,"").trim();
  if (!name || name.startsWith(".") || name.endsWith(".") || /[\\/:*?"<>|\x00-\x1f]/.test(name) ||
    new TextEncoder().encode(name).length > 128) throw new Error("请填写简短标题，避开路径符号。");
  return "theory/" + name + ".md";
}
export function citationPath(path: string, text: string) {
  const hash = /^<!-- heron:refs ([0-9a-f]{64}) -->/.exec(text)?.[1];
  if (!hash) throw new Error("无法识别引用信息。");
  return path + "." + hash.slice(0,20) + ".refs.json";
}

// Publish the Markdown last. Sidecars are immutable and addressed by a
// specific text version, so an interrupted save can't corrupt old references.
export async function saveWriting(bridge: Bridge, root: string, path: string, base: string | null, blocks: Block[],assets:Figures={}) {
  const refs = JSON.stringify({version:1,blocks:blocks.map(({id,ref,policy,figure}) => ({id,ref,policy,figure}))},null,2);
  const hash = await digest(new TextEncoder().encode(refs).buffer);
  const text = "<!-- heron:refs " + hash + " -->\n" + asMarkdown(blocks);
  const sidecar = citationPath(path,text);
  if (new TextEncoder().encode(text).length>2*1024*1024||new TextEncoder().encode(refs).length>2*1024*1024)
    throw new Error("正文或引用超过 2 MiB，请拆分为多份文档。");
  readReferences(refs);
  const markers=blockMarkers(text);
  if(markers.length!==blocks.length||markers.some((m,i)=>m[1]!==blocks[i].id)){
    throw new Error("请检查未闭合的代码围栏或重复的段落标记。");
  }
  await writeAssets(bridge,root,text,assets);
  try { await writeProjectText(bridge,root,sidecar,null,refs); }
  catch (error) {
    const existing = await bridge.readProjectFile(sidecar).catch(() => undefined);
    if (existing?.content !== refs) throw error;
  }
  await writeProjectText(bridge,root,path,base,text);
  return text;
}
