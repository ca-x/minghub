import { expect, open, test } from "nsh/test";
test("settings and language", async () => {
  const app = await open("./App.tsx", {
    width: 1080, platform: "linux", localeSettings: { languages: ["en"] },
  });
  expect(app.texts()).toContain("ming");
  await app.press("Settings");
  await app.press("Dark");
  await app.press("简体中文");
  expect(app.texts()).toContain("鸣台");
  await app.press("网络");
  expect(app.texts()).toContain("控制台地址");
  expect(app.texts()).toContain("这是 MingHub Web 控制台的网址，用于浏览器授权登录和管理网络。");
});
test("shows only the server until consent", async () => {
  const link =
    "ming://join?v=1&hub=https%3A%2F%2Fexample.org%2Fsub&code=0023f975-409d-4e89-9388-95b159544524";
  const app = await open("./App.tsx", {
    localeSettings: { languages: ["en"] },
    urlScheme: link,
  });
  await app.waitFor("text:https://example.org/sub");
  await app.openWithUrl(link.replace("example.org", "second.example.org"));
  await app.waitFor("text:https://second.example.org/sub");
  await app.openWithUrl(link.replace("https", "http"));
  expect(app.texts()).toContain("Check the setup link or QR code.");
});
test("desktop can paste a Ming link without redeeming it", async () => {
  const app = await open("./App.tsx", {
    locale: "en-US",
    platform: "linux",
    clipboard:
      "ming://join?v=1&hub=https%3A%2F%2Fexample.org&code=0023f975-409d-4e89-9388-95b159544524",
  });
  await app.press("id:paste");
  await app.waitFor("text:https://example.org");
  expect(app.texts().join(" ")).not.toContain("0023f975");
});
for (const runtime of ["foreground", "temporary", "systemService"]) {
  test(`shows local routes in ${runtime} mode`, async () => {
    const connected = {
      state: "running", runtime, name: "Studio-local",
      endpoint: "tcp://example.org:22020",
      rows: [{
        id: "studio", ip: "10.77.1.2/24",
        magicDnsName: "Studio-local.et.net",
        rx: runtime === "foreground" ? 1023 : 1024 ** 3,
        tx: runtime === "foreground" ? 1024 : 1024 ** 4, latency: 2300,
        routes: [
          { host: "Test-peer", ip: "10.77.1.3/24", direct: true, protocol: "UDP", latency: 1200, loss: 0, subnets: ["192.168.1.0/24"] },
          { host: "Relay-only", ip: null, direct: true, subnets: [] },
        ],
      }],
    };
    const app = await open("./App.tsx", {
      width: 760, height: 1000, platform: "windows", locale: "en-US",
      modules: {
        "ming-native": {
          "Ming.command": (action: string) => JSON.stringify(
            (action === "status" && runtime === "foreground") ||
            (action === "daemon" && runtime !== "foreground") ? connected :
            { state: action === "daemon" ? "notInstalled" : "offline" }),
        },
      },
    });
    await app.waitFor("text:10.77.1.2");
    expect(app.texts().some((text) => text.includes("10.77.1.2/24"))).toBe(false);
    expect(app.texts()).toContain("Studio-local");
    expect(app.texts()).toContain("This device's Magic DNS address");
    expect(app.texts()).toContain("Studio-local.et.net");
    if (runtime === "systemService") {
      expect(app.texts()).not.toContain("Windows DNS integration requires the Ming system service. Install and start it so Windows apps can use Magic DNS names.");
    } else {
      expect(app.texts()).toContain("Windows DNS integration requires the Ming system service. Install and start it so Windows apps can use Magic DNS names.");
    }
    expect(app.texts()).toContain(runtime === "foreground" ? "1023 B" : "1.0 GiB");
    expect(app.texts()).toContain(runtime === "foreground" ? "1.0 KiB" : "1.0 TiB");
    expect(app.texts().some((text) => text.includes("Test-peer"))).toBe(true);
    expect(app.texts().some((text) => text.includes("Relay-only"))).toBe(false);
    if (runtime === "foreground") {
      await app.press("Copy IP");
      await app.waitFor("Copied");
      expect(app.clipboard()).toBe("10.77.1.2");
      await app.press("10.77.1.3");
      await app.waitFor("Copied");
      expect(app.clipboard()).toBe("10.77.1.3");
    }
  });
}
test("updates stored appearance at compact width", async () => {
  const app = await open("./App.tsx", {
    width: 350,
    height: 660,
    storage: { palette: "cyanotype", theme: "2", language: "2" },
  });
  await app.press("Settings");
  await app.press("Light");
  await app.waitUntil(() => app.storage().theme === "1");
  await app.press("id:themeOptions >> System");
  await app.waitUntil(() => app.storage().theme === "0");
});
test("telemetry is opt-in and independent of updates", async () => {
  const app = await open("./App.tsx", {
    width: 390,
    height: 850,
    platform: "android",
    locale: "en-US",
  });
  await app.press("Settings");
  await app.press("Share usage statistics");
  await app.waitUntil(() => app.storage().telemetry === "1");
  await app.press("Share usage statistics");
  await app.waitUntil(() => app.storage().telemetry === "0");
  expect(
    Boolean(
      app.storage().automatic ||
      app.storage().lastReport ||
      app.storage().lastCheck,
    ),
  ).toBe(false);
});
test("rotation keeps navigation and long addresses reachable", async () => {
  const app = await open("./App.tsx", {
    width: 320,
    height: 568,
    platform: "ios",
    locale: "zh-CN",
    clipboard:
      "tcp://a-long-address-for-the-device.example.org:22020/dek_hidden",
  });
  await app.press("id:paste");
  await app.waitFor(
    "text:tcp://a-long-address-for-the-device.example.org:22020",
  );
  await app.setViewport(568, 320);
  await app.scroll("id:content", 600);
  expect(app.layout("id:connect")?.clipped).toBe(false);
  await app.press("设置");
  await app.scroll("id:content", 1000);
  await app.press("id:about");
  await app.scroll("id:content", 105);
  expect(app.layout("id:updates")?.clipped).toBe(false);
  await app.setViewport(320, 568);
  expect(app.layout("网络")?.clipped).toBe(false);
});

test("inspect local node and return without modifying the network", async () => {
  const calls: string[] = [];
  const replies: Record<string, object> = {
    restore: { account: true },
    status: { state: "offline" },
    poll: { user: { display_name: "test-user" } },
    networks: [{ name: "Studio", id: "1", ipv4_cidr: "10.1.1.0/24" }],
    detail: {
      nodes: [
        {
          id: "node-1",
          hostname: "Studio-NAS",
          ipv4_addr: "10.1.1.4",
          os: "linux",
          status: "online",
        },
      ],
      routes: [],
      local: "node-1",
    },
    config: {
      effective: { ipv4: "10.1.1.4", latency_first: true },
      apply_status: "applied",
      assigned_subnet_routes: [{ cidr: "192.168.1.0/24" }],
    },
  };
  const app = await open("./App.tsx", {
    width: 390,
    height: 800,
    locale: "en-US",
    platform: "android",
    storage: { remember: "1", hub: "https://example.org" },
    modules: {
      "ming-native": {
        "Ming.command": (action: string) => {
          calls.push(action);
          return JSON.stringify(replies[action] ?? {});
        },
      },
    },
  });
  await app.press("Networks");
  await app.waitFor("Studio");
  await app.press("Studio");
  await app.waitFor("Studio-NAS");
  expect(app.texts().includes("Join")).toBe(false);
  await app.press("Studio-NAS");
  await app.waitFor("192.168.1.0/24");
  await app.press("Back");
  await app.waitFor("Studio-NAS");
  await app.press("More actions");
  await app.press("Delete network");
  await app.press("Cancel");
  await app.press("Back");
  await app.press("Create network");
  await app.type("label:Network name", "Test workspace");
  await app.press("Cancel");
  expect(
    calls.includes("telemetry") ||
      calls.includes("remove") ||
      calls.includes("delete") ||
      calls.includes("create") ||
      calls.includes("join"),
  ).toBe(false);
});
test("manual update check never installs an unsigned build", async () => {
  const app = await open("./App.tsx", {
    width: 450,
    height: 1050,
    locale: "en-US",
    platform: "linux",
    modules: {
      "ming-native": {
        "Ming.command": (action: string) =>
          JSON.stringify(
            action === "updates"
              ? {
                  version: "2.0.0",
                  url: "https://github.com/ca-x/minghub/releases/tag/ming-v2.0.0",
                  manifest: "https://example.org/latest.json",
                }
              : {},
          ),
      },
      "nsh/updater": { checkForUpdate: () => null },
    },
  });
  await app.press("Settings");
  await app.press("id:about");
  expect(app.texts().some((text) => /^Version \d+\.\d+\.\d+$/.test(text))).toBe(true);
  await app.press("id:updates");
  await app.waitFor("View release");
  expect(app.texts().join(" ").includes("2.0.0")).toBe(true);
  expect(app.layout("Download and install on quit")).toBe(null);
});
for (const mode of ["desktop", "managed", "renamedWindows"] as const) {
  test(`about respects the ${mode} installation update policy`, async () => {
    const calls: string[] = [];
    const app = await open("./App.tsx", {
      width: 1080,
      height: 950,
      platform: mode === "renamedWindows" ? "windows" : "linux",
      locale: "en-US",
      storage: { autoInstall: "1" },
      modules: {
        "ming-native": {
          "Ming.command": (action: string) => JSON.stringify(
            action === "updateMode" ? { mode } : action === "updates" ? {
              version: "2.0.0",
              url: "https://github.com/ca-x/minghub/releases/tag/ming-v2.0.0",
              manifest: "https://github.com/ca-x/minghub/releases/download/ming-v2.0.0/latest.json",
            } : {},
          ),
        },
        "nsh/updater": {
          checkForUpdate: () => { calls.push("check"); return { version: "2.0.0", canInstall: true }; },
          downloadUpdate: () => { calls.push("download"); },
          installOnQuit: () => { calls.push("stage"); },
        },
      },
    });
    await app.press("Settings");
    await app.press("id:about");
    if (mode === "desktop") {
      await app.waitFor("Ready to install on quit");
      expect(calls.join(",")).toBe("check,download,stage");
      await app.press("id:autoInstall");
      await app.waitUntil(() => app.storage().autoInstall === "0");
    } else {
      await app.press("id:updates");
      await app.waitFor("View release");
      expect(calls.length).toBe(0);
      expect(app.layout("id:autoInstall")).toBe(null);
    }
    await app.press("label:Back");
    await app.waitFor("Appearance and language");
  });
}
test("desktop menu reads back both changes", async () => {
  const toggles: boolean[] = [];
  const app = await open("./App.tsx", {
    platform: "windows",
    width: 500,
    height: 730,
    locale: "en-US",
    modules: {
      "ming-native": {
        "Ming.command": (action: string, input: string) => {
          const data = JSON.parse(input);
          if (action === "menu" && typeof data.enabled === "boolean")
            toggles.push(data.enabled);
          return JSON.stringify({ enabled: data.enabled ?? false });
        },
      },
    },
  });
  await app.press("Settings");
  await app.press("Send with ming in file manager");
  await app.waitUntil(() => toggles.length === 1);
  await app.press("Send with ming in file manager");
  await app.waitUntil(() => toggles.length === 2);
  expect(toggles.join(",")).toBe("true,false");
});

test("Linux TUN permission requires an explicit action and allows retry", async () => {
  const calls: string[] = [];
  const app = await open("./App.tsx", {
    width: 360,
    height: 760,
    platform: "linux",
    locale: "en-US",
    storage: { remember: "1" },
    modules: {
      "ming-native": {
        "Ming.command": (action: string) => {
          calls.push(action);
          if (action === "status")
            return JSON.stringify({
              state: "tunRequired",
              endpoint: "tcp://localhost:22020",
            });
          if (action === "authorizeTun")
            return JSON.stringify({ error: "tunDenied" });
          return "{}";
        },
      },
    },
  });
  await app.waitFor("id:authorizeTun");
  expect(calls.includes("authorizeTun")).toBe(false);
  await app.press("id:authorizeTun");
  await app.waitUntil(() => calls.includes("authorizeTun"));
  await app.waitFor("id:authorizeTun");
});

test("desktop service requires consent and prevents duplicate foreground connections", async () => {
  const changes: string[] = [];
  let state = "notInstalled";
  const app = await open("./App.tsx", {
    width: 1080,
    height: 740,
    platform: "linux",
    locale: "en-US",
    storage: { remember: "1", resumeStartup: "1" },
    modules: {
      "ming-native": {
        "Ming.command": (action: string, params: string) => {
          if (action === "daemon") {
            const { op } = JSON.parse(params);
            if (op === "inspect") return JSON.stringify({ updateAvailable: false });
            if (op !== "status") {
              changes.push(op);
              state =
                op === "uninstall"
                  ? "notInstalled"
                  : op === "stop"
                    ? "stopped"
                    : "running";
            }
            return JSON.stringify({ state });
          }
          if (action === "resume") {
            changes.push(action);
            return JSON.stringify({
              state: "waiting",
              saved: true,
              endpoint: "tcp://localhost:22020",
            });
          }
          return JSON.stringify({ state: "offline", saved: true });
        },
      },
    },
  });
  await app.waitUntil(() => changes.includes("resume"));
  await app.press("Advanced");
  if (app.layout("id:installService")?.clipped) await app.scroll("id:content", 300);
  await app.hover("id:installService");
  await app.wait(600);
  await app.waitFor("text:Install system service");
  await app.press("id:installService");
  await app.press("Cancel");
  expect(changes.join(",")).toBe("resume");
  for (const label of [
    "Install system service",
    "Stop system service",
    "Start system service",
    "Uninstall system service",
  ]) {
    await app.press(
      label.startsWith("Install")
        ? "id:installService"
        : label.startsWith("Uninstall")
          ? "id:uninstallService"
          : "id:powerService",
    );
    await app.press(label.startsWith("Stop") ? "Stop" : label.startsWith("Uninstall") ? "Uninstall" : "Confirm");
    if (label === "Install system service") {
      await app.waitFor("id:powerService");
      expect(app.layout("id:connect")).toBe(null);
    }
  }
  await app.waitFor("id:installService");
  expect(changes.join(",")).toBe("resume,install,stop,start,uninstall");
});
test("a background service upgrade requires explicit confirmation", async () => {
  let upgraded = false;
  const app = await open("./App.tsx", {
    width: 1080, height: 800, platform: "linux", locale: "en-US",
    modules: {
      "ming-native": {
        "Ming.command": (action: string, input: string) => {
          if (action === "daemon") {
            const { op } = JSON.parse(input);
            if (op === "inspect") return JSON.stringify({ updateAvailable: !upgraded });
            if (op === "upgrade") upgraded = true;
            return JSON.stringify({ state: "stopped" });
          }
          return JSON.stringify({ state: "offline" });
        },
      },
    },
  });
  await app.waitFor("id:upgradeService");
  await app.press("id:upgradeService");
  await app.press("Cancel");
  expect(upgraded).toBe(false);
  await app.press("id:upgradeService");
  await app.press("Update service");
  await app.waitFor("Background service updated");
  expect(upgraded).toBe(true);
  await app.waitUntil(() => app.layout("id:upgradeService") === null);
});
test("localized desktop tooltips and keyboard", async () => {
  const app = await open("./App.tsx", {
    width: 1080,
    height: 740,
    platform: "linux",
    locale: "zh-CN",
    storage: { remember: "1" },
    modules: {
      "ming-native": {
        "Ming.command": (action: string) =>
          JSON.stringify(
            action === "daemon"
              ? { state: "notInstalled" }
              : {
                  state: "running",
                  saved: true,
                  endpoint: "tcp://localhost:22020",
                  rows: [
                    { id: "1", ip: "10.77.2.3", routes: [], rx: 10, tx: 24 },
                  ],
                },
          ),
      },
    },
  });
  await app.waitFor("id:togglePort");
  for (let i = 0; i < 12; i++) {
    await app.keyboard.press("tab");
    if (app.texts().includes("共享本地 TCP 端口")) break;
  }
  expect(app.texts()).toContain("共享本地 TCP 端口");
  await app.hover("id:disconnect");
  await app.wait(600);
  await app.waitFor("text:断开");
  await app.wait(2600);
  expect(app.texts()).toContain("断开");
  await app.press("设置");
  await app.press("English");
  await app.press("Connection");
  await app.hover("id:disconnect");
  await app.wait(600);
  await app.waitFor("text:Disconnect");
  await app.press("id:togglePort");
  await app.waitFor("label:Cancel");
  // Give the expanded panel a layout pass before targeting the renamed control.
  await app.hover("Settings");
  await app.wait(650);
  await app.hover("label:Cancel");
  await app.waitFor("text:Cancel");
});

test("confirms a switch between saved connections", async () => {
  const first = "11111111-1111-4111-8111-111111111111";
  const second = "22222222-2222-4222-8222-222222222222";
  let switched = "";
  const profiles = [
    { id: first, label: "Studio", endpoint: "tcp://studio.example:22020" },
    { id: second, label: "Travel", endpoint: "tcp://travel.example:22020" },
  ];
  const snapshot = (selectedProfile: string) => ({
    state: "running", runtime: "foreground", name: "Client", profiles, selectedProfile,
    rows: [{ id: "studio", ip: "10.77.1.2/24", magicDnsName: "client.et.net",
      latency: 2500, routes: [], rx: 20, tx: 10 }],
  });
  const app = await open("./App.tsx", {
    platform: "linux", locale: "en-US", reducedMotion: true,
    modules: {
      "ming-native": {
        "Ming.command": (action: string, args: string) => {
          if (action === "switchProfile") switched = JSON.parse(args).id;
          return JSON.stringify(action === "daemon" ? { state: "notInstalled" } :
            snapshot(switched || first));
        },
      },
    },
  });
  await app.waitFor("text:client.et.net");
  await app.press("label:Copy Magic DNS address");
  expect(app.clipboard()).toBe("client.et.net");
  await app.press("label:Switch connection");
  await app.press("Travel");
  await app.press("Cancel");
  expect(switched).toBe("");
  await app.press("label:Switch connection");
  await app.press("Travel");
  await app.press("Connect");
  await app.waitFor("Travel");
  expect(switched).toBe(second);
});
