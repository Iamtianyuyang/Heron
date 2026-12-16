import { isCodePath } from "./codeRoots";
import { editableText } from "./projectText";
import type { ProjectEntry } from "./types";

function portable(name:string) {
  if (!name || name.startsWith(".") || /[. ]$/.test(name) || /[\\/%:*?"<>|\x00-\x1f]/.test(name)) return false;
  return !/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(name);
}

export function destinations(entries:ProjectEntry[], roots:string[], current?:string | null) {
  const dirs = entries.filter(e => e.kind === "dir" &&
    !/^(theory|experiments|papers)(\/|$)/i.test(e.path) && e.path.split("/").every(portable));
  const here = current?.includes("/") ? current.slice(0,current.lastIndexOf("/")) : undefined;
  const rank = (path:string) => path === here ? 0 : isCodePath(path,roots) ? 1 : !path ? 2 : 3;
  return [...new Set([...dirs.map(d => d.path),""])].sort((a,b) => rank(a) - rank(b) || a.localeCompare(b));
}

export function newSourcePath(dir:string, name:string, entries:ProjectEntry[], roots:string[]) {
  const file=name.trim();
  if (!destinations(entries,roots).includes(dir)) throw new Error("请从已有目录中选择位置。");
  if (!portable(file) || new TextEncoder().encode(file).length > 240) {
    throw new Error("请填写文件名，避开路径符号、隐藏文件名和保留名。");
  }
  const path=dir ? dir+"/"+file : file;
  if (!editableText(path) || file.toLowerCase()==="project.yaml") throw new Error("请使用可编辑的文本文件名，如 model.py。");
  if (entries.some(e => e.path.toLowerCase()===path.toLowerCase())) throw new Error("已有同名文件或目录，请换个名字。");
  return path;
}
