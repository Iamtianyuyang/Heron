# AGENTS.md — 模块化规范

> 前端遵循 [bulletproof-react](https://github.com/alan2207/bulletproof-react)；Rust 遵循 Cargo workspace 特性分层。设计与验收见 `docs/Heron_DESIGN.md`。

## 前端

```text
frontend/src/
├── app/            # 路由、Provider、全局布局
├── assets/
├── components/     # 跨 feature 共享组件
├── config/
├── features/       # modules / code-reader / experiments / settings
├── hooks/
├── lib/            # ipc 封装、bindings（生成物）
├── stores/         # 仅应用级状态
├── testing/
├── types/
└── utils/
```

feature 内部按需使用：`api/`、`assets/`、`components/`、`hooks/`、`stores/`、`types/`、`utils/`。

**规则**

- 单向流动：`shared → features → app`；共享代码可被任何层引用，feature 只能引用共享代码，app 可引用两者。
- 禁止 feature 之间互相导入，跨 feature 组合只在 `frontend/src/app` 完成。
- 不使用 barrel 文件，直接导入具体文件（保证 Vite tree-shaking）。
- 绝对导入统一使用 `@/` 前缀。
- 业务代码尽量收敛在 feature 内；共享层只放被复用的代码。
- 前后端共享类型唯一来源是 `heron-domain`（specta 生成 `frontend/src/lib/bindings.ts`），禁止手写重复类型。

**用 ESLint 强制上述边界**

```js
'import/no-restricted-paths': ['error', { zones: [
  { target: './frontend/src/features/modules',     from: './frontend/src/features', except: ['./modules'] },
  { target: './frontend/src/features/code-reader', from: './frontend/src/features', except: ['./code-reader'] },
  { target: './frontend/src/features/experiments', from: './frontend/src/features', except: ['./experiments'] },
  { target: './frontend/src/features/settings',    from: './frontend/src/features', except: ['./settings'] },
  { target: './frontend/src/features', from: './frontend/src/app' },
  { target: ['./frontend/src/components', './frontend/src/hooks', './frontend/src/lib', './frontend/src/types', './frontend/src/utils'],
    from: ['./frontend/src/features', './frontend/src/app'] },
]}],
```

## Rust

```text
src-tauri/              # 薄壳：窗口、命令注册、状态装配
crates/
├── heron-domain/       # 协议类型、参数模型、错误（共享核心）
├── heron-index/        # tree-sitter 索引
├── heron-exec/         # 运行状态机、Runner 子进程
└── heron-store/        # SQLite、溯源、哈希
```

**依赖方向（由 Cargo 编译期强制）**

```text
src-tauri → heron-index ─┐
          → heron-exec ──┼→ heron-domain
          → heron-store ─┘
```

**规则**

- `heron-domain` 不依赖任何内部 crate；禁止反向依赖与循环依赖。
- `src-tauri` 命令只做薄适配：反序列化 → 调用 crate → 映射错误，业务逻辑不进入命令层。
- DTO 与协议类型统一放 `heron-domain`（serde + specta），不为 IPC 另造重复模型。
- crate 内模块默认 `pub(crate)`；公共 API 在 `lib.rs` 显式 `pub use`，禁止 glob re-export。
- 每个 crate 定义自己的错误 enum（thiserror）；`anyhow` 只允许出现在二进制入口内部。
- 阻塞操作（文件 IO、SQLite、子进程等待）不得阻塞 UI 线程：异步命令 + `spawn_blocking`。
- 涉及文件路径的 API 接收「受限根 + 相对路径」，canonicalize 后校验前缀，拒绝越界。
- 禁止借助 shell 执行命令（一律直接 spawn）或提供通用命令执行接口；Runner 参数只来自已登记模块协议。
