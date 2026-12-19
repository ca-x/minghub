use super::{Authentication, BaseController, Remote, Session, error};
use crate::store::now;
use ming_proto::metrics::v1::HostSnapshot;
use ming_proto::v1::*;
use prost::Message;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use tokio::sync::MutexGuard;

#[derive(Default)]
pub(super) struct History(HashMap<String, Samples>);

#[derive(Default)]
struct Samples {
    latest: Value,
    trend: VecDeque<(i64, Value)>,
    last: i64,
}

impl History {
    pub(super) fn prune(&mut self) {
        let cutoff = now() - 3600;
        self.0.retain(|_, series| {
            series.trend.retain(|(time, _)| *time >= cutoff);
            series.last >= cutoff
        });
    }

    fn record(&mut self, id: &str, snapshot: HostSnapshot) -> error::Result<()> {
        let details = if let Some(details) = snapshot.details {
            if details.cpu_model.len() > 512
                || details.local_addresses.len() > 8
                || details
                    .local_addresses
                    .iter()
                    .any(|ip| ip.parse::<std::net::IpAddr>().is_err())
            {
                return Err(invalid());
            }
            Some(
                json!({"cpu":details.cpu_model,"cores":details.logical_cpus,"memory":details.memory_bytes,"disk":details.system_volume_bytes,"addresses":details.local_addresses}),
            )
        } else {
            None
        };
        let time = now();
        let load = if let Some(load) = snapshot.load {
            if [
                load.cpu_percent,
                load.memory_percent,
                load.system_volume_percent,
            ]
            .into_iter()
            .flatten()
            .any(|percent| !(0.0..=100.0).contains(&percent))
            {
                return Err(invalid());
            }
            Some(
                json!({"cpu":load.cpu_percent,"memory":load.memory_percent,"disk":load.system_volume_percent,"down":load.receive_bytes_per_second,"up":load.transmit_bytes_per_second,"rx":load.received_bytes,"tx":load.transmitted_bytes,"overlayRx":load.overlay_received_bytes,"overlayTx":load.overlay_transmitted_bytes}),
            )
        } else {
            None
        };
        if details.is_none() && load.is_none() {
            self.0.remove(id);
            return Ok(());
        }
        let series = self.0.entry(id.to_owned()).or_default();
        if let Some(values) = &load {
            if series
                .trend
                .back()
                .is_some_and(|(stamp, _)| time - stamp < 15)
            {
                series.trend.pop_back();
            }
            series.trend.push_back((time, values.clone()));
            while series.trend.len() > 241 {
                series.trend.pop_front();
            }
        } else {
            series.trend.clear();
        }
        series.latest = json!({"time":time,"details":details,"load":load});
        series.last = time;
        Ok(())
    }
}

impl super::Clients {
    pub(crate) async fn connections(&self) -> HashMap<String, i64> {
        self.sessions
            .lock()
            .await
            .iter()
            .filter_map(|(id, weak)| {
                let session = weak.upgrade()?;
                let remote = session.try_lock().ok()?;
                Some((id.clone(), remote.connected_since))
            })
            .collect()
    }

    pub(crate) async fn metrics_overview(
        &self,
        devices: &[crate::store::device::Model],
    ) -> HashMap<String, Value> {
        let history = self.metrics.lock().await;
        devices
            .iter()
            .filter(|node| node.status == "approved")
            .filter_map(|node| {
                let series = history.0.get(&node.id)?;
                Some((node.id.clone(), series.latest.clone()))
            })
            .collect()
    }

    pub(crate) async fn metrics_history(&self, id: &str) -> Value {
        let history = self.metrics.lock().await;
        let cutoff = now() - 3600;
        let samples = history
            .0
            .get(id)
            .into_iter()
            .flat_map(|series| &series.trend)
            .filter(|(time, _)| *time >= cutoff)
            .collect::<Vec<_>>();
        json!(samples)
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) capabilities: Vec<String>,
    pub(super) approved: bool,
    metrics: bool,
    pub(super) negotiated: bool,
    last: Option<ReportRequest>,
}

fn invalid() -> error::Error {
    error::Error::MalformatRpcPacket("invalid Ming session or request".into())
}

fn new_report(previous: Option<&ReportRequest>, request: &ReportRequest) -> error::Result<bool> {
    if request.encoded_len() > 65536 || request.items.len() > 64 || request.sequence == 0 {
        return Err(invalid());
    }
    if previous == Some(request) {
        return Ok(false);
    }
    if previous.map_or(0, |last| last.sequence).checked_add(1) != Some(request.sequence) {
        return Err(invalid());
    }
    Ok(true)
}

impl Session {
    async fn ming_remote(&self, hello: bool) -> error::Result<MutexGuard<'_, Remote>> {
        let remote = self.remote.lock().await;
        if !self.secure
            || *self.auth.borrow() != Authentication::Accepted
            || (!hello && !remote.ming.negotiated)
        {
            return Err(invalid());
        }
        let id = remote.device_id.as_ref().ok_or_else(invalid)?;
        if !self
            .clients
            .sessions
            .lock()
            .await
            .get(id)
            .is_some_and(|entry| entry.as_ptr() == std::sync::Arc::as_ptr(&self.remote))
        {
            return Err(invalid());
        }
        Ok(remote)
    }
}

#[async_trait::async_trait]
impl MingControlService for Session {
    type Controller = BaseController;

    async fn hello(
        &self,
        _: BaseController,
        request: HelloRequest,
    ) -> error::Result<HelloResponse> {
        let mut remote = self.ming_remote(true).await?;
        if !request.versions.contains(&1) || request.capability_version == 0 {
            return Ok(HelloResponse::default());
        }
        if request.encoded_len() > 16384 || remote.ming.negotiated {
            return Err(invalid());
        }
        let device_id = remote.device_id.clone().ok_or_else(invalid)?;
        remote.ming.negotiated = true;
        remote.ming.capabilities = ming_proto::CAPABILITIES
            .iter()
            .filter(|name| request.capabilities.iter().any(|item| item == **name))
            .map(|name| name.to_string())
            .collect();
        remote.ming.metrics = request
            .offered_types
            .iter()
            .any(|name| name == ming_proto::HOST_SNAPSHOT);
        Ok(HelloResponse {
            accepted_report_types: if remote.ming.metrics {
                vec![ming_proto::HOST_SNAPSHOT.into()]
            } else {
                vec![]
            },
            version: 1,
            selected_capability_version: 1,
            server_version: env!("CARGO_PKG_VERSION").into(),
            policy_revision: 1,
            bindings: vec![SessionBinding {
                instance_ids: vec![device_id.clone()],
                device_id,
            }],
            enabled_capabilities: remote.ming.capabilities.clone(),
            ..Default::default()
        })
    }

    async fn get_policy(
        &self,
        _: BaseController,
        request: GetPolicyRequest,
    ) -> error::Result<GetPolicyResponse> {
        let _remote = self.ming_remote(false).await?;
        let unchanged = request.known_revision == 1;
        Ok(GetPolicyResponse {
            unchanged,
            bundle: (!unchanged).then(|| PolicyBundle {
                revision: 1,
                ..Default::default()
            }),
        })
    }

    async fn report(
        &self,
        _: BaseController,
        request: ReportRequest,
    ) -> error::Result<ReportResponse> {
        let mut remote = self.ming_remote(false).await?;
        let sequence = request.sequence;
        if new_report(remote.ming.last.as_ref(), &request)? {
            let mut snapshot = None;
            for item in &request.items {
                if item.type_url == format!("/{}", ming_proto::HOST_SNAPSHOT)
                    || item.type_url == format!("type.googleapis.com/{}", ming_proto::HOST_SNAPSHOT)
                {
                    if !remote.ming.metrics || snapshot.is_some() || item.value.len() > 4096 {
                        return Err(invalid());
                    }
                    snapshot = Some(item.to_msg::<HostSnapshot>().map_err(|_| invalid())?);
                }
            }
            if let Some(snapshot) = snapshot {
                if !remote.ming.approved {
                    return Err(invalid());
                }
                let id = remote.device_id.as_deref().ok_or_else(invalid)?;
                let sessions = self.clients.sessions.lock().await;
                if !sessions
                    .get(id)
                    .is_some_and(|entry| entry.as_ptr() == std::sync::Arc::as_ptr(&self.remote))
                {
                    return Err(invalid());
                }
                self.clients.metrics.lock().await.record(id, snapshot)?;
            }
            remote.ming.last = Some(request);
        }
        Ok(ReportResponse {
            accepted_sequence: sequence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_after_lost_ack_and_out_of_order_delivery() {
        let first = ReportRequest {
            sequence: 1,
            ..Default::default()
        };
        assert!(new_report(None, &first).unwrap());
        assert!(!new_report(Some(&first), &first).unwrap());
        let mut next = first.clone();
        next.health = Some(HealthSnapshot::default());
        assert!(new_report(Some(&first), &next).is_err());
        next.sequence = 3;
        assert!(new_report(Some(&first), &next).is_err());
        next.sequence = 2;
        assert!(new_report(Some(&first), &next).unwrap());
        assert!(new_report(Some(&next), &first).is_err());
        next.items = vec![ming_proto::Any::default(); 65];
        assert!(new_report(Some(&first), &next).is_err());
    }

    #[test]
    fn metrics_reject_invalid_percentages_and_expire() {
        let mut history = History::default();
        let mut sample = HostSnapshot {
            load: Some(Default::default()),
            details: None,
        };
        history.record("device", sample.clone()).unwrap();
        sample.load.as_mut().unwrap().cpu_percent = Some(f64::NAN);
        assert!(history.record("device", sample).is_err());
        assert_eq!(history.0["device"].trend.len(), 1);
        history.0.get_mut("device").unwrap().last = now() - 3601;
        history.prune();
        assert!(history.0.is_empty());
    }
}
