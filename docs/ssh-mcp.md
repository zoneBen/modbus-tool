# MCP / AI 统一工具接口

> 完整的外部客户端接入指南（配置路径、协议示例、客户端配置、故障排查）见 [`mcp.md`](./mcp.md)。

`modbus-tool.exe --mcp` 以 JSON-RPC 2.0 over stdio 暴露统一 Tool Registry，供外部 AI/MCP 客户端调用；应用内「AI 助手」使用同一套注册表。

## 配置与开关

工具能力开关与自主级别读取应用设置页（`设置 → AI 助手`）保存的 `ai/config.json`：

- 「启用 MCP 工具入口」关闭时 `tools/list` 返回空列表。
- 各能力域（Modbus 工作区、设备扫描、网络诊断工具、SSH/SFTP、数据库、MQTT、任务自动化、Web 文件服务）可独立开关。
- 外部 MCP 没有交互式授权窗口：write/sensitive 工具仅在自主级别为「完全权限」时允许执行，否则返回需要人工确认的错误；该限制也会写入审计记录。
- 所有 MCP 工具调用（caller=`mcp`）与应用内 AI 调用写入同一 SQLite 审计表（`ai/ai.db`），可在应用 AI 助手 → 审计记录中查看与导出。

## 示例 MCP 客户端配置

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

支持请求：`initialize`、`notifications/initialized`、`ping`、`tools/list`、`tools/call`。服务在 stdin 关闭时退出并停止所有链路。

## 工具范围

注册表按能力域导出工具，主要包括：

- 工作区：`workspace_snapshot`、`session_create/update/connect/disconnect/delete`、`session_read_once`、`register_write`、`definition_create/update/delete`、`debug_*`、`slave_write_value`
- 设备扫描：`scan_slave_ids`、`scan_addresses`、`scan_baud_rates`、`scan_network`
- 网络诊断：`network_ping`、`network_traceroute`、`network_dns_query`、`network_telnet_test`、`network_http_request`、`network_ssl_cert`、`network_snmp_query`、`network_arp_scan`、`network_lan_discovery`、`network_public_ip`、`network_speedtest`、`network_port_list`
- SSH / SFTP：`ssh_targets`、`ssh_list`、`ssh_execute`、`ssh_connect/disconnect`、`ssh_send/read`、`ssh_sftp_list`、`ssh_upload/download`、`ssh_mkdir/remove/rename`
- 数据库：`db_targets`、`db_list/connect/disconnect`、`db_databases/tables/table_data/table_meta/query`、`db_update_row`、`db_compare_*`、`db_import_sql`
- MQTT：`mqtt_brokers`、`mqtt_publish/subscribe/unsubscribe/stop`
- 自动化：`automation_projects_list`、`automation_tasks_list`、`automation_task_skill`（内置任务构建指南，按章节读取）、`automation_task_source/validate/save`（生成/更新本地任务包，保存后显示在任务库并可导出 zip）、`automation_history_*`、`automation_host_audit`、`automation_run/stop/runs_list`
- 文件服务：`fileserver_status/start/stop`
- 知识库：`current_alerts`、`recent_frames`、`reports_search`、`reports_save`、`skills_list`、`skill_read`（内置 + 外部 Skills）

应用内 AI 助手优先通过 `ssh_targets` / `automation_projects_list` / `db_targets` 识别已配置目标名称，凭据由本地加密凭据库按目标加载，模型上下文中不包含密码。外部 MCP 模式仍兼容直接传入 `host` / `username` 等参数。

`ssh_execute` 支持 `sudo: true`（也接受别名 `become: true`，命令以 `sudo` 开头时自动识别）：工具使用已保存的登录密码通过远端 `sudo -S` 非交互提权，密码经 SSH 通道标准输入发送，不写入远端命令行；超时 `timeoutMs` 最大 600000 ms，适合安装与编译类耗时命令。若主机使用密钥认证且未保存密码，需要远端配置免密 sudo，或改用密码认证并保存密码。

## 安全

- SSH 连接接受主机密钥而不校验 `known_hosts`（诊断用途）；在不信任网络中使用时请评估风险。
- 模型/外部客户端发起的工具调用全部受 Rust 端风险分级与能力开关约束；`secret_load/save/delete` 不在注册表中。
- 不要在 MCP 客户端配置中硬编码真实密码；推荐先在应用内保存凭据后按名称调用目标。
