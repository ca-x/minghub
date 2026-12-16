import { transfers } from "./src/ui/transfer";
import { services } from "./src/ui/services";
import {
  appInfo,
  Clipboard,
  windowSize,
  effect,
  Image,
  mount,
  openUrl,
  platform,
  Scroll,
  signal,
  Storage,
  Text,
  UrlScheme,
  View,
} from "nsh";
import { t, type TranslationKey } from "nsh/i18n";
import { Application, isAvailable, Window } from "nsh/desktop";
import { Camera } from "nsh-extra";
import {
  AlertDialog,
  Badge,
  Dialog,
  EmptyState,
  Toast,
  IconButton,
  type IconButtonProps,
  Banner,
  Button,
  Card,
  DescriptionList,
  List as NetworkList,
  Panel as ServicePanel,
  Timeline,
  PasswordField,
  Select,
  Sparkline,
  StatusDot,
  Switch,
  NavigationRail,
  TabBar,
  TextField,
} from "ely/ui";
import { Tooltip } from "nsh/base";
import { Icon } from "nsh-icon";
import {
  Monitor,
  ServerCog,
  Router,
  Network,
  Settings,
  Power,
  ScanQrCode,
  ShieldCheck,
} from "nsh-icon-lucide";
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
  rx: number;
  tx: number;
  latency: number | null;
  routes: Route[];
};
type Status = {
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
};
type NetworkRow = { id: string; name: string; ipv4_cidr: string };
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

type Entry = { id: string; time: string; state: TranslationKey };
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
const mobile = platform.os === "android" || platform.os === "ios";

// A network poll can replace the status panel while the pointer is stationary.
const activeTip = signal<string | null>(null);
function ActionIcon(props: IconButtonProps) {
  const show = () => activeTip.set(props.label);
  const hide = () => {
    if (activeTip() === props.label) activeTip.set(null);
  };
  return (
    <IconButton
      testID={props.testID}
      label={props.label}
      glyph={props.glyph}
      disabled={!!props.disabled}
      variant={props.variant ?? "outline"}
      onMouseEnter={show}
      onMouseLeave={hide}
      onPress={() => {
        hide();
        props.onPress?.();
      }}
      tooltip={
        <Tooltip
          open={activeTip() === props.label}
          onOpenChange={({ open }) => (open ? show() : hide())}
          delay={320}
          class="rounded-md bg-foreground px-3 py-2"
        >
          <Text class="text-background text-sm">{props.label}</Text>
        </Tooltip>
      }
    />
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
  const peers = () => rows().flatMap((row) => row.routes).filter((peer) => peer.ip);
  const latency = (value: number | null | undefined) =>
    value == null ? "—" : (value / 1000).toFixed(1) + " ms";
  return (
    <View class="gap-3" testID="localConnection">
      {rows().filter((row) => row.ip).map((row) => (
        <View class="flex-row flex-wrap items-center gap-2">
          <Text class="text-2xl font-semibold text-foreground">{row.ip}</Text>
          <Button label={t("copyIp")} size="small" onPress={() => props.copy(row.ip!)} />
        </View>
      ))}
      {props.controls}
      {props.traffic}
      <DescriptionList variant="cells"
        terms={[t("name"), t("runMode"), t("configServer")]}
        details={[
          props.snapshot.name ?? props.fallbackName ?? "—",
          t(props.snapshot.runtime === "temporary" ? "localDaemon" :
            props.snapshot.runtime === "systemService" || !props.fallbackName ? "systemService" : "foreground"),
          props.snapshot.endpoint ?? "—",
        ]} />
      {rows().map((row) => (
        <DescriptionList variant="cells" terms={[t("latency"), t("received"), t("sent")]}
          details={[latency(row.latency), bytes(row.rx), bytes(row.tx)]} />
      ))}
      {props.snapshot.legacy ? <Banner message={t("serviceReinstallStatus")} /> :
        peers().length ? (
          <View class="gap-2">
            <Text class="text-lg font-semibold text-foreground">{t("nodes")}</Text>
            {peers().map((peer) => (
              <View class="gap-1 rounded border border-border p-2">
                <View class="flex-row flex-wrap items-center gap-2">
                  <Text class="font-semibold text-foreground">{peer.host || "—"}</Text>
                  <Badge label={t(peer.direct ? "pathDirect" : "pathVia")} variant="outline" />
                  <Button label={peer.ip!} variant="quiet" size="small" onPress={() => props.copy(peer.ip!)} />
                </View>
                <Text class="text-sm text-muted-foreground">{[
                  peer.protocol, latency(peer.latency),
                  peer.loss == null ? "" : t("packetLoss") + " " + (peer.loss * 100).toFixed(1) + "%",
                  peer.subnets.join(", "),
                ].filter(Boolean).join(" · ")}</Text>
              </View>
            ))}
          </View>
        ) : <EmptyState title={t("noReachablePeers")} />
      }
    </View>
  );
}

function App() {
  const desktop = () => !mobile && windowSize().width >= 760;
  const split = () => desktop() && windowSize().width >= 960;
  const compact = () => windowSize().width < 380;
  const page = signal(0),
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
  const copied = signal(false);
  const historyExpanded = signal(false);
  const newNetwork = signal(false);
  const effectiveOpen = signal(false);
  const retry = signal<{ task: () => Promise<void>; action: TranslationKey } | null>(null);
  const failedAction = signal<TranslationKey | null>(null);
  const networksLoading = signal(false);
  function copy(value: string) {
    void Clipboard.writeText(value).then(() => copied.set(true)).catch(() => error.set("failed"));
  }
  type ServiceState = "notInstalled" | "running" | "stopped" | "unknown";
  type ServiceAction = "install" | "start" | "stop" | "uninstall";
  const serviceState = signal<ServiceState>("unknown");
  const serviceActive = () => serviceState() === "running";
  const background = signal<Status | null>(null);
  const backgroundActive = () => background() !== null;
  const displayed = () => online() ? status() : background() ?? status();

  const pendingService = signal<ServiceAction | null>(null);
  const confirmLogout = signal(false);
  const resumeStartup = signal(false);
  const recent = () => history().slice(0, 5).reverse();
  const rememberLogin = signal(false);
  const { Panel, release } = services(() => !!username());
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
      .flatMap(({ ip }) => ip ? [{ value: ip.split("/")[0], title: ip }] : []);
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
  effect(() => {
    page();
    selected();
    details();
    activeTip.set(null);
  });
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
            time: now.toLocaleTimeString(),
            state: s.state,
          },
          ...history(),
        ].slice(0, 40),
      );
    }
    if (s.state !== "offline" || !backgroundActive()) updateRates(s);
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
  async function manageService() {
    const op = pendingService();
    pendingService.set(null);
    if (!op) return;
    ++serviceRequest;
    try {
      const result = await call("daemon", { op });
      serviceState.set(result.state);
      update(await call("status"));
    } finally {
      await readService();
    }
  }
  async function connect(action: string) {
    if (isAvailable && ["connect", "resume", "register"].includes(action)) {
      await readService();
      if (backgroundActive()) throw "stopFirst";
    }
    if (action === "disconnect") {
      lastWifi = wifi();
      showingPort.set(false);
      port.set("");
      serveIP.set("");
    }
    update(await call(action, { input: input() }));
    if (action === "connect") input.set("");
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
    const result = await call("detail", { id: net.id });
    managed.set(null);
    device.set("");
    files.reset();
    query.set("");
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
    const ip = snapshot.rows?.find((row) => row.ip)?.ip ?? null;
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
      <View
        class="flex-1 w-full self-center"
        style={{
          maxWidth: desktop() ? 1360 : 720,
          flexDirection: desktop() ? "row" : "column",
          gap: compact() ? 12 : 16,
          paddingTop: compact() ? 10 : 16,
          paddingHorizontal: compact() ? 14 : 20,
        }}
      >
        {desktop() && (
          <View class="gap-2 pb-2">
            <View class="flex-row items-center gap-2 px-3">
              <Image src={mark} style={{ width: 40, height: 40 }} />
              {split() && (
                <Text class="text-xl font-bold text-foreground">
                  {t("brand")}
                </Text>
              )}
            </View>
            <NavigationRail
              label={t("brand")}
              menu={t("toggleSidebar")}
              testID="desktopNav"
              class="flex-1"
              variant={split() ? "expanded" : "rail"}
              items={[t("connect"), t("networks"), t("settings")]}
              glyphs={["link", "grid", "settings"]}
              current={page()}
              onChange={({ index }) => {
                page.set(index);
                error.set(null);
              }}
            />
          </View>
        )}
        <View class="flex-1 gap-3">
          <View class="flex-row items-center gap-3">
            {!desktop() && (
              <Image
                src={mark}
                style={{
                  width: compact() ? 42 : 52,
                  height: compact() ? 42 : 52,
                }}
              />
            )}
            {desktop() && (
              <Icon
                icon={[Monitor, Network, Settings][page()]}
                size={23}
                class="text-foreground"
              />
            )}
            <View class="flex-1 flex-row flex-wrap items-center gap-2">
              {!desktop() && <Text class="text-lg font-bold text-foreground">{t("brand")}</Text>}
              <Text class={desktop() ? "text-2xl font-bold text-foreground" : "text-sm text-muted-foreground"}>
                {[t("connect"), t("networks"), t("settings")][page()]}
              </Text>
            </View>
            <StatusDot
              variant={
                displayed().state === "running"
                  ? "online"
                  : displayed().state === "fault"
                    ? "busy"
                    : online() || backgroundActive()
                      ? "idle"
                      : "offline"
              }
              label={t(
                displayed().state,
              )}
            />
          </View>
          {release() && page() !== 2 && (
            <Button
              label={t("available") + " " + release()!.version}
              onPress={() => page.set(2)}
            />
          )}
          {error() && (
            <Banner
              variant={error() === "pending" ? "info" : "warning"}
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
          <Scroll testID="content" class="flex-1" contentClass="gap-4 pb-6">
            {page() === 0 && (
              <View
                class="gap-4"
                style={{ flexDirection: split() ? "row" : "column" }}
              >
                <View class="gap-4" style={{ width: split() ? "58%" : "100%" }}>
                  {backgroundActive() && !online() && (
                    <Card
                      title={t(displayed().runtime === "temporary" ? "localDaemon" : "systemService")}
                      body={t(displayed().runtime === "temporary" ? "temporaryHint" : "serviceMode")}
                      variant="rail"
                    />
                  )}
                  {!online() && !backgroundActive() && (
                    <View class="gap-4">
                      <TextField
                        label={t("name")}
                        value={name()}
                        testID="deviceName"
                        invalid={invalidName()}
                        hint={invalidName() ? t("invalidName") : ""}
                        size="large"
                        onChange={({ value }) => name.set(value)}
                      />
                      <View class="flex-row gap-2 items-center">
                        {mobile && !compact() && (
                          <Icon
                            icon={ScanQrCode}
                            size={20}
                            class="text-foreground"
                          />
                        )}
                        {mobile && (
                          <Button
                            testID="scan"
                            class="flex-1"
                            size="large"
                            label={t("scan")}
                            disabled={busy()}
                            onPress={() => run(scan)}
                          />
                        )}
                        <Button
                          testID="paste"
                          class="flex-1"
                          size="large"
                          label={t("paste")}
                          disabled={busy()}
                          onPress={() =>
                            run(async () =>
                              importLink((await Clipboard.readText()).trim()),
                            )
                          }
                        />
                      </View>
                      <PasswordField
                        invalid={!!input() && !preview()}
                        label={t("address")}
                        size="large"
                        reveal={t("show")}
                        value={input()}
                        hint={
                          input() && !preview()
                            ? t("invalid")
                            : "ming://join?…   ·   tcp://host:22020/token"
                        }
                        onChange={({ value }) => input.set(value.trim())}
                      />
                      {!!preview() && (
                        <View class="gap-2">
                          <View class="flex-row gap-2 items-center">
                            <Icon icon={ShieldCheck} class="text-foreground" />
                            <Text class="text-muted-foreground text-sm">
                              {t("trust")}
                            </Text>
                          </View>
                          <Text class="text-foreground font-semibold">
                            {preview()}
                          </Text>
                        </View>
                      )}
                      <Button
                        testID="connect"
                        label={connecting() ? t("connecting") : t("connect")}
                        variant="primary"
                        size="large"
                        disabled={busy() || !preview() || invalidName()}
                        onPress={() => run(() => connect("connect"), "connect")}
                      />
                      {status().saved && (
                        <Button
                          label={t("resume")}
                          disabled={busy() || invalidName()}
                          onPress={() => run(() => connect("resume"), "connect")}
                        />
                      )}
                    </View>
                  )}
                  {(online() || backgroundActive()) && (
                    <LocalConnection snapshot={displayed()} fallbackName={online() ? name() : undefined}
                      copy={copy}
                      controls={online() ? (
                        <View class="flex-row items-center gap-2">
                          <Icon icon={Power} size={18} class="text-foreground" />
                          <Button testID="disconnect" label={t("disconnect")} disabled={busy()}
                            onPress={() => run(() => connect("disconnect"))} />
                          {isAvailable && !!endpoints().length && !status().service && (
                            <ActionIcon glyph={showingPort() ? "close" : "link"} testID="togglePort"
                              label={t(showingPort() ? "cancel" : "sharePort")} disabled={busy()}
                              onPress={() => showingPort.set(!showingPort())} />
                          )}
                        </View>
                      ) : undefined}
                      traffic={rates().down.length ? (
                        <View class={compact() ? "gap-2" : "flex-row gap-2"}>
                          <Sparkline class="flex-1" label={t("downloadRate")} unit=" KiB/s" values={rates().down} />
                          <Sparkline class="flex-1" label={t("uploadRate")} unit=" KiB/s" values={rates().up} />
                        </View>
                      ) : undefined}
                    />
                  )}
                  {online() && (
                    <View class="gap-3">
                      {status().state === "tunRequired" && (
                        <View class="gap-2">
                          <Banner
                            message={t(
                              status().tunMissing ? "tunMissing" : "tunHelp",
                            )}
                          />
                          {!status().tunMissing && (
                            <Button
                              testID="authorizeTun"
                              label={t("authorizeTun")}
                              variant="primary"
                              size="large"
                              disabled={busy()}
                              onPress={() => run(() => connect("authorizeTun"), "connect")}
                            />
                          )}
                        </View>
                      )}
                      {status().state === "waiting" && (
                        <Banner message={t("waitingHelp")} />
                      )}
                      {isAvailable &&
                        !!endpoints().length &&
                        (status().service ? (
                          <View class="flex-row items-center gap-2">
                            <Icon
                              icon={Router}
                              size={18}
                              class="text-foreground"
                            />
                            <Text class="flex-1 text-foreground">
                              {status().service}
                            </Text>
                            <ActionIcon
                              glyph="stop"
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
                              <Select
                                label={t("sharePort")}
                                items={endpoints()}
                                value={serveIP()}
                                placeholder="IPv4"
                                onChange={({ value }) => serveIP.set(value)}
                              />
                              <TextField
                                label="TCP"
                                placeholder="8080"
                                value={port()}
                                onChange={({ value }) => port.set(value)}
                              />
                              <Button
                                label={t("sharePort")}
                                disabled={busy() || !serveIP() || !validPort()}
                                onPress={() => serveConfirm.set(true)}
                              />
                            </View>
                          )
                        ))}
                    </View>
                  )}
                </View>
                <View class={split() ? "flex-1 gap-4" : "gap-3"}>
                  {isAvailable && (
                    <ServicePanel title={t("systemService")} variant="ruled">
                      <View class="gap-2">
                        <View class="flex-row items-center gap-2">
                          <Icon
                            icon={ServerCog}
                            size={19}
                            class="text-foreground"
                          />
                          <View class="flex-1">
                            <StatusDot
                              variant={serviceActive() ? "online" : "offline"}
                              label={t(
                                serviceActive()
                                  ? "serviceActive"
                                  : serviceState(),
                              )}
                            />
                          </View>
                          {serviceState() === "unknown" ? (
                            <ActionIcon
                              glyph="loop"
                              label={t("serviceCheck")}
                              disabled={busy()}
                              onPress={() => run(readService)}
                            />
                          ) : serviceState() === "notInstalled" ? (
                            <ActionIcon
                              glyph="plus"
                              testID="installService"
                              label={t("installService")}
                              disabled={busy() || !status().saved || backgroundActive()}
                              onPress={() => pendingService.set("install")}
                            />
                          ) : (
                            <View class="flex-row items-center gap-2">
                              <ActionIcon
                                glyph={serviceActive() ? "stop" : "play"}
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
                              <ActionIcon
                                glyph="trash"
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
                    </ServicePanel>
                  )}
                  {split() && !history().length && !serviceActive() && (
                    <ServicePanel title={t("address")} variant="inset">
                      <View class="gap-2">
                        <Text class="text-foreground">{t("tcpGuide")}</Text>
                        <Text class="text-sm text-muted-foreground">
                          {t("inviteGuide")}
                        </Text>
                      </View>
                    </ServicePanel>
                  )}
                  {!!history().length &&
                    (split() ? (
                      <ServicePanel title={t("logs")} variant="ruled">
                        <Timeline
                          label={t("logs")}
                          variant="ledger"
                          now=""
                          events={recent().map(
                            (e) => e.time + "   " + t(e.state),
                          )}
                          current={recent().length - 1}
                        />
                      </ServicePanel>
                    ) : (
                      <ServicePanel title={t("logs")} variant="ruled">
                        <View class="gap-1">
                          {history().slice(0, historyExpanded() ? undefined : 3).map((entry) =>
                            <Text class="text-sm text-muted-foreground py-1">{entry.time} {t(entry.state)}</Text>
                          )}
                          {history().length > 3 && <Button size="small" label={t(historyExpanded() ? "collapseHistory" : "expandHistory")}
                            onPress={() => historyExpanded.set(!historyExpanded())} />}
                        </View>
                      </ServicePanel>
                    ))}
                </View>
              </View>
            )}
            {page() === 1 && (
              <View class="gap-4">
                {files.draft() && !selected() && <FilePreview />}
                {!username() && !code() && (
                  <View class="gap-3">
                    <TextField
                      label={t("hub")}
                      placeholder="https://hub.example.com"
                      value={hub()}
                      variant="url"
                      size="large"
                      onChange={({ value }) => hub.set(value.trim())}
                    />
                    <Button
                      testID="login"
                      variant="primary"
                      size="large"
                      label={t("login")}
                      disabled={busy() || !hub()}
                      onPress={() => run(login)}
                    />
                  </View>
                )}
                {!!code() && (
                  <View class="gap-3">
                    <Card
                      title={code()}
                      body={t("pending")}
                      action={t("open")}
                      onAction={() => openUrl(verification())}
                    />
                    <Button label={t("cancel")} onPress={cancel} />
                  </View>
                )}
                {!!username() && !selected() && (
                  <View class="gap-3">
                    <Card
                      title={username()}
                      body={hub()}
                    />
                    <Button label={t("refresh")} disabled={busy()}
                      onPress={() => run(refresh, "refresh", true)} />
                    <View
                      class={
                        isAvailable ? "flex-row items-center gap-2" : "gap-2"
                      }
                    >
                      <Button
                        class={isAvailable ? "flex-1" : ""}
                        label={t("register")}
                        disabled={
                          busy() || online() || backgroundActive() || invalidName()
                        }
                        onPress={() => run(() => connect("register"), "connect")}
                      />
                      {isAvailable ? (
                        <ActionIcon
                          glyph="arrowUpRight"
                          label={t("console")}
                          onPress={() => openUrl(hub())}
                        />
                      ) : (
                        <Button
                          label={t("console")}
                          onPress={() => openUrl(hub())}
                        />
                      )}
                    </View>
                    <NetworkList
                      label={t("networks")}
                      items={networks().map((n) => n.name)}
                      descriptions={networks().map((n) => n.ipv4_cidr)}
                      empty={t(networksLoading() ? "loading" : "empty")}
                      onSelect={({ value }) =>
                        run(() => inspect(networks()[value]))
                      }
                    />
                    <Button label={t("create")} disabled={busy()} onPress={() => newNetwork.set(true)} />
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
                        <ActionIcon
                          glyph="turnBack"
                          label={t("back")}
                          onPress={() => details.set(null)}
                        />
                      ) : (
                        <Button
                          label={t("back")}
                          onPress={() => details.set(null)}
                        />
                      )}
                      <Card
                        class="flex-1"
                        title={details()!.node.hostname}
                        body={
                          details()!.node.os + " · " + t(details()!.node.status)
                        }
                        meta={t(
                          details()!.phase === "applied"
                            ? "applied"
                            : details()!.phase === "failed"
                              ? "applyFailed"
                              : "applying",
                        )}
                      />
                      <Button label={t("refresh")} size="small" disabled={busy()}
                        onPress={() => run(() => inspectNode(details()!.node), "refresh", true)} />
                    </View>
                    <Button
                      label={t("copyIp") + " · " + details()!.node.ipv4_addr}
                      onPress={() =>
                        copy(details()!.node.ipv4_addr)
                      }
                    />
                    {isAvailable && details()!.node.id !== local() && (
                      <View class="flex-row gap-2">
                        {["ssh", "rdp"].map((protocol) => (
                          <Button
                            class="flex-1"
                            label={protocol.toUpperCase()}
                            disabled={busy()}
                            onPress={() =>
                              run(async () => {
                                await call("remote", {
                                  ip: details()!.node.ipv4_addr,
                                  protocol,
                                });
                              })
                            }
                          />
                        ))}
                      </View>
                    )}
                    {details()!.node.id === local() &&
                      details()!.node.mine &&
                      sharing() && (
                        <View class="gap-3">
                          <Button
                            label={t("gateway")}
                            onPress={() => editing.set(!editing())}
                          />
                          {editing() && (
                            <View class="gap-3">
                              <TextField
                                label={t("publish")}
                                value={subnets()}
                                placeholder="192.168.10.0/24"
                                onChange={({ value }) => subnets.set(value)}
                              />
                              <Switch
                                label={t("provide")}
                                checked={provide()}
                                onChange={({ value }) => provide.set(value)}
                              />
                              {!provide() && (
                                <Select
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
                                        title: n.hostname + " · " + n.ipv4_addr,
                                        value: n.ipv4_addr,
                                      })),
                                  ]}
                                  onChange={({ value }) => exitNode.set(value)}
                                />
                              )}
                              {sharing()!.dns_allowed && (
                                <Switch
                                  label={t("magicDns")}
                                  checked={magic()}
                                  onChange={({ value }) => magic.set(value)}
                                />
                              )}
                              <Button
                                label={t("applyGateway")}
                                onPress={() => confirmGateway.set(true)}
                              />
                            </View>
                          )}
                        </View>
                      )}
                    <Card
                      title={t("routes")}
                      body={details()!.routes.join("\n") || "—"}
                    />
                    {!!details()!.node.seen && (
                      <Text class="text-sm text-muted-foreground">
                        {t("heartbeat") +
                          " · " +
                          new Date(
                            details()!.node.seen! * 1000,
                          ).toLocaleString()}
                      </Text>
                    )}
                    <Button label={t("effective")} onPress={() => effectiveOpen.set(!effectiveOpen())} />
                    {effectiveOpen() && (
                    <DescriptionList
                      title={t("effective")}
                      terms={Object.keys(details()!.config).map((k) =>
                        fields[k] ? t(fields[k]) : k,
                      )}
                      details={Object.entries(details()!.config).map(
                        ([k, v]) =>
                          k === "p2p_mode"
                            ? configValue(v)
                            : typeof v === "boolean"
                              ? t(v ? "on" : "off")
                              : String(v ?? "—"),
                      )}
                    />
                    )}
                    <Button
                      label={t("remove")} variant="accent" disabled={busy()}
                      onPress={() =>
                        confirm.set({
                          action: "remove",
                          label: details()!.node.hostname,
                          node: details()!.node.id,
                        })
                      }
                    />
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
                        <ActionIcon
                          glyph="turnBack"
                          label={t("back")}
                          onPress={() => selected.set(null)}
                        />
                      ) : (
                        <Button
                          label={t("back")}
                          onPress={() => selected.set(null)}
                        />
                      )}
                      <Card
                        class="flex-1"
                        title={selected()!.name}
                        body={selected()!.ipv4_cidr}
                      />
                      <Button label={t("refresh")} size="small" disabled={busy()}
                        onPress={() => run(() => inspect(selected()!), "refresh", true)} />
                    </View>
                    {!local() && (
                      <Button
                        label={t("join")}
                        variant="primary"
                        disabled={busy()}
                        onPress={() =>
                          run(async () => {
                            const net = selected()!;
                            await call("join", { id: net.id });
                            await inspect(net);
                          })
                        }
                      />
                    )}
                    <TextField
                      label={t("findPeer")}
                      value={query()}
                      onChange={({ value }) => query.set(value)}
                    />
                    <NetworkList
                      label={t("nodes")}
                      items={filtered().map((n) => n.hostname)}
                      descriptions={filtered().map((n) =>
                        [
                          n.id === local() ? t("device") : "",
                          n.ipv4_addr,
                          t(n.status),
                        ]
                          .filter(Boolean)
                          .join(" · "),
                      )}
                      empty={t("noNodes")}
                      onSelect={({ value }) =>
                        run(() => inspectNode(filtered()[value]))
                      }
                    />
                    {nodes().some((n) => n.id === local() && n.mine) && (
                      <FilePanel />
                    )}
                    {!managed() ? (
                      <Button
                        label={t("addDevice")}
                        disabled={busy()}
                        onPress={() => run(loadDevices)}
                      />
                    ) : managed()!.length ? (
                      <View class="gap-2">
                        <Select
                          label={t("addDevice")}
                          size="large"
                          items={managed()!}
                          value={device()}
                          placeholder={t("chooseDevice")}
                          onChange={({ value }) => device.set(value)}
                        />
                        <Button
                          label={t("addDevice")}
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
                          }
                        />
                      </View>
                    ) : (
                      <Text class="text-sm text-muted-foreground">
                        {t("noDevices")}
                      </Text>
                    )}
                    <Card
                      title={t("routes")}
                      body={routes().join("\n") || "—"}
                    />
                    <Button
                      label={t("delete")} variant="accent" disabled={busy()}
                      onPress={() =>
                        confirm.set({
                          action: "delete",
                          label: selected()!.name,
                          id: selected()!.id,
                        })
                      }
                    />
                  </View>
                )}
              </View>
            )}
            {page() === 2 && (
              <View class="gap-4" style={{ maxWidth: 760 }}>
                <Preferences />
                <ServicePanel title={t("accountConnection")} variant="ruled">
                <View class="gap-3">
                <Switch
                  label={t("remember")}
                  checked={rememberLogin()}
                  disabled={busy()}
                  on={t("on")}
                  off={t("off")}
                  onChange={({ value }) =>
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
                  <Switch
                    label={t("resumeStartup")}
                    checked={resumeStartup()}
                    disabled={busy() || serviceActive()}
                    on={t("on")}
                    off={t("off")}
                    onChange={({ value }) => {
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
                  <Button label={t("logout")} variant="accent" disabled={busy()}
                    onPress={() => confirmLogout.set(true)} />
                )}
                </View>
                </ServicePanel>
                <ServicePanel title={t("privacyUpdates")} variant="ruled"><Panel /></ServicePanel>
                <ServicePanel title={t("about")} variant="ruled">
                  <Text>{t("version")} {appInfo().version ?? "—"} · EasyTier 2.7.1</Text>
                </ServicePanel>
              </View>
            )}
          </Scroll>
          {!desktop() && (
            <TabBar
              label={t("brand")}
              items={[t("connect"), t("networks"), t("settings")]}
              glyphs={["link", "grid", "settings"]}
              current={page()}
              onChange={({ index }) => {
                page.set(index);
                error.set(null);
              }}
            />
          )}
        </View>
      </View>
      <Toast open={copied()} title={t("copied")} dismiss={t("close")} onClose={() => copied.set(false)} />
      <Dialog open={newNetwork()} title={t("create")} onClose={() => { if (!busy()) newNetwork.set(false); }}>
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
                    <Button
                      label={t("create")} variant="primary"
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
                      }
                    />
          <Button label={t("cancel")} disabled={busy()} onPress={() => newNetwork.set(false)} />
        </View>
      </Dialog>
      <AlertDialog
        open={!!pendingService()}
        title={t(
          pendingService() === "install"
            ? "installService"
            : pendingService() === "uninstall"
              ? "uninstall"
              : pendingService() === "start"
                ? "startService"
                : "stopService",
        )}
        body={t(
          pendingService() === "install"
            ? "installHelp"
            : pendingService() === "uninstall"
              ? "uninstallHelp"
              : pendingService() === "start"
                ? "serviceIdle"
                : "stopServiceHelp",
        )}
        variant={pendingService() === "stop" || pendingService() === "uninstall" ? "danger" : "confirm"}
        confirm={t(pendingService() === "uninstall" ? "uninstallAction" :
          pendingService() === "stop" ? "stopAction" : "confirm")}
        cancel={t("cancel")}
        onCancel={() => pendingService.set(null)}
        onConfirm={() => run(manageService)}
      />
      <AlertDialog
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
      <AlertDialog
        open={confirmGateway()}
        title={t("applyGateway")}
        body={t("gatewayHelp")}
        confirm={t("confirm")}
        cancel={t("cancel")}
        onConfirm={() => run(applyGateway)}
        onCancel={() => confirmGateway.set(false)}
      />
      <AlertDialog open={confirmLogout()} title={t("logout")} body={t("logoutHelp")}
        variant="danger" confirm={t("logout")} cancel={t("cancel")}
        onConfirm={() => { confirmLogout.set(false); void run(logout); }}
        onCancel={() => confirmLogout.set(false)} />
      <AlertDialog
        open={!!confirm()}
        title={t(confirm()?.action ?? "confirm")}
        body={confirm() ? confirm()!.label + "\n" + t(confirm()!.action === "delete" ? "deleteHelp" : "removeHelp") : ""}
        variant="danger"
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
