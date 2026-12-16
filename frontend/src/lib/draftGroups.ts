// This module is also imported by the Node stdio server. Keep it free of
// desktop APIs. Dependencies are link IDs, never user-supplied filesystem paths.
export interface DraftPart {
  title:string;
  links:string[];
  requires:string[];
}
type Edit={file:string;linkId:string};
export interface DraftUnit {files:string[];titles:string[];links:string[]}
const reject=()=>new Error("修改分组须覆盖每一处修改且不重复，依赖只能指向本次修改中的关联。");
const unique=<T>(items:T[])=>[...new Set(items)];
export function planDraft(edits:Edit[],parts?:DraftPart[]):DraftUnit[]{
  const files=unique(edits.map(e=>e.file));
  const ids=edits.map(e=>e.linkId);
  if(!parts)return [{files,titles:[],links:ids}];
  if(!Array.isArray(parts)||!parts.length||parts.length>12||unique(ids).length!==ids.length)throw reject();
  const owner=new Map<string,number>();
  for(const [i,p] of parts.entries()){
    if(!p||typeof p.title!=="string"||!p.title.trim()||p.title.length>256||
      !Array.isArray(p.links)||!p.links.length||!Array.isArray(p.requires)||p.requires.length>12||
      unique(p.requires).length!==p.requires.length)throw reject();
    for(const id of p.links){
      if(!ids.includes(id)||owner.has(id))throw reject();
      owner.set(id,i);
    }
  }
  if(owner.size!==ids.length)throw reject();
  // Unite every declared dependency and every shared file. A cycle is an
  // indivisible set. The order of the edits has no effect on membership.
  const component=parts.map((_,i)=>i);
  function unite(a:number,b:number){
    const from=component[b],to=component[a];
    if(from!==to)component.forEach((c,i)=>{if(c===from)component[i]=to;});
  }
  for(const [i,p] of parts.entries())for(const id of p.requires){
    const j=owner.get(id);
    if(j===undefined||i===j)throw reject();
    unite(i,j);
  }
  const paths=new Map<string,number>();
  for(const edit of edits){
    const file=edit.file.toLowerCase();
    const i=owner.get(edit.linkId)!;
    if(paths.has(file))unite(paths.get(file)!,i);
    paths.set(file,i);
  }
  return unique(component).map(id=>{
    const members=edits.filter(e=>component[owner.get(e.linkId)!]===id);
    return {files:unique(members.map(e=>e.file)),links:members.map(e=>e.linkId),
      titles:parts.filter((_,i)=>component[i]===id).map(p=>p.title)};
  });
}

export function selectedParts(edits:Edit[],parts:DraftPart[]|undefined,paths:string[]){
  const units=planDraft(edits,parts);
  if(!parts)return undefined;
  for(const unit of units){
    const size=unit.files.filter(file=>paths.includes(file)).length;
    if(size&&size!==unit.files.length)throw new Error("有关联依赖的文件必须一起处理。");
  }
  const links=new Set(edits.filter(e=>paths.includes(e.file)).map(e=>e.linkId));
  return parts.filter(p=>links.has(p.links[0])).map(p=>({
    title:p.title,links:[...p.links],requires:[...p.requires]
  }));
}
