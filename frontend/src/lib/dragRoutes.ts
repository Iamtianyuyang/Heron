import { connectorPath, type PlannedPath, type RectLike } from "./connectorGeometry";
import type { BlockRef } from "./blockMap";

type Region = { id:string; parentId?:string|null };
type Face = { rect:RectLike; portY?:number };
type Paper = Face & {regionId:string};
type Code = Face & {linkId:string; precise?:boolean};

/** Resolve the family once when the gesture starts. Ignore malformed cycles. */
export function movingChildren(root:string, regions:readonly Region[]) {
  const children=new Map<string,string[]>();
  for (const {id,parentId} of regions) {
    if(!parentId)continue;
    const ids=children.get(parentId)??[];
    ids.push(id);
    children.set(parentId,ids);
  }
  const members=new Set([root]);
  for(const id of members) for(const child of children.get(id)??[])members.add(child);
  members.delete(root);
  return members;
}

/** Map all aliases of a single drawn endpoint to its visible representative.
 * Only links touching the gesture enter the per-frame calculation. */
export function dragRoutes(focus:BlockRef, family:ReadonlySet<string>, paths:readonly PlannedPath[],
  papers:readonly Paper[], codes:readonly Code[], links:ReadonlyMap<string,string[]>) {
  const paperById=new Map(papers.map(f=>[f.regionId,f]));
  const codeById=new Map<string,Code>();
  for(const f of codes) {
    codeById.set(f.linkId,f);
    for(const id of links.get(f.linkId)??[])codeById.set(id,f);
  }
  const updates=paths.flatMap((line,index)=>{
    const paper=paperById.get(line.regionId),code=codeById.get(line.id);
    if(!paper || !code)return [];
    const touches=focus.side==="code" ? focus.id===code.linkId
      : focus.id===paper.regionId || family.has(paper.regionId);
    return touches ? [{line,index,paper,code}] : [];
  });
  return (box:RectLike,dx:number,dy:number,left:number,right:number)=>{
    const result=paths.slice();
    for(const {line,index,paper,code} of updates){
      const movedChild=family.has(paper.regionId);
      const a=focus.side==="theory" && !movedChild ? box : paper.rect;
      const b=focus.side==="code" ? box : code.rect;
      const offset=movedChild ? dy : 0;
      const y=(a===box ? undefined : paper.portY) ?? (a.top+a.bottom)/2;
      const from={x:a.right+(movedChild?dx:0),y:y+offset,visible:true,side:null,
        inline:offset ? {top:a.top+offset,bottom:a.bottom+offset} : a};
      const to={x:b.left,y:(b===box ? undefined : code.portY) ?? (b.top+b.bottom)/2,
        visible:true,side:null,inline:code.precise ? b : undefined};
      result[index]={...line,d:connectorPath(from,to,left,right)};
    }
    return result;
  };
}
