use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub fn limit(name: &str, default: usize, max: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value| (1..=max).contains(value))
        .unwrap_or(default)
}

pub struct Limits {
    pub pending_network: usize,
    pub pending_ip: usize,
    pub pending_age: i64,
    pub connections: usize,
    pub connections_ip: usize,
    pub heartbeat_timeout: Duration,
    pub new_ip: usize,
    pub new_key: usize,
    pub buckets: usize,
    pub pro_per_key: usize,
    pub pro_age: i64,
    pub challenges: usize,
    pub challenges_ip: usize,
}

pub static LIMITS: LazyLock<Limits> = LazyLock::new(|| Limits {
    pending_network: limit("MINGHUB_PENDING_PER_NETWORK", 20, 10_000),
    pending_ip: limit("MINGHUB_PENDING_PER_IP", 5, 10_000),
    pending_age: limit("MINGHUB_PENDING_TTL_SECONDS", 86_400, 31_536_000) as i64,
    connections: limit("MINGHUB_CONTROL_MAX_CONNECTIONS", 512, 16_384),
    connections_ip: limit("MINGHUB_CONTROL_CONNECTIONS_PER_IP", 20, 16_384),
    heartbeat_timeout: Duration::from_secs(
        limit("MINGHUB_CONTROL_FIRST_HEARTBEAT_SECONDS", 15, 120) as u64,
    ),
    new_ip: limit("MINGHUB_REGISTRATIONS_PER_IP_MINUTE", 5, 10_000),
    new_key: limit("MINGHUB_REGISTRATIONS_PER_KEY_MINUTE", 20, 10_000),
    buckets: limit("MINGHUB_REGISTRATION_BUCKETS", 8192, 131_072),
    pro_per_key: limit("MINGHUB_PRO_REGISTRATIONS_PER_KEY", 100, 100_000),
    pro_age: limit("MINGHUB_PRO_UNATTACHED_TTL_SECONDS", 2_592_000, 31_536_000) as i64,
    challenges: limit("MINGHUB_AUTH_MAX_CHALLENGES", 256, 16_384),
    challenges_ip: limit("MINGHUB_AUTH_CHALLENGES_PER_IP", 5, 16_384),
});

#[derive(Eq, Hash, PartialEq)]
enum Bucket {
    Source(IpAddr),
    Key(String),
}

struct Window {
    expires: Instant,
    count: usize,
}

#[derive(Default)]
pub struct Registrations(Mutex<HashMap<Bucket, Window>>);

impl Registrations {
    pub fn admit(&self, source: IpAddr, digest: String, now: Instant) -> bool {
        let mut windows = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        windows.retain(|_, window| window.expires > now);
        let limits = [
            (Bucket::Source(source), LIMITS.new_ip),
            (Bucket::Key(digest), LIMITS.new_key),
        ];
        let missing = limits
            .iter()
            .filter(|(key, _)| !windows.contains_key(key))
            .count();
        if windows.len() + missing > LIMITS.buckets
            || limits
                .iter()
                .any(|(key, max)| windows.get(key).is_some_and(|w| w.count >= *max))
        {
            return false;
        }
        for (key, _) in limits {
            windows
                .entry(key)
                .or_insert_with(|| Window {
                    expires: now + Duration::from_secs(60),
                    count: 0,
                })
                .count += 1;
        }
        true
    }
}
