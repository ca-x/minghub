use super::*;
use sea_orm::{DatabaseTransaction, Select, entity::prelude::*};

#[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
#[sea_orm(table_name = "retired_instances")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub network: i32,
    pub machine_digest: String,
    pub revision: i32,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub fn for_machine(machine: &str) -> Select<Entity> {
    Entity::find().filter(Column::MachineDigest.eq(token_digest(machine)))
}

pub async fn purge(tx: &DatabaseTransaction, node: device::Model) -> Result<()> {
    ActiveModel {
        id: Set(node.id.clone()),
        network: Set(node.network),
        machine_digest: Set(token_digest(&node.machine)),
        revision: Set(node.deleted_revision.unwrap_or_default()),
    }
    .insert(tx)
    .await?;
    access::binding::Entity::delete_by_id(&node.id)
        .exec(tx)
        .await?;
    membership::Entity::delete_by_id(&node.id).exec(tx).await?;
    device::Entity::delete_by_id(node.id).exec(tx).await?;
    Ok(())
}

impl Model {
    pub fn withdraw(self, request: &HeartbeatRequest) -> Result<device::Model> {
        let id = Uuid::parse_str(&self.id)?.into();
        Ok(device::Model {
            id: self.id,
            network: self.network,
            machine: String::new(),
            hostname: String::new(),
            note: None,
            version: String::new(),
            os: String::new(),
            os_version: String::new(),
            os_distribution: String::new(),
            ip: String::new(),
            created_at: None,
            source_ip: None,
            status: "deleted".into(),
            deleted_revision: None,
            seen: 0,
            running: request.running_network_instances.contains(&id),
            failed: request.failed_network_instances.contains(&id),
        })
    }
}
