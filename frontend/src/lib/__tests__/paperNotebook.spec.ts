import { describe, it, expect, vi } from "vitest";
import { handoff, mergeTerms, noteMarkdown, publishNote, type PaperNote } from "../paperNotebook";
import type { Bridge } from "../types";

const paper = { id:"6".repeat(64), title:"Diffusion", edition:"v1" };
const source = "papers/paper-"+paper.id.slice(0,16)+".pdf";
const note:PaperNote = {
  title:"自己的推导", text:"权重 $w_t$", terms:[{
    id:"weight",symbol:"w",meaning:"每一项的权重",scope:"第 3 节",paper:paper.id,
    ids:["foreign"],policy:"inherit",variable:"weight",dimensions:"T",page:4,
    anchor:{text:"line\norigin",ordinal:0,prefix:"",suffix:""},
  }],
};

describe("a project copy of a private paper notebook",()=>{
  it("keeps the original note, exports readable Markdown and assigns a stable, version-specific path",async()=>{
    const snapshot=JSON.stringify(note);
    const copy=await handoff(note,paper);
    expect(copy.path).toMatch(/^theory\/paper-6{16}-[a-f\d]{12}\.md$/);
    expect(copy.body).toBe(noteMarkdown(note,paper)+"\n");
    expect(copy.body).toContain("权重 $w_t$");
    expect(copy.body).toContain("第 4 页");
    expect(copy.body).toContain("> line\n> origin");
    expect(copy.body).toContain("Diffusion v1");
    expect((await handoff(note,paper)).path).toBe(copy.path);
    expect((await handoff({...note,text:"新推导"},paper)).path).not.toBe(copy.path);
    expect(JSON.stringify(note)).toBe(snapshot);
  });
  it("never treats imported terms as confirmed code matches or overwrites local edits",()=>{
    const terms=mergeTerms([],note,source);
    expect(terms).toHaveLength(1);
    expect(terms[0]).toMatchObject({paper:source,ids:[],policy:"suggest",meaning:"每一项的权重"});
    const updated=[{...terms[0],meaning:"已改写",ids:["chosen"]}];
    expect(mergeTerms(updated,note,source)).toEqual(updated);
    expect(note.terms[0].ids).toEqual(["foreign"]);
  });
  it("uses create-only writes, can retry identical bytes and refuses a name collision", async()=>{
    const copy=await handoff(note,paper);
    const applyAgentChange=vi.fn().mockRejectedValue(new Error("目标文件已存在"));
    const readProjectFile=vi.fn().mockResolvedValueOnce({content:copy.body}).mockResolvedValueOnce({content:"my notes"});
    const bridge={applyAgentChange,readProjectFile} as unknown as Bridge;
    await publishNote(bridge,"root",copy);
    expect(applyAgentChange).toHaveBeenCalledWith("root",copy.path,null,copy.body);
    await expect(publishNote(bridge,"root",copy)).rejects.toThrow("已存在");
  });
});
