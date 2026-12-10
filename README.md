# Heron

> 先把原理读懂，再让代码跑起来。

Heron 是一个本地优先的科研工作台：把论文、理论笔记、源代码和实验放到同一屏，用**引文锚点**和**同色区域**把「原理」与「实现」逐段对应起来。对应关系由你亲手确认、随项目保存，AI 只负责提出草稿。

![统一工作区：左侧理论文档，右侧源码，同一概念两侧同色](docs/images/workspace.png)

## 为什么做它

读一篇论文、对照一份开源实现，现在的流程通常是：PDF 阅读器、IDE、终端、浏览器来回切换，靠记忆和搜索把「这段公式」和「那几行代码」连起来。换台机器、过一个月，这些连接就丢了。

Heron 把这件事变成项目的一部分：

- **一边论文，一边代码**。理论为主或代码为主，两个窗格独立保留标签，分隔条随手拖。
- **选中即关联**。在论文里框一段文字建「原理区域」，在代码里选一段建关联；反过来也行：在代码里选好一段，点「关联代码」从全项目的区域里挑一个挂上去。区域颜色同时出现在文档高亮和代码行上，扫一眼就知道对应哪几段。区域可随时改类型、改名、写摘要、设上级区域（目录按层级缩进）、把两个区域合并成一个、在区域内部按选区拆成两段，或连同关联一起删除；文档工具栏的「总览」按文档列出全项目的区域、关联和证据覆盖，点一条就跳回原文对应段落；切到「代码」页签则能看出哪些代码文件被原理覆盖、哪些还没关联，点一行直接打开源码；有已忽略或未归入区域的关联时，还会出现「复核」页签统一列出，可直接恢复或删除。
- **关联失效时会被提醒，而不是被删掉**。代码行号变化时按选中文本自动找回新位置；真正失效的关联保留颜色、改成虚线并进入复核列表，等你复核。每条关联可标注为「实现 / 假设 / 验证 / 注意 / 参考」、补备注、挂上实验产物作为证据（图片证据可直接在应用内预览）；复核抽屉里能查看全部关联、即时改类型，并把当前文档的对齐关系（含证据路径）一键复制为 Markdown 摘要或导出成文件；区域和关联的每次改动都能 Ctrl/Cmd+Z 撤销、Ctrl/Cmd+Shift+Z 重做。
- **论文不只是 Markdown**。文本型 PDF 直接在原文上阅读、选区、建关联；扫描件可以先浏览，OCR 在路线图上。
- **本地优先**。项目文件、关联登记都留在你自己的文件夹里（`theory/links.yaml`），阅读不依赖云端。

![PDF 论文的书签目录带页码、标出当前章节，工具栏同步显示读到第几页](docs/images/pdf-paper.png)

![文档内查找：所有命中同时着色，回车逐个跳转](docs/images/find.png)

## 现在能做什么

- **统一工作区**：理论 / 代码双窗格，默认理论 55% / 代码 45%，也可切换为代码为主（理论 45% / 代码 55%），按项目和模式分别记忆拖动位置。
- **理论阅读**：Markdown 支持 KaTeX 公式和章节目录（目录会标出当前读到的章节），并记住每篇文档的阅读位置；重开应用会回到上次读的文档，Markdown 还会恢复滚动位置。文本型 PDF 可以直接选中文字；带内嵌书签的 PDF，点「目录」能看到章节页码和当前所在章节，跳过去就落到对应页；工具栏同步显示当前页码；文档内 Ctrl/Cmd+F 可直接查找，Markdown 和 PDF 文本层都支持，所有命中会同时标出，换行断开的连字符单词也能查到，回车逐个跳转。论文里的引用和 URL 可以直接点：内部引用跳到对应位置，外部链接交给系统浏览器；PDF 页面按需绘制，右下角可缩放（或 Ctrl+滚轮，50%–300%），缩放后区域颜色和查找仍然有效，已用双栏论文验证。
- **原理区域与关联**：从选区创建区域（可命名、分层），把代码区间关联到区域；区域色在 Markdown、PDF 文本层、Monaco 代码行三处一致；失效关联有专门的复核入口。理论文档选中文字、复核抽屉里的关联行都可以右键操作（复制、建区域、关联代码、打开代码、忽略或删除），`Shift+F10` 或菜单键同样可用，删除需要二次确认。
- **双栏联动**：代码为主时光标进入关联区间会定位到理论区域；理论为主时滚动到区域会定位代码，手动滚代码可暂停并一键恢复跟随。源码标题栏会列出当前行对应的原理区域，点一下就能跳回原文。代码选区右键、`Shift+F10` 或菜单键会打开双向菜单：复制代码、复制 `code/ddpm.py:L3-L5` 这样的项目相对位置、定位或编辑已有理论关联、按已保存区域检索/手动选择建立关联、让本地 Agent 对照原理；理论选区反向提供打开和编辑代码关联、建区域、关联代码。空选区保留 Monaco 原生菜单。已知限制：WebView2 下 Monaco 菜单里的原生 Copy 不写入系统剪贴板，`Ctrl+C`、菜单里的「复制代码」和「复制代码位置」正常。
- **项目导航**：项目树、全局搜索（`Ctrl/Cmd+K`，可搜文件、论文 PDF、原理区域和正文内容，命中代码直接跳到对应行）、Python 算法索引（解析 docstring、理论链接与测试引用）。项目树支持右键打开、复制路径、展开或刷新目录，也可以用 `Shift+F10` 或菜单键操作。
- **Coding Agent 面板**：接入本地 ACP 代理，把项目根、当前文件、选区与理论文档作为上下文；权限策略可选。模型、思考强度和高级 ACP 参数按本地代理分别保存；重新打开设置时优先恢复已保存的思考强度，发现会话的默认值、发现失败或设置读取失败都不会把它覆盖。对 Agent 返回的单文件修改，可以在 Diff 下点击「应用修改」：后端只接受项目内普通文件，拒绝路径逃逸、受保护文件和旧文本冲突，成功后刷新当前编辑器、项目树和理论关联；不会自动应用整组提议，也不会提交代码。
- **找实现与 AI 草稿**：选中区域后在底栏一键本地检索候选实现（名称/路径/docstring 术语重叠，附命中理由，可跳转或直接关联）；也能对全部未绑定区域批量找实现，逐条或一键采纳；配置本地 Agent 后，还可以让 AI 一次为所有未绑定区域各出一份草稿，或返回"论文引文 ↔ 代码区间 + 依据"的草稿，逐条采纳或忽略；选中一段点「问原理」，Agent 会解释这段文字并在有区域关联时对照代码。
- **AI 分区**：点标题栏的「AI 分区」，本地 Agent 会把当前论文按论证结构划成若干语义区域，附类型、名称和一句话摘要；选中一整节时只分区这一节。重复章节会保留选中位置，草稿定位不到原选段时要求复核，不会凭相同文字跳到别处。逐条「采纳」或「全部采纳」后才落盘，颜色自动分配。Markdown 与文本型 PDF 都支持。
- **项目实验**：项目里的 `experiments/experiment.yaml` 声明 Runner、参数、输出和校验；实验页读取真实配置，运行、取消、结果校验、指标与产物都走后端记录。一个项目同时只允许一个实验；切换或关闭项目会先完成进程清理，清理无法确认时项目保持锁定并给出恢复路径。长文本和 JSON 指标会独占一行并自动换行，不截断数值。

![真实 Linux 桌面中的 DDPM 实验：运行完成、校验通过，指标与产物均来自后端记录](docs/images/experiments-linux.png)

![实验指标：长 JSON 自动换行，数值完整可读](docs/images/experiment-metrics.png)

![对齐总览：按文档列出区域、关联和证据，切到「代码」页签看哪些文件已被原理覆盖](docs/images/alignment-overview.png)

![项目树右键菜单：打开文件、复制项目路径，键盘可操作](docs/images/context-menu.png)

![关联行右键菜单：打开代码、打开复核、忽略提醒或删除，删除需二次确认](docs/images/association-context-menu.png)

![代码编辑器右键菜单：复制代码位置会写入项目相对行号，例如 code/ddpm.py:L6-L6](docs/images/code-location-menu.png)

![代码选区菜单：复制、复制代码与位置、定位或建立理论关联，也可以交给本地 Agent 对照](docs/images/selection-context-menu.png)

![理论选区菜单：复制、打开和编辑关联、建区域，或把引用与代码上下文交给本地 Agent](docs/images/theory-selection-menu.png)

![AI 分区：论文被划成带类型与摘要的区域草稿，可逐条或一键采纳](docs/images/ai-partition.png)

![重复章节分区验收：只把第二个相同段落纳入区域，第一处保持不变](docs/images/partition-duplicate-scope.png)

![Agent 提议修改：真实 ACP 会话返回未应用 Diff，确认后写入新文件并刷新项目树与编辑器](docs/images/agent-apply.png)

![选中区域后，本地 Agent 返回带依据的对应草稿，逐条采纳](docs/images/ai-drafts.png)

## 还没做

扫描件 OCR、多人协作、插件市场集成仍在路线图上。缺口会明确标出来，不模拟未实现的功能。

## 快速开始

依赖：Rust 1.100.1+、Node.js 24.15+（不支持 25.x；CI 固定 24.22.3）、Python（带 NumPy/Matplotlib，实验用）、Go（构建网络 sidecar 时需要）。Windows 需要 WebView2 运行时；Linux 需要 WebKitGTK 4.1（`libwebkit2gtk-4.1-0`）与中文字体（如 `fonts-noto-cjk`），缺字体时界面的中文会显示成方框。Linux 的项目实验还要求可用的 `systemd --user` 会话（`systemctl --user`/`systemd-run`）；没有时实验会明确报错而不是假装启动。

```bash
npm install
npm run tauri dev      # 启动桌面应用（Vite + Rust）
```

打开一个本地项目文件夹即可；没有现成项目时，在开始界面点「新建项目」，Heron 会生成 `project.yaml` 和 `code/`、`theory/`、`papers/`、`experiments/` 等目录。项目约定目录：`code/`（算法实现）、`theory/`（Markdown 理论文档）、`papers/`（PDF 论文）、`experiments/`（实验脚本）、`data/`。

带自己的论文和仓库：点「导入文件夹」选中仓库所在的文件夹，Heron 会在原地补一个 `project.yaml` 后直接打开，不移动、不复制任何文件，论文 PDF 也照常阅读。导入时会自动识别放源码的目录：有 `code/` 就用 `code/`，否则从顶层目录里挑出含源码的那些（比如 `src/`、`models/`），写进 `project.yaml` 的 `code_roots`；算法索引、找实现和代码覆盖统计都按这份清单来，想调整直接改这一行。打开后按句选中论文里的一个步骤 → 建区域 → `问 AI`，草稿会给出代码区间与依据，逐条复核即可。也可以直接点「AI 分区」，让 Agent 先给出整篇的草稿区域，再逐条确认。

## 构建安装包

需要先按要求装好 Rust 1.100.1、Node.js 24.15+（不支持 25.x）和 Go。Windows 与 Linux 的安装包分别构建：

```bash
npm ci
npm run tauri build -- --bundles nsis,msi        # Windows
npm run tauri build -- --bundles deb,appimage    # Linux
```

默认安装包输出到工作区根目录的 `target/release/bundle/`；如果设置了 `CARGO_TARGET_DIR`，则输出到 `$CARGO_TARGET_DIR/release/bundle/`。本地构建的 0.0.64 安装包与 `SHA256SUMS.txt` 已复制到 `dist/releases/0.0.64/`；0.0.51–0.0.63 的安装包仍保留。`dist/` 被 Git 忽略，因此新克隆的仓库不包含这些文件。Windows 直接运行 `Heron_<version>_x64-setup.exe` 或安装 `.msi`；Linux 用 `sudo apt install ./Heron_<version>_amd64.deb`，AppImage 先 `chmod +x` 再运行。Linux 需要 WebKitGTK 4.1 与中文字体。

GitHub Actions 在手动触发或推送 `v*` 标签时，会在 Windows 检查和 Linux 检查都通过后构建 deb 与 AppImage，并以 `Heron_<version>_amd64.deb`、`Heron_<version>_amd64.AppImage` 上传到该次 run 的 Artifacts。CI 固定 Node `24.22.3`、Go `1.26.11`、Rust `1.100.1`、Python `3.13.18`。工作流只上传 Actions artifact，不创建 tag/release，也不发布安装包；下载后仍需在目标 Linux 环境安装或启动验收。

## 开发与测试

```bash
npm run typecheck      # vue-tsc
npm run test           # vitest + node:test（前端）
npm run bench:align    # 论文段落→代码候选的召回基线（可重跑）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

真实窗口 E2E 是手动检查，不是 CI 任务：先以 WebView2 远程调试端口启动桌面应用，再设置 `CDP_URL` 运行 `npm run test:e2e`，步骤见 [tests/e2e/README.md](tests/e2e/README.md)。

每个可见功能都要在真实桌面窗口里验证过才进入发布。0.0.64 的 Windows NSIS 已隔离安装并核对 `0.0.64` 版本与 `heron-network.exe`；机器上同时运行着其他 Heron 实例，安装目录程序会因单实例锁立即退出，因此界面验收使用同一提交、仅更改应用 identifier 的 release 构建：真实 ACP fixture 返回未应用的 Diff，点击「应用修改」后已有文件精确写入 `a = 2`，新文件出现在项目树和编辑器且没有继承上一张卡片的红线，外部改写 `a = 9` 后冲突保留磁盘内容，页面无异常。Linux 的 deb 与 AppImage 均已启动并显示中文界面；本次没有在 Linux 上完成 ACP 应用验收。0.0.63 的 Windows NSIS 已安装并核对 sidecar；独立构建中代码选区菜单可用，「复制代码与位置」写入 `code/ddpm.py:L8-L8`，DDPM 20 步实验成功（`project-1796158919785-7580`，验证通过、4 项产物）。Linux 上 deb 安装后 20 步实验成功（`project-1796159092659-2273`，验证通过、4 项产物），AppImage 解包后也完成了 20 步实验（`project-1796159170789-2718`，验证通过、4 项产物）。Windows MSI 已构建并核对内容，但未做提权安装；AppImage 未验证 FUSE 挂载路径。0.0.62 及更早版本的发布证据仍然保留。取消运行后的进程树清理由 Windows Job Object 与 Linux systemd scope 的自动化测试覆盖。

CI coverage and Linux runner dependencies: [Linux CI](docs/linux-ci.md).

Windows 上的人工验证项见 [Windows 验证清单](docs/windows-checklist.md)。项目结构与约定见 [AGENTS.md](AGENTS.md)、[架构说明](docs/architecture.md)、[子系统文档](docs/subsystems/README.md) 与 [经验教训](LESSONS.md)。

## 路线图

1. **运行证据联动**：把一次实验的运行记录自动挂成关联证据，让原理、实现和证据互相对得上。
2. **扫描件与混合文档**：扫描 PDF 的 OCR（当前只能浏览），以及论文图表区域的引用。
3. **实验编排**：多实验并行、运行比较和定时复跑。
4. **关联编辑**：跨文档复核。
5. **插件与市场**：把外部技术接入工作台。

---

Heron 仍处于早期（0.0.x），接口与数据格式可能调整。问题与想法欢迎开 issue。
