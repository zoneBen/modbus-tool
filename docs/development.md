# 开发与构建

本文档收录技术栈、开发、测试、CI 与项目结构信息；产品功能说明见根目录 [README](../README.md)。

技术栈：**Rust + Tauri 2 + Vue 3 + TypeScript + Tailwind CSS v4 + shadcn-vue + uPlot**。协议层位于 `crates/modbus-core`，不依赖 Tauri/串口/网络。

## 本地开发

```bash
pnpm install
pnpm dev          # 浏览器 Demo，无需 Rust
```

有 Rust 工具链时：

```bash
pnpm tauri dev
```

常用检查：

```bash
pnpm lint
pnpm typecheck
pnpm test:unit
pnpm format:check
pnpm build
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`scripts/` 提供 PowerShell / Bash 包装：`dev-web`、`dev`、`check`、`build`。

## CI 构建（当前仅 Windows）

仓库坚持 CI-first，本地不要求安装 Rust：

1. 推送代码 / 提交 PR → **CI** 自动运行前端与 Rust 检查。
2. **Actions → Release Windows → Run workflow** → 同时产出在线 WebView2 小体积 NSIS/MSI、内置离线 WebView2 的 NSIS/MSI、以及绿色便携 zip，作为 artifact 下载（保留 14 天）。
3. 推送 `v*` 标签 → 自动创建 draft release 并附带以上全部产物。
4. 目标机器无法联网或缺少 WebView2 时，使用 `*-offline-webview` 安装包；绿色版依赖系统 WebView2 Runtime。

安装包未签名，Windows SmartScreen 会提示；后续阶段再加入签名与自动更新。

## 项目结构

```
crates/modbus-core/    纯协议核心（PDU、帧、值解析、模拟引擎，无 I/O 依赖）
crates/ssh-automation/ Rust 版 sshtool 自动化引擎（YAML/模板/表达式/SSH 执行/结构化结果）
src-tauri/             Tauri 应用（会话 Actor、传输、扫描、从站服务端、定义/写入、事件）
src/                   Vue 3 前端（仪器风 UI、Pinia、uPlot、i18n）
scripts/               本地与 CI 构建脚本
.github/workflows/     Windows CI + Release
docs/architecture.md   协议矩阵、Actor 与事件流、任务自动化架构
```

## 安全

- Tauri 仅启用 `core:default`、窗口主题与 `dialog:default`，不引入 opener/fs 插件
- 生产 CSP 限制为 `self` + Tauri IPC；开发 CSP 单独放开以支持 Vite HMR
- 不包含硬编码密钥
- 设备报文、扫描输入、定义参数在 Rust 边界校验长度、功能码、地址与数量范围
- 会话配置在工作区/全局配置导入时校验字段与版本，恢复后默认保持断开
- 工具箱：Ping/持续 Ping/路由跟踪/ARP 使用 Windows iphlpapi；ARP 增强模式运行时加载 Npcap `wpcap.dll` 并需要管理员权限；加载前从同一目录预加载匹配的 `Packet.dll` 并校验 `PacketGetInfo`，避免 System32 中旧 WinPcap/Windows10Pcap 干扰；非 Windows 返回明确错误
- HTTP/MQTT TLS 使用 native-tls（Windows SChannel），不引入 OpenSSL/AWS-LC 构建链；MQTT 密码不持久化
- Web 文件服务默认只监听回环地址，界面在切换 0.0.0.0 时持续提示无访问密码风险；子目录路径拒绝 `..`，解析后 canonicalize 并校验仍在共享根目录内；上传文件名消毒、路径穿越防护、重名自动后缀、请求体上限 512MB；共享根目录 canonicalize 后校验为目录
- 美化器使用 Prettier standalone + xml-formatter 动态加载，避免进入首屏 bundle；YAML 校验使用 `yaml` 包在前端解析，不上传文件内容
- 工具长任务使用前端事件缓冲与后端 taskId 关联，避免任务在 invoke 返回前完成导致 UI 停在 0%

## 相关文档

- [架构说明](architecture.md)
- [设计文档](../设计文档.txt)

任务自动化相关测试：`cargo test -p ssh-automation`（模板/表达式/校验/内存假主机执行语义）；设置 `SSH_AUTOMATION_TEST_HOST`、`SSH_AUTOMATION_TEST_USER`、`SSH_AUTOMATION_TEST_PASSWORD` 后运行 `cargo test -p ssh-automation --test real_ssh` 可执行真实主机冒烟测试（未设置时自动跳过，不要将凭据写入仓库）。

## 自动化 YAML 步骤级 if/else 扩展

除 sshtool 的任务级 `condition` + `then`/`else` 外，本项目的 Rust 引擎额外支持步骤级条件步骤：在 `steps`（以及嵌套分支、handler、`on_failure`）中可使用

```yaml
- if: env == 'prod'
  then:
    - run: echo prod
    - if: dry_run == false
      then:
        - run: echo online
  else:
    - run: echo dev
```

`if` 步骤本身不接受修饰符，`then`/`else` 至少提供其一，分支内可继续嵌套 `if` 或任何普通步骤；可视化制作器动作面板中的「步骤级 if / else」支持拖入、嵌套、属性编辑与 YAML 往返。任务级条件卡片仍按 sshtool 原生语义保留。

## 自动化参数类型与内置变量选择器

- 命令参数（`package.json` 的 `commands[].params[]`）在原有 `string`/`number`/`boolean`/`enum` 基础上新增 `file` 类型（可视化制作器中显示为「文件 / 安装包」）。运行任务时可通过「选择文件」在本地挑选安装包或任意文件，其绝对路径会作为参数变量传给任务引擎（例如在 `upload.src` 中使用 `${.参数名}`，按任务 `delims` 渲染）。
- 任务制作器的步骤属性面板、任务条件/命令、Handler、包信息参数默认值等支持模板/表达式的位置均提供「变量」按钮，打开内置变量选择器：按主机与连接、运行信息、日期时间、主机状态事实、步骤与循环分组展示并支持搜索，点击后插入到当前聚焦输入框的光标位置（模板字段生成 `${.name}` / `{{.name}}`，表达式字段生成裸变量名）。变量清单定义在 `src/lib/automation-variables.ts`。
