/**
 * Bounds for the frontend algorithm index. They mirror the backend indexer's
 * reference contract (`crates/heron-index/src/walk.rs`): at most 32 references
 * per symbol, theory references first and validation references filling the
 * rest. The same ceiling applies to one module so a docstring-heavy module
 * cannot fan out past one symbol's worth of reads.
 */
export const MAX_REFERENCES_PER_SYMBOL = 32;
export const MAX_REFERENCES_PER_MODULE = 32;

/**
 * Maximum number of project file reads in flight while building the index.
 * Each read is one synchronous `read_project_file` IPC call on the desktop
 * main thread, so the pool keeps a reference-heavy module from queueing
 * thousands of reads at once. The tree check in `index.ts` already avoids
 * calls for paths that do not exist.
 */
export const FILE_READ_CONCURRENCY = 6;
