# 架构

## 进程与依赖

```text
React (frontend/) → Tauri commands → src-tauri → heron-index / heron-exec / heron-store → heron-domain
                                                    ↓
                                              Runner 子进程（Python / 可执行文件）
```

- `heron-domain` 定义 `module.yaml`、参数、Runner I/O 与校验规则，不依赖内部 crate。
- `heron-index` 用 tree-sitter 解析 Python 与 C/C++/CUDA，链接校验只做静态检查。
- `heron-exec` 启动单个 Runner 子进程，管理超时、取消与结果校验；状态持久化由 `heron-store` 负责。
- `heron-store` 维护 SQLite、模块 revision（git 或内容哈希）、产物哈希与导出校验。
- `src-tauri` 只做命令适配、状态装配、单实例、对话框与关窗拦截。

## 运行生命周期

1. `start_run` 校验参数与模块 revision，创建 `data/runs/<id>` 与 `provenance.json`，写入 `queued`。
2. Worker 线程串行取得运行门，状态转 `running`，`heron-exec` 启动 Runner 并收集 `events.jsonl`/日志。
3. Runner 必须写出 `result.json`；平台校验产物存在、格式匹配并复算 SHA-256，失败不会标记成功。
4. `validation_status` 由平台按 `validation.checks` 单独评估，与执行状态分开显示。
5. 启动时 `running` 转 `interrupted`；`queued` 自动恢复；运行中关窗需确认后才能退出。

## 数据

- 应用数据目录包含 `config.json`、`heron.db`、`runs/`；开发时可用 `HERON_DATA_DIR` 隔离。
- `references/convstencil/` 存放受控论文、源码快照与证据清单，由 `paper` 命令校验哈希与行号。
- Coding Agent（ACP）接入仍待实现，现有设计与适配器调研见 `Heron_DESIGN.md` T11。
