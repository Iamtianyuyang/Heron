// Shared between the desktop and the local Node stdio process. Only public
// material enters the pairing receipt. Private keys live in process memory.
import type {Peer} from "./mcpGrants";

export type Method="keyword"|"related"|"semantic";
export interface Query {
  id:string;
  text:string;
  method:Method;
  /** Present only for a manual, project-bound dictionary query. */
  regionId?:string;
  expires:number;
}
export interface AccessEvent {
  seq:number;
  time:number;
  tool:string;
  paths:string[];
}
// A job is an explicit one-way grant of the displayed prompt to the
// paired process. Replies are inert data. No session can issue write grants.
export interface DeskJob {
  id:string;
  prompt:string;
  expires:number;
  paper?:string;
  regionId?:string;
}
export interface JobProgress {
  id:string;
  stage:"queued"|"reading"|"returned";
  pages:number;
  complete:number;
  empty:number;
  page:number;
  result?:unknown;
}
export function jobValid(j:DeskJob,now=Date.now()){
  return !!j&&/^[a-f0-9-]{36}$/.test(j.id)&&typeof j.prompt==="string"&&!!j.prompt.trim()&&
    j.prompt.length<=32768&&Number.isSafeInteger(j.expires)&&j.expires>now&&j.expires-now<=30*60000&&
    (j.paper===undefined||typeof j.paper==="string"&&j.paper.length<=1024)&&
    (j.regionId===undefined||typeof j.regionId==="string"&&j.regionId.length<=256)&&
    codec.encode(JSON.stringify(j)).byteLength<=60*1024;
}
export interface Snapshot {
  acceptsJobs?:boolean;
  job?:JobProgress;
  sequence:number;
  time:number;
  request?:Query;
  audit:AccessEvent[];
}
export interface Receipt {
  format:"heron-channel-v1";
  peer:Peer;
  exchange:string;
}
export interface Material { title:string; text:string }
export type Answer = {job?:DeskJob;serial?:number;sent?:number}&(
  | {kind:"connect"|"heartbeat"|"disconnect"}
  | {kind:"decline";id:string}
  | {kind:"share";id:string;rows:Material[]});
type Direction="request"|"response";
const codec=new TextEncoder();
const utf8=new TextDecoder("utf-8",{fatal:true});
const curve={name:"ECDH",namedCurve:"P-256"};
const limit=192*1024;
const invalid=()=>new Error("无法核对 MCP 连接，请检查凭据。");

function encode(value:Uint8Array){
  let out="";
  for(let i=0;i<value.length;i+=8192)out+=String.fromCharCode(...value.subarray(i,i+8192));
  return btoa(out);
}
function decode(value:string,max=limit){
  if(typeof value!=="string"||value.length>max||!value)throw invalid();
  return Uint8Array.from(atob(value),c=>c.charCodeAt(0));
}
export function packOffer(envelope:unknown){
  return "."+encode(codec.encode(JSON.stringify(envelope)));
}

export async function exchangeKeys(){
  const keys=await crypto.subtle.generateKey(curve,false,["deriveBits"]);
  const exchange=encode(new Uint8Array(await crypto.subtle.exportKey("raw",keys.publicKey)));
  return {exchange,key:keys.privateKey};
}
export async function channelId(receipt:Receipt){
  if(receipt.format!=="heron-channel-v1"||decode(receipt.exchange,128).length!==65)throw invalid();
  const {project,session,fingerprint}=receipt.peer;
  const hash=await crypto.subtle.digest("SHA-256",codec.encode(JSON.stringify(
    [receipt.format,project,session,fingerprint,receipt.exchange]
  )));
  return Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,"0")).join("");
}

export async function verifyOffer(receipt:Receipt,input:string,now=Date.now()){
  if(!input.startsWith("."))throw invalid();
  const envelope=JSON.parse(utf8.decode(decode(input.slice(1),8192)));
  const {peer}=receipt;
  const algorithm={name:"ECDSA",namedCurve:"P-256"};
  const key=await crypto.subtle.importKey("spki",decode(peer.key,256),algorithm,false,["verify"]);
  if(envelope?.format!=="heron-signed-v1"||typeof envelope.payload!=="string"||
    !await crypto.subtle.verify({name:"ECDSA",hash:"SHA-256"},key,
      decode(envelope.signature,256),codec.encode(envelope.payload)))throw invalid();
  const data=JSON.parse(envelope.payload);
  if(data.project!==peer.project||data.session!==peer.session||data.challenge!==await channelId(receipt)||
    data.packet?.format!=="heron-offer-v1"||!Number.isSafeInteger(data.issued)||
    data.issued>now||now-data.issued>120_000)throw invalid();
}
export async function channelCipher(privateKey:CryptoKey,remote:string,address:string){
  const publicKey=await crypto.subtle.importKey("raw",decode(remote,128),curve,false,[]);
  const secret=await crypto.subtle.deriveBits({name:"ECDH",public:publicKey},privateKey,256);
  const material=await crypto.subtle.importKey("raw",secret,"HKDF",false,["deriveKey"]);
  const derive=(direction:Direction)=>crypto.subtle.deriveKey({name:"HKDF",hash:"SHA-256",
    salt:codec.encode(address),info:codec.encode("heron-channel-v1/"+direction)},material,
    {name:"AES-GCM",length:256},false,["encrypt","decrypt"]);
  const keys={request:await derive("request"),response:await derive("response")};
  const params=(direction:Direction,iv:Uint8Array<ArrayBuffer>)=>({
    name:"AES-GCM",iv,additionalData:codec.encode(address+"/"+direction),tagLength:128
  });
  async function seal(direction:Direction,body:Snapshot|Answer){
    const iv=crypto.getRandomValues(new Uint8Array(12));
    const encrypted=await crypto.subtle.encrypt(params(direction,iv),keys[direction],codec.encode(JSON.stringify(body)));
    const value=encode(iv)+"."+encode(new Uint8Array(encrypted));
    if(value.length>limit-256)throw invalid();
    return value;
  }
  async function open(direction:Direction,input:string){
    const fields=input.split(".");
    if(fields.length!==2||input.length>limit)throw invalid();
    const iv=decode(fields[0],16);
    if(iv.length!==12)throw invalid();
    const data=await crypto.subtle.decrypt(params(direction,iv),keys[direction],decode(fields[1]));
    return JSON.parse(utf8.decode(data)) as unknown;
  }
  return {seal,open};
}

export async function desktopSession(receipt:Receipt,offer:string){
  await verifyOffer(receipt,offer);
  const address=await channelId(receipt);
  const keys=await exchangeKeys();
  const cipher=await channelCipher(keys.key,receipt.exchange,address);
  let last=0,serial=0;
  return {
    address,
    reply:async(body:Answer)=>keys.exchange+"."+await cipher.seal("response",{...body,serial:++serial,sent:Date.now()}),
    async read(input:string,now=Date.now()){
      const data=await cipher.open("request",input) as Snapshot;
      if(!Number.isSafeInteger(data?.sequence)||data.sequence<last||!Number.isSafeInteger(data.time)||
         data.time>now||now-data.time>20_000||!Array.isArray(data.audit)||data.audit.length>64)
        throw invalid();
      if(data.job){
        const j=data.job;
        if(!/^[a-f0-9-]{36}$/.test(j.id)||!["queued","reading","returned"].includes(j.stage)||
          ![j.pages,j.complete,j.empty,j.page].every(n=>Number.isSafeInteger(n)&&n>=0&&n<=1000000)||
          j.complete>j.pages||j.empty>j.complete||j.page>j.pages||
          (j.stage==="returned")!==(j.result!==undefined)||
          j.stage==="returned"&&codec.encode(JSON.stringify(j.result)).length>65536)throw invalid();
      }
      if(data.request){
        const q=data.request;
        if(!/^[0-9a-f-]{36}$/.test(q.id)||typeof q.text!=="string"||!q.text.trim()||q.text.length>240||
          !["keyword","semantic","related"].includes(q.method)||!Number.isSafeInteger(q.expires))throw invalid();
        if(q.regionId!==undefined&&(q.method!=="keyword"||q.text.length>128||typeof q.regionId!=="string"||
          !q.regionId.trim()||q.regionId.length>256||/[\x00-\x1f\x7f]/.test(q.regionId+q.text)))throw invalid();
      }
      for(const e of data.audit)if(!e||!Number.isSafeInteger(e.seq)||!Number.isSafeInteger(e.time)||
        typeof e.tool!=="string"||!/^heron_[a-z_]{1,36}$/.test(e.tool)||
        !Array.isArray(e.paths)||e.paths.length>12||e.paths.some(p=>typeof p!=="string"||p.length>1024))
        throw invalid();
      last=data.sequence;
      return data;
    }
  };
}

