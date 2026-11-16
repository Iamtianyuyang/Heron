export async function resolve(specifier, context, nextResolve) {
  if (
    (specifier.startsWith("./") || specifier.startsWith("../")) &&
    !/\.[a-z0-9]+$/i.test(specifier)
  ) {
    for (const candidate of [
      `${specifier}.ts`,
      `${specifier}.tsx`,
      `${specifier}/index.ts`,
    ]) {
      try {
        return await nextResolve(candidate, context);
      } catch {
        // Try the next extension.
      }
    }
  }
  return nextResolve(specifier, context);
}
