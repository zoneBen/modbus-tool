<script setup lang="ts">
import {
  CaseSensitive,
  ChevronDown,
  ChevronUp,
  Regex,
  Replace,
  Search,
  WandSparkles,
  X,
} from "@lucide/vue";
import { computed, nextTick, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import {
  beautifyText,
  canBeautify,
  detectLanguage,
  EDITOR_LANGUAGES,
  findMatches,
  highlightCode,
  replaceAllMatches,
  replaceMatchAt,
  type EditorLanguage,
  type FindOptions,
} from "@/lib/text-editor";

const props = withDefaults(
  defineProps<{
    modelValue: string;
    fileName?: string | null;
    language?: EditorLanguage | "auto";
    readonly?: boolean;
    placeholder?: string;
    showToolbar?: boolean;
    indent?: 2 | 4;
  }>(),
  {
    fileName: null,
    language: "auto",
    readonly: false,
    placeholder: "",
    showToolbar: true,
    indent: 2,
  },
);

const emit = defineEmits<{
  (event: "update:modelValue", value: string): void;
}>();

const { t } = useI18n();
const textareaEl = ref<HTMLTextAreaElement | null>(null);
const preEl = ref<HTMLPreElement | null>(null);
const findInputEl = ref<HTMLInputElement | null>(null);
const replaceInputEl = ref<HTMLInputElement | null>(null);

const languageChoice = ref<EditorLanguage | "auto">(props.language);
const detectedLanguage = ref<EditorLanguage>(
  props.language === "auto" ? detectLanguage(props.fileName, props.modelValue) : props.language,
);
const findOpen = ref(false);
const replaceMode = ref(false);
const findQuery = ref("");
const replaceQuery = ref("");
const useRegex = ref(false);
const caseSensitive = ref(false);
const matchIndex = ref(0);
const formatting = ref(false);

const resolvedLanguage = computed<EditorLanguage>(() =>
  languageChoice.value === "auto" ? detectedLanguage.value : languageChoice.value,
);
const languageOptions = computed(() => [
  { value: "auto" as const, label: t("editor.autoLanguage") },
  ...EDITOR_LANGUAGES.map((option) => ({ value: option.value, label: option.label })),
]);
const highlighted = computed(() => highlightCode(props.modelValue, resolvedLanguage.value));
const canFormat = computed(() => canBeautify(resolvedLanguage.value));
const findOptions = computed<FindOptions>(() => ({
  regex: useRegex.value,
  caseSensitive: caseSensitive.value,
}));
const findResult = computed(() =>
  findQuery.value
    ? findMatches(props.modelValue, findQuery.value, findOptions.value)
    : { matches: [], error: null },
);
const matches = computed(() => findResult.value.matches);
const matchLabel = computed(() => {
  if (!findQuery.value) return "";
  if (findResult.value.error) return "";
  if (!matches.value.length) return t("editor.noMatches");
  return `${Math.min(matchIndex.value + 1, matches.value.length)}/${matches.value.length}`;
});
const lineCount = computed(() => (props.modelValue ? props.modelValue.split("\n").length : 0));

watch(
  () => props.language,
  (value) => {
    languageChoice.value = value;
  },
);

watch(
  () => props.fileName,
  () => {
    if (languageChoice.value === "auto") {
      detectedLanguage.value = detectLanguage(props.fileName, props.modelValue);
    }
  },
);

// Re-sniff content the first time a file/paste provides text (extension-less files).
watch(
  () => props.modelValue,
  (value, previous) => {
    if (languageChoice.value !== "auto") return;
    if (!previous && value) {
      detectedLanguage.value = detectLanguage(props.fileName, value);
    }
  },
);

watch(matches, (list) => {
  if (!findOpen.value) return;
  if (!list.length) {
    matchIndex.value = 0;
    return;
  }
  if (matchIndex.value >= list.length) matchIndex.value = 0;
  void applySelection(matchIndex.value, false);
});

watch([findQuery, useRegex, caseSensitive], () => {
  matchIndex.value = 0;
  if (findOpen.value && matches.value.length) {
    void applySelection(0, false);
  }
});

function syncScroll(): void {
  if (!textareaEl.value || !preEl.value) return;
  preEl.value.scrollTop = textareaEl.value.scrollTop;
  preEl.value.scrollLeft = textareaEl.value.scrollLeft;
}

function onInput(event: Event): void {
  emit("update:modelValue", (event.target as HTMLTextAreaElement).value);
  syncScroll();
}

function scrollToOffset(offset: number): void {
  const area = textareaEl.value;
  if (!area) return;
  const before = props.modelValue.slice(0, offset);
  let line = 0;
  for (let index = 0; index < before.length; index += 1) {
    if (before.charCodeAt(index) === 10) line += 1;
  }
  const style = window.getComputedStyle(area);
  const lineHeight = Number.parseFloat(style.lineHeight) || 18.6;
  const padding = Number.parseFloat(style.paddingTop) || 12;
  const top = padding + line * lineHeight;
  if (top < area.scrollTop || top + lineHeight > area.scrollTop + area.clientHeight - 24) {
    area.scrollTop = Math.max(0, top - area.clientHeight / 3);
    syncScroll();
  }
}

async function applySelection(index: number, focus: boolean): Promise<void> {
  const list = matches.value;
  if (!list.length) return;
  const clamped = ((index % list.length) + list.length) % list.length;
  matchIndex.value = clamped;
  await nextTick();
  const area = textareaEl.value;
  const match = list[clamped];
  if (!area || !match) return;
  area.setSelectionRange(match.start, match.end);
  scrollToOffset(match.start);
  if (focus) area.focus();
}

function nextMatch(): void {
  if (!matches.value.length) return;
  void applySelection(matchIndex.value + 1, false);
}

function previousMatch(): void {
  if (!matches.value.length) return;
  void applySelection(matchIndex.value - 1, false);
}

function openFind(withReplace: boolean): void {
  replaceMode.value = withReplace;
  findOpen.value = true;
  const area = textareaEl.value;
  if (area && area.selectionStart !== area.selectionEnd) {
    const selected = props.modelValue.slice(area.selectionStart, area.selectionEnd);
    if (selected && !selected.includes("\n")) findQuery.value = selected;
  }
  void nextTick(() => {
    const target = withReplace ? replaceInputEl.value : findInputEl.value;
    target?.focus();
    target?.select();
  });
}

function closeFind(): void {
  findOpen.value = false;
  textareaEl.value?.focus();
}

function toggleFindOption(option: "regex" | "case"): void {
  if (option === "regex") useRegex.value = !useRegex.value;
  else caseSensitive.value = !caseSensitive.value;
}

function replaceCurrent(): void {
  if (!matches.value.length) return;
  const next = replaceMatchAt(
    props.modelValue,
    findQuery.value,
    findOptions.value,
    matchIndex.value,
    replaceQuery.value,
  );
  if (next === null) return;
  emit("update:modelValue", next);
  void nextTick(() => {
    if (matches.value.length) {
      void applySelection(Math.min(matchIndex.value, matches.value.length - 1), false);
    }
  });
}

function replaceEvery(): void {
  if (!matches.value.length) return;
  const count = matches.value.length;
  const next = replaceAllMatches(
    props.modelValue,
    findQuery.value,
    findOptions.value,
    replaceQuery.value,
  );
  emit("update:modelValue", next);
  toast.success(t("editor.replacedCount", { count }));
}

async function beautify(): Promise<void> {
  if (formatting.value || props.readonly) return;
  if (!canFormat.value) {
    toast.info(t("editor.unsupportedFormat"));
    return;
  }
  if (!props.modelValue.trim()) return;
  formatting.value = true;
  try {
    const formatted = await beautifyText(props.modelValue, resolvedLanguage.value, props.indent);
    emit("update:modelValue", formatted);
    toast.success(t("editor.beautified"));
  } catch (cause: unknown) {
    const detail = cause instanceof Error ? cause.message : String(cause);
    toast.error(t("editor.beautifyFailed"), { description: detail });
  } finally {
    formatting.value = false;
  }
}

function onKeydown(event: KeyboardEvent): void {
  const modifier = event.ctrlKey || event.metaKey;
  if (modifier && !event.shiftKey && event.code === "KeyF") {
    event.preventDefault();
    openFind(false);
    return;
  }
  if (modifier && !event.shiftKey && event.code === "KeyH") {
    event.preventDefault();
    openFind(true);
    return;
  }
  if (event.key === "Escape" && findOpen.value) {
    event.preventDefault();
    closeFind();
    return;
  }
  if (event.key === "Tab" && !event.shiftKey && !modifier && !event.altKey && !props.readonly) {
    event.preventDefault();
    const area = textareaEl.value;
    if (!area) return;
    const start = area.selectionStart;
    const end = area.selectionEnd;
    const next = props.modelValue.slice(0, start) + "  " + props.modelValue.slice(start);
    emit("update:modelValue", next);
    void nextTick(() => {
      area.setSelectionRange(start + 2, end + 2);
    });
  }
}

defineExpose({
  focus: () => textareaEl.value?.focus(),
  beautify,
  openFind,
});
</script>

<template>
  <div
    class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-xl border border-hairline bg-well"
  >
    <div
      v-if="showToolbar"
      class="flex flex-wrap items-center gap-1.5 border-b border-hairline px-2 py-1.5"
    >
      <div class="relative inline-flex items-center">
        <select
          v-model="languageChoice"
          :aria-label="t('editor.language')"
          class="numeric h-6 appearance-none rounded-lg border border-hairline bg-well pl-1.5 pr-5 text-[10px] text-muted-foreground outline-none transition-colors hover:text-foreground focus:border-signal/40"
        >
          <option
            v-for="option in languageOptions"
            :key="option.value"
            :value="option.value"
            class="bg-popover text-popover-foreground"
          >
            {{ option.label }}
          </option>
        </select>
        <ChevronDown class="pointer-events-none absolute right-1.5 size-3 text-muted-foreground" />
      </div>
      <Button
        variant="ghost"
        size="xs"
        class="text-[10.5px] text-muted-foreground"
        :disabled="!canFormat || formatting || readonly"
        :title="canFormat ? t('editor.beautifyHint') : t('editor.unsupportedFormat')"
        @click="beautify"
      >
        <WandSparkles class="size-3" />
        {{ formatting ? t("editor.beautifying") : t("editor.beautify") }}
      </Button>
      <span v-if="!canFormat" class="text-[9.5px] text-muted-foreground">
        {{ t("editor.unsupportedFormat") }}
      </span>
      <div class="ml-auto flex items-center gap-1">
        <Button
          variant="ghost"
          size="xs"
          class="text-[10.5px] text-muted-foreground"
          :class="findOpen && !replaceMode ? 'bg-overlay-1 text-foreground' : ''"
          @click="openFind(false)"
        >
          <Search class="size-3" />
          {{ t("editor.find") }}
        </Button>
        <Button
          variant="ghost"
          size="xs"
          class="text-[10.5px] text-muted-foreground"
          :class="findOpen && replaceMode ? 'bg-overlay-1 text-foreground' : ''"
          @click="openFind(true)"
        >
          <Replace class="size-3" />
          {{ t("editor.replace") }}
        </Button>
      </div>
    </div>

    <div
      v-if="findOpen"
      class="flex flex-wrap items-center gap-1.5 border-b border-hairline bg-well-soft px-2 py-1.5"
    >
      <div class="flex min-w-[180px] flex-1 items-center gap-1">
        <input
          ref="findInputEl"
          v-model="findQuery"
          spellcheck="false"
          :placeholder="t('editor.findPlaceholder')"
          class="numeric h-7 min-w-0 flex-1 rounded-lg border border-hairline-strong bg-well px-2 text-[11px] text-foreground outline-none focus:border-signal/50"
          @keydown.enter.exact.prevent="nextMatch"
          @keydown.enter.shift.prevent="previousMatch"
          @keydown.esc.prevent="closeFind"
        />
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7"
          :class="caseSensitive ? 'bg-rx/15 text-rx' : 'text-muted-foreground'"
          :title="t('editor.caseSensitive')"
          @click="toggleFindOption('case')"
        >
          <CaseSensitive class="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-7"
          :class="useRegex ? 'bg-rx/15 text-rx' : 'text-muted-foreground'"
          :title="t('editor.regex')"
          @click="toggleFindOption('regex')"
        >
          <Regex class="size-3.5" />
        </Button>
      </div>
      <span
        class="numeric min-w-[56px] text-center text-[10px]"
        :class="findResult.error ? 'text-error' : 'text-muted-foreground'"
        :title="findResult.error ?? ''"
      >
        {{ findResult.error ? t("editor.invalidRegex") : matchLabel }}
      </span>
      <Button
        variant="ghost"
        size="icon-xs"
        class="size-7 text-muted-foreground"
        :disabled="!matches.length"
        :title="t('editor.previous')"
        @click="previousMatch"
      >
        <ChevronUp class="size-3.5" />
      </Button>
      <Button
        variant="ghost"
        size="icon-xs"
        class="size-7 text-muted-foreground"
        :disabled="!matches.length"
        :title="t('editor.next')"
        @click="nextMatch"
      >
        <ChevronDown class="size-3.5" />
      </Button>
      <Button
        variant="ghost"
        size="icon-xs"
        class="size-7 text-muted-foreground"
        :title="t('editor.toggleReplace')"
        @click="replaceMode = !replaceMode"
      >
        <Replace class="size-3.5" />
      </Button>
      <Button
        variant="ghost"
        size="icon-xs"
        class="size-7 text-muted-foreground"
        :title="t('editor.close')"
        @click="closeFind"
      >
        <X class="size-3.5" />
      </Button>
      <div v-if="replaceMode" class="flex w-full min-w-0 items-center gap-1.5">
        <input
          ref="replaceInputEl"
          v-model="replaceQuery"
          spellcheck="false"
          :placeholder="t('editor.replacePlaceholder')"
          class="numeric h-7 min-w-0 flex-1 rounded-lg border border-hairline bg-well px-2 text-[11px] text-foreground outline-none focus:border-signal/50"
          @keydown.enter.prevent="replaceCurrent"
          @keydown.esc.prevent="closeFind"
        />
        <Button
          variant="outline"
          size="xs"
          class="h-7 shrink-0 border-hairline-strong bg-transparent text-[10.5px]"
          :disabled="!matches.length || readonly"
          @click="replaceCurrent"
        >
          {{ t("editor.replaceOne") }}
        </Button>
        <Button
          variant="outline"
          size="xs"
          class="h-7 shrink-0 border-hairline-strong bg-transparent text-[10.5px]"
          :disabled="!matches.length || readonly"
          @click="replaceEvery"
        >
          {{ t("editor.replaceAll") }}
        </Button>
      </div>
      <p v-if="findResult.error" class="w-full text-[10px] text-error">{{ findResult.error }}</p>
    </div>

    <div class="relative min-h-0 flex-1">
      <pre ref="preEl" aria-hidden="true" class="editor-layer editor-highlight"><code
        class="hljs"
        v-html="highlighted + '\n'"
      /></pre>
      <textarea
        ref="textareaEl"
        :value="modelValue"
        :readonly="readonly"
        :placeholder="placeholder"
        spellcheck="false"
        autocomplete="off"
        autocapitalize="off"
        wrap="off"
        class="editor-layer editor-input scrollbar-thin"
        @input="onInput"
        @scroll="syncScroll"
        @keydown="onKeydown"
      />
    </div>

    <div
      class="flex flex-wrap items-center gap-3 border-t border-hairline px-2.5 py-1 text-[9.5px] text-muted-foreground numeric"
    >
      <span>{{ resolvedLanguage }}</span>
      <span>{{ t("editor.lineCount", { count: lineCount }) }}</span>
      <span>{{ t("editor.charCount", { count: modelValue.length }) }}</span>
      <span v-if="readonly" class="text-warn">{{ t("editor.readonly") }}</span>
      <span class="ml-auto">{{ t("editor.shortcutHint") }}</span>
    </div>
  </div>
</template>

<style scoped>
.editor-layer {
  position: absolute;
  inset: 0;
  margin: 0;
  box-sizing: border-box;
  padding: 12px;
  font-family: var(--font-mono), ui-monospace, monospace;
  font-size: 12px;
  line-height: 1.55;
  letter-spacing: normal;
  white-space: pre;
  tab-size: 2;
  overflow-wrap: normal;
}

.editor-highlight {
  pointer-events: none;
  overflow: hidden;
  color: var(--foreground);
  background: transparent;
}

.editor-highlight code {
  display: block;
  font: inherit;
  background: transparent;
}

.editor-input {
  border: 0;
  outline: none;
  resize: none;
  background: transparent;
  color: transparent;
  -webkit-text-fill-color: transparent;
  caret-color: var(--foreground);
  overflow: auto;
}

.editor-input::selection {
  background: color-mix(in oklab, var(--rx) 35%, transparent);
  color: transparent;
}

.editor-input::placeholder {
  color: var(--muted-foreground);
  -webkit-text-fill-color: var(--muted-foreground);
}

.editor-highlight :deep(.hljs-comment),
.editor-highlight :deep(.hljs-quote) {
  color: var(--muted-foreground);
  font-style: italic;
}

.editor-highlight :deep(.hljs-keyword),
.editor-highlight :deep(.hljs-selector-tag),
.editor-highlight :deep(.hljs-literal),
.editor-highlight :deep(.hljs-built_in),
.editor-highlight :deep(.hljs-meta) {
  color: var(--sim);
}

.editor-highlight :deep(.hljs-string),
.editor-highlight :deep(.hljs-attr),
.editor-highlight :deep(.hljs-attribute),
.editor-highlight :deep(.hljs-regexp) {
  color: var(--signal);
}

.editor-highlight :deep(.hljs-number),
.editor-highlight :deep(.hljs-bullet),
.editor-highlight :deep(.hljs-symbol),
.editor-highlight :deep(.hljs-variable),
.editor-highlight :deep(.hljs-template-variable) {
  color: var(--warn);
}

.editor-highlight :deep(.hljs-title),
.editor-highlight :deep(.hljs-section),
.editor-highlight :deep(.hljs-function),
.editor-highlight :deep(.hljs-tag),
.editor-highlight :deep(.hljs-name),
.editor-highlight :deep(.hljs-selector-class),
.editor-highlight :deep(.hljs-selector-id) {
  color: var(--rx);
}
</style>
