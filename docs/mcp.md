# MCP 外部客户端接入指南

本文档说明外部程序（Claude Code、Claude Desktop、Cursor、VS Code、Cherry Studio、Cline 或自定义脚本）如何通过 MCP 调用 Modbus Tool 的内置工具。

当前提供两种传输方式，共享同一套工具注册表、能力开关、自主级别与审计：

| 方式 | 适用场景 | 开启方式 | 默认地址 |
| --- | --- | --- | --- |
| **stdio**（`--mcp`） | 本机 MCP 客户端直接拉起子进程 | 设置页「启用 MCP 工具入口」 | 无端口，标准输入输出 |
| **HTTP / 局域网**（Streamable HTTP） | 外部程序 / 局域网内其他机器远程调用 | 设置页「启用 HTTP / 局域网 MCP 服务」 | `http://<本机IP>:8330/mcp`（端口默认 8330） |

- stdio 入口实现：`src-tauri/src/mcp_stdio.rs`
- HTTP 入口实现：`src-tauri/src/mcp_http.rs`（随桌面应用启动/停止，监听 `0.0.0.0:<mcpHttpPort>`）
- 启动分支：`src-tauri/src/main.rs`（检测到 `--mcp` 参数时只运行 stdio MCP 服务，不启动桌面窗口）
- 工具注册表：`src-tauri/src/ai/tools/`（与应用内「AI 助手」共用同一套 Tool Registry）

## 1. 工作原理

### 1.1 stdio 模式

`modbus-tool.exe --mcp` 启动一个**独立的 JSON-RPC 2.0 over stdio 服务进程**：

| 项 | 说明 |
| --- | --- |
| 传输方式 | 标准输入 / 标准输出（stdio） |
| 消息格式 | **按行分隔的 JSON**（每条消息占一行，以 `\n` 结尾），不使用 `Content-Length` 头 |
| 协议版本 | `initialize` 时回显客户端传入的 `protocolVersion`，缺省为 `2024-11-05` |
| 服务名 | `serverInfo.name = "modbus-tool"`，版本取应用 `Cargo.toml` 版本号 |
| 支持方法 | `initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call` |
| 通知消息 | 没有 `id` 的 JSON-RPC 通知（如 `notifications/initialized`）不会返回响应 |
| 生命周期 | 进程随 stdin 关闭（EOF）退出，并自动停止所有连接、扫描、MQTT、SSH、数据库、文件服务与自动化任务 |

由于每次调用都会启动一个独立进程，MCP 模式与桌面前端**不共享内存中的连接状态**，但共享同一份磁盘数据：AI 配置与能力开关、已保存的目标与本地加密凭据库、自动化任务库、审计数据库、诊断报告库。需要连续交互的操作（如 `ssh_connect` 后再 `ssh_execute`）应在同一个 MCP 会话进程内依次调用。

### 1.2 HTTP / 局域网模式

勾选设置页 **「启用 HTTP / 局域网 MCP 服务」** 并保存后，**桌面应用运行期间**会在 `0.0.0.0:<端口>` 启动内置 HTTP 服务（端口默认 **8330**，可在设置页修改，范围 1-65535）：

| 项 | 说明 |
| --- | --- |
| 传输方式 | MCP Streamable HTTP（无状态；每个 POST 独立处理） |
| 端点 | `POST /mcp` —— 发送单条 JSON-RPC 消息，或 JSON 数组批量消息 |
| 健康检查 | `GET /health` → `{"status":"ok","service":"modbus-tool","transport":"http","endpoint":"/mcp"}` |
| 通知消息 | 没有 `id` 的 JSON-RPC 通知返回 `202 Accepted` 且无响应体 |
| 方法 | 与 stdio 相同：`initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call` |
| 响应 | `Content-Type: application/json`；若客户端发起 `GET /mcp` 请求 SSE 流，返回 `405 Method Not Allowed`；`DELETE /mcp` 返回 `204` |
| 生命周期 | 开关关闭、修改端口或退出应用后自动停止；应用启动时按已保存配置自动拉起 |
| 共享状态 | 运行在桌面应用进程内，**与应用共享内存中的会话/连接/任务状态**，也共享同一套保存的目标、凭据、任务库与审计数据库 |

局域网其他机器可通过 `http://<运行应用的电脑 IP>:8330/mcp` 访问（设置页状态栏会列出本机可用地址）。HTTP 服务**默认关闭**，开启后对所在局域网暴露工具入口，请仅在可信网络中使用。

## 2. 前置配置（必须）

外部 MCP 模式读取与应用相同的 AI 配置文件（`<应用数据目录>/ai/config.json`），默认 `mcpEnabled`、`mcpHttpEnabled` 与各项自主级别都是关闭/保守的，必须先配置：

1. 打开应用 → **设置 → AI 助手**。
2. 按需开启入口开关：
   - **stdio 模式**：打开 **「启用 MCP 工具入口」**（对应 `mcpEnabled: true`）。未开启时 stdio 的 `tools/list` 返回空数组，`tools/call` 返回错误文本。
   - **HTTP / 局域网模式**：打开 **「启用 HTTP / 局域网 MCP 服务」**（对应 `mcpHttpEnabled: true`），并在「HTTP 监听端口」填写端口（默认 `8330`）。与 stdio 开关相互独立。
3. 按需打开各能力域开关（默认全部开启）：
   `工作区`（`workspace`）、`设备扫描`（`scans`）、`网络诊断工具`（`networkTools`）、`SSH/SFTP`（`ssh`）、`数据库`（`database`）、`MQTT`（`mqtt`）、`任务自动化`（`automation`）、`Web 文件服务`（`fileserver`）、`本地文件读写`（`localFiles`）。`knowledge` 类工具不受开关限制。
4. 如需外部客户端执行**写 / 敏感操作**（写寄存器、SSH 命令、SQL 写入、MQTT 发布、运行自动化任务、删除文件、启动文件服务等），把自主级别设为 **「完全权限」**（`autonomy: "full"`）。默认的「逐次确认」（`autonomy: "confirm"`）下，外部 MCP 没有交互授权窗口，写操作会被拒绝并记入审计。
5. 点击保存。设置会以原子写入方式写入 `config.json`。

配置文件位置（应用数据目录由 `APP_IDENTIFIER = com.zoneben.modbus-tool` 决定）：

| 平台 | 路径 |
| --- | --- |
| Windows | `%APPDATA%\com.zoneben.modbus-tool\ai\config.json` |
| macOS | `~/Library/Application Support/com.zoneben.modbus-tool/ai/config.json` |
| Linux | `$XDG_DATA_HOME/com.zoneben.modbus-tool/ai/config.json`（未设置时为 `~/.local/share/...`） |

设置环境变量 `MODBUS_TOOL_APP_DATA_DIR` 可覆盖应用数据目录，便于多套配置隔离（例如测试专用目录）。

配置片段示例（只需关注与 MCP 相关的字段，其余字段由应用维护）：

```json
{
  "enabled": false,
  "mcpEnabled": true,
  "mcpHttpEnabled": true,
  "mcpHttpPort": 8330,
  "autonomy": "full",
  "capabilities": {
    "workspace": true,
    "scans": true,
    "networkTools": true,
    "ssh": true,
    "database": true,
    "mqtt": true,
    "automation": true,
    "fileserver": true,
    "localFiles": true
  }
}
```

> 建议优先在应用设置页修改，而不是手改 `config.json`（保存设置会覆盖文件）。

## 3. 在 MCP 客户端中配置

把 `command` 指向 Modbus Tool 可执行文件的**绝对路径**，参数固定为 `["--mcp"]`。

### Claude Code

```bash
claude mcp add modbus-tool -- "C:\Program Files\Modbus Tool\modbus-tool.exe" --mcp
```

或在项目 `.mcp.json` 中：

```json
{
  "mcpServers": {
    "modbus-tool": {
      "command": "C:\\Program Files\\Modbus Tool\\modbus-tool.exe",
      "args": ["--mcp"]
    }
  }
}
```

### Claude Desktop / Cursor / Cherry Studio / Cline 等通用 JSON 配置

```json
{
  "mcpServers": {
    "modbus-tool": {
      "command": "C:\\Program Files\\Modbus Tool\\modbus-tool.exe",
      "args": ["--mcp"],
      "env": {
        "MODBUS_TOOL_APP_DATA_DIR": "C:\\Users\\<用户名>\\AppData\\Roaming\\com.zoneben.modbus-tool"
      }
    }
  }
}
```

`env` 可省略；仅当需要指定非默认配置目录时才填写。

### VS Code（`.vscode/mcp.json`）

```json
{
  "servers": {
    "modbus-tool": {
      "type": "stdio",
      "command": "C:\\Program Files\\Modbus Tool\\modbus-tool.exe",
      "args": ["--mcp"]
    }
  }
}
```

### 从源码运行

先构建出可执行文件（避免 `cargo run` 在 stdout 上混入构建日志）：

```bash
cargo build --manifest-path src-tauri/Cargo.toml --release
# 产物：src-tauri/target/release/modbus-tool.exe
```

然后同样以 `modbus-tool.exe --mcp` 作为 `command` / `args` 配置。macOS 上产物为 `src-tauri/target/release/modbus-tool`；Linux 为同名无扩展名文件。

### HTTP / 局域网模式客户端配置

HTTP 模式下无需配置 `command`，先确保桌面应用已启动、设置页已启用 HTTP 服务并保存，再让客户端连接 URL。把 `127.0.0.1` 换成运行应用的电脑的局域网 IP 即可远程调用。

**Claude Code**

```bash
claude mcp add --transport http modbus-tool http://127.0.0.1:8330/mcp
```

**通用 URL 配置（支持远程 HTTP MCP 的客户端）**

```json
{
  "mcpServers": {
    "modbus-tool": {
      "url": "http://192.168.1.50:8330/mcp"
    }
  }
}
```

**VS Code（`.vscode/mcp.json`）**

```json
{
  "servers": {
    "modbus-tool": {
      "type": "http",
      "url": "http://127.0.0.1:8330/mcp"
    }
  }
}
```

使用修改后的端口时，把 URL 中的 `8330` 替换为设置页填写的端口；保存设置后立即生效且界面会显示当前监听地址与端口占用错误。

## 4. 协议交互示例

### 4.1 握手与列出工具

请求（每行一条 JSON）：

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"demo-client","version":"1.0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
```

响应示例：

```json
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"modbus-tool","version":"0.23.0"},"instructions":"Modbus Tool 内置工具（...）"}}
```

```json
{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"workspace_snapshot","description":"...","inputSchema":{"type":"object",...},"annotations":{"readOnlyHint":true,"destructiveHint":false}}, ...]}}
```

`tools/list` 只返回当前 `config.json` 中能力开关允许的工具；每个工具带 MCP 安全注解：

- `readOnlyHint: true`：只读工具（风险级别 `read`）。
- `destructiveHint: true`：可能产生状态变更或被标记为 `write` / `sensitive`（外部调用需要「完全权限」）。

### 4.2 调用工具

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"network_ping","arguments":{"host":"192.168.1.10","count":4}}}
```

成功响应：

```json
{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{\n  \"...\": \"...\"\n}"}],"isError":false}}
```

工具返回的 JSON 结果会被格式化后放入 `content[0].text`（超过 60,000 字符时截断）。

工具执行失败（参数错误、连接失败、被策略拒绝、未知工具等）仍以 JSON-RPC 成功响应返回，但 `isError` 为 `true`，`content[0].text` 为错误说明。只有未知 RPC 方法（`-32601`）和 JSON 解析失败（`-32700`）才返回顶层 `error` 对象。

### 4.3 ping

```json
{"jsonrpc":"2.0","id":4,"method":"ping"}
```

响应：`{"jsonrpc":"2.0","id":4,"result":{}}`

### 4.4 HTTP 调用示例

所有 stdio 示例的 JSON 消息同样适用于 HTTP：向 `POST http://<主机>:8330/mcp` 发送消息体（`Content-Type: application/json`），响应体即 JSON-RPC 响应。

```bash
# 健康检查
curl http://127.0.0.1:8330/health

# 初始化
curl -s http://127.0.0.1:8330/mcp -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"curl","version":"1.0"}}}'

# 列出工具
curl -s http://127.0.0.1:8330/mcp -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'

# 调用工具
curl -s http://127.0.0.1:8330/mcp -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"network_ping","arguments":{"host":"192.168.1.10","count":4}}}'

# 通知（返回 202，无响应体）
curl -s -o /dev/null -w "%{http_code}\n" http://127.0.0.1:8330/mcp -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","method":"notifications/initialized"}'
```

Python（`urllib`）示例：

```python
import json, urllib.request

url = "http://192.168.1.50:8330/mcp"

def call(method, params=None, request_id=1):
    payload = {"jsonrpc": "2.0", "id": request_id, "method": method}
    if params is not None:
        payload["params"] = params
    request = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.loads(response.read().decode("utf-8"))

call("initialize", {"protocolVersion": "2025-03-26"})
print(call("tools/list", request_id=2))
print(call("tools/call", {"name": "workspace_snapshot", "arguments": {}}, request_id=3))
```

请求体上限 4 MB；格式错误的 JSON 返回 HTTP 400 与 JSON-RPC `-32700` 错误，非对象消息返回 `-32600`。

### 4.5 用脚本直接调用 stdio（Python 示例）

```python
import json, subprocess, sys

exe = r"C:\Program Files\Modbus Tool\modbus-tool.exe"
proc = subprocess.Popen(
    [exe, "--mcp"],
    stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
    encoding="utf-8", bufsize=1,
)

def send(msg):
    proc.stdin.write(json.dumps(msg) + "\n")
    proc.stdin.flush()

def recv():
    return json.loads(proc.stdout.readline())

send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
      "params": {"protocolVersion": "2024-11-05", "capabilities": {}}})
print(recv())  # initialize 结果

send({"jsonrpc": "2.0", "method": "notifications/initialized"})
send({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
tools = recv()["result"]["tools"]
print([t["name"] for t in tools])

send({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
      "params": {"name": "workspace_snapshot", "arguments": {}}})
print(recv())

proc.stdin.close()
proc.wait()
```

PowerShell 也可用重定向管道调试：

```powershell
@'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
'@ | & "C:\Program Files\Modbus Tool\modbus-tool.exe" --mcp
```

## 5. 安全策略与审计

- **能力开关**：每个工具属于一个能力域（`workspace` / `scans` / `networkTools` / `ssh` / `database` / `mqtt` / `automation` / `fileserver` / `localFiles`）。开关关闭后，工具不会出现在 `tools/list` 中，直接调用会返回「工具 X 已在设置中关闭」。stdio 与 HTTP 入口分别由 `mcpEnabled`、`mcpHttpEnabled` 控制。
- **局域网暴露**：HTTP 模式监听 `0.0.0.0`，没有额外的用户名/密码鉴权（由客户端身份以外的网络边界保护）；开启前请确认所在网络可信，或通过系统防火墙限制可访问来源端口。若只是本机程序调用，建议关闭 HTTP 模式使用 stdio，或使用防火墙仅放行 `127.0.0.1`。
- **风险分级**：工具分为 `read`、`active`、`write`、`sensitive`。部分工具按参数动态判定：
  - `network_http_request`：`GET` / `HEAD` / `OPTIONS` 视为 `read`，其他方法视为 `write`。
  - `db_query`：单条只读 SQL（`SELECT` / `SHOW` / `DESCRIBE` / `DESC` / `EXPLAIN` / `PRAGMA` / `VALUES`）视为 `read`，写语句或多语句视为 `sensitive`。
  - `network_snmp_query`：`operation = "set"` 视为 `sensitive`，其余视为 `read`。
- **外部 MCP 无交互审批**：`write` / `sensitive` 工具只有在 `autonomy` 为 `full`（设置页「完全权限」）时才会执行；否则返回错误「该操作需要人工确认，但外部 MCP 模式无法弹出授权窗口……」，并在审计表中记录 `status = denied`。
- **凭证安全**：`secret_load` / `secret_save` / `secret_delete` 不在 MCP 工具注册表中；推荐先在应用内保存 SSH / 数据库主机的加密凭据，再在调用中使用目标名称（`ssh_targets`、`db_targets`、`automation_projects_list` 可列出已配置目标）。MCP 模式出于兼容性仍允许直接传入 `host` / `username` 等参数，但不要在客户端配置文件中明文写密码。
- **审计**：所有 MCP 调用（包括被拒绝的调用）都以 `caller = "mcp"` 写入 `ai/ai.db` 的审计表，记录工具名、能力域、风险级别、脱敏后的参数与结果、状态、耗时。可在应用「AI 助手 → 审计记录」中查看和导出。
- **SSH 主机密钥**：SSH 连接为诊断用途，接受任意主机密钥，不校验 `known_hosts`；请勿在不信任的网络中使用。

## 6. 工具清单

工具名称与分组随版本演进，实际可用列表以 `tools/list` 为准。当前注册的主要工具：

| 能力域 | 工具 |
| --- | --- |
| 工作区（Modbus） | `workspace_snapshot`、`session_create`、`session_update`、`session_delete`、`session_connect`、`session_disconnect`、`session_read_once`、`session_set_polling`、`register_write`、`register_write_custom`、`definition_create`、`definition_update`、`definition_delete`、`definition_set_enabled`、`debug_start`、`debug_send`、`debug_stop`、`slave_write_value` |
| 设备扫描 | `scan_slave_ids`、`scan_addresses`、`scan_baud_rates`、`scan_network` |
| 网络诊断 | `network_ping`、`network_traceroute`、`network_dns_query`、`network_telnet_test`、`network_http_request`、`network_download_file`、`network_ssl_cert`、`network_snmp_query`、`network_arp_scan`、`network_lan_discovery`、`network_public_ip`、`network_speedtest`、`network_port_list`、`web_page_view` |
| 本地文件 | `file_read_text`、`file_write_text`、`file_edit_text`、`file_copy`、`file_move`、`file_delete` |
| SSH / SFTP | `ssh_targets`、`ssh_list`、`ssh_connect`、`ssh_disconnect`、`ssh_send`、`ssh_read`、`ssh_execute`、`ssh_sftp_list`、`ssh_upload`、`ssh_download`、`ssh_mkdir`、`ssh_remove`、`ssh_rename` |
| 数据库 | `db_targets`、`db_list`、`db_connect`、`db_disconnect`、`db_databases`、`db_tables`、`db_table_data`、`db_table_meta`、`db_query`、`db_update_row`、`db_compare_structure`、`db_compare_data`、`db_import_sql` |
| MQTT | `mqtt_brokers`、`mqtt_publish`、`mqtt_subscribe`、`mqtt_unsubscribe`、`mqtt_stop` |
| 自动化 | `automation_projects_list`、`automation_tasks_list`、`automation_task_skill`、`automation_task_source`、`automation_task_validate`、`automation_task_save`、`automation_history_list`、`automation_history_detail`、`automation_host_audit`、`automation_run`、`automation_stop`、`automation_runs_list` |
| 文件服务 | `fileserver_status`、`fileserver_start`、`fileserver_stop` |
| 知识库 / 公共 | `current_alerts`、`recent_frames`、`reports_search`、`reports_save`、`skills_list`、`skill_read`（内置 + 外部 Skills） |

补充说明：

- `ssh_execute` 支持 `sudo: true`（别名 `become: true`，命令以 `sudo` 开头时自动识别），使用已保存的登录密码经 SSH 标准输入执行 `sudo -S`，超时 `timeoutMs` 最大 600000 ms。若为密钥认证且未保存密码，需远端配置免密 sudo。
- 桌面应用会把 SSH 控制台的终端配置与数据库连接配置实时同步到应用数据目录的 `ai-inventory.json`；`ssh_targets` / `db_targets` 与 `ssh_list`（返回 `sessions` 与 `targets`）因此能识别界面中添加的终端与连接，`--mcp` 独立进程也会读取该快照（凭据仍从本机加密凭据库按 id 加载）。
- 数据库写工具新增 `db_create_database`（MySQL `CREATE DATABASE`，可选字符集/排序规则）、`db_insert_row`、`db_delete_row`，与界面「新建数据库 / 新增行 / 删除行」共用同一实现，默认需要人工确认。
- `automation_task_skill` 提供任务包 YAML 结构、模板语法、步骤动作与示例，生成/校验自动化任务前先读取该技能。
- 完整的 SSH 工具参数细节见 [`ssh-mcp.md`](./ssh-mcp.md)。

## 7. 故障排查

| 现象 | 原因与处理 |
| --- | --- |
| `tools/list` 返回 `[]` | 对应入口未开启：stdio 检查 `mcpEnabled`，HTTP 检查 `mcpHttpEnabled`；或 `config.json` 不存在/未保存过设置。 |
| HTTP 无法连接 `http://<IP>:8330/mcp` | 未保存含「启用 HTTP / 局域网 MCP 服务」的设置、桌面应用未运行、端口被其他程序占用（设置页状态栏会显示监听失败原因），或防火墙拦截入站端口。 |
| HTTP 返回「HTTP MCP 服务未启用」 | 配置中 `mcpHttpEnabled` 为 `false`；在设置页开启并保存。 |
| 局域网其他机器访问失败 | 确认使用运行应用电脑的局域网 IP、系统防火墙允许该端口入站、设备在同一可路由网段；本机 `http://127.0.0.1:<端口>/mcp` 可用说明服务本身正常。 |
| `GET /mcp` 返回 405 | 正常：本服务为无状态 JSON 响应模式，不提供 SSE 单向流，请改用 `POST /mcp`。 |
| 端口填写无效 | 端口必须是 1-65535 的整数；保存时前端会拦截并提示。 |
| 调用写工具返回「该操作需要人工确认，但外部 MCP 模式无法弹出授权窗口」 | 自主级别为「逐次确认」。仅测试环境可改为「完全权限」。 |
| 返回「工具 X 已在设置中关闭」 | 该工具对应的能力域开关关闭，或工具名拼写错误。 |
| 返回「未知工具: X」 | 工具名不在注册表中（或当前版本不存在）。 |
| 客户端连不上 / 无响应 | 确认 `command` 为可执行文件绝对路径、参数包含 `--mcp`；确认客户端使用按行 JSON 的 stdio MCP 传输；检查是否指定了错误的 `MODBUS_TOOL_APP_DATA_DIR`。 |
| 修改设置后未生效 | 每次请求都会重新读取 `config.json`，一般立即生效；若客户端缓存了工具列表，请重新加载 MCP 服务器。 |
| 调试服务端错误 | 服务启动失败（例如数据目录无法创建、审计数据库打开失败）会向 stderr 输出 `MCP server failed: <原因>` 并以退出码 1 结束。 |

## 8. 给外部程序的集成建议

1. 启动后先调用 `initialize`，发送 `notifications/initialized`，再 `tools/list` 获取最新工具清单与 `inputSchema`，不要硬编码参数结构；HTTP 模式每次请求独立，客户端可直接按无状态方式调用（`initialize` 可选但建议发送）。
2. 检查返回 `isError` 字段；工具错误是业务结果，不是连接中断。
3. 在同一个进程内完成存在前置依赖的调用（例如 `ssh_connect` → `ssh_execute` → `ssh_disconnect`，`fileserver_start` → `fileserver_status` → `fileserver_stop`），用完关闭 stdin 以释放连接与资源。
4. 只读查询工具（`workspace_snapshot`、`scan_slave_ids`、`network_ping`、`ssh_targets`、`db_targets`、`reports_search` 等）可在默认「逐次确认」模式下直接调用；写操作请显式评估风险后再开启「完全权限」。
5. 桌面应用与 MCP 服务可同时运行，但二者对共享端口、串口和文件服务的占用可能冲突；例如同一串口不能同时被两个会话打开。
