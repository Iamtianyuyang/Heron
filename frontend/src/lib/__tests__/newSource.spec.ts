import { describe, expect, it } from "vitest";
import { destinations, newSourcePath } from "../newSource";
import type { ProjectEntry } from "../types";

const dirs = ["code","code/math","code/.git","outside","code/study/.venv","theory","code/math/..","code/x%2Fy"];
const entries:ProjectEntry[] = dirs.map(path => ({path,kind:"dir",size:null}));
entries.push({path:"code/math/one.py",size:33,kind:"file"});

describe("new source file", () => {
  it("prefers the current source directory and hides special directories",()=>{
    expect(destinations(entries,["code"],"code/math/one.py")).toEqual(["code/math","code","","outside"]);
    expect(destinations([],["code"])).toEqual([""]);
  });
  it("accepts a single filename, including Unicode and extensionless code files",()=>{
    expect(newSourcePath("code","  模型.py ",entries,["code"])).toBe("code/模型.py");
    expect(newSourcePath("","model.rs",entries,["code"])).toBe("model.rs");
    expect(newSourcePath("code","Dockerfile",entries,["code"])).toBe("code/Dockerfile");
    expect(newSourcePath("code","Makefile",entries,["code"])).toBe("code/Makefile");
  });
  it("rejects escapes, hidden names and reserved or known names before touching disk",()=>{
    for (const name of [".git","x%2fy.py","C:\\x.py","..","d/hello.py","COM2.py","project.yaml","one.PY","\u0000.txt"]) {
      expect(()=>newSourcePath("code/math",name,entries,["code"])).toThrow();
    }
    for (const dst of ["code/other","/code","..","theory",".git","code/../code"]) {
      expect(()=>newSourcePath(dst,"two.py",entries,["code"])).toThrow();
    }
  });
});
