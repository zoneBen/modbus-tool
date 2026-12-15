import { ipc } from "@/lib/ipc";
import type { SshProfile, useSshStore } from "@/stores/ssh";
import type { AutomationHostInput, AutomationProjectHost } from "@/types/automation";

type SshStore = ReturnType<typeof useSshStore>;

export const MANUAL_HOST_PREFIX = "manual-";

export function createManualHostId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return `${MANUAL_HOST_PREFIX}${crypto.randomUUID()}`;
  }
  return `${MANUAL_HOST_PREFIX}${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export function manualHostSecretKey(profileId: string, kind: "password" | "passphrase"): string {
  return `automation:host:${profileId}:${kind}`;
}

export async function loadManualHostSecret(
  profileId: string,
  kind: "password" | "passphrase",
): Promise<string> {
  return (await ipc.secretLoad(manualHostSecretKey(profileId, kind)).catch(() => null)) ?? "";
}

export async function saveManualHostSecret(
  profileId: string,
  kind: "password" | "passphrase",
  value: string,
): Promise<void> {
  const key = manualHostSecretKey(profileId, kind);
  if (value) await ipc.secretSave(key, value);
  else await ipc.secretDelete(key).catch(() => undefined);
}

export async function deleteManualHostSecrets(profileId: string): Promise<void> {
  await ipc.secretDelete(manualHostSecretKey(profileId, "password")).catch(() => undefined);
  await ipc.secretDelete(manualHostSecretKey(profileId, "passphrase")).catch(() => undefined);
}

/** Convert an SSH profile + its stored credentials into a task host input. */
export function hostInputFromProfile(profile: SshProfile, ssh: SshStore): AutomationHostInput {
  return {
    profileId: profile.id,
    name: profile.name,
    ip: profile.host.trim(),
    port: profile.port || 22,
    username: profile.username.trim(),
    auth: profile.auth,
    password: profile.auth === "password" ? (ssh.passwords[profile.id] ?? "") : undefined,
    keyPath: profile.auth === "key" ? profile.keyPath.trim() : undefined,
    keyPassphrase: profile.auth === "key" ? (ssh.passphrases[profile.id] ?? "") : undefined,
    code: profile.code?.trim() || "888888",
  };
}

/**
 * Resolve a project host snapshot against the live SSH profile list first.
 * Manually added project hosts fall back to their own encrypted secrets under
 * `automation:host:{profileId}:{kind}`.
 */
export async function resolveProjectHostInput(
  projectHost: AutomationProjectHost,
  ssh: SshStore,
): Promise<AutomationHostInput> {
  const profile = projectHost.profileId
    ? ssh.profiles.find((item) => item.id === projectHost.profileId)
    : undefined;
  if (profile) {
    const input = hostInputFromProfile(profile, ssh);
    return {
      ...input,
      code: projectHost.code?.trim() || input.code,
      name: projectHost.name || input.name,
    };
  }
  const isKey = projectHost.auth === "key";
  const password = isKey
    ? undefined
    : (ssh.passwords[projectHost.profileId] ??
      (await loadManualHostSecret(projectHost.profileId, "password")));
  const keyPassphrase = isKey
    ? (ssh.passphrases[projectHost.profileId] ??
      (await loadManualHostSecret(projectHost.profileId, "passphrase")))
    : undefined;
  return {
    profileId: projectHost.profileId,
    name: projectHost.name || projectHost.ip,
    ip: projectHost.ip.trim(),
    port: projectHost.port || 22,
    username: projectHost.username.trim(),
    auth: isKey ? "key" : "password",
    password,
    keyPath: isKey ? projectHost.keyPath.trim() : undefined,
    keyPassphrase,
    code: projectHost.code?.trim() || "888888",
  };
}
