import type { ParamValue, ParameterView_Serialize } from "./bindings";

export type ParameterKind =
  | "integer"
  | "number"
  | "boolean"
  | "string"
  | "enum"
  | "file"
  | "unknown";

export interface ExperimentParameter {
  name: string;
  kind: ParameterKind;
  required: boolean;
  unit: string | null;
  defaultValue: string | null;
  minimum: number | null;
  maximum: number | null;
  exclusiveMinimum: number | null;
  exclusiveMaximum: number | null;
  options: string[];
}

export type ParameterDraftValue = string | boolean;
export type ParameterDraft = Record<string, ParameterDraftValue>;

export interface DraftValidation {
  valid: boolean;
  errors: Record<string, string>;
  payload: Record<string, ParamValue>;
}

const HEX_SHA256 = /^[0-9a-f]{64}$/i;
const INTEGER_TEXT = /^[+-]?\d+$/;

function normalizeKind(kind: string): ParameterKind {
  switch (kind) {
    case "integer":
    case "number":
    case "boolean":
    case "string":
    case "enum":
    case "file":
      return kind;
    default:
      return "unknown";
  }
}

export function toExperimentParameter(
  view: ParameterView_Serialize,
): ExperimentParameter {
  return {
    name: view.name,
    kind: normalizeKind(view.kind),
    required: view.required,
    unit: view.unit,
    defaultValue: view.default,
    minimum: view.minimum,
    maximum: view.maximum,
    exclusiveMinimum: view.exclusive_minimum,
    exclusiveMaximum: view.exclusive_maximum,
    options: view.options,
  };
}

export function initialDraft(parameters: ExperimentParameter[]): ParameterDraft {
  const draft: ParameterDraft = {};
  for (const parameter of parameters) {
    if (parameter.kind === "boolean") {
      draft[parameter.name] = parameter.defaultValue === "true";
    } else {
      draft[parameter.name] = parameter.defaultValue ?? "";
    }
  }
  return draft;
}

export function validateDraft(
  parameters: ExperimentParameter[],
  draft: ParameterDraft,
): DraftValidation {
  const errors: Record<string, string> = {};
  const payload: Record<string, ParamValue> = {};

  for (const parameter of parameters) {
    const raw = draft[parameter.name];
    if (parameter.kind === "boolean") {
      payload[parameter.name] = raw === true;
      continue;
    }

    const text = typeof raw === "string" ? raw.trim() : "";
    if (!text) {
      if (parameter.required) {
        errors[parameter.name] = "必填参数";
      }
      continue;
    }

    switch (parameter.kind) {
      case "integer": {
        const value = parseInteger(text);
        if (value === null) {
          errors[parameter.name] = "请输入整数";
          break;
        }
        const range = numericIssue(value, parameter);
        if (range) {
          errors[parameter.name] = range;
          break;
        }
        payload[parameter.name] = value;
        break;
      }
      case "number": {
        const value = Number(text);
        if (!Number.isFinite(value)) {
          errors[parameter.name] = "请输入有效数值";
          break;
        }
        const range = numericIssue(value, parameter);
        if (range) {
          errors[parameter.name] = range;
          break;
        }
        payload[parameter.name] = value;
        break;
      }
      case "enum":
        if (!parameter.options.includes(text)) {
          errors[parameter.name] = "请选择允许的选项";
        } else {
          payload[parameter.name] = text;
        }
        break;
      case "file":
        if (!isStagedInput(text)) {
          errors[parameter.name] = "请通过文件选择器选择输入文件";
        } else {
          payload[parameter.name] = text;
        }
        break;
      case "string":
        payload[parameter.name] = text;
        break;
      default:
        errors[parameter.name] = "当前版本不支持该参数类型";
    }
  }

  return {
    valid: Object.keys(errors).length === 0,
    errors,
    payload,
  };
}

export function parameterHint(parameter: ExperimentParameter): string {
  const parts: string[] = [];
  if (parameter.required) {
    parts.push("必填");
  }
  if (parameter.unit) {
    parts.push(parameter.unit);
  }
  const range = parameterRange(parameter);
  if (range) {
    parts.push(range);
  }
  if (parameter.kind === "file") {
    parts.push("通过文件选择器");
  }
  return parts.join(" · ");
}

export function parameterRange(parameter: ExperimentParameter): string {
  if (parameter.minimum !== null && parameter.maximum !== null) {
    return `${parameter.minimum} – ${parameter.maximum}`;
  }
  if (parameter.minimum !== null) {
    return `≥ ${parameter.minimum}`;
  }
  if (parameter.maximum !== null) {
    return `≤ ${parameter.maximum}`;
  }
  if (parameter.exclusiveMinimum !== null) {
    return `> ${parameter.exclusiveMinimum}`;
  }
  if (parameter.exclusiveMaximum !== null) {
    return `< ${parameter.exclusiveMaximum}`;
  }
  return "";
}

function parseInteger(text: string): number | null {
  if (!INTEGER_TEXT.test(text)) {
    return null;
  }
  const value = Number(text);
  return Number.isSafeInteger(value) ? value : null;
}

function numericIssue(value: number, parameter: ExperimentParameter): string | null {
  if (parameter.minimum !== null && value < parameter.minimum) {
    return `不得小于 ${parameter.minimum}`;
  }
  if (parameter.maximum !== null && value > parameter.maximum) {
    return `不得大于 ${parameter.maximum}`;
  }
  if (parameter.exclusiveMinimum !== null && value <= parameter.exclusiveMinimum) {
    return `必须大于 ${parameter.exclusiveMinimum}`;
  }
  if (parameter.exclusiveMaximum !== null && value >= parameter.exclusiveMaximum) {
    return `必须小于 ${parameter.exclusiveMaximum}`;
  }
  return null;
}

function isStagedInput(value: string): boolean {
  const [sha, fileName, ...rest] = value.split("/");
  if (rest.length > 0 || !sha || !fileName) {
    return false;
  }
  if (!HEX_SHA256.test(sha) || fileName.includes("\\") || fileName.includes("/")) {
    return false;
  }
  return !fileName.startsWith(".") && fileName !== "..";
}
