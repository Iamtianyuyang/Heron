import type {Bridge, ProjectInfo, ProjectSnapshot, TheoryLinksView} from "./types";
import {digest} from "./researchStore";
import {revision, type Revision} from "./researchHistory";
import {isCodePath} from "./codeRoots";
import {isTheoryReadable,extensionOf} from "./files";
import {editableText} from "./projectText";

export const snapshotHash=(text:string)=>digest(new TextEncoder().encode(text).buffer);
export async function freezeProject(
  bridge:Bridge,project:ProjectInfo,view:TheoryLinksView,
  expected:Record<string,string>,hasDraft:(path:string)=>boolean,
) {
  if (!bridge.captureProjectSnapshot) throw new Error("当前版本无法保存项目快照。");
  const result=await bridge.captureProjectSnapshot(project.root,false);
  const unsaved=Object.keys(result.files).find(hasDraft);
  if (unsaved) throw new Error(unsaved+" 还有草稿，请保存后再创建项目快照。");
  if ((result.files[view.path]??"")!==(view.exists?view.hash.replace(/^sha256:/,""):""))
    throw new Error("关联已在磁盘上变化，请重新打开研究面板核对。");
  for (const [file,text] of Object.entries(expected)) {
    if (await snapshotHash(text)!==result.files[file])
      throw new Error(file+" 与刚才核对的内容不一致，请重读文件。");
  }
  return result;
}

// A project may use a broad source root. Paper files, user notes, registry
// and settings are always outside the default source-only rollback.
function rollbackCode(project:ProjectInfo,path:string) {
  return isCodePath(path,project.codeRoots) && editableText(path) && !isTheoryReadable(path) &&
    !/^(theory|papers|docs|notes)\//i.test(path) &&
    /^(pyi?|c|cc|cpp|cxx|h|hpp|cu|cuh|go|rs|tsx?|jsx?|css|html|sql|sh|ps1|bat)$/.test(extensionOf(path));
}
export function compareFiles(project:ProjectInfo,base:ProjectSnapshot,current:ProjectSnapshot){
  const paths=new Set([...Object.keys(base.files),...Object.keys(current.files)]);
  const result=[];
  for (const path of paths) {
    const before=Object.hasOwn(base.files,path)?base.files[path]:undefined;
    const after=Object.hasOwn(current.files,path)?current.files[path]:undefined;
    if (before===after) continue;
    const kind=!after?"仅在快照中":!before?"后来新增":"已变化";
    result.push({path,kind,eligible:!!before && !!after && rollbackCode(project,path)});
  }
  return result.sort((a,b)=> Number(b.eligible)-Number(a.eligible)||a.path.localeCompare(b.path));
}
export async function snapshotPair(bridge:Bridge,project:ProjectInfo,base:ProjectSnapshot,current:ProjectSnapshot,path:string){
  if (!bridge.readSnapshotText || !editableText(path) || !Object.hasOwn(base.files,path) || !Object.hasOwn(current.files,path))
    throw new Error("当前文件不支持差异预览。");
  const [after,disk]=await Promise.all([bridge.readSnapshotText(project.root,base.id,path),bridge.readProjectFile(path)]);
  if (await snapshotHash(disk.content)!==current.files[path] || await snapshotHash(after)!==base.files[path])
    throw new Error(path+" 已变化，请重新核对磁盘。");
  return {before:disk.content,after};
}
export async function prepareRollback(
  bridge:Bridge,project:ProjectInfo,base:ProjectSnapshot,current:ProjectSnapshot,
  paths:string[],hasDraft:(path:string)=>boolean,
) {
  const allowed=new Set(compareFiles(project,base,current).filter(r=>r.eligible).map(r=>r.path));
  const selected=[...paths];
  if (!selected.length || new Set(selected).size!==selected.length ||
      selected.some(p=>!allowed.has(p)||hasDraft(p))) throw new Error("只能选择已保存且仍在项目中的源码。");
  const id=crypto.randomUUID();
  const rows:Revision[]=[];
  for (const path of selected) {
    const {before,after}=await snapshotPair(bridge,project,base,current,path);
    const row=revision(project,path,before,after,"",1,"restore");
    row.reason="从项目快照 "+base.id.slice(0,10)+" 回退源码";
    row.group={id,files:selected,links:[],deferred:[]};
    rows.push(row);
  }
  return rows;
}
