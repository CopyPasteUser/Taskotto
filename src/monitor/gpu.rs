//! Read-only DRM/sysfs GPU telemetry. AMDGPU sysfs provides a device-wide busy
//! percentage and VRAM counters. Drivers without that file but with the kernel's
//! DRM fdinfo engine counters (i915, nouveau and others) are measured from the
//! graphics clients of the current user, which needs no privileges. Everything
//! else, such as the proprietary NVIDIA driver, stays explicitly unavailable.
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize)]
pub struct Gpu {
    pub card: String,
    pub vendor: String,
    pub driver: Option<String>,
    pub utilization_percent: Option<u8>,
    /// True when the load is the sum of the current user's graphics clients
    /// instead of a device-wide counter.
    pub utilization_from_clients: bool,
    pub pci_slot: Option<String>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
    pub temperature_celsius: Option<f32>,
    pub power_watts: Option<f32>,
    pub core_clock_mhz: Option<f32>,
}

/// Busy nanoseconds of one engine class of one DRM client.
type EngineKey = (String, u64, String);

/// Samples all cards; keeps the engine counters of the previous sample.
#[derive(Default)]
pub(super) struct Sampler {
    engines: HashMap<EngineKey, u64>,
    sampled_at: Option<Instant>,
    /// `/proc/PID/fdinfo/FD` files known to belong to a DRM client. Finding them
    /// walks every descriptor, so that happens only once per `RESCAN`.
    clients: Vec<PathBuf>,
    scanned_at: Option<Instant>,
}

impl Sampler {
    const RESCAN: Duration = Duration::from_secs(5);

    /// `own_pids` are the processes of the current user; the kernel does not let
    /// anybody but root read the descriptors of the others.
    pub(super) fn sample(&mut self, own_pids: impl Iterator<Item = i32>) -> Vec<Gpu> {
        let mut gpus = sample_from(Path::new("/sys/class/drm"));
        if gpus.iter().all(|gpu| gpu.utilization_percent.is_some()) {
            return gpus;
        }
        let now = Instant::now();
        if self
            .scanned_at
            .is_none_or(|at| now.duration_since(at) >= Self::RESCAN)
        {
            self.clients = own_pids
                .flat_map(|pid| drm_clients(&PathBuf::from(format!("/proc/{pid}"))))
                .collect();
            self.scanned_at = Some(now);
        }
        let mut engines = HashMap::new();
        for path in &self.clients {
            if let Ok(text) = fs::read_to_string(path) {
                // Duplicated descriptors repeat the same client: keep one entry.
                engines.extend(parse_fdinfo(&text));
            }
        }
        if let Some(at) = self.sampled_at {
            let elapsed = now.duration_since(at);
            for gpu in &mut gpus {
                if gpu.utilization_percent.is_none()
                    && let Some(slot) = gpu.pci_slot.as_deref()
                {
                    gpu.utilization_percent =
                        engine_utilization(slot, &self.engines, &engines, elapsed);
                    gpu.utilization_from_clients = gpu.utilization_percent.is_some();
                }
            }
        }
        self.engines = engines;
        self.sampled_at = Some(now);
        gpus
    }
}

fn drm_clients(process: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(process.join("fd")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            fs::read_link(entry.path()).is_ok_and(|target| target.starts_with("/dev/dri"))
        })
        .map(|entry| process.join("fdinfo").join(entry.file_name()))
        .collect()
}

/// Reads the documented `drm-engine-<class>: <n> ns` counters of one client.
fn parse_fdinfo(text: &str) -> Vec<(EngineKey, u64)> {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':').map(str::trim))
    };
    let (Some(slot), Some(client)) = (
        field("drm-pdev"),
        field("drm-client-id").and_then(|id| id.parse::<u64>().ok()),
    ) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.strip_prefix("drm-engine-")?.split_once(':')?;
            // `drm-engine-capacity-<class>` counts engines; it has no unit.
            let busy = value.trim().strip_suffix("ns")?.trim().parse().ok()?;
            Some(((slot.to_owned(), client, name.to_owned()), busy))
        })
        .collect()
}

/// Load of the busiest engine class of the card at `slot`, like the overview
/// graph of common task managers. None when no client reports counters.
fn engine_utilization(
    slot: &str,
    previous: &HashMap<EngineKey, u64>,
    current: &HashMap<EngineKey, u64>,
    elapsed: Duration,
) -> Option<u8> {
    if elapsed.is_zero() {
        return None;
    }
    let mut classes: HashMap<&str, u64> = HashMap::new();
    for (key, now) in current.iter().filter(|(key, _)| key.0 == slot) {
        // A client that just appeared has no baseline yet.
        let busy = previous.get(key).map_or(0, |old| now.saturating_sub(*old));
        *classes.entry(key.2.as_str()).or_default() += busy;
    }
    let busiest = classes.into_values().max()?;
    let percent = busiest as f64 / elapsed.as_nanos() as f64 * 100.0;
    Some(percent.clamp(0.0, 100.0).round() as u8)
}

fn sample_from(directory: &Path) -> Vec<Gpu> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut gpus = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.strip_prefix("card").is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            }) {
                return None;
            }
            read_card(&entry.path(), &name)
        })
        .collect::<Vec<_>>();
    gpus.sort_by(|a, b| a.card.cmp(&b.card));
    gpus
}

fn read_card(path: &Path, card: &str) -> Option<Gpu> {
    let device = path.join("device");
    let vendor_id = fs::read_to_string(device.join("vendor")).ok()?;
    let vendor = match vendor_id.trim().to_ascii_lowercase().as_str() {
        "0x1002" => "AMD",
        "0x8086" => "Intel",
        "0x10de" => "NVIDIA",
        _ => "Other",
    }
    .to_string();
    let driver = fs::read_link(device.join("driver"))
        .ok()
        .and_then(|link| {
            link.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .or_else(|| {
            fs::read_to_string(device.join("uevent"))
                .ok()?
                .lines()
                .find_map(|line| line.strip_prefix("DRIVER=").map(str::to_owned))
        });
    let amdgpu = vendor == "AMD" && driver.as_deref() == Some("amdgpu");
    let hwmon = fs::read_dir(device.join("hwmon"))
        .ok()
        .and_then(|entries| {
            entries
                .flatten()
                .find(|entry| entry.file_name().to_string_lossy().starts_with("hwmon"))
        })
        .map(|entry| entry.path());
    let read_sensor = |field: &str| {
        hwmon
            .as_ref()
            .and_then(|hwmon| read_number(&hwmon.join(field)))
    };
    let utilization_percent = if amdgpu {
        read_number(&device.join("gpu_busy_percent"))
            .filter(|value| *value <= 100)
            .map(|value| value as u8)
    } else {
        None
    };
    let (vram_total_bytes, vram_used_bytes) = if amdgpu {
        let total = read_number(&device.join("mem_info_vram_total")).filter(|n| *n > 0);
        let used = read_number(&device.join("mem_info_vram_used"))
            .filter(|used| total.is_some_and(|total| *used <= total));
        (total, used)
    } else {
        (None, None)
    };
    let temperature_celsius = read_sensor("temp1_input")
        .filter(|value| *value <= 150_000)
        .map(|value| value as f32 / 1_000.0);
    let power_watts = read_sensor("power1_average")
        .filter(|value| *value <= 1_000_000_000)
        .map(|value| value as f32 / 1_000_000.0);
    // AMDGPU hwmon frequency is in Hz; Intel i915 exposes a separate MHz
    // current-frequency sensor when supported by its GT sysfs ABI.
    let core_clock_mhz = if amdgpu {
        read_sensor("freq1_input")
            .filter(|value| *value <= 10_000_000_000)
            .map(|value| value as f32 / 1_000_000.0)
    } else if vendor == "Intel" {
        read_number(&path.join("gt/gt0/rps_act_freq_mhz"))
            .filter(|value| *value <= 10_000)
            .map(|value| value as f32)
    } else {
        None
    };
    Some(Gpu {
        card: card.into(),
        vendor,
        driver,
        utilization_percent,
        utilization_from_clients: false,
        pci_slot: fs::canonicalize(&device)
            .ok()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())),
        vram_used_bytes,
        vram_total_bytes,
        temperature_celsius,
        power_watts,
        core_clock_mhz,
    })
}

fn read_number(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_drm_directory_is_a_valid_empty_inventory() {
        assert!(sample_from(Path::new("/dev/taskotto-nonexistent-drm")).is_empty());
    }

    #[test]
    fn parses_realistic_amdgpu_sysfs_units_and_rejects_connectors() {
        let directory =
            std::env::temp_dir().join(format!("taskotto-gpu-test-{}", std::process::id()));
        let device = directory.join("card4/device");
        let hwmon = device.join("hwmon/hwmon0");
        fs::create_dir_all(&hwmon).unwrap();
        let fixtures = [
            (device.join("vendor"), "0x1002"),
            (device.join("uevent"), "DRIVER=amdgpu\n"),
            (device.join("gpu_busy_percent"), "63"),
            (device.join("mem_info_vram_total"), "8589934592"),
            (device.join("mem_info_vram_used"), "1073741824"),
            (hwmon.join("temp1_input"), "57000"),
            (hwmon.join("power1_average"), "42000000"),
            (hwmon.join("freq1_input"), "1500000000"),
        ];
        for (path, value) in fixtures {
            fs::write(path, value).unwrap();
        }
        fs::create_dir_all(directory.join("card4-DP-1")).unwrap();
        let list = sample_from(&directory);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].utilization_percent, Some(63));
        assert_eq!(list[0].vram_used_bytes, Some(1_073_741_824));
        assert_eq!(list[0].temperature_celsius, Some(57.0));
        assert_eq!(list[0].power_watts, Some(42.0));
        assert_eq!(list[0].core_clock_mhz, Some(1500.0));
        fs::write(device.join("gpu_busy_percent"), "180").unwrap();
        fs::write(device.join("mem_info_vram_used"), "99999999999").unwrap();
        let invalid = sample_from(&directory);
        assert_eq!(invalid[0].utilization_percent, None);
        assert_eq!(invalid[0].vram_used_bytes, None);
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn intel_and_nvidia_do_not_invent_gpu_busy_counters() {
        let directory =
            std::env::temp_dir().join(format!("taskotto-gpu-capability-{}", std::process::id()));
        for (card, vendor) in [("card0", "0x8086"), ("card2", "0x10de")] {
            let device = directory.join(card).join("device");
            fs::create_dir_all(&device).unwrap();
            fs::write(device.join("vendor"), vendor).unwrap();
            fs::write(device.join("gpu_busy_percent"), "85").unwrap();
        }
        let gpus = sample_from(&directory);
        assert_eq!(gpus.len(), 2);
        assert!(gpus.iter().all(|gpu| gpu.utilization_percent.is_none()));
        fs::remove_dir_all(&directory).unwrap();
    }

    const FDINFO: &str = "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t14\n\
        drm-pdev:\t0000:00:02.0\ndrm-total-system0:\t128428 KiB\n\
        drm-engine-render:\t1500000000 ns\ndrm-engine-video:\t20 ns\n\
        drm-engine-capacity-video:\t2\n";

    #[test]
    fn fdinfo_yields_engine_times_only() {
        let mut engines = parse_fdinfo(FDINFO);
        engines.sort();
        let key = |class: &str| ("0000:00:02.0".to_owned(), 14, class.to_owned());
        assert_eq!(
            engines,
            vec![(key("render"), 1_500_000_000), (key("video"), 20)]
        );
        assert!(parse_fdinfo("pos:\t0\nflags:\t02\n").is_empty());
        assert!(parse_fdinfo("drm-pdev:\tx\ndrm-engine-render:\t5 ns\n").is_empty());
    }

    #[test]
    fn engine_load_adds_clients_and_shows_the_busiest_class() {
        let key = |client, class: &str| ("0000:00:02.0".to_owned(), client, class.to_owned());
        let old = HashMap::from([(key(1, "render"), 100), (key(2, "render"), 0)]);
        let new = HashMap::from([
            (key(1, "render"), 300),
            (key(2, "render"), 100),
            (key(2, "video"), 999),
            (key(3, "render"), 5_000),
        ]);
        let load =
            |slot, old, elapsed| engine_utilization(slot, old, &new, Duration::from_nanos(elapsed));
        // 200 + 100 of 1000 ns; client 3 and the video engine have no baseline.
        assert_eq!(load("0000:00:02.0", &old, 1_000), Some(30));
        assert_eq!(load("0000:00:02.0", &old, 100), Some(100));
        assert_eq!(load("0000:00:02.0", &old, 0), None);
        assert_eq!(load("0000:01:00.0", &old, 1_000), None);
    }
}
