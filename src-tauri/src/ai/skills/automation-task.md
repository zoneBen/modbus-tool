# Modbus Tool 自动化任务构建指南（Skill）

<!-- section: overview -->
## 一、概述与推荐工作流

本指南是 Rust 自动化引擎（sshtool 兼容）的唯一权威字段参考。创建或修改任务前先完整阅读本文，严格使用文中列出的字段名，避免反复 `automation_task_validate` 试错浪费 token。

1. 需要参考现有任务时，先调用 `automation_tasks_list` 查看 `taskCode/md5`，再按需调用 `automation_task_source` 查看已有任务包。
2. 按本文写 YAML 脚本。可先用 `automation_task_validate`（参数 `yaml` 只包含任务 YAML，不是整个任务包）校验单个脚本；一次校验通过后再保存。
3. 调用 `automation_task_save` 保存任务包（元数据 + `commands[].taskFile` + `commands[].yaml` + 可选 `params`）。返回 JSON 中包含 `packageDir` / `bundleDir`（自动化任务包在本机的工作目录绝对路径）。
4. 需要离线文件（安装包、压缩包、二进制等）时：先保存任务取得 `packageDir`，再用 `network_download_file` 把文件下载到 `packageDir` 内（`path` 使用返回的绝对路径，如 `<packageDir>/installer.msi`）。这些文件会自动保留在任务包目录中，重新保存或升级版本不会丢失，导出 zip 时会一并包含。
5. 保存成功后任务会出现在「任务自动化 → 任务库」列表，可运行、编辑或导出 zip。编辑已有本地任务时传入 `baseTaskCode` / `baseMd5`。
6. YAML 中引用任务包内的本地文件：`upload.src` / `template.src` 写 `${.bundle_dir}<文件名>`（如 `${.bundle_dir}installer.msi`）；`download.dst` 若要存入任务包目录也写 `${.bundle_dir}<文件名>`。**模板变量必须带前导点**（`${.bundle_dir}`、`${.app_root}`、`${.param_code}`），写成 `${bundle_dir}` 会报错。
7. 需要 root 权限的步骤在 YAML 中设置 `become: true`，引擎会自动用主机已保存的登录密码执行 sudo 提权，不要手写 `sudo` 前缀或索要密码。

<!-- section: package -->
## 二、任务包结构（automation_task_save 参数）

- `taskCode`（必填）：任务唯一标识，只能包含字母、数字、`.`、`_`、`-`，例如 `install-nginx`。
- `name`（必填）：任务显示名称。
- `version`（可选，默认 `v1.0`）：版本号；同一 `taskCode` 保存新版本会替换旧的 AI 创作版本。
- `description`、`author`（默认 `AI`）、`taskType`（默认 `custom`）、`infoText`（默认同 description）。
- `commands`（必填，至少一个）：每个命令包含：
  - `name`：运行对话框中的命令名称；
  - `taskFile`：包内 YAML 文件名，必须以 `.yaml` 或 `.yml` 结尾，如 `task.yaml`；
  - `description`（可选）；
  - `yaml`（必填）：该脚本的完整 YAML 文本；
  - `params`（可选）：命令参数数组，每项 `{ name, code, type, enumValues, default, required, description, min, max }`。`code` 必须是合法标识符（字母/下划线开头，仅字母、数字、下划线），在 YAML 模板中用 `${.code}` 引用（带前导点，如 `${.pkg}`）；`type` 可为 `string | number | boolean | enum | file`；`enum` 类型用 `enumValues` 提供逗号分隔选项。
- `files`（可选）：`{ "相对文件名": "文本内容" }`，用于附加额外的小型文本文件；不能与 `commands[].taskFile` 重名。二进制/大文件不要放进 `files`。
- 编辑已有本地任务：带 `baseTaskCode` 与 `baseMd5`，新版本号会保留旧包中额外附件（含已下载到 `packageDir` 的离线文件）并清理同任务旧 AI 版本。

### 任务包工作目录与离线文件（重要）

- `automation_task_save` 返回 `packageDir`（同义字段 `bundleDir`），即当前任务包在本机的实际目录；后续步骤直接用这个返回的绝对路径。
- 离线文件（安装包、压缩包、二进制等）：先保存任务拿到 `packageDir`，调用 `network_download_file(url, path)` 将文件下载到 `packageDir` 下（保持文件名）。`files` 只适合文本；直接写入 `packageDir` 的附加文件在同 `taskCode` 重新保存或版本升级时会被保留，并在导出 zip 时递归打包。
- YAML 引用包内文件：`upload.src` / `template.src` 使用 `${.bundle_dir}<文件名>`（别名 `${.app_root}<文件名>`，两者都指向任务包目录并以 `/` 结尾，如 `${.bundle_dir}installer.msi`）；相对路径 `./<文件名>` 也会按任务包目录解析，但推荐显式写 `${.bundle_dir}`。`download.dst` 若要保存到任务包目录可写 `${.bundle_dir}<文件名>`；否则相对路径默认写入运行备份目录。
- 注意：`run` 步骤在远端主机执行，本地任务包路径不会自动出现在远端；需要先把 `${.bundle_dir}<文件名>` 通过 `upload` 传到远端，再在 `run` 中操作远端路径。

示例参数（只展示结构，`yaml` 中不要写 `\n` 转义外的非法控制字符）：

```json
{
  "taskCode": "install-nginx",
  "name": "安装并启动 Nginx",
  "version": "v1.0",
  "description": "安装 nginx 并配置开机自启",
  "commands": [
    {
      "name": "安装并启动 Nginx",
      "taskFile": "task.yaml",
      "yaml": "tasks:\n  - name: install\n    steps:\n      - run: apt-get update\n        become: true\n",
      "params": [
        {
          "name": "软件包名",
          "code": "pkg",
          "type": "string",
          "default": "nginx",
          "required": true,
          "description": "apt 包名"
        }
      ]
    }
  ]
}
```

<!-- section: schema -->
## 三、任务 YAML 顶层与任务字段

YAML 顶层只允许以下字段（其他字段校验直接报错）：
- `vars`：键值映射，变量默认值；值不能为空（不要写 `key:`）。
- `delims`：模板分隔符，`""`/`dollar` 为 `${...}`（默认），`go` 为 `{{...}}`。
- `handlers`：处理器数组，每项只允许 `name`（必填且唯一）、`run` 或 `steps`（二选一，不能同时写）、`raw`（仅搭配 run）。handler 内步骤不能再 `notify`、`flush_handlers`、`async`、`join`。
- `tasks`：任务数组，至少一项。

任务（`tasks[]`）字段：`name`、`tags`、`condition`、`then`、`else`、`run`、`steps`、`become`、`raw`、`on_failure`、`serial`、`notify`。
规则：
- 三种任务形式互斥，任选其一：
  1. `run: "命令"`（单命令任务；可搭配任务级 `become: true`、`raw: true`）；
  2. `steps: [步骤...]`；
  3. `condition: "表达式"` + `then: [步骤...]` / `else: [步骤...]`（`condition` 至少要有 `then` 或 `else` 之一；不能同时再写 `run`/`steps`）。
- `tags`、`notify` 是列表；`notify` 引用的名字必须在 `handlers` 中声明。
- `on_failure` 是失败时执行的步骤列表（其中禁止 `async`）。
- `raw: true` 只对任务级 `run` 有效，关闭该字符串的模板渲染。
- `serial` 为非负整数。

任务 YAML 示例：

```yaml
vars:
  env: dev

handlers:
  - name: restart-nginx
    steps:
      - run: "systemctl restart nginx"
        become: true

tasks:
  - name: 安装并启动 Nginx
    steps:
      - run: "apt-get update"
        become: true
        timeout: 300
      - run: "DEBIAN_FRONTEND=noninteractive apt-get install -y ${.pkg}"
        become: true
        timeout: 600
        retries: 2
        retry_delay: 5
      - run: "systemctl enable --now nginx"
        become: true
      - lineinfile:
          path: /etc/nginx/nginx.conf
          regexp: '^worker_processes'
          line: 'worker_processes auto;'
          backup: true
        become: true
        notify: [restart-nginx]
      - template:
          content: |
            server {
              listen 80;
              server_name ${.server_name};
            }
          dst: /etc/nginx/conf.d/app.conf
          mode: "0644"
        become: true
        notify: [restart-nginx]
      - flush_handlers: true
      - wait_for:
          command: "systemctl is-active nginx"
          expect_rc: 0
          timeout: 30
          interval: 2
        changed_when: "false"
      - set_fact:
          app_dir: /opt/app
      - assert:
          that: 'app_dir == "/opt/app"'
          fail_msg: "变量设置不正确"

  - name: 检查内存并按需清理缓存
    condition: "mem_percent > 80"
    then:
      - run: "sync && echo 3 > /proc/sys/vm/drop_caches"
        become: true
    else:
      - run: "echo '内存充足，无需清理'"
```

<!-- section: actions -->
## 四、步骤字段与动作

每个步骤必须有且只有一个“动作”字段（下面 12 种之一），同时可搭配通用修饰符。一个步骤不能同时写两个动作（例如不能既 `run` 又 `assert`）。

通用修饰符（`if` 步骤除外，`if` 不支持任何修饰符）：
- `name`：步骤说明；`become: true`：sudo 提权（任务级 `become` 也可）；`cwd`：执行命令目录；
- `register`：保存命令输出，模板中用 `.变量名` 访问；
- `creates` / `removes`：守卫路径（已存在/已删除时跳过，实现幂等）；
- `ignore_errors: true`、`retries`（整数）、`retry_delay`（秒）、`timeout`（秒）、`until`（表达式）、`changed_when` / `failed_when`（表达式）、`loop` / `loop_var`、`notify`（handler 名列表）、`flush_handlers: true`、`raw: true`（仅 `run`，且不能与 `loop` 同用）。
- 后台/异步：`background: true` + `run` 可配 `job: 标识符`（配合 `wait_for: { job: 标识符 }`）；`async: true` + `run` 后用独立步骤 `join: true` 等待。`async` 与 `background` 互斥；`async` 不能写 `register/notify/loop/retries/until/changed_when/failed_when/ignore_errors/creates/removes/job`；`background` 不能写 `retries/until/loop`。

12 种动作及其字段（严格按此字段名）：
1. `run: "命令字符串"`：远端 shell 命令（默认经模板渲染）。
2. `if: "表达式"` + `then: [步骤...]` / `else: [步骤...]`：步骤级条件分支，可嵌套；不支持修饰符；必须至少有一个分支。
3. `upload: { src: "本地路径或相对包路径", dst: "远端路径" }`：两项必填。
4. `download: { src: "远端路径", dst: "本地路径" }`：两项必填。
5. `template: { src?, content?, dst, owner?, group?, mode?, backup?, validate? }`：`src` 与 `content` 二选一，`dst` 必填；`mode` 为 3~4 位八进制字符串如 `"0644"`；`validate` 若填写必须含 `%s` 占位符。
6. `lineinfile: { path, line?, regexp?, state?, insertafter?, create?, backup?, owner?, group?, mode? }`：`path` 必填；`state` 为 `present`（默认，必须写 `line`）或 `absent`（需 `line` 或 `regexp`）；`insertafter` 只能是 `BOF`、`EOF` 或合法正则；`absent` 不能用 `insertafter/create`。
7. `wait_for: { file?/process?/command?/job?, expect_rc?, state?, contains?, contains_any?, regex?, timeout?, interval? }`：四种模式只能四选一：
   - `file`：需 `contains` / `contains_any` / `regex` 三选一（`contains_any` 为列表）；不能写 `state/expect_rc`。
   - `process: 进程名`：`state` 为 `present`（默认）或 `absent`；不能写 `contains*/regex/expect_rc`。
   - `command: "命令"`：用 `expect_rc`（0~255，默认 0）；不能写 `state/contains*/regex`。
   - `job: 作业标识符`：必须与某步骤的 `job` 名一致；`state` 为 `present`（等开始，默认 `absent` 等结束）；结束后可用 `expect_rc`；不能写 `contains*/regex`。
8. `kill_process: { pattern, signal? }`：`pattern` 必填（字面量匹配）；`signal` 可写信号名（TERM/KILL/HUP 等，可带 SIG 前缀）或 1~64 数字。
9. `set_fact: { 键: 值, ... }`：必须是映射且非空；键须为合法标识符且不能与内置变量重名；值支持模板渲染并引用同块变量。
10. `assert: { that: "必须为真的表达式", fail_msg? }`：`that` 必填；失败提示用 `fail_msg`（不是 `msg`）。
11. `flush_handlers: true`：立即执行已通知的 handlers。
12. `join: true`：等待全部 `async` 作业；可带 `register`、`changed_when`、`failed_when`、`ignore_errors`；不能与 `background/async/job/loop/notify/creates/removes/retries/until` 同用。

<!-- section: expressions -->
## 五、模板与表达式

### 模板渲染（`run`、`template`、`set_fact` 值、路径/命令参数等）
- 默认分隔符 `${...}`；顶层 `delims: go` 时用 `{{...}}`；`$${` 转义为字面 `${`。`raw: true` 关闭 `run` 的渲染。
- **模板变量必须带前导点**：任务变量/命令参数/`vars`/`set_fact`/`register`/SSH 内置变量都写成 `${.名字}`，例如 `${.pkg}`、`${.env}`、`${.out}`、`${.ssh_ip}`。省略点写成 `${pkg}` 会被解析为未定义函数并报错。
- 内置主机变量（模板中必须带点）：`.ssh_ip`、`.ssh_port`、`.ssh_user`、`.host_code`、`.hostname`、`.os_family`、`.os_version`、`.arch`、`.kernel`、`.uptime`、`.timezone`、`.cpu_usage`、`.disk_total_gb`、`.disk_used_gb`、`.disk_percent`、`.disk_total`、`.disk_used`、`.mem_total_gb`、`.mem_used_gb`、`.mem_percent`、`.mem_total`、`.mem_used`、`.dry_run`、`.verbose`、`.script`。
- 任务包与运行内置变量（模板中必须带点）：`.bundle_dir` / `.app_root`（当前任务包工作目录，末尾带 `/`，如 `${.bundle_dir}installer.msi`）、`.backup_root`（运行备份目录，末尾带 `/`）、`.task_code`、`.task_md5`、`.command`、`.run_id`、`.project_id`、`.project_name`、`.project_soft`、`.project_os`、`.project_arch`。
- 时间/唯一值：`.year`、`.month`、`.day`、`.hour`、`.minute`、`.second`、`.weekday`、`.UUID`。
- 循环项：默认 `${.item}`（或 `.loop_var` 指定的名字）。
- 常用模板函数：`printf`、`print`、`println`、`len`、`index`、`eq/ne/lt/le/gt/ge`、`and/or/not`、`upper/lower/title/trim`、`contains`、`split`、`join`、`shellquote`、`first/last/lines`、`basename/dirname`、`int/float/string/bool`、`add/sub/mul/div`、`default`、`empty`、`now`、`repeat`、`timestamp`、`timestamp_add`、`datetime`、`uuid`。
- 示例：`${upper .user}`、`${len (lines .checks)}`、`app-${.year}${.month}${.day}.log`、`${join "," (split .tags ",")}`。

### 表达式（`condition`、`if`、`assert.that`、`until`、`changed_when`、`failed_when`、`loop`）
- 表达式变量不加点：`env == 'dev2'`、`disk_percent > 90`、`port == 8080 && dir == "/opt/app"`。
- 运算符：`== != < <= > >= && || ! in`、算术 `+ - * /`；支持字符串/数字/布尔字面量、括号。
- 内置函数：`contains`、`split`、`len`、`lines`、`in`、`upper`、`lower`、`trim`、`int`、`float`、`string`、`max`、`min`、`first`、`last`、`hasPrefix`、`hasSuffix`、`remoteFileExists(path)`、`runRemote('command')`。
- 示例：`runRemote('systemctl is-active nginx') == 'active'`、`result contains "updated"`、`changed_when: "false"`。
- `loop` 有两种写法：YAML 列表 `loop: [a, b]`，或表达式字符串（直接写变量名，不要包 `${}`），如 `loop: items` / `loop_var: entry`（循环项用 `.entry`）。
- 注意：`assert`、`if`、`condition`、`changed_when` 等使用表达式语法，不是模板；不要在表达式里写 `${...}`。

<!-- section: examples -->
## 六、更多 YAML 示例

条件判断 + 循环 + 注册结果：

```yaml
vars:
  services: [nginx, ssh, cron]

tasks:
  - name: 批量检查服务状态
    steps:
      - run: "systemctl is-active ${.item} || true"
        loop: [nginx, ssh, cron]
        register: checks
      - run: "echo '服务状态行数: ${len (lines .checks)}'"
      - if: "remoteFileExists('/etc/nginx/nginx.conf')"
        then:
          - run: "echo 'nginx 已安装'"
        else:
          - assert:
              that: "false"
              fail_msg: "nginx 未安装"

  - name: 复制脚本并授权
    steps:
      - upload:
          src: "./backup.sh"
          dst: "/tmp/backup.sh"
      - run: "chmod +x /tmp/backup.sh && /tmp/backup.sh"
```

<!-- section: pitfalls -->
## 七、常见错误（务必避免）

- 不存在 `delay` 字段：等待用 `wait_for` 的 `timeout`/`interval` 或步骤 `timeout`/`retry_delay`。
- 不存在 `when` 字段：任务级条件用 `condition`，步骤级条件用 `if` + `then`/`else`。
- `assert` 的提示字段是 `fail_msg`，不是 `msg`。
- 步骤只能有一个动作；`if` 步骤不能加 `register/become/timeout/retries/notify` 等修饰符，修饰符写在分支内的步骤上。
- 任务级 `condition` 不能和 `run`/`steps` 同时出现；`then`/`else` 不能脱离 `condition`。
- `notify` 引用的 handler 必须存在；handler 只能有 `name` 和 `run`/`steps` 二选一（handler 不能用 `become` 字段，需要提权就写 `steps` 里的步骤）。
- `wait_for` 四选一且不能混用不支持的字段；`file` 模式必须给 `contains`/`contains_any`/`regex` 之一；`command` 模式使用 `expect_rc` 而不是 `state`。
- `template` 的 `src`/`content` 二选一且必须有 `dst`；`validate` 必须含 `%s`。
- `set_fact` 必须是键值映射，键不能与内置变量重名；`vars` 中的键不能写空值。
- YAML 中表达式含特殊字符时用引号包裹（如 `condition: "mem_percent > 80"`、`changed_when: 'result contains "ok"'`）。
- `become: true` 已自动 sudo 提权，不要再写 `sudo` 开头，也不要在命令里索要密码。
- **模板变量必须带前导点**：`${.bundle_dir}`、`${.app_root}`、`${.pkg}`、`${.env}`、`${.out}` 均不能省略点；写成 `${bundle_dir}` / `${pkg}` 会报 `function "..." not defined`。表达式（`condition`、`if`、`assert`、`until`、`changed_when`、`failed_when`、`loop`）既不加 `${}` 也不加点，如 `env == 'dev'`、`disk_percent > 90`，不要把两种语法混用。
- 离线文件：先 `automation_task_save` 取得 `packageDir`，再用 `network_download_file` 下载到该目录，导出 zip 会包含；不要在 `files` 中塞二进制/超大文件。`upload.src`/`template.src` 引用包内文件写 `${.bundle_dir}<文件名>`，不要把 `${.bundle_dir}` 写进远端 `run` 命令直接访问本地路径。
- 命令参数在模板中写 `${.param_code}`，不要写 `${param_code}`；内置任务包路径写 `${.bundle_dir}`，不要写 `${bundle_dir}`。
- 校验失败时根据错误提示只修改对应字段，不要盲目重写整份任务或重复多次无效校验。
