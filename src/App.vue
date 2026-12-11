<script setup lang="ts">
import { onBeforeUnmount, onMounted, watchEffect } from "vue";
import AppShell from "@/components/layout/AppShell.vue";
import ScreenshotOverlay from "@/components/screenshot/ScreenshotOverlay.vue";
import { Toaster } from "@/components/ui/sonner";
import { useScreenshotStore } from "@/stores/screenshot";
import { useSettingsStore } from "@/stores/settings";

const settings = useSettingsStore();
const screenshot = useScreenshotStore();

watchEffect(() => settings.applyTheme());

onMounted(() => {
  void screenshot.initHotkey();
});

onBeforeUnmount(() => {
  void screenshot.shutdown();
});
</script>

<template>
  <AppShell />
  <ScreenshotOverlay v-if="screenshot.active" />
  <Toaster position="bottom-right" :theme="settings.resolvedTheme" :duration="2600" />
</template>
