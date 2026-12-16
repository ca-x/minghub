use super::*;

#[derive(Deserialize)]
pub(super) struct Rejection {
    ids: Vec<Uuid>,
}

pub(super) async fn reject(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(input): Json<Rejection>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    if input.ids.len() > 10_000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tx = hub.db.begin().await.map_err(internal)?;
    let network = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut removed = 0;
    let mut retained = 0;
    for batch in input.ids.chunks(400) {
        let pending = device::Entity::find()
            .filter(device::Column::Network.eq(id))
            .filter(device::Column::Status.eq("pending"))
            .filter(device::Column::Id.is_in(batch.iter().map(Uuid::to_string)))
            .all(&tx)
            .await
            .map_err(internal)?;
        let mut expired = Vec::new();
        for node in pending {
            if store::unassigned(&node.ip) {
                expired.push(node.id);
            } else {
                let mut node = node.into_active_model();
                node.status = Set("revoked".into());
                node.update(&tx).await.map_err(internal)?;
                retained += 1;
            }
        }
        removed += store::remove_pending_unassigned(&tx, expired)
            .await
            .map_err(internal)?;
    }
    if removed + retained > 0 {
        store::log(
            &tx,
            &actor,
            format!(
                "批量拒绝待审批设备：{} · {} 台",
                network.name,
                removed + retained
            ),
        )
        .await
        .map_err(internal)?;
    }
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({"rejected":removed + retained})))
}
