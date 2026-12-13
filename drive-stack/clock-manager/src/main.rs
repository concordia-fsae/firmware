use anyhow::{Context, Result, bail};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use clap::Parser;
use log::{debug, info, warn};
use std::process::Command;
use yamcan_clock::rust_model_generated::{
    FaultStatus, GpsFixDimension, GpsQualityIndicator, VehVCFRONTGpsDate, VehVCFRONTGpsDiagnostics,
};
use yamcan_clock::{Bus, Network, RxMessage, SocketBinding, SocketBindings, Yamcan};

const CLOCK_SET_UTC_OFFSET_HOURS: i64 = -4;

#[derive(Parser, Debug)]
#[command(
    name = "clock-manager",
    about = "Set the carputer clock from valid YamCAN GPS time on the vehicle CAN bus"
)]
struct Opts {
    #[arg(long, default_value = "can0")]
    iface: String,

    #[arg(long, default_value_t = 3)]
    required_seconds: i64,

    #[arg(long, default_value = "timedatectl")]
    timedatectl_bin: String,

    #[arg(long)]
    dry_run: bool,
}

#[derive(Default)]
struct ClockGate {
    fix_ok: bool,
    date_ok: bool,
    time_ok: bool,
    stable_start: Option<NaiveDateTime>,
    last_datetime: Option<NaiveDateTime>,
}

impl ClockGate {
    fn update_diagnostics(&mut self, message: &VehVCFRONTGpsDiagnostics) {
        let fix_ok = matches!(
            message.VCFRONT_gpsQualityIndicator,
            Some(
                GpsQualityIndicator::SPS
                    | GpsQualityIndicator::DIFFERENTIAL
                    | GpsQualityIndicator::PPS
            )
        ) && matches!(
            message.VCFRONT_gpsFixDimension,
            Some(GpsFixDimension::FIX2D | GpsFixDimension::FIX3D)
        );
        let date_ok = message.VCFRONT_gpsInvalidDate == Some(FaultStatus::OK);
        let time_ok = message.VCFRONT_gpsInvalidTime == Some(FaultStatus::OK);

        if self.fix_ok != fix_ok || self.date_ok != date_ok || self.time_ok != time_ok {
            info!("gps readiness changed: fix={fix_ok} date={date_ok} time={time_ok}");
        }

        self.fix_ok = fix_ok;
        self.date_ok = date_ok;
        self.time_ok = time_ok;

        if !self.ready() {
            self.reset_stability();
        }
    }

    fn observe_datetime(&mut self, datetime: NaiveDateTime, required_seconds: i64) -> bool {
        if !self.ready() {
            return false;
        }

        if let Some(last) = self.last_datetime {
            if datetime < last {
                warn!("gps datetime moved backward from {last} to {datetime}; restarting gate");
                self.stable_start = Some(datetime);
                self.last_datetime = Some(datetime);
                return false;
            }

            if datetime == last {
                return false;
            }
        } else {
            info!("starting gps clock gate at {datetime}");
            self.stable_start = Some(datetime);
        }

        self.last_datetime = Some(datetime);

        let Some(start) = self.stable_start else {
            self.stable_start = Some(datetime);
            return false;
        };

        let elapsed = datetime.signed_duration_since(start).num_seconds();
        debug!("gps clock gate observed {elapsed}s of incrementing time");
        elapsed >= required_seconds
    }

    fn ready(&self) -> bool {
        self.fix_ok && self.date_ok && self.time_ok
    }

    fn reset_stability(&mut self) {
        self.stable_start = None;
        self.last_datetime = None;
    }
}

fn main() -> Result<()> {
    env_logger::init();

    let opts = Opts::parse();
    if opts.required_seconds < 1 {
        bail!("--required-seconds must be at least 1");
    }

    let bindings = SocketBindings::from([(Bus::Veh, SocketBinding::new(opts.iface.as_str()))]);
    let yamcan =
        Yamcan::socketcan(&bindings).with_context(|| format!("failed to open {}", opts.iface))?;
    let ids = Network::message_descriptors()
        .iter()
        .filter(|descriptor| descriptor.bus == Bus::Veh)
        .map(|descriptor| descriptor.id)
        .collect::<Vec<_>>();
    if ids.len() != 2 {
        bail!("expected exactly two generated GPS message descriptors, found {ids:?}");
    }
    info!("listening on {} for GPS messages: {ids:?}", opts.iface);

    set_ntp(&opts, true).context("failed to enable NTP while waiting for GPS lock")?;

    let mut gate = ClockGate::default();
    loop {
        match yamcan
            .recv()
            .with_context(|| format!("failed reading filtered GPS CAN frame on {}", opts.iface))?
        {
            RxMessage::VehVCFRONTGpsDiagnostics(message, _) => gate.update_diagnostics(&message),
            RxMessage::VehVCFRONTGpsDate(message, _) => {
                let Some(datetime) = gps_datetime(&message) else {
                    warn!("discarding malformed GPS date message");
                    gate.reset_stability();
                    continue;
                };
                if gate.observe_datetime(datetime, opts.required_seconds) {
                    let clock_datetime = gps_offset_datetime(datetime)?;
                    set_system_clock(&opts, clock_datetime)?;
                    info!(
                        "system clock set to {clock_datetime} from GPS UTC time {datetime} with UTC{CLOCK_SET_UTC_OFFSET_HOURS:+} offset"
                    );
                    return Ok(());
                }
            }
            RxMessage::Unhandled(_) => continue,
        }
    }
}

fn gps_datetime(message: &VehVCFRONTGpsDate) -> Option<NaiveDateTime> {
    let date = NaiveDate::from_ymd_opt(
        message.VCFRONT_year as i32,
        message.VCFRONT_month as u32,
        message.VCFRONT_day as u32,
    )?;
    let time = NaiveTime::from_hms_opt(
        message.VCFRONT_hour as u32,
        message.VCFRONT_minute as u32,
        message.VCFRONT_second as u32,
    )?;
    Some(NaiveDateTime::new(date, time))
}

fn set_system_clock(opts: &Opts, datetime: NaiveDateTime) -> Result<()> {
    set_ntp(opts, false).context("failed to disable NTP before setting system clock")?;

    let timestamp = clock_set_timestamp(datetime);
    run_privileged(
        &opts.timedatectl_bin,
        &["set-time", timestamp.as_str()],
        opts.dry_run,
    )
    .with_context(|| format!("failed to set system clock to {timestamp}"))?;

    Ok(())
}

fn set_ntp(opts: &Opts, enabled: bool) -> Result<()> {
    let value = if enabled { "true" } else { "false" };
    run_privileged(&opts.timedatectl_bin, &["set-ntp", value], opts.dry_run)
}

fn gps_offset_datetime(datetime: NaiveDateTime) -> Result<NaiveDateTime> {
    datetime
        .checked_add_signed(TimeDelta::hours(CLOCK_SET_UTC_OFFSET_HOURS))
        .with_context(|| {
            format!(
                "failed to apply UTC{CLOCK_SET_UTC_OFFSET_HOURS:+} offset to GPS datetime {datetime}"
            )
        })
}

fn clock_set_timestamp(datetime: NaiveDateTime) -> String {
    datetime.format("%Y-%m-%d %H:%M:%S").to_string()
}

fn run_privileged(program: &str, args: &[&str], dry_run: bool) -> Result<()> {
    let use_sudo = unsafe { libc::geteuid() } != 0;
    let display = if use_sudo {
        format!("sudo {program} {}", args.join(" "))
    } else {
        format!("{program} {}", args.join(" "))
    };

    if dry_run {
        info!("dry-run: {display}");
        return Ok(());
    }

    let status = if use_sudo {
        Command::new("sudo").arg(program).args(args).status()
    } else {
        Command::new(program).args(args).status()
    }
    .with_context(|| format!("failed to run `{display}`"))?;

    if !status.success() {
        bail!("`{display}` exited with {status}");
    }

    Ok(())
}
