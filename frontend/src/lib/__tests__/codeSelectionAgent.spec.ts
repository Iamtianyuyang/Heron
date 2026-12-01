import { expect, it } from "vitest";
import { buildCodeExplainRequest } from "../agentDrafts";

it("keeps the exact code selection and linked theory context in a read-only comparison request", () => {
  const prompt = buildCodeExplainRequest({
    path: "code/ddpm.py", start: 44, end: 51,
    text: "return torch.where(cond, x, y)",
    links: [{ path: "papers/ddpm.pdf", quote: "Noise is predicted by the network.", label: "噪声预测" }],
  });
  expect(prompt).toContain("code/ddpm.py");
  expect(prompt).toContain("L44–L51");
  expect(prompt).toContain("return torch.where(cond, x, y)");
  expect(prompt).toContain("papers/ddpm.pdf");
  expect(prompt).toContain("Noise is predicted by the network.");
  expect(prompt).toContain("不要修改代码");
  expect(prompt).toContain("不确定");
});
