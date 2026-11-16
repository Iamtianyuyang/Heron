# T00 技术验证记录

> 日期：2026-11-15 · 环境：Windows 10.0.26200 / Rust 1.99 MSVC / Node 24.14 / Edge 157.0.4341.46

| 验证项 | 命令 | 结果 |
|---|---|---|
| tauri-specta 生成 TS 绑定 | `npm run bindings` → `npm run typecheck` | 通过：生成 `frontend/src/lib/bindings.ts`，包含 `getAppInfo` 与 `AppInfo`，类型检查无错误 |
| tauri-driver + WebdriverIO 真实 E2E | `tauri-driver --native-driver .tools/msedgedriver/msedgedriver.exe` → `npm run test:e2e` | 通过：断言标题 `Heron` 与 IPC 返回值 `Heron 0.0.1 · 平台已连接` 上屏 |
| tree-sitter-python 构建与解析 | `cargo test -p heron-index` | 通过：解析 `function_definition` |
| git2 构建与仓库探测 | `cargo test -p heron-store` | 通过：从 crate 目录发现工作区 git 仓库 |
| 全量编译与测试 | `cargo check --workspace --all-targets` / `cargo test --workspace` | 通过 |
| 前端构建 | `npm run build` | 通过：JS 69.18 kB（gzip） |

## 过程中确认的实施约束

1. `#[tauri::command]` + `#[specta::specta]` 要求命令函数**非 pub**；绑定导出放在库内 `export_bindings()`，由 bin 调用，否则宏命名空间重复定义（E0255）。
2. Vite 8 默认使用 Oxc 压缩；显式 `minify: "esbuild"` 会因未安装 esbuild 失败。
3. TypeScript 新版移除了 `baseUrl`，`paths` 必须使用 `./src/*` 相对路径。
4. 调试构建加载 `build.devUrl`；E2E 运行前必须启动 Vite dev server，否则应用显示无法访问页面。

## 结论

T00 三项验证全部通过，可以进入 T01（模块协议与校验器）。
