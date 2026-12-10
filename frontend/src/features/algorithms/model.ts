export type LinkState =
  | "resolved"
  | "missing-file"
  | "missing-anchor"
  | "missing-test"
  | "unsafe";

export interface TheoryReference {
  reference: string;
  path: string;
  anchor: string | null;
  state: LinkState;
  detail: string | null;
  title: string | null;
}

export interface ValidationReference {
  reference: string;
  path: string;
  test: string | null;
  state: LinkState;
  detail: string | null;
  line: number | null;
}

export type ParameterKind =
  | "positional"
  | "keyword-only"
  | "variadic"
  | "keyword-variadic";

export interface InterfaceParameter {
  name: string;
  annotation: string | null;
  defaultValue: string | null;
  required: boolean;
  kind: ParameterKind;
}

export interface AlgorithmInterface {
  name: string;
  line: number;
  endLine: number;
  signature: string;
  parameters: InterfaceParameter[];
  returns: string | null;
  summary: string;
  doc: string;
  theory: TheoryReference[];
  validation: ValidationReference[];
  isPublic: boolean;
  isMethod: boolean;
}

export type ModuleStatus = "linked" | "partial" | "pending" | "unreadable";

export interface AlgorithmModule {
  id: string;
  name: string;
  path: string;
  doc: string;
  summary: string;
  interfaces: AlgorithmInterface[];
  theory: TheoryReference[];
  validation: ValidationReference[];
  theoryTitle: string | null;
  status: ModuleStatus;
  missing: string[];
  size: number | null;
  lineCount: number;
  error: string | null;
}

export interface UnregisteredFile {
  path: string;
  reason: string;
  size: number | null;
}

export interface AlgorithmCounts {
  modules: number;
  linked: number;
  partial: number;
  pending: number;
  unreadable: number;
  unregistered: number;
}

export interface AlgorithmIndex {
  modules: AlgorithmModule[];
  unregistered: UnregisteredFile[];
  unregisteredTotal: number;
  truncatedFiles: number;
  counts: AlgorithmCounts;
  /** One entry when references were dropped by the reference caps. */
  notices: string[];
}

export interface AlgorithmIndexState {
  loading: boolean;
  error: string | null;
  index: AlgorithmIndex | null;
}
