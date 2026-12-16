// Deliberately dependency-free so the stdio integration tests also run the
// WebView verifier against an actual tool response.
export interface Peer {
  format:"heron-peer-v1";
  key:string;
  project:string;
  fingerprint:string;
  session:string;
  persistent:boolean;
}
export type Lifetime="once"|"session"|"timed"|"until-revoked";
export interface Grant {
  id:string;
  peer:Peer;
  label:string;
  lifetime:Lifetime;
  expires?:number;
  scope:string[]|"project";
  paused:boolean;
  consumed:boolean;
  runtime:string;
}
export interface Ticket { id:string; challenge:string; created:number; }
function decode(s:string) {
  if (typeof s!=="string" || s.length>256) throw new Error("无效的签名格式。");
  return Uint8Array.from(atob(s),ch=>ch.charCodeAt(0));
}
async function hash(bytes:Uint8Array<ArrayBuffer>) {
  const result=await crypto.subtle.digest("SHA-256",bytes);
  return [...new Uint8Array(result)].map(n=>n.toString(16).padStart(2,"0")).join("");
}
const algorithm={name:"ECDSA",namedCurve:"P-256"};
export async function readPeer(input:string,root:string):Promise<Peer> {
  if(input.length>2048) throw new Error("连接凭据过长。");
  const peer:Peer=JSON.parse(input);
  if (peer?.format!=="heron-peer-v1" || typeof peer.session!=="string" ||
      !/^[0-9a-f-]{36}$/.test(peer.session) || typeof peer.persistent!=="boolean" ||
      peer.project!==await hash(new TextEncoder().encode(root.replaceAll("\\","/"))) ||
      peer.fingerprint!==await hash(decode(peer.key))) throw new Error("连接凭据与本项目不符。");
  await crypto.subtle.importKey("spki",decode(peer.key),algorithm,false,["verify"]);
  return peer;
}
export function available(grant:Grant,now=Date.now()) {
  return !grant.paused && !grant.consumed && (grant.lifetime!=="timed" || (grant.expires??0)>now);
}
export function checkScope(grant:Grant,files:string[],runtime:string,now=Date.now()) {
  const scope=grant.scope;
  if (!available(grant,now) || grant.runtime!==runtime || !files.length ||
      files.some(path=>!path.startsWith("code/") || /[\\:\x00-\x1f]/.test(path) ||
        path.split("/").some(part=>!part || part.startsWith(".")) || scope!=="project" && !scope.includes(path)))
    throw new Error("授权已失效或修改超出范围，整组保留为草稿。");
}
export async function verifyReply(input:string,grant:Grant,ticket:Ticket,now=Date.now()) {
  if (input.length>131072 || ticket.id!==grant.id || !available(grant,now) ||
    now<ticket.created || now-ticket.created>600000) throw new Error("任务授权已失效。");
  const reply=JSON.parse(input);
  const key=await crypto.subtle.importKey("spki",decode(grant.peer.key),algorithm,false,["verify"]);
  if (reply?.format!=="heron-signed-v1" || typeof reply.payload!=="string" ||
      !await crypto.subtle.verify({name:"ECDSA",hash:"SHA-256"},key,decode(reply.signature),
        new TextEncoder().encode(reply.payload))) throw new Error("无法核验本次修改的签名。");
  const data=JSON.parse(reply.payload);
  if (data?.project!==grant.peer.project || data.challenge!==ticket.challenge ||
    !Number.isSafeInteger(data.issued) || data.issued<ticket.created || data.issued>now ||
    (grant.lifetime==="session" || grant.lifetime==="once") && data.session!==grant.peer.session ||
    data.packet?.format!=="heron-draft-v1") throw new Error("项目、任务或连接已改变。请重新发起。");
  return JSON.stringify(data.packet);
}
