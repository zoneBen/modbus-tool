# 架构说明

## 目标

同时满足轻量与现代化：Tauri 使用系统 WebView，前端 Vue 3 负责仪器风交互；Rust 负责协议、时序、扫描与数据流，原始帧统一采集后推送 UI。

## 分层

```
Vue 3 (UI / 图表 / 扫描 / 工作区 / 工具箱)
   │  Tauri commands + events（帧带单调 seq）
   ▼
src-tauri (会话 Actor / 轮询 / 扫描 / 网络助手 / 工具箱 / 定义与写入)
   │  纯 Rust API
   ▼
crates/modbus-core (PDU / 帧 / 值解析 / 模拟引擎，无 I/O 依赖)
```

`modbus-core` 不依赖 tokio、serialport、Tauri 或文件系统，可独立执行 `cargo test -p modbus-core`（39 个测试，含属性测试）。

## 链路 × 帧格式

| Link | Framing | 说明 |
|---|---|---|
| Serial | RTU / ASCII | ASCII 7/8 数据位，CRLF 终止；RTU t3.5 仅用于超时排空 |
| TCP | MBAP / RTU / ASCII | MBAP 事务 ID 匹配；RTU/ASCII over TCP 按流式期望长度读取 |
| UDP | MBAP / RTU / ASCII | connected socket 过滤来源；一报文一数据报 |

已实现的关键细节：

- RTU：先读 2 字节，异常帧 5 字节；读响应 `5 + byteCount`，写响应 8 字节；超时后 t3.5 排空并重同步
- ASCII：`:` 起始、`\n` 结束，最大 513 字符，LRC 校验
- MBAP：事务 ID/协议 ID/长度校验，长度包含 unit id + PDU；TCP/UDP 事务按 TID 过滤陈旧响应
- 写操作默认不自动重试；读支持重试；广播 ID 0 只写、不等待响应
- 串口使用专用阻塞 IO 线程 + tokio oneshot 桥接，读超时 15ms 循环并受整体 deadline 约束
- 局域网扫描使用 CIDR × 端口列表 + 有界并发，单次最多 65,536 次探测；仅 502 端口可选发送 FC03 验证 Modbus；可被动读取 Banner 并标注常见服务

## 会话 Actor

每个主站会话一个 tokio 任务，独占链路并串行化事务：

```
loop {
  select! {
    command = rx.recv() => handle(command),       // 写/单次读/定义 CRUD/轮询开关
    _ = sleep_until(next_due) => run_due_polls(),  // 周期读取
  }
}
```

- 写命令优先于周期读取
- 每次事务将 TX 与 RX（或超时/错误帧）作为一个 `session:frames` 批量事件推送
- 数据事件同时返回 `words` / `formatted` / `numeric`，Rust 是解析唯一事实来源
- 点位按 `原始值 × 缩放 + 偏置` 格式化；告警在成功读取后按规则去抖，触发/恢复通过 `alert:event` 推送。每条规则带描述和等级（info/warning/critical），并可带可选恢复条件与恢复保持时间：未配置恢复条件时触发条件消失即恢复；配置后必须触发条件消失且恢复条件连续成立达到等待时间才恢复；事件携带恢复操作符/阈值/等待时间供记录与导出
- 传输错误按配置重试（读）并触发 1s→2s 退避重连
- 扫描引擎独立于会话运行，使用自己的链路；串口扫描要求端口空闲
- 从站模拟器由独立 TCP/串口服务任务持有一个 `Simulator`；新建从站携带空白稀疏映射，未配置点位时拒绝启动监听；点位发生器在监听前写入初值，并按各自刷新周期更新保持/输入寄存器或线圈/离散输入。映射更新会重建模拟器状态，避免已删除地址残留旧值。

## 网络助手

`network.rs` 提供独立于 Modbus 会话的原始 TCP/UDP 工具。`NetworkManager` 以会话 ID 为键保存多个并发链路，每个链路一个后台任务，通过命令通道发送字节：

| 模式 | 行为 |
|---|---|
| TCP 服务端 | 监听并为每个客户端启动读写任务，发送广播到全部客户端 |
| TCP 客户端 | 主动连接远端，双向原始字节 |
| UDP 服务端 | 绑定端口，回复最近一次数据来源 |
| UDP 客户端 | 本地绑定后连接远端 UDP |
| TCP 中继 | 监听一个本地客户端并转发到上游 TCP；客户端接入前也可手动向上游发送 |

状态与收发分别通过 `network:state`、`network:data` 推送，载荷带 `sessionId`，前端按会话归档日志并支持 CSV 导出。新建网络会话按模式只展示必要字段：客户端只有目标地址/端口，服务端只有监听地址/端口，中继同时需要本地监听与上游参数。

## 工具箱

`src-tauri/src/tools/` 是与 Modbus 会话、网络助手并列的本地工具后端。`ToolsManager` 负责有状态任务（Ping、持续 Ping、路由跟踪、Hash、搜索）的任务 ID、取消标志与事件；DNS、Telnet、HTTP、ARP 使用按请求返回的命令。`FileServerManager` 与 `MqttManager` 独立持有服务/连接生命周期，并在窗口关闭时停止。

| 工具 | 实现要点 |
|---|---|
| 批量 Ping | Windows `IcmpSendEcho`，IPv4，主机/CIDR 展开，最多 256 主机；按主机汇总丢包与 min/avg/max；前端默认显示存活 Tab，可切换全部结果 |
| 持续 Ping | 单目标按间隔持续 ICMP 探测，逐采样推送 `latencySample`，前端用 uPlot 绘制延迟曲线并以红色竖线标记丢包 |
| 路由跟踪 | 同一 ICMP 封装递增 TTL，逐跳发射 `tracerouteHop`，可选反向解析 |
| ARP | 原生使用 ipconfig 枚举网卡 + `SendARP`；增强模式通过 `libloading` 运行时加载 Npcap `wpcap.dll`，先从同目录预加载匹配的 `Packet.dll` 并校验 `PacketGetInfo`，避免 System32 旧 WinPcap/Windows10Pcap 干扰；发送/捕获 ARP 请求并按 IP 聚合多个 MAC 检测冲突；需要管理员权限 |
| DNS | `hickory-resolver` 0.24，系统或自定义 UDP/TCP 服务器，支持 A/AAAA/CNAME/MX/TXT/NS/SOA/SRV/PTR/CAA，缓存关闭 |
| Telnet | TCP 建链 + Banner/可选 ASCII/HEX 发送；不做 IAC 协商 |
| HTTP | `reqwest` + native-tls，方法/请求头/超时/重定向/CA；支持 JSON、x-www-form-urlencoded、multipart 文件上传（≤32MB），响应体限制 2MB；不提供跳过证书校验 |
| Web 文件服务 | `axum` 内置 HTTP 服务，共享根目录、监听地址与端口（默认 80）；支持子目录浏览、上传到当前文件夹、新建文件夹、下载流式响应、重名自动后缀、文件名消毒与路径穿越防护；网页和桌面端每个文件均可复制局域网下载链接；请求日志内存保存最近 200 条 |
| MQTT | `rumqttc` + native-tls；多 Broker 并行，支持 MQTT 3.1.1/5、用户名密码、可选 CA；每 Broker 独立事件循环与重连；消息日志在 UI 侧完整保留，不截断载荷或历史 |
| Hash | 单次分块读取同时计算 MD5/SHA-1/SHA-256/SHA-512/CRC32，可取消；前端在任务 ID 返回前缓冲工具事件，避免小文件瞬间完成导致进度停在 0% |
| 文件夹搜索 | walkdir + globset + regex + encoding_rs，跳过二进制、隐藏目录与常见构建目录；结果上限与批量事件 |
| 美化/校验/转换 | 纯前端；Prettier standalone 按需加载，XML 使用 xml-formatter，YAML 使用 `yaml` 解析并输出错误行列 |

事件统一为 `tool:event`，载荷用 `event` 字段区分 `pingProgress`、`pingResult`、`pingDone`、`latencySample`、`latencyDone`、`tracerouteHop`、`tracerouteDone`、`hashProgress`、`hashDone`、`searchProgress`、`searchHits`、`searchDone`；高频结果在 Rust 侧批量推送。MQTT 使用独立的 `mqtt:state` 与 `mqtt:message` 事件。ARP/Ping/持续 Ping/路由跟踪为 Windows IPv4 实现，非 Windows 返回明确错误。Web 文件服务通过命令轮询快照，不占用事件总线。

## AI 助手与工具注册表

`src-tauri/src/ai/` 提供内置 AI 助手与外部 MCP 共用的工具层：

- `model.rs` / `mod.rs`：配置（`ai/config.json` 支持多份模型提供方配置方案 `profiles` / `activeProfileId`，`provider` 始终镜像当前启用方案；默认方案 API Key 存于 SecretStore `ai.provider.apiKey`，其他方案为 `ai.provider.<profileId>.apiKey`）、会话/消息（含 `attachments_json` 图片附件与 `active` 压缩标记）/审计/诊断报告 SQLite（`ai/ai.db`）、审批通道、运行中插入消息队列（`ai_chat_steer`）与 Tauri 命令；事件 `ai:delta` / `ai:reasoning` / `ai:tool_call` / `ai:tool_result` / `ai:done`。
- `provider.rs` / `anthropic.rs` / `ollama.rs`：OpenAI 兼容 `/chat/completions`、Anthropic 兼容 `/v1/messages`（支持 Claude Code `ANTHROPIC_BASE_URL` 端点，如 OpenCode）与 Ollama 原生 `/api/chat`（NDJSON 流式，支持思考字段 `thinking`、工具调用与工具结果回传，Base URL 可填 `http://127.0.0.1:11434` 或 `/v1` 写法；另提供 `/api/tags` 读取本机模型与 `/api/pull` 拉取模型）三种协议；SSE/NDJSON 流式解析（按字节缓冲完整行，避免 UTF-8 跨分片损坏）、工具调用增量累积、取消令牌与超时；Anthropic 协议在未显式配置 maxTokens 时默认 16384，并在空响应且 finish_reason 为 max_tokens/length 时自动提升至 32768 重试一次；空响应会结合 finish/stop reason 与 reasoning/thinking 长度生成可操作错误并写入排查日志。前端 `components/common/MarkdownView.vue` + `lib/markdown.ts`（markdown-it，禁用原生 HTML）渲染 AI 回复与诊断报告。请求携带 `modbus-tool/<版本>` User-Agent；Anthropic 协议额外携带 `anthropic-version`、`x-opencode-session`（取当前会话 ID，保证 OpenCode Go 路由与缓存）及 `x-api-key` / `Authorization: Bearer`。请求发送失败时最多重试 3 次（指数退避），错误信息附带完整 `std::error::Error` source 链以便排查网络/代理/TLS 原因。支持视觉输入：用户消息的图片附件转换为 OpenAI `image_url` data URL 内容数组或 Anthropic base64 `image` 内容块；推理/思考增量通过 `on_reasoning` 回调实时推送 `ai:reasoning`。
- `runtime.rs`：共享 Manager 依赖；按名称从 SSH 配置 / 自动化项目主机 / 数据库配置解析目标（如“展厅主机”），密码与私钥口令仅从本地 SecretStore 加载，不进入模型上下文。
- `tools/`：统一 Tool Registry，按能力域（workspace / scans / networkTools / ssh / database / mqtt / automation / fileserver / knowledge / localFiles）声明工具 schema、风险等级（read / active / write / sensitive）与处理器，直接复用现有 Manager 与校验；知识域提供 `skills_list` / `skill_read`（只读：内置指南 + 外部 Skill 目录 `skills/`、`.skills/` 与设置页配置目录中的 Markdown/`SKILL.md`，单文件上限 256 KB、返回截断 32k 字符、按 id 去重），自动化域提供 `automation_task_skill`（只读，读取 `ai/skills/automation-task.md` 内置构建指南，支持 overview/package/schema/actions/expressions/examples/pitfalls 分节）与 `automation_task_save`（写操作，需确认），AI 生成的 PackageSource（info/commands/YAML/params）经 `save_authored_package` 校验后写入本地任务库并广播 `automation:tasks_changed`，任务列表自动刷新且支持界面导出 zip；新增 `files.rs` 本地文件基础工具（`file_read_text` 自动识别 UTF-8/UTF-16 BOM 与 GB18030 回退并支持行范围、`file_write_text` 覆盖/追加、`file_edit_text` 保留编码精确替换、`file_copy`/`file_move`/`file_delete` 文件与目录操作，写/删除需确认）与 `web.rs` 网络基础工具（`web_page_view` 抓取 HTTP(S) 页面并剥离脚本/样式/标签输出可读文本与标题，`network_download_file` 流式下载到本地临时文件后原子重命名，支持取消、超时、大小上限与 overwrite 保护）。`automation_task_save`/`automation_task_source` 返回 `packageDir`/`bundleDir`；运行时模板新增 `.bundle_dir`（与 `.app_root` 同指向任务包目录，末尾带 `/`），模板解析对遗漏前导点的变量给出明确提示，`automation_task_validate`/`automation_task_save` 会检测 `$` 缺点的内置变量与参数名；内置 Skill 强调模板变量前导点、离线文件放入 `packageDir` 并可随 zip 导出。`secret_*` 不暴露。SSH 工具的 `ssh_execute` 支持 `sudo: true`（或命令以 `sudo` 开头自动识别），使用已保存登录密码通过远端 `sudo -S` 提权，密码经 SSH 标准输入传递，不写入远端命令行。
- `agent.rs`：Agent 循环。注入脱敏后的配置快照（已配置主机、项目、会话、告警、报文摘要）；未知工具/禁用工具不执行；write/sensitive 在 `confirm` 模式下经审批通道等待用户确认，`full` 模式下自动执行但仍审计；工具输出经脱敏与截断后回填模型；每次工具调用（含拒绝）写入 `ai_audit`。每轮模型调用前及最终回复返回前会原子排空运行中插入队列（`SteerQueue`），把补充消息与图片按顺序落库并加入上下文；运行取消/失败时未处理的插入消息也会保存。
- `mcp_stdio.rs` / `mcp_http.rs`：`--mcp` 与设置页「HTTP / 局域网 MCP 服务」（`mcpHttpEnabled`，默认端口 `mcpHttpPort=8330`，监听 `0.0.0.0`，`POST /mcp`、`GET /health`）共享同一 JSON-RPC 处理器，读取同一配置与能力开关，导出注册表工具（带 MCP 安全注解）；HTTP 监听随配置保存与应用启动/退出自动启停，界面显示运行地址与绑定错误；外部 MCP 无交互审批通道，写操作仅在「完全权限」下允许；调用记入同一审计表（caller=mcp）。
- 前端：`stores/ai.ts`、`components/ai/`（对话流、可折叠思考过程块、工具卡片、审批弹窗、诊断报告 Markdown/PDF 导出、审计导出；支持运行中插入消息与输入框粘贴/选择图片预览）、`components/settings/SettingsPage.vue`（独立设置页：界面/自动化服务器地址/多方案 AI 配置与能力开关/安全密码库）；`lib/ai-context.ts` 只收集主机/数据库/MQTT/告警/报文的非敏感元数据作为上下文并规范化提供方配置方案；`lib/ai-attachments.ts` 负责图片类型/大小/数量校验与 base64 编码；思考过程块渲染在实时输出底部以便最新思考始终可见。

## 配置持久化

Tauri 进程内的会话/定义存储仍由 Rust 持有；前端在非演示模式把可恢复配置（会话参数、定义、点位、别名、告警规则、模拟器发生器）写入 WebView localStorage，并在后端工作区为空时逐个重建。重建时固定 `autoConnect: false`，因此应用重启后所有会话默认断开，由用户手动连接。网络助手参数使用独立的 localStorage 键；界面主题、语言、表格偏好由 settings store 保存。告警历史与收发日志属于运行时数据，不持久化。

全局配置导入/导出把 settings、工作区会话、网络助手会话、工具箱选择与非敏感工具默认参数封装为 `kind: "modbus-tool-config"`、`version: 1` 的 JSON。导入文件先校验 kind/version/shape，再经确认对话框执行：替换工作区会话（重建后保持断开）、替换网络会话（停止现有链路）、应用界面偏好、工具箱选择与默认参数并清空当前告警记录；扫描任务、工具运行结果/日志属于临时运行态，不随配置导入导出。MQTT Broker 配置与订阅同时保存在独立的 `mt.mqtt.v1`，并随全局配置导出/导入（不含密码）。

## 扫描

| 类型 | 实现 |
|---|---|
| 从站 ID | FC01–04 顺序探测 0–255（ID 0 跳过），异常响应视为设备存在 |
| 寄存器地址 | 分块读取，记录可读块、非零数量与首个非零地址 |
| 波特率 | 串口逐波特率重开端口探测，报告响应与延时 |
| 局域网 / 端口 | IPv4 CIDR（≤ /16）× 端口列表（≤ 256），总探测 ≤ 65,536；并发 TCP、被动 Banner、服务名；502 可选 Modbus 探测 |

事件：`scan:progress`（done/total/found/phase/finished）、`scan:result`（逐条）、`scan:done`（汇总/错误）。取消通过 `AtomicBool` 在探测间检查。`ScanManager` 以 scanId 为键可同时运行多个扫描任务；前端也按 scanId 将进度和结论路由到各自的扫描会话，局域网扫描自身还使用有界并发。

## 前端结构

- `lib/ipc.ts`：真实 Tauri 与浏览器 Demo 的统一接口
- `lib/demo-bridge.ts`：无 Rust 时的演示数据流（轮询、写入、帧、四类扫描、曲线）
- `stores/sessions.ts`：会话、定义、快照、迷你趋势历史、曲线时间序列、工作区恢复与自动保存
- `stores/alerts.ts`：告警触发/恢复记录、活动计数与未读状态
- `stores/network.ts`：多网络会话、参数持久化、按会话归档收发日志
- `stores/scans.ts`：多扫描任务、按后端 scanId 路由进度与结论
- `stores/toolbox.ts`：工具箱当前选择与全局配置导出/恢复
- `stores/mqtt.ts`：MQTT Broker 配置（不含密码）、订阅、连接状态与消息日志；配置持久化在独立 localStorage 键
- `components/tools/`：网络/开发工具分组、二级工具导航与具体工具面板
- `components/chart/`：uPlot 实时曲线（分类色板经 dataviz 校验）、跨线提示、图例、数据表
- `components/scan/`：扫描工作台，左侧任务会话、右侧进度与结论
- `components/network/`：网络工作台，多 TCP/UDP/中继会话，原始收发与日志导出
- `components/alerts/`：告警工作台，左侧复用工作区会话、右侧按会话显示记录
- 设计系统：OKLCH tokens、毛玻璃仅用于静态 chrome、等宽数值、motion-v + CSS 微动效

## IPC 事件

| 事件 | 载荷 |
|---|---|
| `session:status` | 状态、轮询开关、TX/RX/错误/延时 |
| `session:data` | 定义快照、原始 words、格式化值、数值、延时 |
| `session:frames` | TX/RX 帧（seq、方向、原始字节、解码字段、延时、状态） |
| `debug:data` / `debug:state` | 原始调试收发字节与链路状态 |
| `alert:event` | 告警触发/恢复（规则、点位、阈值、当前值、时间） |
| `network:state` / `network:data` | 网络助手链路状态与原始收发 |
| `workspace:updated` | 会话/定义配置快照 |
| `scan:progress` | 扫描类型、进度、发现数、阶段、错误 |
| `scan:result` | 单条扫描结果 |
| `scan:done` | 扫描汇总与错误 |
| `tool:event` | 网络/开发工具进度、结果、完成或错误（按 event/taskId 区分） |
| `mqtt:state` | Broker 连接状态与错误详情 |
| `mqtt:message` | 订阅收到的 MQTT 主题、QoS、retain 与文本/HEX 载荷 |

命令包含会话创建/轮询、定义 CRUD、单次读、写寄存器、原始调试、网络助手、四类扫描与取消、串口枚举、定义导入/导出文件读写，以及工具箱的 DNS/Telnet/HTTP/Ping/持续 Ping/路由跟踪/ARP/Hash/搜索、Web 文件服务启停/状态与 MQTT 启停/发布/订阅命令。

## 里程碑状态

- P1 脚手架 / 设计系统 / Demo / Windows CI — 完成，CI 已通过
- P2 协议核心与测试 — 完成
- P3 串口/TCP/UDP 传输 + 主站 Actor — 完成（串口未用真实硬件验证）
- P4 Tauri 命令/事件 + 工作区持久化 — 完成（localStorage 恢复，默认断开）
- P5 主站 UI 交互 — 定义编辑、写入、基址、检查器、点位缩放/告警完成
- P6 报文导出 + CSV 日志 — 报文/告警/调试/网络日志导出完成；周期数据日志待实现
- P7 从站模拟器 — TCP/串口服务端、空白稀疏映射、映射增删改、逐点位发生器与初值种子完成
- P8 四类扫描 — 完成；扫描工作台支持多任务并行与会话化结论
- P9 uPlot 曲线 + Windows 发布 — 曲线完成；Windows 安装包 artifact 已验证
- P10 网络助手 — 多会话工作台、TCP/UDP 客户端/服务端、TCP 中继、按模式动态参数、日志与参数持久化完成
- P11 页面化工作台 — 网络助手、设备扫描、告警记录由模态框迁移为左侧会话 + 右侧内容的全页面
- P12 工具箱第一批 — 网络诊断、IP/端口扫描与开发工具完成
- P13 工具箱第二批 — 持续 Ping 曲线、YAML 校验、HTTP 表单/文件上传、Web 文件服务与 MQTT 完成；CAN（第三批）待实现

## 后续优化

- 帧事件按 ~100ms 聚合、UI 侧回查序号（当前按事务批量）
- 按轮询周期持续写入的 CSV 数据日志
- 从站模拟 UDP 服务端与自定义映射容量
- 真实串口设备验证与 macOS/Linux CI 矩阵

## 任务自动化

`crates/ssh-automation` 是不依赖 Tauri 的纯 Rust 引擎：YAML 配置解析与加载期校验（未知字段、动作互斥、notify/job 引用、wait_for/lineinfile/template 字段组合）、Go 风格模板引擎（`${ }` / `{{ }}`、`$${` 转义、缺失键填充、FuncMap）、expr-lang 兼容表达式引擎、russh/SFTP 传输层以及步骤执行器（run/upload/download/wait_for/kill_process/template/lineinfile/set_fact/assert/join/flush_handlers、loop/register、重试与 until/changed_when/failed_when、handlers/notify、background/async/join、sudo 包装、事实采集、日志脱敏与 diff）。

`src-tauri/src/automation/` 负责平台集成：

- `manager.rs`：运行注册/停止、多主机执行、事件转发（`automation:log` / `automation:state` / `automation:done`）、自动保存历史与远端上传。
- `storage.rs` / `projects.rs` / `history.rs` / `audit.rs`：应用数据目录 `automation/` 下 SQLite（`projects`、`project_hosts`、`history_records`、`host_audit_records`）、任务包 `tasks/{task_code}/{md5}` 与历史日志 `history/{run_id}/log`。项目主机引用 SSH 配置 id 与连接快照，密码/密钥口令仍由 `tools/secrets.rs` 加密保存，运行时由前端解析传入。
- `package.rs` / `remote.rs`：任务包 zip 安全解压导入导出、作者包保存（先校验所有 YAML 再计算 md5）、远端 `/api/v1/tasks`、`/api/v1/announcements`、`/api/v1/complete-upload`。
- 运行完成后按主机/任务/步骤写入 `host_audit_records`（`automation_host_audit` 查询），并在历史详情中与每主机日志一起展示，用于审计追溯。

前端 `components/automation/` 提供一级「任务自动化」入口（任务库、项目与主机、历史与审计、公告）以及可视化拖拽任务制作器；`components/ssh/SshWorkspace.vue` 提供当前主机快捷运行入口。
