# Heron

> Understand Before You Compute.

本地优先的科研代码理解与可复现实验桌面应用。把科学原理、源码实现、实验运行与验证证据关联起来。当前处于早期骨架阶段（0.0.1）。

## 环境要求

- Windows 10/11（x64），WebView2 运行时
- Rust 1.99（`x86_64-pc-windows-msvc`）与 MSVC Build Tools
- Node.js 24 + npm
- 运行科研实验时需自备 Python 解释器（平台不捆绑）

发布版首次启动时将示例模块复制到应用数据目录的 `modules/`；已有模块目录不会被覆盖。开发模式使用仓库中的 `modules/`，可通过 `HERON_MODULES_DIR` 指定其他模块目录。

## 安装与启动

```bash
npm install
npm run tauri dev      # 启动桌面应用（Vite + Rust）
```

## 构建

```bash
npm run build          # 前端类型检查 + 打包
npm run tauri build    # 桌面安装包（尚未验证）
```

## 测试

```bash
cargo test --workspace   # Rust 单元测试
npm run typecheck        # 前端类型检查
```

E2E 冒烟（真实应用 + WebDriver）：

```bash
cargo build -p heron-desktop
npm run dev                                  # 终端 1：Vite dev server
"$HOME/.cargo/bin/tauri-driver" --native-driver .tools/msedgedriver/msedgedriver.exe   # 终端 2
npm run test:e2e                             # 终端 3
```

`msedgedriver` 需与已安装 Edge 主版本一致，放在 `.tools/`（已 gitignore）。完整 E2E 需要 `HERON_PYTHON` 指向含 numpy/matplotlib 的解释器；示例：`.tools/pyenv/Scripts/python.exe`。

## CI

GitHub Actions 在 `windows-latest` 上执行格式、Clippy、Rust 测试、前端类型检查与构建；E2E 与安装包构建不进入 CI。

## Coding Agent

在设置中配置 Agent 程序（如 `C:\Program Files\nodejs\node.exe`）与参数模板，每行一个；`{prompt}` 会被替换为提示词，未包含占位符时提示词作为最后一个参数。Agent 面板提供两种运行方式：

- **单次 CLI**：直接 spawn 进程并展示 stdout/stderr。
- **ACP 会话**：需要在设置中配置支持 ACP 的适配器程序及其参数，执行 initialize → session/new → session/prompt，实时展示文本，可发送取消请求。普通 Codex 或 Pi CLI 参数不能直接用于 ACP 会话。权限请求显示操作与选项，由用户显式选择；超时或取消时拒绝。工具调用附带的文件差异只做展示，不自动应用。适配器自身运行的工具受其配置控制，登录与授权也由适配器自身完成。

npm 安装的 `.cmd` 不能直接 spawn，请指向 `node.exe` 及适配器/CLI 入口脚本。

## 生成类型绑定

Rust 命令变更后：

```bash
npm run bindings         # 重新生成 frontend/src/lib/bindings.ts（请勿手改）
```

## 目录

```text
frontend/            React 前端源码与 Vite/TypeScript 配置
src-tauri/           Tauri 外壳与命令适配
crates/
  heron-domain/      协议类型与共享模型
  heron-index/       Python 符号索引
  heron-exec/        实验执行状态机
  heron-store/       SQLite、溯源与哈希
assets/brand/        标识与图标
docs/                设计文档与验证记录
tests/e2e/           端到端测试
modules/acoustic2d/  声波正演示例模块与数值测试
references/          受控论文、ConvStencil 源码快照与证据清单
```

## 已知限制

- 已实现模块浏览、函数与理论阅读、参数表单（含文件选择）、真实实验运行、历史与预览、产物另存、设置页、Python 依赖预检、单实例、关窗确认、队列恢复、论文案例、页码正文与 C/C++/CUDA 符号索引。
- Coding Agent 支持单次 CLI 和单轮 ACP 会话；权限由用户在界面选择，文件差异只展示不自动应用。本机 Codex 0.167.1 和 Pi 1.5.2 的单次 CLI 已通过桌面界面验证；真实 ACP 适配器和 Claude 尚未验证。不能直接运行 npm 的 `.cmd`，需指向 `node.exe` 及对应入口脚本。
- 论文正文提取依赖本机 `pdftotext`；CUDA 索引使用 C++ 语法近似，可能遗漏 CUDA 专有语法。
- 实机运行 E2E 需设置 `HERON_PYTHON` 指向含 numpy/matplotlib 的解释器，`HERON_DATA_DIR` 可隔离运行数据。
- Tauri 构建若报 `rc.exe` 缺失，将 Windows SDK 的 `bin/<version>/x64` 加入 PATH。
- 调试构建加载 `devUrl`，E2E 需先启动 Vite dev server。
- 仅验证 Windows；Python 环境由用户提供，未做捆绑。
- 安装包构建需联网下载 WiX 或 NSIS；当前网络访问 GitHub 下载源失败，安装包尚未验证。
- CI 仅覆盖构建与单元测试，E2E 和安装包构建不在 CI 中。
