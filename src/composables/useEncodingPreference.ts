import { useLocalStorage } from "@vueuse/core";
import { computed, type WritableComputedRef } from "vue";
import { isTextEncoding, type TextEncoding } from "@/lib/text-encoding";

export function useEncodingPreference(key: string): WritableComputedRef<TextEncoding> {
  const stored = useLocalStorage<string>(key, "utf-8");
  return computed<TextEncoding>({
    get: () => (isTextEncoding(stored.value) ? stored.value : "utf-8"),
    set: (value) => {
      stored.value = isTextEncoding(value) ? value : "utf-8";
    },
  });
}
