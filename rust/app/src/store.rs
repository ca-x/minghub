use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, ensure};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectOptions, ConnectionTrait, Database, DatabaseConnection,
    EntityTrait, IntoActiveModel, QueryFilter, Schema, Set, TransactionTrait,
};
use uuid::Uuid;

use crate::wire::HeartbeatRequest;

pub mod account {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, DeriveEntityModel, Debug, PartialEq, serde::Serialize)]
    #[sea_orm(table_name = "accounts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub name: String,
        #[serde(skip)]
        pub password: String,
        pub workspace: String,
        pub role: String,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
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
        pub no_tun: bool,
        pub disable_p2p: bool,
        pub revision: i32,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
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
        pub version: String,
        pub os: String,
        pub ip: String,
        pub status: String,
        pub seen: i64,
        pub running: bool,
        pub failed: bool,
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
        schema.create_table_from_entity(account::Entity),
        schema.create_table_from_entity(device::Entity),
        schema.create_table_from_entity(audit::Entity),
        schema.create_table_from_entity(policy::Entity),
        schema.create_table_from_entity(history::Entity),
    ] {
        tx.execute(table.if_not_exists()).await?;
    }
    tx.execute_unprepared(
        "CREATE UNIQUE INDEX IF NOT EXISTS device_machine ON devices(network,machine)",
    )
    .await?;
    tx.execute_unprepared("CREATE UNIQUE INDEX IF NOT EXISTS device_ip ON devices(network,ip)")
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

pub async fn heartbeat(
    db: &DatabaseConnection,
    request: &HeartbeatRequest,
) -> Result<(network::Model, device::Model)> {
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
    let tx = db.begin().await?;
    let network = network::Entity::find()
        .filter(network::Column::Token.eq(&request.user_token))
        .one(&tx)
        .await?
        .ok_or_else(|| anyhow::anyhow!("invalid access key"))?;
    let devices = device::Entity::find().filter(device::Column::Network.eq(network.id));
    let existing = devices
        .clone()
        .filter(device::Column::Machine.eq(&machine))
        .one(&tx)
        .await?;
    let is_new = existing.is_none();
    let mut row = match existing {
        Some(device) => device.into_active_model(),
        None => {
            let occupied = devices.all(&tx).await?;
            let ip = (2..=254)
                .map(|last| format!("{}.{last}", network.subnet))
                .find(|candidate| occupied.iter().all(|node| node.ip != *candidate))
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
    let id = Uuid::parse_str(row.id.as_ref())?.into();
    row.running = Set(request.running_network_instances.contains(&id));
    row.failed = Set(request.failed_network_instances.contains(&id));
    row.hostname = Set(request.hostname.clone());
    row.version = Set(request.easytier_version.clone());
    row.os = Set(request
        .device_os
        .as_ref()
        .map(|os| os.os_type.chars().take(64).collect())
        .unwrap_or_default());
    row.seen = Set(now());
    let device = if is_new {
        row.insert(&tx).await?
    } else {
        row.update(&tx).await?
    };
    tx.commit().await?;
    Ok((network, device))
}
