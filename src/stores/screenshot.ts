import { isTauri } from "@tauri-apps/api/core";
import { PhysicalPosition, PhysicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";
import { useLocalStorage } from "@vueuse/core";
import { defineStore } from "pinia";
import { ref } from "vue";
import { ipc } from "@/lib/ipc";
import type { ScreenshotCapture } from "@/types/tools";
import { toToolError } from "@/types/tools";

interface WindowSnapshot {
  size: PhysicalSize;
  position: PhysicalPosition;
  fullscreen: boolean;
  alwaysOnTop: boolean;
  decorated: boolean;
}

export const useScreenshotStore = defineStore("screenshot", () => {
  const hotkey = useLocalStorage("mt.screenshot-hotkey", "Ctrl+Shift+A");
  const active = ref(false);
  const busy = ref(false);
  const capture = ref<ScreenshotCapture | null>(null);
  const hotkeyError = ref<string | null>(null);
  let snapshot: WindowSnapshot | null = null;
  let registered = false;
  let activeHotkey: string | null = null;
  let domListenerAttached = false;

  async function start(): Promise<void> {
    if (!isTauri() || active.value || busy.value) return;
    busy.value = true;
    const window = getCurrentWindow();
    try {
      snapshot = {
        size: await window.innerSize(),
        position: await window.outerPosition(),
        fullscreen: await window.isFullscreen(),
        alwaysOnTop: await window.isAlwaysOnTop(),
        decorated: await window.isDecorated(),
      };
      await window.hide();
      await new Promise((resolve) => setTimeout(resolve, 260));
      const shot = await ipc.toolScreenshotCapture();
      await window.setDecorations(false);
      await window.setFullscreen(false);
      await window.setAlwaysOnTop(true);
      await window.setPosition(new PhysicalPosition(shot.x, shot.y));
      await window.setSize(new PhysicalSize(shot.width, shot.height));
      await window.show();
      await window.setFocus();
      capture.value = shot;
      active.value = true;
    } catch (cause: unknown) {
      await restoreWindow(window);
      throw cause;
    } finally {
      busy.value = false;
    }
  }

  async function restoreWindow(window = getCurrentWindow()): Promise<void> {
    const saved = snapshot;
    snapshot = null;
    if (!saved) return;
    await window.setFullscreen(false).catch(() => undefined);
    await window.setDecorations(saved.decorated).catch(() => undefined);
    await window.setAlwaysOnTop(saved.alwaysOnTop).catch(() => undefined);
    await window.setSize(saved.size).catch(() => undefined);
    await window.setPosition(saved.position).catch(() => undefined);
    if (saved.fullscreen) {
      await window.setFullscreen(true).catch(() => undefined);
    }
    await window.show().catch(() => undefined);
    await window.setFocus().catch(() => undefined);
  }

  async function finish(): Promise<void> {
    active.value = false;
    capture.value = null;
    await restoreWindow();
  }

  async function cancel(): Promise<void> {
    await finish();
  }

  function matchesHotkey(event: KeyboardEvent, value: string): boolean {
    const parts = value
      .split("+")
      .map((part) => part.trim().toLowerCase())
      .filter(Boolean);
    const key = parts.pop();
    if (!key) return false;
    const wantsCtrl =
      parts.includes("ctrl") ||
      parts.includes("control") ||
      parts.includes("commandorcontrol") ||
      parts.includes("cmdorcontrol");
    const wantsShift = parts.includes("shift");
    const wantsAlt = parts.includes("alt") || parts.includes("option");
    const wantsMeta = parts.includes("super") || parts.includes("meta") || parts.includes("cmd");
    if (event.ctrlKey !== wantsCtrl || event.shiftKey !== wantsShift) return false;
    if (event.altKey !== wantsAlt || event.metaKey !== wantsMeta) return false;
    const pressed = event.key.toLowerCase();
    if (pressed === key) return true;
    if (key === "space" && pressed === " ") return true;
    return event.code.toLowerCase() === key;
  }

  function onDomKeyDown(event: KeyboardEvent): void {
    if (event.repeat || active.value || busy.value) return;
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.tagName === "SELECT" ||
        target.isContentEditable)
    ) {
      return;
    }
    if (!matchesHotkey(event, hotkey.value)) return;
    event.preventDefault();
    void start().catch((cause: unknown) => {
      hotkeyError.value = toToolError(cause).detail;
    });
  }

  function shortcutHandler(event: { state: "Pressed" | "Released" }): void {
    if (event.state === "Pressed") {
      void start().catch((cause: unknown) => {
        hotkeyError.value = toToolError(cause).detail;
      });
    }
  }

  async function applyHotkey(): Promise<string | null> {
    if (!isTauri()) return null;
    const value = hotkey.value.trim();
    if (!value) {
      hotkeyError.value = "hotkeyEmpty";
      return hotkeyError.value;
    }
    const previous = activeHotkey;
    try {
      await unregisterAll();
      await register(value, shortcutHandler);
      registered = true;
      activeHotkey = value;
      hotkeyError.value = null;
      return null;
    } catch (cause: unknown) {
      registered = false;
      activeHotkey = null;
      if (previous) {
        await register(previous, shortcutHandler).catch(() => undefined);
        activeHotkey = previous;
        hotkey.value = previous;
      }
      hotkeyError.value = toToolError(cause).detail;
      return hotkeyError.value;
    }
  }

  async function initHotkey(): Promise<void> {
    if (!isTauri()) return;
    if (!domListenerAttached && typeof window !== "undefined") {
      window.addEventListener("keydown", onDomKeyDown);
      domListenerAttached = true;
    }
    if (registered) return;
    await applyHotkey().catch(() => undefined);
  }

  async function shutdown(): Promise<void> {
    if (!isTauri()) return;
    if (domListenerAttached && typeof window !== "undefined") {
      window.removeEventListener("keydown", onDomKeyDown);
      domListenerAttached = false;
    }
    await unregisterAll().catch(() => undefined);
    registered = false;
    activeHotkey = null;
  }

  return {
    hotkey,
    active,
    busy,
    capture,
    hotkeyError,
    start,
    finish,
    cancel,
    applyHotkey,
    initHotkey,
    shutdown,
  };
});
