export async function digest(bytes: ArrayBuffer) {
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), n => n.toString(16).padStart(2, "0")).join("");
}
export function toBase64(bytes: ArrayBuffer): string {
  const data = new Uint8Array(bytes);
  const chunks: string[] = [];
  for (let i = 0; i < data.length; i += 0x6000) {
    chunks.push(btoa(String.fromCharCode(...data.subarray(i, i + 0x6000))));
  }
  return chunks.join("");
}

export function pdfBytes(content:string){
  if(!content||content.length>Math.ceil(64*1024*1024/3)*4)throw new Error("PDF 超过 64 MiB。");
  const raw=atob(content);
  if(!raw.startsWith("%PDF-")||raw.length>64*1024*1024)throw new Error("PDF 数据无效。");
  const data=new Uint8Array(raw.length);
  for(let i=0;i<raw.length;i++)data[i]=raw.charCodeAt(i);
  return data.buffer;
}
