pub use easytier_proto as proto;
pub use minghub::ming::*;
pub use prost_types::Any;

pub const DOMAIN: &str = "minghub.ming.v1";
pub const HOST_SNAPSHOT: &str = "minghub.ming.metrics.v1.HostSnapshot";
pub const CAPABILITIES: &[&str] = &[
    "transport.wg",
    "transport.ws",
    "transport.wss",
    "transport.quic",
    "network.cross-network",
    "transport.faketcp",
];

include!(concat!(env!("OUT_DIR"), "/ming.rs"));

#[cfg(test)]
mod tests {
    use super::{Any, HOST_SNAPSHOT, metrics::v1::*, v1::*};
    use prost::Message;

    #[test]
    fn v1_golden_frames() {
        let hello = HelloRequest::decode(&[10, 1, 1, 16, 1, 0xf8, 7, 1][..]).unwrap();
        assert_eq!(hello.versions, [1]);
        assert_eq!(hello.capability_version, 1);
        assert_eq!(
            ReportResponse::decode(&[8, 5][..])
                .unwrap()
                .accepted_sequence,
            5
        );
        let ack = PolicyAck::decode(&[24, 99][..]).unwrap();
        assert_eq!(ack.state, 99);
        assert_eq!(ack.state(), PolicyState::Unspecified);
        assert!(matches!(
            EventsRequest::decode(&[26, 0][..]).unwrap().event,
            Some(events_request::Event::KeepAlive(_))
        ));
        let mut response = HelloResponse::default();
        response.limits.insert("max_report_items".into(), 64);
        assert_eq!(
            HelloResponse::decode(response.encode_to_vec().as_slice()).unwrap(),
            response
        );
    }

    #[test]
    fn zero_is_not_an_absent_sample() {
        let snapshot = HostSnapshot {
            details: None,
            load: Some(HostLoad {
                cpu_percent: Some(0.),
                ..Default::default()
            }),
        };
        let packed = Any::from_msg(&snapshot).unwrap();
        assert_eq!(packed.type_url, format!("/{HOST_SNAPSHOT}"));
        assert_eq!(packed.to_msg::<HostSnapshot>().unwrap(), snapshot);
        assert!(packed.to_msg::<HealthSnapshot>().is_err());
    }
}
