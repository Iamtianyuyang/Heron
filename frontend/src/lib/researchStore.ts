// Keep private, machine-local data out of a repository. Use a separate store
// for large originals so opening a list never loads every PDF into memory.
import {directoryEntry,directoryStore} from "./knowledgeLibrary";
import type {Paper} from "./paperLibrary";
type Store = "library" | "pdf" | "study" | "history" | "writing";

// A different library containing the same PDF needs fresh consent before
// previously confirmed project cards can follow its master records.
function scopedKey(table:Store,key:IDBValidKey):IDBValidKey {
  if(table!=="study"||!Array.isArray(key)||!["library-copies","card-mode","card-history"].includes(String(key[0])))return key;
  const location=directoryStore();
  return location?["library-location",location.key,...key]:key;
}
let opening: Promise<IDBDatabase> | undefined;

function database(): Promise<IDBDatabase> {
  if (!opening) {
    opening = new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open("heron.research", 1);
      request.onupgradeneeded = () => {
        for (const table of ["library", "pdf", "study", "history", "writing"]) {
          if (!request.result.objectStoreNames.contains(table)) request.result.createObjectStore(table);
        }
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        request.result.onversionchange = () => {
          request.result.close();
          opening = undefined;
        };
        resolve(request.result);
      };
    });
    opening.catch(() => { opening = undefined; });
  }
  return opening;
}

async function access<T>(tables: Store[], mode: IDBTransactionMode, start: (tx: IDBTransaction) => IDBRequest<T>) {
  const db = await database();
  return new Promise<T>((resolve, reject) => {
    const tx = db.transaction(tables, mode);
    try {
      const request = start(tx);
      tx.oncomplete = () => resolve(request.result);
      tx.onabort = () => reject(tx.error ?? new Error("本机数据未保存，请检查磁盘空间。"));
    } catch (error) {
      tx.abort();
      reject(error);
    }
  });
}

export const localResearch = {
  // Acknowledged pins and startup choices must survive a discarded WebView.
  // Store the pin and history pointer together before reporting success.
  async writePosition(items: {key: IDBValidKey; value: unknown}[]) {
    const db=await database();
    const writes=JSON.parse(JSON.stringify(items)) as typeof items;
    await new Promise<void>((resolve,reject)=>{
      const tx=db.transaction("study","readwrite",{durability:"strict"});
      tx.oncomplete=()=>resolve();
      tx.onabort=()=>reject(tx.error ?? new Error("未能保存研究位置。"));
      try {
        const store=tx.objectStore("study");
        for (const item of writes) store.put(item.value,item.key);
      } catch (error) {tx.abort();reject(error);}
    });
  },
  get<T>(table: Store, key: IDBValidKey): Promise<T | undefined> {
    const entry=directoryEntry(table,key);
    if(entry)return entry.dir.read(entry.kind,entry.key) as Promise<T|undefined>;
    const local=scopedKey(table,key);
    return access([table], "readonly", tx => tx.objectStore(table).get(local));
  },
  list<T>(table: Store, range?: IDBKeyRange): Promise<T[]> {
    const changes=table==="study"&&Array.isArray(range?.lower)&&range.lower[0]==="edition-history";
    const location=(table==="library"||changes)?directoryStore():undefined;
    if(location)return location.load().then(({catalog})=>(changes?catalog.changes:catalog.papers) as T[]);
    return access([table], "readonly", tx => tx.objectStore(table).getAll(range));
  },
  put(table: Store, key: IDBValidKey, value: unknown) {
    // Vue may wrap nested arrays in proxies, which IndexedDB cannot clone.
    const data = JSON.parse(JSON.stringify(value));
    const entry=directoryEntry(table,key);
    if(entry){
      if(entry.kind==="pdf")throw new Error("请从论文库添加原文。");
      return entry.dir.update(entry.kind,entry.key,data).then(ok=>{
        if(!ok)throw new Error("记录已改变，请重新核对。");
        return key;
      });
    }
    const local=scopedKey(table,key);
    return access([table], "readwrite", tx => tx.objectStore(table).put(data, local));
  },
  // Keep the check and write in the same readwrite transaction. Another
  // window editing a card or wire between get() and put() must win or fail
  // explicitly, even if updates happen in the same millisecond.
  async putIfCurrent<T>(
    table: Exclude<Store, "pdf">,
    key: IDBValidKey,
    before: T | undefined,
    after: T,
    snapshot: (value: T) => unknown = value => value,
  ) {
    const version = (value:T | undefined) => value === undefined ? undefined : JSON.stringify(snapshot(value));
    const expected = version(before);
    const entry=directoryEntry(table,key);
    if(entry&&entry.kind!=="pdf")return entry.dir.update(entry.kind,entry.key,after,current=>version(current as T|undefined)===expected);
    key=scopedKey(table,key);
    const data = JSON.parse(JSON.stringify(after));
    let matched = false;
    await access([table], "readwrite", tx => {
      const store = tx.objectStore(table);
      const request = store.get(key);
      request.onsuccess = () => {
        if (version(request.result) !== expected) return;
        store.put(data,key);
        matched = true;
      };
      return request;
    });
    return matched;
  },
  // Apply changes to linked editions together with the explanations they replace.
  // getAll reads only small library records, never the PDF object store. Queue
  // every request in the success callback while the transaction is still active.
  async putEditions(expected:Paper[], changes:Paper[], events:unknown[]) {
    const location=directoryStore();
    if(location)return location.putEditions(expected,changes,events);
    const clean=(value:unknown)=>JSON.parse(JSON.stringify(value));
    const updated:Paper[]=clean(changes);
    const journal:unknown[]=clean(events);
    const versions=new Map(expected.map(item=>[item.id,JSON.stringify({...item,page:undefined})]));
    if(!updated.length || updated.some(p=>!versions.has(p.id)))throw new Error("缺少论文库原始记录。");
    let matched=false;
    await access(["library","study"],"readwrite",tx=>{
      const store=tx.objectStore("library");
      const request=store.getAll();
      request.onsuccess=()=>{
        const rows=request.result as Paper[];
        if(rows.length!==versions.size || rows.some(row=>versions.get(row.id)!==JSON.stringify({...row,page:undefined})))return;
        for(const item of updated)store.put(item,item.id);
        const history=tx.objectStore("study");
        for(const event of journal)history.add(event,["edition-history",new Date().toISOString(),crypto.randomUUID()]);
        matched=true;
      };
      return request;
    });
    return matched;
  },
  async reconcileHistory<T extends {path:string;id:string}>(root:string,before:T[],after:T[]){
    if(!before.length||before.length!==after.length||before.some((r,i)=>
      r.path!==after[i].path||r.id!==after[i].id))return false;
    const entries=before.map((r,i)=>({key:[root,r.path,r.id],prior:JSON.stringify(r),data:JSON.parse(JSON.stringify(after[i]))}));
    let match=true;
    await access(["history"],"readwrite",tx=>{
      const table=tx.objectStore("history");
      let remaining=entries.length;
      return entries.map(entry=>{
        const read=table.get(entry.key);
        read.onsuccess=()=>{
          if(JSON.stringify(read.result)!==entry.prior)match=false;
          if(--remaining===0&&match)for(const item of entries)table.put(item.data,item.key);
        };
        return read;
      }).at(-1)!;
    });
    return match;
  },
  putHistory(root: string, rows: { path: string; id: string }[]) {
    const copies = JSON.parse(JSON.stringify(rows)) as typeof rows;
    if (!copies.length) throw new Error("没有待保存的记录。");
    return access(["history"], "readwrite", tx => {
      const table = tx.objectStore("history");
      return copies.map(row => table.put(row, [root, row.path, row.id])).at(-1)!;
    });
  },
  addPaper(key:string,data:Paper,bytes:ArrayBuffer) {
    if(key!==data.id)throw new Error("论文标识不符。");
    const location=directoryStore();
    if(location)return location.add(data,bytes);
    return access(["library", "pdf"], "readwrite", tx => {
      if(!data.original)tx.objectStore("pdf").add(bytes, key);
      return tx.objectStore("library").add(data, key);
    });
  },
};

export {digest,toBase64} from "./researchBytes";
export function download(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}
