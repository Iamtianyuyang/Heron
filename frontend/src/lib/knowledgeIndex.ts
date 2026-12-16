import type {LocalModel} from "./knowledgeSelection";
import type {Bridge} from "./types";
import type {Choice} from "./knowledgeAccess";
import {digest,toBase64} from "./researchBytes";
import {localResearch} from "./researchStore";

export type Ranker={kind:"embedding"|"relevance";model:LocalModel}|{kind:"openai";session:string};
type Vectors={version:1; entries:Record<string,string>};
interface Ranking {
  root:string;
  location:string;
  cache:boolean;
  check:()=>Promise<void>;
  progress:(done:number,total:number)=>void;
}
export const vectorModel="text-embedding-3-small";
const utf8=new TextEncoder();
const invalid=()=>new Error("本次检索结果不完整，已保留关键词检索。");
const encode=(s:string)=>digest(utf8.encode(s).buffer);
const keyFor=(root:string,location:string,source:Ranker)=>[
  "embedding-index-v1",root,location,source.kind,source.kind==="openai"?vectorModel:source.model.digest,
];

export async function localAction<T>(api:Bridge,action:"inspect"|"write"|"relevance"|"vectors",model:LocalModel,input:string[]){
  if(!api.lookupResearch)throw new Error("请使用桌面应用。");
  const body=JSON.stringify({model:model.name,digest:model.digest,input});
  return JSON.parse(await api.lookupResearch("local-ai:"+action+":"+body,0)) as T;
}

export async function localRanker(api:Bridge,model:LocalModel):Promise<Ranker>{
  const info=await localAction<{embedding:boolean;completion:boolean}>(api,"inspect",model,[]);
  if(info.embedding===true)return {kind:"embedding",model};
  if(info.completion===true)return {kind:"relevance",model};
  throw new Error("所选模型不支持向量或文本排序。");
}

function normalized(raw:unknown){
  if(!Array.isArray(raw)||!raw.length||raw.length>16384||!raw.every(Number.isFinite))throw invalid();
  const magnitude=Math.sqrt(raw.reduce((n,x)=>n+x*x,0));
  if(!Number.isFinite(magnitude)||magnitude===0)throw invalid();
  return Float32Array.from(raw,n=>n/magnitude);
}
function score(query:Float32Array,value:Float32Array){
  if(query.length!==value.length)throw invalid();
  return value.reduce((n,v,i)=>n+v*query[i],0);
}
function restore(value:unknown){
  if(typeof value!=="string"||!value||value.length>90000)return;
  try{
    const bytes=Uint8Array.from(atob(value),c=>c.charCodeAt(0));
    return normalized(Array.from(new Float32Array(bytes.buffer)));
  }catch{return;}
}

export function cardText(row:Choice){
  return row.title+"\n"+row.text;
}
export function checkPool(query:string,rows:Choice[]){
  if(!query.trim()||query.length>240||!rows.length||rows.length>160)
    throw new Error("请输入检索词，并确认本项目已有 1 至 160 张可用卡片。");
  if(rows.some(r=>utf8.encode(cardText(r)).length>6400))
    throw new Error("有卡片超过 6,400 字节，请缩短后处理。");
}

// Only normalized float arrays and one-way content digests are eligible
// for the optional local index. Queries and raw material stay out of it.
async function byVector(api:Bridge,source:Ranker,query:string,items:string[],options:Ranking){
  const key=keyFor(options.root,options.location,source);
  const hashes=await Promise.all(items.map(encode));
  const cached=options.cache?await localResearch.get<Vectors>("study",key):undefined;
  const index=new Map<string,Float32Array>();
  const missing=new Map<string,string>();
  hashes.forEach((hash,i)=>{
    const v=cached?.version===1?restore(cached.entries?.[hash]):undefined;
    if(v)index.set(hash,v);
    else missing.set(hash,items[i]);
  });
  let vector:Float32Array|undefined;
  const queue=Array.from(missing);
  for(let i=0;i===0||i<queue.length;i+=8){
    const batch=queue.slice(i,i+8);
    const input=[...i?[]:[query],...batch.map(v=>v[1])];
    await options.check();
    let rows:unknown;
    if(source.kind==="openai"){
      if(!api.externalEmbeddings||!source.session)throw new Error("请先为当前项目选择服务凭据。");
      rows=JSON.parse(await api.externalEmbeddings(options.root,source.session,input));
    }else rows=await localAction(api,"vectors",source.model,input);
    if(!Array.isArray(rows)||rows.length!==input.length)throw invalid();
    const values=rows.map(normalized);
    if(!i)vector=values.shift();
    batch.forEach(([hash],j)=>index.set(hash,values[j]));
    options.progress(hashes.filter(h=>index.has(h)).length,items.length);
  }
  if(!vector)throw invalid();
  const scores=hashes.map(h=>score(vector!,index.get(h)!));
  await options.check();
  if(options.cache&&(!cached||missing.size||Object.keys(cached.entries??{}).length!==index.size)){
    const entries:Record<string,string>={};
    let size=0;
    for(const [hash,value] of index){
      if(size+value.byteLength>4*1024*1024)break;
      entries[hash]=toBase64(value.slice().buffer);
      size+=value.byteLength;
    }
    await localResearch.put("study",key,{version:1,entries});
  }
  return scores;
}

async function byText(api:Bridge,model:LocalModel,query:string,items:string[],options:Ranking){
  const scores:number[]=[];
  while(scores.length<items.length){
    const input=[query];
    for(let i=scores.length;i<items.length&&input.length<9;i++){
      const next=[...input,items[i]];
      if(utf8.encode(JSON.stringify(next)).length>16500)break;
      input.push(items[i]);
    }
    if(input.length===1)throw invalid();
    await options.check();
    const values=await localAction<number[]>(api,"relevance",model,input);
    if(!Array.isArray(values)||values.length!==input.length-1||
      !values.every(v=>Number.isFinite(v)&&v>=0&&v<=1))throw invalid();
    scores.push(...values);
    options.progress(scores.length,items.length);
  }
  return scores;
}
export async function rankMaterials(api:Bridge,source:Ranker,query:string,rows:Choice[],options:Ranking){
  checkPool(query,rows);
  const items=rows.map(cardText);
  const scores=source.kind==="relevance"?await byText(api,source.model,query,items,options):
    await byVector(api,source,query,items,options);
  await options.check();
  return rows.map((row,i)=>({...row,score:scores[i]})).sort((a,b)=>b.score-a.score);
}

