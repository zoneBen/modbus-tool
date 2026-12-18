<script setup lang="ts">
import { CheckCircle2, ChevronDown, Loader2, ShieldAlert, XCircle } from "@lucide/vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";

type ToolCardStatus = "running" | "ok" | "error" | "denied" | "awaiting_approval";

const props = withDefaults(
  defineProps<{
    name: string;
    status: ToolCardStatus;
    feature?: string;
    risk?: string;
    sensitive?: boolean;
    arguments?: unknown;
    output?: string;
    elapsedMs?: number | null;
    approved?: boolean | null;
  }>(),
  {
    feature: "",
    risk: "",
    sensitive: false,
    arguments: undefined,
    output: "",
    elapsedMs: null,
    approved: null,
  },
);

const { t } = useI18n();
const expanded = ref(false);

const FEATURE_KEYS: Record<string, string> = {
  workspace: "settingsPage.ai.caps.workspace",
  scans: "settingsPage.ai.caps.scans",
  networkTools: "settingsPage.ai.caps.networkTools",
  ssh: "settingsPage.ai.caps.ssh",
  database: "settingsPage.ai.caps.database",
  mqtt: "settingsPage.ai.caps.mqtt",
  automation: "settingsPage.ai.caps.automation",
  fileserver: "settingsPage.ai.caps.fileserver",
  localFiles: "settingsPage.ai.caps.localFiles",
};

const featureLabel = computed(() => {
  if (!props.feature) return "";
  const key = FEATURE_KEYS[props.feature];
  return key ? t(key) : props.feature;
});

const riskLabel = computed(() => {
  switch (props.risk) {
    case "read":
      return t("ai.risk.read");
    case "active":
      return t("ai.risk.active");
    case "write":
      return t("ai.risk.write");
    case "sensitive":
      return t("ai.risk.sensitive");
    default:
      return "";
  }
});

const statusLabel = computed(() => {
  switch (props.status) {
    case "running":
      return t("ai.toolRunning");
    case "ok":
      return t("ai.toolOk");
    case "error":
      return t("ai.toolError");
    case "denied":
      return t("ai.toolDenied");
    case "awaiting_approval":
      return t("ai.approvalWaiting");
    default:
      return props.status;
  }
});

const statusTone = computed(() => {
  switch (props.status) {
    case "ok":
      return "text-signal";
    case "error":
      return "text-error";
    case "denied":
      return "text-warn";
    case "awaiting_approval":
      return "text-warn";
    default:
      return "text-muted-foreground";
  }
});

const formattedArgs = computed(() => {
  if (props.arguments === undefined || props.arguments === null) return "";
  if (typeof props.arguments === "string") return props.arguments;
  try {
    return JSON.stringify(props.arguments, null, 2);
  } catch {
    return String(props.arguments);
  }
});

const formattedOutput = computed(() => {
  const raw = props.output ?? "";
  if (!raw) return "";
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
});

const hasDetail = computed(() => Boolean(formattedArgs.value || formattedOutput.value));
</script>

<template>
  <div
    class="rounded-lg border bg-overlay-1"
    :class="
      status === 'awaiting_approval'
        ? 'border-warn/40'
        : status === 'error' || status === 'denied'
          ? 'border-warn/25'
          : 'border-hairline'
    "
  >
    <button
      type="button"
      class="flex w-full items-center gap-2 px-3 py-2 text-left"
      :disabled="!hasDetail"
      @click="expanded = !expanded"
    >
      <Loader2
        v-if="status === 'running' || status === 'awaiting_approval'"
        class="size-3.5 shrink-0 animate-spin"
        :class="statusTone"
      />
      <CheckCircle2 v-else-if="status === 'ok'" class="size-3.5 shrink-0 text-signal" />
      <ShieldAlert v-else-if="status === 'denied'" class="size-3.5 shrink-0 text-warn" />
      <XCircle v-else class="size-3.5 shrink-0 text-error" />
      <span class="truncate font-mono text-[11.5px] text-foreground">{{ name }}</span>
      <span
        v-if="riskLabel"
        class="shrink-0 rounded-full border px-1.5 py-0.5 text-[9.5px]"
        :class="
          risk === 'write' || risk === 'sensitive'
            ? 'border-warn/30 bg-warn/10 text-warn'
            : 'border-hairline bg-well text-muted-foreground'
        "
      >
        {{ riskLabel }}
      </span>
      <span v-if="featureLabel" class="hidden shrink-0 text-[10px] text-muted-foreground sm:inline">
        {{ featureLabel }}
      </span>
      <span class="numeric ml-auto shrink-0 text-[10.5px]" :class="statusTone">
        {{ statusLabel }}
        <span v-if="elapsedMs !== null && elapsedMs !== undefined"> · {{ elapsedMs }} ms</span>
      </span>
      <ChevronDown
        v-if="hasDetail"
        class="size-3.5 shrink-0 text-muted-foreground transition-transform"
        :class="{ 'rotate-180': expanded }"
      />
    </button>
    <div v-if="expanded && hasDetail" class="space-y-2 border-t border-hairline px-3 py-2">
      <div v-if="formattedArgs">
        <p class="mb-1 text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
          {{ t("ai.toolArgs") }}
        </p>
        <pre
          class="scrollbar-thin max-h-[220px] overflow-auto whitespace-pre-wrap break-all rounded-md border border-hairline bg-well px-2.5 py-2 font-mono text-[11px] leading-relaxed text-foreground"
          >{{ formattedArgs }}</pre>
      </div>
      <div v-if="formattedOutput">
        <p class="mb-1 text-[10.5px] font-medium uppercase tracking-wide text-muted-foreground">
          {{ t("ai.toolResult") }}
        </p>
        <pre
          class="scrollbar-thin max-h-[260px] overflow-auto whitespace-pre-wrap break-all rounded-md border border-hairline bg-well px-2.5 py-2 font-mono text-[11px] leading-relaxed text-foreground"
          >{{ formattedOutput }}</pre>
      </div>
    </div>
  </div>
</template>
