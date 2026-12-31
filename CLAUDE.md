# CLAUDE.md — 协作与发布规范

本项目是 Rust + Tauri 2 + Vue 3 + TypeScript 的桌面工具（Modbus Tool）。本文件记录在本仓库工作的约定，所有改动都必须遵守。

## 本地检查（提交前必须全部通过）

前端（Node 22 + pnpm 12.4.1）：

```bash
pnpm lint
pnpm typecheck
pnpm test:unit
pnpm format:check
pnpm build
```

Rust（仓库坚持 CI-first；本机未安装 Rust 时可跳过，由 GitHub Actions 执行）：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- 本机 Rust 位于 `D:\works\rust\.rustcheck`（需设置 `CARGO_HOME`、`RUSTUP_HOME`、`PATH`），应用测试使用默认 MSVC 目标；GNU 目标测试二进制运行会失败。
- 修改前端文件后运行 `pnpm format`（Prettier）；修改 Rust 后运行 `cargo fmt --all`。
- 新增 Tauri command 必须同时更新：`src-tauri/src/lib.rs` 的 `generate_handler![]`、`src/lib/ipc.ts` 的 Tauri 桥、`src/types/commands.ts` 的 `IpcApi`、`src/lib/demo-bridge.ts` 的演示桥与 `src/types/*`。
- 新增界面文案必须同时补齐中文（`zh-CN.ts` / `*-extra.ts` 的 `ZH_*`）与英文（`EN_*`）；`src/i18n/i18n.test.ts` 会校验键一致性、空文案与组件中使用的字面 key。
- 修改功能后同步更新 `README.md` 的「已实现」列表与相关 `docs/` 文档，并补充对应单元测试。

## 提交规范

- 遵循 Conventional Commits：`<type>: <description>`，类型使用 `feat` / `fix` / `refactor` / `docs` / `test` / `chore` / `perf` / `ci`。
- 正文（可选）按要点列出主要变更、涉及的后端/前端/i18n/测试与文档。
- 常规开发直接提交到 `main` 并推送到 `origin/main`（`git@github.com:zoneBen/modbus-tool.git`）；大功能可按需开分支后合并。
- 提交前检查 `git status`，不得提交 `target/`、`dist/`、`.tmp-*` 等构建或临时产物，不得包含任何密码、Token、私钥等凭据。
- 每次功能发布自动递增版本号：`package.json`、`src-tauri/Cargo.toml` 与 `Cargo.lock`（执行 `cargo check` 自动刷新）保持一致，例如 `0.23.0` → `0.24.0`。

## GitHub Actions 构建与发布流程（参考历史规范）

仓库坚持 **CI-first**，构建统一在 GitHub Actions 上完成，本地不要求安装 Rust：

1. **完成实现与本地检查**（见上），更新 `README.md` / `docs/` 并递增版本号。
2. **提交并推送 `main`**：`git add ... && git commit`，`git push origin main`。
   - 推送后自动触发 **CI**（`.github/workflows/ci.yml`，`windows-latest`：lint、typecheck、单元测试、格式检查、前端构建、cargo fmt、clippy `-D warnings`、`cargo test --workspace`）。
3. **创建版本标签并推送**：`git tag -a v0.24.0 -m "v0.24.0" && git push origin v0.24.0`。
   - 推送 `v*` 标签自动触发 **Release Windows**（`.github/workflows/release.yml`），构建并上传：
     - `*-online-webview.exe` / `*-online-webview.msi`（使用系统 WebView2 Runtime）
     - `*-offline-webview.exe` / `*-offline-webview.msi`（内置离线 WebView2 Runtime）
     - `Modbus-Tool-v*-portable-x64.zip`（绿色便携版）
   - 标签构建会自动创建 **draft release** 并附带全部产物；也可在 Actions 页面手动 `workflow_dispatch` 运行 Release 仅产出 artifact（保留 14 天）。
4. **用 `gh` 实时监控构建并修复失败**：
   - `gh run list --limit 5` 查看最近运行状态；
   - `gh run watch <run-id>` 实时等待/跟踪；
   - 失败时 `gh run view <run-id> --log-failed` 查看失败日志，修复后在本地重新验证、提交推送（若 tag 已存在，需要删除远端旧 tag 再重新打 tag 推送：`git push origin :refs/tags/vX.Y.Z`，`git tag -f ...`，`git push origin vX.Y.Z`），直到 CI 与 Release 均 `success`。
   - 推送/打 tag 后不要提前声称构建成功，必须等到 Actions 实际返回成功。

## 架构速览

- `crates/modbus-core/`：纯 Modbus 协议核心（无 I/O 依赖）。
- `crates/ssh-automation/`：Rust 版 SSH 自动化引擎（YAML 任务、模板、表达式、执行器）。
- `src-tauri/`：Tauri 后端（会话、网络、扫描、工具、SSH、数据库、AI 助手、MCP stdio/HTTP、自动化）。
- `src/`：Vue 3 前端（Pinia store、组件、i18n、`lib/` 纯函数工具与测试）。
- `.github/workflows/`：`ci.yml`（main/PR 检查）与 `release.yml`（`v*` 标签发布）。

## 约定补充

- 数据库操作必须参数化（`?` 占位 + 驱动参数绑定），标识符使用驱动的转义函数；不要拼接未经验证的用户输入到 SQL。
- AI 工具注册表位于 `src-tauri/src/ai/tools/`，写操作使用 `ToolRisk::Sensitive` 或 `Write` 以触发人工确认并写入审计；能力开关在 `src-tauri/src/ai/model.rs` 中定义。
- 外部 MCP（`--mcp` 与 HTTP `/mcp`）与内置助手机制共享同一工具注册表与审计；前端会把 SSH / 数据库配置快照同步到 `ai-inventory.json`，新增配置来源时保持该同步逻辑。
- 更新日志维护在 `README.md` 的「已实现」与「已知限制 / 下一步」章节；`docs/development.md`、`docs/architecture.md`、`docs/mcp.md` 记录对应细节。
