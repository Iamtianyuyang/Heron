import {expect,it} from "vitest";
import {dragRoutes, movingChildren} from "../dragRoutes";
import {connectorPath} from "../connectorGeometry";

const rect=(left:number,top:number)=>({left,top,right:left+60,bottom:top+40,width:60,height:40});
const paper=[{regionId:"p",rect:rect(20,60)},{regionId:"sub",rect:rect(20,110)}];
const code=[{linkId:"one",rect:rect(270,80)},{linkId:"three",rect:rect(270,180)}];
const line=(id:string,regionId:string)=>({id,regionId,d:"original",tone:0,codePath:"code/a.py",start:1,end:2,active:false});
const paths=[line("one","p"),line("two","sub"),line("three","other")];
const aliases=new Map([["one",["one","two"]]]);
const anchor=(x:number,y:number)=>({x,y,visible:true,side:null});

it("updates both wires to the shared endpoint and keeps unrelated paths by identity",()=>{
  const draw=dragRoutes({side:"code",id:"one"},new Set(),paths,paper,code,aliases);
  const next=draw(rect(280,180),0,0,232,256);
  expect(next[0].d).toBe(connectorPath(anchor(80,80),anchor(280,200),232,256));
  expect(next[1].d).toBe(connectorPath(anchor(80,130),anchor(280,200),232,256));
  expect(next[2]).toBe(paths[2]);
  expect(paths[0].d).toBe("original");
});

it("moves a family only on translation, even with a bad parent cycle",()=>{
  const root={side:"theory" as const,id:"p"};
  const family=movingChildren(root.id,[{id:"sub",parentId:"p"},{id:"deep",parentId:"sub"},{id:"p",parentId:"deep"},{id:"other"}]);
  expect([...family]).toEqual(["sub","deep"]);
  const draw=dragRoutes(root,family,paths,paper,code,aliases);
  const next=draw(rect(44,70),24,10,232,256);
  expect(next[1].d).toBe(connectorPath(anchor(104,140),anchor(270,100),232,256));
  const resize=dragRoutes(root,new Set(),paths,paper,code,aliases);
  expect(resize(rect(44,70),0,0,232,256)[1]).toBe(paths[1]);
});
