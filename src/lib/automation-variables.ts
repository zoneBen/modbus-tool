export type VariableMode = "template" | "expr";

export type VariableGroup = "host" | "runtime" | "time" | "facts" | "step";

export interface BuiltinVariable {
  key: string;
  group: VariableGroup;
  descKey: string;
}

export const VARIABLE_GROUP_ORDER: VariableGroup[] = ["host", "runtime", "time", "facts", "step"];

const VAR = (key: string, group: VariableGroup): BuiltinVariable => ({
  key,
  group,
  descKey: `automation.builder.variables.items.${key}`,
});

export const BUILTIN_VARIABLES: BuiltinVariable[] = [
  VAR("ssh_ip", "host"),
  VAR("ssh_port", "host"),
  VAR("ssh_user", "host"),
  VAR("ssh_password", "host"),
  VAR("host_code", "host"),
  VAR("script", "host"),
  VAR("app_root", "host"),
  VAR("backup_root", "host"),

  VAR("env", "runtime"),
  VAR("dry_run", "runtime"),
  VAR("verbose", "runtime"),
  VAR("UUID", "runtime"),
  VAR("run_id", "runtime"),
  VAR("task_code", "runtime"),
  VAR("task_md5", "runtime"),
  VAR("command", "runtime"),
  VAR("project_id", "runtime"),
  VAR("project_name", "runtime"),
  VAR("project_soft", "runtime"),
  VAR("project_os", "runtime"),
  VAR("project_arch", "runtime"),

  VAR("year", "time"),
  VAR("month", "time"),
  VAR("day", "time"),
  VAR("hour", "time"),
  VAR("minute", "time"),
  VAR("second", "time"),
  VAR("weekday", "time"),

  VAR("hostname", "facts"),
  VAR("os", "facts"),
  VAR("os_family", "facts"),
  VAR("os_version", "facts"),
  VAR("arch", "facts"),
  VAR("kernel", "facts"),
  VAR("uptime", "facts"),
  VAR("timezone", "facts"),
  VAR("boot_time", "facts"),
  VAR("cpu_usage", "facts"),
  VAR("disk_total", "facts"),
  VAR("disk_used", "facts"),
  VAR("disk_total_gb", "facts"),
  VAR("disk_used_gb", "facts"),
  VAR("disk_percent", "facts"),
  VAR("mem_total", "facts"),
  VAR("mem_used", "facts"),
  VAR("mem_total_gb", "facts"),
  VAR("mem_used_gb", "facts"),
  VAR("mem_percent", "facts"),

  VAR("result", "step"),
  VAR("exit_code", "step"),
  VAR("item", "step"),
  VAR("item_index", "step"),
  VAR("item_count", "step"),
];

export function variableToken(
  key: string,
  mode: VariableMode = "template",
  delims = "dollar",
): string {
  if (mode === "expr") return key;
  return delims === "go" ? `{{.${key}}}` : `\${.${key}}`;
}
