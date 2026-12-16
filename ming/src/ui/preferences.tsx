import { Ming } from "ming-native";
import {
  effect,
  setColorScheme,
  signal,
  Storage,
  Text,
  View,
} from "nsh";
import { setLocale, t } from "nsh/i18n";
import { Application, isAvailable, Tray, type WindowRef } from "nsh/desktop";
import { SegmentedControl, Select, Switch, Themes } from "ely/ui";
import mark from "../../assets/mark.png";

export const findPeer = signal(false);
const menuSend = signal(false),
  changing = signal(false);
async function menu(enabled?: boolean) {
  changing.set(true);
  try {
    const state = JSON.parse(
      await Ming.command(
        "menu",
        JSON.stringify({ enabled, zh: t("brand") === "鸣台" }),
      ),
    );
    if (state.error) throw new Error();
    menuSend.set(!!state.enabled);
    if (enabled !== undefined) failure.set(enabled !== state.enabled);
  } catch {
    failure.set(true);
  } finally {
    changing.set(false);
  }
}
export const tray = signal(false);
export const trayConnection = signal<{
  state: string; ip: string | null; active: boolean; copy?: () => void; change?: () => void;
}>({ state: "", ip: null, active: false });
export let main: WindowRef | undefined;
export function remember(win: WindowRef) {
  main = win;
}
export function restore() {
  main?.show();
  main?.restore();
  main?.focus();
}

const palettes = Themes.list();
const palette = signal("cyanotype");
const applying = signal(false);
async function applyPalette(id: string) {
  if (!palettes.some((item) => item.id === id) || applying()) return;
  applying.set(true);
  try {
    await Themes.set(id);
    palette.set(id);
    await Storage.setItem("palette", id);
  } catch {
    failure.set(true);
  } finally {
    applying.set(false);
  }
}

const themes = ["system", "light", "dark"] as const;
const languages = [null, "zh-CN", "en"] as const;
const theme = signal(0),
  language = signal(0),
  startup = signal(false);
const failure = signal(false);

function choose(key: "theme" | "language", index: number) {
  if (key === "theme") {
    theme.set(index);
    setColorScheme(themes[index]);
  } else {
    language.set(index);
    setLocale(languages[index]);
  }
}
function store(key: string, value: number) {
  Storage.setItem(key, String(value)).catch(() => failure.set(true));
}
export function preferences() {
  Storage.getItem("palette").then((id) => {
    if (id) void applyPalette(id);
  });
  for (const key of ["theme", "language"] as const) {
    Storage.getItem(key).then((value) => {
      if (value === "1" || value === "2") choose(key, Number(value));
    });
  }
  if (!isAvailable) return;
  void menu();
  Storage.getItem("tray").then((value) => tray.set(value === "1"));
  Application.launchAtLogin()
    .then(startup.set)
    .catch(() => failure.set(true));
  effect(() => {
    if (!tray()) {
      Tray.set(null);
      return;
    }
    const connection = trayConnection();
    Tray.set({
      icon: mark,
      tooltip: t("brand"),
      onClick: restore,
      menu: [
        !!connection.state && { label: connection.state, disabled: true },
        !!connection.ip && { label: connection.ip, onSelect: connection.copy },
        !!connection.change && { label: t(connection.active ? "disconnect" : "connect"), onSelect: connection.change },
        { label: t("restore"), onSelect: restore },
        {
          label: t("findPeer"),
          onSelect: () => {
            restore();
            findPeer.set(true);
          },
        },
        { label: t("quit"), onSelect: () => Application.quit() },
      ],
    });
  });
}

export function Preferences() {
  return (
    <View class="gap-4">
      <Text class="font-semibold text-foreground">{t("appearanceLanguage")}</Text>
      <Select
        label={t("palette")}
        size="large"
        value={palette()}
        disabled={applying()}
        items={palettes.map((item) => ({
          value: item.id,
          title: t("brand") === "鸣台" ? item.zh : item.name,
        }))}
        onChange={({ value }) => applyPalette(value || "cyanotype")}
      />
      <SegmentedControl
        label={t("theme")}
        items={[t("system"), t("light"), t("dark")]}
        value={theme()}
        size="large"
        onChange={({ index }) => {
          choose("theme", index);
          store("theme", index);
        }}
      />
      <SegmentedControl
        label={t("language")}
        items={[t("system"), "简体中文", "English"]}
        value={language()}
        size="large"
        onChange={({ index }) => {
          choose("language", index);
          store("language", index);
        }}
      />
      {isAvailable && (
        <View class="gap-3">
          <Text class="font-semibold text-foreground">{t("startupBackground")}</Text>
          <Switch
            label={t("startup")}
            on={t("on")}
            off={t("off")}
            checked={startup()}
            onChange={async ({ value }) => {
              try {
                await Application.setLaunchAtLogin(value);
                startup.set(await Application.launchAtLogin());
                failure.set(startup() !== value);
              } catch {
                failure.set(true);
              }
            }}
          />
          <Switch
            label={t("tray")}
            on={t("on")}
            off={t("off")}
            checked={tray()}
            onChange={({ value }) => {
              tray.set(value);
              store("tray", Number(value));
            }}
          />
          <Switch
            label={t("menuSend")}
            checked={menuSend()}
            disabled={changing()}
            on={t("on")}
            off={t("off")}
            onChange={({ value }) => menu(value)}
          />
        </View>
      )}
      {failure() && <Text class="text-destructive">{t("failed")}</Text>}
    </View>
  );
}
