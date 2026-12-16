import {lstat, mkdir, open, realpath, rename, writeFile} from "node:fs/promises";
import {closeSync, fstatSync, lstatSync, openSync, readSync, realpathSync, rmdirSync, unlinkSync} from "node:fs";
import {randomUUID} from "node:crypto";
import {tmpdir} from "node:os";
import path from "node:path";
import {channelId,exchangeKeys,packOffer,channelCipher} from "../../frontend/src/lib/mcpChannel.ts";
import {ProjectError} from "./project.mjs";
import {jobs} from "./jobs.mjs";

const max=192*1024;
const waiting=()=>new ProjectError("Desktop approval required. No material available.");
const recent=10*60*1000;
const safe=(stat,limit)=>stat.isFile()&&stat.nlink===1&&stat.size<=limit;
const inside=(root,child)=>{
  const rel=path.relative(root,child);
  return !path.isAbsolute(rel)&&rel!==".."&&!rel.startsWith(".."+path.sep);
};
function publicRows(rows){
  if(!Array.isArray(rows)||rows.length>8)return;
  const result=[];
  for(const r of rows){
    if(typeof r?.title!=="string"||typeof r?.text!=="string"||r.title.length>1024||r.text.length>8192)return;
    result.push({title:r.title,text:r.text});
  }
  if(Buffer.byteLength(JSON.stringify(result))>65536)return;
  return result;
}

// Idle until the client explicitly asks for a pairing receipt. No directory
// supplied by a tool, no listening socket and no desktop credentials on disk.
export function desktop(peer,project){
  let live;
  let opening=false;
  const audit=[];
  let number=0;
  async function pair(){
    if(opening)throw waiting();
    opening=true;
    try{
      const keys=await exchangeKeys();
      const receipt={format:"heron-channel-v1",peer:peer.info,exchange:keys.exchange};
      const address=await channelId(receipt);
      const root=await realpath(project);
      const folder=path.join(await realpath(tmpdir()),"heron-mcp-v1-"+address);
      if(inside(root,folder)||inside(folder,root))throw waiting();
      await mkdir(folder,{mode:0o700});
      const owned=await lstat(folder,{bigint:true});
      if(!owned.isDirectory()||await realpath(folder)!==folder)throw waiting();
      const prefix="heron-mcp-v1/"+address+"/"+peer.info.project+"\n";
      const file=name=>path.join(folder,name);
      const flags={flag:"wx",mode:0o600};
      const offer=packOffer(peer.seal({format:"heron-offer-v1"},address));
      await writeFile(file("response"),prefix+".",flags);
      await writeFile(file("request"),prefix+offer,flags);
      const same=stat=>stat.isDirectory()&&stat.dev===owned.dev&&stat.ino===owned.ino;
      const check=async()=>{
        if(!same(await lstat(folder,{bigint:true}))||await realpath(folder)!==folder)throw waiting();
      };
      // Retain only frames we created or authenticated. A foreign file, even
      // one with a valid-looking name and prefix, is never a cleanup target.
      const expected={request:offer,response:".",outgoing:undefined};
      function matches(name){
        if(expected[name]===undefined||!same(lstatSync(folder,{bigint:true}))||
          realpathSync(folder)!==folder)return false;
        const target=file(name);
        const frame=Buffer.from(prefix+expected[name]);
        const s=lstatSync(target,{bigint:true,throwIfNoEntry:false});
        if(!s||!s.isFile()||s.nlink!==1n||s.size>BigInt(max+prefix.length)||s.size!==BigInt(frame.length)||
           realpathSync(target)!==target)return false;
        const exact=t=>t?.isFile()&&t.dev===s.dev&&t.ino===s.ino&&t.size===s.size&&t.nlink===1n;
        const fd=openSync(target,"r");
        try{
          const data=Buffer.alloc(frame.length+1);
          return exact(fstatSync(fd,{bigint:true}))&&readSync(fd,data)===frame.length&&
            data.subarray(0,frame.length).equals(frame)&&exact(lstatSync(target,{bigint:true}));
        }finally{closeSync(fd);}
      }
      const session={receipt,expires:Date.now()+120000};
      session.jobs=jobs(()=>{session.dirty=true;});
      let busy=false,ended=false,sequence=0,lastPublished=0,publishedAudit=-1,lastSerial=0;
      let timer;
      function close(){
        if(ended)return;
        ended=true;
        session.jobs.clear();
        clearInterval(timer);
        if(live===session)live=undefined;
        // Only this random ephemeral channel and its fixed, regular files.
        // Unexpected entries stay untouched and preclude rmdir.
        try{
          if(!same(lstatSync(folder,{bigint:true}))||realpathSync(folder)!==folder)return;
          for(const name of ["request","response","outgoing"]){
            if(matches(name))unlinkSync(file(name));
          }
          rmdirSync(folder);
        }catch{ /* The ephemeral private keys expire with this process. */ }
      }
      async function receive(){
        await check();
        const target=file("response");
        const stat=await lstat(target);
        if(!safe(stat,max+prefix.length)||await realpath(target)!==target)throw waiting();
        const fd=await open(target,"r");
        try{
          const opened=await fd.stat();
          if(!safe(opened,max+prefix.length)||opened.dev!==stat.dev||opened.ino!==stat.ino)throw waiting();
          const data=Buffer.alloc(opened.size+1);
          const {bytesRead}=await fd.read(data);
          const content=data.subarray(0,bytesRead).toString("utf8");
          if(bytesRead!==opened.size||!content.startsWith(prefix))throw waiting();
          return content.slice(prefix.length);
        }finally{await fd.close();}
      }
      async function publish(){
        const rows=[];
        let bytes=0;
        for(const item of audit){
          bytes+=Buffer.byteLength(JSON.stringify(item));
          if(bytes>48000)break;
          rows.push(item);
        }
        const seq=number;
        const q=session.request;
        const job=session.jobs.snapshot();
        const message=await session.cipher.seal("request",{
          sequence:++sequence,time:Date.now(),audit:rows,request:q,acceptsJobs:true,job,
        });
        await check();
        if(ended)return;
        if(!matches("request"))throw waiting();
        await writeFile(file("outgoing"),prefix+message,flags);
        expected.outgoing=message;
        try{
          await check();
          if(ended||!matches("outgoing")||!matches("request"))throw waiting();
          await rename(file("outgoing"),file("request"));
          expected.request=message;
        }catch(error){
          // On Windows the reader may briefly hold the destination. Retry
          // on the next tick, without reusing an unverified staging file.
          if(matches("outgoing"))unlinkSync(file("outgoing"));
          throw error;
        }finally{expected.outgoing=undefined;}
        lastPublished=Date.now();
        publishedAudit=seq;
        session.dirty=session.request!==q||session.jobs.snapshot()!==job;
      }
      let previous=".",failures=0;
      async function tick(){
        if(busy||ended)return;
        busy=true;
        try{
          const now=Date.now();
          if(now>session.expires)return close();
          if(session.request?.expires<=now){session.request=undefined;session.dirty=true;}
          if(session.result?.expires<=now)session.result=undefined;
          const value=await receive();
          if(ended)return;
          if(value!==previous){
            const i=value.indexOf(".");
            const client=value.slice(0,i);
            if(i<1||client.length>128||session.client&&session.client!==client)throw waiting();
            const cipher=session.cipher??await channelCipher(keys.key,client,address);
            const body=await cipher.open("response",value.slice(i+1));
            if(!Number.isSafeInteger(body?.serial)||body.serial<=lastSerial||
              !Number.isSafeInteger(body.sent)||Math.abs(Date.now()-body.sent)>45000)throw waiting();
            lastSerial=body.serial;
            expected.response=value;
            if(!session.cipher){
              if(body?.kind!=="connect")throw waiting();
              session.cipher=cipher;
              session.client=client;
              session.dirty=true;
            }else if(body?.kind==="disconnect")return close();
            else if(body?.kind==="decline"&&session.request&&body.id===session.request.id){
              session.request=undefined;
              session.dirty=true;
            }
            else if(body?.kind==="share"&&session.request&&body.id===session.request.id&&session.request.expires>Date.now()){
              const rows=publicRows(body.rows);
              if(!rows)throw waiting();
              session.result={id:body.id,rows,expires:Math.min(now+60000,session.request.expires)};
              session.request=undefined;
              session.dirty=true;
            }
            session.jobs.accept(body.job);
            session.expires=Date.now()+45000;
            previous=value;
          }
          if(!ended&&session.cipher&&(session.dirty||number!==publishedAudit||now-lastPublished>5000))
            await publish();
          failures=0;
        }catch{
          // A file replacement can race a read on Windows. Never fall back to
          // plaintext, or to opening a path mentioned in a request.
          if(++failures>5)close();
        }finally{busy=false;}
      }
      session.close=close;
      live?.close();
      audit.length=0;
      live=session;
      timer=setInterval(tick,350);
      timer.unref();
      return receipt;
    }finally{opening=false;}
  }
  function record(tool,paths=[]){
    if(!live?.cipher)return;
    const files=Array.from(new Set(paths.filter(s=>typeof s==="string"&&s.length<=1024&&
      !path.isAbsolute(s)&&!/[\\:\x00-\x1f]/.test(s)&&s.split("/").every(x=>x&&!x.startsWith("."))))).slice(0,12);
    audit.unshift({tool,paths:files,seq:++number,time:Date.now()});
    audit.length=Math.min(audit.length,64);
  }
  function request({query,method,regionId}){
    if(!live?.cipher||live.request||live.result)throw waiting();
    live.request={id:randomUUID(),text:query,method,regionId,expires:Date.now()+recent};
    live.dirty=true;
    return {status:"pending",requestId:live.request.id};
  }
  function result({requestId}){
    if(live?.result?.id!==requestId||live.result.expires<=Date.now())throw waiting();
    const rows=live.result.rows;
    live.result=undefined;
    return {materials:rows};
  }
  function activeJobs(){
    if(!live?.cipher||live.expires<=Date.now())throw waiting();
    return live.jobs;
  }
  function track(){
    const session=live,id=session?.jobs.snapshot()?.id;
    return (offset,document)=>{
      if(id&&session===live)session.jobs.read(id,offset,document);
    };
  }
  return {pair,record,request,result,track,take:()=>activeJobs().take(),
    submit:args=>activeJobs().submit(args),close:()=>live?.close()};
}

