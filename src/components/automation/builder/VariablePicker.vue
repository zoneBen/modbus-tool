<script setup lang="ts">
import { Braces, Search, X } from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  BUILTIN_VARIABLES,
  VARIABLE_GROUP_ORDER,
  variableToken,
  type BuiltinVariable,
  type VariableMode,
  type VariableGroup,
} from "@/lib/automation-variables";

const props = withDefaults(
  defineProps<{
    mode?: VariableMode;
    delims?: string;
  }>(),
  { mode: "template", delims: "dollar" },
);

const { t } = useI18n();
const open = ref(false);
const query = ref("");
const buttonRef = ref<HTMLButtonElement | null>(null);
const searchRef = ref<HTMLInputElement | null>(null);
const panelStyle = reactive({ top: "0px", left: "0px" });
let lastEditable: HTMLInputElement | HTMLTextAreaElement | null = null;

const excludedInputTypes = new Set([
  "checkbox",
  "radio",
  "button",
  "submit",
  "reset",
  "file",
  "range",
  "color",
  "hidden",
]);

function isEditable(target: EventTarget | null): target is HTMLInputElement | HTMLTextAreaElement {
  if (target instanceof HTMLTextAreaElement) return !target.readOnly && !target.disabled;
  if (target instanceof HTMLInputElement) {
    return !excludedInputTypes.has(target.type) && !target.readOnly && !target.disabled;
  }
  return false;
}

function onFocusIn(event: FocusEvent): void {
  const target = event.target;
  if (target instanceof Element && target.closest("[data-variable-picker]")) return;
  if (isEditable(target)) lastEditable = target;
}

onMounted(() => {
  if (isEditable(document.activeElement)) lastEditable = document.activeElement;
  document.addEventListener("focusin", onFocusIn);
});

onBeforeUnmount(() => {
  document.removeEventListener("focusin", onFocusIn);
});

function findNearbyEditable(): HTMLInputElement | HTMLTextAreaElement | null {
  let node = buttonRef.value?.parentElement ?? null;
  for (let depth = 0; node && depth < 4; depth += 1) {
    const candidates = node.querySelectorAll("input, textarea");
    for (const candidate of candidates) {
      if (isEditable(candidate)) return candidate;
    }
    node = node.parentElement;
  }
  return null;
}

function resolveTarget(): HTMLInputElement | HTMLTextAreaElement | null {
  const active = document.activeElement;
  if (
    isEditable(active) &&
    !(active instanceof Element && active.closest("[data-variable-picker]"))
  ) {
    lastEditable = active;
  }
  if (
    (!lastEditable || !lastEditable.isConnected) &&
    isEditable(document.activeElement) &&
    !(
      document.activeElement instanceof Element &&
      document.activeElement.closest("[data-variable-picker]")
    )
  ) {
    lastEditable = document.activeElement;
  }
  return lastEditable && lastEditable.isConnected ? lastEditable : findNearbyEditable();
}

function toggle(): void {
  if (open.value) {
    open.value = false;
    return;
  }
  resolveTarget();
  query.value = "";
  const rect = buttonRef.value?.getBoundingClientRect();
  if (rect) {
    const width = 336;
    const height = 430;
    let left = rect.right - width;
    left = Math.min(Math.max(8, left), Math.max(8, window.innerWidth - width - 8));
    let top = rect.bottom + 4;
    if (top + height > window.innerHeight && rect.top - height - 4 > 8) {
      top = rect.top - height - 4;
    }
    panelStyle.left = `${left}px`;
    panelStyle.top = `${Math.max(8, top)}px`;
  }
  open.value = true;
  void nextTick(() => searchRef.value?.focus());
}

function close(): void {
  open.value = false;
}

const groups = computed(() => {
  const needle = query.value.trim().toLowerCase();
  const filtered = BUILTIN_VARIABLES.filter((variable) => {
    if (!needle) return true;
    const description = t(variable.descKey).toLowerCase();
    const groupLabel = t(`automation.builder.variables.groups.${variable.group}`).toLowerCase();
    return (
      variable.key.toLowerCase().includes(needle) ||
      description.includes(needle) ||
      groupLabel.includes(needle)
    );
  });
  return VARIABLE_GROUP_ORDER.map((group) => ({
    group,
    items: filtered.filter((variable) => variable.group === group),
  })).filter((entry) => entry.items.length > 0);
});

function insert(variable: BuiltinVariable): void {
  const target = resolveTarget();
  if (target) {
    const token = variableToken(variable.key, props.mode, props.delims);
    const start = target.selectionStart ?? target.value.length;
    const end = target.selectionEnd ?? start;
    target.value = target.value.slice(0, start) + token + target.value.slice(end);
    target.dispatchEvent(new Event("input", { bubbles: true }));
    const caret = start + token.length;
    void nextTick(() => {
      target.focus();
      target.setSelectionRange(caret, caret);
    });
  }
  close();
}

function groupLabel(group: VariableGroup): string {
  return t(`automation.builder.variables.groups.${group}`);
}
</script>

<template>
  <span class="inline-flex shrink-0" data-variable-picker>
    <button
      ref="buttonRef"
      type="button"
      class="inline-flex h-5 items-center gap-0.5 rounded border border-hairline bg-well px-1.5 text-[9px] text-muted-foreground transition-colors hover:border-signal/40 hover:text-signal"
      :title="t('automation.builder.variables.title')"
      @mousedown.stop.prevent
      @click.stop="toggle"
    >
      <Braces class="size-2.5" />
      {{ t("automation.builder.variables.button") }}
    </button>
    <Teleport to="body">
      <div v-if="open" class="fixed inset-0 z-[95]" data-variable-picker @mousedown.prevent="close">
        <div
          class="fixed z-[101] flex max-h-[430px] w-[340px] flex-col overflow-hidden rounded-xl border border-hairline-strong bg-popover text-popover-foreground shadow-2xl shadow-black/30 ring-1 ring-black/5"
          :style="panelStyle"
          @mousedown.stop
          @click.stop
        >
          <header
            class="flex shrink-0 items-center justify-between gap-2 border-b border-hairline px-3 py-2"
          >
            <div class="min-w-0">
              <p class="text-[11px] font-semibold">{{ t("automation.builder.variables.title") }}</p>
              <p class="truncate text-[9.5px] text-muted-foreground">
                {{ t("automation.builder.variables.hint") }}
              </p>
            </div>
            <button
              type="button"
              class="rounded p-1 text-muted-foreground hover:bg-overlay-3 hover:text-foreground"
              @click="close"
            >
              <X class="size-3.5" />
            </button>
          </header>
          <div class="shrink-0 border-b border-hairline px-3 py-2">
            <div class="flex items-center gap-1.5 rounded-md border border-hairline bg-well px-2">
              <Search class="size-3 shrink-0 text-muted-foreground" />
              <input
                ref="searchRef"
                v-model="query"
                class="h-7 min-w-0 flex-1 bg-transparent text-[11px] outline-none"
                :placeholder="t('automation.builder.variables.search')"
              />
            </div>
          </div>
          <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto px-2 py-1.5">
            <p
              v-if="!groups.length"
              class="px-1 py-6 text-center text-[10.5px] text-muted-foreground"
            >
              {{ t("automation.builder.variables.empty") }}
            </p>
            <section v-for="entry in groups" :key="entry.group" class="mb-1.5">
              <p
                class="px-1 py-1 text-[9.5px] font-medium uppercase tracking-wide text-muted-foreground/80"
              >
                {{ groupLabel(entry.group) }}
              </p>
              <button
                v-for="variable in entry.items"
                :key="variable.key"
                type="button"
                class="flex w-full items-start gap-2 rounded-md px-1.5 py-1 text-left transition-colors hover:bg-overlay-3"
                @mousedown.prevent
                @click="insert(variable)"
              >
                <code
                  class="numeric shrink-0 rounded bg-signal/10 px-1 py-0.5 text-[9.5px] text-signal"
                >
                  {{ variable.key }}
                </code>
                <span class="min-w-0 flex-1 text-[10px] leading-snug text-muted-foreground">
                  {{ t(variable.descKey) }}
                </span>
              </button>
            </section>
          </div>
        </div>
      </div>
    </Teleport>
  </span>
</template>
