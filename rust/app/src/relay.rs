use crate::store::network;
use anyhow::Result;
use easytier::{
    common::config::{ConfigLoader, NetworkIdentity, TomlConfigLoader},
    instance::factory::{NativeCoreInstance, create_native_instance},
};
use std::sync::Arc;

pub async fn start(network: &network::Model, port: u16) -> Result<Arc<NativeCoreInstance>> {
    let config = TomlConfigLoader::default();
    config.set_inst_name(network.mesh.clone());
    config.set_hostname(Some(format!("minghub-relay-{}", network.id)));
    config.set_network_identity(NetworkIdentity::new(
        network.mesh.clone(),
        network.secret.clone(),
    ));
    config.set_dhcp(false);
    config.set_ipv4(Some(format!("{}.1/24", network.subnet).parse()?));
    config.set_listeners(vec![
        format!("tcp://0.0.0.0:{port}").parse()?,
        format!("udp://0.0.0.0:{port}").parse()?,
    ]);
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.private_mode = true;
    flags.relay_network_whitelist.clear();
    flags.bind_device = false;
    flags.enable_ipv6 = false;
    config.set_flags(flags);
    let instance = create_native_instance(config)?;
    instance.start().await?;
    let listeners = instance.running_listeners();
    if !["tcp", "udp"].iter().all(|scheme| {
        listeners
            .iter()
            .any(|url| url.scheme() == *scheme && url.port() == Some(port))
    }) {
        instance.stop().await;
        anyhow::bail!("relay failed to bind TCP and UDP on {port}");
    }
    Ok(instance)
}
