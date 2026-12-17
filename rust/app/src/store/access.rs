use super::*;
use sea_orm::{DatabaseTransaction, ModelTrait};

pub mod pass {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "access_passes")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub digest: String,
        pub network: i32,
        pub join_until: Option<i64>,
        pub expires: Option<i64>,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub mod binding {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, DeriveEntityModel, Debug, PartialEq)]
    #[sea_orm(table_name = "device_access")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub device: String,
        pub digest: String,
        pub network: i32,
        pub expires: Option<i64>,
        pub expired: bool,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

pub async fn issue(
    db: &impl ConnectionTrait,
    network: i32,
    join_until: Option<i64>,
    expires: Option<i64>,
) -> Result<String> {
    let token = format!(
        "tmp_{}_{}",
        expires.unwrap_or_default(),
        Uuid::new_v4().simple()
    );
    pass::ActiveModel {
        digest: Set(token_digest(&token)),
        network: Set(network),
        join_until: Set(join_until),
        expires: Set(expires),
    }
    .insert(db)
    .await?;
    Ok(token)
}

pub async fn resolve(
    tx: &DatabaseTransaction,
    token: &str,
) -> Result<(network::Model, Option<pass::Model>)> {
    let grant = if token.starts_with("tmp_") {
        Some(
            pass::Entity::find_by_id(token_digest(token))
                .one(tx)
                .await?
                .ok_or_else(|| anyhow::anyhow!("invalid access key"))?,
        )
    } else {
        None
    };
    let net = match &grant {
        Some(g) => network::Entity::find_by_id(g.network),
        None => network::Entity::find().filter(network::Column::Token.eq(token)),
    }
    .one(tx)
    .await?
    .ok_or_else(|| anyhow::anyhow!("invalid network"))?;
    Ok((net, grant))
}

impl binding::Model {
    pub fn inactive(&self, time: i64) -> bool {
        self.expired || self.expires.is_some_and(|end| end <= time)
    }
}

// A new key must never inherit an approved device by presenting its machine ID.
pub async fn authorize(
    tx: &DatabaseTransaction,
    grant: Option<&pass::Model>,
    node: Option<&device::Model>,
    time: i64,
) -> Result<bool> {
    let current = match node {
        Some(node) => binding::Entity::find_by_id(&node.id).one(tx).await?,
        None => None,
    };
    match (current, grant) {
        (None, None) => Ok(false),
        (Some(b), Some(g)) if b.digest == g.digest => {
            ensure!(!b.inactive(time), "expired device");
            Ok(false)
        }
        (previous, g) => {
            ensure!(
                node.is_none()
                    || previous.as_ref().is_some_and(|b| b.expired)
                        && node.is_some_and(|n| n.status == "revoked"),
                "device bound to another key"
            );
            if let Some(g) = g {
                ensure!(
                    g.join_until.is_none_or(|end| time < end)
                        && g.expires.is_none_or(|end| time < end),
                    "expired access key"
                );
            }
            if let Some(old) = previous {
                old.delete(tx).await?;
            }
            Ok(true)
        }
    }
}

pub async fn bind(
    tx: &DatabaseTransaction,
    grant: &pass::Model,
    node: &device::Model,
) -> Result<()> {
    binding::ActiveModel {
        device: Set(node.id.clone()),
        digest: Set(grant.digest.clone()),
        network: Set(node.network),
        expires: Set(grant.expires),
        expired: Set(false),
    }
    .insert(tx)
    .await?;
    Ok(())
}

pub async fn expire_unused_keys(db: &DatabaseConnection, time: i64) -> Result<()> {
    let used = binding::Entity::find()
        .select_only()
        .column(binding::Column::Digest)
        .into_query();
    pass::Entity::delete_many()
        .filter(pass::Column::JoinUntil.lte(time))
        .filter(pass::Column::Digest.not_in_subquery(used))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn expire(db: &DatabaseConnection, time: i64) -> Result<Vec<String>> {
    let tx = db.begin().await?;
    let due = binding::Entity::find()
        .filter(binding::Column::Expired.eq(false))
        .filter(binding::Column::Expires.lte(time))
        .all(&tx)
        .await?;
    let mut stop = Vec::new();
    for entry in due {
        if let Some(node) = device::Entity::find_by_id(&entry.device)
            .filter(device::Column::Status.ne("deleted"))
            .one(&tx)
            .await?
        {
            if node.status == "pending" && unassigned(&node.ip) {
                remove_pending_unassigned(&tx, vec![node.id]).await?;
                continue;
            }
            let net = network::Entity::find_by_id(node.network)
                .one(&tx)
                .await?
                .ok_or_else(|| anyhow::anyhow!("missing network"))?;
            audit::ActiveModel {
                workspace: Set(net.workspace),
                actor: Set("system".into()),
                time: Set(time),
                event: Set(format!("设备自动失效：{} ({})", node.hostname, node.ip)),
                ..Default::default()
            }
            .insert(&tx)
            .await?;
            let mut row = node.into_active_model();
            row.status = Set("revoked".into());
            row.update(&tx).await?;
            stop.push(entry.device.clone());
        }
        let mut row = entry.into_active_model();
        row.expired = Set(true);
        row.update(&tx).await?;
    }
    tx.commit().await?;
    Ok(stop)
}

pub async fn invalidate(tx: &DatabaseTransaction, network: i32, deleting: bool) -> Result<()> {
    pass::Entity::delete_many()
        .filter(pass::Column::Network.eq(network))
        .exec(tx)
        .await?;
    if deleting {
        binding::Entity::delete_many()
            .filter(binding::Column::Network.eq(network))
            .exec(tx)
            .await?;
    } else {
        binding::Entity::update_many()
            .col_expr(
                binding::Column::Expires,
                sea_orm::sea_query::Expr::value(now()),
            )
            .filter(binding::Column::Network.eq(network))
            .filter(binding::Column::Expired.eq(false))
            .exec(tx)
            .await?;
    }
    Ok(())
}

#[tokio::test]
async fn independent_cutoffs_survive_reopen_and_reject_replay() -> Result<()> {
    let path = std::env::temp_dir().join(format!("access-{}.db", Uuid::new_v4()));
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let db = open(&url).await?;
    let net = network::ActiveModel {
        workspace: Set("test".into()),
        name: Set("test".into()),
        mesh: Set("mesh".into()),
        secret: Set("secret".into()),
        token: Set("permanent".into()),
        subnet: Set("10.77.1".into()),
        peer: Set("tcp://localhost:11010".into()),
        embedded: Set(false),
        no_tun: Set(true),
        disable_p2p: Set(true),
        revision: Set(1),
        ip_mode: Set("ipv4".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let make = |key: String| HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        user_token: key,
        hostname: "visitor".into(),
        ..Default::default()
    };
    let permanent = make(net.token.clone());
    heartbeat(&db, &permanent, None).await?;
    let end = now() + 600;
    let join = make(issue(&db, net.id, Some(end), None).await?);
    let timed = make(issue(&db, net.id, None, Some(end)).await?);
    let both = make(issue(&db, net.id, Some(end), Some(end)).await?);
    for req in [&join, &timed, &both] {
        let (_, row) = heartbeat(&db, req, None).await?;
        assert_eq!(row.status, "pending");
        let mut edit = row.into_active_model();
        edit.status = Set("approved".into());
        edit.update(&db).await?;
    }
    let mut stolen = join.clone();
    stolen.machine_id = permanent.machine_id;
    assert!(heartbeat(&db, &stolen, None).await.is_err());
    pass::Entity::update_many()
        .col_expr(
            pass::Column::JoinUntil,
            sea_orm::sea_query::Expr::value(now()),
        )
        .filter(pass::Column::JoinUntil.is_not_null())
        .exec(&db)
        .await?;
    db.close().await?;
    let db = open(&url).await?;
    for req in [&join, &both] {
        assert!(
            heartbeat(&db, &make(req.user_token.clone()), None)
                .await
                .is_err()
        );
        assert_eq!(heartbeat(&db, req, None).await?.1.status, "approved");
    }
    assert!(expire(&db, end - 1).await?.is_empty());
    assert_eq!(expire(&db, end).await?.len(), 2);
    assert!(expire(&db, end).await?.is_empty());
    for req in [&timed, &both] {
        assert!(heartbeat(&db, req, None).await.is_err());
    }
    assert_eq!(heartbeat(&db, &join, None).await?.1.status, "approved");
    let mut renewed = timed.clone();
    renewed.user_token = issue(&db, net.id, None, Some(end + 600)).await?;
    assert_eq!(heartbeat(&db, &renewed, None).await?.1.status, "pending");
    let tx = db.begin().await?;
    invalidate(&tx, net.id, false).await?;
    tx.commit().await?;
    assert!(heartbeat(&db, &renewed, None).await.is_err());
    assert!(heartbeat(&db, &join, None).await.is_err());
    db.close().await?;
    std::fs::remove_file(path)?;
    Ok(())
}
