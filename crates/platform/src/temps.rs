//! Zero-admin, zero-kernel-driver temperature readers.
//!
//! Priority for CPU temperature:
//!   1. HWiNFO64 shared memory (`Global\HWiNFO_SENS_SM2` / `Local\HWiNFO_SENS_SM2`)
//!   2. MSI Afterburner shared memory (`MAHMSharedMemory` / `Global\MAHMSharedMemory`)
//!   3. Core Temp shared memory (`CoreTempMappingObjectEx` / `CoreTempMappingObject`)
//!   4. Windows PDH `\Thermal Zone Information(*)\Temperature` (filtered against static dummy BIOS zones)
//!
//! GPU temperature comes from NVML / WDDM D3DKMT first, falling back to HWiNFO64 or MSI Afterburner.
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Readings {
    pub cpu: Option<u32>,
    pub gpu: Option<u32>,
    pub cpu_source: Option<&'static str>,
}

const MAX_SHM_BYTES: usize = 16 * 1024 * 1024;
const VALID_TEMP_MIN: f64 = 15.0;
const VALID_TEMP_MAX: f64 = 115.0;

struct MappedMemory {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}

impl MappedMemory {
    fn open(names: &[&str]) -> Option<Self> {
        for name in names {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            unsafe {
                let Ok(handle) = OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(wide.as_ptr())) else {
                    continue;
                };
                if handle.is_invalid() {
                    continue;
                }
                let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
                if view.Value.is_null() {
                    let _ = CloseHandle(handle);
                    continue;
                }
                let mut mbi = MEMORY_BASIC_INFORMATION::default();
                let queried = VirtualQuery(
                    Some(view.Value),
                    &mut mbi,
                    size_of::<MEMORY_BASIC_INFORMATION>(),
                );
                let len = if queried == 0 || mbi.RegionSize == 0 {
                    0
                } else {
                    mbi.RegionSize.min(MAX_SHM_BYTES)
                };
                if len < 32 {
                    let _ = UnmapViewOfFile(view);
                    let _ = CloseHandle(handle);
                    continue;
                }
                return Some(Self { handle, view, len });
            }
        }
        None
    }

    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.view.Value.cast::<u8>(), self.len) }
    }
}

impl Drop for MappedMemory {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

fn cstr(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let slice: [u8; 4] = buf.get(off..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn read_f32(buf: &[u8], off: usize) -> Option<f32> {
    let end = off.checked_add(4)?;
    let slice: [u8; 4] = buf.get(off..end)?.try_into().ok()?;
    Some(f32::from_le_bytes(slice))
}

fn read_f64(buf: &[u8], off: usize) -> Option<f64> {
    let end = off.checked_add(8)?;
    let slice: [u8; 8] = buf.get(off..end)?.try_into().ok()?;
    Some(f64::from_le_bytes(slice))
}

fn is_valid_temp(v: f64) -> bool {
    v.is_finite() && (VALID_TEMP_MIN..=VALID_TEMP_MAX).contains(&v)
}

fn is_celsius_unit(unit: &str) -> bool {
    let u = unit.trim().to_ascii_lowercase();
    u.is_empty() || u.contains('c')
}

fn score_cpu_label(label: &str, sensor: &str) -> u8 {
    let l = label.to_ascii_lowercase();
    let s = sensor.to_ascii_lowercase();
    const BAD: &[&str] = &[
        "gpu", "vrm", "mos", "pch", "chipset", "motherboard", "ambient", "nvme", "ssd", "hdd",
        "drive", "dimm", "memory", "water", "liquid", "coolant", "fan", "socket", "distance",
        "throttle", "limit", "tjmax", "critical", "aux", "psu", "battery",
    ];
    if BAD.iter().any(|w| l.contains(w)) {
        return 0;
    }
    if l.contains("cpu package") || l.contains("tctl/tdie") || l.contains("core max") || l.contains("cpu die") {
        5
    } else if l.contains("cpu (tctl") || (l.contains("package") && (l.contains("cpu") || s.contains("cpu"))) {
        4
    } else if l == "cpu" || l.contains("cpu temperature") || l.contains("cpu temp") || l.contains("core #0") || (l.contains("cpu") && !s.contains("gpu")) {
        3
    } else if s.contains("cpu") && (l.contains("die") || l.contains("tctl") || l.contains("tdie") || l.contains("core")) {
        2
    } else {
        0
    }
}

fn score_gpu_label(label: &str, sensor: &str) -> u8 {
    let l = label.to_ascii_lowercase();
    let s = sensor.to_ascii_lowercase();
    const BAD: &[&str] = &["hot spot", "hotspot", "memory", "vram", "vrm", "junction", "limit", "target", "throttle", "cpu"];
    if BAD.iter().any(|w| l.contains(w)) {
        return 0;
    }
    if l == "gpu temperature" || l == "gpu1 temperature" || l == "gpu core" || l.contains("gpu temperature") {
        5
    } else if l.contains("gpu") && (l.contains("temp") || l.contains("core") || l.contains("edge")) {
        4
    } else if s.contains("gpu") && (l.contains("edge") || l.contains("core") || l.contains("temp")) {
        3
    } else {
        0
    }
}

fn pick_best(slot: &mut Option<(u8, u32)>, score: u8, temp: u32) {
    if score == 0 {
        return;
    }
    match *slot {
        Some((prev_s, prev_t)) if prev_s > score => {
            let _ = prev_t;
        }
        Some((prev_s, prev_t)) if prev_s == score => {
            *slot = Some((score, prev_t.max(temp)));
        }
        _ => *slot = Some((score, temp)),
    }
}

/// Parses HWiNFO64 shared memory (`HWiNFO_SENS_SM2`, `#pragma pack(1)`).
pub fn parse_hwinfo(buf: &[u8]) -> (Option<u32>, Option<u32>) {
    if buf.len() < 44 || &buf[0..4] != b"HWiS" {
        return (None, None);
    }
    let Some(off_sensor) = read_u32(buf, 20).map(|v| v as usize) else { return (None, None) };
    let Some(sz_sensor) = read_u32(buf, 24).map(|v| v as usize) else { return (None, None) };
    let Some(num_sensor) = read_u32(buf, 28).map(|v| v as usize) else { return (None, None) };
    let Some(off_reading) = read_u32(buf, 32).map(|v| v as usize) else { return (None, None) };
    let Some(sz_reading) = read_u32(buf, 36).map(|v| v as usize) else { return (None, None) };
    let Some(num_reading) = read_u32(buf, 40).map(|v| v as usize) else { return (None, None) };

    if sz_reading < 292 || sz_reading > 4096 || num_reading > 8192 {
        return (None, None);
    }

    let mut sensors = Vec::new();
    if sz_sensor >= 264 && sz_sensor <= 4096 && num_sensor <= 512 {
        for i in 0..num_sensor {
            let Some(base) = off_sensor.checked_add(i.saturating_mul(sz_sensor)) else { break };
            let Some(end) = base.checked_add(264) else { break };
            if end > buf.len() {
                break;
            }
            let orig = cstr(&buf[base + 8..base + 136]);
            let user = cstr(&buf[base + 136..base + 264]);
            sensors.push(if !user.is_empty() { user } else { orig });
        }
    }

    let mut cpu: Option<(u8, u32)> = None;
    let mut gpu: Option<(u8, u32)> = None;
    for i in 0..num_reading.min(4096) {
        let Some(base) = off_reading.checked_add(i.saturating_mul(sz_reading)) else { break };
        let Some(end) = base.checked_add(292) else { break };
        if end > buf.len() {
            break;
        }
        let rtype = read_u32(buf, base).unwrap_or(0);
        if rtype != 1 {
            continue;
        }
        let sensor_idx = read_u32(buf, base + 4).unwrap_or(usize::MAX as u32) as usize;
        let sensor_name = sensors.get(sensor_idx).map(String::as_str).unwrap_or("");
        let label_orig = cstr(&buf[base + 12..base + 140]);
        let label_user = cstr(&buf[base + 140..base + 268]);
        let unit = cstr(&buf[base + 268..base + 284]);
        let Some(val) = read_f64(buf, base + 284) else { continue };
        if !is_celsius_unit(&unit) || !is_valid_temp(val) {
            continue;
        }
        let t = val.round() as u32;
        let label = if !label_orig.is_empty() { &label_orig } else { &label_user };
        pick_best(&mut cpu, score_cpu_label(label, sensor_name).max(score_cpu_label(&label_user, sensor_name)), t);
        pick_best(&mut gpu, score_gpu_label(label, sensor_name).max(score_gpu_label(&label_user, sensor_name)), t);
    }
    (cpu.map(|x| x.1), gpu.map(|x| x.1))
}

/// Parses MSI Afterburner / RTSS shared memory (`MAHMSharedMemory`).
pub fn parse_afterburner(buf: &[u8]) -> (Option<u32>, Option<u32>) {
    if buf.len() < 32 || &buf[0..4] != b"MAHM" {
        return (None, None);
    }
    let Some(header_size) = read_u32(buf, 8).map(|v| v as usize) else { return (None, None) };
    let Some(num_entries) = read_u32(buf, 12).map(|v| v as usize) else { return (None, None) };
    let Some(entry_size) = read_u32(buf, 16).map(|v| v as usize) else { return (None, None) };
    if header_size < 20 || entry_size < 1304 || entry_size > 16384 || num_entries > 1024 {
        return (None, None);
    }

    let mut cpu: Option<(u8, u32)> = None;
    let mut gpu: Option<(u8, u32)> = None;
    for i in 0..num_entries {
        let Some(base) = header_size.checked_add(i.saturating_mul(entry_size)) else { break };
        let Some(end) = base.checked_add(1304) else { break };
        if end > buf.len() {
            break;
        }
        let name = cstr(&buf[base..base + 260]);
        let unit = cstr(&buf[base + 260..base + 520]);
        let Some(val) = read_f32(buf, base + 1300).map(|v| v as f64) else { continue };
        if !is_celsius_unit(&unit) || !is_valid_temp(val) {
            continue;
        }
        let t = val.round() as u32;
        pick_best(&mut cpu, score_cpu_label(&name, ""), t);
        pick_best(&mut gpu, score_gpu_label(&name, ""), t);
    }
    (cpu.map(|x| x.1), gpu.map(|x| x.1))
}

/// Parses Core Temp shared memory (`CORE_TEMP_SHARED_DATA`).
pub fn parse_coretemp(buf: &[u8]) -> Option<u32> {
    if buf.len() < 2686 {
        return None;
    }
    let core_cnt = read_u32(buf, 1536)? as usize;
    let cpu_cnt = read_u32(buf, 1540)?.max(1) as usize;
    let count = core_cnt.saturating_mul(cpu_cnt);
    if count == 0 || count > 256 {
        return None;
    }
    let fahrenheit = buf[2684] != 0;
    let delta_to_tjmax = buf[2685] != 0;

    let mut max_temp: Option<f64> = None;
    for i in 0..count {
        let raw = read_f32(buf, 1544 + i * 4)? as f64;
        if !raw.is_finite() {
            continue;
        }
        let mut c = raw;
        if delta_to_tjmax {
            let cpu_idx = (i / core_cnt.max(1)).min(127);
            let tjmax = read_u32(buf, 1024 + cpu_idx * 4).unwrap_or(100) as f64;
            if tjmax < 50.0 || tjmax > 130.0 {
                continue;
            }
            c = tjmax - raw;
        } else if fahrenheit {
            c = (raw - 32.0) * 5.0 / 9.0;
        }
        if is_valid_temp(c) {
            max_temp = Some(max_temp.map_or(c, |prev| prev.max(c)));
        }
    }
    max_temp.map(|v| v.round() as u32)
}

#[link(name = "pdh", kind = "raw-dylib")]
extern "system" {
    fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut usize) -> u32;
    fn PdhAddEnglishCounterW(q: usize, path: *const u16, user: usize, c: *mut usize) -> u32;
    fn PdhCollectQueryData(q: usize) -> u32;
    fn PdhGetFormattedCounterArrayW(c: usize, fmt: u32, size: *mut u32, n: *mut u32, data: *mut PdhRow) -> u32;
    fn PdhCloseQuery(q: usize) -> u32;
}

#[repr(C)]
struct PdhRow {
    name: *const u16,
    status: u32,
    value: f64,
}

struct ThermalZoneQuery(usize, usize);

impl Drop for ThermalZoneQuery {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.0);
        }
    }
}

impl ThermalZoneQuery {
    fn open() -> Result<Self, u32> {
        unsafe {
            let mut q = 0;
            let err = PdhOpenQueryW(std::ptr::null(), 0, &mut q);
            if err != 0 {
                return Err(err);
            }
            let mut query = Self(q, 0);
            let path: Vec<u16> = r"\Thermal Zone Information(*)\Temperature".encode_utf16().chain([0]).collect();
            let err = PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut query.1);
            if err != 0 {
                return Err(err);
            }
            let err = PdhCollectQueryData(q);
            if err != 0 {
                return Err(err);
            }
            Ok(query)
        }
    }

    fn read_max_celsius(&mut self) -> Result<Option<u32>, u32> {
        unsafe {
            let err = PdhCollectQueryData(self.0);
            if err != 0 {
                return Err(err);
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            let mut data = Vec::<u64>::new();
            for _ in 0..4 {
                let ptr = if data.is_empty() { std::ptr::null_mut() } else { data.as_mut_ptr().cast::<PdhRow>() };
                let err = PdhGetFormattedCounterArrayW(self.1, 0x200, &mut bytes, &mut count, ptr);
                if err == 0x8000_07d2 && bytes > 0 && bytes < 4_000_000 {
                    data.resize((bytes as usize).div_ceil(8), 0);
                    continue;
                }
                if err != 0 {
                    return Err(err);
                }
                if count == 0 {
                    return Ok(None);
                }
                if count as usize * size_of::<PdhRow>() > data.len() * 8 {
                    return Err(13);
                }
                let mut best: Option<f64> = None;
                for row in std::slice::from_raw_parts(ptr, count as usize) {
                    if row.status > 1 || !row.value.is_finite() {
                        continue;
                    }
                    // Windows reports ACPI thermal zones in Kelvin.
                    let c = if row.value > 200.0 { row.value - 273.15 } else { row.value };
                    if (20.0..=115.0).contains(&c) {
                        best = Some(best.map_or(c, |prev| prev.max(c)));
                    }
                }
                return Ok(best.map(|v| v.round() as u32));
            }
            Err(13)
        }
    }
}

#[derive(Default)]
pub struct TempSampler {
    pdh: Option<ThermalZoneQuery>,
    pdh_failed: bool,
    acpi_baseline: Option<u32>,
    acpi_live: bool,
}

impl TempSampler {
    pub fn sample(&mut self, hw_gpu: Option<u32>) -> Readings {
        let mut cpu = None;
        let mut cpu_source = None;
        let mut sh_gpu = None;

        if let Some(m) = MappedMemory::open(&[r"Global\HWiNFO_SENS_SM2", r"Local\HWiNFO_SENS_SM2"]) {
            let (c, g) = parse_hwinfo(m.bytes());
            if c.is_some() {
                cpu = c;
                cpu_source = Some("HWiNFO64");
            }
            if sh_gpu.is_none() {
                sh_gpu = g;
            }
        }
        if cpu.is_none() || (hw_gpu.is_none() && sh_gpu.is_none()) {
            if let Some(m) = MappedMemory::open(&["MAHMSharedMemory", r"Global\MAHMSharedMemory"]) {
                let (c, g) = parse_afterburner(m.bytes());
                if cpu.is_none() && c.is_some() {
                    cpu = c;
                    cpu_source = Some("MSI Afterburner");
                }
                if sh_gpu.is_none() {
                    sh_gpu = g;
                }
            }
        }
        if cpu.is_none() {
            if let Some(m) = MappedMemory::open(&["CoreTempMappingObjectEx", "CoreTempMappingObject", r"Global\CoreTempMappingObjectEx", r"Global\CoreTempMappingObject"]) {
                if let Some(c) = parse_coretemp(m.bytes()) {
                    cpu = Some(c);
                    cpu_source = Some("Core Temp");
                }
            }
        }
        if cpu.is_none() && !self.pdh_failed {
            if self.pdh.is_none() {
                match ThermalZoneQuery::open() {
                    Ok(q) => self.pdh = Some(q),
                    Err(_) => self.pdh_failed = true,
                }
            }
            if let Some(q) = &mut self.pdh {
                match q.read_max_celsius() {
                    Ok(Some(t)) => {
                        // Many desktop motherboards expose a static dummy ACPI zone (~27.8-27.9°C / 301 K).
                        // Treat it as live only if it's >= 33°C or changes from its initial baseline.
                        if t >= 33 {
                            self.acpi_live = true;
                        } else if let Some(base) = self.acpi_baseline {
                            if t != base {
                                self.acpi_live = true;
                            }
                        } else {
                            self.acpi_baseline = Some(t);
                        }
                        if self.acpi_live {
                            cpu = Some(t);
                            cpu_source = Some("ACPI");
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {
                        self.pdh = None;
                        self.pdh_failed = true;
                    }
                }
            }
        }

        Readings { cpu, gpu: hw_gpu.or(sh_gpu), cpu_source }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_str(dst: &mut [u8], s: &str) {
        let bytes = s.as_bytes();
        let n = bytes.len().min(dst.len().saturating_sub(1));
        dst[..n].copy_from_slice(&bytes[..n]);
    }

    #[test]
    fn hwinfo_parses_cpu_and_gpu_temps_and_ignores_noise() {
        let off_sensor = 44usize;
        let sz_sensor = 264usize;
        let num_sensor = 2usize;
        let off_reading = off_sensor + sz_sensor * num_sensor;
        let sz_reading = 316usize;
        let num_reading = 5usize;
        let mut buf = vec![0u8; off_reading + sz_reading * num_reading];
        buf[0..4].copy_from_slice(b"HWiS");
        buf[20..24].copy_from_slice(&(off_sensor as u32).to_le_bytes());
        buf[24..28].copy_from_slice(&(sz_sensor as u32).to_le_bytes());
        buf[28..32].copy_from_slice(&(num_sensor as u32).to_le_bytes());
        buf[32..36].copy_from_slice(&(off_reading as u32).to_le_bytes());
        buf[36..40].copy_from_slice(&(sz_reading as u32).to_le_bytes());
        buf[40..44].copy_from_slice(&(num_reading as u32).to_le_bytes());

        put_str(&mut buf[off_sensor + 8..off_sensor + 136], "CPU [#0]: Ryzen");
        put_str(&mut buf[off_sensor + sz_sensor + 8..off_sensor + sz_sensor + 136], "GPU [#0]: RTX");

        let add = |buf: &mut [u8], idx: usize, rtype: u32, sidx: u32, label: &str, unit: &str, val: f64| {
            let b = off_reading + idx * sz_reading;
            buf[b..b + 4].copy_from_slice(&rtype.to_le_bytes());
            buf[b + 4..b + 8].copy_from_slice(&sidx.to_le_bytes());
            put_str(&mut buf[b + 12..b + 140], label);
            put_str(&mut buf[b + 268..b + 284], unit);
            buf[b + 284..b + 292].copy_from_slice(&val.to_le_bytes());
        };
        add(&mut buf, 0, 1, 0, "CPU VRM", "°C", 88.0);
        add(&mut buf, 1, 1, 0, "CPU (Tctl/Tdie)", "°C", 61.6);
        add(&mut buf, 2, 1, 1, "GPU Hot Spot Temperature", "°C", 79.0);
        add(&mut buf, 3, 1, 1, "GPU Temperature", "°C", 54.4);
        add(&mut buf, 4, 2, 0, "CPU Package", "V", 50.0); // wrong type

        assert_eq!(parse_hwinfo(&buf), (Some(62), Some(54)));
    }

    #[test]
    fn afterburner_parses_cpu_and_gpu() {
        let header_size = 32usize;
        let entry_size = 1320usize;
        let num_entries = 3usize;
        let mut buf = vec![0u8; header_size + entry_size * num_entries];
        buf[0..4].copy_from_slice(b"MAHM");
        buf[8..12].copy_from_slice(&(header_size as u32).to_le_bytes());
        buf[12..16].copy_from_slice(&(num_entries as u32).to_le_bytes());
        buf[16..20].copy_from_slice(&(entry_size as u32).to_le_bytes());

        let add = |buf: &mut [u8], idx: usize, name: &str, unit: &str, val: f32| {
            let b = header_size + idx * entry_size;
            put_str(&mut buf[b..b + 260], name);
            put_str(&mut buf[b + 260..b + 520], unit);
            buf[b + 1300..b + 1304].copy_from_slice(&val.to_le_bytes());
        };
        add(&mut buf, 0, "GPU1 temperature", "°C", 48.2);
        add(&mut buf, 1, "GPU1 memory temperature", "°C", 72.0);
        add(&mut buf, 2, "CPU temperature", "°C", 57.8);

        assert_eq!(parse_afterburner(&buf), (Some(58), Some(48)));
    }

    #[test]
    fn coretemp_handles_celsius_fahrenheit_and_delta() {
        let mut buf = vec![0u8; 2700];
        buf[1536..1540].copy_from_slice(&2u32.to_le_bytes()); // 2 cores
        buf[1540..1544].copy_from_slice(&1u32.to_le_bytes()); // 1 CPU
        buf[1024..1028].copy_from_slice(&100u32.to_le_bytes()); // TjMax
        buf[1544..1548].copy_from_slice(&52.4f32.to_le_bytes());
        buf[1548..1552].copy_from_slice(&58.6f32.to_le_bytes());
        assert_eq!(parse_coretemp(&buf), Some(59));

        buf[2684] = 1; // Fahrenheit
        buf[1544..1548].copy_from_slice(&122.0f32.to_le_bytes()); // 50°C
        buf[1548..1552].copy_from_slice(&140.0f32.to_le_bytes()); // 60°C
        assert_eq!(parse_coretemp(&buf), Some(60));

        buf[2684] = 0;
        buf[2685] = 1; // Delta to TjMax
        buf[1544..1548].copy_from_slice(&40.0f32.to_le_bytes()); // 60°C
        buf[1548..1552].copy_from_slice(&35.0f32.to_le_bytes()); // 65°C
        assert_eq!(parse_coretemp(&buf), Some(65));
    }

    #[test]
    fn parsers_fail_closed_on_bad_or_truncated_buffers() {
        assert_eq!(parse_hwinfo(&[]), (None, None));
        assert_eq!(parse_hwinfo(b"BAD!\0\0\0\0"), (None, None));
        assert_eq!(parse_afterburner(&[]), (None, None));
        assert_eq!(parse_afterburner(&vec![0u8; 64]), (None, None));
        assert_eq!(parse_coretemp(&[]), None);
        assert_eq!(parse_coretemp(&vec![0u8; 2700]), None);
        let mut fake = vec![0u8; 64];
        fake[0..4].copy_from_slice(b"HWiS");
        fake[36..40].copy_from_slice(&316u32.to_le_bytes());
        fake[40..44].copy_from_slice(&999999u32.to_le_bytes());
        assert_eq!(parse_hwinfo(&fake), (None, None));
    }
}
