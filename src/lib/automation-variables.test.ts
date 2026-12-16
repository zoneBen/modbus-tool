import { describe, expect, it } from "vitest";
import { BUILTIN_VARIABLES, VARIABLE_GROUP_ORDER, variableToken } from "./automation-variables";

describe("automation built-in variables", () => {
  it("lists unique variables in every declared group", () => {
    const keys = BUILTIN_VARIABLES.map((item) => item.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const group of VARIABLE_GROUP_ORDER) {
      expect(BUILTIN_VARIABLES.some((item) => item.group === group)).toBe(true);
    }
  });

  it("formats template and expression tokens", () => {
    expect(variableToken("ssh_ip")).toBe("${.ssh_ip}");
    expect(variableToken("ssh_ip", "template", "dollar")).toBe("${.ssh_ip}");
    expect(variableToken("ssh_ip", "template", "go")).toBe("{{.ssh_ip}}");
    expect(variableToken("ssh_ip", "expr")).toBe("ssh_ip");
  });
});
