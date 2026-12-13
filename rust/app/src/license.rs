use crate::store::{device, now};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QuerySelect, Set,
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

#[derive(Clone, Copy, Serialize, Debug)]
pub struct Plan {
    tier: u8,
    pub limit: Option<usize>,
    expires_at: Option<u64>,
    inactive: bool,
}

impl Plan {
    fn new(tier: u8, expires_at: Option<u64>) -> Result<Self> {
        let limit = match tier {
            1 => Some(50),
            2 => Some(200),
            3 => None,
            _ => anyhow::bail!("unknown tier"),
        };
        Ok(Self {
            tier,
            limit,
            expires_at,
            inactive: false,
        })
    }
}

fn verify(document: &str, host: Option<&str>, time: i64) -> Result<Plan> {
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
    let mut options = VerifyOptions::new(&product, (0, 2, 0), time.try_into()?);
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
    Plan::new(claims.tier, claims.expires_at)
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
    if time > row.watermark {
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
    Ok(device::Entity::find()
        .filter(device::Column::Status.eq("approved"))
        .select_only()
        .column(device::Column::Machine)
        .distinct()
        .into_tuple::<String>()
        .all(db)
        .await?)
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
