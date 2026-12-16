import { parse as parseYaml } from "yaml";
import { describe, expect, it } from "vitest";
import { buildPackageSource, serializeTaskDocument, sourceToDraft } from "./automation-yaml";
import {
  defaultDocument,
  defaultPackageDraft,
  defaultStep,
  defaultTask,
} from "./automation-templates";

describe("automation visual builder YAML", () => {
  it("builds a package source from the default draft", () => {
    const source = buildPackageSource(defaultPackageDraft());
    expect(source.commands).toHaveLength(1);
    expect(source.commands[0].taskFile).toBe("task.yaml");
    expect(source.files["task.yaml"]).toContain("tasks:");
    const parsed = parseYaml(source.files["task.yaml"]) as {
      tasks: Array<{ name: string; steps: Array<{ run: string }> }>;
    };
    expect(parsed.tasks[0].name).toBe("新任务");
    expect(parsed.tasks[0].steps[0].run).toBe("echo hello");
  });

  it("serializes steps and modifiers to sshtool-compatible YAML keys", () => {
    const doc = defaultDocument();
    const task = defaultTask("steps");
    task.name = "deploy";
    task.become = true;
    task.tags = "prepare, deploy";
    task.onFailure = [defaultStep("run")];
    task.onFailure[0].run = "echo failed";
    const loop = defaultStep("run");
    loop.name = "loop step";
    loop.run = "echo ${.item}";
    loop.loopMode = "list";
    loop.loopList = "a\nb";
    loop.register = "out";
    loop.changedWhen = 'result contains "a"';
    loop.notify = "restart";
    const condition = defaultStep("wait_for");
    condition.waitMode = "file";
    condition.waitFile = "/tmp/ready";
    condition.waitContainsAny = "ok\ndone";
    condition.waitTimeout = "30";
    const line = defaultStep("lineinfile");
    line.linePath = "/etc/app.conf";
    line.lineLine = "Port 22";
    line.lineRegexp = "^Port ";
    line.lineState = "present";
    const template = defaultStep("template");
    template.templateContent = "hello ${.ssh_user}\n";
    template.templateDst = "/etc/hello.txt";
    template.templateMode = "0644";
    const facts = defaultStep("set_fact");
    facts.factRows = [
      { key: "port", type: "number", value: "8080" },
      { key: "enabled", type: "boolean", value: "true" },
    ];
    const assertion = defaultStep("assert");
    assertion.assertThat = "port == 8080";
    task.steps = [loop, condition, line, template, facts, assertion];
    doc.tasks = [task];
    doc.delims = "go";
    doc.vars = [{ key: "env", type: "string", value: "dev2" }];
    doc.handlers = [
      {
        uid: "h1",
        name: "restart",
        run: "systemctl restart app",
        raw: false,
        steps: [],
      },
    ];
    const yaml = serializeTaskDocument(doc);
    const parsed = parseYaml(yaml) as {
      vars: Record<string, unknown>;
      delims: string;
      handlers: Array<{ name: string; run: string }>;
      tasks: Array<Record<string, unknown>>;
    };
    expect(parsed.vars).toEqual({ env: "dev2" });
    expect(parsed.delims).toBe("go");
    expect(parsed.handlers[0]).toEqual({ name: "restart", run: "systemctl restart app" });
    const rawTask = parsed.tasks[0] as {
      tags: string[];
      become: boolean;
      on_failure: Array<{ run: string }>;
      steps: Array<Record<string, unknown>>;
    };
    expect(rawTask.tags).toEqual(["prepare", "deploy"]);
    expect(rawTask.become).toBe(true);
    expect(rawTask.on_failure[0].run).toBe("echo failed");
    expect(rawTask.steps[0].loop).toEqual(["a", "b"]);
    expect(rawTask.steps[0].changed_when).toBe('result contains "a"');
    expect(rawTask.steps[0].notify).toEqual(["restart"]);
    expect(rawTask.steps[1].wait_for).toEqual({
      file: "/tmp/ready",
      contains_any: ["ok", "done"],
      timeout: 30,
      interval: 2,
    });
    expect(rawTask.steps[2].lineinfile).toEqual({
      path: "/etc/app.conf",
      line: "Port 22",
      regexp: "^Port ",
    });
    expect(rawTask.steps[3].template).toEqual({
      content: "hello ${.ssh_user}\n",
      dst: "/etc/hello.txt",
      mode: "0644",
    });
    expect(rawTask.steps[4].set_fact).toEqual({ port: 8080, enabled: true });
    expect(rawTask.steps[5].assert).toEqual({ that: "port == 8080" });
  });

  it("parses existing task scripts and round-trips them", () => {
    const source = {
      info: {
        id: "legacy",
        taskCode: "legacy",
        name: "Legacy task",
        author: "tester",
        downloadUrl: "",
        taskType: "config",
        version: "v2.0",
        description: "legacy",
      },
      commands: [
        {
          name: "Run",
          taskFile: "deploy.yaml",
          description: "",
          params: [
            {
              name: "Env",
              code: "env",
              type: "enum" as const,
              enumValues: "dev:开发,prod:生产",
              default: "dev",
              required: true,
              description: "",
            },
          ],
        },
      ],
      files: {
        "deploy.yaml": `tasks:
  - name: "条件判断"
    condition: "env == 'dev'"
    then:
      - upload:
          src: "./backup.sh"
          dst: "/tmp/backup.sh"
      - run: "chmod +x /tmp/backup.sh && /tmp/backup.sh"
    else:
      - run: "echo skip"
  - name: "清理"
    run: "rm -f /tmp/tmp_*"
    raw: true
`,
        "backup.sh": "#!/bin/sh\necho ok\n",
      },
      infoText: "说明",
      version: "v2.0",
    };
    const draft = sourceToDraft(source);
    expect(draft.commands[0].params[0].enumValues).toBe("dev:开发,prod:生产");
    expect(draft.extraFiles["backup.sh"]).toContain("echo ok");
    expect(draft.documents["deploy.yaml"].tasks[0].mode).toBe("condition");
    expect(draft.documents["deploy.yaml"].tasks[0].thenSteps).toHaveLength(2);
    expect(draft.documents["deploy.yaml"].tasks[0].thenSteps[0].action).toBe("upload");
    expect(draft.documents["deploy.yaml"].tasks[1].raw).toBe(true);

    const rebuilt = buildPackageSource(draft);
    const parsed = parseYaml(rebuilt.files["deploy.yaml"]) as {
      tasks: Array<Record<string, unknown>>;
    };
    expect(parsed.tasks).toHaveLength(2);
    expect((parsed.tasks[0] as { condition: string }).condition).toBe("env == 'dev'");
    expect((parsed.tasks[1] as { raw: boolean }).raw).toBe(true);
    expect(rebuilt.files["backup.sh"]).toContain("echo ok");
  });

  it("round-trips a condition task with otherwise-empty else and handler steps", () => {
    const doc = defaultDocument();
    const task = defaultTask("condition");
    task.name = "branch";
    task.elseSteps = [];
    doc.tasks = [task];
    doc.handlers = [
      {
        uid: "h",
        name: "restart",
        run: "",
        raw: false,
        steps: [defaultStep("run")],
      },
    ];
    const yaml = serializeTaskDocument(doc);
    const parsed = parseYaml(yaml) as {
      tasks: Array<{ condition: string; then: unknown[]; else?: unknown[] }>;
      handlers: Array<{ steps: Array<{ run: string }> }>;
    };
    expect(parsed.tasks[0].then).toHaveLength(1);
    expect(parsed.tasks[0].else).toBeUndefined();
    expect(parsed.handlers[0].steps).toHaveLength(1);

    const draft = sourceToDraft({
      info: {
        id: "branch",
        taskCode: "branch",
        name: "branch",
        author: "",
        downloadUrl: "",
        taskType: "",
        version: "v1.0",
        description: "",
      },
      commands: [{ name: "Run", taskFile: "task.yaml", description: "", params: [] }],
      files: { "task.yaml": yaml },
      infoText: "",
      version: "v1.0",
    });
    expect(draft.documents["task.yaml"].tasks[0].thenSteps).toHaveLength(1);
    expect(draft.documents["task.yaml"].handlers[0].steps).toHaveLength(1);
  });

  it("round-trips nested step-level if/else branches", () => {
    const doc = defaultDocument();
    const task = defaultTask("steps");
    const outer = defaultStep("if");
    outer.ifExpr = "env == 'prod'";
    const inner = defaultStep("if");
    inner.ifExpr = "dry_run == false";
    inner.thenSteps = [defaultStep("run")];
    inner.thenSteps[0].run = "echo inner-then";
    inner.elseSteps = [defaultStep("run")];
    inner.elseSteps[0].run = "echo inner-else";
    outer.thenSteps = [inner];
    outer.elseSteps = [defaultStep("run")];
    outer.elseSteps[0].run = "echo outer-else";
    task.steps = [outer];
    doc.tasks = [task];

    const yaml = serializeTaskDocument(doc);
    const parsed = parseYaml(yaml) as {
      tasks: Array<{
        steps: Array<{
          if: string;
          then: Array<{ if: string; then: Array<{ run: string }>; else: Array<{ run: string }> }>;
          else: Array<{ run: string }>;
        }>;
      }>;
    };
    const step = parsed.tasks[0].steps[0];
    expect(step.if).toBe("env == 'prod'");
    expect(step.then[0].if).toBe("dry_run == false");
    expect(step.then[0].then[0].run).toBe("echo inner-then");
    expect(step.then[0].else[0].run).toBe("echo inner-else");
    expect(step.else[0].run).toBe("echo outer-else");

    const draft = sourceToDraft({
      info: {
        id: "nested",
        taskCode: "nested",
        name: "nested",
        author: "",
        downloadUrl: "",
        taskType: "",
        version: "v1.0",
        description: "",
      },
      commands: [{ name: "Run", taskFile: "task.yaml", description: "", params: [] }],
      files: { "task.yaml": yaml },
      infoText: "",
      version: "v1.0",
    });
    const roundStep = draft.documents["task.yaml"].tasks[0].steps[0];
    expect(roundStep.action).toBe("if");
    expect(roundStep.ifExpr).toBe("env == 'prod'");
    expect(roundStep.thenSteps[0].action).toBe("if");
    expect(roundStep.thenSteps[0].thenSteps[0].run).toBe("echo inner-then");
    expect(roundStep.thenSteps[0].elseSteps[0].run).toBe("echo inner-else");
    expect(roundStep.elseSteps[0].run).toBe("echo outer-else");
  });

  it("preserves file-type command parameters in package source", () => {
    const draft = defaultPackageDraft();
    const command = draft.commands[0];
    command.params = [
      {
        name: "安装包",
        code: "installer",
        type: "file",
        enumValues: "",
        default: "",
        required: true,
        description: "选择要安装的本地安装包",
      },
    ];
    const source = buildPackageSource(draft);
    expect(source.commands[0].params[0]).toMatchObject({
      code: "installer",
      type: "file",
      required: true,
    });
  });
});
