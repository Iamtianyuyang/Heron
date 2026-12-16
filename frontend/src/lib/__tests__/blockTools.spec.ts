import {expect,it} from "vitest";
import { moveBox, connectionsByBlock, nearestBadge } from "../blockTools";
import { addCodeBlock, addPaperBlock, connectBlocks } from "../blockMap";
import type { TheoryLinksFile } from "../types";

it("translates a box without changing width or height and never leaves its parent",()=>{
  const r={left:20,right:80,top:25,bottom:45};
  const parent={left:2,right:94,top:0,bottom:60};
  expect(moveBox(r,20,-55,parent)).toMatchObject({left:34,right:94,top:0,bottom:20,width:60,height:20});
  expect(moveBox(r,-2.5,8,parent)).toMatchObject({left:17.5,right:77.5,top:33,bottom:53});
});

it("looks up connections by shared endpoint across papers and ignores muted wires",()=>{
  const empty:TheoryLinksFile={schema:4,regions:[],links:[]};
  const q={text:"a",hash:"x",prefix:"",suffix:"",ordinal:1};
  const a=addPaperBlock(empty,{path:"a.pdf",heading:[],start:q,end:q},"A",null);
  const b=addPaperBlock(a.file,{path:"b.pdf",heading:[],start:q,end:q},"B",null);
  const c=addCodeBlock(b.file,{path:"x.py",start:1,end:1,symbol:null,snippet:"test",language:null,hash:"test"});
  const first=connectBlocks(c.file,{side:"theory",id:a.block.id},{side:"code",id:c.block.id});
  const second=connectBlocks(first.file,{side:"code",id:first.link.id},{side:"theory",id:b.block.id});
  const index=connectionsByBlock(second.file);
  for (const id of [first.link.id,second.link.id,c.block.id]){
    expect(index.get(id)).toEqual([first.link.id,second.link.id]);
  }
  expect(index.get(b.block.id)).toEqual([second.link.id]);
  second.link.muted=true;
  expect(connectionsByBlock(second.file).get(c.block.id)).toEqual([first.link.id]);
});

it("puts the number beside its occurrence, evades text and keeps within the viewport",()=>{
  const word={left:105,top:40,right:159,bottom:57};
  const view={left:70,top:0,right:182,bottom:100};
  const position=nearestBadge(word,view,(b)=>b.right>147 || b.bottom>39,16);
  expect(position).toBeDefined();
  expect(position!.x).toBeGreaterThan(104);
  expect(position!.y).toBeLessThan(34);
  expect(position!.y).toBeGreaterThan(15);
  expect(nearestBadge(word,view,()=>true,16)).toBeUndefined();
});
