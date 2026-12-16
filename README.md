# Heron

外部编程助手可通过[本地 MCP 接口](docs/mcp.md)查询论文、卡片和关联源码。开发界面时遵守[桌面视觉规范](docs/visual-system.md)。

## Reading desk

Open a project and select a PDF or Markdown passage. Choose **贴卡片** to
save a title and note at that passage. Select source lines on the right and
choose **关联** to connect them to the selected passage. Use the indigo
brackets to move between the two sides.

Edit supported text in the source pane and press Ctrl/Cmd+S to save.
**我的卡片** creates a new Markdown file from selected cards. Its links return
to the paper and source. **编辑文档** opens the file for further editing.
See [reading desk details](docs/subsystems/theory-code.md#reading-desk-source-edits-and-cards).

Open source and press `Ctrl+T`: the **代码结构** outline and current-file
symbol search default to the local `codebase-memory-mcp` index (C/C++/CUDA and
more languages); if the tool is not installed or the index is unavailable,
Heron falls back to its local parser and labels the source in the sidebar.

Text files open regardless of extension or dot-prefix: Dockerfile/Makefile-like
names, `.gitignore`, `.github/…`, Java/JS/TS/C/C++/CUDA and other Monaco
languages work, with UTF-8, UTF-16 and common legacy encodings decoded
automatically (up to 16 MiB). Known images open in a read-only preview; binary
files get a clear message. Monaco's find, folding, bracket matching and comment
shortcuts are enabled.

<details>
<summary>Earlier workbench and screenshots (algorithm, agent and experiment views are inactive)</summary>

Heron 是本地优先的桌面科研工作台（Tauri 2 + Vue 3 + Rust，本地 Go sidecar）：把论文与理论笔记、源代码和实验放到同一屏，用引文锚点和同色区域把「原理」与「实现」逐段对应起来。对应关系（区域、关联、证据）保存在项目自己的 `theory/links.yaml` 里，由你亲手确认后才落盘；AI 只提出草稿，不直接改项目数据。

![统一工作区：左侧理论文档，右侧源码，同一概念两侧同色](docs/images/workspace.png)

## 为什么做它

读论文对照实现，常见做法是 PDF 阅读器、IDE、终端和浏览器来回切换，靠记忆把「这段公式」连到「那几行代码」；换台机器或过一个月，连接就丢了。

Heron 把连接变成项目的一部分：

- **一边原理、一边代码**。理论和代码双栏并排，阅读位置、标签和布局按项目保存。
- **选中即关联**。框选一段理论文字建「原理区域」，再选一段代码关联过去（反向也可以）；区域颜色同时出现在理论文档高亮、代码行和区域框上，扫一眼就知道对应关系。
- **失效时提醒，不静默改写**。代码行号变化时按选中文本找回新位置，唯一命中才算「已移动」；真正失效的关联保留记录、进复核列表，等你处理。
- **本地优先**。项目文件、关联登记都留在自己的文件夹里，阅读不依赖云端。

## 功能概览

### 工作区：理论与代码并排

- **工作台布局**：自绘标题栏只显示一次 Heron 标志与名称，并带侧栏开关、阅读历史、项目切换、搜索和窗口控制。左侧浅色项目导航的右边缘可拖动调宽（204–540px，双击恢复默认）；对照目录中的论文与文档、论文目录、原理与实现、待连线代码块、关联源码以及外部源码区都可拖动调整高度，本机记住调整结果。960px 宽下导航变为抽屉，理论与代码两栏仍同时可见；低于 896px 的可用中心宽度回落到单栏切换。
- **理论阅读**：Markdown 支持 KaTeX 公式、章节目录（标出当前章节）、文档内查找（`Ctrl/Cmd+F`，全部命中同时标出、回车逐个跳转）和内部引用跳转；外部链接交给系统浏览器。文本型 PDF 可以直接选文字、看内嵌书签目录与页码、缩放（50%–300%，`Ctrl+`滚轮），区域颜色和查找在缩放后仍有效。扫描件 PDF 只能浏览，OCR 未实现。Markdown 文档的阅读位置按文档记忆并跨重启恢复；PDF 只在当前会话内保留位置。
- **原理区域与关联**：从选区创建区域（可命名、分类、写摘要、分层、换颜色），把代码区间关联到区域；区域可随时改名、改类型、设上级、与另一区域合并、在内部按选区拆成两段，或连同关联一起删除。每条关联可标注「实现 / 假设 / 验证 / 注意 / 参考」、补备注、挂实验产物作证据（图片证据可在应用内预览）。文档工具栏「总览」按文档列出全项目的区域、关联与证据覆盖，点一条跳回原文；「代码」页签能看出哪些代码文件被原理覆盖、哪些还没关联。区域和关联的每次改动都可 `Ctrl/Cmd+Z` 撤销、`Ctrl/Cmd+Shift+Z` 重做。复制对齐摘要或导出为 Markdown 文件供复核。
- **区域框与连线**：打开「区域框」后，当前理论区域和它关联的代码区间显示同色半透明框，中间轨道画同色连线；悬停任意一侧，整组框与连线加深。框的四角可以拖动改大小（方向键微调、双击还原默认），大小按项目单独保存（本机界面状态，不写 `links.yaml`），重载后仍在。失效关联只画虚线理论框、没有代码框；目标在屏外时轨道边缘有聚合提示，混合颜色时用中性标记加数量。

![PDF 论文：书签目录带页码、标出当前章节，工具栏同步显示页码](docs/images/pdf-paper.png)

![对齐总览：按文档列出区域、关联和证据，「代码」页签查看覆盖情况](docs/images/alignment-overview.png)

- **双向跟随与选区菜单**：代码为主时光标进入关联区间会定位到理论区域；理论为主时滚动到区域会定位代码，手动滚动代码可暂停跟随并一键恢复。源码标题栏列出当前行对应的原理区域，点一下跳回原文。理论选区和代码选区都可用鼠标右键、`Shift+F10` 或菜单键打开分组菜单（复制、建区域、关联代码、定位或编辑已有理论关联、AI 解读、发送至 Agent、添加笔记；删除需二次确认，空选区保留 Monaco 原生菜单）。已知限制：WebView2 下 Monaco 原生 Copy 不写入系统剪贴板，请用 `Ctrl+C` 或菜单「复制代码」。
- **项目导航与搜索**：**全部文件**采用标准层级文件树：文件夹逐级展开/收起、按需读取子目录、带展开箭头和文件夹/文件图标、缩进引导线以及方向键/Home/End 键盘导航；从全局搜索或其它入口打开文件时自动展开并定位。项目树右键可复制路径或刷新；全局搜索 `Ctrl/Cmd+K` 可搜文件、论文 PDF、原理区域和正文内容，命中代码直接跳到对应行。

### 算法

- 从 `code_roots`（默认 `code/`）下的 Python 文件建索引：顶层函数与类方法，以及 docstring 里的 `Theory:` / `Validation:` 引用。引用只做静态检查（文件、标题、测试函数是否存在），不执行测试，也不冒充通过；无证据的模块明确标为待补充。

### AI 与本地 Coding Agent

- **Agent 面板**：接入本机已装的运行时——Codex、Codex app-server、Claude Code、Pi（原生会话），以及 OpenCode、Kimi、Gemini CLI、Qwen Code、GitHub Copilot CLI、Goose、Factory Droid、Cline、Cursor CLI 等 ACP 运行时和自定义 ACP 入口。Heron 不安装、不登录、不配置这些工具，检测结果只是路径建议。项目、当前文件与选区、打开的理论文档作为可见上下文发送；权限策略可选 `ask` / `auto` / `readonly`；模型和思考强度按运行时分别保存。
- **找实现与 AI 草稿**：选中区域后一键检索候选实现——默认先用本机 `codebase-memory-mcp` 按代码结构/关键词和源码文本定位，再用本地名称、路径、docstring 术语匹配补齐，附理由，可跳转或直接关联；也可一次处理全部未绑定区域。配置好 Agent 后还能生成「论文引文 ↔ 代码区间 + 依据」的草稿（提示中附带索引给出的候选位置并要求核实），逐条采纳或忽略。
- **AI 分区**：标题栏「AI 分区」把当前论文按论证结构划成带类型、名称和一句话摘要的草稿区域；可整篇或仅当前选段（选段至少 200 字，不足时菜单说明字数）。重复文本无法唯一定位时要求复核，不会跳到别处。逐条或全部采纳后才落盘。Markdown 与文本型 PDF 都支持。
- **AI 解读**：理论选区可解释、推导、讲符号变量、生成伪代码或对照代码；代码选区可解释代码、还原公式、讲算法流程与复杂度、检查与理论是否一致。回复只读展示，不自动建立关联。
- **应用修改**：对 Agent 返回的单文件修改，可在 Diff 下点「应用修改」——后端只接受项目内普通文件，拒绝路径逃逸、受保护文件和旧文本冲突，成功后刷新编辑器、项目树和关联。不会自动应用整组提议，也不会自动提交代码。
- **可选长期记忆**：Coding Agent 设置里管理可选的 Engram 记忆服务（检测、启停、安装 Pi 包、只读浏览当前项目记忆）；记忆内容与注入由 Engram 负责，数据存本机 `~/.engram`，不进项目文件。

![AI 分区：论文被划成带类型与摘要的区域草稿，可逐条采纳](docs/images/ai-partition.png)

![Agent 提议修改：在 Diff 下确认单文件后写入，界面未应用整组变更](docs/images/agent-apply.png)

### 实验

- 项目里的 `experiments/experiment.yaml` 声明 Runner、参数、输出和校验；实验页读取真实配置，运行、取消、结果校验、指标与产物都走后端记录。一个项目同时只允许一个活动实验，切换或关闭项目会先完成进程清理，无法确认时保持锁定并给出恢复路径。长文本和 JSON 指标独占一行自动换行，不截断数值。

![实验运行记录：指标与产物均来自后端记录](docs/images/experiments-linux.png)

## 还没做

以下功能尚未实现，界面和文档会明确标出缺口，不模拟未实现的功能：

- 深色应用主题（深色仅为左侧导航表面）、扫描件 OCR、多人协作、远程仓库克隆。
- Agent 高级操作：整组自动应用、自动提交代码、自动生成报告、工具日志流式进入输出面板（当前只到单文件 Diff 确认应用）。
- 实验编排：多实验并行、运行比较、定时复跑、自动把运行记录挂成关联证据（当前证据靠手动挂路径）。
- 插件与市场：插件浏览、参数表单、Skills/MCP 市场搜索和项目级技能启用（后端有命令与 Go sidecar，无桌面界面）；关联编辑的跨文档复核扩展。

</details>

## 快速开始

环境要求（以仓库配置为准）：

- **Rust** 1.100.1（`rust-toolchain.toml` 固定，含 `rustfmt`、`clippy` 组件）。
- **Node.js**：`package.json` 的 `engines` 为 `^24.15.0 || >=26.0.0`（CI 固定 24.22.3）。
- **Go** 1.26.x（构建 `heron-network` sidecar 必需，桌面构建脚本会自动调用；CI 固定 1.26.11）。
- **Python** 3.9 或更高（实验 Runner 用，CI 验证 3.13.18）。项目实验的解释器在应用设置里选择，或用 `HERON_PYTHON` 指向；缺依赖只提示，不自动安装。
- **Windows**：WebView2 运行时。**Linux**：WebKitGTK 4.1（运行时 `libwebkit2gtk-4.1-0`，本机构建还需 `-dev` 与 GTK3 等库，见 [Linux CI 说明](docs/linux-ci.md)）与中文字体（如 `fonts-noto-cjk`，缺字体时中文显示成方框）。Linux 项目实验还要求可用的 `systemd --user` 会话，没有时实验明确报错。

```bash
npm install
npm run tauri dev      # 启动桌面应用（Vite + Rust）
```

打开一个含 `project.yaml` 的本地文件夹即可；开始界面也可以：

- **新建项目**：生成 `project.yaml` 及 `code/`、`papers/`、`theory/`、`experiments/`、`research/`、`data/`。
- **导入文件夹**：在原地补 `project.yaml`（已有则不覆盖）后打开，不移动、不复制文件。自动识别源码目录写入 `code_roots`（有 `code/` 用 `code/`，否则挑含源码的顶层目录如 `src/`），想调整直接改这一行；算法索引、找实现和代码覆盖统计都按这份清单。

### 用二维扩散示例走一遍

1. 在开始页点「打开 DDPM 二维扩散示例」。Heron 首次会把 `examples/ddpm-2d` 复制到应用数据目录。以后从同一入口重开会保留这份副本上的修改和运行历史。
2. 点击标注的公式或段落，对照右侧 Python 实现。点代码框左侧的短线返回原理。一个原理有多份实现时，可按目录、符号和关联角色筛选。拖动框角可以调整范围，双击框角恢复。
3. Select a passage, save a card and use **我的卡片** to create a document.
4. Edit the new Markdown file with **编辑文档** and press Ctrl/Cmd+S to refresh the preview.

## 构建安装包

```bash
npm ci
npm run tauri build -- --bundles nsis,msi        # Windows
npm run tauri build -- --bundles deb,appimage    # Linux
```

默认输出到工作区根目录 `target/release/bundle/`；设置了 `CARGO_TARGET_DIR` 时输出到 `$CARGO_TARGET_DIR/release/bundle/`。`dist/` 被 Git 忽略，新克隆的仓库不包含本地构建的安装包。Windows 运行 `Heron_<version>_x64-setup.exe` 或 `.msi`；Linux 用 `sudo apt install ./Heron_<version>_amd64.deb`，AppImage 先 `chmod +x` 再运行。

GitHub Actions 在手动触发或推送 `v*` 标签、且 Windows 与 Linux 检查都通过后构建 deb 与 AppImage 并上传到该次运行的 Artifacts；只上传 artifact，不创建 Release 或发布安装包，下载后仍需在目标环境安装验收。版本号以 `package.json`、`Cargo.toml` 与 `src-tauri/tauri.conf.json` 为准，细节见 [Linux CI 说明](docs/linux-ci.md)。

## 常用命令

根目录脚本（定义见 `package.json`，Go 命令在 `services/heron-network/` 下执行）：

| 命令 | 用途 |
| --- | --- |
| `npm run typecheck` | 前端类型检查（`vue-tsc`） |
| `npm test` | 前端测试套件（Vitest + Node 测试）及窗口关闭辅助测试 |
| `npm run build` | 类型检查 + 前端生产构建 |
| `npm run tauri dev` | 启动桌面开发版（Vite + Rust + Go sidecar） |
| `npm run tauri build -- --bundles <…>` | 构建安装包（平台 bundle 见上） |
| `npm run bench:align` | 论文段落→代码候选召回基线；两组对照 fixture 为本地克隆，缺席时跳过 |
| `cargo fmt --all -- --check` | Rust 格式检查 |
| `cargo clippy --workspace --all-targets -- -D warnings` | Rust lint |
| `cargo test --workspace` | Rust 工作区测试 |
| `cargo run -p heron-desktop --bin export_bindings` | 重新生成 `frontend/src/lib/bindings.ts`（不要手改） |
| `gofmt -l .` / `go vet ./...` / `go test ./...` | Go sidecar 格式、vet 与测试 |

真实窗口 E2E 是手动检查，不是 CI 任务：先以隔离数据目录和 WebView2 远程调试端口启动桌面应用，再设置 `CDP_URL` 运行 `npm run test:e2e`（冒烟场景）；Windows 隔离启动脚本与各场景说明见 [tests/e2e/README.md](tests/e2e/README.md)。

## 项目结构

```text
frontend/                 Vue 3 + TypeScript 前端（Vite、Dockview、Monaco、pdf.js）
src-tauri/                Tauri 2 桌面壳与命令层
crates/
  heron-domain/           清单、参数、链接登记等领域规则
  heron-index/            Python 与 C/C++/CUDA 符号索引
  heron-exec/             Runner 启动、超时与结果校验
  heron-process/          进程 containment（Windows Job / Unix 进程组）
  heron-store/            SQLite 存储与项目 Git 状态
  heron-agent/            本地 Agent 运行时、ACP 与会话
  heron-network/          Go sidecar 的 Rust 客户端
services/heron-network/   Go sidecar（Skills / MCP 市场查询）
examples/ddpm-2d/         研究示例项目（DDPM 2D），不是插件
plugins/                  插件目录（仓库当前未捆绑插件）
scripts/                  基准脚本（如 bench-align.mjs）
tests/e2e/                真实窗口 E2E 场景
docs/                     设计、架构与子系统文档
```

## 数据与隐私

- **Local storage.** Explicit saves update project text files. The reader
  stores annotations in `theory/links.yaml` and creates Markdown documents
  in `theory/`. Unsaved text and its edit base are stored in the local WebView
  profile for draft recovery. The PDF itself is unchanged.
- **应用数据与项目分离**：设置、最近项目、运行记录等在应用数据目录（开发时可用 `HERON_DATA_DIR` 隔离，含 `config.json`、`heron.db`、`runs/`、`inputs/`、`run-markers/`）；Agent 对话历史按项目有界保存在本机。区域框大小、布局比例、阅读位置是本机界面状态，不随项目文件夹同步。
- **可选记忆在项目外**：Engram 数据默认存 `~/.engram`，启用是显式操作，不进项目文件。
- **外部调用需你触发**：Agent 只用你本机已装并配置的运行时，Heron 不登录不托管凭据；外部链接仅 `http/https/mailto` 交系统浏览器打开。

## 开发说明

从这里开始：[AGENTS.md](AGENTS.md)（入口）、[代码标准](docs/code-standards.md)、[架构说明](docs/architecture.md)、[子系统文档](docs/subsystems/README.md)、[经验教训](LESSONS.md)、[Bug 修复流程](docs/bug-fix.md)、[插件协议](docs/plugin-spec.md)。产品与界面意图见 [PRODUCT.md](docs/PRODUCT.md) 与 [DESIGN.md](docs/DESIGN.md)；平台验证清单见 [Windows 验证清单](docs/windows-checklist.md) 与 [Linux CI](docs/linux-ci.md)。

---

Heron 仍处于早期（0.0.x），接口与数据格式可能调整。问题与想法欢迎开 issue。
