import { defineStore } from "pinia";
import { reactive, ref, watch } from "vue";
import { ipc } from "@/lib/ipc";
import { toToolError } from "@/types/tools";
import type { DbConnectionState, DbEngine } from "@/types/database";

const STORAGE_KEY = "mt.database.v1";

export interface DbProfile {
  id: string;
  name: string;
  engine: DbEngine;
  host: string;
  port: number;
  username: string;
  database: string;
  filePath: string;
  create: boolean;
  tls: boolean;
  savePassword: boolean;
}

interface PersistedDatabase {
  version: 1;
  profiles: DbProfile[];
  activeId: string | null;
}

function newId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `db-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

export function defaultDbProfile(engine: DbEngine, index: number): DbProfile {
  return {
    id: newId(),
    name: engine === "mysql" ? `MySQL ${index}` : `SQLite ${index}`,
    engine,
    host: "127.0.0.1",
    port: 3306,
    username: "root",
    database: "",
    filePath: "",
    create: false,
    tls: false,
    savePassword: true,
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function sanitizeProfile(value: unknown): DbProfile | null {
  if (!isRecord(value) || typeof value.id !== "string") return null;
  const engine: DbEngine = value.engine === "sqlite" ? "sqlite" : "mysql";
  return {
    id: value.id,
    name: typeof value.name === "string" ? value.name : "Database",
    engine,
    host: typeof value.host === "string" ? value.host : "127.0.0.1",
    port: typeof value.port === "number" ? Math.min(65_535, Math.max(1, value.port)) : 3306,
    username: typeof value.username === "string" ? value.username : "root",
    database: typeof value.database === "string" ? value.database : "",
    filePath: typeof value.filePath === "string" ? value.filePath : "",
    create: value.create === true,
    tls: value.tls === true,
    savePassword: value.savePassword !== false,
  };
}

function load(): PersistedDatabase {
  if (typeof localStorage === "undefined") return { version: 1, profiles: [], activeId: null };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { version: 1, profiles: [], activeId: null };
    const parsed = JSON.parse(raw) as Partial<PersistedDatabase>;
    const profiles = Array.isArray(parsed.profiles)
      ? parsed.profiles.map(sanitizeProfile).filter((item): item is DbProfile => !!item)
      : [];
    const activeId =
      typeof parsed.activeId === "string" && profiles.some((item) => item.id === parsed.activeId)
        ? parsed.activeId
        : (profiles[0]?.id ?? null);
    return { version: 1, profiles, activeId };
  } catch {
    return { version: 1, profiles: [], activeId: null };
  }
}

export const useDatabaseStore = defineStore("database", () => {
  const initial = load();
  const profiles = ref<DbProfile[]>(initial.profiles);
  const activeId = ref<string | null>(initial.activeId);
  const statuses = reactive<Record<string, "connecting" | "connected" | "disconnected" | "error">>(
    {},
  );
  const details = reactive<Record<string, string | null>>({});
  const sessionIds = reactive<Record<string, string | null>>({});
  const serverVersions = reactive<Record<string, string | null>>({});
  const connectedAt = reactive<Record<string, number>>({});
  const passwords = reactive<Record<string, string>>({});
  let initialized = false;

  function persist(): void {
    if (typeof localStorage === "undefined") return;
    const payload: PersistedDatabase = {
      version: 1,
      profiles: profiles.value,
      activeId: activeId.value,
    };
    localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
  }

  watch([profiles, activeId], persist, { deep: true });

  function getProfile(profileId: string | null): DbProfile | undefined {
    return profileId ? profiles.value.find((profile) => profile.id === profileId) : undefined;
  }

  function setStatus(
    profileId: string,
    status: "connecting" | "connected" | "disconnected" | "error",
    detail: string | null = null,
  ): void {
    statuses[profileId] = status;
    details[profileId] = detail;
  }

  function addProfile(engine: DbEngine = "mysql"): DbProfile {
    const profile = defaultDbProfile(engine, profiles.value.length + 1);
    profiles.value = [...profiles.value, profile];
    activeId.value = profile.id;
    setStatus(profile.id, "disconnected");
    return profile;
  }

  function updateProfile(profileId: string, patch: Partial<DbProfile>): void {
    profiles.value = profiles.value.map((profile) =>
      profile.id === profileId ? { ...profile, ...patch, id: profile.id } : profile,
    );
  }

  function isRunning(profileId: string): boolean {
    const status = statuses[profileId];
    return status === "connecting" || status === "connected";
  }

  function credentialKey(profileId: string): string {
    return `db:${profileId}:password`;
  }

  async function hydrateSecrets(): Promise<void> {
    for (const profile of profiles.value) {
      if (!profile.savePassword || passwords[profile.id]) continue;
      const value = await ipc.secretLoad(credentialKey(profile.id)).catch(() => null);
      if (value) passwords[profile.id] = value;
    }
  }

  async function persistCredential(profileId: string): Promise<void> {
    const profile = getProfile(profileId);
    if (!profile) return;
    const value = passwords[profileId] ?? "";
    if (profile.savePassword && value) {
      await ipc.secretSave(credentialKey(profileId), value);
    } else {
      await ipc.secretDelete(credentialKey(profileId));
    }
  }

  async function syncSessions(): Promise<void> {
    const states = await ipc.toolDbList();
    for (const state of states) {
      const profile =
        profiles.value.find((item) => sessionIds[item.id] === state.sessionId) ??
        profiles.value.find(
          (item) =>
            !sessionIds[item.id] &&
            item.engine === state.engine &&
            (item.engine === "sqlite"
              ? item.filePath === state.filePath
              : item.host === state.host &&
                item.port === state.port &&
                item.database === (state.database ?? "")),
        );
      if (!profile) continue;
      sessionIds[profile.id] = state.sessionId;
      serverVersions[profile.id] = state.serverVersion ?? null;
      connectedAt[profile.id] = state.connectedAtMs;
      setStatus(profile.id, "connected", state.detail ?? null);
    }
  }

  async function init(): Promise<void> {
    if (initialized) return;
    initialized = true;
    await syncSessions().catch(() => undefined);
    await hydrateSecrets().catch(() => undefined);
  }

  async function connect(profileId: string): Promise<DbConnectionState> {
    const profile = getProfile(profileId);
    if (!profile) throw { code: "dbInvalidProfile", detail: "Database profile not found" };
    setStatus(profileId, "connecting");
    details[profileId] = null;
    try {
      if (profile.savePassword && !passwords[profileId]) {
        const saved = await ipc.secretLoad(credentialKey(profileId)).catch(() => null);
        if (saved) passwords[profileId] = saved;
      }
      const state = await ipc.toolDbConnect({
        engine: profile.engine,
        name: profile.name,
        host: profile.host.trim(),
        port: profile.port,
        username: profile.username.trim(),
        password: passwords[profileId] || undefined,
        database: profile.database.trim(),
        filePath: profile.filePath.trim(),
        create: profile.create,
        tls: profile.tls,
        timeoutMs: 30_000,
      });
      sessionIds[profileId] = state.sessionId;
      serverVersions[profileId] = state.serverVersion ?? null;
      connectedAt[profileId] = state.connectedAtMs;
      setStatus(profileId, "connected", state.detail ?? null);
      await persistCredential(profileId).catch(() => undefined);
      return state;
    } catch (cause: unknown) {
      const error = toToolError(cause);
      setStatus(profileId, "error", `${error.code}: ${error.detail}`);
      throw cause;
    }
  }

  async function disconnect(profileId: string): Promise<boolean> {
    const sessionId = sessionIds[profileId];
    if (!sessionId) {
      setStatus(profileId, "disconnected");
      return false;
    }
    const result = await ipc.toolDbDisconnect(sessionId);
    setStatus(profileId, "disconnected");
    return result;
  }

  async function removeProfile(profileId: string): Promise<void> {
    await disconnect(profileId).catch(() => undefined);
    await ipc.secretDelete(credentialKey(profileId)).catch(() => undefined);
    profiles.value = profiles.value.filter((profile) => profile.id !== profileId);
    delete statuses[profileId];
    delete details[profileId];
    delete sessionIds[profileId];
    delete serverVersions[profileId];
    delete connectedAt[profileId];
    delete passwords[profileId];
    if (activeId.value === profileId) activeId.value = profiles.value[0]?.id ?? null;
  }

  return {
    profiles,
    activeId,
    statuses,
    details,
    sessionIds,
    serverVersions,
    connectedAt,
    passwords,
    init,
    syncSessions,
    hydrateSecrets,
    persistCredential,
    getProfile,
    addProfile,
    updateProfile,
    removeProfile,
    setStatus,
    isRunning,
    connect,
    disconnect,
  };
});
