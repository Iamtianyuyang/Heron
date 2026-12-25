# Heron

Heron 是一款本地科研工作台。你可以把论文和源码并排打开，将公式连到具体的代码行，写下批注，下次打开项目时继续阅读。

**新版桌面端采用 Rust + GPUI + SQLite**，目前优先迁移阅读与编辑工作流。原版采用 Tauri 2 + Vue 3 + TypeScript，保留在 `src-tauri/` 和 `frontend/`，供[迁移对照](docs/migration/rust-gpui-sqlite.md)使用。原版章节保留了历史截图和安装包命令。

## 新版阅读工作台

### 顶栏重组（2026-12-23/24，冻结调试版 `9b09b828…`）

顶栏仍是 48px 单行，但按职责重新分组：左侧只留侧栏开关、可省略的文件名、`‹ 4 / 25 ›` 页码和 `− 100% +` 缩放；中间是一枚**连线 / 框选 / 选字**分段控件（同一圆角容器、统一内边距、柔和激活底与滑动指示），之后用 1px 半透明分隔线接上**高亮 / 涂鸦 / 批注**；长路线标签不再横占中间，收成 `Algorithm 1 Training → p_sample_loop` 的窄 chip（悬停看全名），`拖选文字 · Ctrl+C 复制` 一类长提示落到就地浮条；右端只留**操作 / 搜索 / 贴签 / 保存 / 检视 / 更多**。`建代码块`、`返回原文`、`撤销 / 重做`、`自动显示` 以及项目、文件、研究副本等低频动作全部进 **更多** 菜单，窄窗口再把批注组、自动显示、搜索一起收进去，主分段控件保持完整、控件不重叠不截断。顶栏不再常驻 `写批注 / 改接 / 断开 / 点选边`，这些就地浮条与检视器本来就有；两者都不可见时只保留一个 **操作** 入口，打开的就是同一张菜单，不会两套同时出现。

![宽屏全屏下的整洁顶栏：左侧导航与文档状态、中间模式分段控件与批注组、右端操作/搜索/贴签/保存/检视/更多，1920×1080 隔离私桌原生 F11 实窗](tmp/dev/ux-round-2/evidence/topbar-20261224/topbar-wide.png)

![更多菜单展开：撤销/重做、建代码块、返回原文、自动显示与研究副本入口都在菜单内，未越出右边界，1920×1080 隔离私桌实窗](tmp/dev/ux-round-2/evidence/topbar-20261224/topbar-more-menu.png)

![窄窗口 976×640：批注组、自动显示与搜索自动收进更多，模式分段控件整体保留，控件不重叠不溢出，隔离私桌实窗](tmp/dev/ux-round-2/evidence/topbar-20261224/topbar-narrow-more.png)

![选字模式下论文框、连线和端口点仍完整显示，模式切换不隐藏共享图层，1920×1080 隔离私桌实窗](tmp/dev/ux-round-2/evidence/topbar-20261224/topbar-text-mode.png)

以上四张为本轮新增场景 `Topbar` 的原图，来自 2026-12-23/24 冻结调试版（桌面 SHA-256 `9b09b8281e9f9f96826453fa18738ceb6baf88d20dbd433747d57acd1a427af7`）的 Windows 隔离私桌实窗：GUID 非输入私桌、合成夹具副本、原生 F11、`PrintWindow` 抓帧，当前物理屏为 `1920×1080`、96 DPI、scale 1.0。该场 `passed=true`、`closedCleanly=true`、退出码 0，汇总见 [summary-20261223-231537.json](tmp/dev/ux-round-2/desk/summary-20261223-231537.json)，逐项像素与数据库回执见 [result.json](tmp/dev/ux-round-2/evidence/topbar-20261224/result.json)。实测：宽屏顶栏底色占比 0.8535、右侧收尾留白 100%、分段指示 1972 px（单段）；更多菜单面板填充 0.6531、标签墨迹 1212 px、`撤销` 行 70 px，Esc 后该区域变化 9052 px 而远处页心仅 66 px；窄窗客户端 976 DIP（低于 1000 DIP 折叠阈值）下模式组标签墨迹 848 px、右端收尾墨迹 409 px；**连线**与**选字**两种模式的调色板像素完全一致（蓝线 312 px、框 1786 px），切换不隐藏框与连线，SQLite 的链接摘要、修订号与文件哈希前后不变。代码侧同轮回归：`heron-gpui` 全量 **572/572** 通过（计划 [plan-r30.json](tmp/dev/ux-round-2/plan-r30.json)，回执 [r30-outcomes.json](tmp/dev/ux-round-2/receipts/r30-outcomes.json)，测试二进制 SHA-256 `df5fc33a921e7c6b69ab0de162f612872969c0ef474ceaeb35d2f8225884f23c`），前端视觉契约 5/5 通过。旧顶栏的按钮坐标与文案是有意打破的：验收驱动、GPUI 单元测试与 `tmp/dev/ux-round-2/desk/selectors.ps1` 已按新分组同步，原业务断言未放宽。

交付给用户试用的预览窗（同一冻结版、独立 GUID 数据副本 `tmp/dev/preview-0fbbacdcbcdc402199ec9d35eea7f38f`，PID 1720，窗口类 `Zed::Window`、标题 `Heron`、未最小化、Responding）实拍如下，可见顶栏分组、路线 chip 收窄、检视器默认关闭：

![交付预览窗实拍：顶栏四组清晰、路线 chip 不再横占中间、检视器默认关闭，1920×1080 屏幕上的 1456×939 客户区，2026-12-24 07:25](tmp/dev/ux-round-2/evidence/topbar-20261224/preview-1720.png)


![选字模式下已有论文框、手柄和两条不透明连线保持显示，2560×1600 原生 F11 实窗](tmp/dev/migration/inplace-60c80a2e8bae4effa09860ecfa22ef35/mode-text-all-visible.png)

![自定义圆点移到两框之间约 4.4 DIP 窄缝左缘后仍连续绕顶留白连到 L199，2560×1600 原生 F11 实窗](tmp/dev/migration/inplace-3145a0d5f451476aa543b80dd61deda4/ports-move-crossed-left.png)

以上两张新图来自 2026-12-23 最新冻结调试预览版（SHA-256 `4e9db0b55490eed4bc4a96f83b822abaf7c5cb98e3b6a17feb1d08513d5259ce`）的五场 Windows 隔离私桌原生 F11 实测，当前物理屏为 `2560×1600`、150% 缩放（144 DPI，scale 1.5），五场均 `passed=true`、`closedCleanly=true`、退出码 0，统一汇总见 [summary-20261223-101220.json](tmp/dev/ux-round-2/desk/summary-20261223-101220.json)，定向回归回执 [r9h-outcomes.json](tmp/dev/ux-round-2/receipts/r9h-outcomes.json) 为 **491/491** 通过，视觉契约 5/5 通过。更多本轮实图：[八手柄框缩放](tmp/dev/migration/inplace-039c29a950ea4717b98ce8cabb5abf3d/frame-adjust-new-block-selected-handles.png) · [黄色高亮与涂鸦和框线共存](tmp/dev/migration/inplace-92528c9b462c4bc7b904145f8ce398d5/annot-ink2-persisted.png) · [便签拖动编辑位置稳定](tmp/dev/migration/inplace-e8554b59b81641d8b365f753d4c457c5/sticky-moved-editor-open.png)。

![DDPM 第 4 页的算法框连到源码第 199 行，悬停时四侧显示可选端口，2560×1600 实窗](tmp/dev/native-final-20261222-220322-66d391/evidence/inplace-c92c84bb26bc469a86d2351800a36ac2/hover-frame-dots.png)

图中 `Algorithm 2` 的蓝线避让正文和邻框后汇入源码第 199 行左侧的共同端点。切到**连线**并悬停论文框，可在上、下、左、右四侧选边；曲线优先沿宽留白绕行并避开 PDF 实际墨迹，候选在截断前先逐直腿检查净空，极窄缝内按 0.1 DIP 步长精细扫描可用竖向通道，不再用穿字碎线或透明线兜底。关联本身与选中状态始终保留。

![右键关联源码后按 Esc，再按 Delete 会在底栏说明仍有关联，1920×1080 实窗](tmp/dev/native-regression-20261223-025303-733503/evidence/inplace-0ce9233545a84dbf9fd1c8505914c31a/linked-code-delete-warn.png)

[从上侧出线并预览连接第 199 行](tmp/dev/native-final-20261222-220322-66d391/evidence/inplace-c92c84bb26bc469a86d2351800a36ac2/connect-top-forward-held.png) · [可见连线的专属右键菜单](tmp/dev/native-final-20261222-220322-66d391/evidence/inplace-2bf4e4c09d144f9fb6e48bce6670d8fa/wire-context-menu.png) · [源码便签及其右键菜单](tmp/dev/native-final-20261222-220322-66d391/evidence/inplace-f3231c4a2b604bc2a0f70e38058b2045/sticky-pin-context-menu.png)

[第 194 行对照](tmp/dev/migration/inplace-86af36e2f2264def87225641173aac35/routeBothSample2.png) · [重启后回到研究断点](tmp/dev/migration/inplace-d8aae9ea31a04836b75820346fd05978/checkpoint-continued.png) · [百框全线拖动](tmp/dev/migration/inplace-b42d3e18de8440418067265a3872eec4/allHeld.png)。以上图片来自 Windows 隔离私桌实窗采集，保留对应 `tmp/` 记录时可在本机查看，未提交到仓库。主图、出线预览和右键图来自 12 月 23 日先前的同源冻结调试版；拒删提示图来自更早一轮冻结版（`8B28FF…`），四侧出线、避障与右键功能相同，该轮补充了真实关联源码路径的拒删反馈。

GPUI 负责绘制与输入，Rust 应用层管理阅读、草稿和保存，SQLite 存储本机工作状态。单独阅读 PDF 和并排对照共用一行顶栏。对照时，拖选后松手或单击已有块，操作条就出现在选中位置旁。**连线**模式下悬停论文框会显示可换边的空心候选点：单击空心点立即切换该块在当前会话的出线边，单击实心点打开操作，移动 4px 才进入连线拖动。普通按钮（顶栏与工具栏、**连线 / 框选 / 选字**、导航与侧栏刷新、文件树行、论文页码与章节、代码大纲、缩放、检视器和操作卡按钮）在非文本输入焦点下支持全局 `Tab` / `Shift+Tab` 连续向前/向后遍历，不再停在第一个按钮；键盘导航显示焦点环，`Enter` / `Space` 激活，禁用按钮跳过。文本编辑器内的 `Tab` 仍插入缩进；内联浮卡、右键菜单、配对菜单和对话框在捕获阶段优先在内部轮转焦点，不溢出到顶栏。鼠标点击工具栏按钮用 `prevent_default` 保留源码光标焦点，因此纯键盘操作按钮应通过 `Tab` 到达后再按 `Enter`/`Space`。右侧检视器默认收起且不占 288px 宽度，从顶栏**检视**按钮（聚焦后 `Space`/`Enter` 切换）或侧栏对照入口显式打开；空间足够时停靠、不足时抽屉覆盖，关闭后宽度归还论文/代码区。显式打开选择跨文件切换保留，正在进行的检视器编辑保持可见。开启系统减动后，文字按钮按下时只变色，文字和点击范围始终固定。

在仓库根目录用 PowerShell 启动开发版。将最后一个参数换成含 `project.yaml` 的本地项目目录，也可省略 `--` 和目录，启动后点击顶部的**项目**选择目录。初次体验建议使用项目副本，`HERON_DATA_DIR` 只隔离应用数据，手动保存仍会写入打开的文件。

```powershell
$env:HERON_DATA_DIR = Join-Path $PWD 'tmp/dev/reading'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'tmp/dev/migration/desk-slim/target'
cargo run -p heron-gpui -- 'D:\研究\项目副本'
```

1. **打开论文**。用 `Ctrl+P` 按路径打开 PDF 或 Markdown，再从左侧文件树选择源码，进入左右对照。按 `Ctrl+Shift+F` 搜索项目内容，用 `Tab` 切到关联列表。按 `Ctrl+T` 查找当前文件的符号。
2. **框选和记笔记**。在 PDF 对照模式选择**框选**，圈出段落后在框旁点**保留为块**、**关联代码**、**绑定参数**或**取消**。操作条出现时，顶栏提示当前目标和快捷键；滚动或点外面会收起卡片，尚未确认的就绪草稿仍可从顶栏操作。卡片按钮可用 `Tab`/`Shift+Tab` 在卡内轮转，`Enter`/`Space` 执行当前按钮，焦点环清晰可见；普通字符不会被卡片当作关闭指令。安全动作保持原顺序，危险动作（**断开当前线**、**解除配对**、**移除代码块**、**删除便签**）统一移到操作卡末尾的 1px 分隔线之后，右键纵向菜单中位于底部。`Esc` 先关闭卡片并恢复焦点：尚未确认草稿的 `Draft` 卡片同时取消该草稿，已保存块或代码选区的 `Paper`/`Code` 卡片只关卡片并保留选区。焦点在论文上且没有卡片时，按 `Enter` 保留，按 `Esc` 取消框选。
   - **模式和 Esc**。`Tab`/`Shift+Tab` 可聚焦顶栏的**连线 / 框选 / 选字**，按 `Enter`/`Space` 激活。三种模式共用同一框层和连线层，切换模式不会再让已有的框和连线消失。`Esc` 逐级退回：先关闭卡片或菜单、取消当前拖动/框选/改接；在**连线**里没有活动手势或菜单时再退出，并恢复进入连线前的模式（默认**框选**）。取消不写入关联历史。
   - **选代码**。在已保存的源码中拖选一段文字，点**建代码块**。如果左侧已有待确认的框，选中右侧代码后可直接点**关联代码**，支持跨行选区。
   - **写便签**。右键点击论文或已保存的源码选**写便签**，或点顶栏**批注**后在页面单击，都会在点击位置立即弹出浮卡，输入内容后点**保存**或按 `Ctrl+S` 写入，按 `Esc` 放弃本次编辑。新建或拖动便签松手时不再弹跳：卡片原点与拖动预览共用同一 `card_origin` 规则，松手不做二次命中消耗，异步保存回执到达前用乐观位置覆盖。点已保存的便签可再次编辑；右键已保存的纸面或源码便签，只提供**编辑便签**和**删除便签**，复用版本、位置、未保存编辑/写入和进行中手势守卫，删除可撤销，不会退回空白**写便签**。右键菜单覆盖论文画布目标与草稿、源码选区、圆点端口、可见连线、已保存便签，以及侧栏中的文件树文件/目录/加载或错误行、论文页码与章节、代码大纲和原理区域行；侧栏右键只选中命中行，不触发左键打开或写入历史，禁用项显示原因，危险动作置底分隔，方向键/Home/End/Tab 移动、Enter/Space 执行、`Esc` 或点外关闭并恢复原行焦点。
   - **连接和断开**。从任一端的圆点拖到另一端的块即可连接；论文端可自动选择上、下、左、右出口，也可在**连线**下悬停后单击空心点换边，或从**出线方向**选**自动/上方/下方/左侧/右侧**（仅记在当前项目会话，不写文档或撤销历史）。连线默认 100% 不透明（常态 1.5 DIP、当前激活 2.0 DIP），不会因为线多就变成半透明或自动隐藏。所有端口与自定义边出口优先沿外法线短距出线，再走连续圆角折线绕开邻框与 PDF 墨迹，窄缝两侧间隙小或右侧通道受阻时会走走廊搜索或有界 8 DIP 网格 A* 兜底，不再把穿字折线切碎拼出字间线段。拖动至少 4px 才从点选变成连线；点到实心圆仍打开块操作。拖动产生的换边只有在新连接成功后才会记住。再次从圆点拖到同一已连接对象，预览会显示**松开断开 · 保留两端的块 · Esc 取消**，松手只断开该对端点并保留两个块和其他连线。带批注、已保存位置或证据的线显示**松开后确认 · 保留到原文并断开 · Esc 取消**，必须再点**保留到原文并断开**才生效。参数配对、研究断点保护、多线歧义或受保护状态不会断开；`Esc`、失焦或无效松手不改数据，断开后可撤销。
   - **自定义连线点**。所有圆点统一 `PORT_RADIUS = 5` DIP（直径 10 DIP）。自动圆点也可以直接按住拖走：移动达到阈值后松手会在落点一次事务内提升为自定义圆点并绑定原有关联，落回原位或按 `Esc` 不提升、不写库。在论文块或代码块上右键选**添加连线点**（或右键圆点/连线菜单里的**添加连线点**），会按右键所在边和位置自动计算并吸附 `side/offset`，在该边框上生成自定义圆点。按住自定义圆点沿框边拖动可改位置，预览不写库，松手一次提交且可撤销。右键自定义圆点提供：**从此连线**（进入选目标连线状态，点对侧框或圆点完成，`Esc` 取消）、**改接当前线**（优先作用于当前选中关联；未选中且该点只绑一条关联时作用于那一条；绑多条且未选中时拒绝并提示先选线）、**恢复自动**（把目标关联从该自定义点解绑、回到自动端口，不是删除圆点本身）和**删除连线点**（仍被关联引用时拒绝删除，并在底栏 Warn 提示先解绑，不改版本号）。自定义点与绑定持久化在 `workspace_projects.frame_ports` / `port_bindings` JSON 列（当前 schema v13），随 YAML 导出往返，支持撤销/重做与重启恢复；显式选边记忆仍是当前会话状态、切项目重置，与持久化自定义点分开。代码框缩放时自定义点集合随所属代码框 owner 迁移到新区间并清理失效绑定，继续归属于缩放后的框。
   - **缩放代码框**。拖动已保存代码框的上/下把手调整起止行：拖动过程只做预览、不写数据库，`Esc` 取消零写入。松手后一次提交会把与该代码锚点完全相同的独立 `code_block` 记录和关联 `links` 区间同步为新行范围与片段，在一次提交中版本号只递增一次（实测共享框与 2 条关联 `rev+1`），磁盘源码文件哈希不变。源码有未保存草稿、参数配对框、研究断点保护引用、与其他代码框重叠或产生重复关联时会拒绝。结果支持 Undo/Redo，正常退出重开后保持，随框迁移的自定义点也一并保留。
   - **论文框直接移动与缩放**。已选中的论文框常显四角与四边手柄及上方移动条，画错或位置不对时不用删掉重画。在**框选**模式下按住框内空白拖动即可移动整框（`Shift`+框内拖动才是新建嵌套子框），拖四角或四边手柄缩放，**选字**模式下角边手柄仍可用、框内其余区域留给选字。拖动中只做预览，`Esc` 取消不写入，松手一次提交并支持撤销/重做与重开恢复。
   - **PDF 划重点、涂鸦与批注**。顶栏新增**高亮 / 涂鸦 / 批注**一组工具；在**选字**模式选中文字后，选区旁浮条提供一键**高亮**、黄/绿/粉/蓝四色色点、**批注**与**复制**，点一键高亮会同时清除当前文本选区高亮，避免蓝灰选区底色盖住黄色高亮。开启高亮工具后直接划文字即可标重点，开启涂鸦工具后自由手绘，两种标注在**连线 / 框选 / 选字**三种模式下都保持显示，并可点选或右键改色、删除，支持撤销/重做与重开持久化。所有标注存在 SQLite v13 的 `workspace_pdf_annotations` 表，**不改原 PDF 文件字节**。`Esc` 按“菜单/浮层 → 未提交笔画（清除草稿笔画并保留工具）→ 退出标注工具 → 取消标注选中 → 清文本选区”逐级回退，不会被选字层吞掉。
   - **核对要断开的线**。多条可见线共用一个端点时，点**切换关联**核对高亮线，再点**断开当前线**。右键一条可见连线会先选中被点中的那条线，只提供与该线相关的操作：共享端点时可**切换关联**，可写**批注**，并按当前状态提供**改接**、**断开当前线**或**解除配对**；不提供出线方向或写便签。有批注、已保存的批注位置或证据时，需确认**保留到原文并断开**。参数关联要用**解除配对**。有研究断点保护的关联不能断开。把现有连线**改接**到已有的关联会被拒绝，原线保持不变；拖动已有曲线是改接，不会触发重复拖断。
   - **取消选中或移除**。**取消选中**只清除选择；点击空白画布或非块源码位置会清选，论文空白不移动编辑光标；若存在未保存便签/检查器编辑、待写队列或停靠草稿，则按保护规则保留选区。要去掉独立代码块，点块或行号左侧的圆点；仅当该代码块删除就绪时，操作卡才显示**移除代码块**。在根焦点且选中代码块时，也可按未加修饰键、非连续的 `Delete`/`Backspace`。仍有关联、存在待处理源码草稿或其他只读校验未通过时，块不会移除，真实原因会显示在底部非阻塞 `Warn` 状态栏；不清选、不移动焦点、不写撤销历史，也不改版本号或源码。提示保留到下一条状态更新，不会自动消失，同一原因重复按键不会再次刷新。右键已关联的源码会打开该源码端的普通操作菜单；从菜单按 `Esc` 关闭并保持根焦点时，再按 `Delete`/`Backspace` 会显示「此代码块仍有关联，请先断开连线或解除参数配对。」，连线、选区和源码保持原样。选到别的目标后旧提示上下文即失效；文本有焦点或存在非空文本选区时不接管按键，也不显示块删除提示。这不是全局删除快捷键。成功断开后可移除该块，也可撤销移除；源码、其他块和独立便签都会保留。
3. **编辑与继续阅读**。`Ctrl+S` 保存当前文件。切换文件后可从**草稿**返回。重开项目可[恢复已写入本机缓存的源码草稿](docs/migration/parity.md#source-draft-recovery)。若磁盘内容有变，编辑器保留草稿并阻止覆盖。对照阅读时选择**返回**可只看论文，新版会按 PDF 记住这一选择。
4. **用研究副本尝试修改**。在**更多**中选择**创建研究副本**，核对范围和位置后点击**创建并打开**。在副本里修改并保存源码，用**查看差异**对比当前文件与创建副本时的版本。选中论文与代码的关联，点击**保存研究断点**，填写修改理由和下一步，按 `Ctrl+S` 保存。重新打开副本里的同一篇论文后，点击**继续研究**，即可从上次阅读的页码回到标记的段落、代码和研究记录。

**历史发布版验收**。同一份 [Windows 发布版 `61FD8845`](docs/migration/parity.md#workbench-verification-on-61fd8845) 分轮验证了八个场景。E1 通过七场，覆盖 PDF 重试后的颜色与选区、双草稿切换和保存、跨论文定位、贴签、重启恢复对照或纯阅读、研究副本断点跳转和百框拖动。列表在 E1 首图未全屏，E2 启动失败，两次都未计时。E3 单独复验列表，首次有效计时通过了入场、下滚、返回和滚动一致性四项检查。

**上一轮定向回归与实窗（`8B28FF…` 快照）**。2026-12-23 当时冻结版重新构建的测试程序列出 531 项；该轮直接执行的关键回归 13/13 通过，覆盖真实右键关联源码→普通 Code 菜单→`Esc`→根焦点 `Delete`/`Backspace` 的拒删原因提示与同因去重、文本焦点和非空选区保护、独立块删除/撤销、连线/便签专属右键、共享线单条断开、危险动作末尾分组、空白清选、模式按钮焦点与 `Esc` 分层。精确的 143 项回归名单也全部通过（blocks 116、routing 5、anchors 9、canvas-input 5、pdf-selection 4、app-wire 4），无遗漏、重复或额外项。以上是定向清单，不代表 531 项全部已执行。对应桌面冻结 SHA-256 为 `8B28FF6411A37FD510EABBA81B4CC97334FB1C55E728B73F71B08B2931A28E04`（116608000 字节），测试程序为 `95571CD8D7A5209094FB45AF6ED127A58EE23E62F8CA6EEF254CB16AD0D9EA7B`。同一冻结程序在 `1920×1080@96` 隔离私桌复验，右键 L199 后 `Esc` 回到原画面，`Delete` 与 `Backspace` 的警告帧逐字节一致；主体区域 2,023,680 个采样像素不变，底栏 2,215 像素变化，SQLite 版本、关联和选区保持并正常退出。详见 [该轮实窗记录](tmp/dev/native-regression-20261223-025303-733503/verification.md) 与 [回归回执](tmp/dev/native-regression-20261223-025303-733503/receipts/round-summary.json)；更早的 F591、530 项快照和原失败记录均保留在 `tmp/` 取证目录。

**当前专项验证（`4e9db0b5…` 调试预览冻结版）**。桌面位于 `tmp/dev/ux-round-2/artifacts/desktop-4e9db0b55490eed4bc4a96f83b822abaf7c5cb98e3b6a17feb1d08513d5259ce/heron-gpui.exe`（118383616 字节），构建与测试前后源码快照零漂移。r9h 定向回归 **491/491** 通过（Store 128、App 177、批注/选区/调整 29、便签 20、blocks 137，其中 planner 16/16），前端视觉契约 5/5 通过。五场私桌实测验证了三种模式框线共存且全不透明、自定义圆点移到窄缝左缘后连线像素 BFS 真实连通到 L199（连接组件 1898 像素、目标命中 178，重开后仍连通）且可撤销/重做/持久化、框移动与八手柄缩放、PDF 高亮涂鸦持久化与缩放、便签新建与拖动松手连拍位置零跳动。尚未做单次全量全部 GPUI 测试一整趟全绿，也未做正式 Release。

**前轮五项交互与 Tab 根修复记录（`23d173…` 历史冻结版）**。最终冻结 debug 桌面位于 `tmp/dev/native-regression-20261223-060429-807413/artifacts/frozen-desktop-23d173a973e6195d7946ca7b9084083be343b6c1e2e3d7d79f0cebc64d68a146/heron-gpui.exe`，SHA-256 为 `23d173a973e6195d7946ca7b9084083be343b6c1e2e3d7d79f0cebc64d68a146`（117718528 字节），源码快照在构建/测试前后 diff=0。测试分层计数如实如下：终版 `08i` GPUI `--list` 为 550 项（另有 app 175、domain 79、store 125），**未将 550 项一次性全量单跑全绿**；终版不重复实跑 **94/94** 通过（3 条新增 Tab 测试，加 91 项原首轮 55/controls/split/sidebar 菜单/actions 键盘回归），回执见 [tab-first3-attempt-08i-outcomes.json](tmp/dev/native-regression-20261223-060429-807413/receipts/tab-first3-attempt-08i-outcomes.json) 与 [tab-rest-attempt-08i-outcomes.json](tmp/dev/native-regression-20261223-060429-807413/receipts/tab-rest-attempt-08i-outcomes.json)。在同一非测试代码桌面 SHA 下，`07r2` 的 blocks/split/sidebar/explorer/controls 170 项首跑 169 过（唯一红 `strip` 已在后续同桌面 `07r4` 与 `08i` 复验通过），Round2 非 blocks 在 attempt-06 上 158 项 157 过（唯一红 split keyboard 已修并在终版通过）；视觉契约 `frontend/tests/run-node-tests.mjs tests/visual-system.test.mjs` 5/5 通过。

同一冻结二进制上的四场统一隔离私桌实测共 108 帧、31 个 SQLite 状态、86 项断言，全部 `passed=true`、`closedCleanly=true`、退出码 0，源码与 PDF 文件哈希不变（统一汇总：[summary-20261223-003728.json](tmp/dev/custom-ports-native/summary-20261223-003728.json)）：InspectorSidebar 验证默认检视器关闭不占宽、Space/Enter 开关、Tab 焦点环连续遍历及空目录/空 footer 右键键盘行为；Ports 验证 6 个自定义点、预览不落库松手提交、连线创建/改接绑定、引用中拒删提示、恢复自动后可删、Undo/Redo 与重开后 `frame_ports`/`port_bindings`/`linkDigest` 完全一致；Resize 验证上/下把手预览与 `Esc` 零写入、提交后共享块和 2 条关联同步、源码哈希不变及 Undo/Redo 与重开；Wires 验证同对端点反向再拖断开与拖回、`Esc` 零写入、左框四边出线圆点和避障曲线。其余本轮实图：[空 footer 菜单跳过禁用项](tmp/dev/migration/inplace-4a59eec002084399b531e5f28f6a8689/sidebar-empty-footer-menu.png) · [空目录右键展开](tmp/dev/migration/inplace-4a59eec002084399b531e5f28f6a8689/sidebar-empty-dir-expanded.png) · [自定义点连线创建](tmp/dev/migration/inplace-768e01b0f1664cb58dd1c7184f5e606f/port-connect-created.png) · [代码框下边缩放提交](tmp/dev/migration/inplace-cc14b84d91bf4cb1842eb150056e97f3/resize-bottom-committed.png) · [左侧出线方向](tmp/dev/migration/inplace-8a3e8034d286499dbfe2198377f60d78/exit-left.png)。`tmp/` 图片与证据保留在本机，未提交到仓库。

**动效和性能**。E1 在已激活的窗口中通过全部 11 项动效检查，卡片抬升 2 像素，高光跟随鼠标，移开后复位。独立翻页按压检查首次判定邻区变化，按原图校正一行裁区偏差后离线重放通过。百框自动和全线模式各发送 600 次拖动输入，分别用时 5000.172 和 5000.3604 毫秒，无法据此推算显示帧率。可查阅 [D 轮发布版](docs/migration/parity.md#workbench-verification-on-4a35f7ca)和 [C 轮调试版](docs/migration/parity.md#workbench-verification-on-7f54e864)的历史结果。

**同一篇论文的改接对照**。DDPM 第 4 页的关联从第 194 行改接到第 199 行。

| 实窗 | 改接前 | 松开后 |
| --- | --- | --- |
| 原版，适配客户区 | [第 194 行](tmp/dev/migration/native-2804177-966ee4db1c474f629047ff20a42974a8/ddpm/shots/wire-mode.png) | [第 199 行](tmp/dev/migration/native-2804177-966ee4db1c474f629047ff20a42974a8/ddpm/shots/committed.png) |
| 新版，原生全屏 | [第 194 行](tmp/dev/migration/inplace-86af36e2f2264def87225641173aac35/wireSample2.png) | [第 199 行](tmp/dev/migration/inplace-86af36e2f2264def87225641173aac35/redirectReleased.png) |

原版按 `F11` 后客户区仍为 1920×1032，未覆盖 1920×1080 主屏。上表将原版客户区适配到相同尺寸（Fit），仅供改接对照，未达到严格原生全屏条件，也未比较原版编辑器。缓存写入前若进程中断，最近的修改可能丢失。高分屏、中文输入法和安装升级等限制见[完整验收表](docs/migration/parity.md#matrix)。

外部编程助手可通过[本地 MCP 接口](docs/mcp.md)查询论文、卡片和关联源码。开发界面时遵守[桌面视觉规范](docs/visual-system.md)。

## 阅读工作台（12 月 16 日原版）

左侧阅读论文或 Markdown，右侧直接编辑源码。选择**框选**，在两侧分别画出区域，再从圆点拖线连接。点选关联可定位另一端，在原文留白处写批注。原版用于对照操作体验；新版实际进度见[迁移验收表](docs/migration/parity.md)，产品方向见[阅读工作台优先级](docs/PRODUCT.md#reading-desk-priority)。

在源码栏编辑支持的文本，按 `Ctrl/Cmd+S` 保存。在**我的卡片**中选中卡片可生成 Markdown 文档，文档内的链接可以跳回论文和源码。点击**编辑文档**继续修改。详见[原版阅读工作台说明](docs/subsystems/theory-code.md#reading-desk-source-edits-and-cards)。

打开源码后按 `Ctrl+T` 查找当前文件的符号。**代码结构**大纲和符号搜索默认使用本机 `codebase-memory-mcp` 索引，支持 C、C++、CUDA 等语言。若工具未安装或索引不可用，Heron 会改用内置解析器，并在侧栏标明来源。

文本文件不受扩展名和点号前缀限制，可打开 `Dockerfile`、`Makefile`、`.gitignore`、`.github/…`，以及 Java、JS、TS、C、C++、CUDA 等 Monaco 支持的源码。原版自动识别 UTF-8、UTF-16 和常见旧编码，文件上限为 16 MiB。已知图片可只读预览，二进制文件会显示提示。Monaco 支持查找、折叠、括号匹配和注释快捷键。

<details>
<summary>早期工作台与真实截图（算法、Agent 和实验视图在原版默认阅读入口中已停用）</summary>

Heron 是本地优先的桌面科研工作台，围绕论文与源码对照、算法复现、原位批注和个人文档展开。原版将关联保存在项目的 `theory/links.yaml`；新版使用 SQLite，支持受保护的 YAML 导入和导出。AI 只提出草稿，不直接改项目数据。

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

## 原版快速开始

> 以下环境、命令与路径用于 Tauri + Vue 原版。启动新版请看[新版阅读工作台](#新版阅读工作台)。

环境要求（以仓库配置为准）：

- **Rust** 1.100.1（`rust-toolchain.toml` 固定，含 `rustfmt`、`clippy` 组件）。
- **Node.js**：`package.json` 的 `engines` 为 `^24.15.0 || >=26.0.0`（CI 固定 24.22.3）。
- **Go** 1.26.x（构建 `heron-network` sidecar 必需，桌面构建脚本会自动调用；CI 固定 1.26.11）。
- **Python** 3.9 或更高（实验 Runner 用，CI 验证 3.13.18）。项目实验的解释器在应用设置里选择，或用 `HERON_PYTHON` 指向；缺依赖只提示，不自动安装。
- **原版系统依赖**：**Windows** 需要 WebView2 运行时；**Linux** 需要 WebKitGTK 4.1（运行时 `libwebkit2gtk-4.1-0`，本机构建还需 `-dev` 与 GTK3 等库，见 [Linux CI 说明](docs/linux-ci.md)）与中文字体（如 `fonts-noto-cjk`，缺字体时中文显示成方框）。Linux 项目实验还要求可用的 `systemd --user` 会话，没有时实验明确报错。

```bash
npm install
npm run tauri dev      # 启动当前 Tauri + Vue 迁移基线（Vite + Rust）
```

打开一个含 `project.yaml` 的本地文件夹即可；开始界面也可以：

- **新建项目**：生成 `project.yaml` 及 `code/`、`papers/`、`theory/`、`experiments/`、`research/`、`data/`。
- **导入文件夹**：在原地补 `project.yaml`（已有则不覆盖）后打开，不移动、不复制文件。自动识别源码目录写入 `code_roots`（有 `code/` 用 `code/`，否则挑含源码的顶层目录如 `src/`），想调整直接改这一行；算法索引、找实现和代码覆盖统计都按这份清单。

### 用二维扩散示例走一遍

1. 在开始页点「打开 DDPM 二维扩散示例」。Heron 首次会把 `examples/ddpm-2d` 复制到应用数据目录。以后从同一入口重开会保留这份副本上的修改和运行历史。
2. 点击标注的公式或段落，对照右侧 Python 实现。点代码框左侧的短线返回原理。一个原理有多份实现时，可按目录、符号和关联角色筛选。拖动框角可以调整范围，双击框角恢复。
3. 选中一段原文，保存为卡片，再从**我的卡片**生成文档。
4. 点击**编辑文档**修改新生成的 Markdown 文件，按 `Ctrl/Cmd+S` 保存并刷新预览。

## 构建原版安装包

```bash
npm ci
npm run tauri build -- --bundles nsis,msi        # Windows
npm run tauri build -- --bundles deb,appimage    # Linux
```

默认输出到工作区根目录 `target/release/bundle/`；设置了 `CARGO_TARGET_DIR` 时输出到 `$CARGO_TARGET_DIR/release/bundle/`。`dist/` 被 Git 忽略，新克隆的仓库不包含本地构建的安装包。Windows 运行 `Heron_<version>_x64-setup.exe` 或 `.msi`；Linux 用 `sudo apt install ./Heron_<version>_amd64.deb`，AppImage 先 `chmod +x` 再运行。

GitHub Actions 在手动触发或推送 `v*` 标签、且 Windows 与 Linux 检查都通过后构建 deb 与 AppImage 并上传到该次运行的 Artifacts；只上传 artifact，不创建 Release 或发布安装包，下载后仍需在目标环境安装验收。版本号以 `package.json`、`Cargo.toml` 与 `src-tauri/tauri.conf.json` 为准，细节见 [Linux CI 说明](docs/linux-ci.md)。

## 常用命令

以下保留原版根目录脚本与工作区命令（脚本定义见 `package.json`，Go 命令在 `services/heron-network/` 下执行）。新版验证命令见[迁移检查](docs/migration/parity.md#running-migration-checks)。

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

当前基线的真实窗口 E2E 是手动检查，不是 CI 任务：先以隔离数据目录和 WebView2 远程调试端口启动桌面应用，再设置 `CDP_URL` 运行 `npm run test:e2e`（冒烟场景）；Windows 隔离启动脚本与各场景说明见 [tests/e2e/README.md](tests/e2e/README.md)。GPUI 目标使用真实 GPUI 窗口和迁移基准数据集验证，WebView/Playwright 结果不能作为 GPUI 证据。

## 项目结构

```text
frontend/                 Vue 3 + TypeScript 前端（迁移基线：Vite、Dockview、Monaco、pdf.js；最终移除）
src-tauri/                Tauri 2 桌面壳与命令层（迁移基线；最终由 Rust + GPUI 壳替换）
crates/
  heron-gpui/             新版原生桌面壳、阅读工作台和交互
  heron-app/              项目会话、文件读写和应用服务
  heron-pdf/              PDF 解析、页面渲染与文字定位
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

新版由 `heron-store` 通过 `rusqlite` 将结构化项目数据保存在 SQLite 中。完整边界与迁移顺序见[迁移说明](docs/migration/rust-gpui-sqlite.md)。

## 数据与隐私

- **本地存储**。原版显式保存时更新项目文本文件，将批注写入 `theory/links.yaml`，在 `theory/` 创建 Markdown 文档，并把未保存的文本和编辑基线存入本机 WebView 配置目录以恢复草稿。新版将区域、关联、批注和贴签保存在应用数据目录的 `heron.db` 中，支持受保护的 YAML 导入和导出。两版都不改写 PDF 原件。
- **应用数据与项目分离**：设置、最近项目、运行记录等在应用数据目录（开发时可用 `HERON_DATA_DIR` 隔离，含 `config.json`、`heron.db`、`runs/`、`inputs/`、`run-markers/`）；Agent 对话历史按项目有界保存在本机。区域框大小、布局比例、阅读位置是本机界面状态，不随项目文件夹同步。
- **可选记忆在项目外**：Engram 数据默认存 `~/.engram`，启用是显式操作，不进项目文件。
- **外部调用需你触发**：Agent 只用你本机已装并配置的运行时，Heron 不登录不托管凭据；外部链接仅 `http/https/mailto` 交系统浏览器打开。

## 开发说明

从这里开始：[AGENTS.md](AGENTS.md)（入口）、[迁移说明](docs/migration/rust-gpui-sqlite.md)、[代码标准](docs/code-standards.md)、[架构说明](docs/architecture.md)、[子系统文档](docs/subsystems/README.md)、[经验教训](LESSONS.md)、[Bug 修复流程](docs/bug-fix.md)、[插件协议](docs/plugin-spec.md)。产品与界面意图见 [PRODUCT.md](docs/PRODUCT.md) 与 [DESIGN.md](docs/DESIGN.md)；平台验证清单见 [Windows 验证清单](docs/windows-checklist.md) 与 [Linux CI](docs/linux-ci.md)。

---

Heron 仍处于早期（0.0.x），接口与数据格式可能调整。问题与想法欢迎开 issue。
