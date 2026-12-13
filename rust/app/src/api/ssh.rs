use super::*;
use crate::store::service_tunnel as tunnel;
use russh::keys::ssh_key::{self, Algorithm, PrivateKey, PublicKey, certificate::Builder};
use std::{fs, path::PathBuf};
use zeroize::Zeroizing;

pub(super) mod terminal;

pub(super) struct Authority {
    key: PrivateKey,
    grants: PathBuf,
    slots: Semaphore,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    workspace: String,
    account: String,
    destination: Uuid,
    login: String,
    #[serde(default)]
    public_key: String,
    expires: u64,
    web: Option<terminal::Policy>,
}

impl Authority {
    pub(super) fn load() -> Result<Option<Self>> {
        let Some(directory) = std::env::var_os("MINGHUB_SSH_CA_DIR") else {
            return Ok(None);
        };
        let directory = PathBuf::from(directory);
        ensure!(
            directory.is_absolute(),
            "MINGHUB_SSH_CA_DIR must be absolute"
        );
        let path = directory.join("ca");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                fs::metadata(&path)?.permissions().mode() & 0o077 == 0,
                "SSH CA key must be private (0600)"
            );
        }
        let bytes = Zeroizing::new(fs::read(path)?);
        let key =
            PrivateKey::from_openssh(&bytes).map_err(|_| anyhow::anyhow!("invalid SSH CA key"))?;
        ensure!(
            key.algorithm() == Algorithm::Ed25519 && !key.is_encrypted(),
            "expected an unencrypted Ed25519 signing key"
        );
        let grants = directory.join("grants.json");
        serde_json::from_slice::<Vec<Grant>>(&fs::read(&grants)?)?;
        Ok(Some(Self {
            key,
            grants,
            slots: Semaphore::new(2),
        }))
    }
}

fn sign(key: &PrivateKey, grant: &Grant, time: u64) -> Result<(String, u64, u64), StatusCode> {
    let expiry = grant.expires.min(time + 300);
    if expiry <= time
        || grant.login.eq_ignore_ascii_case("root")
        || !settings::valid_name(&grant.login)
        || grant.login.starts_with('-')
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let public = PublicKey::from_openssh(&grant.public_key).map_err(|_| StatusCode::FORBIDDEN)?;
    if public.algorithm() != Algorithm::Ed25519 || public.key_data() == key.public_key().key_data()
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let serial = getrandom::u64().map_err(internal)?;
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(internal)?;
    let mut builder =
        Builder::new(nonce.to_vec(), public.key_data().clone(), time, expiry).map_err(internal)?;
    builder
        .serial(serial)
        .map_err(internal)?
        .key_id(format!("minghub:{}:{serial}", grant.account))
        .map_err(internal)?
        .valid_principal(format!("minghub:{}:{}", grant.destination, grant.login))
        .map_err(internal)?
        .extension("permit-pty", "")
        .map_err(internal)?;
    let cert = builder
        .sign(key)
        .map_err(internal)?
        .to_openssh()
        .map_err(internal)?;
    Ok((cert, expiry, serial))
}

#[derive(Deserialize)]
pub(super) struct Request {
    revision: i32,
}

pub(super) async fn issue(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(request): Json<Request>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let authority = hub.ssh.as_ref().ok_or(StatusCode::FORBIDDEN)?;
    let _permit = authority
        .slots
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let grants: Vec<Grant> =
        serde_json::from_slice(&tokio::fs::read(&authority.grants).await.map_err(internal)?)
            .map_err(internal)?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let row = tunnel::Entity::find_by_id(id)
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    services::owned(&tx, &actor.workspace, row.network).await?;
    if !row.enabled || row.proto != "tcp" || row.revision != request.revision {
        return Err(StatusCode::CONFLICT);
    }
    let login = row.ssh_user.ok_or(StatusCode::FORBIDDEN)?;
    let destination = Uuid::parse_str(&row.destination).map_err(internal)?;
    let endpoints = device::Entity::find()
        .filter(device::Column::Network.eq(row.network))
        .filter(device::Column::Id.is_in([row.source, row.destination]))
        .filter(device::Column::Status.eq("approved"))
        .all(&tx)
        .await
        .map_err(internal)?;
    if endpoints.len() != 2 {
        return Err(StatusCode::FORBIDDEN);
    }
    let time = now() as u64;
    let grant = grants
        .iter()
        .find(|grant| {
            grant.workspace == actor.workspace
                && grant.account == actor.name
                && grant.destination == destination
                && grant.login == login
                && !grant.public_key.is_empty()
                && grant.expires > time
        })
        .ok_or(StatusCode::FORBIDDEN)?;
    let (certificate, expires, serial) = sign(&authority.key, grant, time)?;
    store::log(
        &tx,
        &actor,
        format!("签发 SSH 证书：{login}@{destination} #{serial}"),
    )
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({"certificate":certificate,"expires":expires})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssh_key::{Certificate, HashAlg, private::Ed25519Keypair};

    #[test]
    fn certificate_is_scoped_and_expires() {
        let ca = PrivateKey::from(Ed25519Keypair::from_seed(&[1; 32]));
        let user = PrivateKey::from(Ed25519Keypair::from_seed(&[2; 32]));
        let mut grant = Grant {
            workspace: "home".into(),
            account: "alice".into(),
            destination: Uuid::new_v4(),
            login: "ops".into(),
            public_key: user.public_key().to_openssh().unwrap(),
            expires: 2000,
            web: None,
        };
        let (text, expiry, serial) = sign(&ca, &grant, 1000).unwrap();
        let cert = Certificate::from_openssh(&text).unwrap();
        let fingerprint = ca.public_key().fingerprint(HashAlg::Sha256);
        cert.validate_at(1000, [&fingerprint]).unwrap();
        assert!(cert.validate_at(1300, [&fingerprint]).is_err());
        assert_eq!(cert.serial(), serial);
        assert_eq!(cert.public_key(), user.public_key().key_data());
        assert_eq!(
            cert.valid_principals(),
            [format!("minghub:{}:ops", grant.destination)]
        );
        assert_eq!(cert.extensions().len(), 1);
        assert!(cert.extensions().contains_key("permit-pty"));
        assert_eq!(expiry, 1300);
        assert_eq!(sign(&ca, &grant, 1999).unwrap().1, 2000);
        assert_eq!(sign(&ca, &grant, 2000).unwrap_err(), StatusCode::FORBIDDEN);
        grant.login = "root".into();
        assert_eq!(sign(&ca, &grant, 1000).unwrap_err(), StatusCode::FORBIDDEN);
    }
}
