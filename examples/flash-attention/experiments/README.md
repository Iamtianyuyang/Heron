# 实验说明

本目录用于放置复现实验的配置与运行脚本。当前示例聚焦论文与官方源码的对照，不自动运行 GPU 基准或训练任务；官方仓库的测试与基准脚本位于 `code/tests/`、`code/benchmarks/` 与 `code/scripts/`。

若要从头运行大量实验，建议复制本项目作为一次性工作区，并先阅读官方仓库的 `code/README.md` 与 `code/tests/` 的环境要求（CUDA、PyTorch、Triton 及对应 GPU 架构）。
