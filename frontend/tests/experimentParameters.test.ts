import { test } from "node:test";
import assert from "node:assert/strict";
import type { ParameterView_Serialize } from "../src/lib/bindings.ts";
import {
  initialDraft,
  parameterHint,
  parameterRange,
  toExperimentParameter,
  validateDraft,
} from "../src/lib/experimentParameters.ts";

function view(
  name: string,
  kind: string,
  overrides: Partial<ParameterView_Serialize> = {},
): ParameterView_Serialize {
  return {
    name,
    kind,
    required: false,
    unit: null,
    default: null,
    minimum: null,
    maximum: null,
    exclusive_minimum: null,
    exclusive_maximum: null,
    options: [],
    ...overrides,
  };
}

test("initial draft uses real defaults and clears absent values", () => {
  const parameters = [
    view("samples", "integer", { default: "800", required: true }),
    view("noise", "number", { default: "0.5" }),
    view("enabled", "boolean", { default: "true" }),
    view("seed", "integer"),
  ].map(toExperimentParameter);

  assert.deepEqual(initialDraft(parameters), {
    samples: "800",
    noise: "0.5",
    enabled: true,
    seed: "",
  });
});

test("valid drafts convert to typed run parameters", () => {
  const parameters = [
    view("samples", "integer", {
      default: "800",
      required: true,
      minimum: 1,
      maximum: 5000,
    }),
    view("noise", "number", { default: "0.5", minimum: 0, maximum: 1 }),
    view("enabled", "boolean", { default: "false" }),
    view("label", "string", { default: "demo" }),
    view("mode", "enum", { default: "fast", options: ["fast", "full"] }),
    view("dataset", "file", { required: true }),
  ].map(toExperimentParameter);

  const sha = "a".repeat(64);
  const result = validateDraft(parameters, {
    ...initialDraft(parameters),
    dataset: `${sha}/sample.csv`,
  });

  assert.equal(result.valid, true);
  assert.deepEqual(result.errors, {});
  assert.deepEqual(result.payload, {
    samples: 800,
    noise: 0.5,
    enabled: false,
    label: "demo",
    mode: "fast",
    dataset: `${sha}/sample.csv`,
  });
});

test("invalid types, empty required values and bounds are rejected", () => {
  const parameters = [
    view("samples", "integer", { required: true, minimum: 1, maximum: 100 }),
    view("ratio", "number", { exclusive_minimum: 0, exclusive_maximum: 1 }),
    view("label", "string", { required: true }),
    view("mode", "enum", { required: true, options: ["fast", "full"] }),
    view("dataset", "file", { required: true }),
    view("mystery", "unknown"),
  ].map(toExperimentParameter);

  const result = validateDraft(parameters, {
    samples: "1.5",
    ratio: "1",
    label: "   ",
    mode: "other",
    dataset: "../escape.csv",
    mystery: "x",
  });

  assert.equal(result.valid, false);
  assert.equal(result.errors.samples, "请输入整数");
  assert.equal(result.errors.ratio, "必须小于 1");
  assert.equal(result.errors.label, "必填参数");
  assert.equal(result.errors.mode, "请选择允许的选项");
  assert.equal(result.errors.dataset, "请通过文件选择器选择输入文件");
  assert.equal(result.errors.mystery, "当前版本不支持该参数类型");
  assert.deepEqual(result.payload, {});
});

test("optional empty values are omitted and boundaries are inclusive", () => {
  const parameters = [
    view("samples", "integer", { minimum: 1, maximum: 100 }),
    view("ratio", "number", { minimum: 0, maximum: 1 }),
  ].map(toExperimentParameter);

  const result = validateDraft(parameters, { samples: "1", ratio: "1" });

  assert.equal(result.valid, true);
  assert.deepEqual(result.payload, { samples: 1, ratio: 1 });

  const empty = validateDraft(parameters, { samples: "", ratio: "" });
  assert.equal(empty.valid, true);
  assert.deepEqual(empty.payload, {});
});

test("exclusive bounds reject the boundary value", () => {
  const parameters = [
    view("x", "number", { exclusive_minimum: 0 }),
    view("y", "integer", { exclusive_maximum: 10 }),
  ].map(toExperimentParameter);

  const result = validateDraft(parameters, { x: "0", y: "10" });
  assert.equal(result.valid, false);
  assert.equal(result.errors.x, "必须大于 0");
  assert.equal(result.errors.y, "必须小于 10");
});

test("parameter hints expose real bounds and units", () => {
  const parameter = toExperimentParameter(
    view("samples", "integer", {
      required: true,
      minimum: 1,
      maximum: 5000,
      unit: "samples",
    }),
  );
  assert.equal(parameterRange(parameter), "1 – 5000");
  assert.equal(parameterHint(parameter), "必填 · samples · 1 – 5000");

  const open = toExperimentParameter(
    view("ratio", "number", { exclusive_minimum: 0 }),
  );
  assert.equal(parameterRange(open), "> 0");
  assert.equal(parameterHint(open), "> 0");
});
