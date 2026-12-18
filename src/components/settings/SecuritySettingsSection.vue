<script setup lang="ts">
import { KeyRound } from "@lucide/vue";
import { computed, ref } from "vue";
import { useI18n } from "vue-i18n";
import { toast } from "vue-sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useVaultStore } from "@/stores/vault";

const { t } = useI18n();
const vault = useVaultStore();
const vaultConfigured = computed<boolean>(() => vault.configured);
const vaultUnlocked = computed<boolean>(() => vault.unlocked);

const currentPassword = ref("");
const nextPassword = ref("");
const confirmPassword = ref("");
const passwordBusy = ref(false);

function lockVault(): void {
  vault.lock();
}

async function saveMasterPassword(): Promise<void> {
  if (passwordBusy.value) return;
  if (nextPassword.value !== confirmPassword.value) {
    toast.error(t("securityTools.password.mismatch"));
    return;
  }
  passwordBusy.value = true;
  try {
    await vault.setMasterPassword(
      nextPassword.value,
      vaultConfigured.value ? currentPassword.value : undefined,
    );
    currentPassword.value = "";
    nextPassword.value = "";
    confirmPassword.value = "";
    toast.success(t("securityTools.password.masterSaved"));
  } catch (error: unknown) {
    const code = error instanceof Error ? error.message : String(error);
    toast.error(t(`securityTools.password.${code}`));
  } finally {
    passwordBusy.value = false;
  }
}
</script>

<template>
  <section class="rounded-xl border border-hairline bg-overlay-1 p-5">
    <div class="flex items-center gap-2">
      <KeyRound class="size-4 text-signal" />
      <h2 class="text-[13px] font-semibold">{{ t("settingsPage.security.title") }}</h2>
    </div>
    <p class="mt-1 text-[11px] text-muted-foreground">
      {{ t("settingsPage.security.description") }}
    </p>

    <div class="mt-4 space-y-2 border-t border-hairline pt-4">
      <div class="flex items-start justify-between gap-3">
        <div>
          <p class="text-[12px] font-medium">{{ t("securityTools.password.masterTitle") }}</p>
          <p class="mt-0.5 text-[11px] leading-relaxed text-muted-foreground">
            {{ t("securityTools.password.masterHint") }}
          </p>
        </div>
        <span
          class="shrink-0 rounded-full border px-1.5 py-0.5 text-[10px]"
          :class="
            vaultConfigured
              ? vaultUnlocked
                ? 'border-signal/25 bg-signal/10 text-signal'
                : 'border-warn/25 bg-warn/10 text-warn'
              : 'border-hairline bg-well text-muted-foreground'
          "
        >
          {{
            vaultConfigured
              ? vaultUnlocked
                ? t("securityTools.password.vaultUnlocked")
                : t("securityTools.password.vaultLocked")
              : t("securityTools.password.vaultNotConfigured")
          }}
        </span>
      </div>
      <Input
        v-if="vaultConfigured"
        v-model="currentPassword"
        type="password"
        class="numeric h-8 rounded-md border-hairline-strong bg-well text-[11px]"
        :placeholder="t('securityTools.password.currentPassword')"
        autocomplete="off"
      />
      <div class="grid grid-cols-2 gap-2">
        <Input
          v-model="nextPassword"
          type="password"
          class="numeric h-8 rounded-md border-hairline-strong bg-well text-[11px]"
          :placeholder="
            vaultConfigured
              ? t('securityTools.password.newPassword')
              : t('securityTools.password.setPassword')
          "
          autocomplete="new-password"
        />
        <Input
          v-model="confirmPassword"
          type="password"
          class="numeric h-8 rounded-md border-hairline-strong bg-well text-[11px]"
          :placeholder="t('securityTools.password.confirmPassword')"
          autocomplete="new-password"
        />
      </div>
      <div class="flex items-center gap-2">
        <Button
          size="sm"
          class="h-8 text-[11px]"
          :disabled="passwordBusy || !nextPassword"
          @click="saveMasterPassword"
        >
          {{
            vaultConfigured
              ? t("securityTools.password.changeMaster")
              : t("securityTools.password.setMaster")
          }}
        </Button>
        <Button
          v-if="vaultConfigured && vaultUnlocked"
          variant="ghost"
          size="sm"
          class="h-8 text-[11px] text-muted-foreground"
          @click="lockVault"
        >
          {{ t("securityTools.password.lock") }}
        </Button>
      </div>
    </div>
  </section>
</template>
