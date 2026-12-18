<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { copyText } from "@/lib/clipboard";
import { renderMarkdown } from "@/lib/markdown";

const props = withDefaults(defineProps<{ source: string; compact?: boolean }>(), {
  compact: false,
});

const { t } = useI18n();
const html = computed(() => renderMarkdown(props.source ?? ""));

function onClick(event: MouseEvent): void {
  const target = event.target as HTMLElement | null;
  const anchor = target?.closest("a");
  if (!anchor) return;
  event.preventDefault();
  const href = anchor.getAttribute("href") ?? "";
  if (!href || href.startsWith("#")) return;
  void copyText(href).then((copied) => {
    if (copied) toast.success(t("ai.linkCopied"));
    else toast.error(t("ai.copyFailed"));
  });
}
</script>

<template>
  <!-- HTML is escaped by markdown-it (html: false) and link protocols are validated. -->
  <div class="md-body" :class="{ 'md-compact': compact }" @click="onClick" v-html="html" />
</template>

<style scoped>
.md-body {
  min-width: 0;
  color: var(--foreground);
  font-size: 12.5px;
  line-height: 1.68;
  overflow-wrap: anywhere;
  word-break: break-word;
}

.md-body :deep(> :first-child) {
  margin-top: 0;
}

.md-body :deep(> :last-child) {
  margin-bottom: 0;
}

.md-body :deep(p) {
  margin: 0.55em 0;
}

.md-body :deep(h1) {
  margin: 0.9em 0 0.45em;
  color: var(--foreground);
  font-size: 15px;
  font-weight: 650;
  letter-spacing: -0.015em;
  line-height: 1.35;
}

.md-body :deep(h2) {
  margin: 0.9em 0 0.42em;
  padding-bottom: 0.28em;
  border-bottom: 1px solid var(--hairline);
  color: var(--foreground);
  font-size: 13.5px;
  font-weight: 650;
  letter-spacing: -0.01em;
  line-height: 1.4;
}

.md-body :deep(h3) {
  margin: 0.78em 0 0.35em;
  color: var(--foreground);
  font-size: 12.8px;
  font-weight: 600;
  line-height: 1.45;
}

.md-body :deep(h4),
.md-body :deep(h5),
.md-body :deep(h6) {
  margin: 0.68em 0 0.3em;
  color: var(--muted-foreground);
  font-size: 12.2px;
  font-weight: 600;
  letter-spacing: 0.01em;
}

.md-body :deep(strong) {
  color: var(--foreground);
  font-weight: 650;
}

.md-body :deep(em) {
  color: var(--muted-foreground);
  font-style: italic;
}

.md-body :deep(a) {
  color: var(--signal);
  text-decoration: underline;
  text-decoration-color: color-mix(in srgb, var(--signal) 45%, transparent);
  text-underline-offset: 2px;
  cursor: pointer;
}

.md-body :deep(a:hover) {
  text-decoration-color: var(--signal);
}

.md-body :deep(code) {
  padding: 1px 5px;
  border: 1px solid var(--hairline);
  border-radius: 4px;
  background: var(--well);
  color: var(--foreground);
  font-family: "JetBrains Mono Variable", ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.92em;
}

.md-body :deep(pre) {
  max-width: 100%;
  margin: 0.65em 0;
  padding: 10px 12px;
  overflow-x: auto;
  border: 1px solid var(--hairline);
  border-radius: 8px;
  background: var(--well);
  scrollbar-width: thin;
}

.md-body :deep(pre code) {
  padding: 0;
  border: 0;
  background: transparent;
  font-size: 11.5px;
  line-height: 1.62;
  white-space: pre;
}

.md-body :deep(blockquote) {
  margin: 0.62em 0;
  padding: 4px 11px;
  border-left: 3px solid var(--signal);
  border-radius: 0 6px 6px 0;
  background: var(--overlay-1);
  color: var(--muted-foreground);
}

.md-body :deep(blockquote > :first-child) {
  margin-top: 0;
}

.md-body :deep(blockquote > :last-child) {
  margin-bottom: 0;
}

.md-body :deep(ul),
.md-body :deep(ol) {
  margin: 0.45em 0;
  padding-left: 1.35em;
}

.md-body :deep(ul) {
  list-style: disc;
}

.md-body :deep(ol) {
  list-style: decimal;
}

.md-body :deep(li) {
  margin: 0.18em 0;
}

.md-body :deep(li > p) {
  margin: 0.2em 0;
}

.md-body :deep(li::marker) {
  color: var(--muted-foreground);
}

.md-body :deep(hr) {
  height: 0;
  margin: 0.9em 0;
  border: 0;
  border-top: 1px solid var(--hairline);
}

.md-body :deep(.md-table-wrap) {
  max-width: 100%;
  margin: 0.65em 0;
  overflow-x: auto;
  border: 1px solid var(--hairline);
  border-radius: 8px;
  background: var(--well);
  scrollbar-width: thin;
}

.md-body :deep(table) {
  width: 100%;
  border-collapse: collapse;
  font-size: 11.8px;
  line-height: 1.55;
}

.md-body :deep(thead) {
  background: var(--overlay-2);
}

.md-body :deep(th) {
  padding: 7px 11px;
  border-bottom: 1px solid var(--hairline-strong);
  color: var(--foreground);
  font-weight: 600;
  text-align: left;
  white-space: nowrap;
}

.md-body :deep(td) {
  padding: 6px 11px;
  border-top: 1px solid var(--hairline);
  color: var(--foreground);
  vertical-align: top;
}

.md-body :deep(tbody tr:first-child td) {
  border-top: 0;
}

.md-body :deep(tbody tr:hover) {
  background: var(--overlay-1);
}

.md-body :deep(td code),
.md-body :deep(th code) {
  white-space: nowrap;
}

.md-body :deep(img) {
  max-width: 100%;
  border-radius: 6px;
}

.md-compact {
  font-size: 12px;
  line-height: 1.6;
}

.md-compact :deep(h1) {
  font-size: 14px;
}

.md-compact :deep(h2) {
  font-size: 13px;
}

.md-compact :deep(p) {
  margin: 0.4em 0;
}
</style>
