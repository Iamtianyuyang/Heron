export const DEFAULT_CODE_ROOTS = ["code"];

export function normalizedCodeRoots(roots?: string[]): string[] {
  const cleaned = (roots ?? [])
    .map((root) => root.replace(/^\.\/+/, "").replace(/\/+$/, ""))
    .filter((root) => root.length > 0);
  return cleaned.length ? cleaned : DEFAULT_CODE_ROOTS;
}

export function isCodePath(path: string, roots?: string[]): boolean {
  return normalizedCodeRoots(roots).some(
    (root) => path === root || path.startsWith(`${root}/`),
  );
}
