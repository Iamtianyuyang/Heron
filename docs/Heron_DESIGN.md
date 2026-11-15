# Heron — 科研代码理解与可复现实验平台

> 版本：**0.0.1**  
> 原则：**Understand Before You Compute.**

## 1. 项目范围

Heron 是一个本地优先的**桌面应用**，将**科学原理、源码实现、实验运行和验证证据**关联起来。基础设施不依赖特定学科；首个演示模块采用**二维声波有限差分正演**。科研模块可使用 Python、C/C++ 等语言，只要遵循统一的 Runner 协议。

**v1 仅包含三个核心功能：**

1. **模块管理**：发现、校验、浏览科研模块及其输入输出协议。
2. **代码与原理阅读**：定位函数、阅读源码、查阅对应公式、假设与测试。
3. **实验运行与验证**：配置参数、执行真实程序、记录结果和复现依据。

**明确不做：** 账户体系、多人协作、云端调度、微服务、模块市场、在线代码编辑、AI 自动修改或证明算法、完整 IDE、分布式计算、HTTP 服务、浏览器版。

## 2. 应用形态与架构

Heron 是以 **Tauri 2** 打包的桌面应用：React 界面通过 Tauri IPC 调用 Rust 平台能力，实验由独立 Runner 子进程执行。

```mermaid
flowchart TD
    UI[React + TypeScript 界面\n模块 / 阅读 / 实验] <-->|commands + Channel| SHELL[src-tauri\n命令适配 / 窗口 / 状态装配]
    SHELL --> INDEX[heron-index\nTree-sitter 索引]
    SHELL --> EXEC[heron-exec\n运行状态机]
    SHELL --> STORE[heron-store\nSQLite / 溯源 / 哈希]
    INDEX --> DOMAIN[heron-domain\n协议类型 / 参数 / 错误]
    EXEC --> DOMAIN
    STORE --> DOMAIN
    EXEC --> RUNNER[Runner 子进程\nPython / 预编译可执行文件]
    EXEC --> FS[(应用数据目录)]
    STORE --> FS
    INDEX --> GIT[git2 探测 commit / dirty]
```

| 组件 | 实现 | 边界 |
|---|---|---|
| 前端 | React、TypeScript、Vite、Ant Design 5、Monaco、React Router、TanStack Query | 只通过 Tauri 命令访问数据；源码只读 |
| Tauri 外壳 | Rust：窗口、命令注册、插件、状态装配 | 命令是薄适配器，不含业务逻辑 |
| `heron-domain` | 协议类型、参数模型、错误 | 不依赖任何内部 crate |
| `heron-index` | tree-sitter + tree-sitter-python（v1 仅 Python） | 只读模块源码，产出符号与链接状态 |
| `heron-exec` | 单任务状态机、Runner 子进程、事件读取 | 不阻塞 UI 线程；不信任 Runner 自报结果 |
| `heron-store` | rusqlite（WAL）、溯源快照、产物流水与哈希 | 元数据与产物分离 |
| 存储 | SQLite + 应用数据目录 | 实验绑定参数、源码版本与输入哈希 |
| 科研模块 | `module.yaml` + Runner + 理论文档 + 测试 | 不反向依赖前端、平台与数据库 |

**依赖方向：** `React → Tauri 命令 → heron-index / heron-exec / heron-store → heron-domain`。科研模块只通过 Runner 协议与平台交互，不导入平台代码。前端与 Rust 的模块化标准以 `AGENTS.md` 为准。

## 3. 技术栈与模块化标准

| 层 | 选型 |
|---|---|
| 桌面壳 | Tauri 2，Rust 1.99 MSVC；单实例插件 |
| 前端 | React + TypeScript + Vite，npm；Ant Design 5；Monaco（只读、本地打包）；react-markdown + remark-math + rehype-katex + rehype-slug；TanStack Query |
| IPC | Tauri commands；**tauri-specta** 生成 TypeScript 类型与调用封装；`src/lib/bindings.ts` 为生成物 |
| 后端 | Cargo workspace：`heron-domain` / `heron-index` / `heron-exec` / `heron-store` + `src-tauri` 薄壳 |
| 索引 | tree-sitter + tree-sitter-python（v1 仅保证 Python） |
| 存储 | rusqlite（WAL）+ 应用数据目录 + `config.json` |
| 溯源 | git2 探测 commit + dirty；无仓库时模块目录内容哈希降级；sha2 产物哈希 |
| 模块运行时 | Python：用户配置的解释器，运行前预检依赖；C/C++：模块自备的预编译可执行文件 |
| 测试 | cargo test；Vitest + React Testing Library；WebdriverIO + tauri-driver（Windows E2E） |
| CI | GitHub Actions `windows-latest`：fmt / clippy / cargo test / typecheck / lint / vitest / build |

**工作包开工前必须先完成技术验证门 T00**：Tauri 2 + tauri-specta 生成链路、tauri-driver 驱动真实应用、tree-sitter-python 与 git2 在 Windows/MSVC 下的构建。任一失败返回对应选型决策，不带病进入下游工作包。

## 4. 仓库结构

```text
.
├── AGENTS.md               # 模块化标准（编码 Agent 必读）
├── Cargo.toml              # workspace: src-tauri + crates/*
├── package.json            # 前端（根目录即 Vite 应用）
├── src/                    # React 前端源码
├── src-tauri/              # Tauri 外壳：窗口、命令、状态装配
├── crates/
│   ├── heron-domain/
│   ├── heron-index/
│   ├── heron-exec/
│   └── heron-store/
├── modules/
│   └── acoustic2d/         # module.yaml / theory.md / src/{runner.py,numerics.py} / tests/
├── docs/
│   ├── Heron_DESIGN.md     # 本设计文档
│   ├── architecture.md
│   ├── module-spec.md
│   └── function-docs.md
├── scripts/
├── .github/workflows/      # 最小 CI
└── README.md
```

- [ ] 初始化 git 仓库并完成首个提交；`.gitignore` 覆盖构建产物、本地环境与运行时数据。
- [ ] 建立 workspace 与各 crate 骨架、前端脚手架、README 与基础脚本。
- [ ] 不引入不必要的服务或依赖；运行时数据不进入仓库。

**验收：** 从仓库根目录可启动桌面应用开发模式；基础测试通过；界面能够调用真实 Tauri 命令并展示真实模块数据。

## 5. 工作包与依赖顺序

按依赖实施，而不是按日期安排。每项均须通过验收后再进入依赖它的任务。

### T00 · 技术验证门〔P0〕

**依赖：** 仓库骨架。

- [ ] tauri-specta 从 Rust 命令生成 TS 绑定并在前端类型检查通过。
- [ ] tauri-driver + WebdriverIO 能在 Windows 上启动应用并完成一次命令调用断言。
- [ ] tree-sitter-python、git2 在本机 MSVC 环境下编译并通过最小功能测试。
- [ ] 记录三个验证的结果；失败则调整选型并在设计中留痕。

**验收：** 三项验证均有可执行的最小测试与明确结论。

### T01 · 模块协议与校验器〔P0〕

**依赖：** T00。

- [ ] 在 `heron-domain` 用 serde 定义 `module.yaml` 模型：`schema_version`、`id`、`name`、`version`、`science`、`runner`、`parameters`、`outputs`、`validation`。
- [ ] 参数类型支持 `integer / number / boolean / string / enum / file`，含默认值、数值范围、单位（展示元数据）、必填规则与跨字段校验入口。
- [ ] `runner` 支持 `kind: python | executable` 与 `timeout_seconds`（平台默认 600s）；`executable` 使用 `args` 占位符列表（仅允许 `{config}` / `{output}` / `{module_root}`），平台替换为绝对路径后直接启动，不经 shell。
- [ ] `runner.dependencies` 声明 Python 依赖；平台只检查可导入性（不解析版本约束），缺失时在提交前拒绝并列出模块名。
- [ ] 定义 `events.jsonl` 行格式：`{seq, ts, type: progress | message | warning | error, progress?, message?}`；`seq` 单调递增，平台校验连续性与字段。
- [ ] 定义 Runner I/O 协议：`config.json`、`events.jsonl`、`result.json`、产物清单与相对路径规则。
- [ ] 定义 `validation.checks`（指标 + 比较 + 阈值）语义，供平台独立评估。
- [ ] 实现模块扫描、唯一 ID 校验、路径安全检查与结构化错误报告。
- [ ] 为合法模块、缺字段、重复 ID、无效路径、未知协议版本、非法 checks 编写测试。

**验收：** 新增一个合法模块目录即可被发现；无效模块被拒绝并显示明确原因；科研模块无需依赖平台内部实现。

### T02 · 命令层与前端骨架〔P0〕

**依赖：** T01。

- [ ] 实现命令：模块列表/详情、理论文档读取、只读源文件访问、设置读写、Python 环境预检。
- [ ] 统一 `CommandError` 与错误语义；tauri-specta 生成前端类型，禁止手写重复类型。
- [ ] 限制源码读取范围到已登记模块根目录：受限根 + 相对路径，canonicalize 后校验前缀，拒绝 `../` 与符号链接越界。
- [ ] 前端按 bulletproof-react 结构搭建：路由、Provider、Ant Design token、TanStack Query。
- [ ] 实现应用数据目录：首次启动播种示范模块；开发模式指向仓库 `modules/`；`HERON_DATA_DIR` 可覆盖。
- [ ] 引入 single-instance 插件：二次启动聚焦已有窗口，避免并发写 DB 与 runs。
- [ ] 新增 `features/settings` 页面：解释器路径、环境检测、版本信息；模块根固定应用数据目录，数据目录仅通过 `HERON_DATA_DIR` 覆盖。
- [ ] 源码读取限文本扩展名白名单，单文件 ≤ 2 MB，UTF-8。
- [ ] 不提供任意 shell 命令接口；不使用 HTTP。

**验收：** 界面返回真实模块元数据；错误状态可预测；越界路径请求被拒绝；类型生成可重复。

### T03 · 函数索引与理论关联〔P0〕

**依赖：** T01、T02。

- [ ] 用 tree-sitter 提取 Python 函数名、相对路径、起止行与 docstring；v1 仅保证 Python。
- [ ] 定义函数稳定定位信息：`module_id + relative_path + qualified_name + (git_commit | content_hash)`；行号只作展示位置，不作永久 ID。
- [ ] 解析 docstring 中以 `Theory:` / `Validation:` 开头的行，值支持逗号分隔的多个引用。
- [ ] 校验理论锚点（GitHub 风格 slug，匹配英文标题）与测试函数是否存在；失效标记为「未关联」，不生成虚构解释。
- [ ] 符号索引按需解析并在内存缓存；缓存键为模块内容哈希 + commit，模块内容变化后失效重算。
- [ ] 提供符号列表与单函数关联信息命令。

**验收：** 点击一个真实函数，能够定位源码并打开正确的理论章节与关联测试；链接失效能被检查发现。

### T04 · 前端模块与代码阅读界面〔P0〕

**依赖：** T02、T03。

- [ ] 实现模块目录、模块详情、函数树与只读代码浏览器（Monaco，行高亮定位）。
- [ ] 使用三栏布局：左侧模块/函数、中间源码/理论、右侧函数说明/验证证据。
- [ ] 渲染数学公式、适用假设、参数单位、关键错误与关联测试。
- [ ] 使用 Ant Design token 建立统一的中文字体层级、间距、圆角与克制配色；不使用默认主题色堆叠。
- [ ] 每个交互必须接通真实命令；无对应能力则不显示操作入口。

**验收：** 从模块目录进入任一已索引核心函数，完成「函数 → 源码 → 公式 → 测试」的浏览闭环。

### T05 · 二维声波正演示范模块〔P0〕

**依赖：** T01。

- [ ] 实现二维标量声波方程的 CPU 基准求解器：

  \[
  u_{tt}=v(x,z)^2(u_{xx}+u_{zz})+f(x,z,t).
  \]

- [ ] 使用空间五点、时间二阶中心差分，明确数组顺序（`[z, x]`）、空间单位（米）、源项定义（Ricker 子波、软源注入）与零初始条件。
- [ ] 实现齐次 Dirichlet 边界，并明确它会产生边界反射，不是吸收边界。
- [ ] 首版使用有限且大于零的常速度标量；异质速度文件输入延后支持。
- [ ] 实现参数校验，包括正网格间距、合法源位置，以及该离散格式的 CFL 条件（常速度时 `v_max = velocity`）：

  \[
  v_{\max}\Delta t\sqrt{\Delta x^{-2}+\Delta z^{-2}}\leq 1.
  \]

- [ ] 尺寸参数带 `maximum`；Runner 计算前估算快照内存，超过 512 MB 直接拒绝。
- [ ] 提供独立 CLI Runner：读取配置，写出 `snapshots.npz`（坐标 + 快照序列 + 最终场）、`preview.png`、`preview.gif` 与 `result.json`（含 metrics）。
- [ ] 为数值核心编写理论文档与函数级说明。

**验收：** 无需启动桌面应用即可运行示范模块，并输出完整结果；非法参数在计算前被拒绝。

### T06 · 数值正确性与科研验证〔P0〕

**依赖：** T05。

- [ ] 二次多项式测试离散 Laplacian 的内点计算。
- [ ] 与独立 NumPy 参考实现做小网格交叉对照。
- [ ] 用制造解或解析解进行网格收敛测试，验证预期二阶趋势；明确边界与源项一致性。
- [ ] 覆盖 CFL 拒绝、边界条件、异常输入、NaN/Inf 处理。
- [ ] 区分**程序执行完成**和**科研验证通过**两种状态。
- [ ] 记录数值容差；不将图像相似或跨设备逐位一致作为正确性标准。

**验收：** 数值测试有可检查的误差值、容差和通过/失败结论；故意注入错误能触发失败。

### T07 · 执行引擎与实验状态管理〔P0〕

**依赖：** T01、T02、T05。

- [ ] `heron-exec` 以独立子进程执行已登记的受信任 Runner，不在 UI 线程或命令线程直接运行计算。
- [ ] v1 最多同时执行一个实验；实现 `queued / running / succeeded / failed / canceled / interrupted` 状态。
- [ ] 实现参数快照、标准输出/错误日志、进度事件、退出码、超时（模块声明，默认 600s）与取消。
- [ ] Runner 退出码 0 只代表正常结束；平台必须校验 `result.json` 存在、可解析、产物齐全，否则判执行失败，防止假成功。
- [ ] Worker 异常或进程退出时正确更新状态：启动时残留 `running` 置为 `interrupted`，`queued` 自动重新入队并开始执行。
- [ ] 仅允许 Runner 将产物写入平台分配的实验目录；校验实际返回的产物路径。
- [ ] 运行中关闭窗口弹出确认：取消实验并退出 / 继续等待 / 直接退出。
- [ ] 进度通过 Tauri Channel 实时转发；`events.jsonl` 是唯一事件流，重开窗口按 `seq` 游标回放，不双写 SQLite。

**验收：** 界面能启动真实实验、查看进度与日志、取消执行；失败或崩溃不会显示为成功。本地进程隔离不被宣称为安全沙箱。

### T08 · 实验追溯与产物管理〔P0〕

**依赖：** T07。

- [ ] SQLite 维护实验及产物元数据；文件系统维护参数、日志、原始输出和预览。
- [ ] 每次运行建立独立目录，并记录模块 ID/版本、参数、输入哈希、Git commit、dirty 状态、环境摘要、产物 SHA-256。
- [ ] 模块不在 git 仓库时，记录模块目录内容哈希并明确标注「无版本基线」；未提交工作区变更标记为「不具备严格版本回放依据」。
- [ ] 区分 `execution_status` 与 `validation_status`；指标唯一来源为 `result.json`，后者由平台评估 `validation.checks` 得出；`checks` 引用的指标缺失时按失败处理。
- [ ] 实现安全的产物读取与实验历史查询；检查文件是否丢失或哈希不匹配，并如实报告。

**建议产物结构：**

```text
<app_data_dir>/runs/<run_id>/
├── run.json
├── provenance.json
├── stdout.log
├── stderr.log
├── events.jsonl
├── result.json
└── artifacts/
    ├── snapshots.npz
    ├── preview.png
    └── preview.gif
```

**验收：** 任一历史实验都能查到输入参数、真实源码版本、运行状态、验证指标及可读取的结果；损坏产物会被识别。

### T09 · 实验前端工作台〔P0〕

**依赖：** T04、T07、T08。

- [ ] 根据模块参数协议生成表单，支持数字、布尔、字符串、枚举与文件选择；展示单位、默认值和校验错误。
- [ ] 通过真实命令提交实验，展示任务进度、日志、取消、成功与失败状态。
- [ ] 展示波场动画（`preview.gif`）、数值指标、原始产物与历史实验列表；预览图内联（≤ 20 MB），大产物经保存对话框导出。
- [ ] 展示关联的模块版本、Git commit（或内容哈希降级）和验证结论。
- [ ] 进度使用 Channel；重开窗口按游标回放，不依赖推送是否到达。

**验收：** 从选择模块到运行、查看原始结果、重开历史记录，全过程不依赖 mock。

### T10 · 集成测试与交付检查〔P0〕

**依赖：** T03、T04、T06、T09。

- [ ] 覆盖模块协议、路径安全、Runner、状态转换、产物校验的自动化测试。
- [ ] 使用 WebdriverIO + tauri-driver 完成真实端到端场景：模块 → 函数 → 原理 → 实验 → 证据。
- [ ] 测试非法参数、失败、超时、取消、窗口关闭重开与产物缺失。
- [ ] 完成 README：环境要求（Rust MSVC、Node、Python 解释器）、安装、启动、运行测试、示范操作、已知限制。
- [ ] 逐个检查可见按钮是否接入真实逻辑；删除不可用或没有价值的入口。
- [ ] 建立最小 CI：fmt / clippy / cargo test / typecheck / lint / vitest / build。

**验收：** 新环境根据 README 可以完成上述流程；不需要手工修改数据库、补写结果或跳过验证。

## 6. 最小协议示例

`module.yaml` 为 Heron 自定义协议，不假定与其他工具兼容。

```yaml
schema_version: "0.1"
id: acoustics.wave2d.fd2
name: 2D Acoustic Wave — FD2
version: "0.0.1"
science:
  theory: theory.md
  assumptions:
    - constant-density scalar model
    - second-order centered differences
    - homogeneous Dirichlet boundary
runner:
  kind: python
  entry: src/runner.py
  timeout_seconds: 600
  dependencies: [numpy, matplotlib]
parameters:
  nx: { type: integer, default: 128, minimum: 16, maximum: 1024 }
  nz: { type: integer, default: 128, minimum: 16, maximum: 1024 }
  dx: { type: number, default: 10.0, exclusive_minimum: 0, unit: m }
  dz: { type: number, default: 10.0, exclusive_minimum: 0, unit: m }
  dt: { type: number, default: 0.001, exclusive_minimum: 0, unit: s }
  nt: { type: integer, default: 300, minimum: 1, maximum: 20000 }
  velocity: { type: number, default: 1500.0, exclusive_minimum: 0, unit: m/s }
  source_x: { type: number, default: 640.0, unit: m }
  source_z: { type: number, default: 640.0, unit: m }
  source_frequency: { type: number, default: 25.0, exclusive_minimum: 0, unit: Hz }
  source_amplitude: { type: number, default: 1.0 }
  snapshot_every: { type: integer, default: 10, minimum: 1 }
outputs:
  - { name: wavefield, format: npz }
  - { name: preview, format: png }
  - { name: animation, format: gif }
validation:
  tests:
    - tests/test_numerics.py
  checks:
    - { metric: cfl_number, op: lte, value: 1.0 }
    - { metric: max_abs_u, op: gt, value: 0.0 }
    - { metric: all_finite, op: eq, value: true }
```

Runner 调用约定：

```bash
python src/runner.py --config /path/to/run.json --output /path/to/output
```

- `run.json` 由平台生成并只包含 `schema_version` 与已校验参数；平台与模块分别校验。
- Runner 向 `--output` 目录写入 `events.jsonl`（逐条 flush）、`result.json` 与产物；`result.json` 含 `metrics` 与产物相对路径清单，是指标唯一来源。
- `events.jsonl` 每行为 `{seq, ts, type, progress, message}`，`type ∈ progress | message | warning | error`，`seq` 单调递增。
- 平台复算产物 SHA-256；Runner 自报哈希不作为依据。
- 程序退出码为零只代表正常结束；实验验证结果由平台按 `validation.checks` 判断，模块 pytest 套件独立运行。

## 7. 函数文档标准

| 函数类别 | 最低要求 |
|---|---|
| 普通自有函数 | 作用、关键输入输出、异常/副作用；简单辅助函数避免重复解释代码本身 |
| 科研核心函数 | 普通要求 + 理论公式、离散方法、假设、误差/稳定性、关联测试 |
| 公共命令/DTO | 请求与响应类型、参数校验、错误语义、相关测试 |

核心函数在 docstring 中提供可校验的引用。理论文档使用**英文标题、中文正文**，锚点为 GitHub 风格 slug（小写、空格转连字符），保证代码引用为 ASCII 且渲染一致：

```python
def laplacian_2d(u, dx: float, dz: float):
    """Compute the 2D discrete Laplacian on interior cells.

    Purpose: Approximate the sum of second spatial derivatives.
    Inputs: u is indexed as [z, x]; dx and dz are positive spacings.
    Method: Second-order centered finite differences.
    Theory: theory.md#spatial-discretization
    Accuracy: O(dx**2 + dz**2) for smooth interior fields.
    Validation: tests/test_numerics.py::test_laplacian_polynomial
    """
    raise NotImplementedError  # 文档格式示意，非可执行实现
```

**检查原则：** 能自动核实「说明存在、链接有效、测试存在」，但不能据此声称公式与实现科学正确。未经验证的 AI 解释不得直接作为事实展示。

## 8. IPC 命令清单

不使用 HTTP 与 SSE。命令命名 `verb_noun`，全部返回 `Result<T, CommandError>`：

| 命令 | 用途 |
|---|---|
| `list_modules` | 模块列表 |
| `get_module` | 模块详情与参数协议 |
| `get_module_symbols` | 函数索引与关联状态 |
| `read_module_source` | 只读源码（相对路径、行范围） |
| `get_module_theory` | 理论文档原文与锚点列表 |
| `start_run` | 校验参数并入队，返回 `run_id` 与进度 Channel |
| `get_run` | 实验状态、参数、指标、验证结果 |
| `list_runs` | 实验历史 |
| `get_run_events` | 按游标返回增量事件（回放） |
| `cancel_run` | 取消实验 |
| `read_artifact` | 读取已登记产物：PNG/GIF 内联 base64（≤ 20 MB），校验哈希 |
| `export_artifact` | 大产物另存：保存对话框 + 哈希校验后由 Rust 复制，不经 JS |
| `get_settings` / `update_settings` | 解释器路径等应用设置 |
| `check_python_env` | 预检 Python 模块依赖 |

## 9. 数据目录与溯源

```text
<app_data_dir>/          # 开发时可用 HERON_DATA_DIR 覆盖
├── config.json          # 解释器路径、模块根等设置
├── heron.db             # SQLite：runs、artifacts
├── modules/             # 首次启动播种示范模块，之后归用户维护
├── inputs/              # 其他模块使用的内容寻址输入
└── runs/<run_id>/       # 见 T08 产物结构
```

- 模块版本基线：git2 向上探测 `.git`，在仓库中记录 commit + dirty；否则记录模块目录内容哈希并标注「无版本基线」。
- 输入文件内容寻址存储，实验记录其哈希；取消或中断的运行保留审计目录但不登记产物。

## 10. 跨任务质量门禁

每项任务均需满足以下检查，不能仅因「界面出现」或「代码提交」就宣称完成：

- [ ] 界面交互真实接通 Tauri 命令与真实 Runner，不靠假数据展示完成状态。
- [ ] 命令类型、参数校验与错误状态有自动化测试。
- [ ] 科研核心函数存在真实源码、理论关联和数值验证。
- [ ] 新增行为有自动化测试，并实际执行；记录失败项与未覆盖范围。
- [ ] 实验结果能够追溯输入、参数、源码版本和环境。
- [ ] 不同状态（程序完成、科学验证通过）分别展示。
- [ ] 文档与实现同步变更；无法核实的内容明确标记为未验证。

## 11. 优先级与删减规则

**P0：** T00–T10 的主闭环；允许简化界面，但不允许假数据、假验证或缺失运行链路。

**可延后：** 异质速度文件输入、C/C++ 以外的更多语言索引、多模块根管理、实验对比、托盘驻留、安装包发布自动化、远程执行、AI 助手。

**不能删减：** 真实科研算法、函数—原理关联、基础数值测试、端到端闭环、实验来源记录。

**建议执行方式：** 每次只交付一个边界清楚的工作包；先固定 IPC 契约和验收测试，再交给 Coding Agent 实现。完成时必须列明修改文件、测试命令、测试结果与未完成项。
