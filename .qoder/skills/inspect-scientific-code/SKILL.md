---
name: inspect-scientific-code
description: Inspect and explain scientific computing code, including C, C++, CUDA, and Python. Use when tracing an algorithm, reviewing numerical assumptions, or assessing how to reproduce a result.
---

# Inspect scientific code

1. Identify the repository revision and read its build and run instructions. Record the required hardware, compiler, libraries, and datasets.
2. Trace the entry point to the relevant computation and its callers. Inspect data layout, units, boundary conditions, and precision where the code defines them. Cite paths and line numbers.
3. Distinguish what the code does from what its comments or documentation claim. Flag assumptions and unresolved questions; do not infer missing scientific details.
4. Locate existing tests and reproducibility instructions. Run checks only when the required environment is available and the operation is authorized. Report actual commands, outcomes, and hardware limitations.
5. For claims tied to a paper, use the `map-paper-to-code` workflow and cite both the paper passage and source location. Treat links as evidence, not proof of scientific correctness.
6. For requested changes, inspect affected callers and tests before editing. Explain the change and its validation without claiming results that were not observed.
