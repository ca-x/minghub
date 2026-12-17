use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Runtime {
    #[default]
    Foreground,
    Temporary,
    SystemService,
}

/// The display contract for a local connection. It deliberately carries no
/// enrollment credentials, account state, or OS VPN configuration.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Snapshot {
    pub runtime: Runtime,
    pub state: String,
    pub name: Option<String>,
    pub endpoint: Option<String>,
    pub rows: Vec<Instance>,
    pub saved: bool,
    pub system: bool,
    pub legacy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magic_dns_domain: Option<String>,
    pub ip: Option<String>,
    #[serde(alias = "magic_dns_name", skip_serializing_if = "Option::is_none")]
    pub magic_dns_name: Option<String>,
    pub running: bool,
    pub rx: u64,
    pub tx: u64,
    pub latency: Option<u64>,
    pub routes: Vec<Peer>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Peer {
    pub host: String,
    pub ip: Option<String>,
    pub direct: bool,
    pub protocol: Option<String>,
    pub latency: Option<u64>,
    pub loss: Option<f64>,
    pub subnets: Vec<String>,
}
