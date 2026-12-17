<script setup lang="ts">
import { ChevronDown } from "@lucide/vue";
import { TEXT_ENCODINGS, type TextEncoding } from "@/lib/text-encoding";

const model = defineModel<TextEncoding>({ required: true });
withDefaults(defineProps<{ disabled?: boolean; title?: string }>(), {});
</script>

<template>
  <div class="relative inline-flex items-center">
    <select
      v-model="model"
      :disabled="disabled"
      :title="title"
      :aria-label="title"
      class="numeric h-6 appearance-none rounded-lg border border-hairline bg-well pl-1.5 pr-5 text-[10px] text-muted-foreground outline-none transition-colors hover:text-foreground focus:border-signal/40 disabled:cursor-not-allowed disabled:opacity-50"
    >
      <option
        v-for="option in TEXT_ENCODINGS"
        :key="option.value"
        :value="option.value"
        class="bg-popover text-popover-foreground"
      >
        {{ option.label }}
      </option>
    </select>
    <ChevronDown class="pointer-events-none absolute right-1.5 size-3 text-muted-foreground" />
  </div>
</template>
