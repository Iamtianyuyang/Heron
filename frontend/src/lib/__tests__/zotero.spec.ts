import {describe,it,expect,vi} from "vitest";
import {annotationSelection,checkGrant,canWrite,changeFor,direction,itemURL,parseItem,readZotero,snapshot,validateReceipt,verifyResponse,
  type Row,type Grant} from "../zotero";

const pair={key:"ARTICLE1",group:"",server:"localTest",attachment:"FILEPDF1"};
const article:Row={key:"ARTICLE1",kind:"article",title:"diffusion",version:2,tags:["a","b"]};
const note:Row={key:"NEWNOTE1",parent:"ARTICLE1",kind:"note",text:"before",version:4};
const manual:Grant={mode:"manual",fields:[]};
describe("Zotero library exchange",()=>{
 it("opens only an unambiguous quotation in the associated PDF",()=>{
   const root=document.createElement("div");
   root.innerHTML="<p>from <b>posterior</b> means</p>";
   const match=annotationSelection(root,"posterior  means");
   expect(match?.anchor.quote.text).toBe("posterior means");
   expect(match?.range.toString()).toBe("posterior means");
   root.append(" posterior means");
   expect(annotationSelection(root,"posterior means")).toBeUndefined();
   expect(annotationSelection(root,"missing")).toBeUndefined();
 });
 it("binds selection URIs to personal or numeric group libraries",()=>{
   expect(itemURL("","ARTICLE1")).toEqual("zotero://select/library/items/ARTICLE1");
   expect(parseItem(itemURL("1024","ARTICLE1"))).toEqual({group:"1024",key:"ARTICLE1"});
   expect(parseItem("DDPM")).toBeUndefined();
   for(const s of ["zotero://select/groups/0/items/ARTICLE1","zotero://open-pdf/library/items/ARTICLE1",
    "zotero://select/library/items/ARTICLE1?more=true","zotero://select/library/items/../../files"]){
     expect(()=>parseItem(s)).toThrow();
   }
   expect(()=>itemURL("1/","ARTICLE1")).toThrow();
 });
 it("only permits explicit fields on the selected server, treating legacy API as read only",()=>{
   expect(checkGrant()).toEqual(manual);
   expect(canWrite({...pair,server:""},manual,"note")).toBe(false);
   expect(canWrite(pair,{mode:"strict",fields:["note"]},"note")).toBe(false);
   const grant:Grant={fields:["annotation"],mode:"sync"};
   expect(canWrite(pair,grant,"annotation")).toBe(true);
   expect(canWrite(pair,grant,"note")).toBe(false);
   expect(()=>checkGrant({mode:"unexpected" as Grant["mode"],fields:[]})).toThrow();
 });
 it("rejects another server, invalid child relationship, hidden kinds and refreshed key",async()=>{
   const q={...pair,action:"notes" as const};
   const reply={server:pair.server,rows:[note]};
   expect(verifyResponse(q,reply)).toEqual(reply);
   for(const bad of [{...reply,server:"test"},{...reply,rows:[article]},{...reply,rows:[note,note]},
      {...reply,rows:[{...note,parent:"ARTICLE2"}]}])expect(()=>verifyResponse(q,bad)).toThrow();
   const request=vi.fn();
   await expect(readZotero({zoteroRead:request},{...q,group:"bad/group"})).rejects.toThrow();
   expect(request).not.toHaveBeenCalled();
 });
 it("never emits a full item, locator, quotation or destructive tag edit",()=>{
   expect(changeFor(pair,"tags",manual,article,undefined,8,"c\nb").text).toBe("a\nb\nc");
   const input={...note,kind:"annotation",quote:"private PDF quote",parent:"FILEPDF1"};
   const change=changeFor(pair,"annotation",manual,article,input,8,"new comment");
   expect(change).toMatchObject({group:"",parent:"ARTICLE1",attachment:"FILEPDF1",key:note.key,version:4,before:"before",text:"new comment"});
   expect(JSON.stringify(change)).not.toContain(input.quote);
   expect(()=>changeFor(pair,"annotation",manual,article,{...input,parent:"OTHERPDF"},8,"new")).toThrow();
   expect(()=>changeFor(pair,"note",manual,article,{...note,protected:true},8,"new")).toThrow();
   expect(()=>changeFor(pair,"note",manual,article,note,8,"  ")).toThrow();
   expect(()=>changeFor(pair,"note",manual,article,note,8,"中".repeat(18000))).toThrow();
 });
 it("does not accept a changed target or unversioned note creation",()=>{
   const patch=changeFor(pair,"note",manual,article,note,8,"new");
   expect(()=>validateReceipt(JSON.stringify({server:pair.server,saved:"WRONGKEY"}),patch)).toThrow();
   expect(()=>changeFor(pair,"note",manual,article,undefined,0,"new")).toThrow();
   const change=changeFor(pair,"note",manual,article,undefined,8,"new");
   expect(change.action).toBe("newNote");
   expect(validateReceipt(JSON.stringify({server:pair.server,saved:"NEWNOTE2"}),change)).toEqual("NEWNOTE2");
 });
 it("tracks both sides independently using content digests",async()=>{
   const base=await snapshot("a private note","remote",2);
   expect(JSON.stringify(base)).not.toContain("a private note");
   expect(await direction(base,"new","new")).toBe("两边一致");
   expect(await direction(base,"new","remote")).toBe("Heron 已变化");
   expect(await direction(base,"a private note","edited")).toBe("Zotero 已变化");
   expect(await direction(base,"new","edited")).toContain("手动选择");
 });
});
