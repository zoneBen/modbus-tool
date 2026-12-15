import type { useSshStore } from "@/stores/ssh";
import type { SshProfile } from "@/stores/ssh";
import type { AutomationHostInput, AutomationProjectHost } from "@/types/automation";

type SshStore = ReturnType<typeof useSshStore>;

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
 * Resolve a project host snapshot against the live SSH profile list, so that
 * edits to host/username/code are picked up automatically while credentials
 * stay in the encrypted SSH secret store.
 */
export function hostInputFromProject(
  projectHost: AutomationProjectHost,
  ssh: SshStore,
): AutomationHostInput {
  const profile = projectHost.profileId
    ? ssh.profiles.find((item) => item.id === projectHost.profileId)
    : undefined;
  if (profile) {
    const input = hostInputFromProfile(profile, ssh);
    return {
      ...input,
      code: projectHost.code?.trim() || input.code,
    };
  }
  return {
    profileId: projectHost.profileId,
    name: projectHost.name,
    ip: projectHost.ip,
    port: projectHost.port || 22,
    username: projectHost.username,
    auth: projectHost.auth === "key" ? "key" : "password",
    password: projectHost.auth !== "key" ? (ssh.passwords[projectHost.profileId] ?? "") : undefined,
    keyPath: projectHost.auth === "key" ? projectHost.keyPath : undefined,
    keyPassphrase:
      projectHost.auth === "key" ? (ssh.passphrases[projectHost.profileId] ?? "") : undefined,
    code: projectHost.code?.trim() || "888888",
  };
}
