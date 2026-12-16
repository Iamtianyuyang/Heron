import { describe, it, expect, vi } from "vitest";
import { extractPacket, researchAgent } from "../useResearchAgent";
import type { Bridge, AgentEvent } from "../../lib/types";

function setup() {
  const reply=JSON.stringify({format:"heron-candidates-v1"});
  const config={agentProgram:"test",agentRuntime:"test-runtime",agentPermission:"readonly"};
  const send=vi.fn(async (_prompt:string, _event:(e:AgentEvent)=>void)=>({text:reply,changes:[]}));
  const bridge={getSettings:async()=>({...config}),getOpenProject:async()=>({root:"r"}),
    runProjectAgent:send,respondPermission:vi.fn(),cancelAgent:vi.fn(async()=>{})} as unknown as Bridge;
  const task=researchAgent(bridge,"r",()=>true);
  return {task,config,bridge,send,reply};
}
describe("research task adapter",()=>{
  it("never dispatches on mount or after the runtime changed",async()=>{
    const {task,config,send}=setup();
    await task.settings();
    expect(send).not.toHaveBeenCalled();
    config.agentPermission="auto";
    await task.run("task","paper");
    expect(send).not.toHaveBeenCalled();
    expect(task.state.error).toContain("核对");
  });
  it("keeps the selected dispatch method and never falls back from a missing peer",async()=>{
    const {task,send}=setup();
    await task.settings();
    await task.run("task","paper",[],{mode:"paired",session:"old"});
    expect(task.state.error).toBeTruthy();
    expect(send).not.toHaveBeenCalled();
    await task.run("task","paper",[],{mode:"fresh",regionId:"r"});
    expect(send).toHaveBeenCalledWith("task",expect.any(Function),true);
    expect(task.state.away).toBe(false);
    task.moveOn();
    expect(task.state.away).toBe(true);
    expect(extractPacket('{"format":"heron-batch-v1"}')).toBeTruthy();
  });
  it("consumes a paired reply without running the configured agent or accepting a write",async()=>{
    const {task,send,bridge}=setup();
    const response='{"format":"heron-batch-v1","groups":[],"report":"check"}';
    const inbox=vi.spyOn(task.knowledge,"dispatch").mockResolvedValue(response);
    await task.run("prompt","p",[],{mode:"paired",session:"peer",paper:"p",regionId:"r"});
    expect(task.state.packet).toBe(response);
    expect(inbox).toHaveBeenCalledWith(expect.objectContaining({paper:"p",regionId:"r",prompt:"prompt"}),"peer");
    expect(send).not.toHaveBeenCalled();
    expect(bridge.respondPermission).not.toHaveBeenCalled();
  });
  it("accepts only a review envelope and never grants permissions on its own",async()=>{
    const {task,bridge,send,reply}=setup();
    await task.settings();
    send.mockImplementation(async (prompt,event)=>{
      expect(prompt).toBe("task");
      event({kind:"permission",value:JSON.stringify({id:"q",title:"ask",options:[{id:"deny",name:"reject"}]})});
      await task.respond("invalid");
      expect(bridge.respondPermission).not.toHaveBeenCalled();
      await task.respond("deny");
      expect(bridge.respondPermission).toHaveBeenCalledWith("q","deny");
      return {text:"```json\n"+reply+"\n```",changes:[]};
    });
    await task.run("task","paper");
    expect(task.state.running).toBe(false);
    expect(task.state.packet).toBe(reply);
    expect(extractPacket('{"format":"unsupported"}')).toBe("");
    expect(extractPacket("hello")).toBe("");
  });
  it("ignores the reply after project disposal and requests cancellation",async()=>{
    const {task,bridge,send,reply}=setup();
    await task.settings();
    send.mockImplementation(async ()=>{task.dispose();return {text:reply,changes:[]};});
    await task.run("task","paper");
    expect(task.state.packet).toBe("");
    expect(bridge.cancelAgent).toHaveBeenCalledOnce();
  });
});
