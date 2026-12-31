<script setup lang="ts">
import {
  ChevronDown,
  ChevronRight,
  Database,
  DatabaseZap,
  Eye,
  FileCode2,
  FilePlus2,
  FileUp,
  GitCompare,
  Plug,
  Plus,
  Power,
  RefreshCw,
  Settings2,
  Table2,
  Trash2,
  X,
} from "@lucide/vue";
import { computed, onMounted, reactive, ref, watch } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import DatabaseCompareDialog from "@/components/database/DatabaseCompareDialog.vue";
import DatabaseConnectionDialog from "@/components/database/DatabaseConnectionDialog.vue";
import DatabaseCreateDialog from "@/components/database/DatabaseCreateDialog.vue";
import DatabaseExportDialog from "@/components/database/DatabaseExportDialog.vue";
import DatabaseQueryTab from "@/components/database/DatabaseQueryTab.vue";
import DatabaseTableTab from "@/components/database/DatabaseTableTab.vue";
import { Button } from "@/components/ui/button";
import { ipc, isDemoMode } from "@/lib/ipc";
import { toolErrorText } from "@/lib/tool-error";
import { useDatabaseStore } from "@/stores/database";
import type { DbDatabase, DbTable, DbTab } from "@/types/database";

const { t } = useI18n();
const db = useDatabaseStore();
const dialogOpen = ref(false);
const exportOpen = ref(false);
const compareOpen = ref(false);
const createOpen = ref(false);
const profileMenu = ref<{ x: number; y: number; profileId: string } | null>(null);
const editProfileId = ref<string | null>(null);
const busyId = ref<string | null>(null);
const databases = ref<DbDatabase[]>([]);
const tablesByDb = reactive<Record<string, DbTable[]>>({});
const expanded = ref<Set<string>>(new Set());
const treeLoading = ref(false);
const treeError = ref<string | null>(null);
const currentDatabase = ref<string | null>(null);
const tabs = ref<DbTab[]>([]);
const activeTabId = ref<string | null>(null);
let queryCounter = 0;

const active = computed(() => db.getProfile(db.activeId) ?? null);
const activeSessionId = computed(() =>
  active.value ? (db.sessionIds[active.value.id] ?? null) : null,
);
const connected = computed(() =>
  Boolean(
    active.value &&
    active.value.id &&
    db.statuses[active.value.id] === "connected" &&
    activeSessionId.value,
  ),
);
const version = computed(() =>
  active.value ? (db.serverVersions[active.value.id] ?? null) : null,
);
const status = computed(() =>
  active.value ? (db.statuses[active.value.id] ?? "disconnected") : "disconnected",
);
const statusTone: Record<string, string> = {
  connected: "text-signal",
  connecting: "text-warn",
  disconnected: "text-muted-foreground",
  error: "text-error",
};

function openDialog(profileId: string): void {
  editProfileId.value = profileId;
  dialogOpen.value = true;
}

function addConnection(): void {
  const profile = db.addProfile("mysql");
  openDialog(profile.id);
}

function editConnection(): void {
  if (active.value) openDialog(active.value.id);
}

function addQueryTab(): void {
  const tab = newSqlTab();
  tabs.value = [...tabs.value, tab];
  activeTabId.value = tab.id;
}

function newSqlTab(): DbTab {
  queryCounter += 1;
  return {
    id: `sql-${Date.now().toString(36)}-${queryCounter}`,
    kind: "sql",
    title: `SQL ${queryCounter}`,
    database: currentDatabase.value ?? undefined,
  };
}

function resetTabs(): void {
  queryCounter = 0;
  const tab = newSqlTab();
  tabs.value = [tab];
  activeTabId.value = tab.id;
}

async function connectProfile(profileId: string): Promise<void> {
  const profile = db.getProfile(profileId);
  if (!profile || busyId.value) return;
  if (profile.engine === "sqlite" && !profile.filePath.trim()) {
    openDialog(profileId);
    return;
  }
  busyId.value = profileId;
  try {
    await db.connect(profileId);
    toast.success(t("database.connectedToast", { name: profile.name }));
    resetTabs();
    await loadTree();
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyId.value = null;
  }
}

async function disconnectProfile(): Promise<void> {
  if (!active.value || busyId.value) return;
  busyId.value = active.value.id;
  try {
    await db.disconnect(active.value.id);
    toast.info(t("database.disconnectedToast"));
  } catch (cause: unknown) {
    toast.error(toolErrorText(t, cause));
  } finally {
    busyId.value = null;
  }
}

async function removeProfile(): Promise<void> {
  const profile = active.value;
  if (!profile) return;
  if (!window.confirm(t("database.removeConfirm", { name: profile.name }))) return;
  await db.removeProfile(profile.id);
  databases.value = [];
  tabs.value = [];
  activeTabId.value = null;
  currentDatabase.value = null;
}

function preferredDatabase(): string | null {
  const profile = active.value;
  if (!profile) return null;
  if (profile.database) return profile.database;
  const system = new Set(["information_schema", "mysql", "performance_schema", "sys"]);
  return (
    databases.value.find((item) => !system.has(item.name))?.name ?? databases.value[0]?.name ?? null
  );
}

async function loadTree(): Promise<void> {
  const sessionId = activeSessionId.value;
  if (!sessionId || !connected.value) {
    databases.value = [];
    return;
  }
  treeLoading.value = true;
  treeError.value = null;
  try {
    databases.value = await ipc.toolDbDatabases(sessionId);
    for (const key of Object.keys(tablesByDb)) delete tablesByDb[key];
    expanded.value = new Set();
    const preferred = preferredDatabase();
    if (preferred) {
      currentDatabase.value = preferred;
      expanded.value = new Set([preferred]);
      await loadTables(preferred);
    }
  } catch (cause: unknown) {
    treeError.value = toolErrorText(t, cause);
    databases.value = [];
  } finally {
    treeLoading.value = false;
  }
}

async function loadTables(database: string): Promise<void> {
  const sessionId = activeSessionId.value;
  if (!sessionId) return;
  try {
    tablesByDb[database] = await ipc.toolDbTables(sessionId, database);
  } catch (cause: unknown) {
    treeError.value = toolErrorText(t, cause);
    tablesByDb[database] = [];
  }
}

async function toggleDatabase(database: string): Promise<void> {
  const next = new Set(expanded.value);
  if (next.has(database)) {
    next.delete(database);
  } else {
    next.add(database);
    currentDatabase.value = database;
    if (!tablesByDb[database]) await loadTables(database);
  }
  expanded.value = next;
}

function openTable(database: string, table: DbTable): void {
  currentDatabase.value = database;
  const existing = tabs.value.find(
    (tab) => tab.kind === "table" && tab.database === database && tab.table === table.name,
  );
  if (existing) {
    activeTabId.value = existing.id;
    return;
  }
  const tab: DbTab = {
    id: `table-${database}-${table.name}-${Date.now().toString(36)}`,
    kind: "table",
    title: table.name,
    database,
    table: table.name,
  };
  tabs.value = [...tabs.value, tab];
  activeTabId.value = tab.id;
}

function closeTab(tabId: string): void {
  const index = tabs.value.findIndex((tab) => tab.id === tabId);
  if (index === -1) return;
  const next = tabs.value.filter((tab) => tab.id !== tabId);
  if (!next.length) {
    const tab = newSqlTab();
    tabs.value = [tab];
    activeTabId.value = tab.id;
    return;
  }
  tabs.value = next;
  if (activeTabId.value === tabId) {
    activeTabId.value = next[Math.max(0, index - 1)]?.id ?? next[0].id;
  }
}

function selectTab(tab: DbTab): void {
  activeTabId.value = tab.id;
  if (tab.database) currentDatabase.value = tab.database;
}

watch(
  () => active.value?.id,
  async () => {
    databases.value = [];
    treeError.value = null;
    for (const key of Object.keys(tablesByDb)) delete tablesByDb[key];
    expanded.value = new Set();
    currentDatabase.value = active.value?.database || null;
    resetTabs();
    if (connected.value) await loadTree();
  },
);

async function importSql(): Promise<void> {
  if (!connected.value || !activeSessionId.value) return;
  const path = await ipc.pickFile([
    { name: "SQL", extensions: ["sql"] },
    { name: t("database.allFiles"), extensions: ["*"] },
  ]);
  if (!path) return;
  if (!window.confirm(t("database.importConfirm"))) return;
  try {
    const result = await ipc.toolDbImportSql({
      sessionId: activeSessionId.value,
      database: currentDatabase.value ?? undefined,
      filePath: path,
      stopOnError: true,
    });
    if (result.failed) {
      toast.warning(
        t("database.importSuccess", {
          executed: result.executed,
          failed: result.failed,
        }),
        { description: result.errors[0] },
      );
    } else {
      toast.success(
        t("database.importSuccess", {
          executed: result.executed,
          failed: result.failed,
        }),
      );
    }
    await loadTree();
  } catch (cause: unknown) {
    toast.error(t("database.importFailed"), {
      description: toolErrorText(t, cause),
    });
  }
}

function openExport(): void {
  if (!connected.value) return;
  exportOpen.value = true;
}

function openCompare(): void {
  compareOpen.value = true;
}

function openCreateDatabase(): void {
  profileMenu.value = null;
  if (!connected.value) {
    toast.info(t("database.connectFirst"));
    return;
  }
  if (active.value?.engine !== "mysql") {
    toast.info(t("database.sqliteCreateUnsupported"));
    return;
  }
  createOpen.value = true;
}

async function onDatabaseCreated(name: string): Promise<void> {
  await loadTree();
  const next = new Set(expanded.value);
  next.add(name);
  expanded.value = next;
  currentDatabase.value = name;
  if (!tablesByDb[name]) await loadTables(name);
}

function openProfileMenu(event: MouseEvent, profileId: string): void {
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - 190));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - 120));
  profileMenu.value = { x, y, profileId };
}

function profileCanCreate(profileId: string): boolean {
  const profile = db.getProfile(profileId);
  return (
    Boolean(profile) &&
    profileId === active.value?.id &&
    profile?.engine === "mysql" &&
    connected.value
  );
}

function createFromProfileMenu(): void {
  const profileId = profileMenu.value?.profileId;
  if (profileId && !profileCanCreate(profileId)) {
    profileMenu.value = null;
    openCreateDatabase();
    return;
  }
  openCreateDatabase();
}

onMounted(async () => {
  await db.init();
  if (!db.activeId && db.profiles.length) db.activeId = db.profiles[0].id;
  resetTabs();
  if (isDemoMode && !db.profiles.length) {
    const mysql = db.addProfile("mysql");
    db.updateProfile(mysql.id, {
      name: "Demo MySQL",
      host: "demo.local",
      username: "demo",
      database: "shop",
    });
    db.passwords[mysql.id] = "demo";
    const sqlite = db.addProfile("sqlite");
    db.updateProfile(sqlite.id, {
      name: "Demo SQLite",
      filePath: "demo-shop.sqlite",
      create: true,
    });
    db.setStatus(sqlite.id, "disconnected");
    db.activeId = mysql.id;
    await connectProfile(mysql.id).catch(() => undefined);
  } else if (connected.value) {
    await loadTree();
  }
});
</script>

<template>
  <div class="flex min-h-0 min-w-0 flex-1 gap-3 p-3">
    <aside class="flex w-[272px] shrink-0 flex-col rounded-xl border border-hairline bg-well-soft">
      <div class="flex items-center justify-between border-b border-hairline px-3 py-2">
        <span class="text-[11px] font-medium">{{ t("database.connections") }}</span>
        <Button
          variant="ghost"
          size="sm"
          class="h-6 gap-1 px-1.5 text-[10.5px] text-muted-foreground"
          @click="addConnection"
        >
          <Plus class="size-3" />
          {{ t("database.addConnection") }}
        </Button>
      </div>

      <div
        class="scrollbar-thin max-h-[210px] shrink-0 space-y-1 overflow-y-auto border-b border-hairline p-2"
      >
        <button
          v-for="profile in db.profiles"
          :key="profile.id"
          type="button"
          class="w-full rounded-lg border px-2.5 py-1.5 text-left transition-colors"
          :class="
            profile.id === db.activeId
              ? 'border-rx/30 bg-rx/10'
              : 'border-transparent hover:border-hairline hover:bg-overlay-1'
          "
          @click="db.activeId = profile.id"
          @contextmenu.prevent="openProfileMenu($event, profile.id)"
        >
          <div class="flex items-center gap-1.5">
            <span
              class="size-1.5 shrink-0 rounded-full"
              :class="{
                'bg-signal': db.statuses[profile.id] === 'connected',
                'bg-warn animate-pulse': db.statuses[profile.id] === 'connecting',
                'bg-error': db.statuses[profile.id] === 'error',
                'bg-muted-foreground/40': !db.statuses[profile.id],
              }"
            />
            <Database v-if="profile.engine === 'mysql'" class="size-3 shrink-0 text-rx" />
            <FilePlus2 v-else class="size-3 shrink-0 text-sim" />
            <span class="min-w-0 flex-1 truncate text-[11.5px] font-medium">{{
              profile.name
            }}</span>
          </div>
          <p class="numeric mt-0.5 truncate text-[9.5px] text-muted-foreground">
            {{
              profile.engine === "mysql"
                ? `${profile.username}@${profile.host}:${profile.port}`
                : profile.filePath || "—"
            }}
          </p>
        </button>
        <p
          v-if="!db.profiles.length"
          class="px-2 py-4 text-center text-[10px] text-muted-foreground"
        >
          {{ t("database.noConnections") }}
        </p>
      </div>

      <div v-if="active" class="space-y-1.5 border-b border-hairline px-2.5 py-2">
        <div class="flex items-center gap-1.5 text-[10px]">
          <span class="flex items-center gap-1" :class="statusTone[status]">
            <span
              class="status-dot scale-75"
              :class="status === 'connected' || status === 'connecting' ? 'status-dot-live' : ''"
            />
            {{ t(`database.statuses.${status}`) }}
          </span>
          <span v-if="version" class="numeric truncate text-muted-foreground" :title="version">
            {{ version }}
          </span>
        </div>
        <div class="flex flex-wrap items-center gap-1">
          <Button
            v-if="db.isRunning(active.id)"
            variant="outline"
            size="sm"
            class="h-6 gap-1 border-warn/25 bg-warn/10 px-1.5 text-[9.5px] text-warn"
            :disabled="busyId === active.id"
            @click="disconnectProfile"
          >
            <Power class="size-2.5" />
            {{ t("database.disconnect") }}
          </Button>
          <Button
            v-else
            size="sm"
            class="h-6 gap-1 px-1.5 text-[9.5px]"
            :disabled="busyId === active.id"
            @click="connectProfile(active.id)"
          >
            <Plug class="size-2.5" />
            {{ busyId === active.id ? t("database.connecting") : t("database.connect") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-6 gap-1 px-1.5 text-[9.5px] text-muted-foreground"
            @click="editConnection"
          >
            <Settings2 class="size-2.5" />
            {{ t("database.edit") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-6 gap-1 px-1.5 text-[9.5px] text-muted-foreground"
            @click="removeProfile"
          >
            <Trash2 class="size-2.5" />
            {{ t("database.delete") }}
          </Button>
        </div>
      </div>

      <div class="flex items-center gap-1 border-b border-hairline px-2.5 py-1.5">
        <span class="text-[10px] font-medium uppercase tracking-wider text-muted-foreground">
          {{ t("database.objects") }}
        </span>
        <Button
          variant="ghost"
          size="sm"
          class="ml-auto h-6 gap-1 px-1.5 text-[9.5px] text-muted-foreground"
          :disabled="!connected || active?.engine !== 'mysql'"
          :title="
            active?.engine === 'mysql'
              ? t('database.createDatabase')
              : t('database.sqliteCreateUnsupported')
          "
          @click="openCreateDatabase"
        >
          <DatabaseZap class="size-3" />
          {{ t("database.createDatabase") }}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          class="size-6 text-muted-foreground"
          :disabled="!connected || treeLoading"
          :title="t('database.refresh')"
          @click="loadTree"
        >
          <RefreshCw class="size-3" :class="{ 'animate-spin': treeLoading }" />
        </Button>
      </div>

      <div class="scrollbar-thin min-h-0 flex-1 overflow-y-auto p-1.5">
        <p v-if="treeError" class="px-2 py-1.5 text-[10px] text-error">{{ treeError }}</p>
        <p v-else-if="!connected" class="px-2 py-6 text-center text-[10px] text-muted-foreground">
          {{ t("database.connectFirst") }}
        </p>
        <p
          v-else-if="treeLoading && !databases.length"
          class="px-2 py-6 text-center text-[10px] text-muted-foreground"
        >
          {{ t("database.loading") }}
        </p>
        <template v-else>
          <div v-for="database in databases" :key="database.name">
            <button
              type="button"
              class="flex w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-left text-[10.5px] hover:bg-overlay-1"
              @click="toggleDatabase(database.name)"
            >
              <ChevronRight
                v-if="!expanded.has(database.name)"
                class="size-3 shrink-0 text-muted-foreground"
              />
              <ChevronDown v-else class="size-3 shrink-0 text-muted-foreground" />
              <Database class="size-3 shrink-0 text-rx" />
              <span class="min-w-0 flex-1 truncate font-medium">{{ database.name }}</span>
              <span class="numeric text-[9px] text-muted-foreground">
                {{ tablesByDb[database.name]?.length ?? "" }}
              </span>
            </button>
            <div
              v-if="expanded.has(database.name)"
              class="ml-4 space-y-0.5 border-l border-hairline pl-1.5"
            >
              <button
                v-for="table in tablesByDb[database.name] ?? []"
                :key="table.name"
                type="button"
                class="flex w-full items-center gap-1.5 rounded px-1.5 py-1 text-left text-[10px] text-muted-foreground hover:bg-overlay-1 hover:text-foreground"
                @click="openTable(database.name, table)"
              >
                <Eye v-if="table.kind === 'view'" class="size-3 shrink-0 text-sim" />
                <Table2 v-else class="size-3 shrink-0 text-rx" />
                <span class="min-w-0 flex-1 truncate">{{ table.name }}</span>
              </button>
              <p
                v-if="tablesByDb[database.name] && !tablesByDb[database.name].length"
                class="px-1.5 py-1 text-[9.5px] text-muted-foreground"
              >
                {{ t("database.noTables") }}
              </p>
            </div>
          </div>
        </template>
      </div>
    </aside>

    <div v-if="active" class="flex min-w-0 flex-1 flex-col gap-2">
      <div
        class="flex flex-wrap items-center gap-2 rounded-xl border border-hairline bg-well-soft px-3 py-1.5"
      >
        <span
          class="flex size-7 items-center justify-center rounded-lg border border-rx/25 bg-rx/10 text-rx"
        >
          <Database class="size-3.5" />
        </span>
        <div class="min-w-0">
          <p class="truncate text-[12px] font-medium">{{ active.name }}</p>
          <p class="numeric truncate text-[9.5px] text-muted-foreground">
            {{ active.engine.toUpperCase() }}
            <span v-if="version"> · {{ version }}</span>
            <span v-if="currentDatabase"> · {{ currentDatabase }}</span>
          </p>
        </div>
        <span
          class="ml-auto rounded border border-hairline px-1.5 py-0.5 text-[9px]"
          :class="statusTone[status]"
        >
          {{ t(`database.statuses.${status}`) }}
        </span>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-1.5 text-[10px] text-muted-foreground"
          :disabled="!connected"
          @click="importSql"
        >
          <FileUp class="size-3" />
          {{ t("database.importSql") }}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-1.5 text-[10px] text-muted-foreground"
          :disabled="!connected"
          @click="openExport"
        >
          <FileCode2 class="size-3" />
          {{ t("database.exportSql") }}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          class="h-7 gap-1 px-1.5 text-[10px] text-muted-foreground"
          @click="openCompare"
        >
          <GitCompare class="size-3" />
          {{ t("database.compare") }}
        </Button>
      </div>

      <div
        class="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-hairline bg-well-soft"
      >
        <div class="flex items-center gap-1 overflow-x-auto border-b border-hairline px-2 py-1.5">
          <button
            v-for="tab in tabs"
            :key="tab.id"
            type="button"
            class="group flex shrink-0 items-center gap-1.5 rounded-md border px-2 py-1 text-[10.5px] transition-colors"
            :class="
              tab.id === activeTabId
                ? 'border-rx/30 bg-rx/10 text-rx'
                : 'border-transparent text-muted-foreground hover:bg-overlay-1 hover:text-foreground'
            "
            @click="selectTab(tab)"
          >
            <Table2 v-if="tab.kind === 'table'" class="size-3" />
            <Database v-else class="size-3" />
            <span class="max-w-[160px] truncate">{{ tab.title }}</span>
            <span
              class="rounded p-0.5 text-muted-foreground opacity-0 transition-opacity hover:bg-overlay-2 hover:text-foreground group-hover:opacity-100"
              @click.stop="closeTab(tab.id)"
            >
              <X class="size-2.5" />
            </span>
          </button>
          <Button
            variant="ghost"
            size="icon-xs"
            class="size-6 shrink-0 text-muted-foreground"
            :title="t('database.newQuery')"
            @click="addQueryTab"
          >
            <Plus class="size-3" />
          </Button>
        </div>

        <div class="relative min-h-0 flex-1 p-2">
          <div v-show="connected" class="flex h-full min-h-0 flex-col">
            <template v-for="tab in tabs" :key="tab.id">
              <div v-show="tab.id === activeTabId" class="flex min-h-0 flex-1 flex-col">
                <DatabaseQueryTab
                  v-if="tab.kind === 'sql'"
                  :session-id="activeSessionId ?? ''"
                  :database="currentDatabase ?? undefined"
                  :connected="connected"
                />
                <DatabaseTableTab
                  v-else
                  :session-id="activeSessionId ?? ''"
                  :database="tab.database"
                  :table="tab.table ?? ''"
                  :connected="connected"
                  :engine="active.engine"
                />
              </div>
            </template>
          </div>
          <div
            v-if="!connected"
            class="flex h-full min-h-[260px] flex-col items-center justify-center gap-2 text-center"
          >
            <span
              class="flex size-10 items-center justify-center rounded-xl border border-rx/25 bg-rx/10 text-rx"
            >
              <Database class="size-5" />
            </span>
            <p class="text-[12px] font-medium">{{ t("database.notConnected") }}</p>
            <p class="max-w-[340px] text-[10.5px] text-muted-foreground">
              {{ t("database.connectHint") }}
            </p>
            <Button size="sm" class="gap-1 text-[10.5px]" @click="connectProfile(active.id)">
              <Plug class="size-3" />
              {{ t("database.connect") }}
            </Button>
          </div>
        </div>
      </div>
    </div>

    <div
      v-else
      class="flex flex-1 items-center justify-center rounded-xl border border-dashed border-hairline text-[11px] text-muted-foreground"
    >
      {{ t("database.selectOrCreate") }}
    </div>

    <DatabaseConnectionDialog
      v-model:open="dialogOpen"
      :profile-id="editProfileId"
      @connect="connectProfile"
    />
    <DatabaseExportDialog
      v-model:open="exportOpen"
      :session-id="activeSessionId"
      :database="currentDatabase"
    />
    <DatabaseCompareDialog v-model:open="compareOpen" />
    <DatabaseCreateDialog
      v-model:open="createOpen"
      :session-id="activeSessionId ?? ''"
      @created="onDatabaseCreated"
    />

    <template v-if="profileMenu">
      <div
        class="fixed inset-0 z-40"
        @click="profileMenu = null"
        @contextmenu.prevent="profileMenu = null"
      />
      <div
        class="fixed z-50 w-[176px] overflow-hidden rounded-lg border border-hairline-strong bg-[color:var(--glass-strong)] py-1 text-[11px] shadow-2xl shadow-black/40 backdrop-blur-xl"
        :style="{ left: `${profileMenu.x}px`, top: `${profileMenu.y}px` }"
      >
        <button
          type="button"
          class="block w-full px-3 py-1.5 text-left text-[11px] text-foreground hover:bg-overlay-1 disabled:cursor-not-allowed disabled:opacity-40"
          :disabled="!profileCanCreate(profileMenu.profileId)"
          @click="createFromProfileMenu"
        >
          {{ t("database.createDatabaseMenu") }}
        </button>
      </div>
    </template>
  </div>
</template>
