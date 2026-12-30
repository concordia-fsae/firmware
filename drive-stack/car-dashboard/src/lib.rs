#![recursion_limit = "256"]

mod controllers;
mod maps;
mod models;
mod notes;
mod pages;
mod responses;
pub mod runtime;
mod signals;
mod state;
mod time;

use clap::Parser;

const DEFAULT_PORT: u16 = 8091;
const DEFAULT_DATABASE_PORT: u16 = 8086;
const DEFAULT_NOTES_INFLUX_URL: &str = "http://localhost:8086";
const DEFAULT_NOTES_INFLUX_ORG: &str = "CFR";
const DEFAULT_NOTES_INFLUX_BUCKET: &str = "CarNotes";
const DEFAULT_MAP_STORE_DIR: &str = "/var/lib/car-dashboard/maps";

#[derive(Debug, Parser)]
#[command(name = "dashboard", about = "Live carputer dashboard over CAN")]
pub struct Opts {
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,

    #[arg(long, default_value_t = DEFAULT_DATABASE_PORT)]
    database_port: u16,

    #[arg(long)]
    database_viewer_token: Option<String>,

    #[arg(long, default_value = DEFAULT_NOTES_INFLUX_URL)]
    notes_influx_url: String,

    #[arg(long)]
    notes_influx_token: Option<String>,

    #[arg(long, default_value = DEFAULT_NOTES_INFLUX_ORG)]
    notes_influx_org: String,

    #[arg(long, default_value = DEFAULT_NOTES_INFLUX_BUCKET)]
    notes_influx_bucket: String,

    #[arg(
        long,
        default_value = "/application/config/ota-agent/uds-manifest.yaml"
    )]
    uds_manifest: String,

    #[arg(
        long,
        default_value = "/application/config/ota-agent/uds-routines.yaml"
    )]
    routine_manifest: String,

    #[arg(
        long,
        default_value = "/application/config/ota-agent/deploy-targets.yaml"
    )]
    deploy_targets_manifest: String,

    #[arg(long)]
    can_iface: String,

    #[arg(long, default_value = DEFAULT_MAP_STORE_DIR)]
    map_store_dir: String,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use yamcan_dashboard::{Bus, RxFrame, RxMessage};

    use crate::controllers::{
        default_session_options, is_supported_controller, tracked_controller_names,
    };
    use crate::models::{ActiveFault, NormalizedUpdate};
    use crate::notes::{CarNote, parse_notes_csv, parse_single_value_csv};
    use crate::pages::{database_host_from_header, percent_encode_query_value};
    use crate::signals::{controller_update_from_message, decode_signal_message};
    use crate::state::DashboardStore;

    fn rx_frame(id: u32) -> RxFrame {
        RxFrame {
            bus: Bus::Veh,
            raw_id: id,
            arbitration_id: id,
            extended: false,
            remote: false,
            error: false,
            dlc: 8,
            data: [0; 8],
            timestamp: None,
        }
    }

    #[test]
    fn unsupported_sender_and_unhandled_frames_do_not_update_controllers() {
        use yamcan_dashboard::rust_model_generated::VehBRUSA513CriticalData;
        let frame = rx_frame(VehBRUSA513CriticalData::ID);
        assert!(controller_update_from_message(&RxMessage::from(frame), 123, None).is_none());
        assert!(
            controller_update_from_message(&RxMessage::Unhandled(rx_frame(0)), 123, None).is_none()
        );
    }

    #[test]
    fn supported_controller_allowlist_rejects_stw() {
        assert!(is_supported_controller("vcfront"));
        assert!(is_supported_controller("bmsw0"));
        assert!(is_supported_controller("pm100dx"));
        assert!(!is_supported_controller("stw"));
    }

    #[test]
    fn tracked_controller_names_include_non_uds_pm100dx() {
        let tracked = tracked_controller_names();
        assert!(tracked.iter().any(|controller| controller == "pm100dx"));
    }

    #[test]
    fn empty_influx_csv_parses_as_no_notes() {
        assert_eq!(parse_notes_csv("").unwrap(), Vec::<CarNote>::new());
        assert_eq!(
            parse_notes_csv("#datatype,string,long\n#group,false,false\n").unwrap(),
            Vec::<CarNote>::new()
        );
    }

    #[test]
    fn empty_influx_csv_parses_as_no_measurements() {
        assert_eq!(parse_single_value_csv("").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn gps_date_only_updates_controller_liveness() {
        use yamcan_dashboard::rust_model_generated::VehVCFRONTGpsDate;
        let frame = rx_frame(VehVCFRONTGpsDate::ID);
        let message = RxMessage::from(frame);
        let measurements = message.measurements();
        let update = controller_update_from_message(&message, 123, None).unwrap();
        assert_eq!(update.controller, "vcfront");
        assert!(update.critical_signals.is_none());
        assert!(update.active_faults.is_none());
        let event = decode_signal_message(&measurements, 123).unwrap();
        assert!(
            event
                .samples
                .iter()
                .any(|s| s.signal_id == "veh/VCFRONT_gpsDate/VCFRONT_year")
        );
    }

    #[test]
    fn active_fault_extraction_filters_out_ok_values() {
        use yamcan_dashboard::rust_model_generated::{FaultStatus, VehVCFRONTFaults};
        let frame = rx_frame(VehVCFRONTFaults::ID);
        let mut report = VehVCFRONTFaults::try_from(&frame).unwrap();
        assert!(
            RxMessage::VehVCFRONTFaults(report.clone(), frame.clone())
                .active_faults()
                .unwrap()
                .is_empty()
        );
        report.VCFRONT_appsDisabled = Some(FaultStatus::FAULT);
        let update =
            controller_update_from_message(&RxMessage::VehVCFRONTFaults(report, frame), 123, None)
                .unwrap();
        let faults = update.active_faults.unwrap();
        assert_eq!(faults.len(), 1);
        assert_eq!(faults[0].signal_name, "VCFRONT_appsDisabled");
        assert_eq!(faults[0].label.as_deref(), Some("FAULT"));
    }

    #[test]
    fn critical_data_extraction_preserves_signal_values() {
        use yamcan_dashboard::rust_model_generated::{Flag, VehBmsw0CriticalData};
        let message = RxMessage::VehBmsw0CriticalData(
            VehBmsw0CriticalData {
                validator: 0,
                faultTemp: Some(Flag::SET),
                faultBMS: None,
                tempMax: 10.0,
                segmentVoltage: 3.712,
                voltageMax: 4.0,
                voltageMin: 3.0,
            },
            rx_frame(VehBmsw0CriticalData::ID),
        );
        let measurements = message.measurements();
        let update = controller_update_from_message(&message, 123, Some(&measurements)).unwrap();
        assert_eq!(update.controller, "bmsw0");
        let signals = update.critical_signals.unwrap();
        assert!(
            signals
                .iter()
                .any(|s| s.signal_name == "bmsw0_segmentVoltage" && s.value == "3.712")
        );
        assert!(
            signals
                .iter()
                .any(|s| s.signal_name == "bmsw0_faultTemp" && s.value == "SET")
        );
    }

    #[test]
    fn snapshot_marks_controller_offline_after_timeout() {
        let mut store = DashboardStore::new(&["vcfront".to_string()], Duration::from_secs(3));
        let base = Instant::now();
        store.apply_update(
            NormalizedUpdate {
                controller: "vcfront".to_string(),
                seen_at_ms: 100,
                active_faults: None,
                critical_signals: None,
            },
            base,
        );

        let online = store.snapshot(base + Duration::from_secs(2));
        assert!(online.controllers[0].online);

        let offline = store.snapshot(base + Duration::from_secs(4));
        assert!(!offline.controllers[0].online);
    }

    #[test]
    fn newer_fault_message_replaces_previous_faults() {
        let mut store = DashboardStore::new(&["vcfront".to_string()], Duration::from_secs(3));
        let now = Instant::now();
        store.apply_update(
            NormalizedUpdate {
                controller: "vcfront".to_string(),
                seen_at_ms: 100,
                active_faults: Some(vec![ActiveFault {
                    signal_name: "appsDisabled".to_string(),
                    label: Some("FAULT".to_string()),
                    value: "1".to_string(),
                    source_message: "VCFRONT_faults".to_string(),
                    updated_at_ms: 100,
                }]),
                critical_signals: None,
            },
            now,
        );
        store.apply_update(
            NormalizedUpdate {
                controller: "vcfront".to_string(),
                seen_at_ms: 200,
                active_faults: Some(Vec::new()),
                critical_signals: None,
            },
            now + Duration::from_secs(1),
        );

        let snapshot = store.snapshot(now + Duration::from_secs(1));
        assert!(snapshot.controllers[0].faults.is_empty());
    }

    #[test]
    fn default_session_options_include_safety_diagnostic() {
        let sessions = default_session_options();
        assert!(sessions.iter().any(|session| {
            session.key == "safety-system" && session.label == "Safety Diagnostic"
        }));
    }

    #[test]
    fn database_redirect_host_uses_dashboard_host_without_port() {
        assert_eq!(
            database_host_from_header(Some("carputer:8091")),
            Some("carputer".to_string())
        );
        assert_eq!(
            database_host_from_header(Some("192.168.1.42:8091")),
            Some("192.168.1.42".to_string())
        );
        assert_eq!(
            database_host_from_header(Some("[::1]:8091")),
            Some("[::1]".to_string())
        );
        assert_eq!(
            database_host_from_header(Some("2001:db8::1")),
            Some("[2001:db8::1]".to_string())
        );
        assert_eq!(database_host_from_header(Some("")), None);
        assert_eq!(database_host_from_header(None), None);
    }

    #[test]
    fn database_redirect_token_is_query_encoded() {
        assert_eq!(
            percent_encode_query_value("abc-_.~=="),
            "abc-_.~%3D%3D".to_string()
        );
    }
}
