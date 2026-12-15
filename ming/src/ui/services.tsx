import { untracked, effect, openUrl, signal, Storage, Text, View } from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { checkForUpdate, downloadUpdate, installOnQuit } from "nsh/updater";
import { Button, Switch } from "ely/ui";
import { Ming } from "ming-native";

const day = 86400000;
type Release = { version: string; url: string; install: boolean };
export function services(signedIn: () => boolean) {
  const telemetry = signal(false),
    automatic = signal(false),
    release = signal<Release | null>(null);
  const busy = signal(false),
    message = signal<TranslationKey | null>(null);
  let reporting = false,
    epoch = 0;
  async function toggle(key: "telemetry" | "automatic", enabled: boolean) {
    const setting = key === "automatic" ? automatic : telemetry;
    if (!enabled) setting.set(false);
    try {
      await Storage.setItem(key, enabled ? "1" : "0");
      setting.set(enabled);
    } catch {
      message.set("failed");
    }
  }
  async function report() {
    if (!telemetry() || !signedIn() || reporting) return;
    reporting = true;
    try {
      const last = Number(await Storage.getItem("lastReport"));
      if (!telemetry() || !signedIn() || Date.now() - last < day) return;
      const result = JSON.parse(
        await Ming.command("telemetry", '{"enabled":true}'),
      );
      if (result.ok || !result.error)
        await Storage.setItem("lastReport", String(Date.now()));
    } catch {
      /* Optional reporting must not interrupt login. */
    } finally {
      reporting = false;
    }
  }
  async function check(manual: boolean) {
    if (busy()) return;
    busy.set(true);
    const generation = epoch;
    try {
      if (!manual) {
        const last = Number(await Storage.getItem("lastCheck"));
        if (!automatic() || Date.now() - last < day) return;
      }
      message.set("checking");
      const data = JSON.parse(await Ming.command("updates", "{}"));
      if (!manual && generation !== epoch) {
        message.set(null);
        return;
      }
      if (data.error) throw Error();
      if (data.version) {
        let install = false;
        try {
          const verified = await checkForUpdate({ url: data.manifest });
          install = !!verified?.canInstall && verified.version === data.version;
        } catch {
          /* A build without a signing key only links to GitHub. */
        }
        release.set({ version: data.version, url: data.url, install });
        message.set("available");
      } else {
        release.set(null);
        message.set(manual ? "current" : null);
      }
      await Storage.setItem("lastCheck", String(Date.now()));
    } catch {
      message.set(manual ? "updateFailed" : null);
    } finally {
      busy.set(false);
    }
  }
  async function install() {
    if (!release()?.install || busy()) return;
    busy.set(true);
    message.set("downloading");
    try {
      await downloadUpdate();
      await installOnQuit();
      release.set(null);
      message.set("scheduled");
    } catch {
      message.set("updateFailed");
    } finally {
      busy.set(false);
    }
  }
  Storage.getItem("telemetry").then((v) => telemetry.set(v === "1"));
  Storage.getItem("automatic").then((v) => automatic.set(v === "1"));
  effect(() => {
    if (telemetry() && signedIn()) void report();
  });
  effect(() => {
    if (automatic()) untracked(() => void check(false));
  });
  effect(() => {
    const timer = setInterval(() => {
      void report();
      if (automatic()) void check(false);
    }, 3600000);
    return () => clearInterval(timer);
  });
  return {
    release,
    Panel: () => (
      <View class="gap-3">
        <Switch
          testID="telemetry"
          label={t("telemetry")}
          hint={t("reportHint")}
          checked={telemetry()}
          on={t("on")}
          off={t("off")}
          onChange={({ value }) => toggle("telemetry", value)}
        />
        <Switch
          testID="automatic"
          label={t("automatic")}
          hint={t("autoHint")}
          checked={automatic()}
          on={t("on")}
          off={t("off")}
          onChange={({ value }) => {
            epoch++;
            void toggle("automatic", value);
          }}
        />
        {message() && (
          <Text class="text-sm text-foreground">
            {t(message()!)} {release()?.version ?? ""}
          </Text>
        )}
        {release()?.install && (
          <Button label={t("install")} disabled={busy()} onPress={install} />
        )}
        {release() && (
          <Button
            label={t("release")}
            onPress={() => openUrl(release()!.url)}
          />
        )}
        <Button
          testID="updates"
          disabled={busy()}
          label={t("updates")}
          onPress={() => check(true)}
        />
      </View>
    ),
  };
}
