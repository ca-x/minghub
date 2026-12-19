use super::{Reporting, SessionBinding};
use ming_proto::{
    Any,
    metrics::v1::{HostDetails, HostLoad, HostSnapshot},
};
use std::{sync::Weak, time::Instant};
use sysinfo::{Disks, Networks, System};

fn sample(selected: Reporting) -> HostSnapshot {
    if !selected.load && !selected.details {
        return HostSnapshot::default();
    }
    let mut system = System::new();
    system.refresh_cpu_all();
    let mut networks = Networks::new_with_refreshed_list();
    let started = Instant::now();
    system.refresh_memory();
    let disks = Disks::new_with_refreshed_list();
    let root = std::env::current_exe().ok();
    let volume = disks
        .iter()
        .filter(|disk| {
            root.as_ref()
                .is_some_and(|path| path.starts_with(disk.mount_point()))
                && disk.total_space() > 0
        })
        .max_by_key(|disk| disk.mount_point().as_os_str().len());
    let details = selected.details.then(|| HostDetails {
        cpu_model: system
            .cpus()
            .first()
            .map_or(String::new(), |cpu| cpu.brand().chars().take(120).collect()),
        logical_cpus: (!system.cpus().is_empty()).then_some(system.cpus().len() as u32),
        memory_bytes: (system.total_memory() > 0).then_some(system.total_memory()),
        system_volume_bytes: volume.map(|disk| disk.total_space()),
        local_addresses: networks
            .values()
            .flat_map(|network| network.ip_networks())
            .map(|ip| ip.addr)
            .filter(|addr| !addr.is_loopback() && !addr.is_unspecified() && !addr.is_multicast())
            .take(8)
            .map(|addr| addr.to_string())
            .collect(),
    });
    let load = selected.load.then(|| {
        std::thread::sleep(
            sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(std::time::Duration::from_millis(500)),
        );
        system.refresh_cpu_usage();
        networks.refresh(true);
        let seconds = started.elapsed().as_secs_f64();
        let total = |read: fn(&sysinfo::NetworkData) -> u64| {
            (!networks.is_empty())
                .then(|| networks.values().map(read).fold(0u64, u64::saturating_add))
        };
        let rate = |bytes: u64| (bytes as f64 / seconds) as u64;
        HostLoad {
            cpu_percent: (!system.cpus().is_empty())
                .then(|| f64::from(system.global_cpu_usage()).clamp(0., 100.)),
            memory_percent: (system.total_memory() > 0)
                .then(|| 100. * system.used_memory() as f64 / system.total_memory() as f64),
            system_volume_percent: volume.map(|disk| {
                100. * disk.total_space().saturating_sub(disk.available_space()) as f64
                    / disk.total_space() as f64
            }),
            received_bytes: total(sysinfo::NetworkData::total_received),
            transmitted_bytes: total(sysinfo::NetworkData::total_transmitted),
            receive_bytes_per_second: total(sysinfo::NetworkData::received).map(rate),
            transmit_bytes_per_second: total(sysinfo::NetworkData::transmitted).map(rate),
            ..Default::default()
        }
    });
    HostSnapshot { details, load }
}

pub(super) async fn collect(
    selected: Reporting,
    manager: &Weak<super::super::NativeInstanceManager>,
    bindings: &[SessionBinding],
) -> anyhow::Result<Any> {
    let mut snapshot = tokio::task::spawn_blocking(move || sample(selected)).await?;
    if let Some(load) = &mut snapshot.load
        && let [binding] = bindings
        && let Some(manager) = manager.upgrade()
        && let Ok(infos) = manager.collect_network_infos().await
    {
        for (id, info) in infos {
            if id.to_string() != binding.device_id || !info.running {
                continue;
            }
            let mut rx = 0u64;
            let mut tx = 0u64;
            for stats in info
                .peers
                .iter()
                .flat_map(|peer| &peer.conns)
                .filter(|conn| !conn.is_closed)
                .filter_map(|conn| conn.stats.as_ref())
            {
                rx = rx.saturating_add(stats.rx_bytes);
                tx = tx.saturating_add(stats.tx_bytes);
            }
            load.overlay_received_bytes = Some(rx);
            load.overlay_transmitted_bytes = Some(tx);
        }
    }
    Ok(Any::from_msg(&snapshot)?)
}
