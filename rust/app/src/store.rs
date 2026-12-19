use std::{
    net::IpAddr,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Result, ensure};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectOptions, ConnectionTrait, Database, DatabaseConnection,
    EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter, QuerySelect, QueryTrait, Schema,
    Set, TransactionTrait,
};
use uuid::Uuid;

use crate::{
    admission::{LIMITS, Registrations},
    wire::HeartbeatRequest,
};

pub mod access;
pub mod address_hold;
pub mod retired;

pub mod account {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "accounts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub name: String,
        pub nickname: Option<String>,
        #[serde(skip)]
        pub mask_addresses: Option<bool>,
        #[serde(skip)]
        pub password: String,
        pub workspace: String,
        pub role: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod file_limit {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "file_limits")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub workspace: String,
        pub mib: i32,
        pub revision: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod workspace_label {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "workspace_labels")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub workspace: String,
        pub name: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod relay_address {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "relay_address")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: i32,
        pub host: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod site {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "relay_sites")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub node: String,
        pub network: i32,
        pub priority: i32,
        pub tcp: String,
        pub udp: String,
        pub public_tcp: String,
        pub public_udp: String,
        pub endpoints: Option<Json>,
        pub enabled: bool,
        pub dedicated: bool,
        #[serde(skip)]
        #[sea_orm(unique)]
        pub digest: Option<String>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Endpoint {
    pub protocol: String,
    pub listen: String,
    pub public: String,
    pub enabled: bool,
    // Opt-in per client for upstream builds without a capability suffix.
    #[serde(default)]
    pub clients: Vec<String>,
}

impl Endpoint {
    pub fn advertised_to(&self, id: &str, version: &str) -> bool {
        if !self.enabled {
            return false;
        }
        if matches!(self.protocol.as_str(), "tcp" | "udp") {
            return true;
        }
        match ming_transports(version) {
            Some(protocols) => protocols.split(',').any(|p| p == self.protocol),
            None => self.clients.iter().any(|c| c == id),
        }
    }
}

pub fn ming_transports(version: &str) -> Option<&str> {
    let (_, suffix) = version.split_once(" ming/")?;
    let (_, protocols) = suffix.split_once('+')?;
    Some(protocols)
}

impl network::Model {
    pub fn builtin_host<'a>(&'a self, ipv6: bool, fallback: &'a str) -> &'a str {
        let configured = if ipv6 {
            &self.relay_ipv6
        } else {
            &self.relay_ipv4
        };
        configured.as_deref().unwrap_or(fallback)
    }

    pub fn default_peers(&self) -> Result<Vec<String>> {
        if !self.embedded || (self.relay_ipv4.is_none() && self.relay_ipv6.is_none()) {
            return Ok(vec![self.peer.clone()]);
        }
        let peer = url::Url::parse(&self.peer)?;
        let host = peer
            .host_str()
            .ok_or_else(|| anyhow::anyhow!("missing relay host"))?;
        let port = peer
            .port()
            .ok_or_else(|| anyhow::anyhow!("missing relay port"))?;
        let mut addresses = Vec::new();
        for ipv6 in [false, true] {
            if self.ip_mode == if ipv6 { "ipv4" } else { "ipv6" } {
                continue;
            }
            let target = self.builtin_host(ipv6, host);
            for scheme in ["tcp", "udp"] {
                let address = format!("{scheme}://{target}:{port}");
                if !addresses.contains(&address) {
                    addresses.push(address);
                }
            }
        }
        Ok(addresses)
    }

    pub fn extra(&self) -> Result<Vec<Endpoint>> {
        self.transports
            .as_ref()
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map(|v| v.unwrap_or_default())
            .map_err(Into::into)
    }
}

impl site::Model {
    pub fn endpoints(&self) -> Result<Vec<Endpoint>> {
        if let Some(value) = &self.endpoints {
            return Ok(serde_json::from_value(value.clone())?);
        }
        Ok([
            ("tcp", &self.tcp, &self.public_tcp),
            ("udp", &self.udp, &self.public_udp),
        ]
        .into_iter()
        .filter(|(_, l, _)| !l.is_empty())
        .map(|(p, l, u)| Endpoint {
            protocol: p.into(),
            listen: l.clone(),
            public: u.clone(),
            enabled: true,
            clients: vec![],
        })
        .collect())
    }
}

pub fn token_digest(token: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(token.as_bytes()))
}
pub async fn site_heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
) -> Result<(network::Model, device::Model)> {
    let machine = identity(request)?;
    let tx = db.begin().await?;
    let site = site::Entity::find()
        .filter(site::Column::Digest.eq(token_digest(&request.user_token)))
        .one(&tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("invalid site"))?;
    let net = network::Entity::find_by_id(site.network)
        .one(&tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing network"))?;
    let row = device::Entity::find_by_id(site.node)
        .filter(device::Column::Network.eq(site.network))
        .one(&tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing device"))?;
    ensure!(
        row.machine == machine || row.machine.starts_with("unbound:"),
        "wrong machine"
    );
    if row.machine != machine {
        ensure!(
            device::Entity::find()
                .filter(device::Column::Network.eq(site.network))
                .filter(device::Column::Machine.eq(&machine))
                .one(&tx)
                .await?
                .is_none(),
            "already registered"
        );
    }
    let mut row = row.into_active_model();
    row.machine = Set(machine);
    let mut node = update_node(&tx, row, false, request).await?;
    tx.commit().await?;
    if !site.enabled {
        node.status = "paused".into();
    }
    Ok((net, node))
}

pub mod network {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "networks")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub workspace: String,
        pub name: String,
        pub mesh: String,
        #[serde(skip)]
        pub secret: String,
        #[serde(skip)]
        #[sea_orm(unique)]
        pub token: String,
        pub subnet: String,
        pub peer: String,
        pub embedded: bool,
        pub relay_ipv4: Option<String>,
        pub relay_ipv6: Option<String>,
        pub transports: Option<Json>,
        pub shared: Option<bool>,
        #[sea_orm(default_value = "ipv4")]
        pub ip_mode: String,
        pub no_tun: bool,
        pub disable_p2p: bool,
        pub revision: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod cross_network_rule {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "cross_network_rules")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        #[sea_orm(unique)]
        pub slot: i32,
        pub workspace: String,
        pub left_network: i32,
        pub right_network: i32,
        pub relay: String,
        pub port: i32,
        pub revision: i32,
        pub enabled: bool,
        pub settings: Json,
        #[serde(skip)]
        pub secret: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod portal {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "wg_portals")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub network: i32,
        #[sea_orm(unique)]
        pub port: i32,
        #[serde(skip)]
        pub secret: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod wg_client {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "wg_clients")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        pub network: i32,
        pub name: String,
        #[sea_orm(unique)]
        pub ip: String,
        pub paused: bool,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub async fn reserved_ips(db: &impl ConnectionTrait, network: i32) -> Result<Vec<String>> {
    use sea_orm::QuerySelect;
    let mut reserved = wireguard_ips(db, network).await?;
    reserved.extend(
        address_hold::Entity::find()
            .filter(address_hold::Column::Network.eq(network))
            .select_only()
            .column(address_hold::Column::Ip)
            .into_tuple::<String>()
            .all(db)
            .await?,
    );
    Ok(reserved)
}

pub async fn wireguard_ips(db: &impl ConnectionTrait, network: i32) -> Result<Vec<String>> {
    use sea_orm::QuerySelect;
    Ok(wg_client::Entity::find()
        .filter(wg_client::Column::Network.eq(network))
        .select_only()
        .column(wg_client::Column::Ip)
        .into_tuple()
        .all(db)
        .await?)
}

pub mod device {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "devices")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        pub network: i32,
        pub machine: String,
        pub hostname: String,
        pub note: Option<String>,
        pub version: String,
        pub os: String,
        #[sea_orm(default_value = "")]
        pub os_version: String,
        #[sea_orm(default_value = "")]
        pub os_distribution: String,
        pub ip: String,
        pub status: String,
        #[serde(skip)]
        pub deleted_revision: Option<i32>,
        pub seen: i64,
        pub created_at: Option<i64>,
        pub source_ip: Option<String>,
        pub running: bool,
        pub failed: bool,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod device_name {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "device_names")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub node: String,
        pub name: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod service_tunnel {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "service_tunnels")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        #[sea_orm(indexed)]
        pub network: i32,
        pub name: String,
        #[sea_orm(indexed)]
        pub source: String,
        pub destination: String,
        pub proto: String,
        pub local_port: i32,
        pub service_port: i32,
        pub ssh_user: Option<String>,
        pub application: Option<String>,
        pub enabled: bool,
        pub revision: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod policy {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "policies")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub target: String,
        pub network: i32,
        pub body: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod ming_stun_policy {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "ming_stun_policies")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        pub workspace: String,
        // NULL is the workspace-wide policy. Network overrides use their id.
        pub network: Option<i32>,
        pub body: String,
        pub revision: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod enrollment {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "pro_enrollments")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        pub owner: String,
        pub workspace: String,
        pub name: String,
        #[sea_orm(unique)]
        pub token: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod refresh_grant {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "pro_refresh_grants")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub digest: String,
        pub account: String,
        pub credential_digest: String,
        pub expires: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod registration {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "pro_devices")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: String,
        pub key: String,
        pub machine: String,
        pub hostname: String,
        pub os: String,
        pub version: String,
        pub seen: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod membership {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "pro_memberships")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub node: String,
        pub registration: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod history {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "policy_history")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub network: i32,
        pub target: String,
        pub revision: i32,
        pub body: String,
        pub replaced_by: String,
        pub time: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod audit {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "audit")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub workspace: String,
        pub actor: String,
        pub event: String,
        pub time: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub async fn open(url: &str) -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(url);
    options.max_connections(1).sqlx_logging(false);
    let db = Database::connect(options).await?;
    let schema = Schema::new(db.get_database_backend());
    let tx = db.begin().await?;
    for mut table in [
        schema.create_table_from_entity(network::Entity),
        schema.create_table_from_entity(cross_network_rule::Entity),
        schema.create_table_from_entity(access::pass::Entity),
        schema.create_table_from_entity(access::binding::Entity),
        schema.create_table_from_entity(site::Entity),
        schema.create_table_from_entity(portal::Entity),
        schema.create_table_from_entity(wg_client::Entity),
        schema.create_table_from_entity(relay_address::Entity),
        schema.create_table_from_entity(workspace_label::Entity),
        schema.create_table_from_entity(file_limit::Entity),
        schema.create_table_from_entity(account::Entity),
        schema.create_table_from_entity(device::Entity),
        schema.create_table_from_entity(device_name::Entity),
        schema.create_table_from_entity(address_hold::Entity),
        schema.create_table_from_entity(retired::Entity),
        schema.create_table_from_entity(audit::Entity),
        schema.create_table_from_entity(policy::Entity),
        schema.create_table_from_entity(ming_stun_policy::Entity),
        schema.create_table_from_entity(service_tunnel::Entity),
        schema.create_table_from_entity(history::Entity),
        schema.create_table_from_entity(crate::license::record::Entity),
        schema.create_table_from_entity(enrollment::Entity),
        schema.create_table_from_entity(refresh_grant::Entity),
        schema.create_table_from_entity(registration::Entity),
        schema.create_table_from_entity(membership::Entity),
    ] {
        tx.execute(table.if_not_exists()).await?;
    }
    for column in ["relay_ipv4", "relay_ipv6"] {
        if tx
            .query_one_raw(sea_orm::Statement::from_sql_and_values(
                db.get_database_backend(),
                "SELECT name FROM pragma_table_info('networks') WHERE name = ?",
                [column.into()],
            ))
            .await?
            .is_none()
        {
            tx.execute_unprepared(&format!("ALTER TABLE networks ADD COLUMN {column} TEXT"))
                .await?;
        }
    }
    for (name, ddl) in [
        (
            "created_at",
            "ALTER TABLE devices ADD COLUMN created_at INTEGER",
        ),
        ("source_ip", "ALTER TABLE devices ADD COLUMN source_ip TEXT"),
        (
            "os_version",
            "ALTER TABLE devices ADD COLUMN os_version TEXT NOT NULL DEFAULT ''",
        ),
        (
            "os_distribution",
            "ALTER TABLE devices ADD COLUMN os_distribution TEXT NOT NULL DEFAULT ''",
        ),
    ] {
        if tx
            .query_one_raw(sea_orm::Statement::from_sql_and_values(
                db.get_database_backend(),
                "SELECT name FROM pragma_table_info('devices') WHERE name = ?",
                [name.into()],
            ))
            .await?
            .is_none()
        {
            tx.execute_unprepared(ddl).await?;
        }
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('networks') WHERE name='ip_mode'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared(
            "ALTER TABLE networks ADD COLUMN ip_mode TEXT NOT NULL DEFAULT 'ipv4'",
        )
        .await?;
    }
    tx.execute_unprepared(
        "UPDATE networks SET ip_mode = 'ipv4' WHERE ip_mode IS NULL OR ip_mode = ''",
    )
    .await?;
    tx.execute_unprepared("UPDATE devices SET os_version = '' WHERE os_version IS NULL")
        .await?;
    tx.execute_unprepared("UPDATE devices SET os_distribution = '' WHERE os_distribution IS NULL")
        .await?;
    tx.execute_unprepared("CREATE INDEX IF NOT EXISTS devices_pending_scope ON devices(network, source_ip) WHERE status = 'pending'").await?;
    tx.execute_unprepared("CREATE INDEX IF NOT EXISTS devices_pending_age ON devices(created_at) WHERE status = 'pending'").await?;
    tx.execute_unprepared("CREATE INDEX IF NOT EXISTS pro_registration_age ON pro_devices(seen)")
        .await?;
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('networks') WHERE name='transports'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE networks ADD COLUMN transports TEXT")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('relay_sites') WHERE name='endpoints'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE relay_sites ADD COLUMN endpoints TEXT")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('devices') WHERE name='note'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE devices ADD COLUMN note TEXT")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('devices') WHERE name='deleted_revision'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE devices ADD COLUMN deleted_revision INTEGER")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('service_tunnels') WHERE name='application'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE service_tunnels ADD COLUMN application TEXT")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('networks') WHERE name='shared'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE networks ADD COLUMN shared BOOLEAN")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('accounts') WHERE name='nickname'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE accounts ADD COLUMN nickname TEXT")
            .await?;
    }
    if tx
        .query_one_raw(sea_orm::Statement::from_string(
            db.get_database_backend(),
            "SELECT name FROM pragma_table_info('accounts') WHERE name='mask_addresses'",
        ))
        .await?
        .is_none()
    {
        tx.execute_unprepared("ALTER TABLE accounts ADD COLUMN mask_addresses BOOLEAN")
            .await?;
    }
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS access_due ON device_access(expired,expires)",
    )
    .await?;
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS refresh_grants_due ON pro_refresh_grants(expires)",
    )
    .await?;
    tx.execute_unprepared("DROP INDEX IF EXISTS device_machine")
        .await?;
    tx.execute_unprepared(
        "CREATE UNIQUE INDEX IF NOT EXISTS active_device_machine ON devices(network,machine) WHERE status != 'deleted'",
    )
    .await?;
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS deleted_device_machine ON devices(network,machine,deleted_revision) WHERE status = 'deleted'",
    )
    .await?;
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS retired_machine ON retired_instances(machine_digest,network,revision)",
    )
    .await?;
    tx.execute_unprepared("CREATE UNIQUE INDEX IF NOT EXISTS device_ip ON devices(network,ip)")
        .await?;
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS address_hold_node ON device_address_holds(node)",
    )
    .await?;
    tx.execute_unprepared(
        "CREATE INDEX IF NOT EXISTS approved_machines ON devices(status,machine)",
    )
    .await?;
    tx.execute_unprepared(
        "CREATE UNIQUE INDEX IF NOT EXISTS pro_machine ON pro_devices(key,machine)",
    )
    .await?;
    tx.commit().await?;
    Ok(db)
}

pub async fn log(db: &impl ConnectionTrait, actor: &account::Model, event: String) -> Result<()> {
    audit::ActiveModel {
        workspace: Set(actor.workspace.clone()),
        actor: Set(actor.name.clone()),
        event: Set(event),
        time: Set(now()),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(())
}

pub fn identity(request: &HeartbeatRequest) -> Result<String> {
    let machine = request
        .machine_id
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("missing machine id"))?
        .to_string();
    ensure!(
        machine != Uuid::nil().to_string()
            && request.hostname.len() <= 255
            && request.easytier_version.len() <= 100
            && request.user_token.len() <= 128,
        "invalid heartbeat"
    );
    Ok(machine)
}

#[cfg(test)]
pub async fn pro_heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
) -> Result<Vec<(network::Model, device::Model)>> {
    pro_heartbeat_from(db, request, None).await
}

pub async fn expire_pro(db: &DatabaseConnection, time: i64) -> Result<()> {
    let joined = membership::Entity::find()
        .select_only()
        .column(membership::Column::Registration)
        .into_query();
    registration::Entity::delete_many()
        .filter(registration::Column::Seen.lte(time - LIMITS.pro_age))
        .filter(registration::Column::Id.not_in_subquery(joined))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn pro_heartbeat_from(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
    origin: Option<(IpAddr, &Registrations)>,
) -> Result<Vec<(network::Model, device::Model)>> {
    let machine = identity(request)?;
    let tx = db.begin().await?;
    let key = enrollment::Entity::find()
        .filter(enrollment::Column::Token.eq(&request.user_token))
        .one(&tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("unknown enrollment"))?;
    let current = registration::Entity::find()
        .filter(registration::Column::Key.eq(&key.id))
        .filter(registration::Column::Machine.eq(&machine))
        .one(&tx)
        .await?;
    if current.is_none() {
        ensure!(
            registration::Entity::find()
                .filter(registration::Column::Key.eq(&key.id))
                .count(&tx)
                .await?
                < LIMITS.pro_per_key as u64,
            "Pro registration limit"
        );
        if let Some((source, rates)) = origin {
            ensure!(
                rates.admit(source, token_digest(&request.user_token), Instant::now()),
                "registration rate limit"
            );
        }
    }
    let row = registration::ActiveModel {
        id: Set(current
            .as_ref()
            .map_or_else(|| Uuid::new_v4().to_string(), |row| row.id.clone())),
        key: Set(key.id),
        machine: Set(machine.clone()),
        hostname: Set(request.hostname.clone()),
        version: Set(request.easytier_version.clone()),
        seen: Set(now()),
        os: Set(request
            .device_os
            .as_ref()
            .map(|os| os.os_type.chars().take(64).collect())
            .unwrap_or_default()),
    };
    let registered = if current.is_some() {
        row.update(&tx).await?
    } else {
        row.insert(&tx).await?
    };
    let links = membership::Entity::find()
        .filter(membership::Column::Registration.eq(registered.id))
        .all(&tx)
        .await?;
    let nodes = device::Entity::find()
        .filter(device::Column::Id.is_in(links.into_iter().map(|link| link.node)))
        .all(&tx)
        .await?;
    let mut pairs = Vec::new();
    for node in nodes {
        let network = network::Entity::find_by_id(node.network)
            .filter(network::Column::Workspace.eq(&key.workspace))
            .one(&tx)
            .await?
            .ok_or_else(|| anyhow::anyhow!("missing network"))?;
        pairs.push((
            network,
            update_node(&tx, node.into_active_model(), false, request).await?,
        ));
    }
    let reported = reported_instances(request);
    if !reported.is_empty() {
        let retired = retired::for_machine(&machine)
            .filter(retired::Column::Id.is_in(reported))
            .all(&tx)
            .await?;
        for instance in retired {
            if let Some(network) = network::Entity::find_by_id(instance.network)
                .filter(network::Column::Workspace.eq(&key.workspace))
                .one(&tx)
                .await?
            {
                pairs.push((network, instance.withdraw(request)?));
            }
        }
    }
    tx.commit().await?;
    Ok(pairs)
}

#[cfg(test)]
pub async fn heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
    previous_device: Option<&str>,
) -> Result<(network::Model, device::Model)> {
    heartbeat_from(db, request, previous_device, None).await
}

pub async fn allocate_ip(
    tx: &sea_orm::DatabaseTransaction,
    network: &network::Model,
) -> Result<Option<String>> {
    let mut occupied: std::collections::HashSet<String> =
        reserved_ips(tx, network.id).await?.into_iter().collect();
    occupied.extend(
        device::Entity::find()
            .filter(device::Column::Network.eq(network.id))
            .select_only()
            .column(device::Column::Ip)
            .into_tuple::<String>()
            .all(tx)
            .await?,
    );
    Ok((2..=254)
        .map(|last| format!("{}.{last}", network.subnet))
        .find(|address| !occupied.contains(address)))
}

pub fn unassigned(ip: &str) -> bool {
    ip.starts_with("pending:")
}

pub async fn remove_pending_unassigned(
    tx: &sea_orm::DatabaseTransaction,
    ids: Vec<String>,
) -> Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    access::binding::Entity::delete_many()
        .filter(access::binding::Column::Device.is_in(ids.iter().cloned()))
        .exec(tx)
        .await?;
    Ok(device::Entity::delete_many()
        .filter(device::Column::Id.is_in(ids))
        .filter(device::Column::Status.eq("pending"))
        .filter(device::Column::Ip.starts_with("pending:"))
        .exec(tx)
        .await?
        .rows_affected)
}

pub async fn expire_pending(db: &DatabaseConnection, time: i64) -> Result<()> {
    let tx = db.begin().await?;
    let ids = device::Entity::find()
        .filter(device::Column::Status.eq("pending"))
        .filter(device::Column::Ip.starts_with("pending:"))
        .filter(device::Column::CreatedAt.lte(time - LIMITS.pending_age))
        .limit(500)
        .select_only()
        .column(device::Column::Id)
        .into_tuple::<String>()
        .all(&tx)
        .await?;
    remove_pending_unassigned(&tx, ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn heartbeat_from(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
    previous_device: Option<&str>,
    origin: Option<(IpAddr, &Registrations)>,
) -> Result<(network::Model, device::Model)> {
    let machine = identity(request)?;
    let tx = db.begin().await?;
    let (network, grant) = access::resolve(&tx, &request.user_token).await?;
    let devices = device::Entity::find().filter(device::Column::Network.eq(network.id));
    let machine_devices = devices.clone().filter(device::Column::Machine.eq(&machine));
    let deleted = machine_devices
        .clone()
        .filter(device::Column::Status.eq("deleted"));
    let retired = retired::for_machine(&machine).filter(retired::Column::Network.eq(network.id));
    // Keep an existing connection bound to its old instance after deletion.
    // A new connection can enroll once it has withdrawn any old instances.
    let mut withdrawal_ids = reported_instances(request);
    withdrawal_ids.extend(previous_device.map(str::to_owned));
    if !withdrawal_ids.is_empty() {
        if let Some(old) = retired
            .filter(retired::Column::Id.is_in(&withdrawal_ids))
            .one(&tx)
            .await?
        {
            let stopped = old.withdraw(request)?;
            tx.commit().await?;
            return Ok((network, stopped));
        }
        if let Some(old) = deleted
            .filter(device::Column::Id.is_in(withdrawal_ids))
            .one(&tx)
            .await?
        {
            let stopped = update_node(&tx, old.into_active_model(), false, request).await?;
            tx.commit().await?;
            return Ok((network, stopped));
        }
    }
    let existing = machine_devices
        .filter(device::Column::Status.ne("deleted"))
        .one(&tx)
        .await?;
    if let Some(row) = &existing {
        ensure!(
            !row.machine.starts_with("unbound:")
                && site::Entity::find_by_id(&row.id)
                    .filter(site::Column::Dedicated.eq(true))
                    .one(&tx)
                    .await?
                    .is_none(),
            "site key required"
        );
    }
    // A disconnected client may still run its last instance. Only allow
    // withdrawal of that exact binding, never another configuration push.
    if let (Some(g), Some(node)) = (&grant, &existing)
        && g.expires.is_some_and(|end| end <= now())
        && request
            .running_network_instances
            .contains(&Uuid::parse_str(&node.id)?.into())
        && access::binding::Entity::find_by_id(&node.id)
            .one(&tx)
            .await?
            .is_some_and(|b| b.digest == g.digest)
    {
        let mut stopped = node.clone();
        stopped.status = "revoked".into();
        stopped.running = true;
        tx.commit().await?;
        return Ok((network, stopped));
    }
    let bind = access::authorize(&tx, grant.as_ref(), existing.as_ref(), now()).await?;
    let is_new = existing.is_none();
    ensure!(
        !is_new || previous_device.is_none(),
        "enrollment was removed"
    );
    let mut row = match existing {
        Some(device) => {
            ensure!(
                membership::Entity::find_by_id(device.id.clone())
                    .one(&tx)
                    .await?
                    .is_none(),
                "separate enrollment required"
            );
            device.into_active_model()
        }
        None => {
            let source_ip = origin.map(|(ip, _)| ip.to_string());
            let pending = devices.filter(device::Column::Status.eq("pending"));
            ensure!(
                pending.clone().count(&tx).await? < LIMITS.pending_network as u64,
                "pending network limit"
            );
            if let (Some(source), Some((ip, rates))) = (&source_ip, origin) {
                ensure!(
                    pending
                        .filter(device::Column::SourceIp.eq(source))
                        .count(&tx)
                        .await?
                        < LIMITS.pending_ip as u64,
                    "pending source limit"
                );
                ensure!(
                    rates.admit(ip, token_digest(&request.user_token), Instant::now()),
                    "registration rate limit"
                );
            }
            let id = Uuid::new_v4().to_string();
            device::ActiveModel {
                ip: Set(format!("pending:{id}")),
                id: Set(id),
                network: Set(network.id),
                machine: Set(machine),
                created_at: Set(Some(now())),
                source_ip: Set(source_ip),
                status: Set("pending".into()),
                ..Default::default()
            }
        }
    };
    if bind {
        row.status = Set("pending".into());
    }
    let device = update_node(&tx, row, is_new, request).await?;
    if bind && let Some(grant) = grant {
        access::bind(&tx, &grant, &device).await?;
    }
    tx.commit().await?;
    Ok((network, device))
}

fn reported_instances(request: &HeartbeatRequest) -> Vec<String> {
    request
        .running_network_instances
        .iter()
        .chain(&request.failed_network_instances)
        .map(ToString::to_string)
        .collect()
}

async fn update_node(
    tx: &impl ConnectionTrait,
    mut row: device::ActiveModel,
    is_new: bool,
    request: &HeartbeatRequest,
) -> Result<device::Model> {
    let id = Uuid::parse_str(row.id.as_ref())?.into();
    row.running = Set(request.running_network_instances.contains(&id));
    row.failed = Set(request.failed_network_instances.contains(&id));
    // Late heartbeats must not repopulate a deleted device.
    if !is_new && row.status.as_ref() == "deleted" {
        use sea_orm::TryIntoModel;
        row.hostname = Set(String::new());
        return Ok(row.try_into_model()?);
    }
    row.hostname = Set(request.hostname.clone());
    row.version = Set(request.easytier_version.clone());
    row.os = Set(request
        .device_os
        .as_ref()
        .map(|os| os.os_type.chars().take(64).collect())
        .unwrap_or_default());
    row.os_version = Set(request
        .device_os
        .as_ref()
        .map(|os| os.version.chars().take(64).collect())
        .unwrap_or_default());
    row.os_distribution = Set(request
        .device_os
        .as_ref()
        .map(|os| os.distribution.chars().take(64).collect())
        .unwrap_or_default());
    row.seen = Set(now());
    Ok(if is_new {
        row.insert(tx).await?
    } else {
        row.update(tx).await?
    })
}

#[tokio::test]
async fn pending_enrollment_does_not_reserve_an_address() -> Result<()> {
    let db = open("sqlite::memory:").await?;
    let network = network::ActiveModel {
        name: Set("pending enrollment".into()),
        workspace: Set("test".into()),
        mesh: Set("test".into()),
        secret: Set("test".into()),
        token: Set("fixture-key".into()),
        subnet: Set("10.77.1".into()),
        peer: Set("tcp://127.0.0.1:11010".into()),
        embedded: Set(false),
        no_tun: Set(true),
        disable_p2p: Set(true),
        revision: Set(1),
        ip_mode: Set("ipv4".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let request = HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        user_token: network.token,
        ..Default::default()
    };
    let rates = Registrations::default();
    let source = "192.0.2.1".parse()?;
    let first = heartbeat_from(&db, &request, None, Some((source, &rates)))
        .await?
        .1;
    for _ in 0..300 {
        let mut other = request.clone();
        other.machine_id = Some(Uuid::new_v4().into());
        let _ = heartbeat_from(&db, &other, None, Some((source, &rates))).await;
    }
    let rows = device::Entity::find().all(&db).await?;
    assert_eq!(rows.len(), LIMITS.pending_ip.min(LIMITS.new_ip));
    assert!(
        rows.iter()
            .all(|pending| pending.ip == format!("pending:{}", pending.id))
    );
    let mut other = request.clone();
    other.machine_id = Some(Uuid::new_v4().into());
    let legitimate = heartbeat_from(&db, &other, None, Some(("192.0.2.2".parse()?, &rates)))
        .await?
        .1;
    let tx = db.begin().await?;
    let network = network::Entity::find_by_id(legitimate.network)
        .one(&tx)
        .await?
        .unwrap();
    let ip = allocate_ip(&tx, &network).await?;
    assert_eq!(ip.as_deref(), Some("10.77.1.2"));
    let mut approved = legitimate.into_active_model();
    approved.ip = Set(ip.unwrap());
    approved.status = Set("approved".into());
    let approved = approved.update(&tx).await?;
    tx.commit().await?;
    assert_eq!(
        heartbeat_from(&db, &other, None, Some((source, &rates)))
            .await?
            .1
            .ip,
        approved.ip
    );
    let mut fixed = rows[1].clone().into_active_model();
    fixed.ip = Set("10.77.1.9".into());
    let fixed = fixed.update(&db).await?;
    let mut revoked = rows[2].clone().into_active_model();
    revoked.status = Set("revoked".into());
    let revoked = revoked.update(&db).await?;
    expire_pending(&db, now() + LIMITS.pending_age + 1).await?;
    assert!(
        device::Entity::find_by_id(first.id)
            .one(&db)
            .await?
            .is_none()
    );
    for id in [approved.id, fixed.id, revoked.id] {
        assert!(device::Entity::find_by_id(id).one(&db).await?.is_some());
    }
    Ok(())
}

#[tokio::test]
async fn upgrades_existing_pending_address_without_changing_it() -> Result<()> {
    let path = std::env::temp_dir().join(format!("minghub-upgrade-{}.db", Uuid::new_v4()));
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let db = open(&url).await?;
    db.execute_unprepared("DROP INDEX devices_pending_scope")
        .await?;
    db.execute_unprepared("DROP INDEX devices_pending_age")
        .await?;
    db.execute_unprepared("ALTER TABLE devices DROP COLUMN created_at")
        .await?;
    db.execute_unprepared("ALTER TABLE devices DROP COLUMN source_ip")
        .await?;
    db.execute_unprepared("ALTER TABLE devices DROP COLUMN os_version")
        .await?;
    db.execute_unprepared("ALTER TABLE devices DROP COLUMN os_distribution")
        .await?;
    db.execute_unprepared("INSERT INTO devices (id,network,machine,hostname,version,os,ip,status,seen,running,failed) VALUES ('old',1,'machine','legacy','','','10.77.8.2','pending',1,0,0)").await?;
    db.close().await?;
    let db = open(&url).await?;
    expire_pending(&db, now()).await?;
    let existing = device::Entity::find_by_id("old").one(&db).await?.unwrap();
    assert_eq!(existing.ip, "10.77.8.2");
    assert_eq!(existing.status, "pending");
    assert!(existing.created_at.is_none() && existing.source_ip.is_none());
    db.close().await?;
    std::fs::remove_file(path)?;
    Ok(())
}
