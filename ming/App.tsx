import { transfers } from "./src/ui/transfer";
import { services } from "./src/ui/services";
import {
  appInfo,
  Clipboard,
  createMotion,
  token,
  windowSize,
  effect,
  Image,
  keymap,
  mount,
  openUrl,
  platform,
  Scroll,
  type ScrollRef,
  signal,
  Storage,
  Text,
  UrlScheme,
  View,
} from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Application, isAvailable, Window } from "nsh/desktop";
import { BackHandler } from "nsh/mobile";
import { Camera } from "nsh-extra";
import {
  Accordion, AccordionItem, AccordionPanel, AccordionTrigger, Badge, Button,
  Card, CardContent, Dialog, DialogContent, DialogHeader, DialogTitle,
  DropdownMenu, DropdownMenuItem, Tooltip,
  Icon, Toaster, toast, type IconName,
} from "nsh-longbridge";
import {
  ConfirmAction, CopyAddress, Details, DeviceStatus, EmptyResults, IconAction, NetworkRows, Notice, PulseIcon,
  Section, SelectField, SettingRow, SetupLinkField, SummaryCard,
  TextField, TrafficRate, type DeviceHealth,
} from "./src/ui/controls";
import { Ming } from "ming-native";
import mark from "./assets/mark.png";
import {
  main,
  findPeer,
  preferences,
  Preferences,
  remember,
  restore,
  tray,
  trayConnection,
} from "./src/ui/preferences";

type Route = {
  direct?: boolean;
  protocol?: string | null;
  loss?: number | null;
  latency?: number | null;
  host: string;
  ip: string | null;
  subnets: string[];
};
type Instance = {
  id: string;
  ip: string | null;
  magicDnsName?: string;
  magic_dns_name?: string;
  magicDnsDomain?: string;
  networkName?: string;
  rx: number;
  tx: number;
  latency: number | null;
  routes: Route[];
};
type Status = {
  protocol?: string;
  reporting?: { details: boolean; load: boolean };
  runtime?: "foreground" | "temporary" | "systemService";
  name?: string;
  legacy?: boolean;
  tunMissing?: boolean;
  errorHint?: TranslationKey;
  state: TranslationKey;
  service?: string;
  endpoint?: string;
  rows?: Instance[];
  saved?: boolean;
  profiles?: { id: string; label: string; endpoint: string }[];
  selectedProfile?: string | null;
};
type NetworkRow = { id: string; name: string; ipv4_cidr: string; network_name?: string; magic_dns_domain?: string };
type Node = {
  mine?: boolean;
  seen?: number;
  provides_exit?: boolean;
  device_id: string;
  id: string;
  hostname: string;
  ipv4_addr: string;
  os: string;
  status: "online" | "offline";
};
type NodeDetails = {
  node: Node;
  config: Record<string, string | boolean>;
  phase: string;
  routes: string[];
};
const fields: Record<string, TranslationKey> = {
  ipv4: "ipv4",
  hostname: "name",
  no_tun: "noTun",
  p2p_mode: "p2p",
  latency_first: "lowLatency",
  proxy_forward_by_system: "forward",
  lazy_p2p: "lazyP2p",
  need_p2p: "needP2p",
  disable_sym_hole_punching: "disableSym",
  hole_punch_udp_enabled: "udpHole",
  hole_punch_tcp_enabled: "tcpHole",
  kcp_input_enabled: "kcpIn",
  quic_input_enabled: "quicIn",
  magic_dns_enabled: "magicDns",
  userspace_stack: "userspace",
  quic_proxy_enabled: "quicProxy",
  kcp_proxy_enabled: "kcpProxy",
};
const configValue = (value: string | boolean) =>
  typeof value === "boolean"
    ? t(value ? "on" : "off")
    : value === "auto"
      ? t("auto")
      : value === "disabled"
        ? t("off")
        : String(value ?? "—");

const ipv4Address = (value: string) => value.split("/", 1)[0];

type Entry = { id: string; time: number; state: TranslationKey };

const offsets = [-720,-660,-600,-570,-540,-480,-420,-360,-300,-240,-210,-180,-120,-60,0,60,120,180,210,240,270,300,330,345,360,390,420,480,525,540,570,600,630,660,720,765,780,840];
const zone = signal("system");
function zoneLabel(minutes: number) {
  const absolute = Math.abs(minutes);
  return `UTC${minutes < 0 ? "-" : "+"}${String(Math.floor(absolute / 60)).padStart(2, "0")}:${String(absolute % 60).padStart(2, "0")}`;
}
function localDate(milliseconds: number, timeOnly = false) {
  if (zone() === "system") return timeOnly ? new Date(milliseconds).toLocaleTimeString() : new Date(milliseconds).toLocaleString();
  const formatted = new Date(milliseconds + Number(zone()) * 60000).toISOString();
  return formatted.slice(timeOnly ? 11 : 0, 19).replace("T", " ");
}
type Removal = {
  action: "remove" | "delete";
  label: string;
  node?: string;
  id?: string;
};
const bytes = (n: number) => {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let index = 0;
  while (n >= 1024 && index < units.length - 1) {
    n /= 1024;
    index++;
  }
  return (index === 0 ? n : n.toFixed(1)) + " " + units[index];
};
const localDns = (row: Instance) => row.magicDnsName ?? row.magic_dns_name;
const mobile = platform.os === "android" || platform.os === "ios";

const destinations = [
  { title: "connectionPage", icon: "activity" },
  { title: "networks", icon: "layout-dashboard" },
  { title: "settings", icon: "settings" },
] satisfies { title: TranslationKey; icon: IconName }[];

function Navigation(props: { sidebar?: boolean; current: number; onChange: (index: number) => void }) {
  return (
    <View role="navigation" testID={props.sidebar ? "desktopNav" : "compactNav"} class={props.sidebar
      ? "gap-1" : "flex-row shrink-0 border-t border-border bg-card px-3 py-2 gap-2"}>
      {destinations.map((entry, index) => (
        <Button variant="ghost" selected={props.current === index}
          size={props.sidebar ? "md" : "lg"}
          icon={props.sidebar ? entry.icon : undefined}
          iconClass={props.current === index ? "text-accent-foreground" : "text-muted-foreground"}
          class={props.sidebar
            ? props.current === index ? "justify-start bg-accent transition-colors duration-150" : "justify-start transition-colors duration-150"
            : props.current === index ? "flex-1 px-0 bg-accent transition-colors duration-150" : "flex-1 px-0 transition-colors duration-150"}
          style={props.sidebar ? undefined : { minHeight: 52, height: "auto" }}
          accessibilityLabel={t(entry.title)} onPress={() => props.onChange(index)}>
          {props.sidebar ? <Text class={props.current === index ? "text-sm font-medium text-accent-foreground" : "text-sm text-foreground"}>{t(entry.title)}</Text> :
            <View class="items-center gap-1">
              <Icon name={entry.icon} size="md" class={props.current === index ? "text-primary" : "text-muted-foreground"} />
              <Text class={props.current === index ? "text-sm font-medium text-primary" : "text-sm text-muted-foreground"}>
                {t(entry.title)}
              </Text>
            </View>}
        </Button>
      ))}
    </View>
  );
}

function LocalConnection(props: {
  snapshot: Status;
  fallbackName?: string;
  copy: (value: string) => void;
  controls?: ReturnType<typeof View>;
  traffic?: ReturnType<typeof View>;
}) {
  const rows = () => props.snapshot.rows ?? [];
  const latency = (value: number | null | undefined) =>
    value == null ? "—" : (value / 1000).toFixed(1) + " ms";
  return (
    <View class="gap-3" testID="localConnection">
      <View class="flex-row items-center gap-2">
        <Text class="flex-1 text-lg font-bold text-foreground">{props.snapshot.name ?? props.fallbackName ?? "—"}</Text>
        <View accessibilityLabel={t(props.snapshot.runtime === "systemService" ? "systemService" :
          props.snapshot.runtime === "temporary" ? "localDaemon" : "foreground")}
          tooltip={<Tooltip>{t(props.snapshot.runtime === "systemService" ? "systemService" :
            props.snapshot.runtime === "temporary" ? "localDaemon" : "foreground")}</Tooltip>}>
          <Icon name={props.snapshot.runtime === "systemService" ? "settings" : "activity"} class="text-muted-foreground" />
        </View>
      </View>
      {rows().map((row) => <View class="gap-2">
        {row.ip && <CopyAddress label={t("ipv4")} value={ipv4Address(row.ip)} copyLabel={t("copyIp")} copy={props.copy} />}
        {localDns(row) && <CopyAddress label={t("magicDnsAddress")} value={localDns(row)!}
          copyLabel={t("copyMagicDns")} copy={props.copy} />}
      </View>)}
      {platform.os === "windows" && props.snapshot.runtime !== "systemService" &&
        rows().some((row) => localDns(row)) && (
          <Notice message={t("magicDnsWindowsServiceHint")} />
        )}
      {props.controls}
      {props.traffic}
      {rows().map((row) => (
        <View class="gap-2">
          <View class="flex-row items-center gap-2">
            <PulseIcon icon="activity" sample={row.latency} />
            <Text class="text-sm text-muted-foreground">{t("latency")}</Text>
            <Text class="text-sm text-foreground tabular-nums">{latency(row.latency)}</Text>
          </View>
          <Details columns={2} terms={[t("received"), t("sent")]} details={[bytes(row.rx), bytes(row.tx)]} />
        </View>
      ))}
      {props.snapshot.endpoint && <Accordion>
        <AccordionItem value="config-server">
          <AccordionTrigger>{t("configServer")}</AccordionTrigger>
          <AccordionPanel><Text class="text-sm text-muted-foreground">{props.snapshot.endpoint}</Text></AccordionPanel>
        </AccordionItem>
      </Accordion>}

    </View>
  );
}

function PeerPaths(props: { snapshot: Status; copy: (value: string) => void }) {
  const peers = () => (props.snapshot.rows ?? []).flatMap((row) => row.routes).filter((peer) => peer.ip);
  return (
    <Section title={t("nodes")}>
      {props.snapshot.legacy ? <Notice message={t("serviceReinstallStatus")} /> :
        peers().length ? (
          <View class="rounded-lg border border-border bg-muted/40 px-4">
            {peers().map((peer, index) => (
              <View class={index ? "gap-1 border-t border-border py-3" : "gap-1 py-3"}>
                <View class="flex-row flex-wrap items-center gap-2">
                  <Text class="flex-1 min-w-0 font-bold text-foreground">{peer.host || "—"}</Text>
                  <Badge variant="outline">{t(peer.direct ? "pathDirect" : "pathVia")}</Badge>
                </View>
                <View class="flex-row flex-wrap items-center gap-2">
                  <Button variant="ghost" size="sm" iconEnd="copy" onPress={() => props.copy(ipv4Address(peer.ip!))}>
                    {ipv4Address(peer.ip!)}
                  </Button>
                  <Text class="text-sm text-muted-foreground">{[
                    peer.protocol, peer.latency == null ? "" : (peer.latency / 1000).toFixed(1) + " ms",
                    peer.loss == null ? "" : t("packetLoss") + " " + (peer.loss * 100).toFixed(1) + "%",
                    peer.subnets.join(", "),
                  ].filter(Boolean).join(" · ")}</Text>
                </View>
              </View>
            ))}
          </View>
        ) : <EmptyResults title={t("noReachablePeers")} />}
    </Section>
  );
}

function App() {
  const desktop = () => !mobile && windowSize().width >= 700;
  const split = () => desktop() && windowSize().width >= 1000;
  const compact = () => windowSize().width < 380;
  const page = signal(0),
    pageMotion = createMotion(),
    input = signal(""),
    name = signal("ming-" + platform.os),
    hub = signal("");
  const status = signal<Status>({ state: "offline" }),
    busy = signal(false),
    connecting = signal(false),
    error = signal<TranslationKey | null>(null);
  const history = signal<Entry[]>([]),
    username = signal(""),
    code = signal(""),
    verification = signal("");
  const networks = signal<NetworkRow[]>([]),
    selected = signal<NetworkRow | null>(null),
    network = signal("");
  const nodes = signal<Node[]>([]),
    routes = signal<string[]>([]),
    confirm = signal<Removal | null>(null);
  const cidr = signal(""),
    device = signal(""),
    managed = signal<{ title: string; value: string }[] | null>(null);
  const local = signal(""),
    details = signal<NodeDetails | null>(null);
  const rates = signal<{ down: number[]; up: number[] }>({ down: [], up: [] });
  let sample: { time: number; rx: number; tx: number; key: string } | undefined;
  const advanced = signal<string[]>([]);
  const addingConnection = signal(false);
  const profileLabel = signal("");
  const switchingProfile = signal<string | null>(null);
  const profiles = signal<NonNullable<Status["profiles"]>>([]);
  const currentProfile = signal<string | null>(null);
  const historyExpanded = signal(false);
  const newNetwork = signal(false);
  const effectiveOpen = signal(false);
  const retry = signal<{ task: () => Promise<void>; action: TranslationKey } | null>(null);
  const failedAction = signal<TranslationKey | null>(null);
  const networksLoading = signal(false);
  function copy(value: string) {
    void Clipboard.writeText(value).then(() => { void toast(t("copied"), { kind: "success", id: "copied" }); }).catch(() => error.set("failed"));
  }
  type ServiceState = "notInstalled" | "running" | "stopped" | "unknown";
  type ServiceAction = "install" | "start" | "stop" | "uninstall" | "upgrade";
  const serviceState = signal<ServiceState>("unknown");
  const serviceUpgrade = signal(false);
  const serviceActive = () => serviceState() === "running";
  const background = signal<Status | null>(null);
  const backgroundActive = () => background() !== null;
  const displayed = () => online() ? status() : background() ?? status();
  const instanceFor = (net: NetworkRow | null) =>
    displayed().rows?.find((row) => net?.network_name && row.networkName === net.network_name);
  const networkDns = (net: NetworkRow) => instanceFor(net)?.magicDnsDomain ?? net.magic_dns_domain;
  const routeFor = (node: Node) => instanceFor(selected())?.routes.find((route) =>
    route.ip && ipv4Address(route.ip) === ipv4Address(node.ipv4_addr));
  const deviceDns = (node: Node) => {
    const instance = instanceFor(selected());
    if (node.id === local() && instance) return localDns(instance);
    const route = routeFor(node);
    const host = route?.host.trim();
    return host && /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(host) && instance?.magicDnsDomain
      ? host + "." + instance.magicDnsDomain : undefined;
  };
  const deviceHealth = (node: Node): DeviceHealth => {
    if (node.status !== "online") return { label: t("offline"), tone: "muted" };
    const us = routeFor(node)?.latency;
    if (us != null && us >= 150_000) return {
      label: t("highLatency") + " · " + (us / 1000).toFixed(1) + " ms", tone: "warning",
    };
    return { label: [t("online"), us ? (us / 1000).toFixed(1) + " ms" : ""].filter(Boolean).join(" · "),
      tone: "success", heartbeat: node.seen };
  };

  const pendingService = signal<ServiceAction | null>(null);
  const confirmLogout = signal(false);
  const resumeStartup = signal(false);
  const rememberLogin = signal(false);
  const { Telemetry, Updates, release } = services(() => !!username());
  let auth = 0,
    reading = false;
  const machine = (async () => {
    const stored = await Storage.getItem("machine");
    if (stored) return stored;
    const id = Ming.machine();
    await Storage.setItem("machine", id);
    return id;
  })();
  const storedName = Storage.getItem("name").then((v) => {
    if (v) name.set(v);
  });
  Storage.getItem("displayZone").then(value => {
    if (value && offsets.includes(Number(value))) zone.set(value);
  }).catch(() => {});
  Storage.getItem("hub").then((v) => {
    if (v) hub.set(v);
  });
  const showingPort = signal(false);
  const validPort = () => /^\d{1,5}$/.test(port()) && Number(port()) >= 1 && Number(port()) <= 65535;
  const port = signal(""),
    serveIP = signal(""),
    serveConfirm = signal(false),
    wifi = signal("");
  let lastWifi = "",
    candidate = "",
    checkingWifi = false;
  if (isAvailable) {
    void checkServiceUpgrade();
    effect(() => {
      const timer = setInterval(() => {
        if (!busy()) void readService();
      }, 4000);
      return () => clearInterval(timer);
    });
    Storage.getItem("wifi").then((v) => wifi.set(v ?? ""));
    effect(() => {
      const timer = setInterval(async () => {
        if (checkingWifi || busy() || !wifi() || !status().saved) return;
        checkingWifi = true;
        try {
          const current = (await call("wifi"))?.ssid;
          if (!current) return;
          if (candidate !== current) {
            candidate = current;
            return;
          }
          if (lastWifi === current) return;
          lastWifi = current;
          if (!online() && wifi() === current)
            await run(() => connect("resume"), "connect");
        } catch {
        } finally {
          checkingWifi = false;
        }
      }, 8000);
      return () => clearInterval(timer);
    });
  }
  const endpoints = () =>
    (status().rows ?? [])
      .flatMap(({ ip }) => ip ? [{ value: ipv4Address(ip), title: ipv4Address(ip) }] : []);
  const query = signal(""),
    editing = signal(false),
    confirmGateway = signal(false),
    subnets = signal(""),
    provide = signal(false),
    exitNode = signal(""),
    magic = signal(false);
  const sharing = signal<{
    network: number;
    revision: number;
    dns_allowed: boolean;
    exit_nodes?: string[];
    enable_exit_node?: boolean;
    proxy_cidrs?: string[];
  } | null>(null);
  const filtered = () =>
    nodes().filter((n) =>
      [n.hostname, n.ipv4_addr]
        .join(" ")
        .toLowerCase()
        .includes(query().toLowerCase()),
    );
  const files = transfers(
    call,
    run,
    local,
    nodes,
    () => {
      page.set(1);
      details.set(null);
    },
    bytes,
  );
  const FilePanel = files.Panel,
    FilePreview = files.Preview;
  effect(() => {
    if (findPeer()) {
      page.set(1);
      details.set(null);
      query.set("");
      findPeer.set(false);
    }
  });
  async function applyGateway() {
    confirmGateway.set(false);
    const conf = sharing()!;
    const exits =
      exitNode() === "none"
        ? []
        : exitNode() === "keep"
          ? conf.exit_nodes
          : [exitNode()];
    await call("sharing", {
      node: local(),
      network: conf.network,
      revision: conf.revision,
      fields: {
        proxy_cidrs: subnets()
          .split(/[,，]/)
          .map((v) => v.trim())
          .filter(Boolean),
        enable_exit_node: provide(),
        exit_nodes: provide() ? [] : exits,
        ...(conf.dns_allowed ? { enable_magic_dns: magic() } : {}),
      },
    });
    await inspect(selected()!);
  }
  const invalidName = () => {
    const value = name().trim();
    if (!value || /[\x00-\x1f\x7f]/.test(value)) return true;
    try {
      return (
        encodeURIComponent(value).replace(/%[\da-f]{2}/gi, ".").length > 100
      );
    } catch {
      return true;
    }
  };
  const online = () => status().state !== "offline";
  const preview = () => Ming.preview(input());
  const importLink = (url: string) => {
    restore();
    page.set(0);
    if (!Ming.preview(url)) {
      input.set("");
      error.set("invalid");
      return;
    }
    input.set(url);
    error.set(online() ? "stopFirst" : null);
  };
  effect(() => UrlScheme.on("open", (e) => importLink(e.url)));
  function update(s: Status) {
    if (s.errorHint) error.set(s.errorHint);
    if (s.state !== status().state) {
      const now = new Date();
      history.set(
        [
          {
            id: Ming.machine(),
            time: now.getTime(),
            state: s.state,
          },
          ...history(),
        ].slice(0, 40),
      );
    }
    if (s.state !== "offline" || !backgroundActive()) updateRates(s);
    if (s.profiles) {
      profiles.set(s.profiles);
      currentProfile.set(s.selectedProfile ?? null);
    }
    status.set(s);
  }
  function updateRates(s: Status) {
    const rows = s.rows ?? [];
    const key = [s.runtime, ...rows.map((row) => row.id).sort()].join(",");
    const rx = rows.reduce((sum, row) => sum + row.rx, 0);
    const tx = rows.reduce((sum, row) => sum + row.tx, 0);
    const time = Date.now();
    if (sample && rows.length && sample.key === key && rx >= sample.rx &&
        tx >= sample.tx && time > sample.time) {
      const elapsed = (time - sample.time) * 1.024;
      const current = rates();
      rates.set({
        down: [...current.down, (rx - sample.rx) / elapsed].slice(-24),
        up: [...current.up, (tx - sample.tx) / elapsed].slice(-24),
      });
    } else rates.set({ down: [], up: [] });
    sample = { key, time, rx, tx };
  }
  async function call(action: string, params: object = {}) {
    const result = JSON.parse(
      await Ming.command(
        action,
        JSON.stringify({
          machine: await machine,
          name: name().trim(),
          ...params,
        }),
      ),
    );
    if (result?.error) {
      if (result.error === "loginRequired") {
        details.set(null);
        username.set("");
        selected.set(null);
        networks.set([]);
      }
      throw result.error;
    }
    return result;
  }
  async function run(task: () => Promise<void>, kind?: TranslationKey, canRetry = false) {
    if (busy()) return;
    busy.set(true);
    connecting.set(kind === "connect");
    error.set(null);
    failedAction.set(null);
    retry.set(null);
    try {
      await task();
    } catch (e) {
      if (e === "vault") update(await call("status"));
      const failure = typeof e === "string" ? (e as TranslationKey) : "failed";
      error.set(failure);
      if (kind) {
        failedAction.set(kind);
        if (canRetry && failure === "failed") retry.set({ task, action: kind });
      }
    } finally {
      busy.set(false);
      connecting.set(false);
    }
  }
  effect(() => {
    const timer = setInterval(async () => {
      if (reading || busy() || !online()) return;
      reading = true;
      try {
        update(await call("status"));
      } catch {
        error.set("failed");
      } finally {
        reading = false;
      }
    }, 2500);
    return () => clearInterval(timer);
  });
  async function scan() {
    try {
      if (!(await Camera.available())) throw Error();
      const photo = await Camera.takePhoto({ maxDimension: 2048 });
      if (photo)
        importLink(
          await Ming.scan(new Uint8Array(await photo.file.arrayBuffer())),
        );
    } catch {
      error.set("camera");
    }
  }
  let serviceRequest = 0;
  async function readService() {
    const request = ++serviceRequest;
    try {
      const result = await call("daemon", { op: "status" });
      if (request !== serviceRequest) return;
      const temporary = result?.runtime === "temporary";
      const stopped = ["notInstalled", "stopped"].includes(result?.state);
      serviceState.set(
        temporary ? "notInstalled" : !result?.state ? "unknown" :
        stopped ? result.state : "running",
      );
      background.set(result?.state && !stopped ? result : null);
      if (background() && !online()) updateRates(background()!);
    } catch {
      if (request === serviceRequest) serviceState.set("unknown");
    }
  }
  async function checkServiceUpgrade() {
    try {
      const installed = await call("daemon", { op: "inspect" });
      serviceUpgrade.set(installed?.updateAvailable === true);
    } catch {
      serviceUpgrade.set(false);
    }
  }
  async function manageService() {
    const op = pendingService();
    pendingService.set(null);
    if (!op) return;
    ++serviceRequest;
    try {
      const result = await call("daemon", { op });
      serviceState.set(result.state);
      update(await call("status"));
      if (op === "upgrade") void toast(t("serviceUpgraded"), { kind: "success" });
    } finally {
      await readService();
      await checkServiceUpgrade();
    }
  }
  async function connect(action: string, id?: string) {
    if (isAvailable && ["connect", "resume", "register", "switchProfile"].includes(action)) {
      await readService();
      if (backgroundActive()) throw "stopFirst";
    }
    if (action === "disconnect") {
      lastWifi = wifi();
      showingPort.set(false);
      port.set("");
      serveIP.set("");
    }
    update(await call(action, { input: input(), id, profileLabel: addingConnection() ? profileLabel() : "" }));
    if (action === "connect" || action === "switchProfile") {
      input.set("");
      profileLabel.set("");
      addingConnection.set(false);
    }
    name.set(name().trim());
    await Storage.setItem("name", name());
  }
  Storage.getItem("remember").then(async (flag) => {
    await storedName;
    const enabled = flag === "1" || (isAvailable && flag !== "0");
    if (isAvailable) {
      await readService();
      resumeStartup.set(
        enabled && (await Storage.getItem("resumeStartup")) === "1",
      );
    }
    if (!enabled) {
      if (platform.os === "ios")
        await run(async () => update(await call("status")));
      return;
    }
    await run(async () => {
      const restored = await call("restore");
      rememberLogin.set(true);
      update(await call("status"));
      if (
        resumeStartup() &&
        status().saved &&
        !online() &&
        !backgroundActive() &&
        serviceState() !== "unknown"
      )
        await connect("resume");
      if (restored.account) {
        const me = await call("poll");
        username.set(me.user.display_name);
        await refresh();
      }
    });
  });
  async function refresh() {
    networksLoading.set(true);
    try { networks.set(await call("networks")); }
    finally { networksLoading.set(false); }
  }
  async function inspect(net: NetworkRow) {
    const entering = selected()?.id !== net.id || !!details();
    const result = await call("detail", { id: net.id });
    managed.set(null);
    device.set("");
    files.reset();
    if (entering) query.set("");
    editing.set(false);
    local.set(result.local ?? "");
    if (local() && result.nodes.some((n: Node) => n.id === local() && n.mine)) {
      const data = await call("config", { node: local() });
      files.load(data.sharing?.file_resume_mib ?? data.sharing?.file_mib ?? 0);
    }
    details.set(null);
    nodes.set([...result.nodes].sort((a: Node, b: Node) => Number(b.status === "online") - Number(a.status === "online")));
    routes.set(result.routes.map((r: { cidr: string }) => r.cidr));
    selected.set(net);
    if (entering) enterDetails();
  }
  let pollingNodes = false;
  effect(() => {
    const timer = setInterval(async () => {
      const net = selected();
      if (!net || page() !== 1 || busy() || pollingNodes) return;
      pollingNodes = true;
      try {
        const rows: Node[] = await call("nodes", { id: net.id });
        if (!Array.isArray(rows) || selected()?.id !== net.id || busy()) return;
        const liveById = new Map(rows.map((row) => [row.id, row]));
        nodes.set(rows);
        const detail = details();
        const latest = detail && liveById.get(detail.node.id);
        if (detail && latest) details.set({ ...detail, node: latest });
      } catch {
        // Manual refresh continues to surface request errors.
      } finally {
        pollingNodes = false;
      }
    }, 8000);
    return () => clearInterval(timer);
  });
  async function refreshNode() {
    const current = details()?.node;
    const net = selected();
    if (!current || !net) return;
    const result = await call("detail", { id: net.id });
    const fresh = result.nodes.find((node: Node) => node.id === current.id);
    nodes.set(result.nodes);
    if (fresh) await inspectNode(fresh);
    else closeNodeDetails();
  }
  async function loadDevices() {
    const devices: { id: string; hostname: string; os: string }[] =
      await call("devices");
    managed.set(
      devices
        .filter((d) => !nodes().some((n) => n.device_id === d.id))
        .map((d) => ({
          title: [d.hostname, d.os, d.id.slice(-6)].filter(Boolean).join(" · "),
          value: d.id,
        })),
    );
  }
  async function inspectNode(node: Node) {
    const entering = details()?.node.id !== node.id;
    effectiveOpen.set(false);
    const data = await call("config", { node: node.id });
    editing.set(false);
    sharing.set(data.sharing ?? null);
    subnets.set((data.sharing?.proxy_cidrs ?? []).join(", "));
    provide.set(!!data.sharing?.enable_exit_node);
    exitNode.set(
      data.sharing?.exit_nodes?.length > 1
        ? "keep"
        : (data.sharing?.exit_nodes?.[0] ?? "none"),
    );
    magic.set(!!data.effective.magic_dns_enabled);
    details.set({
      node,
      config: data.effective,
      phase: data.apply_status,
      routes: data.assigned_subnet_routes.map((r: { cidr: string }) => r.cidr),
    });
    if (entering) enterDetails();
  }
  function cancel() {
    auth++;
    code.set("");
    verification.set("");
  }
  async function login() {
    const grant = await call("login", { hub: hub() });
    await Storage.setItem("hub", hub());
    const generation = ++auth;
    code.set(grant.code);
    verification.set(grant.url);
    const end = Date.now() + grant.ttl * 1000;
    const poll = async () => {
      if (auth !== generation) return;
      if (Date.now() >= end) {
        cancel();
        error.set("expired");
        return;
      }
      try {
        const me = await call("poll");
        if (auth !== generation) return;
        cancel();
        username.set(me.user.display_name);
        await refresh();
      } catch (e) {
        if (auth !== generation) return;
        if (e === "pending") {
          setTimeout(poll, grant.interval * 1000);
          return;
        }
        cancel();
        error.set(e as TranslationKey);
      }
    };
    setTimeout(poll, grant.interval * 1000);
    await openUrl(grant.url);
  }
  async function remove() {
    const target = confirm();
    confirm.set(null);
    if (!target) return;
    await call(target.action, target);
    if (target.action === "delete") {
      selected.set(null);
      await refresh();
    } else if (selected()) await inspect(selected()!);
  }
  async function logout() {
    cancel();
    files.reset();
    files.clear();
    local.set("");
    update(await call("logout"));
    profiles.set([]);
    currentProfile.set(null);
    addingConnection.set(false);
    profileLabel.set("");
    resumeStartup.set(false);
    await Storage.removeItem("resumeStartup");
    selected.set(null);
    details.set(null);
    networks.set([]);
    nodes.set([]);
    routes.set([]);
    username.set("");
    input.set("");
    history.set([]);
  }
  if (isAvailable) effect(() => {
    const snapshot = displayed();
    const localIp = snapshot.rows?.find((row) => row.ip)?.ip;
    const ip = localIp ? ipv4Address(localIp) : null;
    trayConnection.set({
      state: t(snapshot.state),
      ip,
      copy: ip ? () => copy(ip) : undefined,
      active: online(),
      change: backgroundActive() || busy() ? undefined : () => {
        if (online()) {
          void run(() => connect("disconnect"));
        } else if (status().saved && !invalidName()) {
          void run(() => connect("resume"), "connect");
        } else {
          restore();
          page.set(0);
        }
      },
    });
  });
  function backToNetworkList() {
    if (page() === 3) {
      navigate(2);
      return true;
    }
    if (page() !== 1) return false;
    if (details()) closeNodeDetails();
    else if (selected()) closeNetworkDetails();
    else if (verification()) cancel();
    else return false;
    return true;
  }
  if (platform.os === "android") BackHandler.on("press", backToNetworkList);
  if (isAvailable) keymap.bind("mod+,", () => navigate(2, false));

  let content: ScrollRef | undefined;
  function animatePageChange() {
    void pageMotion.play({
      duration: token("duration"),
      easing: "easeOut",
      keyframes: [
        { opacity: 0.88, translateY: 4 },
        { opacity: 1, translateY: 0 },
      ],
    });
  }
  function ConnectionControls() {
    return <If when={online()}>
      <View class="flex-row items-center gap-2">
        <Button variant="outline" testID="disconnect" disabled={busy()}
          onPress={() => run(() => connect("disconnect"))}>{t("disconnect")}</Button>
        <If when={isAvailable && !!endpoints().length && !status().service}>
          <IconAction icon={showingPort() ? "x" : "plus"} testID="togglePort"
            label={t(showingPort() ? "cancel" : "sharePort")} disabled={busy()}
            onPress={() => showingPort.set(!showingPort())} />
        </If>
      </View>
    </If>;
  }
  function ConnectionTraffic() {
    return <If when={rates().down.length > 0}>
      <View class={compact() ? "gap-2" : "flex-row gap-2"}>
        <TrafficRate label={t("downloadRate")} values={rates().down} />
        <TrafficRate upload label={t("uploadRate")} values={rates().up} />
      </View>
    </If>;
  }
  function enterDetails() {
    content?.scrollTo({ y: 0, animated: false });
    animatePageChange();
  }
  function navigate(index: number, animate = true) {
    content?.scrollTo({ y: 0, animated: false });
    if (page() === index) return;
    page.set(index);
    if (animate) animatePageChange();
    error.set(null);
  }
  function closeNodeDetails() {
    details.set(null);
    animatePageChange();
  }
  function closeNetworkDetails() {
    selected.set(null);
    animatePageChange();
  }
  return (
    <View
      class="flex-1 bg-background"
      style={{
        paddingTop: "env(safe-area-inset-top)",
        paddingBottom: "env(safe-area-inset-bottom)",
        paddingLeft: "env(safe-area-inset-left)",
        paddingRight: "env(safe-area-inset-right)",
      }}
    >
      <View class="flex-1 w-full" style={{ flexDirection: desktop() ? "row" : "column" }}>
        {desktop() && (
          <View class="shrink-0 bg-rail border-r border-border px-4 py-6 gap-6" style={{ width: 192 }}>
            <View class="flex-row items-center gap-3 px-2">
              <Image src={mark} style={{ width: 32, height: 32 }} />
              <Text class="text-xl font-bold text-foreground">{t("brand")}</Text>
            </View>
            <Navigation sidebar current={Math.min(page(), 2)} onChange={navigate} />
          </View>
        )}
        <View class="flex-1 min-w-0">
          <View class="border-b border-border bg-card">
            <View class="w-full self-center flex-row items-center justify-between gap-3"
              style={{ maxWidth: 1280, paddingHorizontal: desktop() ? 28 : 16, paddingVertical: desktop() ? 20 : 12 }}>
              {page() === 3 && <IconAction icon="chevron-left" label={t("back")} onPress={() => navigate(2)} />}
              <Text class="flex-1 text-2xl font-bold text-foreground">{t(page() === 3 ? "about" : destinations[page()].title)}</Text>
              <Badge accessibilityLiveRegion="polite" variant={
                connecting() ? "warning" : displayed().state === "running" ? "success" :
                  displayed().state === "fault" ? "destructive" : online() || backgroundActive() ? "warning" : "secondary"
              } class="shrink-0">
                {t(connecting() ? "connecting" : displayed().state)}
              </Badge>
            </View>
          </View>
          <Scroll testID="content" class="flex-1" ref={(scroll) => { content = scroll; }}>
            <View class="w-full self-center gap-5"
              style={{ maxWidth: 1280, paddingHorizontal: desktop() ? 28 : 16, paddingVertical: desktop() ? 24 : 16, ...pageMotion.style }}>
          {release() && page() !== 3 && (
            <Button variant="outline"
              onPress={() => navigate(3)}>{t("available") + " " + release()!.version}</Button>
          )}
          {page() === 0 && serviceUpgrade() && (
            <Button variant="outline" icon="download" class="self-start" disabled={busy()}
              testID="upgradeService" onPress={() => pendingService.set("upgrade")}>
              {t("upgradeService")}
            </Button>
          )}
          {error() && (
            <Notice
              warning={error() !== "pending"}
              message={[failedAction() ? t(failedAction()!) : "",
                error() === "failed" ? t("failedHelp") : t(error()!)].filter(Boolean).join(" · ")}
              action={retry() ? t("retry") : undefined}
              onAction={() => {
                const current = retry();
                if (current) void run(current.task, current.action, true);
              }}
              dismiss={t("close")}
              onDismiss={() => { error.set(null); retry.set(null); }}
            />
          )}
            {page() === 0 && (
              <View
                class="gap-4"
                style={{ flexDirection: split() ? "row" : "column" }}
              >
                <View class="gap-4" style={{ width: split() ? "58%" : "100%" }}>
                  {backgroundActive() && !online() && (
                    <SummaryCard
                      title={t(displayed().runtime === "temporary" ? "localDaemon" : "systemService")}
                      body={t(displayed().runtime === "temporary" ? "temporaryHint" : "serviceMode")}
                    />
                  )}
                  {!backgroundActive() && !!profiles().length && (
                    <View class="flex-row items-center gap-2">
                      <View class="min-w-0" style={{ maxWidth: "75%" }}>
                        <SelectField label={t("switchConnection")} size={mobile ? "lg" : "md"} disabled={busy()}
                          items={profiles().map((profile) => ({ value: profile.id, title: profile.label }))}
                          value={currentProfile()} onChange={({ value }) => {
                            if (value && value !== currentProfile()) switchingProfile.set(value);
                          }} />
                      </View>
                      <View class="self-end">
                        <IconAction icon={addingConnection() ? "x" : "plus"}
                          label={t(addingConnection() ? "cancel" : "addConnection")} disabled={busy()}
                          onPress={() => {
                            addingConnection.set(!addingConnection());
                            input.set("");
                            profileLabel.set("");
                          }} />
                      </View>
                    </View>
                  )}
                  {!backgroundActive() && (!online() || addingConnection()) && (
                    <Card>
                      <CardContent class="gap-3">
                      {!compact() && <Text class="text-xl font-bold text-foreground">{t("joinNetworkTitle")}</Text>}
                      {addingConnection() && <TextField label={t("connectionName")} value={profileLabel()}
                        onChange={({ value }) => profileLabel.set(value)} />}
                      <TextField
                        label={t("name")}
                        value={name()}
                        testID="deviceName"
                        invalid={invalidName()}
                        hint={invalidName() ? t("invalidName") : ""}
                        size="lg"
                        onChange={({ value }) => name.set(value)}
                      />
                      <View class="flex-row gap-2 items-center">
                        {mobile && (
                          <Button variant="outline"
                            testID="scan"
                            class="flex-1"
                            size="lg"
                            disabled={busy()}
                            onPress={() => run(scan)}>{t("scan")}</Button>
                        )}
                        <Button variant="outline"
                          testID="paste"
                          class="flex-1"
                          size="lg"
                          disabled={busy()}
                          onPress={() =>
                            run(async () =>
                              importLink((await Clipboard.readText()).trim()),
                            )
                          }>{t("paste")}</Button>
                      </View>
                      <SetupLinkField
                        invalid={!!input() && !preview()}
                        label={t("address")}
                        size="lg"
                        reveal={t("show")} conceal={t("hideLink")}
                        value={input()}
                        hint={
                          input() ? (preview() ? "" : t("invalid")) : "ming://join?…   ·   tcp://host:22020/token"
                        }
                        onChange={({ value }) => input.set(value.trim())}
                      />
                      {!!preview() && (
                        <View class="gap-2">
                          <View class="flex-row gap-2 items-center">
                            <Icon name="info" class="text-foreground" />
                            <Text class="text-muted-foreground text-sm">
                              {t("trust")}
                            </Text>
                          </View>
                          <Text class="text-foreground font-bold">
                            {preview()}
                          </Text>
                        </View>
                      )}
                      <Button
                        testID="connect" loading={connecting()}
                        variant="default"
                        size="lg"
                        disabled={busy() || !preview() || invalidName()}
                        onPress={() => run(() => connect("connect"), "connect")}>{connecting() ? t("connecting") : t("connect")}</Button>
                      {status().saved && !online() && !addingConnection() && (
                        <Button variant="outline"
                          disabled={busy() || invalidName()}
                          onPress={() => run(() => connect("resume"), "connect")}>{t("resume")}</Button>
                      )}
                      </CardContent>
                    </Card>
                  )}
                  {(online() || backgroundActive()) && (
                    <Card><CardContent><LocalConnection snapshot={displayed()} fallbackName={online() ? name() : undefined}
                      copy={copy}
                      controls={<ConnectionControls />}
                      traffic={<ConnectionTraffic />}
                     /></CardContent></Card>
                  )}
                  {online() && (
                    <View class="gap-3">
                      {status().state === "tunRequired" && (
                        <View class="gap-2">
                          <Notice
                            message={t(
                              status().tunMissing ? "tunMissing" : "tunHelp",
                            )}
                          />
                          {!status().tunMissing && (
                            <Button
                              testID="authorizeTun"
                              variant="default"
                              size="lg"
                              disabled={busy()}
                              onPress={() => run(() => connect("authorizeTun"), "connect")}>{t("authorizeTun")}</Button>
                          )}
                        </View>
                      )}
                      {status().state === "waiting" && (
                        <Notice message={t("waitingHelp")} />
                      )}
                      {isAvailable &&
                        !!endpoints().length &&
                        (status().service ? (
                          <View class="flex-row items-center gap-2">
                            <Icon name="activity"
                              size="md"
                              class="text-foreground"
                            />
                            <Text class="flex-1 text-foreground">
                              {status().service}
                            </Text>
                            <IconAction
                              icon="minus"
                              label={t("stopPort")}
                              disabled={busy()}
                              onPress={() =>
                                run(async () => {
                                  update(await call("serve", { stop: true }));
                                  showingPort.set(false);
                                })
                              }
                            />
                          </View>
                        ) : (
                          showingPort() && (
                            <View class="gap-2">
                              <SelectField
                                label={t("sharePort")}
                                items={endpoints()}
                                value={serveIP()}
                                placeholder="IPv4"
                                onChange={({ value }) => serveIP.set(value ?? "")}
                              />
                              <TextField
                                label="TCP"
                                placeholder="8080"
                                value={port()}
                                onChange={({ value }) => port.set(value)}
                              />
                              <Button variant="outline"
                                disabled={busy() || !serveIP() || !validPort()}
                                onPress={() => serveConfirm.set(true)}>{t("sharePort")}</Button>
                            </View>
                          )
                        ))}
                    </View>
                  )}
                </View>
                <View class={split() ? "flex-1 gap-4" : "gap-3"}>
                  {(online() || backgroundActive()) ? (
                    <PeerPaths snapshot={displayed()} copy={copy} />
                  ) : split() && (
                    <Section title={t("setupHelp")}>
                      <Text class="text-sm text-muted-foreground">{t("inviteGuide")}</Text>
                      <Text class="text-sm text-muted-foreground">{t("tcpGuide")}</Text>
                    </Section>
                  )}
                  {(isAvailable || !!history().length || (!split() && !online() && !backgroundActive())) && <Accordion value={advanced()} onChange={({ value }) => advanced.set(value)}>
                    <AccordionItem value="advanced">
                      <AccordionTrigger>{t("advanced")}</AccordionTrigger>
                      <AccordionPanel>
                        <View class="gap-5">
                          {!split() && !online() && !backgroundActive() && (
                            <Section title={t("setupHelp")}>
                              <Text class="text-sm text-muted-foreground">{t("inviteGuide")}</Text>
                              <Text class="text-sm text-muted-foreground">{t("tcpGuide")}</Text>
                            </Section>
                          )}
                          {isAvailable && (
                            <Section title={t("systemService")}>
                              <View class="gap-2">
                                <View class="flex-row items-center gap-2">
                                  <Icon name="settings"
                                    size="md"
                                    class="text-foreground"
                                  />
                                  <View class="flex-1">
                                    <Badge presentation="dot" variant={serviceActive() ? "success" : "secondary"}>
                                      {t(serviceActive() ? "serviceActive" : serviceState())}
                                    </Badge>
                                  </View>
                                  {serviceState() === "unknown" ? (
                                    <IconAction
                                      icon="chevrons-up-down"
                                      label={t("serviceCheck")}
                                      disabled={busy()}
                                      onPress={() => run(readService)}
                                    />
                                  ) : serviceState() === "notInstalled" ? (
                                    <IconAction
                                      icon="plus"
                                      testID="installService"
                                      label={t("installService")}
                                      disabled={busy() || !status().saved || backgroundActive()}
                                      onPress={() => pendingService.set("install")}
                                    />
                                  ) : (
                                    <View class="flex-row items-center gap-2">
                                      <IconAction
                                        icon={serviceActive() ? "minus" : "arrow-right"}
                                        testID="powerService"
                                        label={t(
                                          serviceActive()
                                            ? "stopService"
                                            : "startService",
                                        )}
                                        disabled={
                                          busy() || (!serviceActive() && (online() || backgroundActive()))
                                        }
                                        onPress={() =>
                                          pendingService.set(
                                            serviceActive() ? "stop" : "start",
                                          )
                                        }
                                      />
                                      <IconAction
                                        icon="trash-2"
                                        testID="uninstallService"
                                        label={t("uninstall")}
                                        disabled={busy()}
                                        onPress={() => pendingService.set("uninstall")}
                                      />
                                    </View>
                                  )}
                                </View>
                                {serviceState() === "notInstalled" &&
                                  !status().saved && (
                                    <Text class="text-sm text-muted-foreground">
                                      {t("serviceHint")}
                                    </Text>
                                  )}
                                {serviceState() === "stopped" && (
                                  <Text class="text-sm text-muted-foreground">
                                    {t(online() ? "disconnectFirst" : "serviceIdle")}
                                  </Text>
                                )}
                              </View>
                            </Section>
                          )}
                          {!!history().length && (
                            <Section title={t("logs")}>
                              <View class="gap-1">
                                {history().slice(0, historyExpanded() ? undefined : 3).map((entry) =>
                                  <Text class="text-sm text-muted-foreground py-1">{localDate(entry.time, true)} {t(entry.state)}</Text>
                                )}
                                {history().length > 3 && <Button variant="ghost" size="sm"
                                  onPress={() => historyExpanded.set(!historyExpanded())}>
                                  {t(historyExpanded() ? "collapseHistory" : "expandHistory")}
                                </Button>}
                              </View>
                            </Section>
                          )}
                        </View>
                      </AccordionPanel>
                    </AccordionItem>
                  </Accordion>}
                </View>
              </View>
            )}
            {page() === 1 && (
              <View class="gap-4" style={{ maxWidth: split() ? 1120 : 820 }}>
                {files.draft() && !selected() && <FilePreview />}
                {!username() && !code() && (
                  <Card style={{ maxWidth: split() ? 560 : undefined }}>
                    <CardContent class="gap-3">
                      <Text class="text-lg font-bold text-foreground">{t("hubCardTitle")}</Text>
                      <TextField
                        label={t("hub")}
                        hint={t("hubHelp")}
                        placeholder="https://hub.example.com"
                        value={hub()}
                        keyboardType="url"
                        size="lg"
                        onChange={({ value }) => hub.set(value.trim())}
                      />
                      <Button
                        testID="login"
                        variant="default"
                        size="lg"
                        disabled={busy() || !hub()}
                        onPress={() => run(login)}>{t("login")}</Button>
                    </CardContent>
                  </Card>
                )}
                {!!code() && (
                  <View class="gap-3">
                    <SummaryCard
                      title={code()}
                      body={t("pending")}
                      action={t("open")}
                      onAction={() => openUrl(verification())}
                    />
                    <Button variant="outline" onPress={cancel}>{t("cancel")}</Button>
                  </View>
                )}
                {!!username() && !selected() && (
                  <View class="gap-3">
                    <SummaryCard
                      title={username()}
                      body={hub()}
                    />
                    <View
                      class={
                        isAvailable ? "flex-row items-center gap-2" : "gap-2"
                      }
                    >
                      <Button variant="default"
                        size={mobile ? "lg" : "md"}
                        class={isAvailable ? "flex-1" : ""}
                        disabled={
                          busy() || online() || backgroundActive() || invalidName()
                        }
                        onPress={() => run(() => connect("register"), "connect")}>{t("register")}</Button>
                      {isAvailable ? (
                        <IconAction
                          icon="arrow-right"
                          label={t("console")}
                          onPress={() => openUrl(hub())}
                        />
                      ) : (
                        <Button variant="outline"
                          onPress={() => openUrl(hub())}>{t("console")}</Button>
                      )}
                    </View>
                    <View class="flex-row items-center gap-2">
                      <Icon name="layout-dashboard" class="text-muted-foreground" />
                      <Text class="flex-1 text-lg font-bold text-foreground">{t("networks")}</Text>
                      <IconAction icon="loader-circle" label={t("refresh")} disabled={busy()}
                        onPress={() => run(refresh, "refresh", true)} />
                      <IconAction icon="plus" label={t("create")} disabled={busy()} onPress={() => newNetwork.set(true)} />
                    </View>
                    <NetworkRows label={t("networks")}
                      rows={networks().map((n) => ({ id: n.id, title: n.name,
                        description: [n.ipv4_cidr, networkDns(n)].filter(Boolean).join(" · ") }))}
                      empty={t(networksLoading() ? "loading" : "empty")}
                      onSelect={(id) => {
                        const network = networks().find((item) => item.id === id);
                        if (network) void run(() => inspect(network));
                      }} />
                  </View>
                )}
                {selected() && details() && (
                  <View class="gap-3">
                    <View
                      class={
                        "flex-row flex-wrap gap-2 items-center"
                      }
                    >
                      {isAvailable ? (
                        <IconAction
                          icon="chevron-left"
                          label={t("back")}
                          onPress={closeNodeDetails}
                        />
                      ) : (
                        <Button variant="outline"
                          onPress={closeNodeDetails}>{t("back")}</Button>
                      )}
                      <View class="flex-1 min-w-0 gap-1">
                        <Text class="text-lg font-bold text-foreground">{details()!.node.hostname}</Text>
                        <DeviceStatus health={deviceHealth(details()!.node)} />
                        <Text class="text-sm text-muted-foreground">{details()!.node.os} · {t(
                          details()!.phase === "applied" ? "applied" :
                            details()!.phase === "failed" ? "applyFailed" : "applying",
                        )}</Text>
                      </View>
                      <IconAction icon="loader-circle" label={t("refresh")} disabled={busy()}
                        onPress={() => run(refreshNode, "refresh", true)} />
                      <DropdownMenu align="end" trigger={<Button variant="ghost" iconOnly icon="ellipsis"
                        accessibilityLabel={t("moreActions")} disabled={busy()} />}>
                        <DropdownMenuItem variant="destructive" icon="trash-2"
                          onSelect={() => confirm.set({ action: "remove", label: details()!.node.hostname, node: details()!.node.id })}>
                          {t("remove")}
                        </DropdownMenuItem>
                      </DropdownMenu>
                    </View>
                    <CopyAddress label={t("ipv4")} value={ipv4Address(details()!.node.ipv4_addr)}
                      copyLabel={t("copyIp")} copy={copy} />
                    {deviceDns(details()!.node) && <CopyAddress label={t("magicDns")} value={deviceDns(details()!.node)!}
                      copyLabel={t("copyMagicDns")} copy={copy} />}
                    {isAvailable && details()!.node.id !== local() && (
                      <View class="flex-row gap-2">
                        {(["ssh", "rdp"] as const).map((protocol) => (
                          <IconAction icon={protocol === "ssh" ? "chevron-right" : "layout-dashboard"}
                            label={protocol.toUpperCase()} disabled={busy()}
                            onPress={() => run(async () => {
                              await call("remote", { ip: ipv4Address(details()!.node.ipv4_addr), protocol });
                            })} />
                        ))}
                      </View>
                    )}
                    {details()!.node.id === local() &&
                      details()!.node.mine &&
                      sharing() && (
                        <View class="gap-3">
                          <Button variant="outline"
                            onPress={() => editing.set(!editing())}>{t("gateway")}</Button>
                          {editing() && (
                            <View class="gap-3">
                              <TextField
                                label={t("publish")}
                                value={subnets()}
                                placeholder="192.168.10.0/24"
                                onChange={({ value }) => subnets.set(value)}
                              />
                              <SettingRow
                                label={t("provide")}
                                checked={provide()}
                                onChange={({ checked: value }) => provide.set(value)}
                              />
                              {!provide() && (
                                <SelectField
                                  label={t("exit")}
                                  value={exitNode()}
                                  items={[
                                    { title: t("noneExit"), value: "none" },
                                    ...(sharing()!.exit_nodes?.length! > 1
                                      ? [
                                          {
                                            title:
                                              sharing()!.exit_nodes!.join(", "),
                                            value: "keep",
                                          },
                                        ]
                                      : []),
                                    ...nodes()
                                      .filter(
                                        (n) =>
                                          n.provides_exit && n.id !== local(),
                                      )
                                      .map((n) => ({
                                        title: n.hostname + " · " + ipv4Address(n.ipv4_addr),
                                        value: ipv4Address(n.ipv4_addr),
                                      })),
                                  ]}
                                  onChange={({ value }) => exitNode.set(value ?? "")}
                                />
                              )}
                              {sharing()!.dns_allowed && (
                                <SettingRow
                                  label={t("magicDns")}
                                  checked={magic()}
                                  onChange={({ checked: value }) => magic.set(value)}
                                />
                              )}
                              <Button variant="outline"
                                onPress={() => confirmGateway.set(true)}>{t("applyGateway")}</Button>
                            </View>
                          )}
                        </View>
                      )}
                    <SummaryCard
                      title={t("routes")}
                      body={details()!.routes.join("\n") || "—"}
                    />
                    {!!details()!.node.seen && (
                      <Text class="text-sm text-muted-foreground">
                        {t("heartbeat") +
                          " · " +
                          localDate(details()!.node.seen! * 1000)}
                      </Text>
                    )}
                    <Button variant="outline" onPress={() => effectiveOpen.set(!effectiveOpen())}>{t("effective")}</Button>
                    {effectiveOpen() && (
                    <Details
                      title={t("effective")}
                      terms={Object.keys(details()!.config).map((k) =>
                        fields[k] ? t(fields[k]) : k,
                      )}
                      details={Object.entries(details()!.config).map(
                        ([k, v]) =>
                          k === "ipv4" && typeof v === "string"
                            ? ipv4Address(v)
                            : k === "p2p_mode"
                              ? configValue(v)
                              : typeof v === "boolean"
                                ? t(v ? "on" : "off")
                                : String(v ?? "—"),
                      )}
                    />
                    )}
                  </View>
                )}
                {selected() && !details() && (
                  <View class="gap-3">
                    <View
                      class={
                        "flex-row flex-wrap gap-2 items-center"
                      }
                    >
                      {isAvailable ? (
                        <IconAction
                          icon="chevron-left"
                          label={t("back")}
                          onPress={closeNetworkDetails}
                        />
                      ) : (
                        <Button variant="outline"
                          onPress={closeNetworkDetails}>{t("back")}</Button>
                      )}
                      <SummaryCard
                        class="flex-1"
                        title={selected()!.name}
                        body={[selected()!.ipv4_cidr, networkDns(selected()!)].filter(Boolean).join(" · ")}
                      />
                      <IconAction icon="loader-circle" label={t("refresh")} disabled={busy()}
                        onPress={() => run(() => inspect(selected()!), "refresh", true)} />
                      <DropdownMenu align="end" trigger={<Button variant="ghost" iconOnly icon="ellipsis"
                        accessibilityLabel={t("moreActions")} disabled={busy()} />}>
                        <DropdownMenuItem variant="destructive" icon="trash-2"
                          onSelect={() => confirm.set({ action: "delete", label: selected()!.name, id: selected()!.id })}>
                          {t("delete")}
                        </DropdownMenuItem>
                      </DropdownMenu>
                    </View>
                    {networks().length > 1 && <SelectField label={t("switchNetwork")} disabled={busy()}
                      items={networks().map((net) => ({ value: net.id, title: net.name }))}
                      value={selected()!.id} onChange={({ value }) => {
                        const target = networks().find((net) => net.id === value);
                        if (target && target.id !== selected()?.id) void run(() => inspect(target));
                      }} />}
                    {!local() && (
                      <Button
                        variant="default"
                        disabled={busy()}
                        onPress={() =>
                          run(async () => {
                            const net = selected()!;
                            await call("join", { id: net.id });
                            await inspect(net);
                          })
                        }>{t("join")}</Button>
                    )}
                    <TextField
                      label={t("findPeer")}
                      value={query()}
                      onChange={({ value }) => query.set(value)}
                    />
                    <NetworkRows label={t("nodes")}
                      rows={filtered().map((n) => ({
                        id: n.id, title: n.hostname,
                        description: [n.id === local() ? t("device") : "", ipv4Address(n.ipv4_addr), deviceDns(n)].filter(Boolean).join(" · "),
                      health: deviceHealth(n),
                      }))}
                      empty={t("noNodes")}
                      onSelect={(id) => {
                        const node = filtered().find((item) => item.id === id);
                        if (node) void run(() => inspectNode(node));
                      }} />
                    {nodes().some((n) => n.id === local() && n.mine) && (
                      <FilePanel />
                    )}
                    {!managed() ? (
                      <Button variant="outline"
                        disabled={busy()}
                        onPress={() => run(loadDevices)}>{t("addDevice")}</Button>
                    ) : managed()!.length ? (
                      <View class="gap-2">
                        <SelectField
                          label={t("addDevice")}
                          size="lg"
                          items={managed()!}
                          value={device()}
                          placeholder={t("chooseDevice")}
                          onChange={({ value }) => device.set(value ?? "")}
                        />
                        <Button variant="outline"
                          disabled={busy() || !device()}
                          onPress={() =>
                            run(async () => {
                              const net = selected()!;
                              await call("join", {
                                id: net.id,
                                device: device(),
                              });
                              await inspect(net);
                            })
                          }>{t("addDevice")}</Button>
                      </View>
                    ) : (
                      <Text class="text-sm text-muted-foreground">
                        {t("noDevices")}
                      </Text>
                    )}
                    <SummaryCard
                      title={t("routes")}
                      body={routes().join("\n") || "—"}
                    />
                  </View>
                )}
              </View>
            )}
            {page() === 2 && (
              <View class="gap-4" style={{ maxWidth: 760 }}>
                <Preferences />
                <SelectField label={t("displayZone")} value={zone()} items={[
                  { title: t("system"), value: "system" },
                  ...offsets.map(offset => ({ title: zoneLabel(offset), value: String(offset) })),
                ]} onChange={({ value }) => void run(async () => {
                  const next = value ?? "system";
                  await Storage.setItem("displayZone", next);
                  zone.set(next);
                })} />
                <Section title={t("accountConnection")}>
                <View class="gap-3">
                <SettingRow
                  label={t("remember")}
                  checked={rememberLogin()}
                  disabled={busy()}
                  onChange={({ checked: value }) =>
                    run(async () => {
                      await call("remember", { enabled: value });
                      rememberLogin.set(value);
                      if (!value) {
                        resumeStartup.set(false);
                        await Storage.removeItem("resumeStartup");
                      }
                      await Storage.setItem("remember", value ? "1" : "0");
                    })
                  }
                />
                {isAvailable && rememberLogin() && (
                  <SettingRow
                    label={t("resumeStartup")}
                    checked={resumeStartup()}
                    disabled={busy() || serviceActive()}
                    onChange={({ checked: value }) => {
                      resumeStartup.set(value);
                      void Storage.setItem("resumeStartup", value ? "1" : "0");
                    }}
                  />
                )}
                {isAvailable && (
                  <TextField
                    label={t("wifiRule")}
                    value={wifi()}
                    hint={t("wifiHint")}
                    onChange={({ value }) => {
                      wifi.set(value);
                      lastWifi = "";
                      void Storage.setItem("wifi", value);
                    }}
                  />
                )}
                {(username() || status().saved) && (
                  <Button variant="ghost" class="self-start" icon="log-out" disabled={busy()}
                    onPress={() => confirmLogout.set(true)}>{t("logout")}</Button>
                )}
                </View>
                </Section>
                <Section title={t("privacyUpdates")}>
                  <View class="gap-3">
                    <Telemetry />
                    {!mobile && status().state === "running" && status().protocol === "ming-v1" && (
                      <View class="gap-3">
                        <SettingRow testID="hostDetails" label={t("hostDetails")} hint={t("hostDetailsHint")}
                          checked={!!status().reporting?.details} onChange={({ checked }) =>
                            void run(async () => update(await call("reporting", { details: checked, load: !!status().reporting?.load })))} />
                        <SettingRow testID="hostLoad" label={t("hostLoad")} hint={t("hostLoadHint")}
                          checked={!!status().reporting?.load} onChange={({ checked }) =>
                            void run(async () => update(await call("reporting", { details: !!status().reporting?.details, load: checked })))} />
                      </View>
                    )}
                  </View>
                </Section>
                <Button variant="outline" icon="info" iconEnd="chevron-right" testID="about"
                  class="self-start" onPress={() => navigate(3)}>{t("about")}</Button>
              </View>
            )}
            {page() === 3 && (
              <View class="gap-5" style={{ maxWidth: 640 }}>
                <Card>
                  <CardContent class="gap-3">
                    <View class="flex-row items-center gap-3">
                      <Image src={mark} style={{ width: 48, height: 48 }} />
                      <View class="gap-1">
                        <Text class="text-xl font-bold text-foreground">{t("brand")}</Text>
                        <Text class="text-sm text-muted-foreground">{t("version")} {appInfo().version ?? "—"}</Text>
                      </View>
                    </View>
                  </CardContent>
                </Card>
                <Section title={t("softwareUpdates")}><Updates /></Section>
                {serviceUpgrade() && (
                  <Section title={t("systemService")}>
                    <Button variant="outline" icon="download" class="self-start" testID="upgradeService"
                      disabled={busy()} onPress={() => pendingService.set("upgrade")}>{t("upgradeService")}</Button>
                  </Section>
                )}
              </View>
            )}
            </View>
          </Scroll>
          {!desktop() && <Navigation current={Math.min(page(), 2)} onChange={navigate} />}
        </View>
      </View>
      <Toaster />
      <Dialog open={newNetwork()} onOpenChange={({ open }) => { if (!open && !busy()) newNetwork.set(false); }}>
        <DialogContent showCloseButton={false}>
          <DialogHeader><DialogTitle>{t("create")}</DialogTitle></DialogHeader>
        <View class="gap-3">
                    <TextField
                      label={t("network")}
                      value={network()}
                      onChange={({ value }) => network.set(value)}
                    />
                    <TextField
                      label={t("cidr")}
                      hint={t("cidrHelp")}
                      placeholder="10.77.8.0/24"
                      value={cidr()}
                      onChange={({ value }) => cidr.set(value.trim())}
                    />
                    <Button variant="default"
                      disabled={busy() || !network().trim()}
                      onPress={() =>
                        run(async () => {
                          await call("create", {
                            network: network(),
                            cidr: cidr(),
                          });
                          cidr.set("");
                          network.set("");
                          await refresh();
                          newNetwork.set(false);
                        })
                      }>{t("create")}</Button>
          <Button variant="outline" disabled={busy()} onPress={() => newNetwork.set(false)}>{t("cancel")}</Button>
        </View>
        </DialogContent>
      </Dialog>
      <ConfirmAction
        open={!!pendingService()}
        title={t(
          pendingService() === "upgrade" ? "upgradeService" :
          pendingService() === "install"
            ? "installService"
            : pendingService() === "uninstall"
              ? "uninstall"
              : pendingService() === "start"
                ? "startService"
                : "stopService",
        )}
        body={t(
          pendingService() === "upgrade" ? "upgradeServiceHelp" :
          pendingService() === "install"
            ? "installHelp"
            : pendingService() === "uninstall"
              ? "uninstallHelp"
              : pendingService() === "start"
                ? "serviceIdle"
                : "stopServiceHelp",
        )}
        danger={pendingService() === "stop" || pendingService() === "uninstall"}
        confirm={t(pendingService() === "upgrade" ? "upgradeServiceAction" :
          pendingService() === "uninstall" ? "uninstallAction" : pendingService() === "stop" ? "stopAction" : "confirm")}
        cancel={t("cancel")}
        onCancel={() => pendingService.set(null)}
        onConfirm={() => run(manageService)}
      />
      <ConfirmAction
        open={serveConfirm()}
        title={serveIP() + ":" + port()}
        body={t("portHint")}
        confirm={t("sharePort")}
        cancel={t("cancel")}
        onCancel={() => serveConfirm.set(false)}
        onConfirm={() => {
          serveConfirm.set(false);
          void run(async () =>
            update(await call("serve", { ip: serveIP(), port: port() })),
          );
        }}
      />
      <ConfirmAction
        open={confirmGateway()}
        title={t("applyGateway")}
        body={t("gatewayHelp")}
        confirm={t("confirm")}
        cancel={t("cancel")}
        onConfirm={() => run(applyGateway)}
        onCancel={() => confirmGateway.set(false)}
      />
      <ConfirmAction open={confirmLogout()} title={t("logout")} body={t("logoutHelp")}
        danger confirm={t("logout")} cancel={t("cancel")}
        onConfirm={() => { confirmLogout.set(false); void run(logout); }}
        onCancel={() => confirmLogout.set(false)} />
      <ConfirmAction open={!!switchingProfile()} title={t("switchConnection")}
        body={[profiles().find((profile) => profile.id === switchingProfile())?.label,
          t("switchConnectionHelp")].filter(Boolean).join("\n")}
        confirm={t("connect")} cancel={t("cancel")}
        onCancel={() => switchingProfile.set(null)} onConfirm={() => {
          const id = switchingProfile();
          switchingProfile.set(null);
          if (id) void run(() => connect("switchProfile", id), "connect");
        }} />
      <ConfirmAction
        open={!!confirm()}
        title={t(confirm()?.action ?? "confirm")}
        body={confirm() ? confirm()!.label + "\n" + t(confirm()!.action === "delete" ? "deleteHelp" : "removeHelp") : ""}
        danger
        confirm={t(confirm()?.action ?? "delete")}
        cancel={t("cancel")}
        onConfirm={() => run(remove)}
        onCancel={() => confirm.set(null)}
      />
    </View>
  );
}

mount(() => {
  preferences();
  if (isAvailable) {
    Application.on("reopen", restore);
  }
  return (
    <Window
      id="main"
      ref={remember}
      title={t("brand")}
      defaultSize={{ width: 1080, height: 740 }}
      minSize={{ width: 320, height: 420 }}
      closeOnPress={!tray()}
      onClosePress={() => {
        if (tray()) main?.hide();
      }}
      restoreBounds
      onModeChange={({ minimized }) => {
        if (minimized && tray()) main?.hide();
      }}
    >
      {App}
    </Window>
  );
});
