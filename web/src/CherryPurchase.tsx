import { Button } from "@cloudflare/kumo/components/button";
import { LayerCard } from "@cloudflare/kumo/components/layer-card";
import { PurchasePanel, type ConfirmationProps } from "@lib-x/cherrystore-sdk";
export function CherryPurchase(props: {
  renew: () => Promise<unknown>;
  install: (file: string) => Promise<void>;
  owner?: string;
  host?: string;
  email?: string;
}) {
  const en = document.documentElement.lang.startsWith("en");
  const t = (zh: string, us: string) => (en ? us : zh);
  return (
    <PurchasePanel
      {...props}
      Confirmation={PurchaseConfirmation}
      gateway="https://store.czyt.eu.org"
      product="720c5505-1636-4263-b218-f66a8863851a"
      en={en}
      brand={["MingHub", "MingHub"]}
      support="fnme@duck.com"
      usage={
        t(
          "仅管理有权访问的设备和网络。付费项目为在线签发和服务，不限制 GPLv3 赋予的复制、修改与再分发权。",
          "Manage only authorized devices and networks. Paid issuance and services do not restrict rights to copy, modify or redistribute under GPLv3.",
        ) +
        t(
          " 请将 MINGHUB_HOST 设置为绑定地址。",
          " Set MINGHUB_HOST to the licensed host.",
        )
      }
    />
  );
}

// Keep confirmation inside the upgrade dialog's top layer.
function PurchaseConfirmation({ title, message, back, accept, dismiss }: ConfirmationProps) {
  return (
    <LayerCard className="p-4">
      <div className="cherry-confirm" role="group" aria-label={title} onKeyDown={event => {
        if (event.key === "Escape") {
          event.stopPropagation();
          event.preventDefault();
          dismiss();
        }
      }}>
        <p>{message}</p>
        <Button variant="secondary" type="button" autoFocus onClick={dismiss}>{back}</Button>
        <Button variant="destructive" type="button" onClick={accept}>{title}</Button>
      </div>
    </LayerCard>
  );
}
