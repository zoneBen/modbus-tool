<script setup lang="ts">
import { ClipboardPaste, FolderOpen, Plus, Server, Trash2 } from "@lucide/vue";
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
import {
  createManualHostId,
  deleteManualHostSecrets,
  loadManualHostSecret,
  saveManualHostSecret,
} from "@/lib/automation-hosts";
import { ipc } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useAutomationStore } from "@/stores/automation";
import { useSshStore } from "@/stores/ssh";
import type { SshProfile } from "@/stores/ssh";
import type { AutomationHostInput, AutomationProject } from "@/types/automation";

const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ project: AutomationProject | null }>();
const emit = defineEmits<{ (event: "saved"): void }>();

interface HostRow {
  key: string;
  source: "ssh" | "manual";
  profileId: string;
  name: string;
  ip: string;
  port: string;
  username: string;
  auth: "password" | "key";
  password: string;
  keyPath: string;
  passphrase: string;
  code: string;
}

const { t } = useI18n();
const automation = useAutomationStore();
const ssh = useSshStore();

const draft = reactive({ name: "", soft: "", os: "", arch: "" });
const rows = ref<HostRow[]>([]);
const originalManualIds = ref<string[]>([]);
const showSshPicker = ref(false);
const bulkOpen = ref(false);
const bulkText = ref("");
const saving = ref(false);
const error = ref<string | null>(null);
let loadSeq = 0;

const inputClass =
  "h-8 w-full rounded-md border border-hairline-strong bg-well px-2 text-[11px] outline-none transition-colors focus:border-signal/40";

const availableProfiles = computed(() =>
  ssh.profiles.filter(
    (profile) => !rows.value.some((row) => row.source === "ssh" && row.profileId === profile.id),
  ),
);

function newRowKey(): string {
  return createManualHostId().replace("manual-", "row-");
}

function rowFromProfile(profile: SshProfile, code = ""): HostRow {
  return {
    key: newRowKey(),
    source: "ssh",
    profileId: profile.id,
    name: profile.name,
    ip: profile.host.trim(),
    port: String(profile.port || 22),
    username: profile.username.trim(),
    auth: profile.auth,
    password: "",
    keyPath: profile.keyPath ?? "",
    passphrase: "",
    code,
  };
}

function newManualRow(): HostRow {
  return {
    key: newRowKey(),
    source: "manual",
    profileId: createManualHostId(),
    name: "",
    ip: "",
    port: "22",
    username: "root",
    auth: "password",
    password: "",
    keyPath: "",
    passphrase: "",
    code: "",
  };
}

async function reset(): Promise<void> {
  const seq = ++loadSeq;
  const project = props.project;
  draft.name = project?.name ?? "";
  draft.soft = project?.soft ?? "";
  draft.os = project?.os ?? "";
  draft.arch = project?.arch ?? "";
  error.value = null;
  showSshPicker.value = false;
  bulkOpen.value = false;
  bulkText.value = "";
  await ssh.init().catch(() => undefined);

  const nextRows: HostRow[] = [];
  const manualIds: string[] = [];
  for (const host of project?.hosts ?? []) {
    const profile = host.profileId
      ? ssh.profiles.find((item) => item.id === host.profileId)
      : undefined;
    if (profile) {
      nextRows.push({
        ...rowFromProfile(profile, host.code ?? ""),
        name: host.name || profile.name,
      });
      continue;
    }
    const profileId = host.profileId || createManualHostId();
    manualIds.push(profileId);
    nextRows.push({
      key: newRowKey(),
      source: "manual",
      profileId,
      name: host.name,
      ip: host.ip,
      port: String(host.port || 22),
      username: host.username,
      auth: host.auth === "key" ? "key" : "password",
      password: "",
      keyPath: host.keyPath ?? "",
      passphrase: "",
      code: host.code ?? "",
    });
  }
  rows.value = nextRows;
  originalManualIds.value = manualIds;

  await Promise.all(
    rows.value
      .filter((row) => row.source === "manual")
      .map(async (row) => {
        const [password, passphrase] = await Promise.all([
          loadManualHostSecret(row.profileId, "password"),
          loadManualHostSecret(row.profileId, "passphrase"),
        ]);
        if (seq !== loadSeq) return;
        const target = rows.value.find((item) => item.key === row.key);
        if (!target) return;
        target.password = password;
        target.passphrase = passphrase;
      }),
  );
}

watch(
  () => [open.value, props.project?.id] as const,
  ([isOpen]) => {
    if (isOpen) void reset();
  },
  { immediate: true },
);

function addManualHost(): void {
  rows.value = [...rows.value, newManualRow()];
}

function addSshHost(profile: SshProfile): void {
  if (rows.value.some((row) => row.source === "ssh" && row.profileId === profile.id)) return;
  rows.value = [...rows.value, rowFromProfile(profile)];
}

function removeRow(key: string): void {
  rows.value = rows.value.filter((row) => row.key !== key);
}

function updateRow(key: string, patch: Partial<HostRow>): void {
  rows.value = rows.value.map((row) => (row.key === key ? { ...row, ...patch } : row));
}

function parseBulk(): void {
  const added: HostRow[] = [];
  for (const rawLine of bulkText.value.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const parts = line.split(/[\s,;]+/).filter(Boolean);
    if (parts.length < 3) continue;
    const [ip, username, password, fourth, fifth] = parts;
    if (!ip || !username) continue;
    let port = "22";
    let code = "";
    if (fourth) {
      if (/^\d+$/.test(fourth)) {
        const portNumber = Number(fourth);
        if (!Number.isFinite(portNumber) || portNumber < 1 || portNumber > 65535) continue;
        port = String(portNumber);
        code = fifth ?? "";
      } else {
        code = fourth;
      }
    }
    added.push({
      key: newRowKey(),
      source: "manual",
      profileId: createManualHostId(),
      name: ip,
      ip,
      port,
      username,
      auth: "password",
      password,
      keyPath: "",
      passphrase: "",
      code,
    });
  }
  if (!added.length) {
    toast.error(t("automation.projects.bulkEmpty"));
    return;
  }
  rows.value = [...rows.value, ...added];
  bulkText.value = "";
  bulkOpen.value = false;
  toast.success(t("automation.projects.bulkParsed", { count: added.length }));
}

async function browseKey(row: HostRow): Promise<void> {
  const path = await ipc.pickFile();
  if (path) updateRow(row.key, { keyPath: path });
}

function buildHosts(): AutomationHostInput[] | null {
  error.value = null;
  const hosts: AutomationHostInput[] = [];
  for (const row of rows.value) {
    const portNumber = Number(row.port);
    if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
      error.value = `${row.name || row.ip || t("automation.projects.hostList")}: ${t("automation.projects.invalidPort")}`;
      return null;
    }
    if (row.source === "ssh") {
      const profile = ssh.profiles.find((item) => item.id === row.profileId);
      const ip = profile?.host.trim() || row.ip.trim();
      const username = profile?.username.trim() || row.username.trim();
      if (!ip || !username) {
        error.value = `${row.name || profile?.name || t("automation.projects.hostList")}: ${t("automation.projects.invalidHost")}`;
        return null;
      }
      const auth = profile?.auth ?? row.auth;
      hosts.push({
        profileId: row.profileId,
        name: row.name || profile?.name || ip,
        ip,
        port: profile?.port || portNumber,
        username,
        auth,
        keyPath: auth === "key" ? (profile?.keyPath ?? row.keyPath) : undefined,
        code: row.code.trim() || profile?.code?.trim() || "",
      });
      continue;
    }
    const ip = row.ip.trim();
    const username = row.username.trim();
    if (!ip || !username) {
      error.value = `${row.name || row.ip || t("automation.projects.hostList")}: ${t("automation.projects.invalidHost")}`;
      return null;
    }
    if (row.auth === "password" && !row.password) {
      error.value = `${ip}: ${t("automation.projects.passwordRequired")}`;
      return null;
    }
    if (row.auth === "key" && !row.keyPath.trim()) {
      error.value = `${ip}: ${t("automation.projects.keyRequired")}`;
      return null;
    }
    hosts.push({
      profileId: row.profileId,
      name: row.name.trim() || ip,
      ip,
      port: portNumber,
      username,
      auth: row.auth,
      keyPath: row.auth === "key" ? row.keyPath.trim() : undefined,
      code: row.code.trim(),
    });
  }
  if (!hosts.length) {
    error.value = t("automation.projects.noHostsSelected");
    return null;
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
  if (!hosts) return;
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
    } else {
      await automation.createProject(input);
    }

    const manualRows = rows.value.filter((row) => row.source === "manual");
    try {
      await Promise.all(
        manualRows.map(async (row) => {
          if (row.auth === "password") {
            await saveManualHostSecret(row.profileId, "password", row.password);
            await saveManualHostSecret(row.profileId, "passphrase", "");
          } else {
            await saveManualHostSecret(row.profileId, "password", "");
            await saveManualHostSecret(row.profileId, "passphrase", row.passphrase);
          }
        }),
      );
      const kept = new Set(manualRows.map((row) => row.profileId));
      await Promise.all(
        originalManualIds.value
          .filter((profileId) => !kept.has(profileId))
          .map((profileId) => deleteManualHostSecrets(profileId)),
      );
    } catch (cause: unknown) {
      toast.error(toolErrorText(t, cause));
    }

    toast.success(
      props.project ? t("automation.projects.updated") : t("automation.projects.created"),
    );
    open.value = false;
    emit("saved");
  } catch (cause: unknown) {
    error.value = toolErrorText(t, cause);
    toast.error(error.value);
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="max-h-[90vh] gap-0 overflow-hidden border-hairline-strong bg-[color:var(--glass-strong)] p-0 backdrop-blur-2xl sm:max-w-[860px]"
    >
      <DialogHeader class="border-b border-hairline px-5 py-4">
        <DialogTitle class="text-[13.5px]">
          {{ project ? t("automation.projects.editProject") : t("automation.projects.newProject") }}
        </DialogTitle>
        <DialogDescription class="text-[11px] text-muted-foreground">
          {{ t("automation.projects.hostUpdatedHint") }}
        </DialogDescription>
      </DialogHeader>

      <div class="scrollbar-thin max-h-[calc(90vh-132px)] space-y-4 overflow-y-auto px-5 py-4">
        <div class="grid grid-cols-2 gap-3">
          <div class="col-span-2 space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">
              {{ t("automation.projects.projectName") }} *
            </Label>
            <Input v-model="draft.name" :class="inputClass" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.soft")
            }}</Label>
            <Input v-model="draft.soft" :class="inputClass" placeholder="动环5.0" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.os")
            }}</Label>
            <Input v-model="draft.os" :class="inputClass" placeholder="Ubuntu22" />
          </div>
          <div class="space-y-1.5">
            <Label class="text-[11px] text-muted-foreground">{{
              t("automation.projects.arch")
            }}</Label>
            <Input v-model="draft.arch" :class="inputClass" placeholder="arm64" />
          </div>
        </div>

        <div class="space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <Label class="text-[11px] text-muted-foreground">{{
                t("automation.projects.hostList")
              }}</Label>
              <span class="numeric text-[10px] text-muted-foreground">
                {{ t("automation.projects.hostCount", { count: rows.length }) }}
              </span>
            </div>
            <div class="flex flex-wrap items-center gap-1.5">
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="addManualHost"
              >
                <Plus class="size-3" />
                {{ t("automation.projects.addHost") }}
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="showSshPicker = !showSshPicker"
              >
                <Server class="size-3" />
                {{ t("automation.projects.addFromSsh") }}
              </Button>
              <Button
                variant="outline"
                size="sm"
                class="h-7 gap-1 text-[10.5px]"
                @click="bulkOpen = !bulkOpen"
              >
                <ClipboardPaste class="size-3" />
                {{ t("automation.projects.bulkAdd") }}
              </Button>
            </div>
          </div>

          <div v-if="showSshPicker" class="rounded-xl border border-hairline bg-well-soft p-2.5">
            <p class="mb-1.5 text-[10px] font-medium text-muted-foreground">
              {{ t("automation.projects.availableSshHosts") }}
            </p>
            <p
              v-if="!ssh.profiles.length"
              class="rounded-lg border border-dashed border-hairline px-3 py-3 text-[11px] text-muted-foreground"
            >
              {{ t("automation.projects.noSshProfiles") }}
            </p>
            <p
              v-else-if="!availableProfiles.length"
              class="rounded-lg border border-dashed border-hairline px-3 py-3 text-[11px] text-muted-foreground"
            >
              {{ t("automation.projects.noAvailableSshHosts") }}
            </p>
            <div v-else class="scrollbar-thin max-h-[150px] space-y-1 overflow-y-auto">
              <button
                v-for="profile in availableProfiles"
                :key="profile.id"
                type="button"
                class="flex w-full items-center gap-2 rounded-lg border border-hairline bg-well px-2.5 py-1.5 text-left transition-colors hover:border-signal/30"
                @click="addSshHost(profile)"
              >
                <Plus class="size-3 shrink-0 text-signal" />
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-[11.5px] font-medium">{{ profile.name }}</span>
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
              </button>
            </div>
          </div>

          <div
            v-if="bulkOpen"
            class="space-y-2 rounded-xl border border-hairline bg-well-soft p-2.5"
          >
            <p class="text-[10px] text-muted-foreground">{{ t("automation.projects.bulkHint") }}</p>
            <textarea
              v-model="bulkText"
              rows="3"
              class="scrollbar-thin w-full resize-y rounded-md border border-hairline-strong bg-well px-2 py-1.5 font-mono text-[11px] outline-none focus:border-signal/40"
              placeholder="192.168.1.10 root password 22 001"
            />
            <div class="flex justify-end">
              <Button size="sm" class="h-7 text-[10.5px]" @click="parseBulk">
                {{ t("automation.projects.bulkParse") }}
              </Button>
            </div>
          </div>

          <div
            v-if="!rows.length"
            class="rounded-lg border border-dashed border-hairline px-3 py-4 text-center text-[11px] text-muted-foreground"
          >
            {{ t("automation.projects.noHostsSelected") }}
          </div>

          <div class="scrollbar-thin max-h-[360px] space-y-2 overflow-y-auto pr-0.5">
            <article
              v-for="row in rows"
              :key="row.key"
              class="rounded-xl border border-hairline bg-well-soft p-3"
            >
              <div class="flex items-center gap-2">
                <span
                  class="shrink-0 rounded-full border px-1.5 py-0.5 text-[9.5px]"
                  :class="
                    row.source === 'ssh'
                      ? 'border-rx/25 bg-rx/10 text-rx'
                      : 'border-sim/25 bg-sim/10 text-sim'
                  "
                >
                  {{
                    row.source === "ssh"
                      ? t("automation.projects.sshBadge")
                      : t("automation.projects.manualBadge")
                  }}
                </span>
                <template v-if="row.source === 'ssh'">
                  <span class="min-w-0 flex-1 truncate text-[12px] font-medium">
                    {{ row.name || row.ip || "—" }}
                  </span>
                </template>
                <template v-else>
                  <input
                    :value="row.name"
                    :class="[inputClass, 'min-w-0 flex-1']"
                    :placeholder="t('automation.projects.hostName')"
                    @input="updateRow(row.key, { name: ($event.target as HTMLInputElement).value })"
                  />
                </template>
                <button
                  type="button"
                  class="flex size-7 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-error/10 hover:text-error"
                  :title="t('automation.projects.removeHost')"
                  @click="removeRow(row.key)"
                >
                  <Trash2 class="size-3.5" />
                </button>
              </div>

              <div v-if="row.source === 'ssh'" class="mt-2 flex flex-wrap items-end gap-3">
                <div class="min-w-0 flex-1">
                  <p class="numeric truncate text-[11px] text-muted-foreground">
                    {{ row.username }}@{{ row.ip || "—" }}:{{ row.port }} ·
                    {{
                      row.auth === "key"
                        ? t("networkTools.ssh.authKey")
                        : t("networkTools.ssh.authPassword")
                    }}
                  </p>
                  <p class="mt-0.5 text-[10px] text-muted-foreground">
                    {{ t("automation.projects.hostUpdatedHint") }}
                  </p>
                </div>
                <label class="w-[150px] space-y-1">
                  <span class="text-[10px] text-muted-foreground">{{
                    t("automation.projects.hostCode")
                  }}</span>
                  <input
                    :value="row.code"
                    :class="inputClass"
                    :placeholder="
                      ssh.profiles.find((item) => item.id === row.profileId)?.code || '888888'
                    "
                    @input="updateRow(row.key, { code: ($event.target as HTMLInputElement).value })"
                  />
                </label>
              </div>

              <div v-else class="mt-2 grid grid-cols-2 gap-2 md:grid-cols-3">
                <label class="space-y-1">
                  <span class="text-[10px] text-muted-foreground"
                    >{{ t("automation.projects.hostIp") }} *</span
                  >
                  <input
                    :value="row.ip"
                    :class="inputClass"
                    class="numeric"
                    placeholder="192.168.1.10"
                    @input="updateRow(row.key, { ip: ($event.target as HTMLInputElement).value })"
                  />
                </label>
                <label class="space-y-1">
                  <span class="text-[10px] text-muted-foreground">{{
                    t("automation.projects.hostPort")
                  }}</span>
                  <input
                    :value="row.port"
                    :class="[inputClass, 'numeric']"
                    @input="updateRow(row.key, { port: ($event.target as HTMLInputElement).value })"
                  />
                </label>
                <label class="space-y-1">
                  <span class="text-[10px] text-muted-foreground"
                    >{{ t("automation.projects.hostUser") }} *</span
                  >
                  <input
                    :value="row.username"
                    :class="inputClass"
                    @input="
                      updateRow(row.key, { username: ($event.target as HTMLInputElement).value })
                    "
                  />
                </label>
                <label class="space-y-1">
                  <span class="text-[10px] text-muted-foreground">{{
                    t("automation.projects.hostAuth")
                  }}</span>
                  <select
                    :value="row.auth"
                    :class="inputClass"
                    @change="
                      updateRow(row.key, {
                        auth: ($event.target as HTMLSelectElement).value as 'password' | 'key',
                      })
                    "
                  >
                    <option value="password">{{ t("networkTools.ssh.authPassword") }}</option>
                    <option value="key">{{ t("networkTools.ssh.authKey") }}</option>
                  </select>
                </label>
                <label class="space-y-1">
                  <span class="text-[10px] text-muted-foreground">{{
                    t("automation.projects.hostCode")
                  }}</span>
                  <input
                    :value="row.code"
                    :class="[inputClass, 'numeric']"
                    placeholder="888888"
                    @input="updateRow(row.key, { code: ($event.target as HTMLInputElement).value })"
                  />
                </label>
                <template v-if="row.auth === 'password'">
                  <label class="col-span-2 space-y-1 md:col-span-1">
                    <span class="text-[10px] text-muted-foreground">
                      {{ t("automation.projects.hostPassword") }} *
                    </span>
                    <input
                      :value="row.password"
                      type="password"
                      autocomplete="new-password"
                      :class="inputClass"
                      @input="
                        updateRow(row.key, { password: ($event.target as HTMLInputElement).value })
                      "
                    />
                  </label>
                </template>
                <template v-else>
                  <label class="col-span-2 space-y-1">
                    <span class="text-[10px] text-muted-foreground">
                      {{ t("automation.projects.hostKeyPath") }} *
                    </span>
                    <div class="flex items-center gap-1.5">
                      <input
                        :value="row.keyPath"
                        :class="[inputClass, 'min-w-0 flex-1']"
                        placeholder="~/.ssh/id_ed25519"
                        @input="
                          updateRow(row.key, { keyPath: ($event.target as HTMLInputElement).value })
                        "
                      />
                      <Button
                        variant="outline"
                        size="sm"
                        class="h-8 shrink-0 px-2"
                        @click="browseKey(row)"
                      >
                        <FolderOpen class="size-3.5" />
                      </Button>
                    </div>
                  </label>
                  <label class="col-span-2 space-y-1 md:col-span-1">
                    <span class="text-[10px] text-muted-foreground">
                      {{ t("automation.projects.hostPassphrase") }}
                    </span>
                    <input
                      :value="row.passphrase"
                      type="password"
                      autocomplete="new-password"
                      :class="inputClass"
                      @input="
                        updateRow(row.key, {
                          passphrase: ($event.target as HTMLInputElement).value,
                        })
                      "
                    />
                  </label>
                </template>
              </div>
            </article>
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
