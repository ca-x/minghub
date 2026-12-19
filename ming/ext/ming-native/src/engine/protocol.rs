use easytier_core::{
    management::InstanceMutationHooks,
    rpc::{RpcController, client::Client},
};
use ming_proto::v1::*;
use std::{future::Future, pin::Pin};
use tokio::sync::watch;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod sample;

#[derive(Clone, Copy, Default, serde::Serialize)]
pub(super) struct Reporting {
    pub details: bool,
    pub load: bool,
}

pub(super) struct Hooks {
    pub sender: watch::Sender<&'static str>,
    pub options: watch::Receiver<Reporting>,
    pub manager: std::sync::Weak<super::NativeInstanceManager>,
}

impl InstanceMutationHooks for Hooks {
    fn session_task(&self, client: &Client) -> Option<Pin<Box<dyn Future<Output = ()> + Send>>> {
        let service = client.scoped_client::<MingControlServiceClientFactory<RpcController>>(
            1,
            1,
            ming_proto::DOMAIN.into(),
        );
        let status = self.sender.clone();
        let mut options = self.options.clone();
        let manager = self.manager.clone();
        status.send_replace("pending");
        Some(Box::pin(async move {
            let hello = HelloRequest {
                versions: vec![1],
                offered_types: if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
                    vec![ming_proto::HOST_SNAPSHOT.into()]
                } else {
                    Vec::new()
                },
                capability_version: 1,
                client_kind: if cfg!(feature = "gui") {
                    ClientKind::Ming
                } else {
                    ClientKind::MingCli
                } as i32,
                client_version: env!("CARGO_PKG_VERSION").into(),
                platform: match std::env::consts::OS {
                    "linux" => Platform::Linux,
                    "windows" => Platform::Windows,
                    "macos" => Platform::Macos,
                    "android" => Platform::Android,
                    "ios" => Platform::Ios,
                    _ => Platform::Unspecified,
                } as i32,
                capabilities: ming_proto::CAPABILITIES
                    .iter()
                    .filter(|name| {
                        **name != "transport.faketcp"
                            || super::client_version().ends_with(",faketcp")
                    })
                    .map(|name| name.to_string())
                    .collect(),
                ..Default::default()
            };
            let Ok(reply) = service.hello(RpcController::default(), hello).await else {
                status.send_replace("legacy");
                return;
            };
            if reply.version != 1 || reply.selected_capability_version != 1 {
                status.send_replace("legacy");
                return;
            }
            status.send_replace("negotiated");
            let Ok(policy) = service
                .get_policy(RpcController::default(), GetPolicyRequest::default())
                .await
            else {
                return;
            };
            let Some(bundle) = policy.bundle else { return };
            if policy.unchanged || bundle.revision == 0 || !bundle.entries.is_empty() {
                return;
            }
            let mut sequence = 1;
            let mut items = Vec::new();
            loop {
                let report = ReportRequest {
                    sequence,
                    items,
                    ..Default::default()
                };
                let mut sent = false;
                for _ in 0..2 {
                    if let Ok(response) = service
                        .report(RpcController::default(), report.clone())
                        .await
                        && response.accepted_sequence == sequence
                    {
                        sent = true;
                        break;
                    }
                }
                if !sent {
                    status.send_replace("unavailable");
                    return;
                }
                status.send_replace("ming-v1");
                if !reply
                    .accepted_report_types
                    .iter()
                    .any(|name| name == ming_proto::HOST_SNAPSHOT)
                {
                    return;
                }
                if sequence != 1 || !options.borrow().details && !options.borrow().load {
                    tokio::select! {
                        changed = options.changed() => if changed.is_err() { return; },
                        _ = tokio::time::sleep(std::time::Duration::from_secs(15)), if options.borrow().details || options.borrow().load => {}
                    }
                }
                let selected = *options.borrow_and_update();
                #[cfg(any(target_os = "linux", target_os = "macos", windows))]
                {
                    let Ok(snapshot) = sample::collect(selected, &manager, &reply.bindings).await
                    else {
                        return;
                    };
                    if options.has_changed().unwrap_or(true) {
                        items = Vec::new();
                    } else {
                        items = vec![snapshot];
                    }
                }
                #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
                {
                    let _ = (manager, selected);
                    return;
                }
                sequence += 1;
            }
        }))
    }
}
