import type {Bridge,ImportedCall,ProjectSnapshot,ReviewPart} from "./types";
import {normalizedCodeRoots} from "./codeRoots";
import {extensionOf} from "./files";
import {folderFrom} from "./sourceFolders";

export type AnalysisBridge=Pick<Bridge,"inspectImplementation">&Partial<Pick<Bridge,
  "inspectMember"|"getOpenProject"|"getProjectTree"|"readProjectFile"|"readSnapshotText">>;
export interface EvidenceSources {
  files?:Map<string,string>;
  snapshot?:ProjectSnapshot;
  read?:(path:string)=>Promise<string>;
}
const identifier=/^[A-Za-z_][A-Za-z0-9_]{0,127}$/;
const inScope=(root:string,file:string)=>file.startsWith(root+"/")&&
  !/[\\:\x00-\x1f]/.test(file)&&file.split("/").every(part=>part&&!part.startsWith("."));

// Relative imports stay under their source root. A bare module can refer to a
// sibling or a top-level project module. Do not pick between two matches.
export function importPaths(path:string,call:ImportedCall,roots:string[],entries:Set<string>):string[]{
  const root=normalizedCodeRoots(roots).filter(r=>inScope(r,path)).sort((a,b)=>b.length-a.length)[0];
  if(!root||!identifier.test(call.member)||!call.module||call.module.length>256)return [];
  const parent=path.split("/").slice(0,-1);
  const module=call.module;
  const targets=new Set<string>();
  if(/^pyi?$/.test(extensionOf(path))){
    const dots=module.match(/^\.+/)?.[0].length??0;
    const fields=module.slice(dots).split(".");
    if(!fields.every(f=>identifier.test(f)))return [];
    const modulePath=fields.join("/");
    const starts:string[]=[];
    if(dots){
      if(parent.length-dots+1<root.split("/").length)return [];
      starts.push(parent.slice(0,parent.length-dots+1).join("/"));
    }else{
      starts.push(parent.join("/"),root);
      // Consider a package root one or more levels above the importing file.
      for(let i=root.split("/").length+1;i<parent.length;i++)
        if(parent[i]===fields[0])starts.push(parent.slice(0,i).join("/"));
    }
    for(const prefix of starts)for(const suffix of [".py","/__init__.py"]){
      const target=prefix+"/"+modulePath+suffix;
      if(inScope(root,target)&&entries.has(target))targets.add(target);
    }
  }else if(/^[A-Za-z0-9_./-]+\.(?:h|hpp|cuh)$/i.test(module)){
    const target=parent.join("/")+"/"+module;
    if(inScope(root,target)&&entries.has(target))targets.add(target);
  }
  return targets.size===1&& !targets.has(path)?[...targets]:[];
}

function visiblePart({references:_,...part}:ReviewPart){return part;}

// Keep raw dependency sources in this view only. Saved proofs contain line
// ranges and syntax hashes, never a duplicate of the entire project tree.
export async function expandDependencies(
  bridge:AnalysisBridge,path:string,base:ReviewPart[],depth:number,sources:EvidenceSources={},
){
  const parts:ReviewPart[]=base.map(visiblePart);
  // Never resolve imports from an external tree against unrelated project files.
  if(folderFrom(path))return parts;
  if(!depth||!bridge.inspectMember||!bridge.getOpenProject||!base.some(p=>p.references?.length))return parts;
  const project=await bridge.getOpenProject();
  if(!project)return parts;
  const snapshot=sources.snapshot;
  const tree=snapshot?undefined:await bridge.getProjectTree?.();
  if(!snapshot&&(!tree||tree.truncated))return parts;
  const entries=new Set(snapshot?Object.keys(snapshot.files):
    tree!.entries.filter(e=>e.kind==="file"&&(e.size??0)<=1048576).map(e=>e.path));
  const texts=new Map<string,string>();
  const examined=new Map<string,ReviewPart[]>();
  const queue=base.map(part=>({path,part}));
  let budget=8*1024*1024;
  const requireOpen=async()=>{
    if((await bridge.getOpenProject!())?.root!==project.root)throw new Error("项目已切换，请重新复核。");
  };
  const read=async(file:string)=>{
    if(texts.has(file))return texts.get(file)!;
    if(texts.size>=16)throw new Error("跨文件调用超过 16 份，请缩小范围。");
    await requireOpen();
    const text=snapshot?await bridge.readSnapshotText?.(project.root,snapshot.id,file):
      sources.read?await sources.read(file):(await bridge.readProjectFile?.(file))?.content;
    if(typeof text!=="string")throw new Error("无法读取依赖 "+file);
    budget-=new TextEncoder().encode(text).byteLength;
    if(budget<0)throw new Error("依赖文件总量超过 8 MiB。");
    texts.set(file,text);
    return text;
  };
  while(queue.length){
    const item=queue.shift()!;
    const level=item.part.level+1;
    if(level>depth)continue;
    const calls=new Map<string,ImportedCall[]>();
    for(const call of item.part.references??[]){
      const list=calls.get(call.local)??[];
      list.push(call);
      calls.set(call.local,list);
    }
    for(const references of calls.values()){
      const matches=new Map<string,{file:string;name:string;entries:ReviewPart[]}>();
      for(const call of references){
        for(const file of importPaths(item.path,call,project.codeRoots,entries)){
          if(file===path)continue;
          const key=file+"#"+call.member;
          const inspection=key+"@"+level;
          let target=examined.get(inspection);
          if(!target){
            if(examined.size>=64)throw new Error("跨文件调用过多，请缩小范围。");
            const text=await read(file);
            target=await bridge.inspectMember(extensionOf(file),text,call.member,depth-level);
            examined.set(inspection,target);
          }
          if(target.length)matches.set(key,{file,name:call.member,entries:target});
        }
      }
      if(matches.size!==1)continue;
      const match=[...matches.values()][0];
      const {file,name,entries:results}=match;
      sources.files?.set(file,texts.get(file)!);
      for(const source of results){
        const member=source.name||name;
        const label=file+" · "+member;
        const part={...source,name:label,path:file,member,level:level+source.level};
        const previous=parts.findIndex(p=>p.name===label);
        if(previous!==-1&&parts[previous].level<=part.level)continue;
        if(previous===-1)parts.push(visiblePart(part));else parts[previous]=visiblePart(part);
        if(parts.length>65)throw new Error("依赖数量过多，请缩小范围。");
        queue.push({path:file,part});
      }
    }
  }
  await requireOpen();
  return parts;
}
