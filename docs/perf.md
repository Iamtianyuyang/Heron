# 性能基线

这份文档记录一次可复跑的前后对比：同样是这台机器、同一个 fixture、同一条命令，分别在
架构归位之前（`83a5a85d`）和之后（`7ed16dac`）各测一遍。数字本身不大，重点是**这条路径可以被任何人重跑**，
以后要判断「某次改动是否让打开项目变慢」，不用凭感觉。

## 口径

- 机器：本机 Windows x64，Git Bash，release 构建（`--release`）。
- fixture：`tools/perf/make_fixture.sh` 生成，240 篇 theory、60 篇 research、40 篇 experiments、
  160 个 code/*.rs，加一份 18 页 PDF。两次生成用 `diff -r` 比对完全一致。
- 每项跑 3 轮，**每轮都换一个空数据目录**（避免上一轮的数据库缓存影响），取中位数。
- 测四个动作，都在产品真实入口上：
  1. 打开项目：`heron_app::session::open_project`（会话 + 注册表 + 索引）
  2. 全文搜索：`heron_app::search::search_project`，查询「收敛速度」，结果上限 200
  3. 代码文件加载：`heron_editor::EditorDocument::open`，fixture 里最大的 `code/*.rs`
  4. PDF 打开并渲染首页：`heron_pdf::PdfDocument::open_with_limit` + `render_page(0, RenderOptions::default())`

## 复跑方法

```bash
# 1) 生成 fixture（可重复，字节一致）
bash tools/perf/make_fixture.sh /tmp/heron-perf-fixture docs/build/heron-architecture-zh.pdf

# 2) 在当前检出上量
cargo run -q --release --manifest-path tools/perf-check/Cargo.toml -- /tmp/heron-perf-fixture 3
```

要量别的提交，在新检出里躲开工作区即可：

```bash
git worktree add --detach /tmp/heron-before <提交号>
cp -r tools/perf-check tools/perf /tmp/heron-before/tools/
cd /tmp/heron-before
cargo run -q --release --manifest-path tools/perf-check/Cargo.toml -- /tmp/heron-perf-fixture 3
```

`tools/perf-check` 是独立包（自带空的 `[workspace]`），不进产品构建，也不计入 `Cargo.lock`。

## 前后对比

| 动作 | 归位前 `83a5a85d` | 归位后 `7ed16dac` | 差值 |
| --- | --- | --- | --- |
| 打开项目（会话 + 注册表 + 索引） | 57.6 ms | 56.9 ms | −1.2% |
| 全文搜索（上限 200 条） | 12.6 ms | 11.1 ms | −11.9% |
| 代码文件加载 | 0.1 ms | 0.1 ms | 噪声级 |
| PDF 打开并渲染首页 | 12.5 ms | 12.6 ms | +0.8% |
| 四项中位数合计 | 82.9 ms | 80.7 ms | −2.7% |

代码规模（`crates/` 下的 `.rs`）同期从 561 个 / 199,492 行变成 573 个 / 207,389 行，
`Cargo.lock` 里的依赖条目 810 → 810 没变。行数增加主要来自那段没跑通的 WIP 快照：
它带过来的功能（锚点分束、密度、PDF 栅格、边距笔记、分栏）为了编译与测试通过补了实现和测试，
不是归位本身产生的；归位那一侧是删重复、挪位置，净变化只有几十行。

## 局限（必读）

1. **界面侧没有进入对比。** 归位前的 `83a5a85d` 里 `heron-gpui` 整包编译不过（本会话早先实测：
   `cargo test --workspace` 停在 heron-gpui bin 的编译错误上），所以上面四项只覆盖
   `heron-app` / `heron-editor` / `heron-pdf` 三条路径；首屏渲染、滚动、PDF 显示这些 gpui 路径没有前后数字。
2. **单机、3 轮、合成 fixture。** 数量级在几十毫秒，抖动 1–3 ms 与上面几个差值同一量级，
   所以除了搜索那一项，其它差值只能读作「没有可感知的变化」，不能当作优化成绩。
3. **fixture 不代表真实论文库。** 五百来个文件、单份 PDF；上万文件的项目未测。
4. 度量是冷启动单动作，不含并发、不含界面帧循环，也不含写入路径。

## 结论

归位没有让这三条路径变慢；搜索略有提速（11.9%）可能来自这一批把重复的文本清洗与
边界钳位收到 `heron-app` 后少走了几层，但样本不足以证明因果。真正的价值是这个 fixture
和 `perf-check` 现在在了：以后改搜索或索引，重跑上面两行就能给出判断依据。
