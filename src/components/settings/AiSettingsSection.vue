<script setup lang="ts">
import {
  Bot,
  CheckCircle2,
  Download,
  FolderOpen,
  PlugZap,
  Plus,
  RefreshCw,
  Save,
  Trash2,
} from "@lucide/vue";
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import FormSelect from "@/components/common/FormSelect.vue";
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
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { formatAiError, normalizeAiConfig } from "@/lib/ai-context";
import { ipc } from "@/lib/ipc";
import { useAiStore } from "@/stores/ai";
import {
  AI_CAPABILITY_KEYS,
  AI_PROVIDER_PRESETS,
  DEFAULT_AI_PROVIDER,
  type AiCapabilityKey,
  type AiOllamaModel,
  type AiProtocol,
  type AiProviderProfile,
} from "@/types/ai";

const { t } = useI18n();
const ai = useAiStore();

const draft = ref(normalizeAiConfig(ai.config));
const configError = computed<string | null>(() => ai.configError);
const mcpHttpStatus = computed(() => ai.mcpHttpStatus);
const apiKeyInput = ref("");
const maxTokensInput = ref("");
const mcpHttpPortInput = ref(String(draft.value.mcpHttpPort));
const saving = ref(false);
const testing = ref(false);
const presetId = ref("");
const clearKeyOpen = ref(false);
const removeProfileOpen = ref(false);
const ollamaModels = ref<AiOllamaModel[]>([]);
const loadingOllamaModels = ref(false);
const pullingModel = ref(false);

const activeProfile = computed<AiProviderProfile>(
  () =>
    draft.value.profiles.find((profile) => profile.id === draft.value.activeProfileId) ??
    draft.value.profiles[0],
);

const apiKeyConfigured = computed<boolean>(() =>
  Boolean(ai.apiKeysConfigured[draft.value.activeProfileId]),
);

const isOllama = computed<boolean>(() => draft.value.provider.protocol === "ollama");

const ollamaModelOptions = computed(() => {
  const options = ollamaModels.value.map((model) => ({
    value: model.name,
    label: model.parameterSize ? `${model.name} · ${model.parameterSize}` : model.name,
  }));
  const current = draft.value.provider.model.trim();
  if (current && !options.some((option) => option.value === current)) {
    options.unshift({ value: current, label: current });
  }
  return options;
});

const profileOptions = computed(() =>
  draft.value.profiles.map((profile) => ({ value: profile.id, label: profile.name || profile.id })),
);

const profileName = computed<string>({
  get: () => activeProfile.value?.name ?? "",
  set: (name: string) => {
    const activeId = draft.value.activeProfileId;
    draft.value.profiles = draft.value.profiles.map((profile) =>
      profile.id === activeId ? { ...profile, name } : profile,
    );
  },
});

const presetOptions = computed(() => [
  { value: "", label: t("settingsPage.ai.providerPreset") },
  ...AI_PROVIDER_PRESETS.map((preset) => ({ value: preset.id, label: preset.label })),
]);

const protocolOptions = computed(() => [
  { value: "openai", label: t("settingsPage.ai.protocolOpenai") },
  { value: "anthropic", label: t("settingsPage.ai.protocolAnthropic") },
  { value: "ollama", label: t("settingsPage.ai.protocolOllama") },
]);

function selectProtocol(value: string | number): void {
  const next = String(value);
  draft.value.provider.protocol = (
    next === "anthropic" ? "anthropic" : next === "ollama" ? "ollama" : "openai"
  ) as AiProtocol;
  if (draft.value.provider.protocol === "ollama") {
    if (!draft.value.provider.baseUrl.trim()) {
      draft.value.provider.baseUrl = "http://127.0.0.1:11434";
    }
  } else {
    ollamaModels.value = [];
  }
}

async function loadOllamaModels(notify = true): Promise<void> {
  if (loadingOllamaModels.value) return;
  loadingOllamaModels.value = true;
  try {
    const models = await ipc.aiOllamaModels(draft.value.provider.baseUrl.trim() || null);
    ollamaModels.value = models;
    if (!models.length) {
      if (notify) toast.info(t("settingsPage.ai.ollamaModelsEmpty"));
      return;
    }
    if (notify) {
      toast.success(t("settingsPage.ai.ollamaModelsLoaded", { count: models.length }));
    }
    if (!draft.value.provider.model.trim()) {
      draft.value.provider.model = models[0].name;
    }
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.ollamaModelsFailed"), {
      description: formatAiError(error),
    });
  } finally {
    loadingOllamaModels.value = false;
  }
}

async function pullOllamaModel(): Promise<void> {
  if (pullingModel.value) return;
  const model = draft.value.provider.model.trim();
  if (!model) {
    toast.info(t("settingsPage.ai.ollamaPullNeedsModel"));
    return;
  }
  if (!window.confirm(t("settingsPage.ai.ollamaPullConfirm", { model }))) return;
  pullingModel.value = true;
  try {
    await ipc.aiOllamaPullModel(model, draft.value.provider.baseUrl.trim() || null);
    toast.success(t("settingsPage.ai.ollamaPulled", { model }));
    await loadOllamaModels(false);
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.ollamaPullFailed"), {
      description: formatAiError(error),
    });
  } finally {
    pullingModel.value = false;
  }
}

const capabilityItems = computed<Array<{ key: AiCapabilityKey; title: string; hint: string }>>(() =>
  AI_CAPABILITY_KEYS.map((key) => ({
    key,
    title: t(`settingsPage.ai.caps.${key}`),
    hint: t(`settingsPage.ai.caps.${key}Hint`),
  })),
);

function selectPreset(value: string | number): void {
  const id = String(value);
  presetId.value = id;
  const preset = AI_PROVIDER_PRESETS.find((item) => item.id === id);
  if (!preset) return;
  draft.value.provider.protocol = preset.protocol;
  draft.value.provider.baseUrl = preset.baseUrl;
  draft.value.provider.model = preset.model;
  ollamaModels.value = [];
}

function refreshProviderInputs(): void {
  maxTokensInput.value =
    typeof draft.value.provider.maxTokens === "number" && draft.value.provider.maxTokens > 0
      ? String(draft.value.provider.maxTokens)
      : "";
}

function commitProviderToActiveProfile(): void {
  const activeId = draft.value.activeProfileId;
  const raw = maxTokensInput.value.trim();
  const parsed = raw ? Number(raw) : 0;
  const maxTokens = raw && Number.isFinite(parsed) && parsed > 0 ? Math.round(parsed) : null;
  const provider = { ...draft.value.provider, maxTokens };
  draft.value.profiles = draft.value.profiles.map((profile) =>
    profile.id === activeId ? { ...profile, provider: { ...provider } } : profile,
  );
  draft.value.provider = provider;
}

function selectProfile(value: string | number): void {
  const id = String(value);
  if (!id || id === draft.value.activeProfileId) return;
  commitProviderToActiveProfile();
  const target = draft.value.profiles.find((profile) => profile.id === id);
  if (!target) return;
  draft.value.activeProfileId = target.id;
  draft.value.provider = { ...target.provider };
  presetId.value = "";
  apiKeyInput.value = "";
  ollamaModels.value = [];
  refreshProviderInputs();
}

function addProfile(): void {
  if (draft.value.profiles.length >= 20) return;
  commitProviderToActiveProfile();
  let index = draft.value.profiles.length + 1;
  let id = `profile-${Date.now().toString(36)}`;
  while (draft.value.profiles.some((profile) => profile.id === id)) {
    id = `profile-${Date.now().toString(36)}-${index}`;
    index += 1;
  }
  const provider = { ...DEFAULT_AI_PROVIDER };
  const profile: AiProviderProfile = {
    id,
    name: t("settingsPage.ai.profileNewName", { index }),
    provider,
  };
  draft.value.profiles = [...draft.value.profiles, profile];
  draft.value.activeProfileId = id;
  draft.value.provider = { ...provider };
  presetId.value = "";
  apiKeyInput.value = "";
  ollamaModels.value = [];
  refreshProviderInputs();
}

function removeProfile(): void {
  removeProfileOpen.value = false;
  if (draft.value.profiles.length <= 1) return;
  const remaining = draft.value.profiles.filter(
    (profile) => profile.id !== draft.value.activeProfileId,
  );
  if (!remaining.length) return;
  draft.value.profiles = remaining;
  draft.value.activeProfileId = remaining[0].id;
  draft.value.provider = { ...remaining[0].provider };
  presetId.value = "";
  apiKeyInput.value = "";
  ollamaModels.value = [];
  refreshProviderInputs();
}

function syncDraftFromStore(): void {
  draft.value = normalizeAiConfig(ai.config);
  const active = draft.value.profiles.find((profile) => profile.id === draft.value.activeProfileId);
  if (active) draft.value.provider = { ...active.provider };
  mcpHttpPortInput.value = String(draft.value.mcpHttpPort);
  ollamaModels.value = [];
  refreshProviderInputs();
}

async function pickSkillsDir(): Promise<void> {
  try {
    const path = await ipc.pickDirectory();
    if (path) draft.value.skillsDir = path;
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.skillsPickFailed"), { description: formatAiError(error) });
  }
}

async function testAiConnection(): Promise<void> {
  if (testing.value) return;
  testing.value = true;
  try {
    commitProviderToActiveProfile();
    const result = await ai.testConnection(draft.value.provider, draft.value.activeProfileId);
    toast.success(t("settingsPage.ai.testOk"), { description: result });
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.testFailed"), { description: formatAiError(error) });
  } finally {
    testing.value = false;
  }
}

async function saveAiConfig(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  try {
    commitProviderToActiveProfile();
    const rawPort = mcpHttpPortInput.value.trim();
    const parsedPort = rawPort ? Number(rawPort) : NaN;
    if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
      toast.error(t("settingsPage.ai.saveFailed"), {
        description: t("settingsPage.ai.mcpHttpInvalidPort"),
      });
      return;
    }
    draft.value.mcpHttpPort = parsedPort;
    const next = normalizeAiConfig(draft.value);
    const rawMaxTokens = maxTokensInput.value.trim();
    let maxTokens: number | null = null;
    if (rawMaxTokens) {
      const parsed = Number(rawMaxTokens);
      if (!Number.isFinite(parsed) || parsed <= 0) {
        toast.error(t("settingsPage.ai.saveFailed"), {
          description: t("settingsPage.ai.maxTokens"),
        });
        return;
      }
      maxTokens = Math.round(parsed);
    }
    const activeId = next.activeProfileId;
    next.profiles = next.profiles.map((profile) =>
      profile.id === activeId
        ? { ...profile, provider: { ...profile.provider, maxTokens } }
        : profile,
    );
    next.provider = {
      ...(next.profiles.find((profile) => profile.id === activeId)?.provider ?? next.provider),
    };
    await ai.saveConfig(next);
    if (apiKeyInput.value.trim()) {
      await ai.saveApiKey(apiKeyInput.value, activeId);
      apiKeyInput.value = "";
    }
    syncDraftFromStore();
    toast.success(t("settingsPage.ai.saved"));
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.saveFailed"), { description: formatAiError(error) });
  } finally {
    saving.value = false;
  }
}

async function confirmClearApiKey(): Promise<void> {
  clearKeyOpen.value = false;
  try {
    await ai.clearApiKey(draft.value.activeProfileId);
    toast.success(t("settingsPage.ai.apiKeyCleared"));
  } catch (error: unknown) {
    toast.error(t("settingsPage.ai.saveFailed"), { description: formatAiError(error) });
  }
}

onMounted(async () => {
  await ai.refreshConfig();
  syncDraftFromStore();
  await ai.refreshMcpHttpStatus();
});
</script>

<template>
  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <div class="flex items-start justify-between gap-4">
      <div>
        <div class="flex items-center gap-2">
          <Bot class="size-4 text-signal" />
          <h2 class="text-[13px] font-semibold">{{ t("settingsPage.ai.title") }}</h2>
        </div>
        <p class="mt-1 text-[11px] text-muted-foreground">{{ t("settingsPage.ai.description") }}</p>
      </div>
      <Switch
        :model-value="draft.enabled"
        @update:model-value="(checked) => (draft.enabled = Boolean(checked))"
      />
    </div>
    <p class="mt-2 text-[11px] text-muted-foreground">{{ t("settingsPage.ai.enabledHint") }}</p>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.provider") }}</h3>
    <p class="mt-1 text-[11px] text-muted-foreground">{{ t("settingsPage.ai.serverUrlHint") }}</p>
    <div class="mt-4 grid gap-3 border-t border-hairline pt-4">
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-start gap-3">
        <label class="pt-1.5 text-[12px] text-muted-foreground" for="ai-profile-select">
          {{ t("settingsPage.ai.profile") }}
        </label>
        <div class="space-y-1.5">
          <div class="flex flex-wrap gap-2">
            <FormSelect
              class="min-w-[180px] flex-1"
              :model-value="draft.activeProfileId"
              :options="profileOptions"
              @update:model-value="selectProfile"
            />
            <Button
              variant="outline"
              size="sm"
              class="h-9 shrink-0 gap-1 px-2.5 text-[11px]"
              @click="addProfile"
            >
              <Plus class="size-3.5" />
              {{ t("settingsPage.ai.profileAdd") }}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              class="h-9 shrink-0 gap-1 px-2 text-[11px] text-muted-foreground"
              :disabled="draft.profiles.length <= 1"
              @click="removeProfileOpen = true"
            >
              <Trash2 class="size-3.5" />
              {{ t("settingsPage.ai.profileRemove") }}
            </Button>
          </div>
          <div class="flex flex-wrap items-center gap-2 text-[11px]">
            <span
              class="rounded-full border px-2 py-0.5"
              :class="
                draft.activeProfileId === ai.config.activeProfileId
                  ? 'border-signal/25 bg-signal/10 text-signal'
                  : 'border-hairline bg-well text-muted-foreground'
              "
            >
              {{
                draft.activeProfileId === ai.config.activeProfileId
                  ? t("settingsPage.ai.profileActive")
                  : t("settingsPage.ai.profileInactive")
              }}
            </span>
            <span class="text-muted-foreground">{{ t("settingsPage.ai.profileHint") }}</span>
          </div>
        </div>
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-profile-name">
          {{ t("settingsPage.ai.profileName") }}
        </label>
        <Input
          id="ai-profile-name"
          v-model="profileName"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
          :placeholder="t('settingsPage.ai.profileNamePlaceholder')"
          autocomplete="off"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-provider-preset">
          {{ t("settingsPage.ai.providerPreset") }}
        </label>
        <FormSelect
          :model-value="presetId"
          :options="presetOptions"
          @update:model-value="selectPreset"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-protocol">
          {{ t("settingsPage.ai.protocol") }}
        </label>
        <FormSelect
          :model-value="draft.provider.protocol"
          :options="protocolOptions"
          @update:model-value="selectProtocol"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-base-url">
          {{ t("settingsPage.ai.baseUrl") }}
        </label>
        <Input
          id="ai-base-url"
          v-model="draft.provider.baseUrl"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
          :placeholder="isOllama ? 'http://127.0.0.1:11434' : 'https://api.deepseek.com'"
          autocomplete="off"
          spellcheck="false"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-model">
          {{ t("settingsPage.ai.model") }}
        </label>
        <Input
          id="ai-model"
          v-model="draft.provider.model"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
          :placeholder="isOllama ? 'qwen3.5:4b' : 'deepseek-chat'"
          autocomplete="off"
          spellcheck="false"
        />
      </div>
      <div v-if="isOllama" class="grid grid-cols-[150px_minmax(0,1fr)] items-start gap-3">
        <span class="pt-1.5 text-[12px] text-muted-foreground">
          {{ t("settingsPage.ai.ollamaLocalModels") }}
        </span>
        <div class="space-y-1.5">
          <div class="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              class="h-8 shrink-0 gap-1.5 px-2.5 text-[11px]"
              :disabled="loadingOllamaModels || pullingModel"
              @click="loadOllamaModels()"
            >
              <RefreshCw class="size-3.5" :class="{ 'animate-spin': loadingOllamaModels }" />
              {{
                loadingOllamaModels
                  ? t("settingsPage.ai.ollamaLoading")
                  : t("settingsPage.ai.ollamaLoadModels")
              }}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              class="h-8 shrink-0 gap-1.5 px-2.5 text-[11px] text-muted-foreground"
              :disabled="loadingOllamaModels || pullingModel || !draft.provider.model.trim()"
              @click="pullOllamaModel"
            >
              <Download class="size-3.5" />
              {{
                pullingModel ? t("settingsPage.ai.ollamaPulling") : t("settingsPage.ai.ollamaPull")
              }}
            </Button>
            <div v-if="ollamaModels.length" class="min-w-[200px] max-w-[360px] flex-1">
              <FormSelect
                :model-value="draft.provider.model"
                :options="ollamaModelOptions"
                @update:model-value="(value) => (draft.provider.model = String(value))"
              />
            </div>
          </div>
          <p class="text-[11px] text-muted-foreground">
            {{ t("settingsPage.ai.ollamaModelsHint") }}
          </p>
        </div>
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-start gap-3">
        <label class="pt-2 text-[12px] text-muted-foreground" for="ai-api-key">
          {{ t("settingsPage.ai.apiKey") }}
        </label>
        <div class="space-y-1.5">
          <div class="flex gap-2">
            <Input
              id="ai-api-key"
              v-model="apiKeyInput"
              type="password"
              class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
              :placeholder="t('settingsPage.ai.apiKeyPlaceholder')"
              autocomplete="new-password"
            />
            <Button
              v-if="apiKeyConfigured"
              variant="ghost"
              size="sm"
              class="h-9 shrink-0 gap-1 px-2 text-[11px] text-muted-foreground"
              @click="clearKeyOpen = true"
            >
              <Trash2 class="size-3.5" />
              {{ t("settingsPage.ai.apiKeyClear") }}
            </Button>
          </div>
          <div class="flex flex-wrap items-center gap-2 text-[11px]">
            <span
              class="rounded-full border px-2 py-0.5"
              :class="
                apiKeyConfigured || isOllama
                  ? 'border-signal/25 bg-signal/10 text-signal'
                  : 'border-warn/25 bg-warn/10 text-warn'
              "
            >
              {{
                isOllama && !apiKeyConfigured
                  ? t("settingsPage.ai.ollamaNoApiKey")
                  : apiKeyConfigured
                    ? t("settingsPage.ai.apiKeyConfigured")
                    : t("settingsPage.ai.apiKeyMissing")
              }}
            </span>
            <span class="text-muted-foreground">
              {{
                isOllama ? t("settingsPage.ai.ollamaApiKeyHint") : t("settingsPage.ai.apiKeyHint")
              }}
            </span>
          </div>
        </div>
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-timeout">
          {{ t("settingsPage.ai.timeoutMs") }}
        </label>
        <Input
          id="ai-timeout"
          v-model.number="draft.provider.timeoutMs"
          type="number"
          min="10000"
          max="600000"
          step="1000"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-max-tokens">
          {{ t("settingsPage.ai.maxTokens") }}
        </label>
        <Input
          id="ai-max-tokens"
          v-model="maxTokensInput"
          type="number"
          min="1"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
          placeholder="16384"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-max-steps">
          {{ t("settingsPage.ai.maxSteps") }}
        </label>
        <Input
          id="ai-max-steps"
          v-model.number="draft.maxSteps"
          type="number"
          min="1"
          max="100"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
        />
      </div>
    </div>
    <p class="mt-2 text-[11px] text-muted-foreground">{{ t("settingsPage.ai.baseUrlHint") }}</p>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.skillsTitle") }}</h3>
    <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
      {{ t("settingsPage.ai.skillsHint") }}
    </p>
    <div class="mt-3 space-y-3 border-t border-hairline pt-3">
      <div class="flex items-center justify-between gap-4">
        <div>
          <p class="text-[12px] font-medium">{{ t("settingsPage.ai.skillsFromCwd") }}</p>
          <p class="mt-0.5 text-[11px] text-muted-foreground">
            {{ t("settingsPage.ai.skillsFromCwdHint") }}
          </p>
        </div>
        <Switch
          :model-value="draft.skillsFromCwd"
          @update:model-value="(checked) => (draft.skillsFromCwd = Boolean(checked))"
        />
      </div>
      <div class="space-y-1.5">
        <label class="text-[12px] font-medium" for="ai-skills-dir">
          {{ t("settingsPage.ai.skillsDir") }}
        </label>
        <div class="flex gap-2">
          <Input
            id="ai-skills-dir"
            v-model="draft.skillsDir"
            class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
            :placeholder="t('settingsPage.ai.skillsDirPlaceholder')"
            autocomplete="off"
            spellcheck="false"
          />
          <Button
            variant="outline"
            size="sm"
            class="h-9 shrink-0 gap-1.5 px-3 text-[12px]"
            @click="pickSkillsDir"
          >
            <FolderOpen class="size-3.5" />
            {{ t("settingsPage.ai.skillsPickDir") }}
          </Button>
        </div>
        <p class="text-[11px] text-muted-foreground">{{ t("settingsPage.ai.skillsDirHint") }}</p>
      </div>
    </div>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.compactTitle") }}</h3>
    <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
      {{ t("settingsPage.ai.compactHint") }}
    </p>
    <div class="mt-3 space-y-3 border-t border-hairline pt-3">
      <div class="flex items-center justify-between gap-4">
        <div>
          <p class="text-[12px] font-medium">{{ t("settingsPage.ai.autoCompact") }}</p>
          <p class="mt-0.5 text-[11px] text-muted-foreground">
            {{ t("settingsPage.ai.autoCompactHint") }}
          </p>
        </div>
        <Switch
          :model-value="draft.autoCompact"
          @update:model-value="(checked) => (draft.autoCompact = Boolean(checked))"
        />
      </div>
      <div class="grid grid-cols-[150px_minmax(0,1fr)] items-center gap-3">
        <label class="text-[12px] text-muted-foreground" for="ai-compact-chars">
          {{ t("settingsPage.ai.autoCompactChars") }}
        </label>
        <Input
          id="ai-compact-chars"
          v-model.number="draft.autoCompactChars"
          type="number"
          min="10000"
          max="2000000"
          step="10000"
          class="h-9 rounded-md border-hairline-strong bg-well text-[12px]"
        />
      </div>
      <p class="text-[11px] text-muted-foreground">{{ t("settingsPage.ai.compactCharsHint") }}</p>
    </div>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.autonomy") }}</h3>
    <div class="mt-3 grid gap-2 sm:grid-cols-2">
      <button
        type="button"
        class="rounded-lg border p-3 text-left transition-colors"
        :class="
          draft.autonomy === 'confirm'
            ? 'border-signal/40 bg-signal/10'
            : 'border-hairline hover:bg-overlay-2'
        "
        :aria-pressed="draft.autonomy === 'confirm'"
        @click="draft.autonomy = 'confirm'"
      >
        <p class="flex items-center gap-1.5 text-[12px] font-medium">
          <CheckCircle2
            class="size-3.5"
            :class="draft.autonomy === 'confirm' ? 'text-signal' : 'text-muted-foreground'"
          />
          {{ t("settingsPage.ai.autonomyConfirm") }}
        </p>
        <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
          {{ t("settingsPage.ai.autonomyConfirmHint") }}
        </p>
      </button>
      <button
        type="button"
        class="rounded-lg border p-3 text-left transition-colors"
        :class="
          draft.autonomy === 'full'
            ? 'border-warn/50 bg-warn/10'
            : 'border-hairline hover:bg-overlay-2'
        "
        :aria-pressed="draft.autonomy === 'full'"
        @click="draft.autonomy = 'full'"
      >
        <p class="flex items-center gap-1.5 text-[12px] font-medium">
          <PlugZap
            class="size-3.5"
            :class="draft.autonomy === 'full' ? 'text-warn' : 'text-muted-foreground'"
          />
          {{ t("settingsPage.ai.autonomyFull") }}
        </p>
        <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
          {{ t("settingsPage.ai.autonomyFullHint") }}
        </p>
      </button>
    </div>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.capabilitiesTitle") }}</h3>
    <p class="mt-1 text-[11px] text-muted-foreground">
      {{ t("settingsPage.ai.capabilitiesHint") }}
    </p>
    <div class="mt-3 divide-y divide-hairline border-t border-hairline">
      <div
        v-for="item in capabilityItems"
        :key="item.key"
        class="flex items-center justify-between gap-4 py-2.5"
      >
        <div class="min-w-0">
          <p class="text-[12px] font-medium">{{ item.title }}</p>
          <p class="mt-0.5 text-[11px] leading-relaxed text-muted-foreground">{{ item.hint }}</p>
        </div>
        <Switch
          :model-value="draft.capabilities[item.key]"
          @update:model-value="(checked) => (draft.capabilities[item.key] = Boolean(checked))"
        />
      </div>
    </div>
  </section>

  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <div class="flex items-center justify-between gap-4">
      <div>
        <h3 class="text-[13px] font-semibold">{{ t("settingsPage.ai.mcpTitle") }}</h3>
        <p class="mt-1 text-[11px] leading-relaxed text-muted-foreground">
          {{ t("settingsPage.ai.mcpEnabledHint") }}
        </p>
      </div>
      <Switch
        :model-value="draft.mcpEnabled"
        @update:model-value="(checked) => (draft.mcpEnabled = Boolean(checked))"
      />
    </div>
    <p class="mt-2 text-[11px] leading-relaxed text-muted-foreground">
      {{ t("settingsPage.ai.mcpEnabled") }}
    </p>
    <pre
      class="mt-2 overflow-x-auto rounded-lg border border-hairline bg-well px-3 py-2 text-[11px] text-muted-foreground"
      >{{ t("settingsPage.ai.mcpUsage") }}</pre>

    <div class="mt-4 flex items-center justify-between gap-4 border-t border-hairline pt-4">
      <div class="min-w-0">
        <p class="text-[12px] font-medium">{{ t("settingsPage.ai.mcpHttpEnabled") }}</p>
        <p class="mt-0.5 text-[11px] leading-relaxed text-muted-foreground">
          {{ t("settingsPage.ai.mcpHttpEnabledHint") }}
        </p>
      </div>
      <Switch
        :model-value="draft.mcpHttpEnabled"
        @update:model-value="(checked) => (draft.mcpHttpEnabled = Boolean(checked))"
      />
    </div>
    <div class="mt-3 flex flex-wrap items-end gap-3">
      <div class="w-40">
        <label for="ai-mcp-http-port" class="text-[11px] text-muted-foreground">
          {{ t("settingsPage.ai.mcpHttpPort") }}
        </label>
        <Input
          id="ai-mcp-http-port"
          v-model="mcpHttpPortInput"
          type="number"
          min="1"
          max="65535"
          step="1"
          class="mt-1 h-9 rounded-md border-hairline-strong bg-well text-[12px]"
          autocomplete="off"
        />
      </div>
      <div class="min-w-0 flex-1 pb-1 text-[11px] leading-relaxed text-muted-foreground">
        <template v-if="mcpHttpStatus.running">
          <span class="text-signal">{{ t("settingsPage.ai.mcpHttpRunning") }}</span>
          <span class="ml-1 break-all">{{ mcpHttpStatus.urls.join("  ") }}</span>
        </template>
        <template v-else-if="mcpHttpStatus.error">
          <span class="text-error">{{ mcpHttpStatus.error }}</span>
        </template>
        <template v-else>
          {{ t("settingsPage.ai.mcpHttpStopped") }}
        </template>
      </div>
    </div>
    <p class="mt-2 text-[11px] leading-relaxed text-muted-foreground">
      {{ t("settingsPage.ai.mcpHttpUsage") }}
    </p>
  </section>

  <div class="flex flex-wrap items-center gap-2 pb-4">
    <Button size="sm" class="h-9 gap-1.5 px-4 text-[12px]" :disabled="saving" @click="saveAiConfig">
      <Save class="size-3.5" />
      {{ saving ? t("settingsPage.ai.saving") : t("settingsPage.ai.save") }}
    </Button>
    <Button
      variant="outline"
      size="sm"
      class="h-9 gap-1.5 px-4 text-[12px]"
      :disabled="testing"
      @click="testAiConnection"
    >
      <PlugZap class="size-3.5" />
      {{ testing ? t("settingsPage.ai.testing") : t("settingsPage.ai.test") }}
    </Button>
    <span v-if="configError" class="text-[11px] text-error">
      {{ t("settingsPage.ai.loadFailed") }}: {{ configError }}
    </span>
  </div>

  <AlertDialog
    :open="removeProfileOpen"
    @update:open="(open) => (removeProfileOpen = Boolean(open))"
  >
    <AlertDialogContent
      class="border-glass-border bg-[color:var(--glass-strong)] backdrop-blur-2xl"
    >
      <AlertDialogHeader>
        <AlertDialogTitle>{{ t("settingsPage.ai.profileRemove") }}</AlertDialogTitle>
        <AlertDialogDescription>{{
          t("settingsPage.ai.profileRemoveConfirm")
        }}</AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <AlertDialogCancel>{{ t("common.cancel") }}</AlertDialogCancel>
        <Button class="gap-1.5" @click="removeProfile">
          {{ t("settingsPage.ai.profileRemove") }}
        </Button>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>

  <AlertDialog :open="clearKeyOpen" @update:open="(open) => (clearKeyOpen = Boolean(open))">
    <AlertDialogContent
      class="border-glass-border bg-[color:var(--glass-strong)] backdrop-blur-2xl"
    >
      <AlertDialogHeader>
        <AlertDialogTitle>{{ t("settingsPage.ai.apiKeyClear") }}</AlertDialogTitle>
        <AlertDialogDescription>{{
          t("settingsPage.ai.apiKeyClearConfirm")
        }}</AlertDialogDescription>
      </AlertDialogHeader>
      <AlertDialogFooter>
        <AlertDialogCancel>{{ t("common.cancel") }}</AlertDialogCancel>
        <Button class="gap-1.5" @click="confirmClearApiKey">
          {{ t("settingsPage.ai.apiKeyClear") }}
        </Button>
      </AlertDialogFooter>
    </AlertDialogContent>
  </AlertDialog>
</template>
