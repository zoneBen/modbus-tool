<script setup lang="ts">
import { Camera, Keyboard, Play, ShieldCheck } from "@lucide/vue";
import { ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import ToolPanelFrame from "@/components/tools/ToolPanelFrame.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useScreenshotStore } from "@/stores/screenshot";
import { toToolError } from "@/types/tools";

const { t } = useI18n();
const screenshot = useScreenshotStore();
const draft = ref(screenshot.hotkey);
const status = ref<string | null>(null);
const error = ref<string | null>(null);
const busy = ref(false);

watch(
  () => screenshot.hotkeyError,
  (value) => {
    if (value) {
      error.value = value === "hotkeyEmpty" ? t("screenshot.hotkeyEmpty") : value;
    }
  },
  { immediate: true },
);

async function applyHotkey(): Promise<void> {
  status.value = null;
  error.value = null;
  screenshot.hotkey = draft.value.trim();
  const failure = await screenshot.applyHotkey();
  if (failure) {
    draft.value = screenshot.hotkey;
    error.value = failure === "hotkeyEmpty" ? t("screenshot.hotkeyEmpty") : failure;
    return;
  }
  status.value = t("screenshot.hotkeySaved");
}

async function captureNow(): Promise<void> {
  status.value = null;
  error.value = null;
  busy.value = true;
  try {
    await screenshot.start();
  } catch (cause: unknown) {
    error.value = toToolError(cause).detail;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <ToolPanelFrame
    :title="t('screenshot.title')"
    :description="t('screenshot.description')"
    :icon="Camera"
  >
    <div class="mx-auto max-w-[860px] space-y-4">
      <section class="rounded-xl border border-hairline bg-well-soft p-4">
        <div class="flex items-center gap-2">
          <Keyboard class="size-4 text-signal" />
          <h3 class="text-[12.5px] font-semibold">{{ t("screenshot.hotkeyTitle") }}</h3>
        </div>
        <p class="mt-1 text-[10.5px] text-muted-foreground">{{ t("screenshot.hotkeyHint") }}</p>
        <div class="mt-3 flex flex-wrap items-end gap-2">
          <div class="min-w-[220px] flex-1 space-y-1">
            <Label class="text-[10.5px] text-muted-foreground">{{ t("screenshot.hotkey") }}</Label>
            <Input
              v-model="draft"
              class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              placeholder="Ctrl+Shift+A"
              @keydown.enter="applyHotkey"
            />
          </div>
          <Button size="sm" class="h-9" @click="applyHotkey">{{ t("screenshot.apply") }}</Button>
          <Button
            variant="outline"
            size="sm"
            class="h-9 gap-1 border-hairline-strong"
            :disabled="busy"
            @click="captureNow"
          >
            <Play class="size-3.5" />
            {{ t("screenshot.captureNow") }}
          </Button>
        </div>
        <p v-if="status" class="mt-2 text-[10.5px] text-signal">{{ status }}</p>
        <p v-if="error" class="mt-2 text-[10.5px] text-error">{{ error }}</p>
      </section>

      <section class="rounded-xl border border-hairline bg-well-soft p-4">
        <div class="flex items-center gap-2">
          <ShieldCheck class="size-4 text-signal" />
          <h3 class="text-[12.5px] font-semibold">{{ t("screenshot.usageTitle") }}</h3>
        </div>
        <ul class="mt-2 space-y-1.5 text-[11px] text-muted-foreground">
          <li>· {{ t("screenshot.usageSelect") }}</li>
          <li>· {{ t("screenshot.usageTools") }}</li>
          <li>· {{ t("screenshot.usageCopy") }}</li>
          <li>· {{ t("screenshot.usageEdit") }}</li>
        </ul>
      </section>
    </div>
  </ToolPanelFrame>
</template>
