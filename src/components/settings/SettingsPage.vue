<script setup lang="ts">
import { ArrowLeft, Bot, Palette, Save, Server, ShieldCheck } from "@lucide/vue";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import AiSettingsSection from "./AiSettingsSection.vue";
import SecuritySettingsSection from "./SecuritySettingsSection.vue";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { useSessionsStore } from "@/stores/sessions";
import { useSettingsStore } from "@/stores/settings";

const emit = defineEmits<{ (event: "back"): void }>();

const { t } = useI18n();
const settings = useSettingsStore();
const sessions = useSessionsStore();

type SectionId = "general" | "automation" | "ai" | "security";
const section = ref<SectionId>("general");

const sections = computed<Array<{ id: SectionId; label: string; icon: typeof Palette }>>(() => [
  { id: "general", label: t("settingsPage.nav.general"), icon: Palette },
  { id: "automation", label: t("settingsPage.nav.automation"), icon: Server },
  { id: "ai", label: t("settingsPage.nav.ai"), icon: Bot },
  { id: "security", label: t("settingsPage.nav.security"), icon: ShieldCheck },
]);

const themeOptions = computed(() => [
  { value: "dark" as const, label: t("dialog.themeDark") },
  { value: "light" as const, label: t("dialog.themeLight") },
  { value: "system" as const, label: t("dialog.themeSystem") },
]);

const languageOptions = computed(() => [
  { value: "zh-CN" as const, label: t("dialog.languageZh") },
  { value: "en-US" as const, label: t("dialog.languageEn") },
]);

const toggles = computed(() => [
  {
    key: "reduceEffects" as const,
    title: t("dialog.reduceEffects"),
    hint: t("dialog.reduceEffectsHint"),
  },
  {
    key: "compactRows" as const,
    title: t("dialog.compactRows"),
    hint: t("dialog.compactRowsHint"),
  },
  {
    key: "monitorFollow" as const,
    title: t("dialog.monitorFollow"),
    hint: t("dialog.monitorFollowHint"),
  },
  {
    key: "showRawColumn" as const,
    title: t("dialog.showRaw"),
    hint: t("dialog.showRawHint"),
  },
]);

const addressBases = [0, 1] as const;

const serverUrlDraft = ref(settings.automationServerUrl);

function saveServerUrl(): void {
  settings.setAutomationServerUrl(serverUrlDraft.value);
  serverUrlDraft.value = settings.automationServerUrl;
  toast.success(t("settingsPage.automation.saved"));
}

onMounted(() => {
  serverUrlDraft.value = settings.automationServerUrl;
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 flex-col bg-background">
    <header class="flex h-[56px] shrink-0 items-center gap-3 border-b border-hairline px-5">
      <Button
        variant="ghost"
        size="sm"
        class="h-8 gap-1.5 px-2 text-[12px] text-muted-foreground"
        @click="emit('back')"
      >
        <ArrowLeft class="size-3.5" />
        {{ t("settingsPage.back") }}
      </Button>
      <div class="min-w-0">
        <h1 class="text-[14px] font-semibold tracking-tight">{{ t("settingsPage.title") }}</h1>
        <p class="truncate text-[11px] text-muted-foreground">{{ t("settingsPage.subtitle") }}</p>
      </div>
    </header>

    <div class="flex min-h-0 flex-1">
      <aside
        class="flex w-[210px] shrink-0 flex-col gap-1 border-r border-hairline bg-overlay-1 p-3"
      >
        <button
          v-for="item in sections"
          :key="item.id"
          type="button"
          class="flex items-center gap-2 rounded-lg px-3 py-2 text-left text-[12px] transition-colors"
          :class="
            section === item.id
              ? 'bg-signal/10 text-signal'
              : 'text-muted-foreground hover:bg-overlay-2 hover:text-foreground'
          "
          @click="section = item.id"
        >
          <component :is="item.icon" class="size-3.5 shrink-0" />
          <span class="truncate">{{ item.label }}</span>
        </button>
        <div
          class="mt-auto space-y-1 rounded-lg border border-hairline bg-overlay-1 p-3 text-[11px] text-muted-foreground"
        >
          <p class="font-medium text-foreground">Modbus Tool</p>
          <p class="numeric">{{ t("app.version") }} · {{ t("app.preview") }}</p>
          <span
            v-if="sessions.demo"
            class="inline-block rounded-full border border-sim/25 bg-sim/10 px-1.5 py-0.5 text-[10px] text-sim"
          >
            {{ t("status.demoRuntime") }}
          </span>
        </div>
      </aside>

      <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto">
        <div class="mx-auto w-full max-w-[860px] space-y-4 px-6 py-5">
          <template v-if="section === 'general'">
            <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
              <h2 class="text-[13px] font-semibold">{{ t("settingsPage.general.title") }}</h2>
              <p class="mt-1 text-[11px] text-muted-foreground">
                {{ t("settingsPage.general.description") }}
              </p>

              <div
                class="mt-4 flex items-center justify-between gap-4 border-t border-hairline pt-3"
              >
                <div>
                  <p class="text-[12px] font-medium">{{ t("dialog.theme") }}</p>
                  <p class="mt-0.5 text-[11px] text-muted-foreground">
                    {{ t("dialog.themeHint") }}
                  </p>
                </div>
                <div class="flex shrink-0 rounded-lg border border-hairline-strong bg-well p-0.5">
                  <button
                    v-for="option in themeOptions"
                    :key="option.value"
                    type="button"
                    class="rounded-md px-2 py-1 text-[11px] transition-colors"
                    :class="
                      settings.theme === option.value
                        ? 'bg-overlay-3 text-foreground'
                        : 'text-muted-foreground hover:text-foreground'
                    "
                    :aria-pressed="settings.theme === option.value"
                    @click="settings.setTheme(option.value)"
                  >
                    {{ option.label }}
                  </button>
                </div>
              </div>

              <div class="flex items-center justify-between gap-4 border-t border-hairline pt-3">
                <div class="min-w-0">
                  <p class="text-[12px] font-medium">{{ t("dialog.language") }}</p>
                  <p class="mt-0.5 text-[11px] text-muted-foreground">
                    {{ t("dialog.languageHint") }}
                  </p>
                  <p v-if="settings.locale === 'en-US'" class="mt-1 text-[11px] text-warn">
                    {{ t("dialog.languagePreview") }}
                  </p>
                </div>
                <div class="flex shrink-0 rounded-lg border border-hairline-strong bg-well p-0.5">
                  <button
                    v-for="option in languageOptions"
                    :key="option.value"
                    type="button"
                    class="rounded-md px-2 py-1 text-[11px] transition-colors"
                    :class="
                      settings.locale === option.value
                        ? 'bg-overlay-3 text-foreground'
                        : 'text-muted-foreground hover:text-foreground'
                    "
                    :aria-pressed="settings.locale === option.value"
                    @click="settings.setLocale(option.value)"
                  >
                    {{ option.label }}
                  </button>
                </div>
              </div>

              <div
                v-for="item in toggles"
                :key="item.key"
                class="flex items-center justify-between gap-4 border-t border-hairline pt-3"
              >
                <div>
                  <p class="text-[12px] font-medium">{{ item.title }}</p>
                  <p class="mt-0.5 text-[11px] leading-relaxed text-muted-foreground">
                    {{ item.hint }}
                  </p>
                </div>
                <Switch
                  :model-value="settings[item.key]"
                  @update:model-value="(checked) => (settings[item.key] = Boolean(checked))"
                />
              </div>

              <div class="flex items-center justify-between gap-4 border-t border-hairline pt-3">
                <div>
                  <p class="text-[12px] font-medium">{{ t("dialog.addressBase") }}</p>
                  <p class="mt-0.5 text-[11px] text-muted-foreground">
                    {{ t("dialog.addressBaseHint") }}
                  </p>
                </div>
                <div class="flex rounded-lg border border-hairline-strong bg-well p-0.5">
                  <button
                    v-for="base in addressBases"
                    :key="base"
                    type="button"
                    class="numeric w-7 rounded-md py-1 text-[11px] transition-colors"
                    :class="
                      settings.addressBase === base
                        ? 'bg-overlay-3 text-foreground'
                        : 'text-muted-foreground hover:text-foreground'
                    "
                    @click="settings.addressBase = base"
                  >
                    {{ base }}
                  </button>
                </div>
              </div>
            </section>
          </template>

          <template v-else-if="section === 'automation'">
            <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
              <div class="flex items-center gap-2">
                <Server class="size-4 text-signal" />
                <h2 class="text-[13px] font-semibold">{{ t("settingsPage.automation.title") }}</h2>
              </div>
              <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
                {{ t("settingsPage.automation.description") }}
              </p>
              <div class="mt-4 space-y-2 border-t border-hairline pt-4">
                <label class="text-[12px] font-medium" for="automation-server-url">
                  {{ t("settingsPage.automation.serverUrl") }}
                </label>
                <div class="flex gap-2">
                  <Input
                    id="automation-server-url"
                    v-model="serverUrlDraft"
                    class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
                    :placeholder="t('settingsPage.automation.serverUrlPlaceholder')"
                    autocomplete="off"
                    spellcheck="false"
                  />
                  <Button
                    size="sm"
                    class="h-9 shrink-0 gap-1.5 px-3 text-[12px]"
                    @click="saveServerUrl"
                  >
                    <Save class="size-3.5" />
                    {{ t("settingsPage.automation.saved") }}
                  </Button>
                </div>
                <p class="text-[11px] text-muted-foreground">
                  {{ t("settingsPage.automation.serverUrlHint") }}
                </p>
              </div>
            </section>
          </template>

          <AiSettingsSection v-else-if="section === 'ai'" />
          <SecuritySettingsSection v-else />
        </div>
      </div>
    </div>
  </div>
</template>
