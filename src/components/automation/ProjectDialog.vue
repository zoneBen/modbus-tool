<script setup lang="ts">
import { Plus } from "@lucide/vue";
import { computed, reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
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
import { useAutomationStore } from "@/stores/automation";
import { useSshStore } from "@/stores/ssh";
import type { AutomationProject, AutomationHostInput } from "@/types/automation";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ project: AutomationProject | null }>();
const emit = defineEmits<{ (event: "saved"): void }>();

const { t } = useI18n();
const automation = useAutomationStore();
const ssh = useSshStore();

const draft = reactive({ name: "", soft: "", os: "", arch: "" });
const selected = ref<string[]>([]);
const codeOverrides = reactive<Record<string, string>>({});
const saving = ref(false);
const error = ref<string | null>(null);

const orphanHosts = computed(() => {
  const known = new Set(ssh.profiles.map((profile) => profile.id));
  return (props.project?.hosts ?? []).filter(
    (host) => host.profileId && !known.has(host.profileId),
  );
});

function reset(): void {
  const project = props.project;
  draft.name = project?.name ?? "";
  draft.soft = project?.soft ?? "";
  draft.os = project?.os ?? "";
  draft.arch = project?.arch ?? "";
  selected.value = (project?.hosts ?? []).map((host) => host.profileId).filter(Boolean);
  for (const key of Object.keys(codeOverrides)) delete codeOverrides[key];
  for (const host of project?.hosts ?? []) {
    if (host.profileId) codeOverrides[host.profileId] = host.code;
  }
  error.value = null;
}

watch(
  () => [open.value, props.project?.id] as const,
  ([isOpen]) => {
    if (isOpen) reset();
  },
  { immediate: true },
);

function toggle(profileId: string): void {
  selected.value = selected.value.includes(profileId)
    ? selected.value.filter((id) => id !== profileId)
    : [...selected.value, profileId];
}

function buildHosts(): AutomationHostInput[] {
  const hosts: AutomationHostInput[] = [];
  for (const profileId of selected.value) {
    const profile = ssh.profiles.find((item) => item.id === profileId);
    if (profile) {
      hosts.push({
        profileId: profile.id,
        name: profile.name,
        ip: profile.host.trim(),
        port: profile.port || 22,
        username: profile.username.trim(),
        auth: profile.auth,
        keyPath: profile.auth === "key" ? profile.keyPath : undefined,
        code: codeOverrides[profile.id]?.trim() || profile.code?.trim() || "",
      });
      continue;
    }
    const snapshot = props.project?.hosts.find((host) => host.profileId === profileId);
    if (snapshot) {
      hosts.push({
        profileId: snapshot.profileId,
        name: snapshot.name,
        ip: snapshot.ip,
        port: snapshot.port,
        username: snapshot.username,
        auth: snapshot.auth,
        keyPath: snapshot.keyPath,
        code: codeOverrides[profileId]?.trim() || snapshot.code,
      });
    }
  }
  return hosts;
}

async function save(): Promise<void> {
  if (saving.value) return;
  if (!draft.name.trim()) {
    error.value = t("automation.projects.nameRequired");
    return;
  }
  const hosts = buildHosts();
  if (!hosts.length) {
    error.value = t("automation.projects.noHostsSelected");
    return;
  }
  if (hosts.some((host) => !host.ip || !host.username)) {
    error.value = t("automation.projects.noSshProfiles");
    return;
  }
  saving.value = true;
  error.value = null;
  try {
    const input = {
      name: draft.name.trim(),
      soft: draft.soft.trim(),
      os: draft.os.trim(),
      arch: draft.arch.trim(),
      hosts,
    };
    if (props.project) {
      await automation.updateProject(props.project.id, input);
      toast.success(t("automation.projects.updated"));
    } else {
      await automation.createProject(input);
      toast.success(t("automation.projects.created"));
    }
    open.value = false;
    emit("saved");
  } catch (cause: unknown) {
    error.value = cause instanceof Error ? cause.message : String(cause);
    toast.error(error.value);
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="max-h-[86vh] gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 backdrop-blur-2xl sm:max-w-[680px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="text-[13.5px]">
          {{ project ? t("automation.projects.editProject") : t("automation.projects.newProject") }}
        </DialogTitle>
        <DialogDescription class="text-[11px] text-muted-foreground">
          {{ t("automation.projects.hostUpdatedHint") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin max-h-[calc(86vh-130px)] space-y-4 overflow-y-auto px-5 py-4">
        <div class="grid grid-cols-2 gap-3">
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground"
              >{{ t("automation.projects.projectName") }} *</Label
            >
            <Input
              v-model="draft.name"
              class="h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
            />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.soft")
            }}</Label>
            <Input
              v-model="draft.soft"
              class="h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              placeholder="动环5.0"
            />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.os")
            }}</Label>
            <Input
              v-model="draft.os"
              class="h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              placeholder="Ubuntu22"
            />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.arch")
            }}</Label>
            <Input
              v-model="draft.arch"
              class="h-9 rounded-lg border-hairline-strong bg-well text-[12px]"
              placeholder="arm64"
            />
          </div>
        </div>

        <div class="space-y-2">
          <div class="flex items-center justify-between">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.selectHosts")
            }}</Label>
            <span class="numeric text-[10px] text-muted-foreground">
              {{ t("automation.projects.hostCount", { count: selected.length }) }}
            </span>
          </div>
          <div
            v-if="!ssh.profiles.length && !orphanHosts.length"
            class="rounded-lg border border-dashed border-hairline px-3 py-4 text-center text-[11px] text-muted-foreground"
          >
            {{ t("automation.projects.noSshProfiles") }}
          </div>
          <div
            class="scrollbar-thin max-h-[240px] space-y-1.5 overflow-y-auto rounded-xl border border-hairline bg-well-soft p-2"
          >
            <div
              v-for="profile in ssh.profiles"
              :key="profile.id"
              class="rounded-lg border border-hairline bg-well px-3 py-2"
            >
              <label class="flex cursor-pointer items-start gap-2.5">
                <input
                  type="checkbox"
                  class="mt-0.5 accent-[var(--signal)]"
                  :checked="selected.includes(profile.id)"
                  @change="toggle(profile.id)"
                />
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-[12px] font-medium">{{ profile.name }}</span>
                  <span class="numeric block truncate text-[10px] text-muted-foreground">
                    {{ profile.username }}@{{ profile.host || "—" }}:{{ profile.port }} ·
                    {{
                      profile.auth === "key"
                        ? t("networkTools.ssh.authKey")
                        : t("networkTools.ssh.authPassword")
                    }}
                    <template v-if="profile.code"> · {{ profile.code }}</template>
                  </span>
                </span>
              </label>
              <div
                v-if="selected.includes(profile.id)"
                class="mt-2 grid grid-cols-[80px_1fr] items-center gap-2 border-t border-hairline pt-2"
              >
                <span class="text-[10px] text-muted-foreground">{{
                  t("automation.projects.hostCode")
                }}</span>
                <Input
                  v-model="codeOverrides[profile.id]"
                  class="numeric h-7 rounded-md border-hairline bg-well text-[11px]"
                  :placeholder="profile.code || '888888'"
                />
              </div>
            </div>
            <div
              v-for="host in orphanHosts"
              :key="`orphan-${host.profileId}`"
              class="rounded-lg border border-warn/25 bg-warn/5 px-3 py-2"
            >
              <label class="flex cursor-pointer items-start gap-2.5">
                <input
                  type="checkbox"
                  class="mt-0.5 accent-[var(--signal)]"
                  :checked="selected.includes(host.profileId)"
                  @change="toggle(host.profileId)"
                />
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-[12px] font-medium">{{
                    host.name || host.ip
                  }}</span>
                  <span class="numeric block truncate text-[10px] text-muted-foreground">
                    {{ host.username }}@{{ host.ip }}:{{ host.port }} · {{ host.code || "888888" }}
                  </span>
                </span>
              </label>
            </div>
          </div>
          <p class="text-[10px] text-muted-foreground">
            {{ t("automation.projects.hostCodeHint") }}
          </p>
        </div>

        <p
          v-if="error"
          class="rounded-lg border border-error/25 bg-error/10 px-3 py-2 text-[11px] text-error"
        >
          {{ error }}
        </p>
      </div>

      <DialogFooter class="border-t border-hairline bg-well-soft px-5 py-3">
        <Button variant="ghost" size="sm" class="h-8 text-[12px]" @click="open = false">
          {{ t("automation.common.cancel") }}
        </Button>
        <Button size="sm" class="h-8 gap-1.5 text-[12px]" :disabled="saving" @click="save">
          <Plus class="size-3.5" />
          {{ t("automation.common.save") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
