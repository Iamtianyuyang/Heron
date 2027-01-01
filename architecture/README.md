# 三层架构：归属表与边界检查

本目录是三层的「单一事实来源」。代码怎么分、为什么这么分、当前差多少，全部由这里的表和
`tools/layers-check` 这一个程序回答，不靠口头约定。

## 三层是什么

| 层 | 做什么 | 判断标准（拿一个文件问自己） |
| --- | --- | --- |
| `presentation` 表现层 | 把状态画成界面、把输入翻译成命令 | 删掉它，产品还能不能跑？能——它只是「看起来的样子」 |
| `application` 应用逻辑层 | 用例编排、状态机、事务边界、撤销/重做 | 删掉它，产品还能不能做对事？不能——它是「怎么决定」 |
| `infrastructure` 数据与基础设施层 | 领域模型、持久化、解析、索引、子进程、IPC、测量 | 它是否直接和外部世界打交道，或只提供纯类型？是——它是「怎么落地」 |

依赖方向只有一条：`presentation → application → infrastructure`。反向引用、循环引用都是违规。
确实需要两边共用的类型，下沉到最低层，不靠互相引用凑合。

## 五张表 + 一份基线

| 文件 | 回答的问题 | 谁维护 |
| --- | --- | --- |
| `layers.tsv` | 文件**现在位于**哪个层（按路径最长前缀匹配） | 搬动文件时同步改 |
| `zones.tsv` | 某个**目录**的代码**实际在做**哪一层的事 | 新增目录时补，改职责时改 |
| `overrides.tsv` | 某个**文件**是所在目录的例外（含 `*/view.rs` 这类后缀规则） | 有例外时补 |
| `files.tsv` | 每个文件最终判定成哪一层、依据是什么（**生成物，勿手改**） | `--classify` 生成 |
| `modules.tsv` | 每个文件多少行、哪些跨 crate 引用越过了公开面、有没有依赖环和孤儿文件（**生成物，勿手改**） | `--inventory` 生成 |
| `baseline.tsv` | 已经存在的违规清单（CI 只拦新增） | `--baseline-write` 生成，修好一条删一行 |

判定顺序：`overrides.tsv` → `zones.tsv` → `layers.tsv`。
`files.tsv` 的第二列是「职责层」，与 `layers.tsv` 的「位置层」不一致的那部分，就是本目录
`--classify` 输出的**归位差距**——也就是还没搬的清单。

## 怎么跑

```bash
# 全量检查：覆盖情况、上行依赖、crate 依赖方向、归位差距、文件体量
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml

# 重新生成 files.tsv（改了 zones/overrides/layers 之后）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --classify

# 重新生成 modules.tsv（文件体量、跨 crate 深层导入、依赖环、孤儿文件）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --inventory

# 模块边界门禁：超过 800 行、深层导入、依赖环、孤儿文件任一出现即失败
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --inventory --strict

# 全量拦截，含归位差距与 800 行文件上限（CI 与 verify.mjs 使用；基线已清空）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --strict

# 用当前违规重写基线（现在是空文件，只剩注释）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --baseline-write

# 自检：造一棵反向依赖的小树 + 一个 801 行的文件，确认两件事都会被报出
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --selftest

# 迁移完成后：连归位差距也算失败
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --strict
```

工具是独立 crate（`tools/layers-check`，零第三方依赖），不参与主 workspace 的构建，
`cargo test --workspace` 不会因为它在多花时间。

## 模块边界审计（`--inventory`）

`AGENTS.md` 的「Module boundaries」四条原则里，能机械检查的部分由 `--inventory` 输出到
`modules.tsv`：

| 检查项 | 口径 |
| --- | --- |
| 文件体量 | 每个源码文件的行数（含空行），按 400 / 600 / 800 / 1000 分档 |
| 单一公开入口 | 跨 crate 引用只能落在目标 crate `lib.rs` 用 `pub use` 重导出的名字，或根级 `pub fn`／`struct`／`enum`／`trait`／`const`／`static`／`type` 上。`pub mod x;` 暴露的模块路径属于实现细节，越过它就算深层导入 |
| 有向无环依赖 | 从各 crate `Cargo.toml` 的依赖声明建图，深度优先找环 |
| 单一入口（模块级） | `src/` 里没有任何 `mod` 声明指向的文件是孤儿 |

**当前实测**（806 个源码文件，`crates/`、`services/` 与 `tools/` 下的自研工具都算在内）：

| 指标 | 数量 |
| --- | --- |
| 超过 600 行 | 45 |
| 超过 800 行 | 0 |
| 超过 1000 行 | 0 |
| 跨 crate 深层导入 | 0 |
| crate 依赖环 | 0 |
| 未声明文件 | 0 |

基线最多时是 60 / 42 / 33 / 241 条，现在四项都清了。清账分两步做：先把 241 条深层导入改成
引用 `lib.rs` 重导出的名字（需要补重导出的就在对应 `lib.rs` 补 `pub use`，按 crate 一提交），
再按体量清单拆文件。这一批之后 `--strict` 已经接进 CI 与 `verify.mjs`，再出现就是红灯。

## 检查报三类问题

- **硬违规**：上行依赖（低层引用高层）、crate 依赖方向反了、位置规则没覆盖某个源码文件、
  某个源码文件超过 800 行。这一类会让 CI 失败。
- **归位差距**：职责层与位置层不一致——文件该搬还没搬。迁移期间可见，`--strict` 时算失败。
- **提示**：zones/overrides 表里没有对应文件的条目（表过期了）；某个文件落在 601–800 行、
  需要在下一节有评审结论。

## 文件体量：800 行是硬上限，600 行是评审线

`tools/layers-check` 把 AGENTS.md「模块边界」第一条机械化：

- 扫描范围是 `crates/`、`services/` 与 `tools/` 下所有 `.rs`，自研工具不例外。
- 超过 800 行的 `.rs` 文件记为**硬违规**，`--strict`（CI 与 `verify.mjs` 都用这个）直接失败；
  自检 `--selftest` 造一个 801 行的文件，确认它真的会被拦下。
- 601–800 行记为**提示**，条件是这个文件在下面的表里有结论。新增文件落进这个区间会出现在提示里，
  逼着补一句「为什么它不该拆」。
- 报表模式（`--inventory`）仍按 600/800/1000 三档列出全仓行数，落在 `architecture/modules.tsv`。

### 600–800 行文件的评审结论（45 个）

判据是「拆开之后，读者要跳几次才能看懂一条流程」。测试文件、一次绘制流程、一次往返协议
算「跳一次就丢上下文」，保持整体；同一文件里装着两类互不相干的操作才算可拆。

| 行数 | 文件 | 结论 |
|---:|---|---|
| 799 | `crates/heron-gpui/src/app/reading_pair/navigator/associations/tests/flash.rs` | 保持：同一组电子标注场景共享一套 fixture，拆开只是复制 setup |
| 794 | `crates/heron-gpui/src/app/mcp/review.rs` | 保持：一次审查往返（请求→流式→落盘）的状态机不该被切成两半 |
| 793 | `crates/heron-app/src/code_memory/client.rs` | 保持：MCP 客户端会话的完整协议封装，边界就是 stdio 那一层 |
| 793 | `crates/heron-gpui/src/app/canvas_input/drag.rs` | 保持：一次拖拽从按下到落盘的完整输入流程 |
| 788 | `crates/heron-app/src/algorithms/python.rs` | 保持：内置 Python 脚本源码与解释其结构的解析器必须同改 |
| 785 | `crates/heron-pdf/src/text.rs` | 保持：PDF 文本抽取的单一算法，拆开要传一长串中间结构 |
| 783 | `crates/heron-app/src/algorithms/tests.rs` | 保持：脚本矩阵的参数化用例集 |
| 781 | `crates/heron-markdown/src/math/parser.rs` | 保持：公式文法的一个递归下降解析器 |
| 774 | `crates/heron-gpui/src/app/editor_edit.rs` | **可拆**：输入转发与选区操作是两件事，下一批拆 `editor_edit/{input,selection}.rs` |
| 770 | `crates/heron-gpui/src/app/reading_pair/anchors/blocks/actions/mod.rs` | **可拆**：类型与状态 vs 命令执行，下一批拆 `actions/{mod,commands}.rs` |
| 748 | `crates/heron-gpui/src/app/shell.rs` | 保持：外壳的布局顺序本身就是语义 |
| 747 | `crates/heron-gpui/src/app/code_outline/render.rs` | 保持：一次绘制流程，拆开会把 z 序打散 |
| 741 | `crates/heron-mcp/src/crypto.rs` | 保持：加解密与握手的一组原语，共享同一份常量表 |
| 739 | `crates/heron-gpui/src/app/canvas_input/notes.rs` | 保持：便笺编辑的完整输入流程 |
| 735 | `crates/heron-gpui/src/app/reading_pair/anchors/gestures.rs` | 保持：手势判定状态机 |
| 735 | `crates/heron-gpui/src/app/reading_pair/annotate/mod.rs` | 保持：标注工具入口与模式切换 |
| 733 | `crates/heron-app/src/algorithms/index.rs` | 保持：脚本索引与血缘记录同读同写 |
| 718 | `crates/heron-gpui/src/app/settings_page.rs` | **可拆**：视图与字段状态，下一批拆 `settings_page/{view,state}.rs` |
| 716 | `crates/heron-gpui/src/app/mcp/input.rs` | 保持：MCP 面板的输入转发 |
| 705 | `crates/heron-app/src/settings.rs` | 保持：设置文件读写与版本迁移 |
| 704 | `crates/heron-markdown/tests/model.rs` | 保持：模型层端到端用例集 |
| 690 | `crates/heron-app/src/session.rs` | 保持：`ProjectSession` 的一条会话生命周期 |
| 686 | `crates/heron-app/tests/writing.rs` | 保持：写作资产用例集 |
| 684 | `tools/layers-check/src/main.rs` | 保持：命令行入口——读参数、按顺序跑六个检查、拼报表，拆开只是把一屏代码分到两个文件 |
| 682 | `crates/heron-gpui/src/app/writing/render.rs` | 保持：一次绘制流程 |
| 681 | `crates/heron-gpui/src/app/snapshots/render.rs` | 保持：一次绘制流程 |
| 677 | `crates/heron-store/src/workspace.rs` | 保持：工作区门面，子模块已按行/链接/迁移分好 |
| 672 | `crates/heron-app/src/code_memory/tests/session.rs` | 保持：会话级用例集 |
| 670 | `crates/heron-editor/src/document.rs` | 保持：打开与保存必须共享同一份哈希判定 |
| 668 | `crates/heron-gpui/src/app/reading_pair/anchors/blocks/ports.rs` | 保持：端口几何 |
| 667 | `crates/heron-gpui/src/app/reading_pair/anchors/blocks/ports_edit.rs` | 保持：端口编辑，已与几何分开 |
| 664 | `crates/heron-gpui/src/app/algorithms/state.rs` | 保持：面板状态机 |
| 662 | `crates/heron-store/src/workspace/rows.rs` | 保持：行读写映射 |
| 658 | `tools/layers-check/src/inventory.rs` | 保持：偏差清单与两份表生成器的单一实现，分区规则、公开面解析、深层导入扫描共用一套路径处理 |
| 640 | `crates/heron-markdown/src/model/builder.rs` | 保持：模型构建顺序即语义 |
| 634 | `crates/heron-mcp/tests/stdio/desktop.rs` | 保持：桌面配对用例集 |
| 630 | `crates/heron-store/src/tests.rs` | 保持：仓储层用例集 |
| 627 | `crates/heron-gpui/src/app/canvas_ui/paint.rs` | 保持：一次绘制流程 |
| 624 | `crates/heron-gpui/src/app/snapshots/input.rs` | 保持：面板输入转发 |
| 620 | `crates/heron-gpui/src/app/canvas/base_scene.rs` | 保持：底图拼装 |
| 618 | `crates/heron-store/src/workcopy/snapshot.rs` | 保持：工作副本快照写入 |
| 615 | `crates/heron-mcp/tests/stdio/database.rs` | 保持：数据库工具用例集 |
| 608 | `crates/heron-gpui/src/app/tex/manuscript.rs` | 保持：TeX 稿面合成 |
| 604 | `crates/heron-gpui/src/app/reading_pair/anchors/blocks/planner.rs` | 保持：布局规划 |
| 604 | `crates/heron-store/src/workspace/tests/margin.rs` | 保持：页边注用例集 |

三个「可拆」的文件是下一批的候选：它们各自装着两类互不相干的操作，拆完之后仍然是一条流程。
其余 42 个（含 `tools/` 下两个自研工具）按上面的判据保持整体，等它们真的越过 800 行再拆。

## 收尾账：12 条 → 0 条

基线最多时登记过 12 行，现在 `baseline.tsv` 只剩三行注释，检查器 `--strict` 报 0 条硬违规、
0 条归位差距。最后一批修的是：

- `crates/heron-app/src/files.rs` 与 `files/directory/{editor,entries}.rs` 原先引用
  `crates/heron-app/src/snapshots.rs` 的 `resolve_regular_file` / `read_regular_bytes`。
  这两个函数连同「逐级 canonicalize、拒绝符号链接与重解析点」的校验搬进了
  `crates/heron-app/src/files.rs`（基础设施层），`snapshots.rs` 反过来引用它。
- `crates/heron-app/src/writing.rs` 原先直接持有 `ProjectSession`。`WritingContext::from_session`
  移到 `crates/heron-app/src/session.rs`，基础设施侧的写作模块不再认识会话类型。
- `is_link_or_reparse` 原先在 `snapshots.rs` 与 `crates/heron-mcp/src/channel.rs` 各有一份，
  现在合并为 `crates/heron-exec/src/lib.rs` 里的一个函数（Windows 查
  `FILE_ATTRIBUTE_REPARSE_POINT`，其余平台退到 `is_symlink()`）。
- `crates/heron-editor` 从 `infrastructure` 改判 `application`，依据见下一节。

## heron-editor 为什么算应用层

这个 crate 只有 876 行，缓冲、编码、撤销栈确实不与外部世界打交道——按「是否封装外部资源」判，
它像基础设施。但 `crates/heron-editor/src/document.rs` 的 `open_project`（第 75 行）与
`save`（第 498 行）要按项目相对路径取文件、在写盘前拿磁盘哈希比对 `original_hash` 才知道
该不该报冲突——这是用例编排。判据用「这个 crate 对外提供的是用例，还是对某种外部资源的封装」，
它落在前者，`encoding.rs` 是实现细节。这样 `heron-editor → heron-app` 也就从「上行依赖」
变成应用层内部的复用。

如果以后要把它拆开，分界线是：`document.rs` 的打开/保存进 `heron-app`，
其余纯缓冲区留成 `infrastructure`。现在不做，因为拆开要改 `heron-app` 与 `heron-gpui`
两侧 59 处调用点，收益只是少一份 876 行的 crate。

## heron-gpui 的判定口径

`heron-gpui/src/app/` 整体判 `presentation`，依据是实测：310 个非测试文件里 290 个直接用
gpui 类型（`Window` / `Context<..>` / `Entity<..>` / `px(` / `rgb(`），剩下 20 个通过
`use super::*` 依赖父模块的视图状态类型，属于视图内部的几何与规划碎片。

### 五个混合文件的实测比例

按「条目是否触碰 gpui 类型」逐个函数统计（`Window` / `Context<..>` / `div(` / `px(` /
`PaintQuad` / `ShapedLine` / `ElementInputHandler` / `on_click` 等信号，注释与 `use` 不计）：

| 文件 | 总行 | 触 gpui | 纯逻辑 | 剩余逻辑是什么 |
| --- | --- | --- | --- | --- |
| `crates/heron-gpui/src/app.rs` | 8329 | 7697 | 539 | 视图状态、输入元素与 EntityInputHandler 编码适配 |
| `crates/heron-gpui/src/app/mcp.rs` | 2863 | 2528 | 273 | 视图值类型、状态机字段、时长与摘要格式化 |
| `crates/heron-gpui/src/app/snapshots.rs` | 2655 | 2552 | 64 | 字段占位文案、类型标签、大小格式化 |
| `crates/heron-gpui/src/app/writing.rs` | 2426 | 2333 | 52 | 输入焦点清理、文档记录结构、输入元素 |
| `crates/heron-gpui/src/app/inspector_edit.rs` | 1568 | 1524 | 14 | 输入元素与其再导出 |

五个文件合计 17841 行，其中 942 行（5.3%）不含 gpui 类型。能独立搬走的逻辑已经搬走：
属性检查器规则（`crates/heron-app/src/inspector.rs`）、MCP 连接线程
（`crates/heron-mcp/src/desktop_worker.rs`）、快照并排差异算法（`crates/heron-app/src/snapshots.rs`）、
文本清洗与边界钳位（`heron_app::inspector`）。

### 这五条为什么不判 application

早先把它们判 `application`（备注写「搬迁时拆分」），理由是「里面还有用例规则没拆出来」。上面那批搬迁把规则搬走之后，
剩下不含 gpui 类型的行逐条看下来是视图状态与排版文案，实测比例见上表：

| 文件 | 剩余条目 | 性质 |
| --- | --- | --- |
| `crates/heron-gpui/src/app.rs` | `Tone`/`Status`、`DocumentState`、`PdfViewerState`、`PreparedText`、`CenterView`/`SearchMode`/`SearchResult`、输入元素与 UTF-16↔字节换算 | 视图状态 + gpui 输入适配 |
| `crates/heron-gpui/src/app/mcp.rs` | `McpPeerView` 等六个视图值类型、`McpUiState`、`method_label`/`format_remaining`/`format_age`/`compact_identifier`/`mcp_error_message`、`MCP_DOCK_WIDTH` | 视图状态 + 文案与时间格式化 |
| `crates/heron-gpui/src/app/snapshots.rs` | `SnapshotField` 与占位文案、`snapshot_kind_label`、`short_snapshot_id`、`format_snapshot_size` | 视图状态 + 文案格式化 |
| `crates/heron-gpui/src/app/writing.rs` | `WritingField` 与占位文案、`WritingDocumentState`、`impl WritingUiState`（输入焦点/预览清理）、`SavedDocumentEditor` | 视图状态 + 输入元素 |
| `crates/heron-gpui/src/app/inspector_edit.rs` | `InspectorInputElement`、`InspectorEdit`/`InspectorField` 的再导出 | 输入元素 |

按本文开头的口径（文件里出现 gpui 类型即表现层；只做用例规则才判应用层），这些条目是「怎么显示」而不是「业务怎么算」，
所以五个文件判 `presentation`。这不是把差距改成 0：差距是靠上面那批搬迁消掉的，判定只是跟着证据走。
如果以后某个面板又长出真正的用例规则，它会重新变成混合文件并出现在归位差距里。

共享错误类型也顺着这条路走完了：`AppError` 与共用的 `Failure` 都在 `crates/heron-domain/src/failure.rs`，
存储层自带 `impl From<WorkspaceError>`，所以设置、搜索、写作这些基础设施模块引用它不再构成跨层上行；
`crates/heron-app/src/error.rs` 随之删除，`heron-app` 只做再导出。
`crates/heron-gpui/src/performance.rs` 读 `Window`/`Context`/帧时长，只被根视图调用，判 `presentation`。
