const TEXT_EXTENSIONS = new Set([
  "py",
  "pyi",
  "md",
  "markdown",
  "txt",
  "yaml",
  "yml",
  "json",
  "toml",
  "cfg",
  "ini",
  "c",
  "h",
  "cc",
  "cpp",
  "cxx",
  "hpp",
  "cu",
  "cuh",
  "go",
  "rs",
  "ts",
  "tsx",
  "js",
  "jsx",
  "css",
  "html",
  "tex",
  "bib",
  "csv",
  "sql",
  "sh",
  "ps1",
  "bat",
]);

export function extensionOf(path: string): string {
  const name = path.split("/").pop() ?? path;
  const index = name.lastIndexOf(".");
  return index === -1 ? "" : name.slice(index + 1).toLowerCase();
}

export function isTextPath(path: string): boolean {
  return TEXT_EXTENSIONS.has(extensionOf(path));
}

/** Files the theory reader can open: Markdown documents and text PDFs. */
export function isTheoryReadable(path: string): boolean {
  const extension = extensionOf(path);
  return extension === "md" || extension === "markdown" || extension === "pdf";
}

export function basename(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  return normalized.split("/").pop() ?? path;
}

export function fileBadge(path: string): string {
  const extension = extensionOf(path);
  const badges: Record<string, string> = {
    py: "Py",
    pyi: "Py",
    md: "Md",
    markdown: "Md",
    json: "{}",
    yaml: "Y",
    yml: "Y",
    toml: "T",
    c: "C",
    h: "H",
    cpp: "C+",
    hpp: "H+",
    cu: "Cu",
    cuh: "Cu",
    rs: "Rs",
    go: "Go",
    ts: "Ts",
    tsx: "Ts",
    js: "Js",
    jsx: "Js",
    css: "Cs",
    html: "<>",
    tex: "Tx",
    csv: "Cv",
    sql: "Ql",
    sh: "Sh",
    ps1: "Ps",
    bat: "Bt",
  };
  return badges[extension] ?? extension.slice(0, 2).toUpperCase() ?? "";
}

export function languageLabel(path: string): string {
  const extension = extensionOf(path);
  const labels: Record<string, string> = {
    py: "Python",
    pyi: "Python",
    md: "Markdown",
    markdown: "Markdown",
    json: "JSON",
    yaml: "YAML",
    yml: "YAML",
    toml: "TOML",
    c: "C",
    h: "C",
    cpp: "C++",
    hpp: "C++",
    cu: "CUDA",
    cuh: "CUDA",
    rs: "Rust",
    go: "Go",
    ts: "TypeScript",
    tsx: "TypeScript",
    js: "JavaScript",
    jsx: "JavaScript",
    css: "CSS",
    html: "HTML",
    tex: "LaTeX",
    csv: "CSV",
    sql: "SQL",
    sh: "Shell",
    ps1: "PowerShell",
    bat: "Batch",
  };
  return labels[extension] ?? (extension ? extension.toUpperCase() : "文本");
}

export function formatBytes(size: number | null): string {
  if (size === null) {
    return "";
  }
  if (size < 1024) {
    return `${size} B`;
  }
  if (size < 1024 * 1024) {
    return `${(size / 1024).toFixed(1)} KiB`;
  }
  return `${(size / (1024 * 1024)).toFixed(1)} MiB`;
}
