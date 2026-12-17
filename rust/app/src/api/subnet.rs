use super::*;
use serde::Serialize;
use std::{collections::BTreeMap, net::Ipv4Addr};

#[derive(Deserialize)]
pub(super) struct PreviewInput {
    cidr: String,
    #[serde(default)]
    hosts: BTreeMap<String, u8>,
}

#[derive(Deserialize)]
pub(super) struct ApplyInput {
    #[serde(flatten)]
    input: PreviewInput,
    fingerprint: String,
}

#[derive(Serialize)]
struct Move {
    id: String,
    hostname: String,
    from: String,
    to: String,
    host: u8,
}

#[derive(Serialize)]
struct Rule {
    target: String,
    field: &'static str,
    from: String,
    to: String,
}

#[derive(Serialize)]
struct Problem {
    code: &'static str,
    detail: String,
}

#[derive(Serialize)]
struct Preview {
    from: String,
    to: String,
    external: bool,
    moves: Vec<Move>,
    rules: Vec<Rule>,
    problems: Vec<Problem>,
}

struct Plan {
    network: network::Model,
    subnet: String,
    devices: Vec<device::Model>,
    policies: Vec<(policy::Model, String)>,
    preview: Preview,
    fingerprint: String,
}

pub(super) fn prefix(cidr: &str) -> Option<String> {
    let ip = cidr.trim().strip_suffix("/24")?.parse::<Ipv4Addr>().ok()?;
    let [a, b, c, d] = ip.octets();
    (ip.is_private() && d == 0).then(|| format!("{a}.{b}.{c}"))
}

async fn administrator(hub: &Hub, headers: &HeaderMap) -> Result<account::Model, StatusCode> {
    let actor = hub.user(headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(actor)
}

async fn plan(
    tx: &DatabaseTransaction,
    actor: &account::Model,
    id: i32,
    input: &PreviewInput,
) -> Result<Plan, StatusCode> {
    let subnet = prefix(&input.cidr).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut problems = Vec::new();
    let mut problem = |code, detail| problems.push(Problem { code, detail });
    if net.subnet == subnet {
        problem("same", format!("{subnet}.0/24"));
    }
    if network::Entity::find()
        .filter(network::Column::Subnet.eq(&subnet))
        .filter(network::Column::Id.ne(id))
        .one(tx)
        .await
        .map_err(internal)?
        .is_some()
        || address_hold::reserved_subnets(tx, Some(id))
            .await
            .map_err(internal)?
            .contains(&subnet)
    {
        problem("subnet_in_use", format!("{subnet}.0/24"));
    }
    if store::portal::Entity::find_by_id(id)
        .one(tx)
        .await
        .map_err(internal)?
        .is_some()
        || !store::wireguard_ips(tx, id)
            .await
            .map_err(internal)?
            .is_empty()
    {
        problem("wireguard", String::new());
    }
    let devices = device::Entity::find()
        .filter(device::Column::Network.eq(id))
        .filter(device::Column::Status.ne("deleted"))
        .filter(device::Column::Ip.not_like("pending:%"))
        .order_by_asc(device::Column::Id)
        .all(tx)
        .await
        .map_err(internal)?;
    if input
        .hosts
        .keys()
        .any(|id| !devices.iter().any(|node| &node.id == id))
    {
        problem("unknown_device", String::new());
    }
    let held: HashMap<_, _> = address_hold::Entity::find()
        .filter(address_hold::Column::Network.eq(id))
        .filter(address_hold::Column::Ip.starts_with(format!("{subnet}.")))
        .all(tx)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|entry| (entry.ip, entry.node))
        .collect();
    let mut assignments = std::collections::HashSet::new();
    let mut moves = Vec::with_capacity(devices.len());
    for node in &devices {
        let host = match input.hosts.get(&node.id) {
            Some(host) => *host,
            None => node.ip.parse::<Ipv4Addr>().map_err(internal)?.octets()[3],
        };
        let to = format!("{subnet}.{host}");
        if !(2..=254).contains(&host) || held.get(&to).is_some_and(|owner| owner != &node.id) {
            problem("reserved", to.clone());
        } else if !assignments.insert(host) {
            problem("duplicate", to.clone());
        }
        moves.push(Move {
            id: node.id.clone(),
            hostname: node.hostname.clone(),
            from: node.ip.clone(),
            to,
            host,
        });
    }
    let mut migrated: HashMap<_, _> = moves
        .iter()
        .map(|row| (row.from.as_str(), row.to.as_str()))
        .collect();
    let (relay_from, relay_to) = (format!("{}.1", net.subnet), format!("{subnet}.1"));
    if net.embedded {
        migrated.insert(&relay_from, &relay_to);
    }
    let mut rules = Vec::new();
    let mut policies = Vec::new();
    for entry in policy::Entity::find()
        .filter(policy::Column::Network.eq(id))
        .order_by_asc(policy::Column::Target)
        .all(tx)
        .await
        .map_err(internal)?
    {
        let mut config: Value = serde_json::from_str(&entry.body).map_err(internal)?;
        let first_rule = rules.len();
        let mut translate = |field, address: &mut Value| {
            let Some(from) = address.as_str() else { return };
            if let Some(to) = migrated.get(from).filter(|to| **to != from) {
                rules.push(Rule {
                    target: entry.target.clone(),
                    field,
                    from: from.into(),
                    to: (*to).into(),
                });
                *address = json!(to);
            } else if from
                .strip_prefix(&net.subnet)
                .is_some_and(|suffix| suffix.starts_with('.'))
                && !migrated.contains_key(from)
            {
                problem("unmanaged_rule", format!("{} · {from}", entry.target));
            }
        };
        if let Some(exits) = config.get_mut("exit_nodes").and_then(Value::as_array_mut) {
            for ip in exits {
                translate("exit_nodes", ip);
            }
        }
        if let Some(forwards) = config
            .get_mut("port_forwards")
            .and_then(Value::as_array_mut)
        {
            for rule in forwards {
                for field in ["bind_ip", "dst_ip"] {
                    if let Some(address) = rule.get_mut(field) {
                        translate(field, address);
                    }
                }
            }
        }
        let decoded = serde_json::from_value(config.clone()).map_err(internal)?;
        if crate::policy::validate_gateway(&decoded, &subnet, entry.target != id.to_string())
            .is_err()
        {
            problem("route_overlap", entry.target.clone());
        }
        if rules.len() != first_rule {
            let body = serde_json::to_string(&config).map_err(internal)?;
            policies.push((entry, body));
        }
    }
    let preview = Preview {
        from: format!("{}.0/24", net.subnet),
        to: format!("{subnet}.0/24"),
        external: !net.embedded,
        moves,
        rules,
        problems,
    };
    let fingerprint = store::token_digest(
        &serde_json::to_string(&(id, net.revision, &preview)).map_err(internal)?,
    );
    Ok(Plan {
        network: net,
        subnet,
        devices,
        policies,
        preview,
        fingerprint,
    })
}

pub(super) async fn preview(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(input): Json<PreviewInput>,
) -> Reply {
    let actor = administrator(&hub, &headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let plan = plan(&tx, &actor, id, &input).await?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(
        json!({"preview": plan.preview, "fingerprint": plan.fingerprint}),
    ))
}

pub(super) async fn apply(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(input): Json<ApplyInput>,
) -> Reply {
    let actor = administrator(&hub, &headers).await?;
    // A dropped HTTP request must not interrupt a running relay replacement.
    tokio::spawn(migrate(hub, actor, id, input))
        .await
        .map_err(internal)?
}

async fn migrate(hub: Shared, actor: account::Model, id: i32, input: ApplyInput) -> Reply {
    let mut ingress = hub.ingress.lock().await;
    let tx = hub.db.begin().await.map_err(internal)?;
    let plan = plan(&tx, &actor, id, &input.input).await?;
    if plan.fingerprint != input.fingerprint || !plan.preview.problems.is_empty() {
        return Err(StatusCode::PRECONDITION_FAILED);
    }
    let previous = plan.network;
    for (node, change) in plan.devices.into_iter().zip(&plan.preview.moves) {
        if node.status == "approved" || node.running || node.failed {
            address_hold::remember(&tx, &node).await.map_err(internal)?;
        }
        let mut row = node.into_active_model();
        row.ip = Set(change.to.clone());
        row.update(&tx).await.map_err(internal)?;
    }
    for (entry, body) in plan.policies {
        save_policy_history(
            &tx,
            &actor,
            id,
            previous.revision,
            &entry.target,
            entry.body.clone(),
        )
        .await
        .map_err(internal)?;
        let mut row = entry.into_active_model();
        row.body = Set(body);
        row.update(&tx).await.map_err(internal)?;
    }
    let mut network = previous.clone().into_active_model();
    network.subnet = Set(plan.subnet);
    network.revision = Set(previous.revision + 1);
    let next = network.update(&tx).await.map_err(internal)?;
    store::log(
        &tx,
        &actor,
        format!(
            "修改虚拟网段：{} · {} → {}",
            next.name, plan.preview.from, plan.preview.to
        ),
    )
    .await
    .map_err(internal)?;
    if next.embedded {
        sites::commit_embedded_replacement(&hub, &mut ingress, tx, &previous, &next).await?;
    } else {
        tx.commit().await.map_err(internal)?;
    }
    Ok(Json(
        json!({"cidr": plan.preview.to, "revision": next.revision}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn subnet_migration_revalidates_and_preserves_device_identity() -> Result<()> {
        let db = store::open("sqlite::memory:").await?;
        let actor = account::ActiveModel {
            name: Set("owner".into()),
            role: Set("owner".into()),
            workspace: Set("lab".into()),
            password: Set("fixture".into()),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        account::ActiveModel {
            name: Set("admin".into()),
            role: Set("admin".into()),
            workspace: Set("system".into()),
            password: Set("fixture".into()),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
        let net = network::ActiveModel {
            workspace: Set(actor.workspace.clone()),
            name: Set("migration".into()),
            mesh: Set("mesh".into()),
            token: Set("dek_fixture".into()),
            secret: Set("fixture".into()),
            subnet: Set("10.20.0".into()),
            peer: Set("tcp://127.0.0.1:11010".into()),
            embedded: Set(false),
            ip_mode: Set("ipv4".into()),
            no_tun: Set(true),
            disable_p2p: Set(false),
            revision: Set(1),
            ..Default::default()
        }
        .insert(&db)
        .await?;
        let enroll = async |name: &str| {
            let request = crate::wire::HeartbeatRequest {
                machine_id: Some(Uuid::new_v4().into()),
                hostname: name.into(),
                user_token: net.token.clone(),
                ..Default::default()
            };
            store::heartbeat(&db, &request, None)
                .await
                .map(|(_, device)| device)
        };
        let approve = async |device: device::Model| {
            let tx = db.begin().await?;
            let mut row = device.into_active_model();
            row.ip = Set(store::allocate_ip(&tx, &net).await?.unwrap());
            row.status = Set("approved".into());
            row.note = Set(Some("retained".into()));
            let approved = row.update(&tx).await?;
            tx.commit().await?;
            Ok::<_, anyhow::Error>(approved)
        };
        let first = approve(enroll("first").await?).await?;
        let second = approve(enroll("second").await?).await?;
        policy::ActiveModel {
            target: Set(second.id.clone()),
            network: Set(net.id),
            body: Set(json!({"exit_nodes": [first.ip]}).to_string()),
        }
        .insert(&db)
        .await?;
        policy::ActiveModel {
            target: Set(first.id.clone()),
            network: Set(net.id),
            body: Set(json!({"proxy_cidrs": ["10.40.0.0/24"]}).to_string()),
        }
        .insert(&db)
        .await?;

        let plan_for = async |input: &PreviewInput| {
            let tx = db.begin().await?;
            let planned = plan(&tx, &actor, net.id, input)
                .await
                .map_err(|error| anyhow::anyhow!(error))?;
            tx.commit().await?;
            Ok::<_, anyhow::Error>(planned)
        };
        let mut input = PreviewInput {
            cidr: "10.40.0.0/24".into(),
            hosts: BTreeMap::new(),
        };
        assert!(
            plan_for(&input)
                .await?
                .preview
                .problems
                .iter()
                .any(|problem| problem.code == "route_overlap")
        );
        input.cidr = "10.30.0.0/24".into();
        input.hosts.insert(second.id.clone(), 2);
        assert!(
            plan_for(&input)
                .await?
                .preview
                .problems
                .iter()
                .any(|problem| problem.code == "duplicate")
        );
        input.hosts.insert(second.id.clone(), 42);
        let staged = plan_for(&input).await?;
        assert!(staged.preview.problems.is_empty());
        assert_eq!(staged.preview.rules[0].to, "10.30.0.2");
        let mut arrival = enroll("new arrival").await?.into_active_model();
        arrival.ip = Set("10.20.0.4".into());
        arrival.update(&db).await?;
        assert_eq!(
            migrate(
                hub.clone(),
                actor.clone(),
                net.id,
                ApplyInput {
                    input: PreviewInput {
                        cidr: input.cidr.clone(),
                        hosts: input.hosts.clone()
                    },
                    fingerprint: staged.fingerprint,
                }
            )
            .await
            .unwrap_err(),
            StatusCode::PRECONDITION_FAILED
        );
        let staged = plan_for(&input).await?;
        let _ = migrate(
            hub,
            actor,
            net.id,
            ApplyInput {
                input,
                fingerprint: staged.fingerprint,
            },
        )
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
        let first_after = device::Entity::find_by_id(&first.id)
            .one(&db)
            .await?
            .unwrap();
        let second_after = device::Entity::find_by_id(&second.id)
            .one(&db)
            .await?
            .unwrap();
        assert_eq!(first_after.ip, "10.30.0.2");
        assert_eq!(second_after.ip, "10.30.0.42");
        assert_eq!(second_after.status, "approved");
        assert_eq!(second_after.machine, second.machine);
        assert_eq!(second_after.note.as_deref(), Some("retained"));
        let rule = policy::Entity::find_by_id(second.id)
            .one(&db)
            .await?
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&rule.body)?["exit_nodes"],
            json!(["10.30.0.2"])
        );
        assert!(
            address_hold::reserved_subnets(&db, None)
                .await?
                .contains("10.20.0")
        );
        let updated = network::Entity::find_by_id(net.id).one(&db).await?.unwrap();
        assert_eq!(updated.token, net.token);
        assert_eq!(updated.secret, net.secret);
        assert_eq!(updated.revision, net.revision + 1);
        address_hold::confirm(&db, &updated, &first_after).await?;
        address_hold::confirm(&db, &updated, &second_after).await?;
        assert!(
            !address_hold::reserved_subnets(&db, None)
                .await?
                .contains("10.20.0")
        );
        Ok(())
    }
}
