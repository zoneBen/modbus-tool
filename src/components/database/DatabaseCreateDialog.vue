<script setup lang="ts">
import { DatabaseZap } from "@lucide/vue";
import { computed, reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import FormSelect from "@/components/common/FormSelect.vue";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ sessionId: string }>();
const emit = defineEmits<{ (event: "created", name: string): void }>();

const { t } = useI18n();
const busy = ref(false);
const error = ref<string | null>(null);
const draft = reactive({ name: "", charset: "", collation: "" });

const charsetOptions = computed(() => [
  { value: "", label: t("database.charsetDefault") },
  { value: "utf8mb4", label: "utf8mb4" },
  { value: "utf8mb3", label: "utf8mb3" },
  { value: "utf8", label: "utf8" },
  { value: "gbk", label: "gbk" },
  { value: "latin1", label: "latin1" },
]);

watch(open, (isOpen) => {
  if (!isOpen) return;
  draft.name = "";
  draft.charset = "utf8mb4";
  draft.collation = "";
  error.value = null;
  busy.value = false;
});

async function submit(): Promise<void> {
  if (busy.value) return;
  const name = draft.name.trim();
  if (!name) {
    error.value = t("database.nameRequired");
    return;
  }
  if (!props.sessionId) {
    error.value = t("database.sessionMissing");
    return;
  }
  busy.value = true;
  error.value = null;
  try {
    await ipc.toolDbCreateDatabase({
      sessionId: props.sessionId,
      name,
      charset: draft.charset || undefined,
      collation: draft.collation.trim() || undefined,
    });
    toast.success(t("database.createSuccess", { name }));
    open.value = false;
    emit("created", name);
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 shadow-2xl shadow-black/25 backdrop-blur-2xl sm:max-w-[460px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-rx/25 bg-rx/10 text-rx"
          >
            <DatabaseZap class="size-3.5" />
          </span>
          {{ t("database.createDatabaseTitle") }}
        </DialogTitle>
        <DialogDescription class="text-[11.5px] text-muted-foreground">
          {{ t("database.createDatabaseHint") }}
        </DialogDescription>
      </DialogHeader>

      <form class="space-y-3 px-5 py-4" @submit.prevent="submit">
        <div class="space-y-1.5">
          <Label class="text-[11px] text-muted-foreground">{{ t("database.databaseName") }}</Label>
          <Input
            v-model="draft.name"
            autofocus
            class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
            :placeholder="t('database.databaseNamePlaceholder')"
          />
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{ t("database.charset") }}</Label>
            <FormSelect v-model="draft.charset" :options="charsetOptions" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{ t("database.collation") }}</Label>
            <Input
              v-model="draft.collation"
              class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              :placeholder="t('database.collationPlaceholder')"
            />
          </div>
        </div>
        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
        <DialogFooter class="pt-1">
          <Button
            variant="ghost"
            size="sm"
            class="h-8 text-[12px]"
            type="button"
            @click="open = false"
          >
            {{ t("common.cancel") }}
          </Button>
          <Button size="sm" class="h-8 text-[12px]" type="submit" :disabled="busy">
            {{ busy ? t("database.creating") : t("database.create") }}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
