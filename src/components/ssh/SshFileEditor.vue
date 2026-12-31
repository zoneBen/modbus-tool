<script setup lang="ts">
import { FilePen, RefreshCw, Save } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import EncodingSelect from "@/components/common/EncodingSelect.vue";
import TextEditor from "@/components/common/TextEditor.vue";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { base64ToBytes, bytesToBase64 } from "@/lib/file-bytes";
import { ipc } from "@/lib/ipc";
import {
  decodeBytesRaw,
  detectTextEncoding,
  encodeTextBytes,
  type TextEncoding,
} from "@/lib/text-encoding";
import { toolErrorText } from "@/lib/tool-error";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{
  sessionId: string;
  path: string;
}>();
const emit = defineEmits<{ (event: "saved"): void }>();

const { t } = useI18n();
const loading = ref(false);
const saving = ref(false);
const error = ref<string | null>(null);
const rawBytes = ref<Uint8Array | null>(null);
const content = ref("");
const originalContent = ref("");
const encoding = ref<TextEncoding>("utf-8");
const detected = ref<TextEncoding>("utf-8");

const fileName = computed(() => props.path.split("/").pop() || props.path);
const dirty = computed(() => content.value !== originalContent.value);
const lineCount = computed(() => (content.value ? content.value.split("\n").length : 0));

async function load(): Promise<void> {
  if (!props.sessionId || !props.path) return;
  loading.value = true;
  error.value = null;
  try {
    const file = await ipc.toolSshSftpReadFile(props.sessionId, props.path);
    const bytes = base64ToBytes(file.data);
    const guess = detectTextEncoding(bytes);
    rawBytes.value = bytes;
    detected.value = guess;
    encoding.value = guess;
    content.value = decodeBytesRaw(bytes, guess);
    originalContent.value = content.value;
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
    rawBytes.value = null;
    content.value = "";
    originalContent.value = "";
  } finally {
    loading.value = false;
  }
}

async function reload(): Promise<void> {
  if (dirty.value && !window.confirm(t("networkTools.ssh.discardChangesConfirm"))) return;
  await load();
}

function onEncodingChange(next: TextEncoding): void {
  if (next === encoding.value) return;
  const bytes = rawBytes.value;
  if (bytes) {
    if (dirty.value && !window.confirm(t("networkTools.ssh.redecodeConfirm"))) return;
    const decoded = decodeBytesRaw(bytes, next);
    content.value = decoded;
    originalContent.value = decoded;
  }
  encoding.value = next;
}

async function save(): Promise<void> {
  if (saving.value || loading.value || error.value) return;
  saving.value = true;
  try {
    const bytes = await encodeTextBytes(content.value, encoding.value);
    await ipc.toolSshSftpWriteFile({
      sessionId: props.sessionId,
      path: props.path,
      data: bytesToBase64(bytes),
    });
    rawBytes.value = bytes;
    originalContent.value = content.value;
    toast.success(t("networkTools.ssh.fileSaved", { name: fileName.value }));
    emit("saved");
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    saving.value = false;
  }
}

function requestClose(): void {
  if (dirty.value && !window.confirm(t("networkTools.ssh.unsavedConfirm"))) return;
  open.value = false;
}

function onDialogOpenChange(value: boolean): void {
  if (value) {
    open.value = true;
    return;
  }
  requestClose();
}

function onWindowKeydown(event: KeyboardEvent): void {
  if (!open.value) return;
  if ((event.ctrlKey || event.metaKey) && event.code === "KeyS") {
    event.preventDefault();
    void save();
  }
}

watch(
  () => [open.value, props.sessionId, props.path] as const,
  ([isOpen]) => {
    if (isOpen) void load();
  },
  { immediate: true },
);

onMounted(() => window.addEventListener("keydown", onWindowKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", onWindowKeydown));
</script>

<template>
  <Dialog :open="open" @update:open="onDialogOpenChange">
    <DialogContent
      :show-close-button="false"
      class="flex h-[84vh] max-h-[84vh] w-[94vw] flex-col gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 shadow-2xl shadow-black/25 backdrop-blur-2xl sm:max-w-[1040px]"
    >
      <DialogHeader class="space-y-1 border-b border-hairline px-4 py-3 pr-4">
        <div class="flex items-center gap-2">
          <span
            class="flex size-7 shrink-0 items-center justify-center rounded-lg border border-rx/25 bg-rx/10 text-rx"
          >
            <FilePen class="size-3.5" />
          </span>
          <DialogTitle class="min-w-0 flex-1 truncate text-[13px]">
            {{ fileName }}
            <span v-if="dirty" class="ml-1.5 text-[10px] font-normal text-warn">
              {{ t("networkTools.ssh.unsavedMark") }}
            </span>
          </DialogTitle>
          <EncodingSelect
            :model-value="encoding"
            :disabled="loading || saving"
            :title="t('networkTools.ssh.encoding')"
            @update:model-value="onEncodingChange"
          />
          <Button
            variant="ghost"
            size="icon-xs"
            class="size-7 text-muted-foreground"
            :disabled="loading || saving"
            :title="t('networkTools.ssh.reloadFile')"
            @click="reload"
          >
            <RefreshCw class="size-3.5" />
          </Button>
          <Button
            size="sm"
            class="h-7 gap-1 px-2 text-[11px]"
            :disabled="loading || saving || !dirty"
            @click="save"
          >
            <Save class="size-3" />
            {{ saving ? t("networkTools.ssh.saving") : t("networkTools.ssh.saveFile") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-7 px-2 text-[11px] text-muted-foreground"
            @click="requestClose"
          >
            {{ t("common.close") }}
          </Button>
        </div>
        <DialogDescription class="numeric truncate text-[10px] text-muted-foreground">
          {{ path }}
          <span v-if="detected && encoding !== detected" class="ml-2 text-warn">
            {{ t("networkTools.ssh.detectedEncoding", { encoding: detected.toUpperCase() }) }}
          </span>
        </DialogDescription>
      </DialogHeader>

      <div class="flex min-h-0 flex-1 flex-col p-3">
        <p
          v-if="error"
          class="mb-2 rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
        <div
          v-if="loading"
          class="flex min-h-[240px] flex-1 items-center justify-center text-[11px] text-muted-foreground"
        >
          {{ t("networkTools.ssh.loadingFile") }}
        </div>
        <TextEditor
          v-else-if="!error"
          v-model="content"
          :file-name="path"
          :show-toolbar="true"
          :readonly="saving"
          :placeholder="t('networkTools.ssh.editorPlaceholder')"
        />
      </div>

      <div
        class="flex items-center gap-3 border-t border-hairline px-4 py-1.5 text-[9.5px] text-muted-foreground numeric"
      >
        <span>{{ t("networkTools.ssh.lineCount", { count: lineCount }) }}</span>
        <span>{{ t("networkTools.ssh.saveHint") }}</span>
      </div>
    </DialogContent>
  </Dialog>
</template>
