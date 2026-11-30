import { describe, expect, it } from "vitest";
import { parseAgentSuggestions } from "../agentDrafts";

const valid = {
  quote: "The network predicts the noise that produced x_t.",
  path: "code/ddpm.py",
  start: 52,
  end: 59,
  evidence: "cosine schedule feeds the training loop",
  confidence: 0.8,
};

function reply(suggestions: unknown[], prose = "Here is my analysis.") {
  return `${prose}\n\n\`\`\`json\n${JSON.stringify({ suggestions }, null, 2)}\n\`\`\`\n\nDone.`;
}

describe("parseAgentSuggestions", () => {
  it("parses a fenced JSON block and keeps valid entries", () => {
    const result = parseAgentSuggestions(reply([valid]));
    expect(result).toHaveLength(1);
    expect(result[0]).toMatchObject(valid);
  });

  it("returns nothing without a JSON block", () => {
    expect(parseAgentSuggestions("I could not find a matching implementation.")).toEqual([]);
    expect(parseAgentSuggestions("```json\n{broken\n```")).toEqual([]);
  });

  it("uses the last block when the agent corrects itself", () => {
    const text = `${reply([{ ...valid, start: 1, end: 2 }])}\n${reply([valid], "Correction:")}`;
    const result = parseAgentSuggestions(text);
    expect(result).toHaveLength(1);
    expect(result[0].start).toBe(52);
  });

  it("drops entries that cannot be anchored safely", () => {
    const result = parseAgentSuggestions(
      reply([
        { ...valid, path: "../secrets.py" },
        { ...valid, path: "/etc/passwd" },
        { ...valid, path: "C:\\Windows\\system.ini" },
        { ...valid, start: 0 },
        { ...valid, start: 10, end: 5 },
        { ...valid, start: 1, end: 99999 },
        { ...valid, quote: "   " },
        { ...valid, quote: "x".repeat(2001) },
        valid,
      ]),
    );
    expect(result).toHaveLength(1);
    expect(result[0].start).toBe(52);
  });

  it("deduplicates and caps the list", () => {
    const many = Array.from({ length: 12 }, (_, index) => ({
      ...valid,
      start: 10 + index,
      end: 11 + index,
    }));
    const result = parseAgentSuggestions(reply([...many, valid]));
    expect(result.length).toBe(8);
  });

  it("normalizes confidence and evidence", () => {
    const result = parseAgentSuggestions(
      reply([{ ...valid, confidence: 1.5, evidence: "  reason  " }]),
    );
    expect(result[0].confidence).toBeNull();
    expect(result[0].evidence).toBe("reason");
  });
});
