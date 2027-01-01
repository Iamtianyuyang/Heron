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
# 全量检查：覆盖情况、上行依赖、crate 依赖方向、归位差距
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml

# 重新生成 files.tsv（改了 zones/overrides/layers 之后）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --classify

# 重新生成 modules.tsv（文件体量、跨 crate 深层导入、依赖环、孤儿文件）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --inventory

# 模块边界门禁：超过 800 行、深层导入、依赖环、孤儿文件任一出现即失败
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --inventory --strict

# 全量拦截，含归位差距（CI 使用；基线已清空）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --strict

# 用当前违规重写基线（现在是空文件，只剩注释）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --baseline-write

# 自检：在临时目录造一棵反向依赖的小树，确认检查器真的会报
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

**当前实测**（589 个源码文件，`tools/` 下两个检查器也算在内）：

| 指标 | 数量 |
| --- | --- |
| 超过 600 行 | 60 |
| 超过 800 行 | 42 |
| 超过 1000 行 | 33 |
| 跨 crate 深层导入 | 241 |
| crate 依赖环 | 0 |
| 未声明文件 | 0 |

241 条深层导入集中在 `heron_domain::links` 99、`heron_app::settings` 43、`heron_domain::paths` 21、
`heron_app::session` 15、`heron_store::workcopy` 12、`heron_domain::selection` 10、
`heron_app::inspector` 9。其中 68 条的目标名在 crate 根上本来就有重导出，改引用即可；
其余 173 条（52 个不同路径）要先在对应 `lib.rs` 补 `pub use`。

整改顺序：先补重导出、只改引用路径，按 crate 一提交；再按体量清单拆文件。门禁暂不接
`--strict`——现在 42 个文件超 800 行、241 条深层导入，接上就是全红；清到 0 之后再把
`--inventory --strict` 加进 CI。

## 检查报三类问题

- **硬违规**：上行依赖（低层引用高层）、crate 依赖方向反了、位置规则没覆盖某个源码文件。
  这一类会让 CI 失败。
- **归位差距**：职责层与位置层不一致——文件该搬还没搬。迁移期间可见，`--strict` 时算失败。
- **提示**：zones/overrides 表里没有对应文件的条目（表过期了）。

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
