import {describe,it,expect,vi} from "vitest";
import {imageAsset,decoded,figureText,figurePaths,parsePoints,readAssets,writeAssets,raster,keepAssets} from "../writingAssets";
import {asMarkdown,paragraph,saveWriting,parseBlocks} from "../writing";
import {renderWriting,renderDocument} from "../markdown";
import {portableMarkdown,readReferences} from "../writingFormat";
import type {Bridge} from "../types";

const png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";

describe("portable writing figures",()=>{
  it("exports clean Markdown with verified, deduplicated image data while preserving code",async()=>{
    const asset=await imageAsset(decoded(png));
    const figure=figureText({path:asset.path,caption:"图一"});
    const code="~~~\n"+figure+"\n~~~\n";
    const bridge={} as Bridge;
    const result=await portableMarkdown(bridge,code+figure+"\n"+figure+"\n",{[asset.path]:asset});
    expect(result.startsWith(code)).toBe(true);
    expect(result.split("data:image/png;base64,"+png)).toHaveLength(2);
    expect(result.match(/!\[图一\]\[image-/g)).toHaveLength(2);
    await expect(portableMarkdown(bridge,figure,{})).rejects.toThrow();
  });
  it("validates the sidecar schema even if checksums match and treats fenced markers as text",()=>{
    const row=paragraph("hello");
    const read=(...blocks:unknown[])=>readReferences(JSON.stringify({version:1,blocks}));
    expect(read(row)[0].id).toBe(row.id);
    expect(()=>read(row,row)).toThrow();
    expect(()=>read({...row,ref:{id:"1"}})).toThrow();
    expect(()=>read({...row,policy:"replace"})).toThrow();
    expect(()=>read({...row,figure:{path:"../out",caption:"x"}})).toThrow();
    const example=paragraph("~~~md\n"+asMarkdown([row])+"~~~");
    const blocks=[example,row];
    expect(parseBlocks(asMarkdown(blocks),blocks)).toEqual(blocks);
  });
  it("parses comma, tabs and Chinese labels, rejects invalid and unbounded values",()=>{
    expect(parsePoints("时间 A，-1.2\n时间 B\t2.50\nC, 6e-3")).toEqual([
      {name:"时间 A",value:-1.2},{name:"时间 B",value:2.5},{name:"C",value:.006}
    ]);
    for(const input of ["X 3","x 4\ny NaN","一 3\n二 2e9999","y 5\n".repeat(61)])expect(()=>parsePoints(input)).toThrow();
  });
  it("refuses HTML, SVG, truncated pictures and mismatching file digests",async()=>{
    for(const invalid of ["<svg/>","<html>", "RIFF0123WEBP"])expect(()=>raster(new TextEncoder().encode(invalid))).toThrow();
    expect(()=>decoded(png,2)).toThrow();
    await expect(imageAsset(decoded(png).slice(0,-3))).rejects.toThrow();
    await expect(imageAsset(decoded(png),"media/figure-"+ "0".repeat(64)+".png")).rejects.toThrow(/版本/);
  });
  it("keeps captions and values as portable Markdown with a local project path",async()=>{
    const image=await imageAsset(decoded(png));
    const figure={caption:'loss ](https://outside.invalid) | <test>',path:image.path,chart:"line" as const,points:parsePoints("左|一 3\n右 2")};
    const text=figureText(figure);
    const b={...paragraph(text),figure};
    expect(figurePaths(text+"\n"+text)).toEqual([image.path]);
    expect(figurePaths("![other](../"+image.path+")")).toHaveLength(0);
    expect(parseBlocks(asMarkdown([b]),[b])[0]).toEqual(b);
    const html=renderWriting(text+"\n\n![x](https://outside.invalid/tracker.png)");
    const doc=document.createElement("div");doc.innerHTML=html;
    expect(doc.querySelectorAll("img")).toHaveLength(1);
    expect(doc.querySelector("img")?.getAttribute("src")).toBeNull();
    expect(doc.querySelector("img")?.dataset.figure).toBe(image.path);
    expect(doc.querySelectorAll("tbody tr")).toHaveLength(2);
    expect(renderDocument(text,"theory/draft.md",[]).html).toContain("data-figure");
    expect(keepAssets("unreferenced",{[image.path]:image})).toEqual({});
  });
  it("keeps precise metadata out of the reading view without hiding code examples",()=>{
    const block=paragraph("## Findings\n\n正文");
    const md="<!-- heron:refs "+"a".repeat(64)+" -->\n"+asMarkdown([block]);
    const doc=renderDocument(md,"theory/test.md",[]);
    expect(doc.html).toContain("正文");
    expect(doc.html).not.toContain("heron:");
    expect(doc.headings[0].text).toBe("Findings");
    expect(renderDocument("~~~\n"+md+"~~~","theory/test.md",[]).html).toContain("heron:refs");
    expect(renderDocument("<!-- heron:refs visible -->","theory/test.md",[]).html).toContain("visible");
  });
  it("deduplicates images, sends only verified bytes and publishes Markdown last",async()=>{
    const f=await imageAsset(decoded(png));
    const text=figureText({caption:"loss",path:f.path});
    const write=vi.fn().mockResolvedValue("theory/"+f.path);
    const apply=vi.fn().mockResolvedValue(undefined);
    const bridge={applyAgentChange:apply,attachWritingImage:write} as unknown as Bridge;
    await saveWriting(bridge,"R","theory/note.md",null,[paragraph(text),paragraph(text)],{[f.path]:f});
    expect(write).toHaveBeenCalledOnce();
    expect(write).toHaveBeenCalledWith("R",f.hash,png);
    expect(write.mock.invocationCallOrder[0]).toBeLessThan(apply.mock.invocationCallOrder[0]);
    expect(apply.mock.calls.map(row=>row[1])).toEqual([expect.stringMatching(/refs\.json$/),"theory/note.md"]);
    expect(apply.mock.calls[1][3]).not.toContain(png);
    write.mockResolvedValue("papers/wrong.png");
    await expect(writeAssets(bridge,"R",text,{[f.path]:f})).rejects.toThrow(/位置/);
  });
  it("will not ask the bridge for arbitrary paths or silently publish a damaged image",async()=>{
    const f=await imageAsset(decoded(png));
    const read=vi.fn(async()=>({base64:"YWJj"}));
    const write=vi.fn();
    const bridge={readProjectBinaryFile:read,attachWritingImage:write} as unknown as Bridge;
    const result=await readAssets(bridge,["../../outside.png",f.path,f.path]);
    expect(result.issues).toEqual([f.path]);
    expect(read).toHaveBeenCalledOnce();
    expect(read).toHaveBeenCalledWith("theory/"+f.path);
    await expect(writeAssets(bridge,"R",figureText({caption:"x",path:f.path}),{})).rejects.toThrow(/缺失/);
    expect(write).not.toHaveBeenCalled();
  });
});

