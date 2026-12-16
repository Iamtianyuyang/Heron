import {expect,it} from "vitest";
import {addPaperBlock} from "../blockMap";
import {atPoint, detailFromPointer, detailParent, insertDetail, spanOf, type Glyph} from "../blockDetail";
import type {PageArea,TheoryRange,TheoryLinksFile} from "../types";

const root:PageArea={page:4, digest:"ab".repeat(32), left:12000,right:14000,top:11000,bottom:11500};
const x={...root,left:12100,right:12300,top:11010,bottom:11300};
const t={...root,left:12290,right:12380,top:11210,bottom:11400};
const glyphs:Glyph[]=[{box:x,value:"x"},{box:t,value:"T"}];
const quote={text:"",ordinal:1,prefix:"",suffix:"",hash:"sha256:geom"};
const paper=(area:PageArea):TheoryRange=>({path:"papers/ddpm.pdf",heading:[],area,start:quote,end:quote});
const blank:TheoryLinksFile={schema:4,regions:[],links:[],evidence:[]};

it("maps scaled pointer coordinates back onto just the original PDF rectangle",()=>{
  const bounds={left:40,top:70,right:440,bottom:170};
  expect(atPoint(root,bounds,{x:230,y:140})).toEqual({x:12950,y:11350});
  expect(atPoint(root,bounds,{x:-2,y:199})).toEqual({x:12000,y:11500});
});
it("targets the smaller overlapping subscript, supports either drag direction and empty scans",()=>{
  const shared={x:12295,y:11243};
  expect(detailFromPointer(root,shared,shared,glyphs,true)).toEqual(t);
  expect(detailFromPointer(root,shared,shared,[],true)).toBeUndefined();
  const left={x:12180,y:11142},right={x:12360,y:11388};
  expect(detailFromPointer(root,right,left,glyphs,false)).toEqual(spanOf(glyphs));
  expect(detailFromPointer(root,left,right,[],false)).toMatchObject({left:12180,right:12360,top:11142,bottom:11388});
});
it("puts a new subscript under its expression, avoiding duplicate and stale page locations",()=>{
  const parent=addPaperBlock(blank,paper(root),"算法",null);
  const child=insertDetail(parent.file,parent.block.id,paper(spanOf(glyphs)!),"初始状态");
  const detail=insertDetail(child.file,parent.block.id,paper(t),"时间步");
  expect(detail.block.parentId).toEqual(child.block.id);
  expect(detail.block.color).not.toEqual(child.block.color);
  expect(detail.file.links).toBe(parent.file.links);
  expect(()=>detailParent(detail.file.regions,parent.block.id,t)).toThrow("已有");
  for(const changed of [{digest:"cc".repeat(32)},{page:7},{left:5500}]){
    expect(()=>detailParent(child.file.regions,parent.block.id,{...t,...changed})).toThrow("变化");
  }
  expect(()=>detailParent(parent.file.regions,parent.block.id,root)).toThrow("一部分");
});
it("uses measured quote bounds only to validate a new detail",()=>{
  const stored={...paper(root),area:undefined};
  const prior=addPaperBlock(blank,stored,"训练样本",null);
  const detail=insertDetail(prior.file,prior.block.id,paper(t),"时间步",root);
  expect(detail.block.parentId).toBe(prior.block.id);
  expect(detail.file.regions[0]).toBe(prior.block);
  expect(detail.file.regions[0].theory.area).toBeUndefined();
  expect(()=>insertDetail(prior.file,prior.block.id,paper(t),"错页",{...root,page:3})).toThrow("变化");
  const drawn=addPaperBlock(blank,paper(root),"固定框",null);
  const outside={...root,left:11100};
  expect(()=>insertDetail(drawn.file,drawn.block.id,paper(outside),"越界",{...root,left:10000})).toThrow("变化");
});

it("requires explicit choice of one of two intersecting parents",()=>{
  const a=addPaperBlock(blank,paper(root),"公式",null);
  const b=addPaperBlock(a.file,paper({...root,right:13200}),"横",a.block.id);
  const c=addPaperBlock(b.file,paper({...root,left:12135,top:11005}),"纵",a.block.id);
  expect(()=>detailParent(c.file.regions,a.block.id,t)).toThrow("重叠");
  expect(detailParent(c.file.regions,b.block.id,t)).toBe(b.block.id);
});

