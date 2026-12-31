<script setup lang="ts">
import { FilePen, FilePlus2, FolderOpen, Save } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import EncodingSelect from "@/components/common/EncodingSelect.vue";
import TextEditor from "@/components/common/TextEditor.vue";
import ToolPanelFrame from "@/components/tools/ToolPanelFrame.vue";
import { Button } from "@/components/ui/button";
import { base64ToBytes, bytesToBase64 } from "@/lib/file-bytes";
import { ipc } from "@/lib/ipc";
import {
  decodeBytesRaw,
  detectTextEncoding,
  encodeTextBytes,
  type TextEncoding,
} from "@/lib/text-encoding";
import { toolErrorText } from "@/lib/tool-error";

const { t } = useI18n();
const encoding = ref<TextEncoding>("utf-8");
const detected = ref<TextEncoding>("utf-8");
const filePath = ref("");
const rawBytes = ref<Uint8Array | null>(null);
const content = ref("");
const originalContent = ref("");
const busy = ref(false);

const dirty = computed(() => content.value !== originalContent.value);
const fileName = computed(() => {
  if (!filePath.value) return t("devTools.editor.untitled");
  const parts = filePath.value.split(/[\\/]/);
  return parts[parts.length - 1] || filePath.value;
});
const lineCount = computed(() => (content.value ? content.value.split("\n").length : 0));

function confirmDiscard(message: string): boolean {
  if (!dirty.value) return true;
  return window.confirm(message);
}

function applyBytes(bytes: Uint8Array): void {
  const guess = detectTextEncoding(bytes);
  detected.value = guess;
  encoding.value = guess;
  rawBytes.value = bytes;
  content.value = decodeBytesRaw(bytes, guess);
  originalContent.value = content.value;
}

async function openFile(): Promise<void> {
  if (busy.value || !confirmDiscard(t("devTools.editor.discardConfirm"))) return;
  const path = await ipc.pickFile();
  if (!path) return;
  busy.value = true;
  try {
    const file = await ipc.readFileBase64(path);
    filePath.value = file.path;
    applyBytes(base64ToBytes(file.data));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busy.value = false;
  }
}

async function saveFile(saveAs = false): Promise<void> {
  if (busy.value) return;
  let target = filePath.value;
  if (!target || saveAs) {
    const picked = await ipc.pickSavePath(fileName.value);
    if (!picked) return;
    target = picked;
  }
  busy.value = true;
  try {
    const bytes = await encodeTextBytes(content.value, encoding.value);
    await ipc.writeFileBase64(target, bytesToBase64(bytes));
    filePath.value = target;
    rawBytes.value = bytes;
    originalContent.value = content.value;
    toast.success(t("devTools.editor.saved"), { description: target });
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busy.value = false;
  }
}

function onEncodingChange(next: TextEncoding): void {
  if (next === encoding.value) return;
  const bytes = rawBytes.value;
  if (bytes) {
    if (!confirmDiscard(t("devTools.editor.redecodeConfirm"))) return;
    const decoded = decodeBytesRaw(bytes, next);
    content.value = decoded;
    originalContent.value = decoded;
  }
  encoding.value = next;
}

function newDocument(): void {
  if (!confirmDiscard(t("devTools.editor.discardConfirm"))) return;
  filePath.value = "";
  rawBytes.value = null;
  content.value = "";
  originalContent.value = "";
  encoding.value = "utf-8";
  detected.value = "utf-8";
}

function onWindowKeydown(event: KeyboardEvent): void {
  const modifier = event.ctrlKey || event.metaKey;
  if (!modifier) return;
  if (event.code === "KeyS") {
    event.preventDefault();
    void saveFile(event.shiftKey);
  } else if (event.code === "KeyO") {
    event.preventDefault();
    void openFile();
  }
}

onMounted(() => window.addEventListener("keydown", onWindowKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", onWindowKeydown));
</script>

<template>
  <ToolPanelFrame
    :title="t('devTools.tools.editor.title')"
    :description="t('devTools.tools.editor.description')"
    :icon="FilePen"
  >
    <div class="mx-auto flex h-[calc(100vh-220px)] min-h-[520px] max-w-[1400px] flex-col gap-3">
      <div
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-3 py-2"
      >
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
          :disabled="busy"
          @click="newDocument"
        >
          <FilePlus2 class="size-3" />
          {{ t("devTools.editor.newFile") }}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
          :disabled="busy"
          @click="openFile"
        >
          <FolderOpen class="size-3" />
          {{ t("devTools.editor.openFile") }}
        </Button>
        <Button
          size="sm"
          class="h-7 gap-1 px-2 text-[11px]"
          :disabled="busy"
          @click="saveFile(false)"
        >
          <Save class="size-3" />
          {{ t("devTools.editor.save") }}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-2 text-[11px] text-muted-foreground"
          :disabled="busy"
          @click="saveFile(true)"
        >
          {{ t("devTools.editor.saveAs") }}
        </Button>
        <span class="mx-1 hidden h-4 w-px bg-hairline sm:block" />
        <span class="text-[10px] text-muted-foreground">{{ t("devTools.editor.encoding") }}</span>
        <EncodingSelect
          :model-value="encoding"
          :disabled="busy"
          :title="t('devTools.editor.encoding')"
          @update:model-value="onEncodingChange"
        />
        <span v-if="detected && encoding !== detected" class="numeric text-[9.5px] text-warn">
          {{ t("devTools.editor.detectedEncoding", { encoding: detected.toUpperCase() }) }}
        </span>
        <span class="numeric truncate text-[10px] text-muted-foreground" :title="filePath">
          {{ filePath || t("devTools.editor.noFile") }}
          <span v-if="dirty" class="text-warn"> · {{ t("devTools.editor.unsaved") }}</span>
        </span>
        <span class="numeric ml-auto text-[10px] text-muted-foreground">
          {{ t("devTools.editor.lineCount", { count: lineCount }) }}
        </span>
      </div>

      <TextEditor
        v-model="content"
        :file-name="filePath || null"
        :readonly="busy"
        :placeholder="t('devTools.editor.placeholder')"
      />
    </div>
  </ToolPanelFrame>
</template>
