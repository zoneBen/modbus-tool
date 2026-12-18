<script setup lang="ts">
import {
  BellRing,
  Camera,
  Database,
  Download,
  Info,
  LayoutDashboard,
  ListChecks,
  Moon,
  Network,
  Radar,
  Radio,
  ScanLine,
  Server,
  Settings2,
  ShieldCheck,
  Sparkles,
  Sun,
  Terminal,
  Upload,
  Wrench,
} from "@lucide/vue";
import { useI18n } from "vue-i18n";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip";
import { useAlertsStore } from "@/stores/alerts";
import { useNetworkStore } from "@/stores/network";
import { useScansStore } from "@/stores/scans";
import { useSettingsStore } from "@/stores/settings";

type RailView =
  | "workspace"
  | "ai"
  | "network"
  | "scan"
  | "alerts"
  | "networkTools"
  | "devTools"
  | "securityTools"
  | "ssh"
  | "automation"
  | "database"
  | "mqtt"
  | "fileserver"
  | "screenshot"
  | "settings"
  | "about";

withDefaults(
  defineProps<{
    activeView?: RailView;
  }>(),
  { activeView: "workspace" },
);

const emit = defineEmits<{
  (event: "open-workspace"): void;
  (event: "open-ai"): void;
  (event: "open-settings"): void;
  (event: "open-network"): void;
  (event: "open-scan"): void;
  (event: "open-alerts"): void;
  (event: "open-network-tools"): void;
  (event: "open-dev-tools"): void;
  (event: "open-security-tools"): void;
  (event: "open-ssh"): void;
  (event: "open-automation"): void;
  (event: "open-database"): void;
  (event: "open-mqtt"): void;
  (event: "open-fileserver"): void;
  (event: "open-screenshot"): void;
  (event: "open-about"): void;
  (event: "import-config"): void;
  (event: "export-config"): void;
}>();

const alerts = useAlertsStore();
const network = useNetworkStore();
const scans = useScansStore();
const settings = useSettingsStore();
const { t } = useI18n();
</script>

<template>
  <TooltipProvider :delay-duration="180">
    <aside
      class="relative flex h-full w-[60px] shrink-0 flex-col items-center border-r border-hairline bg-well py-3"
    >
      <div class="relative mb-5 flex size-11 shrink-0 items-center justify-center">
        <div class="absolute inset-0 rounded-2xl bg-signal/15 blur-xl" aria-hidden="true" />
        <img
          src="/logo.svg"
          alt="Modbus Tool"
          class="relative size-9 rounded-xl shadow-lg shadow-black/25"
        />
      </div>

      <nav
        class="flex min-h-0 flex-1 flex-col items-center gap-1.5 overflow-y-auto overflow-x-hidden scrollbar-thin"
      >
        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors"
              :class="
                activeView === 'workspace'
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:bg-overlay-3 hover:text-foreground'
              "
              :aria-label="t('nav.workspace')"
              @click="emit('open-workspace')"
            >
              <span
                v-if="activeView === 'workspace'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <LayoutDashboard class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.workspace") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors"
              :class="
                activeView === 'ai'
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:bg-overlay-3 hover:text-foreground'
              "
              :aria-label="t('nav.ai')"
              @click="emit('open-ai')"
            >
              <span
                v-if="activeView === 'ai'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <Sparkles class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.ai") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'network' || network.activeCount
                  ? 'bg-rx/10 text-rx'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.network')"
              @click="emit('open-network')"
            >
              <span
                v-if="activeView === 'network'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-rx"
              />
              <Network class="size-[18px]" />
              <span
                v-if="network.activeCount"
                class="status-dot status-dot-live absolute right-2 top-2 scale-75 text-signal"
              />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.network") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'scan' || scans.running
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.scan')"
              @click="emit('open-scan')"
            >
              <span
                v-if="activeView === 'scan'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <ScanLine class="size-[18px]" />
              <span
                v-if="scans.running"
                class="status-dot status-dot-live absolute right-2 top-2 scale-75 text-signal"
              />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.scan") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'alerts'
                  ? 'bg-warn/10 text-warn'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('alerts.title')"
              @click="emit('open-alerts')"
            >
              <span
                v-if="activeView === 'alerts'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-warn"
              />
              <BellRing class="size-[18px]" />
              <span
                v-if="alerts.unread"
                class="numeric absolute -right-0.5 -top-0.5 flex min-w-[16px] items-center justify-center rounded-full border border-warn/30 bg-warn px-1 text-[9px] font-semibold leading-4 text-background"
              >
                {{ alerts.unread > 9 ? "9+" : alerts.unread }}
              </span>
              <span
                v-else-if="alerts.activeCount"
                class="absolute right-1.5 top-1.5 size-1.5 rounded-full bg-warn"
              />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("alerts.title") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'networkTools'
                  ? 'bg-rx/10 text-rx'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.networkTools')"
              @click="emit('open-network-tools')"
            >
              <span
                v-if="activeView === 'networkTools'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-rx"
              />
              <Radar class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.networkTools") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'devTools'
                  ? 'bg-sim/10 text-sim'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.devTools')"
              @click="emit('open-dev-tools')"
            >
              <span
                v-if="activeView === 'devTools'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-sim"
              />
              <Wrench class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.devTools") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'securityTools'
                  ? 'bg-warn/10 text-warn'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.securityTools')"
              @click="emit('open-security-tools')"
            >
              <span
                v-if="activeView === 'securityTools'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-warn"
              />
              <ShieldCheck class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.securityTools") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'ssh'
                  ? 'bg-rx/10 text-rx'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.ssh')"
              @click="emit('open-ssh')"
            >
              <span
                v-if="activeView === 'ssh'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-rx"
              />
              <Terminal class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.ssh") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'automation'
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.automation')"
              @click="emit('open-automation')"
            >
              <span
                v-if="activeView === 'automation'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <ListChecks class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.automation") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'database'
                  ? 'bg-sim/10 text-sim'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.database')"
              @click="emit('open-database')"
            >
              <span
                v-if="activeView === 'database'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-sim"
              />
              <Database class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.database") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'mqtt'
                  ? 'bg-rx/10 text-rx'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.mqtt')"
              @click="emit('open-mqtt')"
            >
              <span
                v-if="activeView === 'mqtt'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-rx"
              />
              <Radio class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.mqtt") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'fileserver'
                  ? 'bg-sim/10 text-sim'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.fileserver')"
              @click="emit('open-fileserver')"
            >
              <span
                v-if="activeView === 'fileserver'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-sim"
              />
              <Server class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.fileserver") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors hover:bg-overlay-3"
              :class="
                activeView === 'screenshot'
                  ? 'bg-warn/10 text-warn'
                  : 'text-muted-foreground hover:text-foreground'
              "
              :aria-label="t('nav.screenshot')"
              @click="emit('open-screenshot')"
            >
              <span
                v-if="activeView === 'screenshot'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-warn"
              />
              <Camera class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.screenshot") }}</TooltipContent>
        </Tooltip>
      </nav>

      <div class="mt-2 flex shrink-0 flex-col items-center gap-1.5">
        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="flex size-10 items-center justify-center rounded-xl text-muted-foreground transition-colors hover:bg-overlay-3 hover:text-foreground"
              :aria-label="
                settings.resolvedTheme === 'dark' ? t('nav.switchToLight') : t('nav.switchToDark')
              "
              @click="settings.toggleTheme()"
            >
              <Sun v-if="settings.resolvedTheme === 'dark'" class="size-[17px]" />
              <Moon v-else class="size-[17px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">
            {{ settings.resolvedTheme === "dark" ? t("nav.switchToLight") : t("nav.switchToDark") }}
          </TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors"
              :class="
                activeView === 'about'
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:bg-overlay-3 hover:text-foreground'
              "
              :aria-label="t('nav.about')"
              @click="emit('open-about')"
            >
              <span
                v-if="activeView === 'about'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <Info class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.about") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="flex size-10 items-center justify-center rounded-xl text-muted-foreground transition-colors hover:bg-overlay-3 hover:text-foreground"
              :aria-label="t('nav.importConfig')"
              @click="emit('import-config')"
            >
              <Upload class="size-[17px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.importConfig") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="flex size-10 items-center justify-center rounded-xl text-muted-foreground transition-colors hover:bg-overlay-3 hover:text-foreground"
              :aria-label="t('nav.exportConfig')"
              @click="emit('export-config')"
            >
              <Download class="size-[17px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.exportConfig") }}</TooltipContent>
        </Tooltip>

        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="relative flex size-10 items-center justify-center rounded-xl transition-colors"
              :class="
                activeView === 'settings'
                  ? 'bg-signal/10 text-signal'
                  : 'text-muted-foreground hover:bg-overlay-3 hover:text-foreground'
              "
              :aria-label="t('nav.settings')"
              @click="emit('open-settings')"
            >
              <span
                v-if="activeView === 'settings'"
                class="absolute -left-[10px] h-5 w-[2px] rounded-full bg-signal"
              />
              <Settings2 class="size-[18px]" />
            </button>
          </TooltipTrigger>
          <TooltipContent side="right">{{ t("nav.settings") }}</TooltipContent>
        </Tooltip>
      </div>
    </aside>
  </TooltipProvider>
</template>
