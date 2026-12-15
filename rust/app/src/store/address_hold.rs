use super::*;
use sea_orm::{DatabaseTransaction, entity::prelude::*, sea_query::OnConflict};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "device_address_holds")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub network: i32,
    #[sea_orm(primary_key, auto_increment = false)]
    pub ip: String,
    pub node: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub async fn remember(tx: &DatabaseTransaction, node: &device::Model) -> Result<()> {
    Entity::insert(ActiveModel {
        network: Set(node.network),
        ip: Set(node.ip.clone()),
        node: Set(node.id.clone()),
    })
    .on_conflict(
        OnConflict::columns([Column::Network, Column::Ip])
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(tx)
    .await?;
    Ok(())
}

pub async fn pending(db: &impl ConnectionTrait, id: &str) -> Result<bool> {
    Ok(Entity::find()
        .filter(Column::Node.eq(id))
        .one(db)
        .await?
        .is_some())
}

pub async fn reserved_subnets(
    db: &impl ConnectionTrait,
    except: Option<i32>,
) -> Result<std::collections::HashSet<String>> {
    use sea_orm::QuerySelect;
    let mut query = Entity::find();
    if let Some(network) = except {
        query = query.filter(Column::Network.ne(network));
    }
    let ips = query
        .select_only()
        .column(Column::Ip)
        .distinct()
        .into_tuple::<String>()
        .all(db)
        .await?;
    Ok(ips
        .into_iter()
        .filter_map(|ip| ip.rsplit_once('.').map(|(subnet, _)| subnet.to_owned()))
        .collect())
}

pub async fn confirm(
    db: &DatabaseConnection,
    net: &network::Model,
    node: &device::Model,
) -> Result<()> {
    let tx = db.begin().await?;
    // A later change can commit while the client reports the current address.
    // In that case the older confirmation must leave its reservations intact.
    if network::Entity::find_by_id(net.id)
        .filter(network::Column::Revision.eq(net.revision))
        .one(&tx)
        .await?
        .is_some()
        && device::Entity::find_by_id(&node.id)
            .filter(device::Column::Status.eq("approved"))
            .filter(device::Column::Ip.eq(&node.ip))
            .one(&tx)
            .await?
            .is_some()
    {
        release(&tx, &node.id).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn confirm_stopped(db: &DatabaseConnection, id: &str) -> Result<()> {
    let tx = db.begin().await?;
    if device::Entity::find_by_id(id)
        .filter(device::Column::Status.eq("approved"))
        .one(&tx)
        .await?
        .is_none()
    {
        release(&tx, id).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn release(tx: &DatabaseTransaction, id: &str) -> Result<()> {
    Entity::delete_many()
        .filter(Column::Node.eq(id))
        .exec(tx)
        .await?;
    Ok(())
}
