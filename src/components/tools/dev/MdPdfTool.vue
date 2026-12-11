<script setup lang="ts">
import { FileDown, FileText, FolderOpen, RotateCcw, Sparkles } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import FormSelect from "@/components/common/FormSelect.vue";
import ToolPanelFrame from "@/components/tools/ToolPanelFrame.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { ipc } from "@/lib/ipc";
import { useToolboxStore } from "@/stores/toolbox";
import type { MdPdfInput, MdPdfPaper, MdPdfStyle } from "@/types/tools";
import { toToolError } from "@/types/tools";

const SAMPLE = `# 设备接入说明

本文档演示 Markdown 转 PDF 的内置排版能力，导出过程完全在应用内完成。

## 1. 概述

- 支持标题、列表、表格、代码块与引用
- 内置四套打印样式，可切换纸张与横向排版
- 使用系统 WebView2 打印，无需安装 Chrome、Word 或 Pandoc

> 提示：在标题后加 {.sec}（例如 ## 接口 {.sec}）可让该章节从新页开始。

## 2. 接口示例

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| deviceId | string | 设备唯一标识 |
| temperature | number | 温度，单位 ℃ |
| online | boolean | 在线状态 |

### 2.1 请求示例

\`\`\`json
{
  "deviceId": "sensor-01",
  "temperature": 26.5,
  "online": true
}
\`\`\`

### 2.2 响应示例

\`\`\`json
{
  "code": 0,
  "message": "ok"
}
\`\`\`

## 3. 注意事项

1. 表格会在跨页时重复表头。
2. 代码块与引用块尽量避免跨页拆分。
3. 导出前可在右侧实时预览最终效果。
`;

const { t, locale } = useI18n();
const toolbox = useToolboxStore();

const markdown = toolbox.toolPref<string>("dev.mdpdf.markdown", SAMPLE);
const title = toolbox.toolPref<string>("dev.mdpdf.title", "设备接入说明");
const subtitle = toolbox.toolPref<string>("dev.mdpdf.subtitle", "Markdown 转 PDF 示例文档");
const author = toolbox.toolPref<string>("dev.mdpdf.author", "");
const date = toolbox.toolPref<string>("dev.mdpdf.date", new Date().toISOString().slice(0, 10));
const kicker = toolbox.toolPref<string>("dev.mdpdf.kicker", "技术文档");
const footer = toolbox.toolPref<string>("dev.mdpdf.footer", "");
const style = toolbox.toolPref<MdPdfStyle>("dev.mdpdf.style", "technical");
const paper = toolbox.toolPref<MdPdfPaper>("dev.mdpdf.paper", "a4");
const landscape = toolbox.toolPref<boolean>("dev.mdpdf.landscape", false);
const cover = toolbox.toolPref<boolean>("dev.mdpdf.cover", true);
const toc = toolbox.toolPref<boolean>("dev.mdpdf.toc", true);
const headerFooter = toolbox.toolPref<boolean>("dev.mdpdf.headerFooter", false);

const previewHtml = ref("");
const previewError = ref<string | null>(null);
const error = ref<string | null>(null);
const status = ref<string | null>(null);
const busy = ref(false);
let previewTimer: number | undefined;
let previewToken = 0;

const styleOptions = computed(() => [
  { value: "technical" as const, label: t("devTools.mdpdf.styles.technical") },
  { value: "compact" as const, label: t("devTools.mdpdf.styles.compact") },
  { value: "editorial" as const, label: t("devTools.mdpdf.styles.editorial") },
  { value: "minimal" as const, label: t("devTools.mdpdf.styles.minimal") },
]);

const paperOptions = computed(() => [
  { value: "a4" as const, label: t("devTools.mdpdf.papers.a4") },
  { value: "letter" as const, label: t("devTools.mdpdf.papers.letter") },
]);

const options = computed<MdPdfInput>(() => ({
  markdown: markdown.value,
  title: title.value,
  subtitle: subtitle.value,
  author: author.value,
  date: date.value,
  kicker: kicker.value,
  footer: footer.value,
  style: style.value,
  paper: paper.value,
  locale: locale.value,
  landscape: landscape.value,
  cover: cover.value,
  toc: toc.value,
  headerFooter: headerFooter.value,
}));

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`;
}

function basename(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function safeName(value: string): string {
  return value.replace(/[\\/:*?"<>|]+/g, "-").trim() || "document";
}

async function refreshPreview(): Promise<void> {
  const token = ++previewToken;
  try {
    const html = await ipc.toolMdPdfPreview(options.value);
    if (token !== previewToken) return;
    previewHtml.value = html;
    previewError.value = null;
  } catch (cause: unknown) {
    if (token !== previewToken) return;
    previewError.value = toToolError(cause).detail;
  }
}

function schedulePreview(): void {
  if (typeof window === "undefined") return;
  window.clearTimeout(previewTimer);
  previewTimer = window.setTimeout(() => {
    void refreshPreview();
  }, 280);
}

watch(options, schedulePreview, { deep: true });

onMounted(() => {
  void refreshPreview();
});

onBeforeUnmount(() => {
  if (typeof window !== "undefined") window.clearTimeout(previewTimer);
});

async function loadFile(): Promise<void> {
  error.value = null;
  const path = await ipc.pickFile([
    { name: "Markdown", extensions: ["md", "markdown", "txt"] },
    { name: t("database.allFiles"), extensions: ["*"] },
  ]);
  if (!path) return;
  try {
    markdown.value = await ipc.readTextFile(path);
    if (!title.value.trim() || title.value === "设备接入说明") {
      title.value = basename(path).replace(/\.[^.]+$/, "");
    }
    status.value = null;
  } catch (cause: unknown) {
    error.value = toToolError(cause).detail;
  }
}

function resetSample(): void {
  markdown.value = SAMPLE;
  title.value = "设备接入说明";
  subtitle.value = "Markdown 转 PDF 示例文档";
  author.value = "";
  date.value = new Date().toISOString().slice(0, 10);
  kicker.value = "技术文档";
  footer.value = "";
  style.value = "technical";
  paper.value = "a4";
  landscape.value = false;
  cover.value = true;
  toc.value = true;
  headerFooter.value = false;
  error.value = null;
  status.value = null;
}

async function exportPdf(): Promise<void> {
  error.value = null;
  status.value = null;
  if (!title.value.trim()) {
    error.value = t("devTools.mdpdf.titleRequired");
    return;
  }
  const path = await ipc.pickSavePath(`${safeName(title.value)}.pdf`);
  if (!path) return;
  busy.value = true;
  try {
    const result = await ipc.toolMdPdf(options.value, path);
    status.value = t("devTools.mdpdf.exported", {
      name: basename(result.path),
      size: formatBytes(result.bytes),
    });
  } catch (cause: unknown) {
    error.value = t("devTools.mdpdf.failed", { detail: toToolError(cause).detail });
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <ToolPanelFrame
    :title="t('devTools.tools.mdpdf.title')"
    :description="t('devTools.tools.mdpdf.description')"
    :icon="FileText"
  >
    <template #actions>
      <Button
        variant="ghost"
        size="sm"
        class="h-7 gap-1 text-[10.5px] text-muted-foreground"
        @click="resetSample"
      >
        <RotateCcw class="size-3" />
        {{ t("devTools.mdpdf.sample") }}
      </Button>
      <Button
        variant="outline"
        size="sm"
        class="h-7 gap-1 border-hairline-strong text-[10.5px]"
        @click="loadFile"
      >
        <FolderOpen class="size-3" />
        {{ t("devTools.mdpdf.loadFile") }}
      </Button>
      <Button size="sm" class="h-7 gap-1 text-[10.5px]" :disabled="busy" @click="exportPdf">
        <FileDown class="size-3" />
        {{ busy ? t("devTools.mdpdf.exporting") : t("devTools.mdpdf.export") }}
      </Button>
    </template>

    <div class="mx-auto max-w-[1500px] space-y-3">
      <div class="rounded-xl border border-hairline bg-well-soft px-3 py-3">
        <div class="grid gap-2.5 md:grid-cols-2 xl:grid-cols-4">
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.title") }}
            </Label>
            <Input
              v-model="title"
              class="h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.subtitle") }}
            </Label>
            <Input
              v-model="subtitle"
              class="h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.author") }}
            </Label>
            <Input
              v-model="author"
              class="h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.date") }}
            </Label>
            <Input
              v-model="date"
              class="numeric h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.kicker") }}
            </Label>
            <Input
              v-model="kicker"
              class="h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.footer") }}
            </Label>
            <Input
              v-model="footer"
              class="h-8 rounded-lg border-hairline-strong bg-well text-[11.5px]"
            />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.style") }}
            </Label>
            <FormSelect v-model="style" :options="styleOptions" class="[&_select]:h-8" />
          </div>
          <div class="space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">
              {{ t("devTools.mdpdf.paper") }}
            </Label>
            <FormSelect v-model="paper" :options="paperOptions" class="[&_select]:h-8" />
          </div>
        </div>

        <div class="mt-2.5 flex flex-wrap items-center gap-x-5 gap-y-2">
          <label class="flex items-center gap-2 text-[10.5px]">
            <Switch v-model="cover" />
            {{ t("devTools.mdpdf.cover") }}
          </label>
          <label class="flex items-center gap-2 text-[10.5px]">
            <Switch v-model="toc" />
            {{ t("devTools.mdpdf.toc") }}
          </label>
          <label class="flex items-center gap-2 text-[10.5px]">
            <Switch v-model="landscape" />
            {{ t("devTools.mdpdf.landscape") }}
          </label>
          <label class="flex items-center gap-2 text-[10.5px]">
            <Switch v-model="headerFooter" />
            {{ t("devTools.mdpdf.headerFooter") }}
          </label>
          <span class="ml-auto flex items-center gap-1.5 text-[9.5px] text-muted-foreground">
            <Sparkles class="size-3 text-signal" />
            {{ t("devTools.mdpdf.hint") }}
          </span>
        </div>
      </div>

      <p
        v-if="error"
        class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
      >
        {{ error }}
      </p>
      <p
        v-else-if="status"
        class="rounded-lg border border-signal/25 bg-signal/10 px-3 py-2 text-[11px] text-signal"
      >
        {{ status }}
      </p>

      <div class="grid gap-3 xl:grid-cols-2">
        <div class="flex min-w-0 flex-col overflow-hidden rounded-xl border border-hairline">
          <div
            class="flex items-center justify-between border-b border-hairline bg-well-soft px-3 py-1.5"
          >
            <span class="text-[10.5px] font-medium">{{ t("devTools.mdpdf.editor") }}</span>
            <span class="numeric text-[9.5px] text-muted-foreground">
              {{ markdown.length }}
            </span>
          </div>
          <textarea
            v-model="markdown"
            class="scrollbar-thin numeric h-[620px] w-full resize-none bg-well px-3 py-2.5 text-[11.5px] leading-relaxed outline-none focus:bg-well"
            spellcheck="false"
          />
        </div>

        <div class="flex min-w-0 flex-col overflow-hidden rounded-xl border border-hairline">
          <div
            class="flex items-center justify-between border-b border-hairline bg-well-soft px-3 py-1.5"
          >
            <span class="text-[10.5px] font-medium">{{ t("devTools.mdpdf.preview") }}</span>
            <span class="text-[9.5px] text-muted-foreground">{{ style }} · {{ paper }}</span>
          </div>
          <div class="relative h-[620px] bg-white">
            <iframe
              :srcdoc="previewHtml"
              title="Markdown PDF preview"
              sandbox=""
              class="size-full border-0 bg-white"
            />
            <div
              v-if="previewError"
              class="absolute inset-0 flex items-center justify-center bg-white/90 p-6 text-center text-[11px] text-error"
            >
              {{ t("devTools.mdpdf.previewFailed", { detail: previewError }) }}
            </div>
          </div>
        </div>
      </div>
    </div>
  </ToolPanelFrame>
</template>
