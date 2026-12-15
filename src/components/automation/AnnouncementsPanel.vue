<script setup lang="ts">
import { Megaphone, RefreshCw } from "@lucide/vue";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { Button } from "@/components/ui/button";
import { useAutomationStore } from "@/stores/automation";
import { useSettingsStore } from "@/stores/settings";

const { t } = useI18n();
const automation = useAutomationStore();
const settings = useSettingsStore();
const loading = ref(false);

async function refresh(): Promise<void> {
  if (loading.value) return;
  loading.value = true;
  try {
    await automation.refreshAnnouncements(settings.automationServerUrl);
  } finally {
    loading.value = false;
  }
}

function formatDate(value?: string): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return new Intl.DateTimeFormat(undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  }).format(date);
}

onMounted(() => {
  if (!automation.announcements.length) void refresh();
});
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col p-3">
    <header class="mb-3 flex shrink-0 items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="text-[14px] font-semibold tracking-tight">
          {{ t("automation.announcements.title") }}
        </h2>
        <p class="mt-0.5 text-[11px] text-muted-foreground">
          {{ t("automation.announcements.subtitle") }}
        </p>
      </div>
      <Button
        variant="outline"
        size="sm"
        class="h-8 gap-1.5 text-[11px]"
        :disabled="loading"
        @click="refresh"
      >
        <RefreshCw class="size-3.5" :class="{ 'animate-spin': loading }" />
        {{ t("automation.announcements.refresh") }}
      </Button>
    </header>

    <p
      v-if="automation.announcementsError"
      class="mb-2 rounded-lg border border-warn/25 bg-warn/10 px-3 py-2 text-[11px] text-warn"
    >
      {{ t("automation.announcements.offline", { message: automation.announcementsError }) }}
    </p>

    <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
      <div
        v-if="!automation.announcements.length"
        class="flex h-full min-h-[220px] flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-hairline bg-well-soft p-8 text-center"
      >
        <span
          class="flex size-11 items-center justify-center rounded-2xl border border-sim/25 bg-sim/10 text-sim"
        >
          <Megaphone class="size-5" />
        </span>
        <p class="text-[12px] text-muted-foreground">{{ t("automation.announcements.empty") }}</p>
      </div>
      <div v-else class="space-y-2.5">
        <article
          v-for="item in automation.announcements"
          :key="item.id"
          class="rounded-xl border border-hairline bg-well-soft p-3.5"
        >
          <div class="flex items-start justify-between gap-3">
            <h3 class="text-[12.5px] font-semibold">{{ item.title }}</h3>
            <span class="numeric shrink-0 text-[10px] text-muted-foreground">
              {{ formatDate(item.published_at || item.created_at) }}
            </span>
          </div>
          <p class="mt-2 whitespace-pre-wrap text-[11.5px] leading-relaxed text-muted-foreground">
            {{ item.content }}
          </p>
        </article>
      </div>
    </div>
  </section>
</template>
