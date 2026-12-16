pub(super) struct App;
impl cherrystore_sdk::Product for App {
    const GATEWAY: &'static str = "https://store.czyt.eu.org";
    const NAME: &'static str = "minghub";
    const ID: &'static str = "720c5505-1636-4263-b218-f66a8863851a";
    const PUBLIC_KEY: &'static str = include_str!("../../minghub.pub");
    const VERSION: (&'static str, &'static str, &'static str) = (
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    );
}
pub(super) type Purchase = cherrystore_sdk::Purchase<App>;
