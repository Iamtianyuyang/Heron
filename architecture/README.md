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

## 四张表 + 一份基线

| 文件 | 回答的问题 | 谁维护 |
| --- | --- | --- |
| `layers.tsv` | 文件**现在位于**哪个层（按路径最长前缀匹配） | 搬动文件时同步改 |
| `zones.tsv` | 某个**目录**的代码**实际在做**哪一层的事 | 新增目录时补，改职责时改 |
| `overrides.tsv` | 某个**文件**是所在目录的例外（含 `*/view.rs` 这类后缀规则） | 有例外时补 |
| `files.tsv` | 每个文件最终判定成哪一层、依据是什么（**生成物，勿手改**） | `--classify` 生成 |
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

# 只拦基线之外的新违规（CI 使用）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --baseline

# 用当前违规重写基线（迁移中途定期收窄）
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --baseline-write

# 自检：在临时目录造一棵反向依赖的小树，确认检查器真的会报
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --selftest

# 迁移完成后：连归位差距也算失败
cargo run --quiet --manifest-path tools/layers-check/Cargo.toml -- --strict
```

工具是独立 crate（`tools/layers-check`，零第三方依赖），不参与主 workspace 的构建，
`cargo test --workspace` 不会因为它在多花时间。

## 检查报三类问题

- **硬违规**：上行依赖（低层引用高层）、crate 依赖方向反了、位置规则没覆盖某个源码文件。
  这一类会让 CI 失败。
- **归位差距**：职责层与位置层不一致——文件该搬还没搬。迁移期间可见，`--strict` 时算失败。
- **提示**：zones/overrides 表里没有对应文件的条目（表过期了）。

## 已知基线之外的事实

首次生成的基线记录的是迁移开始时的状态，不代表这些违规可以接受。当前主要违规来源：

- `crates/heron-app/src/{files,writing}.rs` 引用 `snapshots` / `session`——用例类型被基础设施层
  反向依赖，需要把这些类型下沉。
- 少数 `application` 代码引用 `app::design::tokens` 与 `markdown_view`——设计令牌应当由视图注入
  或下沉为共享契约。

## heron-gpui 的判定口径

`heron-gpui/src/app/` 整体判 `presentation`，依据是实测：310 个非测试文件里 290 个直接用
gpui 类型（`Window` / `Context<..>` / `Entity<..>` / `px(` / `rgb(`），剩下 20 个通过
`use super::*` 依赖父模块的视图状态类型，属于视图内部的几何与规划碎片。

### 五个混合文件的实测比例

按「条目是否触碰 gpui 类型」逐个函数统计（`Window` / `Context<..>` / `div(` / `px(` /
`PaintQuad` / `ShapedLine` / `ElementInputHandler` / `on_click` 等信号，注释与 `use` 不计）：

| 文件 | 总行 | 触 gpui | 纯逻辑 | 剩余逻辑是什么 |
| --- | --- | --- | --- | --- |
| `crates/heron-gpui/src/app.rs` | 8397 | 7697 | 598 | 根状态机的用例决策与跨面板编排 |
| `crates/heron-gpui/src/app/mcp.rs` | 2871 | 2528 | 281 | 连接状态机、结果摘要、时长文案 |
| `crates/heron-gpui/src/app/snapshots.rs` | 2655 | 2552 | 64 | 恢复意图与选择集的状态迁移 |
| `crates/heron-gpui/src/app/writing.rs` | 2426 | 2333 | 52 | 草稿保存与导出前的字段校验 |
| `crates/heron-gpui/src/app/inspector_edit.rs` | 1568 | 1524 | 14 | 字段提交前的边界处理 |

五个文件合计 17917 行，其中 1009 行（5.6%）不含 gpui 类型。能独立搬走的逻辑已经搬走：
属性检查器规则（`crates/heron-app/src/inspector.rs`）、MCP 连接线程
（`crates/heron-mcp/src/desktop_worker.rs`）、快照并排差异算法（`crates/heron-app/src/snapshots.rs`）、
文本清洗与边界钳位（`heron_app::inspector`）。

### 为什么这五条仍计入差距

按上面写下的口径（文件里出现 gpui 类型即表现层），这五个文件应当判 `presentation`。它们仍保留
`application` 的裁决，只有一条理由：剩下的 1009 行确实是用例规则，只是还没拆出来。改判会让归位
差距从 7 降到 2，但这等于放宽验收标准，因此**不由实现者自行决定**。两条路等所有者拍板：

1. 继续拆：按文件逐个把面板状态抽成 `heron-app` 类型，抽空之后这五个文件自然成为纯视图。
2. 承认口径：`HeronApp` 是「视图 + 自己面板的状态机」，改判 `presentation`，把 1009 行登记为
   面板内待拆逻辑，差距降到 2。

另有两处共享件留在错层，与上面五个文件无关：`crates/heron-app/src/error.rs`（各层共用的错误类型，
但引用 `heron_store::WorkspaceError`，直接下沉 `heron-domain` 会形成 crate 环）与
`crates/heron-gpui/src/performance.rs`（被 `app.rs` 跨层调用的计时探针）。两条都要等阶段三
把 `src/` 拆成三层目录时一起处理。
