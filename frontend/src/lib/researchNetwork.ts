import type { Bridge } from "./types";

interface RepositoryRef { name:string; commit:{sha:string} }
export interface RepositoryPreview {
  tags?: RepositoryRef[];
  branches?: RepositoryRef[];
  repository: { full_name: string; language?:string; license?:{spdx_id:string};
    default_branch:string; pushed_at?:string; size:number; description:string };
  commits?: {sha:string;commit:{message:string;author?:{date?:string}}}[];
  contents?: {name:string;type:string}[];
  readme?:string;
}
export function arxivNumber(value:string) {
  const match = /^(?:https:\/\/arxiv\.org\/(?:abs|pdf)\/|arxiv:\s*)?(\d{4}\.\d{4,5}(?:v[1-9]\d{0,3})?)(?:\.pdf)?$/i.exec(value.trim());
  return match?.[1].toLowerCase();
}
export async function fetchPaper(bridge:Bridge,number:string,onProgress:(value:number)=>void) {
  if (!arxivNumber(number) || !bridge.lookupResearch) throw new Error("请填写 arXiv 论文编号。");
  let offset = 0;
  const chunks:ArrayBuffer[] = [];
  let total:number|undefined;
  while (true) {
    const data = JSON.parse(await bridge.lookupResearch(number,offset));
    if (!Number.isSafeInteger(data.total) || data.total > 64 * 1024 * 1024 || (data.total <= 0 && data.total !== -1) ||
        total !== undefined && total!==data.total || !Number.isSafeInteger(data.next) ||
        data.next < offset || (data.next === offset && data.done !== true) || data.next > 64 * 1024 * 1024 || data.total > 0 && data.next > data.total || typeof data.data !== "string") throw new Error("论文数据不完整，请重新导入。");
    total = data.total;
    const decoded = atob(data.data);
    if (decoded.length !== data.next-offset) throw new Error("下载长度不符。");
    const bytes=new Uint8Array(decoded.length);
    for(let i=0;i<decoded.length;i++) bytes[i]=decoded.charCodeAt(i);
    chunks.push(bytes.buffer);
    offset=data.next;
    onProgress(data.total > 0 ? Math.floor(offset*100/data.total) : 0);
    if (data.done === true) {
      if (data.total > 0 && offset !== data.total) throw new Error("下载长度不符。");
      break;
    }
  }
  return new File(chunks, "arXiv-"+number+".pdf", {type:"application/pdf"});
}
export function githubName(value:string) {
  return /^(?:https:\/\/github\.com\/)?([a-z0-9-]{1,39}\/[a-z0-9_-][\w.-]{0,99})\/?$/i.exec(value.trim())?.[1].replace(/\.git$/i,"");
}
