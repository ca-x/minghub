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
import { Field, FieldLabel, RadioGroup, RadioGroupItem, setTranslator } from "nsh-longbridge";
import { Section, SettingRow } from "./controls";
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
  effect(() => {
    const chinese = t("brand") === "鸣台";
    const translations: Record<string, string> = { close: "关闭", loading: "加载中", "close-toast": "关闭提示" };
    setTranslator((key) => chinese ? translations[key] ?? null : null);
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
      <Section title={t("appearanceLanguage")}>
        {(["theme", "language"] as const).map((key) => (
          <Field>
            <FieldLabel><Text class="text-sm font-medium text-foreground">{t(key)}</Text></FieldLabel>
            <RadioGroup testID={key + "Options"} accessibilityLabel={t(key)} value={String(key === "theme" ? theme() : language())}
              class="flex-row flex-wrap gap-3" onChange={({ value }) => {
                choose(key, Number(value));
                store(key, Number(value));
              }}>
              {(key === "theme" ? [t("system"), t("light"), t("dark")] : [t("system"), "简体中文", "English"])
                .map((title, index) => <RadioGroupItem value={String(index)}>{title}</RadioGroupItem>)}
            </RadioGroup>
          </Field>
        ))}
      </Section>
      {isAvailable && (
        <Section title={t("startupBackground")}>
          <SettingRow
            label={t("startup")}
            hint={t("startupHint")}
            checked={startup()}
            onChange={async ({ checked: value }) => {
              try {
                await Application.setLaunchAtLogin(value);
                startup.set(await Application.launchAtLogin());
                failure.set(startup() !== value);
              } catch {
                failure.set(true);
              }
            }}
          />
          <SettingRow
            label={t("tray")}
            hint={t("trayHint")}
            checked={tray()}
            onChange={({ checked: value }) => {
              tray.set(value);
              store("tray", Number(value));
            }}
          />
          <SettingRow
            label={t("menuSend")}
            hint={t("menuSendHint")}
            checked={menuSend()}
            disabled={changing()}
            onChange={({ checked: value }) => menu(value)}
          />
        </Section>
      )}
      {failure() && <Text class="text-destructive">{t("failed")}</Text>}
    </View>
  );
}
