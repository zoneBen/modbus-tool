<script setup lang="ts">
import { Check, ShieldAlert, X } from "@lucide/vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import type { LiveToolCall } from "@/stores/ai";

const props = defineProps<{ request: LiveToolCall | null }>();
const emit = defineEmits<{ (event: "respond", approved: boolean): void }>();

const { t } = useI18n();

const argsText = computed(() => {
  if (!props.request) return "";
  try {
    return JSON.stringify(props.request.arguments ?? {}, null, 2);
  } catch {
    return String(props.request.arguments);
  }
});

const riskTone = computed(() =>
  props.request?.risk === "sensitive"
    ? "border-error/40 bg-error/10 text-error"
    : "border-warn/35 bg-warn/10 text-warn",
);

const riskLabel = computed(() => {
  if (!props.request) return "";
  switch (props.request.risk) {
    case "sensitive":
      return t("ai.approvalSensitive");
    case "write":
      return t("ai.approvalWrite");
    default:
      return props.request.risk;
  }
});
</script>

<template>
  <AlertDialog :open="Boolean(request)">
    <AlertDialogContent
      v-if="request"
      class="border-glass-border bg-[color:var(--glass-strong)] backdrop-blur-2xl sm:max-w-[560px]"
    >
      <AlertDialogHeader>
        <AlertDialogTitle class="flex items-center gap-2 text-[13.5px]">
          <ShieldAlert class="size-4 text-warn" />
          {{ t("ai.approvalTitle") }}
        </AlertDialogTitle>
        <AlertDialogDescription class="text-[11.5px] leading-relaxed text-muted-foreground">
          {{ t("ai.approvalHint") }}
        </AlertDialogDescription>
      </AlertDialogHeader>

      <div class="space-y-3 px-5 pb-1">
        <div class="flex flex-wrap items-center gap-2">
          <span class="font-mono text-[12px] font-medium text-foreground">{{ request.name }}</span>
          <span class="rounded-full border px-1.5 py-0.5 text-[10px]" :class="riskTone">
            {{ riskLabel }}
          </span>
          <span
            class="rounded-full border border-hairline bg-well px-1.5 py-0.5 text-[10px] text-muted-foreground"
          >
            {{ t("ai.approvalFeature") }}: {{ request.feature }}
          </span>
        </div>
        <div>
          <p class="mb-1 text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
            {{ t("ai.approvalSummary") }}
          </p>
          <p class="text-[12px] leading-relaxed text-foreground">{{ request.summary }}</p>
        </div>
        <div>
          <p class="mb-1 text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
            {{ t("ai.approvalArgs") }}
          </p>
          <pre
            class="scrollbar-thin max-h-[240px] overflow-auto whitespace-pre-wrap break-all rounded-md border border-hairline bg-well px-3 py-2 font-mono text-[11px] leading-relaxed text-foreground"
            >{{ argsText }}</pre>
        </div>
      </div>

      <AlertDialogFooter class="border-t border-hairline bg-well-soft px-5 py-3">
        <AlertDialogCancel class="gap-1.5" @click="emit('respond', false)">
          <X class="size-3.5" />
          {{ t("ai.approvalDeny") }}
        </AlertDialogCancel>
        <Button class="gap-1.5" @click="emit('respond', true)">
          <Check class="size-3.5" />
          {{ t("ai.approvalAllow") }}
        </Button>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>
</template>
