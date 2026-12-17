mod online;
use crate::store::{device, now, wg_client};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vouchkit_core::{Class, Verifier, VerifyOptions, VerifyOutcome, protocol::parse_master_key};

pub mod record {
    use sea_orm::entity::prelude::*;
    #[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
    #[sea_orm(table_name = "instance_license")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: i32,
        pub document: String,
        pub watermark: i64,
    }
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}
    impl ActiveModelBehavior for ActiveModel {}
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: u8,
    domain: Option<String>,
    license: String,
}

#[derive(Clone, Serialize, Debug)]
pub struct Plan {
    pub tier: u8,
    #[serde(skip)]
    lease_until: Option<u64>,
    pub limit: Option<usize>,
    expires_at: Option<u64>,
    inactive: bool,
    subject: Option<String>,
}

impl Plan {
    pub fn active_tier(&self) -> u8 {
        if self.lease_until.is_some_and(|end| end <= now() as u64)
            || self.expires_at.is_some_and(|expiry| expiry <= now() as u64)
        {
            1
        } else {
            self.tier
        }
    }
    fn new(tier: u8, expires_at: Option<u64>) -> Result<Self> {
        let limit = match tier {
            1 => Some(50),
            2 => Some(200),
            3 => None,
            _ => anyhow::bail!("unknown tier"),
        };
        Ok(Self {
            tier,
            lease_until: None,
            limit,
            expires_at,
            inactive: false,
            subject: None,
        })
    }
}

fn device_key() -> std::path::PathBuf {
    std::env::var_os("MINGHUB_DEVICE_KEY")
        .map(Into::into)
        .unwrap_or_else(|| "minghub-device.key".into())
}
fn check_host(domain: &str, host: Option<&str>) -> Result<()> {
    ensure!(
        domain == "*" || host.is_some_and(|h| h.trim_end_matches('.').eq_ignore_ascii_case(domain)),
        "host mismatch"
    );
    Ok(())
}
pub async fn activate(document: &mut String, host: Option<&str>) -> Result<()> {
    if let Some(mut p) = online::Purchase::parse(document.as_bytes()) {
        check_host(&p.domain, host)?;
        ensure!(p.update(&device_key(), now() as u64).await?, "revoked");
        *document = serde_json::to_string(&p)?;
    }
    Ok(())
}
pub async fn renewal(db: &DatabaseConnection, host: Option<&str>) -> Result<serde_json::Value> {
    let Some(row) = record::Entity::find_by_id(1).one(db).await? else {
        anyhow::bail!("missing license")
    };
    let Some(p) = online::Purchase::parse(row.document.as_bytes()) else {
        anyhow::bail!("offline license")
    };
    check_host(&p.domain, host)?;
    p.renewal(&device_key()).await
}
async fn renew(db: &DatabaseConnection, host: Option<&str>) -> Result<bool> {
    let Some(row) = record::Entity::find_by_id(1).one(db).await? else {
        return Ok(false);
    };
    let Some(mut p) = online::Purchase::parse(row.document.as_bytes()) else {
        return Ok(false);
    };
    check_host(&p.domain, host)?;
    if !p
        .watch(&device_key(), now().max(row.watermark).try_into()?)
        .await?
    {
        return Ok(false);
    }
    let changed = record::Entity::update_many()
        .col_expr(
            record::Column::Document,
            sea_orm::sea_query::Expr::value(serde_json::to_string(&p)?),
        )
        .filter(record::Column::Id.eq(1))
        .filter(record::Column::Document.eq(row.document))
        .exec(db)
        .await?;
    Ok(changed.rows_affected > 0)
}

fn verify(document: &str, host: Option<&str>, time: i64) -> Result<Plan> {
    if let Some(p) = online::Purchase::parse(document.as_bytes()) {
        check_host(&p.domain, host)?;
        let g = p.verify(&device_key(), time.try_into()?)?;
        let mut plan = Plan::new(g.tier, Some(g.paid_until))?;
        plan.lease_until = Some(g.until);
        plan.subject = Some(g.subject);
        return Ok(plan);
    }
    let file: Document = serde_json::from_str(document)?;
    ensure!(file.format == 1, "unsupported license format");
    let domain = file.domain.as_deref();
    let product = match domain {
        None => "minghub".to_owned(),
        Some(value) => {
            ensure!(
                value == "*"
                    || host
                        .is_some_and(|name| name.trim_end_matches('.').eq_ignore_ascii_case(value)),
                "host mismatch"
            );
            format!(
                "minghub.{}",
                URL_SAFE_NO_PAD.encode(&Sha256::digest(value.as_bytes())[..18])
            )
        }
    };
    let key = parse_master_key(include_str!("../minghub.pub"))?;
    let verifier = Verifier::with_public_keys(&[key], None);
    let version = (
        env!("CARGO_PKG_VERSION_MAJOR").parse()?,
        env!("CARGO_PKG_VERSION_MINOR").parse()?,
        env!("CARGO_PKG_VERSION_PATCH").parse()?,
    );
    let mut options = VerifyOptions::new(&product, version, time.try_into()?);
    options.clock_skew_secs = 0;
    let VerifyOutcome::Active(verified) = verifier.verify(&file.license, &options)? else {
        anyhow::bail!("inactive license");
    };
    let claims = verified.payload();
    ensure!(
        claims.class == Class::Standalone && claims.grace_secs == 0,
        "invalid class"
    );
    ensure!(
        (claims.tier == 1) == domain.is_none() && (domain != Some("*") || claims.tier == 3),
        "invalid binding"
    );
    let mut plan = Plan::new(claims.tier, claims.expires_at)?;
    let subject = claims.subject.trim();
    if !subject.is_empty() {
        plan.subject = Some(subject.to_owned());
    }
    Ok(plan)
}

pub async fn install(
    db: &impl ConnectionTrait,
    document: String,
    host: Option<&str>,
) -> Result<()> {
    let existing = record::Entity::find_by_id(1).one(db).await?;
    let watermark = now().max(existing.as_ref().map_or(0, |row| row.watermark));
    verify(&document, host, watermark)?;
    let row = record::ActiveModel {
        id: Set(1),
        document: Set(document),
        watermark: Set(watermark),
    };
    if existing.is_some() {
        row.update(db).await?;
    } else {
        row.insert(db).await?;
    }
    Ok(())
}

pub async fn plan(db: &impl ConnectionTrait, host: Option<&str>) -> Result<Plan> {
    let Some(row) = record::Entity::find_by_id(1).one(db).await? else {
        return Plan::new(1, None);
    };
    let time = now().max(row.watermark);
    if time - row.watermark >= 60 {
        record::Entity::update_many()
            .col_expr(
                record::Column::Watermark,
                sea_orm::sea_query::Expr::value(time),
            )
            .filter(record::Column::Watermark.lt(time))
            .exec(db)
            .await?;
    }
    Ok(verify(&row.document, host, time).unwrap_or(Plan {
        inactive: true,
        ..Plan::new(1, None)?
    }))
}

pub async fn seats(db: &impl ConnectionTrait) -> Result<Vec<String>> {
    let mut seats = device::Entity::find()
        .filter(device::Column::Status.eq("approved"))
        .select_only()
        .column(device::Column::Machine)
        .order_by_asc(device::Column::Machine)
        .distinct()
        .into_tuple::<String>()
        .all(db)
        .await?;
    seats.extend(
        wg_client::Entity::find()
            .filter(wg_client::Column::Paused.eq(false))
            .order_by_asc(wg_client::Column::Id)
            .select_only()
            .column(wg_client::Column::Id)
            .into_tuple::<String>()
            .all(db)
            .await?,
    );
    Ok(seats)
}

pub async fn reconcile(db: &DatabaseConnection, host: Option<&str>) -> Result<()> {
    let tx = db.begin().await?;
    if let Some(limit) = plan(&tx, host).await?.limit {
        let approved = seats(&tx).await?;
        if approved.len() > limit {
            wg_client::Entity::update_many()
                .col_expr(
                    wg_client::Column::Paused,
                    sea_orm::sea_query::Expr::value(true),
                )
                .filter(wg_client::Column::Id.is_not_in(approved.iter().take(limit).cloned()))
                .exec(&tx)
                .await?;
            device::Entity::update_many()
                .col_expr(
                    device::Column::Status,
                    sea_orm::sea_query::Expr::value("paused"),
                )
                .filter(device::Column::Status.eq("approved"))
                .filter(device::Column::Machine.is_not_in(approved.into_iter().take(limit)))
                .exec(&tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn monitor(hub: &crate::api::Hub) {
    let changed = tokio::sync::Notify::new();
    let watch = async {
        loop {
            let delay = match renew(&hub.db, hub.host.as_deref()).await {
                Ok(true) => {
                    changed.notify_one();
                    1
                }
                Ok(false) => 3,
                Err(_) => 60,
            };
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
        }
    };
    let enforce = async {
        loop {
            if let Err(error) = reconcile(&hub.db, hub.host.as_deref()).await {
                eprintln!("license reconciliation failed: {error}");
            }
            if let Err(error) = hub.sync_gateways().await {
                eprintln!("WireGuard reconciliation failed: {error}");
            }
            hub.clients
                .set_plan(plan(&hub.db, hub.host.as_deref()).await.ok())
                .await;
            tokio::select! {
                _ = changed.notified() => (),
                _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => (),
            }
        }
    };
    tokio::join!(watch, enforce);
}

pub async fn available(
    db: &impl ConnectionTrait,
    host: Option<&str>,
    machine: &str,
) -> Result<bool> {
    let Some(limit) = plan(db, host).await?.limit else {
        return Ok(true);
    };
    let approved = seats(db).await?;
    Ok(approved.len() < limit || approved.iter().any(|id| id == machine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    #[tokio::test]
    async fn device_limits_and_expiry_fallback() -> Result<()> {
        assert_eq!(Plan::new(2, Some(100))?.limit, Some(200));
        assert_eq!(Plan::new(3, None)?.limit, None);
        assert!(Plan::new(4, None).is_err());
        assert_eq!(Plan::new(2, Some(100))?.subject, None);
        let db = store::open("sqlite::memory:").await?;
        assert!(install(&db, "{}".into(), None).await.is_err());
        for index in 0..52 {
            device::ActiveModel {
                id: Set(index.to_string()),
                network: Set(index / 51),
                machine: Set(format!("machine-{:02}", index % 51)),
                hostname: Set(String::new()),
                note: Set(None),
                version: Set(String::new()),
                os: Set(String::new()),
                os_version: Set(String::new()),
                os_distribution: Set(String::new()),
                ip: Set(format!("10.77.1.{}", index + 2)),
                status: Set("approved".into()),
                deleted_revision: Set(None),
                seen: Set(0),
                created_at: Set(None),
                source_ip: Set(None),
                running: Set(false),
                failed: Set(false),
            }
            .insert(&db)
            .await?;
        }
        assert_eq!(seats(&db).await?.len(), 51);
        reconcile(&db, None).await?;
        assert_eq!(seats(&db).await?.len(), 50);
        assert!(!available(&db, None, "new-machine").await?);
        assert!(available(&db, None, "machine-00").await?);
        assert_eq!(
            device::Entity::find_by_id("50".to_owned())
                .one(&db)
                .await?
                .unwrap()
                .status,
            "paused"
        );
        Ok(())
    }
}
