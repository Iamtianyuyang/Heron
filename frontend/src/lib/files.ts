// The desktop reader detects text from file content, so unknown, extensionless
// and dot-prefixed files are treated as text. This set only recognizes common
// binary formats before a read for icons, context-menu availability and the
// binary preview paths.
const BINARY_EXTENSIONS = new Set([
  "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "avif",
  "pdf", "psd", "ai", "eps",
  "zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "tar", "zst", "lz4",
  "exe", "dll", "so", "dylib", "bin", "o", "a", "lib", "obj", "pdb", "wasm",
  "class", "jar", "pyc", "pyo", "pyd", "whl", "egg",
  "mp3", "mp4", "m4a", "wav", "flac", "ogg", "avi", "mov", "mkv", "webm",
  "woff", "woff2", "ttf", "otf", "eot",
  "pt", "pth", "ckpt", "safetensors", "onnx", "pkl", "pickle", "npy", "npz",
  "h5", "hdf5", "parquet", "feather", "arrow", "db", "sqlite", "sqlite3",
  "doc", "docx", "xls", "xlsx", "ppt", "pptx",
]);

export function extensionOf(path: string): string {
  const name = path.split("/").pop() ?? path;
  const index = name.lastIndexOf(".");
  return index === -1 ? "" : name.slice(index + 1).toLowerCase();
}

export function isTextPath(path: string): boolean {
  return !BINARY_EXTENSIONS.has(extensionOf(path));
}

export function isImagePath(path: string): boolean {
  return ["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico"].includes(extensionOf(path));
}

export function isOpenablePath(path: string): boolean {
  return isTextPath(path) || isImagePath(path);
}

export function imageMime(path: string): string {
  switch (extensionOf(path)) {
    case "png": return "image/png";
    case "jpg":
    case "jpeg": return "image/jpeg";
    case "webp": return "image/webp";
    case "gif": return "image/gif";
    case "bmp": return "image/bmp";
    case "ico": return "image/x-icon";
    default: return "application/octet-stream";
  }
}

/** Portable relative paths shared with the MCP project reader. */
export function projectPathParts(file: string): string[] | undefined {
  if (file.length > 1024) return;
  const parts = file.split("/");
  if (parts.length > 32 || parts.some(part =>
    !part || part.startsWith(".") || /[\\:\x00-\x1f<>|"?*]|[ .]$/.test(part) ||
    /^(?:con|aux|nul|prn|com\d|lpt\d)(?:\.|$)/i.test(part)
  )) return;
  return parts;
}

/** Review packets can only refer to desktop-editable, project-local sources. */
export function isReviewSource(path: string): boolean {
  return path.startsWith("code/") && isTextPath(path) &&
    !!projectPathParts(path)?.every(part => part.toLowerCase() !== "project.yaml");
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

/** Shortest unambiguous trailing path. Repeated links to one file count once. */
export function sourceLabels(paths: string[]): Map<string, string> {
  const unique = [...new Set(paths)];
  const counts = new Map<string, number>();
  const suffixes = unique.map(path => {
    const parts = path.split("/");
    const list: string[] = [];
    let suffix = "";
    for (let i = parts.length - 1; i >= 0; i--) {
      suffix = suffix ? parts[i] + "/" + suffix : parts[i];
      counts.set(suffix, (counts.get(suffix) ?? 0) + 1);
      list.push(suffix);
    }
    return list;
  });
  return new Map(unique.map((path, i) =>
    [path, suffixes[i].find(name => counts.get(name) === 1) ?? path]));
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
