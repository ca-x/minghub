use serde_json::Value;
use std::{
    env,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

static ZH: AtomicBool = AtomicBool::new(false);
static TEXT: LazyLock<[Value; 2]> = LazyLock::new(|| {
    [
        serde_json::from_str(include_str!("../../locales/en.json")).unwrap(),
        serde_json::from_str(include_str!("../../locales/zh-CN.json")).unwrap(),
    ]
});
pub fn init(args: &mut Vec<String>) -> anyhow::Result<()> {
    let tag = if args.first().is_some_and(|v| v == "--lang") {
        anyhow::ensure!(args.len() > 1, "--lang zh-CN | en");
        args.drain(..2).nth(1).unwrap()
    } else {
        ["MING_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| env::var(k).ok().filter(|v| !v.is_empty()))
            .or_else(sys_locale::get_locale)
            .unwrap_or_default()
    };
    ZH.store(
        tag.to_ascii_lowercase().starts_with("zh"),
        Ordering::Relaxed,
    );
    Ok(())
}
pub fn toggle() {
    ZH.fetch_xor(true, Ordering::Relaxed);
}
pub fn chinese() -> bool {
    ZH.load(Ordering::Relaxed)
}
pub fn t(key: &str) -> &str {
    TEXT[chinese() as usize][key].as_str().unwrap_or(key)
}
pub fn message<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if chinese() { zh } else { en }
}
