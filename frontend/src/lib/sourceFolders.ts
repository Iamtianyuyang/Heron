import type { Bridge, ProjectFile, SourceFolder } from "./types";

// A link can remember a location but cannot authorize access to it. Only
// readResearchSource resolves these keys. Never add them to the project tree.
const prefix = ".heron-ref/";
const attachment = /^\.heron-ref\/([a-f0-9]{64})\/(.+)$/u;

export function folderFrom(key: string) {
  if (!key.startsWith(prefix) || key.length > 2140) return null;
  const match = attachment.exec(key);
  if (!match || match[0] !== key) return null;
  const parts = match[2].split("/");
  if (parts.length > 17 || parts.some(part => !part || part.startsWith(".") ||
      /[\\:\x00-\x1f<>|"?*]|[ .]$/.test(part))) return null;
  return { id:match[1], path:match[2] };
}

export function sourceKey(id:string, path:string) {
  const key = prefix + id + "/" + path;
  if (!folderFrom(key)) throw new Error("无法识别引用路径。");
  return key;
}

export function hasReference(key:string, folders?:SourceFolder[]) {
  const ref = folderFrom(key);
  return !!ref && !!folders?.some(folder => folder.id === ref.id && folder.available);
}

export function displaySource(key:string, folders:SourceFolder[] = []) {
  const ref = folderFrom(key);
  if (!ref) return key;
  const name = folders.find(f => f.id === ref.id)?.name;
  const label = !name ? "外部源码" : folders.filter(f => f.name === name).length > 1
    ? name + " · " + ref.id.slice(0,6) : name;
  return label + "/" + ref.path;
}

export async function readResearchSource(
  bridge: Pick<Bridge,"readSourceReference"|"readProjectFile">,
  root: string | undefined, key:string,
): Promise<ProjectFile> {
  if (!key.startsWith(prefix)) return bridge.readProjectFile(key);
  const ref = folderFrom(key);
  if (!ref || !root || !bridge.readSourceReference) {
    throw new Error("请在当前项目的「全部文件」中重新关联外部目录。");
  }
  const text = await bridge.readSourceReference(root,ref.id,ref.path,null);
  if (text.content === null) throw new Error("外部文件不可用。");
  return { path:key, content:text.content, referenceVersion:text.version };
}

// A single bounded preview from the first changed line to the last. There
// is no quadratic line alignment cost for long or generated source files.
export function changedRegion(before:string, after:string) {
  const a = before.replace(/\r\n?/g,"\n");
  const b = after.replace(/\r\n?/g,"\n");
  if (a === b) return null;
  let start = 0;
  let line = 1;
  for (let i=0; i<a.length && i<b.length && a[i]===b[i]; i++) {
    if (a[i] === "\n") { start = i+1; line++; }
  }
  let endA = a.length, endB = b.length;
  while (endA > start && endB > start) {
    const left = a.lastIndexOf("\n",endA-1) + 1;
    const right = b.lastIndexOf("\n",endB-1) + 1;
    if (left<start || right<start || a.slice(left,endA)!==b.slice(right,endB)) break;
    endA = Math.max(start,left-1);
    endB = Math.max(start,right-1);
  }
  const preview = (s:string,end:number) => s.slice(start,Math.min(end,start+4000));
  return { line, before:preview(a,endA), after:preview(b,endB), clipped:Math.max(endA,endB)-start>4000 };
}
