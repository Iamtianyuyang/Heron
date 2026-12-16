import { describe, expect, it, vi } from "vitest";
import type { CodeAnchor } from "../types";
import { editableText } from "../projectText";
import { resolveCodeFile } from "../codeAnchors";
import { folderFrom, sourceKey, displaySource, readResearchSource, hasReference, changedRegion } from "../sourceFolders";

const id = "a".repeat(64);
const other = "b".repeat(64);
const folders = [{id,name:"Lab",path:"D:/Lab",available:true}];
const key = ".heron-ref/" + id + "/src/model.py";

describe("Project-scoped source folders", () => {
  it("stores only the relative location and never treats the reference as editable", () => {
    expect(sourceKey(id,"src/model.py")).toBe(key);
    expect(folderFrom(key)).toEqual({id, path:"src/model.py"});
    expect(editableText(key)).toBe(false);
    expect(hasReference(key,folders)).toBe(true);
    expect(hasReference(key,[{...folders[0],available:false}])).toBe(false);
    expect(displaySource(key,folders)).toBe("Lab/src/model.py");
    expect(displaySource(key,[...folders,{...folders[0],id:other}])).toContain("aaaaaa");
    expect(displaySource(key)).not.toContain(id);
  });
  it("rejects broken references instead of routing them back through a project read", async () => {
    const readProjectFile = vi.fn();
    const readSourceReference = vi.fn();
    for(const bad of [".heron-ref/noid/a.py", key+"/..", key.replace("src/","src//"),key+"\\hidden",key+":extra",
      key.replace("src/",".git/"),key.replace("src/","../"),key.replace("src/","/")]) {
      expect(folderFrom(bad)).toBeNull();
      await expect(readResearchSource({readProjectFile,readSourceReference},"root",bad)).rejects.toThrow();
    }
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(readSourceReference).not.toHaveBeenCalled();
  });
  it("routes only explicit references to the current project's native attachment reader", async () => {
    const readProjectFile = vi.fn(async (path:string)=>({path,content:"ours"}));
    const readSourceReference = vi.fn(async()=>({version:"v",content:"theirs"}));
    const bridge={readProjectFile,readSourceReference};
    await expect(readResearchSource(bridge,"repo",key)).resolves.toEqual({path:key,content:"theirs",referenceVersion:"v"});
    expect(readSourceReference).toHaveBeenCalledWith("repo",id,"src/model.py",null);
    await expect(readResearchSource(bridge,"repo","code/src/model.py")).resolves.toEqual({path:"code/src/model.py",content:"ours"});
    expect(readProjectFile).toHaveBeenCalledOnce();
    expect(readSourceReference).toHaveBeenCalledOnce();
    await expect(readResearchSource(bridge,undefined,key)).rejects.toThrow();
    await expect(readResearchSource({readProjectFile},"repo",key)).rejects.toThrow();
  });
  it("uses the authorized reader despite an empty project tree and fails closed on revocation", async()=>{
    const anchor={path:key,start:1,end:1,snippet:"return noise"} as CodeAnchor;
    const tree={truncated:false,entries:[]};
    expect((await resolveCodeFile(anchor,async()=>({content:"return noise"}),tree)).status).not.toBe("missing");
    expect(await resolveCodeFile(anchor,async()=>{throw Error("released");},tree)).toEqual({status:"unavailable"});
    expect(await resolveCodeFile({...anchor,path:"code/lost.py"},vi.fn(),tree)).toEqual({status:"missing"});
  });
  it("previews insertions, replacements, deletions and line-ending-only changes within bounds",()=>{
    expect(changedRegion("a\nb\nz","a\nx\ny\nz")).toMatchObject({line:2,before:"b",after:"x\ny"});
    expect(changedRegion("a\nz","a\nb\nz")).toMatchObject({line:2,before:"",after:"b"});
    expect(changedRegion("x\nz","z")).toMatchObject({line:1,before:"x",after:""});
    expect(changedRegion("x\r\nz","x\nz")).toBeNull();
    expect(changedRegion("","x".repeat(10000))!.after.length).toBeLessThan(4050);
  });
});
