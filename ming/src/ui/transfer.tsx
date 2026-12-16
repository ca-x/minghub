import { Picker, signal, effect, Text, View, platform } from "nsh";
import { t } from "nsh/i18n";
import { Application, isAvailable } from "nsh/desktop";
import { Ming } from "ming-native";
import { Share } from "nsh-extra";
import { Button, Card, ProgressBar, Select } from "ely/ui";
import { restore } from "./preferences";

type Draft = { name: string; size: number; digest: string };
type Item = Draft & {
  id: string;
  from: string;
  to: string;
  accepted: boolean;
  offset: number;
};
type Peer = { id: string; hostname: string; ipv4_addr: string; mine?: boolean };
type Call = (action: string, args?: object) => Promise<any>;
type Run = (job: () => Promise<void>) => Promise<void>;
export function transfers(
  call: Call,
  run: Run,
  local: () => string,
  peers: () => Peer[],
  show: () => void,
  bytes: (size: number) => string,
) {
  const draft = signal<Draft | null>(null),
    limit = signal(0),
    target = signal(""),
    open = signal(false),
    items = signal<Item[]>([]),
    saved = signal(""),
    failed = signal(false),
    sending = signal(""),
    downloading = signal<{ id: string; offset: number } | null>(null);
  const mobile = platform.os === "android" || platform.os === "ios";
  const recipients = () =>
    peers()
      .filter((n) => n.id !== local() && n.mine)
      .map((n) => ({ title: n.hostname + " · " + n.ipv4_addr, value: n.id }));
  function reset() {
    target.set("");
    items.set([]);
    open.set(false);
    limit.set(0);
    failed.set(false);
    saved.set("");
  }
  function clear() {
    draft.set(null);
    sending.set("");
    void call("clearFiles");
  }
  function load(mib: number) {
    limit.set(mib);
    if (draft()) open.set(true);
  }
  async function stage(params: object) {
    const file = await call("stagePath", params);
    if (!file?.digest) return;
    draft.set(file);
    sending.set("");
    target.set("");
    restore();
    show();
    open.set(true);
  }
  if (isAvailable) {
    void stage({ launch: true }).catch(() => failed.set(true));
    Application.on("secondInstance", ({ args }) => {
      restore();
      if (args.length === 2 && args[0] === "--send")
        void run(() => stage({ path: args[1] }));
    });
    Application.on("openFiles", ({ paths }) => {
      if (paths.length === 1) void run(() => stage({ path: paths[0] }));
    });
  }
  async function pick() {
    const f = (await Picker.pickFiles({ maxSize: limit() * 1048576 }))[0];
    if (!f) return;
    if (!f.file || !f.size) throw "fileSize";
    const result = JSON.parse(
      await Ming.stage(f.name, new Uint8Array(await f.file.arrayBuffer())),
    );
    if (!result) throw "fileSize";
    draft.set(result);
  }
  const request = (op: string, args: object = {}) =>
    call("files", { node: local(), op, ...args });
  let polling = false;
  async function poll() {
    const node = local();
    if (!node || !limit() || polling || !open()) return;
    polling = true;
    try {
      const list: Item[] = await request("list");
      if (node !== local()) return;
      items.set(list);
      failed.set(false);
      const outbound = list.find((x) => x.id === sending());
      if (sending() && !outbound) {
        clear();
      }
      if (outbound?.accepted && outbound.offset < outbound.size) {
        let offset = outbound.offset;
        while (
          node === local() &&
          sending() === outbound.id &&
          offset < outbound.size
        ) {
          const next = await request("put", {
            id: outbound.id,
            offset,
            digest: outbound.digest,
          });
          if (next.offset <= offset) throw "failed";
          offset = next.offset;
          items.set(items().map((item) => item.id === outbound.id ? { ...item, offset } : item));
        }
      }
    } catch {
      failed.set(true);
    } finally {
      polling = false;
    }
  }
  effect(() => {
    if (!local() || !limit() || !open()) return;
    void poll();
    const timer = setInterval(poll, 3000);
    return () => clearInterval(timer);
  });
  async function send() {
    if (!draft() || !target()) return;
    const result = await request("offer", { ...draft(), peer: target() });
    sending.set(result.id);
    await poll();
  }
  async function receive(item: Item) {
    let offset = 0;
    const node = local();
    downloading.set({ id: item.id, offset });
    try {
    while (node === local() && offset < item.size) {
      const result = await request("take", { ...item, save: true, offset });
      if (result.offset <= offset) throw "failed";
      offset = result.offset;
      downloading.set({ id: item.id, offset });
      if (result.path) {
        saved.set(result.path);
        if (mobile) await Share.show({ files: [result.path] });
      }
    }
    } finally {
      downloading.set(null);
    }
    await poll();
  }
  function Preview() {
    return (
      <View class="gap-2">
        <Card
          title={draft()?.name ?? ""}
          body={bytes(draft()?.size ?? 0) + " · " + t("chooseNetwork")}
          action={t("cancel")}
          onAction={clear}
        />
      </View>
    );
  }
  function Panel() {
    return (
      <View class="gap-3">
        <Button
          label={open() ? t("closeFiles") : t("fileTransfer")}
          onPress={() => open.set(!open())}
        />
        {open() && (
          <View class="gap-3">
            <Text class="text-sm text-muted-foreground">
              {limit()
                ? t("fileHelp") + " · " + limit() + " MiB"
                : t("filesOff")}
            </Text>
            {failed() && <Text class="text-destructive">{t("failed")}</Text>}
            {!!limit() && !sending() && (
              <View class="gap-2">
                {!draft() ? (
                  <Button label={t("chooseFile")} onPress={() => run(pick)} />
                ) : (
                  <View class="gap-2">
                    <Card
                      title={draft()!.name}
                      body={bytes(draft()!.size)}
                      action={t("cancel")}
                      onAction={clear}
                    />
                    {draft()!.size > limit() * 1048576 ? (
                      <Text class="text-destructive">{t("fileSize")}</Text>
                    ) : (
                      <View class="gap-2">
                        <Select
                          label={t("recipient")}
                          items={recipients()}
                          value={target()}
                          placeholder={t("chooseDevice")}
                          onChange={({ value }) => target.set(value)}
                        />
                        <Button
                          variant="primary"
                          disabled={
                            !recipients().some((x) => x.value === target())
                          }
                          label={t("sendFile")}
                          onPress={() => run(send)}
                        />
                      </View>
                    )}
                  </View>
                )}
              </View>
            )}
            {items().map((item) => (
              <View class="gap-2">
                <Card
                  title={item.name}
                  body={[
                    peers().find(
                      (p) =>
                        p.id === (item.to === local() ? item.from : item.to),
                    )?.hostname,
                    bytes(item.size),
                    t(
                      !item.accepted
                        ? "waitAccept"
                        : item.offset === item.size
                          ? "readyFile"
                          : "uploadFile",
                    ),
                  ].join(" · ")}
                  action={t("cancel")}
                  onAction={() =>
                    run(async () => {
                      await request("cancel", { id: item.id });
                      await poll();
                    })
                  }
                />
                {item.accepted && item.size > 0 && (
                  <ProgressBar label={item.name}
                    value={100 * (downloading()?.id === item.id ? downloading()!.offset : item.offset) / item.size}
                    format={bytes(downloading()?.id === item.id ? downloading()!.offset : item.offset) + " / " + bytes(item.size)} />
                )}
                {item.to === local() &&
                  (!item.accepted || item.offset === item.size) && (
                    <Button
                      label={t(item.accepted ? "saveFile" : "acceptFile")}
                      disabled={!!downloading()}
                      onPress={() =>
                        run(async () => {
                          if (item.accepted) await receive(item);
                          else {
                            await request("accept", { id: item.id });
                            await poll();
                          }
                        })
                      }
                    />
                  )}
              </View>
            ))}
            {!!saved() && (
              <View class="gap-1">
                <Text class="text-sm text-foreground">{saved()}</Text>
                {isAvailable && <Button size="small" label={t("openFolder")}
                  onPress={() => run(async () => { await call("openDownloads"); })} />}
              </View>
            )}
          </View>
        )}
      </View>
    );
  }
  return { Panel, Preview, draft, reset, load, clear };
}
