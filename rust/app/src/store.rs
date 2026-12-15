use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, ensure};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectOptions, ConnectionTrait, Database, DatabaseConnection,
    EntityTrait, IntoActiveModel, QueryFilter, Schema, Set, TransactionTrait,
};
use uuid::Uuid;

use crate::wire::HeartbeatRequest;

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
        pub transports: Option<Json>,
        pub shared: Option<bool>,
        pub no_tun: bool,
        pub disable_p2p: bool,
        pub revision: i32,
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
        pub ip: String,
        pub status: String,
        #[serde(skip)]
        pub deleted_revision: Option<i32>,
        pub seen: i64,
        pub running: bool,
        pub failed: bool,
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
        schema.create_table_from_entity(address_hold::Entity),
        schema.create_table_from_entity(retired::Entity),
        schema.create_table_from_entity(audit::Entity),
        schema.create_table_from_entity(policy::Entity),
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

pub async fn pro_heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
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

pub async fn heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
    previous_device: Option<&str>,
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
            let occupied = devices.all(&tx).await?;
            let reserved = reserved_ips(&tx, network.id).await?;
            let ip = (2..=254)
                .map(|last| format!("{}.{last}", network.subnet))
                .find(|candidate| {
                    !reserved.contains(candidate)
                        && occupied.iter().all(|node| node.ip != *candidate)
                })
                .ok_or_else(|| anyhow::anyhow!("subnet full"))?;
            device::ActiveModel {
                id: Set(Uuid::new_v4().to_string()),
                network: Set(network.id),
                machine: Set(machine),
                ip: Set(ip),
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
    row.seen = Set(now());
    Ok(if is_new {
        row.insert(tx).await?
    } else {
        row.update(tx).await?
    })
}
