import { describe, expect, it } from "vitest";
import {
  beautifyText,
  canBeautify,
  detectLanguage,
  escapeHtml,
  findMatches,
  highlightCode,
  replaceAllMatches,
  replaceMatchAt,
} from "./text-editor";
import { base64ToBytes, bytesToBase64 } from "./file-bytes";

describe("text editor language detection", () => {
  it("maps common extensions", () => {
    expect(detectLanguage("/etc/app/config.json", "{}")).toBe("json");
    expect(detectLanguage("deploy.yaml", "")).toBe("yaml");
    expect(detectLanguage("compose.yml", "")).toBe("yaml");
    expect(detectLanguage("nginx.conf", "server { listen 80; }")).toBe("nginx");
    expect(detectLanguage("Dockerfile", "")).toBe("dockerfile");
    expect(detectLanguage("script.sh", "")).toBe("shell");
    expect(detectLanguage(".env", "")).toBe("properties");
    expect(detectLanguage("main.ts", "")).toBe("typescript");
    expect(detectLanguage("schema.sql", "")).toBe("sql");
  });

  it("sniffs files without an extension", () => {
    expect(detectLanguage("/etc/ssh/sshd_config", "Port 22\nPermitRootLogin no")).toBe(
      "properties",
    );
    expect(detectLanguage("dynamic-security.json", '{"a":1}')).toBe("json");
    expect(detectLanguage("conf", "server { listen 80; }")).toBe("nginx");
    expect(detectLanguage("settings", '{\n  "enabled": true\n}')).toBe("json");
    expect(detectLanguage("app.conf", "name = bridge\nretry = 3")).toBe("ini");
    expect(detectLanguage("dockerfile-prod", "FROM ubuntu:22.04\nRUN apt-get update")).toBe(
      "dockerfile",
    );
    expect(detectLanguage("notes", "hello world")).toBe("plaintext");
  });
});

describe("text editor highlighting", () => {
  it("escapes html for plain text and unknown content", () => {
    expect(escapeHtml(`<a href="x">&</a>`)).toBe("&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;");
    expect(highlightCode("<script>", "plaintext")).toBe("&lt;script&gt;");
  });

  it("highlights JSON tokens", () => {
    const html = highlightCode('{"name": "demo", "count": 2}', "json");
    expect(html).toContain("hljs-");
    expect(html).toContain("demo");
  });
});

describe("text editor beautify", () => {
  it("formats JSON and SQL", async () => {
    expect(await beautifyText('{"a":1,"b":[1,2]}', "json")).toBe(
      '{\n  "a": 1,\n  "b": [\n    1,\n    2\n  ]\n}\n',
    );
    const sql = await beautifyText("select a,b from t where a=1", "sql");
    expect(sql).toContain("SELECT");
    expect(sql).toContain("\n");
  });

  it("formats YAML and rejects invalid YAML", async () => {
    const formatted = await beautifyText("a: 1\nb:\n  - x\n  - y\n", "yaml");
    expect(formatted).toContain("a: 1");
    expect(formatted).toContain("- x");
    await expect(beautifyText("a: [1, 2", "yaml")).rejects.toThrow();
  });

  it("reports which languages support beautify", () => {
    expect(canBeautify("json")).toBe(true);
    expect(canBeautify("xml")).toBe(true);
    expect(canBeautify("properties")).toBe(false);
    expect(canBeautify("plaintext")).toBe(false);
  });
});

describe("text editor find and replace", () => {
  it("finds literal matches case-insensitively and supports case sensitivity", () => {
    const result = findMatches("Foo foo FOO", "foo", { regex: false, caseSensitive: false });
    expect(result.matches.map((match) => match.start)).toEqual([0, 4, 8]);
    const exact = findMatches("Foo foo FOO", "foo", { regex: false, caseSensitive: true });
    expect(exact.matches).toHaveLength(1);
  });

  it("supports regular expressions, groups and errors", () => {
    const result = findMatches("a1 b22 c333", "([a-z])(\\d+)", {
      regex: true,
      caseSensitive: true,
    });
    expect(result.matches).toHaveLength(3);
    expect(result.matches[1].captures).toEqual(["b", "22"]);
    const replaced = replaceAllMatches(
      "a1 b22",
      "(?<letter>[a-z])(\\d+)",
      {
        regex: true,
        caseSensitive: true,
      },
      "$<letter>=$2",
    );
    expect(replaced).toBe("a=1 b=22");
    const invalid = findMatches("abc", "(", { regex: true, caseSensitive: false });
    expect(invalid.error).toBeTruthy();
    expect(invalid.matches).toEqual([]);
  });

  it("replaces a single occurrence or all occurrences", () => {
    const options = { regex: false, caseSensitive: true };
    expect(replaceMatchAt("one two one", "one", options, 1, "1")).toBe("one two 1");
    expect(replaceMatchAt("one two one", "one", options, 5, "1")).toBeNull();
    expect(replaceAllMatches("one two one", "one", options, "1")).toBe("1 two 1");
    expect(replaceAllMatches("a.b a.b", ".", { regex: false, caseSensitive: true }, "x")).toBe(
      "axb axb",
    );
  });
});

describe("base64 file helpers", () => {
  it("round-trips bytes through base64", () => {
    const bytes = new Uint8Array([0xd6, 0xd0, 0xce, 0xc4, 0x00, 0xff]);
    expect(Array.from(base64ToBytes(bytesToBase64(bytes)))).toEqual(Array.from(bytes));
  });
});
