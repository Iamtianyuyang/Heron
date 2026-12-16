import { describe, expect, it, vi } from "vitest";
import { differences, inspectWire, newWireRecord, saveWireRecord, wireStatus, type WireTarget } from "../wireReview";

function target(id = "line1", path = "code/sampler.py"): WireTarget {
  return {
    link: { id, regionId: "theory", review: "confirmed", role: "implements",
      code: { path, start: 1, end: 1, snippet: "x = draw()", hash: "anchor" } },
    region: { id: "theory", theory: { path: "paper", start: {hash:"start"}, end: {hash:"end"} } },
  } as WireTarget;
}

const body = { name: "", level: 0, start: 1, end: 1, fingerprint: "body" };
const helper = { name: "draw", level: 1, start: 4, end: 5, fingerprint: "helper" };

describe("per-wire implementation review", () => {
  it("does not mark another implementation or a rewired link as reviewed", async () => {
    const check = (pair:WireTarget) => inspectWire(pair, "x = draw()", 1, {});
    const current = await check(target());
    const recorded = saveWireRecord(newWireRecord(), true, current);
    expect(wireStatus(recorded,current)).toMatchObject({ reviewed:true, display:"已复核" });
    expect(wireStatus(recorded,await check(target("line2")))).toMatchObject({ reviewed:false, display:"待复核" });
    expect(wireStatus(recorded,await check(target("line1","other.py"))).reviewed).toBe(false);
    expect(wireStatus(recorded).reviewed).toBe(false);
    expect(JSON.stringify(recorded)).not.toContain("x = draw()");
  });

  it("keeps intent and reason on a helper change, ignoring location changes", async () => {
    const inspectImplementation = vi.fn().mockResolvedValueOnce([body,helper])
      .mockResolvedValueOnce([{...body,start:2,end:2},{...helper,start:20,end:21}])
      .mockResolvedValueOnce([body,{...helper,fingerprint:"new"}]);
    const run = (source = "x = draw()") => inspectWire(target(), source, 1, { inspectImplementation });
    const first = await run();
    const moved = await run("# header\nx=draw()");
    expect(inspectImplementation).toHaveBeenNthCalledWith(2,"py","# header\nx=draw()",2,2,1);
    const changed = await run();
    const record = saveWireRecord({...newWireRecord(),intent:"自定义改进",detail:"减小方差"},true,first);
    expect(wireStatus(record,moved)).toMatchObject({reviewed:true,display:"自定义改进"});
    expect(wireStatus(record,changed)).toMatchObject({reviewed:false,display:"待复核",changed:["draw 已变化"]});
    const pending = saveWireRecord(record,false,changed);
    expect(pending).toMatchObject({ intent:"自定义改进",detail:"减小方差",approved:first });
    expect(wireStatus(pending,first).reviewed).toBe(false);
    expect(wireStatus({...record,completion:"部分实现"},first).display).toBe("部分实现");
    expect(differences(first,{...first,parts:[body]})).toEqual(["不再能定位调用 draw"]);
  });

  it("requires an accessible unambiguous source and confirmed pairing",async () => {
    const altered = target();
    altered.link.review = "draft";
    await expect(inspectWire(altered,"x = draw()",1,{})).rejects.toThrow(/确认/);
    await expect(inspectWire(target(),"missing()",1,{})).rejects.toThrow(/重新定位/);
    expect(()=>saveWireRecord(newWireRecord(),true)).toThrow(/不能标记/);
  });
});
