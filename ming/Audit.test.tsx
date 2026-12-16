import { expect, open, test } from "nsh/test";
for (const [width, height, platform] of [
  [320, 568, "ios"],
  [360, 740, "android"],
  [500, 730, "linux"],
  [768, 1024, "ios"],
  [760, 720, "linux"],
  [960, 720, "linux"],
  [1360, 960, "linux"],
  [1080, 740, "macos"],
  [1280, 760, "windows"],
] as const) {
  test(
    platform + " " + width + "×" + height + " safe area and actions",
    async () => {
      const endpoint =
        "https://long-address-for-ming.example.org/teams/network/administration";
      const clipboard =
        "ming://join?v=1&hub=" +
        encodeURIComponent(endpoint) +
        "&code=0023f975-409d-4e89-9388-95b159544524";
      const app = await open("./App.tsx", {
        width,
        height,
        platform,
        clipboard,
        locale: "en-US",
        safeArea: { top: 20, bottom: 18, left: 0, right: 0 },
      });
      const mobile = platform === "ios" || platform === "android";
      function visible(key: string, minHeight = 0) {
        const r = app.layout(key);
        if (
          !r ||
          r.hidden ||
          r.clipped ||
          r.x < 0 ||
          r.y < 20 ||
          r.x + r.width > width ||
          r.y + r.height > height - 18 ||
          r.height < minHeight
        )
          throw Error(key + " " + JSON.stringify(r));
      }
      for (const key of ["id:paste", "id:connect", "Networks", "Settings"])
        visible(key, mobile ? 44 : 40);
      if (mobile) visible("id:scan", 44);
      else expect(app.layout("id:scan")).toBe(null);
      await app.press("id:paste");
      await app.waitFor("text:" + endpoint);
      visible("text:" + endpoint);
      expect(app.texts().join(" ").includes("0023f975")).toBe(false);
      await app.press("Networks");
      visible("id:login", 44);
      await app.press("Settings");
      for (const key of [
        "CYANOTYPE",
        "English",
        "Dark",
      ])
        visible(key);
      if (mobile) expect(app.layout("Launch at login")).toBe(null);
      else
        for (const key of ["Launch at login", "Minimize to tray"]) visible(key);
      if (app.layout("Save credentials securely")?.clipped) await app.scroll("id:content", 230);
      visible("Save credentials securely");
    },
  );
}
