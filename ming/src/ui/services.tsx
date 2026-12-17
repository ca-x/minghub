import { effect, openUrl, signal, Storage, Text, untracked, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { checkForUpdate, downloadUpdate, installOnQuit } from "nsh/updater";
import { Button, Progress } from "nsh-longbridge";
import { SettingRow } from "./controls";
import { Ming } from "ming-native";

const day = 86_400_000;
type Release = { version: string; url: string; install: boolean };
type UpdateMode = "desktop" | "managed" | "renamedWindows" | "manual";
type UpdatePhase = "idle" | "checking" | "downloading" | "scheduled";

export function services(signedIn: () => boolean) {
  const telemetry = signal(false);
  const autoInstall = signal(false);
  const mode = signal<UpdateMode>("manual");
  const release = signal<Release | null>(null);
  const phase = signal<UpdatePhase>("idle");
  const message = signal<TranslationKey | null>(null);
  const progress = signal<number | null>(null);
  let reporting = false;
  const savingAutoInstall = signal(false);
  let autoDownload: AbortController | null = null;
  const ready = Promise.all([
    Ming.command("updateMode", "{}").then((s) => {
      const { mode: value } = JSON.parse(s);
      if (value === "desktop" || value === "managed" || value === "renamedWindows") mode.set(value);
    }).catch(() => {}),
    Storage.getItem("autoInstall").then((v) => autoInstall.set(v === "1")).catch(() => {}),
  ]);

  function shouldCheck() {
    return mode() === "desktop" && autoInstall();
  }

  async function setAutoInstall(enabled: boolean) {
    if (savingAutoInstall()) return;
    savingAutoInstall.set(true);
    autoInstall.set(enabled);
    if (!enabled) autoDownload?.abort();
    try {
      await Storage.setItem("autoInstall", enabled ? "1" : "0");
    } catch {
      autoInstall.set(!enabled);
      message.set("failed");
    } finally {
      savingAutoInstall.set(false);
    }
    if (enabled && autoInstall()) void check("enabled");
  }

  async function report() {
    if (!telemetry() || !signedIn() || reporting) return;
    reporting = true;
    try {
      const last = Number(await Storage.getItem("lastReport"));
      if (!telemetry() || !signedIn() || Date.now() - last < day) return;
      const result = JSON.parse(await Ming.command("telemetry", '{"enabled":true}'));
      if (result.ok || !result.error) await Storage.setItem("lastReport", String(Date.now()));
    } catch {
      // Optional reporting must not interrupt login.
    } finally {
      reporting = false;
    }
  }

  async function schedule(source: "manual" | "automatic") {
    const controller = source === "automatic" ? new AbortController() : null;
    autoDownload = controller;
    progress.set(null);
    phase.set("downloading");
    message.set("downloading");
    try {
      await downloadUpdate(({ received, total }) => {
        progress.set(total && total > 0 ? Math.min(100, received * 100 / total) : null);
      }, { signal: controller?.signal });
      if (controller?.signal.aborted) return;
      await installOnQuit();
      release.set(null);
      phase.set("scheduled");
      message.set("scheduled");
    } finally {
      autoDownload = null;
      if (controller?.signal.aborted) message.set("available");
    }
  }

  async function check(source: "manual" | "background" | "enabled") {
    if (phase() !== "idle") return;
    phase.set("checking");
    try {
      if (source !== "manual") {
        const last = Number(await Storage.getItem("lastCheck"));
        if (!shouldCheck() || (source === "background" && Date.now() - last < day)) return;
      }
      message.set("checking");
      const data = JSON.parse(await Ming.command("updates", "{}"));
      if (data.error) throw new Error("release lookup failed");
      let install = false;
      if (data.version && mode() === "desktop") {
        try {
          const verified = await checkForUpdate({ url: data.manifest });
          install = !!verified?.canInstall && verified.version === data.version;
        } catch {
          // The release page is available when this build cannot verify an install.
        }
      }
      if (source !== "manual" && !shouldCheck()) {
        message.set(null);
        return;
      }
      if (data.version) {
        release.set({ version: data.version, url: data.url, install });
        message.set("available");
        if (install && shouldCheck() && !savingAutoInstall()) {
          await schedule("automatic");
        }
      } else {
        release.set(null);
        message.set(source === "manual" ? "current" : null);
      }
      await Storage.setItem("lastCheck", String(Date.now())).catch(() => {});
    } catch {
      if (message() !== "available") message.set(source === "manual" || release()?.install ? "updateFailed" : null);
    } finally {
      if (phase() !== "scheduled") phase.set("idle");
    }
  }

  async function install() {
    if (mode() !== "desktop" || !release()?.install || phase() !== "idle") return;
    try {
      await schedule("manual");
    } catch {
      message.set("updateFailed");
    } finally {
      if (phase() !== "scheduled") phase.set("idle");
    }
  }

  Storage.getItem("telemetry").then((v) => telemetry.set(v === "1")).catch(() => {});
  void ready.then(() => {
    if (shouldCheck()) void check("background");
  });
  effect(() => {
    if (telemetry() && signedIn()) untracked(() => void report());
  });
  effect(() => {
    const timer = setInterval(() => {
      void report();
      if (shouldCheck()) void check("background");
    }, 3_600_000);
    return () => clearInterval(timer);
  });
  return {
    release,
    Telemetry: () => (
      <SettingRow testID="telemetry" label={t("telemetry")} hint={t("reportHint")}
        checked={telemetry()} onChange={async ({ checked }) => {
          const original = telemetry();
          telemetry.set(checked);
          try {
            await Storage.setItem("telemetry", checked ? "1" : "0");
          } catch {
            telemetry.set(original);
            message.set("failed");
          }
        }} />
    ),
    Updates: () => (
      <View class="gap-3">
        <View class="flex-row flex-wrap items-center gap-2">
          <Button variant="outline" icon="download" testID="updates" loading={phase() === "checking"}
            disabled={phase() !== "idle"} onPress={async () => { await ready; await check("manual"); }}>
            {t("updates")}
          </Button>
          {release()?.install && phase() === "idle" && (
            <Button icon="download" onPress={install}>{t("install")}</Button>
          )}
          {release() && (
            <Button variant="ghost" iconEnd="arrow-right" onPress={() => openUrl(release()!.url)}>
              {t("release")}
            </Button>
          )}
        </View>
        {message() && (
          <Text accessibilityLiveRegion="polite" class="text-sm text-foreground">
            {t(message()!)} {release()?.version ?? ""}
          </Text>
        )}
        {phase() === "downloading" && (
          <Progress value={progress() ?? 0} indeterminate={progress() === null} accessibilityLabel={t("downloading")} />
        )}
        {mode() === "desktop" && (
          <SettingRow testID="autoInstall" label={t("autoInstall")} hint={t("autoInstallHint")}
            disabled={savingAutoInstall()} checked={autoInstall()} onChange={({ checked }) => setAutoInstall(checked)} />
        )}
        {mode() === "managed" && <Text class="text-sm text-muted-foreground">{t("managedUpdate")}</Text>}
        {mode() === "renamedWindows" && <Text class="text-sm text-muted-foreground">{t("renamedUpdate")}</Text>}
      </View>
    ),
  };
}
