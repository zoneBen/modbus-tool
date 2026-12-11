<script setup lang="ts">
import { Database, FolderOpen, LockKeyhole, Server } from "@lucide/vue";
import { computed, reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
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
import { Switch } from "@/components/ui/switch";
import { ipc } from "@/lib/ipc";
import { useDatabaseStore } from "@/stores/database";
import type { DbEngine } from "@/types/database";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ profileId: string | null }>();
const emit = defineEmits<{ (event: "connect", profileId: string): void }>();

const { t } = useI18n();
const db = useDatabaseStore();
const error = ref<string | null>(null);

const draft = reactive({
  name: "",
  engine: "mysql" as DbEngine,
  host: "127.0.0.1",
  port: "3306",
  username: "root",
  database: "",
  filePath: "",
  create: false,
  tls: false,
  savePassword: true,
});
const password = ref("");

const engineOptions = computed(() => [
  { value: "mysql" as const, label: "MySQL / MariaDB" },
  { value: "sqlite" as const, label: "SQLite" },
]);

watch(
  () => [open.value, props.profileId] as const,
  ([isOpen]) => {
    if (!isOpen) return;
    const profile = db.getProfile(props.profileId);
    error.value = null;
    if (!profile) return;
    draft.name = profile.name;
    draft.engine = profile.engine;
    draft.host = profile.host;
    draft.port = String(profile.port);
    draft.username = profile.username;
    draft.database = profile.database;
    draft.filePath = profile.filePath;
    draft.create = profile.create;
    draft.tls = profile.tls;
    draft.savePassword = profile.savePassword;
    password.value = db.passwords[profile.id] ?? "";
  },
  { immediate: true },
);

function onEngineChange(value: string): void {
  draft.engine = value === "sqlite" ? "sqlite" : "mysql";
  if (draft.engine === "sqlite" && draft.port === "3306") draft.port = "0";
  if (draft.engine === "mysql" && draft.port === "0") draft.port = "3306";
}

async function browseFile(): Promise<void> {
  const path = await ipc.pickFile([
    { name: "SQLite", extensions: ["db", "sqlite", "sqlite3", "db3"] },
    { name: t("database.allFiles"), extensions: ["*"] },
  ]);
  if (path) draft.filePath = path;
}

function persist(): string | null {
  const profile = db.getProfile(props.profileId);
  if (!profile) return null;
  db.updateProfile(profile.id, {
    name: draft.name.trim() || profile.name,
    engine: draft.engine,
    host: draft.host.trim(),
    port: Math.min(65_535, Math.max(1, Number(draft.port) || 3306)),
    username: draft.username.trim() || "root",
    database: draft.database.trim(),
    filePath: draft.filePath.trim(),
    create: draft.create,
    tls: draft.tls,
    savePassword: draft.savePassword,
  });
  db.passwords[profile.id] = password.value;
  return profile.id;
}

async function save(connect: boolean): Promise<void> {
  if (!props.profileId) return;
  if (connect && draft.engine === "mysql" && (!draft.host.trim() || !draft.username.trim())) {
    error.value = t("database.hostRequired");
    return;
  }
  if (connect && draft.engine === "sqlite" && !draft.filePath.trim()) {
    error.value = t("database.fileRequired");
    return;
  }
  const id = persist();
  if (!id) return;
  await db.persistCredential(id).catch(() => undefined);
  open.value = false;
  if (connect) emit("connect", id);
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 shadow-2xl shadow-black/25 backdrop-blur-2xl sm:max-w-[560px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="flex items-center gap-2 text-[13.5px]">
          <span
            class="flex size-7 items-center justify-center rounded-lg border border-rx/25 bg-rx/10 text-rx"
          >
            <Database class="size-3.5" />
          </span>
          {{ t("database.dialogTitle") }}
        </DialogTitle>
        <DialogDescription class="text-[11.5px] text-muted-foreground">
          {{ t("database.dialogHint") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin max-h-[68vh] space-y-3 overflow-y-auto px-5 py-4">
        <div class="grid grid-cols-2 gap-3">
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{ t("database.name") }}</Label>
            <Input
              v-model="draft.name"
              class="h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
            />
          </div>
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{ t("database.engine") }}</Label>
            <FormSelect
              :model-value="draft.engine"
              :options="engineOptions"
              @update:model-value="onEngineChange(String($event))"
            />
            <p class="text-[9.5px] text-muted-foreground">{{ t("database.futureEngines") }}</p>
          </div>

          <template v-if="draft.engine === 'mysql'">
            <div class="space-y-1.5">
              <Label class="text-[11px] text-muted-foreground">{{ t("database.host") }}</Label>
              <Input
                v-model="draft.host"
                class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              />
            </div>
            <div class="space-y-1.5">
              <Label class="text-[11px] text-muted-foreground">{{ t("database.port") }}</Label>
              <Input
                v-model="draft.port"
                class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              />
            </div>
            <div class="space-y-1.5">
              <Label class="text-[11px] text-muted-foreground">{{ t("database.username") }}</Label>
              <Input
                v-model="draft.username"
                class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              />
            </div>
            <div class="space-y-1.5">
              <Label class="text-[11px] text-muted-foreground">{{ t("database.database") }}</Label>
              <Input
                v-model="draft.database"
                class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              />
            </div>
            <div class="col-span-2 space-y-1.5">
              <Label class="flex items-center gap-1 text-[11px] text-muted-foreground">
                <LockKeyhole class="size-3" />
                {{ t("database.password") }}
              </Label>
              <Input
                v-model="password"
                type="password"
                class="numeric h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
                autocomplete="off"
              />
              <p class="text-[9.5px] text-muted-foreground">{{ t("database.passwordNote") }}</p>
              <label class="flex items-center gap-2 text-[11px]">
                <Switch v-model="draft.savePassword" />
                {{ t("database.savePassword") }}
              </label>
            </div>
            <label class="col-span-2 flex items-center gap-2 text-[11px]">
              <Switch v-model="draft.tls" />
              {{ t("database.tls") }}
            </label>
          </template>

          <template v-else>
            <div class="col-span-2 space-y-1.5">
              <Label class="flex items-center gap-1 text-[11px] text-muted-foreground">
                <FolderOpen class="size-3" />
                {{ t("database.filePath") }}
              </Label>
              <div class="flex gap-1.5">
                <Input
                  v-model="draft.filePath"
                  class="numeric h-9 min-w-0 flex-1 rounded-lg border-hairline-strong bg-well text-[12px]"
                  placeholder="C:\data\app.db"
                />
                <Button
                  variant="outline"
                  size="sm"
                  class="h-9 shrink-0 border-hairline-strong bg-transparent"
                  @click="browseFile"
                >
                  <FolderOpen class="size-3.5" />
                </Button>
              </div>
            </div>
            <label class="col-span-2 flex items-center gap-2 text-[11px]">
              <Switch v-model="draft.create" />
              {{ t("database.createIfMissing") }}
            </label>
          </template>
        </div>

        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
        <div class="flex items-center gap-1.5 text-[9.5px] text-muted-foreground">
          <Server class="size-3" />
          {{ t("database.connectionNote") }}
        </div>
      </div>

      <DialogFooter class="border-t border-hairline bg-well-soft px-5 py-3">
        <Button variant="ghost" size="sm" class="h-8 text-[12px]" @click="open = false">
          {{ t("common.cancel") }}
        </Button>
        <Button variant="outline" size="sm" class="h-8 text-[12px]" @click="save(false)">
          {{ t("database.save") }}
        </Button>
        <Button size="sm" class="h-8 text-[12px]" @click="save(true)">
          {{ t("database.saveConnect") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
