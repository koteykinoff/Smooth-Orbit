use crate::{state::*, ui::*};
use serde_json::Value;
use smooth_core::color::rgb;
use std::collections::HashMap;

pub type Servers = (Vec<(String, String, i32, bool)>, String);

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub id: String,
    pub name: String,
    pub level: u8,
    pub note: String,
    pub icon: char,
    pub time: String,
    pub active: bool,
    pub asleep: bool,
}

pub type Cells = Vec<Cell>;

/// Start the Halo installation selected by our installer; an existing Halo
/// process owns the devices and must never be duplicated or interrupted.
pub fn start_bundled_halo() {
    use std::{os::windows::process::CommandExt, process::{Command, Stdio}};
    use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        let mut running = false;
        while ok {
            let n = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..n]).eq_ignore_ascii_case("HaloBattery.exe") { running = true; break; }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        if running { return; }
    }
    let Ok(path) = std::fs::read_to_string(smooth_platform::util::data_dir().join("halo-path.txt")) else { return };
    let path = std::path::Path::new(path.trim());
    if !path.is_absolute() || !path.is_file() || !path.file_name().is_some_and(|s| s.eq_ignore_ascii_case("HaloBattery.exe")) { return; }
    let _ = Command::new(path).current_dir(path.parent().unwrap()).creation_flags(0x08000000)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

#[derive(Default)]
pub struct Devices {
    pub saved: Cells,
    pub refreshing: bool,
    pub cells: Cells,
    /// `id -> saw_inactive`: `true` means the device was already seen offline/asleep after hiding,
    /// so the next time it reports `active = true` it automatically reappears.
    pub hidden: HashMap<String, bool>,
    pub suppressed: usize,
    pub servers: Servers,
    pub page: usize,
    pub busy: bool,
}

// Halo BatteryHistory.Rate uses elapsed active seconds, not wall time.
fn remaining(d: &Value, level: u64) -> Option<f64> {
    let mut pts = Vec::new();
    for p in d["samples"].as_array()? {
        pts.push((p[0].as_f64()?, p[1].as_f64()?));
    }
    if pts.len() < 2 {
        return None;
    }
    let (end, last) = *pts.last()?;
    let used = d["use"].as_f64()?.max(end);
    if used - pts[0].0 < 1800. || pts[0].1 - last < 3. {
        return None;
    }
    if used > end {
        pts.push((used, last));
    }
    let mean = pts.iter().map(|p| p.0).sum::<f64>() / pts.len() as f64;
    let var = pts.iter().map(|p| (p.0 - mean).powi(2)).sum::<f64>();
    let rate = pts.iter().map(|p| (mean - p.0) * (p.1 - last)).sum::<f64>() / var;
    (rate.is_finite() && rate > 0.).then(|| level as f64 / rate)
}

fn charge_keys<'a>(hist: &'a Value, key: &str) -> Vec<&'a str> {
    let Some(map) = hist["devices"].as_object() else { return vec![] };
    if map.contains_key(key) {
        map.keys().find(|k| k.as_str() == key).map(|k| vec![k.as_str()]).unwrap_or_default()
    } else {
        vec![]
    }
}

fn run_charge_rate(pts: &[(f64, f64, f64)]) -> Option<(f64, f64, f64)> {
    let first = *pts.first()?;
    let last = *pts.last()?;
    let elapsed = last.1 - first.0;
    let gain = last.2 - first.2;
    if elapsed < 180.0 || gain < 3.0 {
        return None;
    }
    // Reject voltage-spike jumps (e.g. >= +10% in < 60s between consecutive samples).
    for w in pts.windows(2) {
        if w[1].2 - w[0].2 >= 10.0 && (w[1].0 - w[0].1).max(0.0) < 60.0 {
            return None;
        }
    }
    let mids: Vec<(f64, f64)> = pts.iter().map(|p| (0.5 * (p.0 + p.1), p.2)).collect();
    let span_t = mids.last()?.0 - mids.first()?.0;
    let mut rate = gain / elapsed;
    if mids.len() >= 2 && span_t >= 120.0 {
        let mt = mids.iter().map(|p| p.0).sum::<f64>() / mids.len() as f64;
        let ml = mids.iter().map(|p| p.1).sum::<f64>() / mids.len() as f64;
        let var = mids.iter().map(|p| (p.0 - mt).powi(2)).sum::<f64>();
        if var > 0.0 {
            let slope = mids.iter().map(|p| (p.0 - mt) * (p.1 - ml)).sum::<f64>() / var;
            if slope.is_finite() && slope > 0.0 {
                rate = slope;
            }
        }
    }
    (rate.is_finite() && (0.0015..=0.20).contains(&rate)).then_some((last.1, gain, rate))
}

/// Estimates seconds remaining to reach 100% charge from historical online charging segments in `day-history.json`.
fn charge_remaining(hist: &Value, key: &str, level: u64) -> Option<f64> {
    if level >= 100 {
        return None;
    }
    let mut runs: Vec<(f64, f64, f64)> = Vec::new();
    for k in charge_keys(hist, key) {
        let Some(arr) = hist["devices"][k].as_array() else { continue };
        let mut cur: Vec<(f64, f64, f64)> = Vec::new();
        for x in arr.chunks_exact(4) {
            let (Some(start), Some(end), Some(lvl)) = (x[0].as_f64(), x[1].as_f64(), x[2].as_f64()) else { continue };
            let flags = x[3].as_u64().unwrap_or(0);
            if !(0.0..=100.0).contains(&lvl) || (flags & 19) != 3 {
                if let Some(r) = run_charge_rate(&cur) {
                    runs.push(r);
                }
                cur.clear();
                continue;
            }
            if let Some(prev) = cur.last() {
                if start - prev.1 > 900.0 || lvl < prev.2 {
                    if let Some(r) = run_charge_rate(&cur) {
                        runs.push(r);
                    }
                    cur.clear();
                }
            }
            cur.push((start, end.max(start), lvl));
        }
        if let Some(r) = run_charge_rate(&cur) {
            runs.push(r);
        }
    }
    if runs.is_empty() {
        return None;
    }
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let keep = &runs[runs.len().saturating_sub(6)..];
    let last_idx = keep.len() - 1;
    let mut w_sum = 0.0;
    let mut r_sum = 0.0;
    for (idx, (_, gain, rate)) in keep.iter().enumerate() {
        let w = *gain * if idx == last_idx { 2.0 } else { 1.0 };
        w_sum += w;
        r_sum += w * *rate;
    }
    if w_sum <= 0.0 {
        return None;
    }
    let mean_rate = r_sum / w_sum;
    (mean_rate.is_finite() && mean_rate > 0.0).then(|| ((100 - level) as f64 / mean_rate).clamp(60.0, 24.0 * 3600.0))
}

#[derive(Clone)]
struct ChargeCluster {
    start: f64,
    end: f64,
    charged_sec: f64,
    first_lvl: f64,
    pts: Vec<(f64, f64, f64)>,
}

/// Compensates hardware ADC charging-voltage spikes (e.g. mice jumping +15..30% immediately upon
/// plugging in USB and sitting stuck at 95% until `full: true`). Returns `(estimated_level, eta_sec)`.
fn charge_spike_estimate(hist: &Value, key: &str, raw_level: u64, full: bool, now: u64) -> Option<(u64, Option<f64>)> {
    if full || raw_level >= 100 {
        return None;
    }
    let mut all_pts: Vec<(f64, f64, f64, bool)> = Vec::new();
    for k in charge_keys(hist, key) {
        let Some(arr) = hist["devices"][k].as_array() else { continue };
        for x in arr.chunks_exact(4) {
            let (Some(start), Some(end), Some(lvl)) = (x[0].as_f64(), x[1].as_f64(), x[2].as_f64()) else { continue };
            let flags = x[3].as_u64().unwrap_or(0);
            if !(0.0..=100.0).contains(&lvl) {
                continue;
            }
            let masked = flags & 19;
            if masked == 3 || masked == 1 {
                all_pts.push((start, end.max(start), lvl, masked == 3));
            }
        }
    }
    if all_pts.is_empty() {
        return None;
    }
    all_pts.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

    let mut clusters: Vec<ChargeCluster> = Vec::new();
    for &(start, end, lvl, is_chg) in &all_pts {
        if !is_chg {
            continue;
        }
        let dur = (end - start).max(1.0);
        if let Some(last) = clusters.last_mut().filter(|c| start - c.end <= 120.0) {
            last.end = last.end.max(end);
            last.charged_sec += dur;
            last.pts.push((start, end, lvl));
        } else {
            clusters.push(ChargeCluster { start, end, charged_sec: dur, first_lvl: lvl, pts: vec![(start, end, lvl)] });
        }
    }
    let active = clusters.last()?;
    if now.saturating_sub(active.end as u64) > 900 {
        return None;
    }
    let charged_sec = active.charged_sec + (now as f64 - active.end).clamp(0.0, 60.0);

    let find_pre = |t_start: f64| -> Option<f64> {
        let mut stable = None;
        let mut any = None;
        for &(s, e, lvl, is_chg) in &all_pts {
            if is_chg || s > t_start + 5.0 || e < t_start - 900.0 {
                continue;
            }
            any = Some(lvl);
            if e - s >= 30.0 {
                stable = Some(lvl);
            }
        }
        stable.or(any)
    };
    let find_post = |t_end: f64| -> Option<f64> {
        let mut any = None;
        for &(s, e, lvl, is_chg) in &all_pts {
            if is_chg || s < t_end || s > t_end + 900.0 {
                continue;
            }
            if e - s >= 30.0 {
                return Some(lvl);
            }
            if any.is_none() {
                any = Some(lvl);
            }
        }
        any
    };

    let pre_lvl = match find_pre(active.start) {
        Some(a) => a.min(active.first_lvl),
        None => active.first_lvl,
    };

    let spiked_in_log = active.pts.iter().any(|p| p.0 <= active.start + 90.0 && p.2 >= pre_lvl + 15.0);
    let spiked_live = charged_sec < 180.0 && (raw_level as f64) >= pre_lvl + 15.0;
    if !spiked_in_log && !spiked_live {
        return None;
    }

    let mut w_sum = 0.0;
    let mut r_sum = 0.0;
    for c in &clusters[..clusters.len() - 1] {
        if c.end >= active.start - 300.0 || c.charged_sec < 300.0 {
            continue;
        }
        if let (Some(pre), Some(post)) = (find_pre(c.start), find_post(c.end)) {
            let gain = post - pre;
            if gain > 5.0 {
                let r = gain / c.charged_sec;
                if (0.010..=0.035).contains(&r) {
                    w_sum += gain;
                    r_sum += gain * r;
                }
            }
        }
    }
    let rate_per_sec = if w_sum > 0.0 { r_sum / w_sum } else { 0.0208 };
    let est_lvl = (pre_lvl + charged_sec * rate_per_sec).round().clamp(pre_lvl, 99.0) as u64;
    let eta = (est_lvl < 99).then(|| ((100 - est_lvl) as f64 / rate_per_sec).clamp(60.0, 6.0 * 3600.0));
    Some((est_lvl, eta))
}

fn duration(sec: f64) -> String {
    let min = (sec / 60.).round() as u64;
    match min {
        0 => "≈ <1 мин".into(),
        1..=59 => format!("≈ {min} мин"),
        _ if min % 60 == 0 => format!("≈ {} ч", min / 60),
        _ => format!("≈ {} ч {:02} мин", min / 60, min % 60),
    }
}

#[test]
fn halo_time() {
    let sample = serde_json::json!({"use":3600,"samples":[[0,100],[1800,95],[3600,90]]});
    assert_eq!(duration(remaining(&sample, 90).unwrap()), "≈ 9 ч");
    assert!(remaining(&serde_json::json!({"use":500,"samples":[[0,100],[500,95]]}), 95).is_none());
    assert!(remaining(&serde_json::json!({"use":3600,"samples":[[0,100],[3600,99]]}), 99).is_none());
}

const PAD: char = '\u{E7FC}';
const MOUSE: char = '\u{E962}';
const KEYBOARD: char = '\u{E765}';
const HALO_TTL: u64 = 1800;

/// Active Halo timeout in seconds (`u64::MAX` means never hide sleeping devices).
pub static HALO_TTL_SEC: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(HALO_TTL);

pub fn ttl_from_minutes(min: u32) -> u64 {
    if min == 0 { u64::MAX } else { (min as u64).saturating_mul(60) }
}

fn pad_name(text: &str) -> Option<&'static str> {
    let v = text.to_lowercase();
    if v.contains("dualsense edge") || v.starts_with("ps:0df2:") {
        Some("DualSense Edge")
    } else if v.contains("dualsense") || v.starts_with("ps:0ce6:") {
        Some("DualSense")
    } else {
        None
    }
}

fn canonical_key(key: &str) -> &str {
    key
}

fn kind_icon(kind: &str) -> Option<char> {
    match kind.to_ascii_lowercase().as_str() {
        "headset" | "headphones" | "earbuds" => Some(g::HEADPHONES),
        "mouse" => Some(MOUSE),
        "gamepad" | "controller" => Some(PAD),
        "keyboard" => Some(KEYBOARD),
        _ => None,
    }
}

fn percent_tip(t: &str) -> Option<u8> {
    let prefix = t.split_once('%')?.0.trim_end();
    prefix.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<u8>().ok().filter(|n| *n <= 100)
}

fn tray_tip_inactive(tip: &str) -> bool {
    let t = tip.to_lowercase();
    ["asleep", "last known", "offline", "disconnected", "stale", "сон", "не в сети", "отключ", "последн"]
        .iter()
        .any(|needle| t.contains(needle))
}

impl Devices {
    pub fn hide(&mut self, id: &str) {
        let Some(cell) = self.cells.iter().find(|c| c.id == id) else { return };
        let saw_inactive = !cell.active;
        self.hidden.insert(cell.id.clone(), saw_inactive);
    }

    pub fn unhide_all(&mut self) {
        self.hidden.clear();
    }

    pub fn merge_halo(&mut self, tray: &[smooth_platform::tray::Icon]) {
        let mut rows = self.saved.clone();
        for title in ["DualSense", "DualSense Edge"] {
            let base_id = format!("pad:{title}");
            // Prefer authoritative active entries from status.json over tray icons, and ignore asleep/stale tray ghosts.
            let has_active_saved = self.saved.iter().any(|r| r.active && (r.id == base_id || r.name == title));
            let mut live = std::collections::BTreeMap::new();
            for icon in tray.iter().filter(|i| {
                !i.hidden
                    && i.pin_key.starts_with("app:halobattery:")
                    && pad_name(&i.tip) == Some(title)
                    && !tray_tip_inactive(&i.tip)
            }) {
                if let Some(level) = percent_tip(&icon.tip) {
                    let tip = icon.tip.to_lowercase();
                    let charging = tip.contains("заряжается") || tip.contains("идёт зарядка") || (tip.contains("charging") && !tip.contains("discharging") && !tip.contains("not charging"));
                    live.insert((icon.hwnd, icon.uid), (level, charging));
                }
            }
            if !has_active_saved && !live.is_empty() {
                rows.retain(|r| r.id != base_id && !r.id.starts_with(&format!("{base_id}:")) && r.name != title && !r.name.starts_with(&format!("{title} · ")));
                for &(level, charging) in live.values() {
                    let mut matches = self.saved.iter().filter(|r| (r.id == base_id || r.name == title) && r.level == level);
                    let saved = matches.next().filter(|_| matches.next().is_none() && live.values().filter(|v| v.0 == level).count() == 1);
                    let mut row = saved.cloned().unwrap_or_else(|| Cell {
                        id: base_id.clone(),
                        name: title.to_owned(),
                        level,
                        note: "На связи".into(),
                        icon: PAD,
                        time: "Сбор данных".into(),
                        active: true,
                        asleep: false,
                    });
                    row.id = base_id.clone();
                    row.name = title.to_owned();
                    row.active = true;
                    row.asleep = false;
                    if charging && !row.time.contains("до 100%") && row.time != "Заряжено" {
                        row.time = "Заряжается".into();
                    }
                    rows.push(row);
                }
            }
            let count = rows.iter().filter(|r| r.name == title).count();
            if count > 1 {
                for (i, row) in rows.iter_mut().filter(|r| r.name == title).enumerate() {
                    row.name = format!("{title} · {}", i + 1);
                    row.id = format!("{base_id}:{}", i + 1);
                }
            }
        }

        // Apply temporary-hide state machine: auto-unhide once the device goes inactive and comes back active.
        let mut to_unhide = Vec::new();
        for (hid, saw_inactive) in &mut self.hidden {
            match rows.iter().find(|r| r.id == *hid) {
                None => *saw_inactive = true,
                Some(row) if !row.active => *saw_inactive = true,
                Some(_) if *saw_inactive => to_unhide.push(hid.clone()),
                Some(_) => {}
            }
        }
        for hid in to_unhide {
            self.hidden.remove(&hid);
        }

        let before = rows.len();
        rows.retain(|r| !self.hidden.contains_key(&r.id));
        self.suppressed = before.saturating_sub(rows.len());
        self.cells = rows;
    }
}

#[test]
fn dualsense_ignores_asleep_tray_ghosts() {
    let mk_icon = |hwnd: isize, uid: u32, tip: &str| {
        let mut i = smooth_platform::tray::Icon::default();
        i.hwnd = hwnd;
        i.uid = uid;
        i.pin_key = "app:halobattery:19728".into();
        i.tip = tip.into();
        i
    };
    let ghosts = vec![
        mk_icon(1, 1, "Sony DualSense: 100% (last known value, device asleep)"),
        mk_icon(1, 2, "Sony DualSense: 100% (last known value, device asleep)"),
        mk_icon(1, 3, "Sony DualSense: 100% (last known value, device asleep)"),
        mk_icon(1, 4, "Sony DualSense: 100% (last known value, device asleep)"),
        mk_icon(1, 5, "Sony DualSense: 100% (последнее показание, сон)"),
    ];
    let mut active_tray = ghosts.clone();
    active_tray.push(mk_icon(1, 6, "Sony DualSense: 90%"));

    // 1. 5 offline status entries + 1 real online (90%) + 6 tray icons -> exactly 1 DualSense (90%).
    let status = serde_json::json!({"running":true,"updated_unix":1000,"devices":[
        {"key":"ps:0ce6:111111111111","name":"Sony DualSense","level":100,"online":false},
        {"key":"ps:0ce6:222222222222","name":"Sony DualSense","level":100,"online":false},
        {"key":"ps:0ce6:333333333333","name":"Sony DualSense","level":100,"online":false},
        {"key":"ps:0ce6:444444444444","name":"Sony DualSense","level":100,"online":false},
        {"key":"ps:0ce6:555555555555","name":"Sony DualSense","level":100,"online":false},
        {"key":"ps:0ce6:666666666666","name":"Sony DualSense","level":90,"online":true}
    ]});
    let mut d = Devices::default();
    d.saved = combine(&status, &Value::Null, &Value::Null, 1000);
    d.merge_halo(&active_tray);
    assert_eq!(d.cells.len(), 1);
    assert_eq!((d.cells[0].name.as_str(), d.cells[0].level, d.cells[0].active), ("DualSense", 90, true));

    // 2. 0 online entries + 5 asleep tray icons -> 0 cells.
    let mut d2 = Devices::default();
    d2.merge_halo(&ghosts);
    assert!(d2.cells.is_empty());

    // 3. 2 real online entries + 5 asleep tray icons -> exactly 2 cells.
    let two_online = serde_json::json!({"running":true,"updated_unix":1000,"devices":[
        {"key":"ps:0ce6:aaaaaa","name":"Sony DualSense","level":90,"online":true},
        {"key":"ps:0ce6:bbbbbb","name":"Sony DualSense","level":65,"online":true}
    ]});
    let mut d3 = Devices::default();
    d3.saved = combine(&two_online, &Value::Null, &Value::Null, 1000);
    d3.merge_halo(&active_tray);
    assert_eq!(d3.cells.len(), 2);
    assert_eq!(d3.cells[0].name, "DualSense · 1");
    assert_eq!(d3.cells[1].name, "DualSense · 2");
}

#[test]
fn dualsense_tray() {
    let mut d = Devices::default();
    let mut i = smooth_platform::tray::Icon::default();
    i.pin_key = "app:halobattery:19728".into();
    i.tip = "Sony DualSense · 75 %".into();
    d.saved.push(Cell { id: "pad:DualSense".into(), name: "DualSense".into(), level: 50, note: "".into(), icon: PAD, time: "".into(), active: false, asleep: false });
    d.merge_halo(std::slice::from_ref(&i));
    assert_eq!((d.cells.len(), d.cells[0].level), (1, 75));
    let mut j = i.clone();
    j.tip = "DualSense 40%".into();
    j.hwnd = 2;
    d.merge_halo(&[i, j]);
    assert_eq!(d.cells.len(), 2);
    assert_eq!(d.cells[1].level, 40);
    assert_eq!(percent_tip("DualSense 150%"), None);
    assert_eq!(pad_name("ps:0ce6:example"), Some("DualSense"));
}

#[test]
fn pad_sources() {
    let history = serde_json::json!({"devices":{
        "ps:0ce6:old":[1,200,100,7,200,201,-1,5],
        "ps:0ce6:other":[1,240,20,5],
        "ps:0ce6:usb-new":[1,500,50,7],
        "ps:0ce6:radio":[1,499,50,5]
    }});
    let saved = combine(&Value::Null, &Value::Null, &history, 510);
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|r| r.level == 50));
    let status = serde_json::json!({"running":true,"updated_unix":509,"devices":[
        {"key":"ps:0ce6:new","level":80,"online":true},
        {"key":"ps:0ce6:old","level":20,"online":false}
    ]});
    let one = combine(&status, &Value::Null, &history, 510);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].level, 80);
    let mut d = Devices::default();
    d.saved = saved;
    let mut icon = smooth_platform::tray::Icon::default();
    icon.pin_key = "app:halobattery:1".into();
    icon.tip = "DualSense 90%".into();
    d.merge_halo(&[icon.clone(), icon]);
    assert_eq!(d.cells.len(), 1);
}

#[test]
fn pad_preserves_estimate() {
    let mut d = Devices::default();
    let hist = serde_json::json!({"devices":{"ps:0ce6:one":{"use":3600,"samples":[[0,50],[3600,40]]}}});
    let day = serde_json::json!({"devices":{"ps:0ce6:one":[1,500,40,5]}});
    d.saved = combine(&Value::Null, &hist, &day, 620);
    let mut i = smooth_platform::tray::Icon::default();
    i.pin_key = "app:halobattery:1".into();
    i.tip = "DualSense 40%".into();
    d.merge_halo(std::slice::from_ref(&i));
    assert_eq!(d.cells[0].note, "2 мин назад");
    assert_eq!(d.cells[0].time, "≈ 4 ч");
    let mut j = i.clone();
    j.hwnd = 10;
    d.merge_halo(&[i.clone(), j]);
    assert_eq!(d.cells.len(), 2);
    assert!(d.cells.iter().all(|r| r.time == "Сбор данных"));
    i.tip = "DualSense 40% · Charging".into();
    d.merge_halo(&[i]);
    assert_eq!(d.cells[0].time, "Заряжается");
}

pub fn request_refresh() -> bool {
    use windows::Win32::{Foundation::{HWND, LPARAM, WPARAM}, UI::WindowsAndMessaging::*};
    unsafe extern "system" fn visit(h: HWND, p: LPARAM) -> windows::core::BOOL {
        let mut buf = [0u16; 80];
        let n = GetClassNameW(h, &mut buf);
        if String::from_utf16_lossy(&buf[..n as usize]).starts_with("HaloBattery.Tray.")
            && smooth_platform::util::process_path(smooth_platform::wins::pid(h)).is_some_and(|path| path.to_ascii_lowercase().ends_with(r"\halobattery.exe"))
        {
            // Post to every HaloBattery tray window so multi-device receivers all wake and repoll.
            if PostMessageW(Some(h), 0x219, WPARAM(7), LPARAM(0)).is_ok() {
                *(p.0 as *mut bool) = true;
            }
        }
        true.into()
    }
    let mut sent = false;
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut sent as *mut bool as isize));
    }
    sent
}

pub fn cells() -> Cells {
    cells_with_ttl(HALO_TTL_SEC.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn cells_with_ttl(ttl_sec: u64) -> Cells {
    let roaming = std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r"AppData\Roaming"));
    let root = roaming.join("HaloBattery");
    let read = |name: &str| std::fs::read(root.join(name)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let status = read("status.json");
    let history = read("history.json");
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let day = read("day-history.json");
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    collect_cells(&status, &history, &day, now, seen.get_or_insert_with(Seen::new), ttl_sec)
}

type Seen = HashMap<String, u64>;

fn last_online_in_day(hist: &Value, key: &str) -> Option<u64> {
    let keys: &[&str] = std::slice::from_ref(&key);
    let mut latest = None;
    for k in keys {
        if let Some(x) = hist["devices"][*k]
            .as_array()
            .and_then(|a| a.chunks_exact(4).rev().find(|x| x[2].as_u64().is_some_and(|n| n <= 100) && x[3].as_u64().unwrap_or(0) & 17 == 1))
        {
            let t = x[1].as_f64().unwrap_or_default() as u64;
            latest = Some(latest.map_or(t, |cur: u64| cur.max(t)));
        }
    }
    latest
}

#[cfg(test)]
fn combine(status: &Value, history: &Value, hist: &Value, now: u64) -> Cells {
    collect_cells(status, history, hist, now, &mut Seen::new(), HALO_TTL)
}

fn collect_cells(status: &Value, history: &Value, hist: &Value, now: u64, seen: &mut Seen, ttl_sec: u64) -> Cells {
    seen.retain(|_, t| now.saturating_sub(*t) < ttl_sec);
    let mut out: Cells = vec![];
    let mut keys: Vec<(String, u64)> = vec![];
    let mut add = |key: &str, name: &str, kind: &str, l: &Value, t: u64, mode: &str, asleep: bool, active: bool, charging: bool, full: bool, eta: Option<f64>, predict: bool| {
        let Some(mut n) = l.as_u64().filter(|v| *v <= 100) else { return };
        let age = now.saturating_sub(t);
        if age >= ttl_sec {
            return;
        }
        let canonical = canonical_key(key);
        let index = keys.iter().position(|(k, _)| k == canonical);
        if index.is_some_and(|i| keys[i].1 >= t) {
            return;
        }
        let (id, title, icon) = if let Some(title) = pad_name(key).or_else(|| pad_name(name)) {
            (format!("pad:{title}"), title, PAD)
        } else {
            let title = if name.trim().is_empty() { key } else { name.trim() };
            let icon = kind_icon(kind).unwrap_or_else(|| {
                let label = format!("{key} {title}").to_lowercase();
                if ["headset", "headphone", "earbud", "astro:", "наушник", "гарнитур"].iter().any(|s| label.contains(s)) {
                    g::HEADPHONES
                } else if ["mouse", "мышь", "мышк", "pulsar:", "lamzu:"].iter().any(|s| label.contains(s)) {
                    MOUSE
                } else {
                    g::BATTERY[7]
                }
            });
            (canonical.to_owned(), title, icon)
        };
        let info = if age >= 3600 {
            format!("{} ч назад", age / 3600)
        } else if age < 45 {
            mode.into()
        } else if age < 60 {
            if asleep {
                "Сон · < 1 мин назад".into()
            } else {
                "< 1 мин назад".into()
            }
        } else if asleep {
            format!("Сон · {} мин назад", age / 60)
        } else {
            format!("{} мин назад", age / 60)
        };
        let time = if charging {
            if full || n >= 100 {
                if full {
                    n = 100;
                }
                "Заряжено".into()
            } else if let Some((est_n, est_eta)) = charge_spike_estimate(hist, key, n, full, now) {
                n = est_n;
                est_eta.map(|sec| format!("{} до 100%", duration(sec))).unwrap_or_else(|| "Почти заряжено".into())
            } else if let Some(sec) = charge_remaining(hist, key, n) {
                format!("{} до 100%", duration(sec))
            } else {
                String::new()
            }
        } else if predict {
            eta.or_else(|| remaining(&history["devices"][key], n)).map(duration).unwrap_or_else(|| "Нет прогноза".into())
        } else {
            String::new()
        };
        let (info, time) = if icon == PAD {
            let stamp = if age < 45 { "Только что".to_string() } else { info };
            let text = if mode.starts_with("Заряд") {
                if time.is_empty() { "Заряжается".into() } else { time }
            } else if time == "Нет прогноза" {
                "Сбор данных".into()
            } else if time.is_empty() {
                mode.to_owned()
            } else {
                time
            };
            (stamp, text)
        } else {
            (info, time)
        };
        let row = Cell { id, name: title.to_owned(), level: n as u8, note: info, icon, time, active, asleep };
        if let Some(i) = index {
            keys[i].1 = t;
            out[i] = row;
        } else {
            keys.push((canonical.to_owned(), t));
            out.push(row);
        }
    };
    let live = status["running"] == true && status["devices"].is_array() && now.saturating_sub(status["updated_unix"].as_f64().unwrap_or_default() as u64) < 120;
    if status["running"] == true {
        for d in status["devices"].as_array().into_iter().flatten() {
            if pad_name(d["key"].as_str().unwrap_or("")).or_else(|| pad_name(d["name"].as_str().unwrap_or(""))).is_some()
                && (!live || d["online"] != true || d["polling_stale"] == true)
            {
                continue;
            }
            // The export timestamp advances for offline devices too.
            let Some(key) = d["key"].as_str() else { continue };
            let canonical = canonical_key(key);
            let asleep = d["asleep"] == true;
            let active = d["online"] == true && !asleep && d["polling_stale"] != true;
            let stamp = status["updated_unix"].as_f64().unwrap_or_default() as u64;
            if active && now.saturating_sub(stamp) < ttl_sec && d["level"].as_u64().is_some_and(|n| n <= 100) {
                seen.insert(canonical.to_owned(), stamp.min(now));
            }
            let from_day = last_online_in_day(hist, key);
            let last = match (seen.get(canonical).copied(), from_day) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            let Some(last) = last else { continue };
            if now.saturating_sub(last) >= ttl_sec {
                continue;
            }
            if from_day.is_some_and(|b| b == last) {
                seen.entry(canonical.to_owned()).or_insert(last);
            }
            add(
                key,
                d["name"].as_str().unwrap_or(""),
                d["kind"].as_str().unwrap_or(""),
                &d["level"],
                last,
                if asleep {
                    "Сон"
                } else if d["online"] != true || d["polling_stale"] == true {
                    "Последнее показание"
                } else if d["charging"] == true {
                    "Заряжается"
                } else {
                    "На связи"
                },
                asleep,
                active,
                d["charging"] == true && d["online"] == true && !asleep && d["polling_stale"] != true,
                d["full"] == true,
                d["seconds_left"].as_f64(),
                d["charging"] != true && d["charging_known"] == true && d["approx"].is_null(),
            );
        }
    }
    // Only use the latest cohort of valid readings for controllers. USB and radio
    // keys can change during reconnection. Never resurrect a superseded level.
    let mut latest = HashMap::new();
    if let Some(map) = hist["devices"].as_object() {
        for (k, v) in map {
            if let Some(name) = pad_name(k) {
                if let Some(x) = v.as_array().and_then(|a| a.chunks_exact(4).next_back()) {
                    if x[2].as_u64().is_some_and(|n| n <= 100) && x[3].as_u64().unwrap_or(0) & 17 == 1 {
                        let last = latest.entry(name).or_insert(0u64);
                        *last = (*last).max(x[1].as_f64().unwrap_or_default() as u64);
                    }
                }
            }
        }
    }
    if let Some(map) = hist["devices"].as_object() {
        for (k, v) in map {
            if let Some(name) = pad_name(k) {
                if live {
                    continue;
                }
                let Some(x) = v.as_array().and_then(|a| a.chunks_exact(4).next_back()) else { continue };
                let t = x[1].as_f64().unwrap_or_default() as u64;
                if x[2].as_u64().is_none() || x[3].as_u64().unwrap_or(0) & 17 != 1 || latest.get(name).is_none_or(|last| last.saturating_sub(t) > 30) {
                    continue;
                }
            }
            if let Some(x) = v.as_array().and_then(|a| a.chunks_exact(4).rev().find(|x| x[2].as_u64().is_some() && x[3].as_u64().unwrap_or(0) & 17 == 1)) {
                add(
                    k,
                    "",
                    "",
                    &x[2],
                    x[1].as_f64().unwrap_or_default() as u64,
                    if x[3].as_u64().unwrap_or(0) & 2 != 0 { "Зарядка · по истории" } else { "История Halo" },
                    false,
                    false,
                    x[3].as_u64().unwrap_or(0) & 2 != 0,
                    false,
                    None,
                    x[3].as_u64().unwrap_or(0) & 14 == 4,
                );
            }
        }
    }
    out
}

pub fn halo(ui: &mut Ui) {
    let c = ui.c;
    let d = &ui.st.devices;
    let mut a = ui.p.area().inset(18., 18.);
    let mut h = a.cut_top(35.);
    let button = h.cut_right(33.);
    if d.refreshing {
        ui.center("…", button, 18., 600, c.accent);
    } else {
        ui.icon_button(button, g::RESTART, "Обновить устройства", Act::RefreshHalo).tip = Some("Обновить устройства".into());
    }
    h.cut_right(5.);
    ui.right(&format!("Устройства · {}", d.cells.len()), h.cut_right(105.), 12., 400, c.dim);
    ui.text("Halo Battery", h, 18., 600, c.text);
    if d.suppressed > 0 {
        let mut foot = a.cut_bottom(28.);
        ui.button(foot.cut_right(86.), None, "Показать", Kind::Quiet, Act::HaloUnhide);
        ui.text(&format!("Скрыто: {}", d.suppressed), foot, 12., 400, c.dim);
        a.cut_bottom(6.);
    }
    if d.cells.is_empty() {
        ui.center("Нет активных устройств", a, 14., 400, c.dim);
    }
    for cell in &d.cells {
        let mut r = a.cut_top(78.).inset(0., 3.);
        ui.card(r);
        r = r.inset(14., 9.);
        let base_tint = if cell.level <= 20 { c.accent } else { rgb(0x54DDA0) };
        let tint = if cell.active { base_tint } else { base_tint.alpha(0.65) };
        ui.p.icon(cell.icon, r.cut_left(32.), 21., tint);
        r.cut_left(8.);
        let mut row = r.cut_top(23.);
        ui.icon_button(row.cut_right(26.).center(24., 24.), g::CLOSE, "Скрыть до подключения", Act::HaloHide(cell.id.clone())).tip =
            Some("Скрыть до подключения".into());
        row.cut_right(4.);
        ui.right(&format!("{}%", cell.level), row.cut_right(52.), 16., 600, if cell.active { c.text } else { c.dim });
        ui.text(&cell.name, row, 14., 600, if cell.active { c.text } else { c.dim });
        let mut meta = r.cut_top(18.);
        if !cell.time.is_empty() {
            let charging = cell.time == "Заряжается" || cell.time == "Заряжено" || cell.time == "Почти заряжено" || cell.time.contains("до 100%");
            let tw = (ui.p.measure(&cell.time, 11.5, 600) + 6.0).min(156.0);
            ui.right(&cell.time, meta.cut_right(tw), 11.5, 600, if charging { tint } else if cell.time == "Сбор данных" { c.dim } else { c.text });
        }
        ui.text(&cell.note, meta, 11.5, 400, c.dim);
        r.cut_top(6.);
        let mut line = r.cut_top(4.);
        ui.p.fill(line, 2., c.track);
        line.w *= cell.level as f32 / 100.;
        ui.p.fill(line, 2., tint);
    }
}

pub fn vpn(ui: &mut Ui) {
    use crate::incy::Vpn;
    let c = ui.c;
    let d = &ui.st.devices;
    let mut a = ui.p.area().inset(18., 18.);
    let mut h = a.cut_top(36.);
    let on = ui.st.vpn == Vpn::On;
    ui.button(h.cut_right(114.), None, match ui.st.vpn { Vpn::Pending => "Секунду…", Vpn::On => "Отключить", Vpn::Off => "Включить", _ => "Переключить" }, if on { Kind::Normal } else { Kind::Primary }, Act::Incy);
    h.cut_right(6.);
    ui.button(h.cut_right(82.), None, if d.busy { "…" } else { "Пинг" }, Kind::Normal, Act::Devices("ping".into()));
    ui.p.icon(g::SHIELD, h.cut_left(28.), 20., if on { rgb(0x54DDA0) } else { c.dim });
    ui.text(" Incy VPN", h, 17., 600, c.text);
    let (rows, note) = &d.servers;
    ui.text(if note.is_empty() { "Выбор перезапустит Incy и прервёт соединение" } else { note }, a.cut_top(38.), 12., 400, c.dim);
    for (id, name, t, chosen) in rows.iter().skip(d.page * 8).take(8) {
        let mut r = a.cut_top(40.).inset(0., 1.);
        if *chosen {
            ui.p.fill(r, 12., c.accent.alpha(0.13));
        } else {
            ui.spot(r, name, 10., Act::Devices(id.clone()));
        }
        r = r.inset(10., 0.);
        let dot = r.cut_left(20.);
        if *chosen {
            ui.p.circle(dot.cx() - 3., dot.cy(), 3.5, c.accent);
        }
        let value = match *t {
            -1 => "таймаут".into(),
            0 => if *chosen { "выбран" } else { "—" }.into(),
            _ => format!("{t} мс"),
        };
        ui.right(&value, r.cut_right(72.), 12., 500, if (1..100).contains(t) { rgb(0x54DDA0) } else { c.dim });
        ui.text(name, r, 13.5, 500, c.text);
    }
    let mut foot = a.cut_bottom(32.);
    ui.icon_button(foot.cut_right(34.), g::RIGHT, "Далее", Act::Devices("next".into()));
    ui.right(&format!("{} / {}", d.page + 1, rows.len().div_ceil(8).max(1)), foot.cut_right(60.), 13., 500, c.text);
    ui.icon_button(foot.cut_right(34.), g::LEFT, "Назад", Act::Devices("prev".into()));
    ui.text(&format!("Серверы · {}    /    TCP", rows.len()), foot, 12., 400, c.dim);
}

#[test]
fn halo_idle_expiry() {
    for flag in ["offline", "polling_stale", "asleep"] {
        let mut seen = Seen::new();
        let mut status = serde_json::json!({"running":true,"updated_unix":1000,"devices":[{"key":"x","name":"Xbox","online":true,"level":100}]});
        let day = serde_json::json!({"devices":{"x":[900,1000,100,5,1000,2800,100,0]}});
        let mut check = |s: &Value, t| collect_cells(s, &Value::Null, &day, t, &mut seen, HALO_TTL).len();
        assert_eq!(check(&status, 1000), 1);
        let live = status.clone();
        if flag == "offline" {
            status["devices"][0]["online"] = false.into()
        } else {
            status["devices"][0][flag] = true.into()
        }
        status["updated_unix"] = 2799.into();
        assert_eq!(check(&status, 2799), 1);
        // Cold restart with empty Seen cache still recovers sleeping device within 30 min from day-history.json.
        assert_eq!(combine(&status, &Value::Null, &day, 2799).len(), 1);
        status["updated_unix"] = 2800.into();
        assert_eq!(check(&status, 2800), 0);
        assert_eq!(check(&live, 2800), 0);
        assert_eq!(combine(&status, &Value::Null, &day, 2800).len(), 0);
        let mut back = live;
        back["updated_unix"] = 2801.into();
        assert_eq!(check(&back, 2801), 1);
    }
}

#[test]
fn halo_never_expire_keeps_sleeping_device() {
    let mut seen = Seen::new();
    let status = serde_json::json!({"running":true,"updated_unix":10000,"devices":[{"key":"m","name":"Mouse","online":true,"asleep":true,"level":70}]});
    let day = serde_json::json!({"devices":{"m":[900,1000,70,5]}});
    let rows = collect_cells(&status, &Value::Null, &day, 10000, &mut seen, u64::MAX);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].asleep);
    assert_eq!(collect_cells(&status, &Value::Null, &day, 10000, &mut seen, HALO_TTL).len(), 0);
}

#[test]
fn manual_hide_until_reconnect() {
    let cell = |id: &str, name: &str, level: u8, active: bool| Cell {
        id: id.into(),
        name: name.into(),
        level,
        note: if active { "На связи" } else { "Сон · 10 мин назад" }.into(),
        icon: MOUSE,
        time: String::new(),
        active,
        asleep: !active,
    };

    // 1. Hiding an already-asleep device hides it immediately and unhides it when it wakes up.
    let mut d = Devices::default();
    d.saved = vec![cell("m1", "Mouse", 70, false), cell("h1", "Headset", 50, true)];
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 2);
    d.hide("m1");
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 1);
    assert_eq!(d.cells[0].id, "h1");
    assert_eq!(d.suppressed, 1);
    // Still asleep -> stays hidden.
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 1);
    // Wakes up -> auto-unhides.
    d.saved[0].active = true;
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 2);
    assert_eq!(d.suppressed, 0);

    // 2. Hiding an active device keeps it hidden while continuously active, then unhides after disconnect+reconnect.
    d.hide("h1");
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 1);
    assert_eq!(d.suppressed, 1);
    // Still active -> stays hidden.
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 1);
    // Disconnects -> saw_inactive flips to true.
    d.saved[1].active = false;
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 1);
    // Reconnects -> auto-unhides.
    d.saved[1].active = true;
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 2);
    assert_eq!(d.suppressed, 0);

    // 3. unhide_all restores hidden devices immediately.
    d.hide("m1");
    d.hide("h1");
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 0);
    assert_eq!(d.suppressed, 2);
    d.unhide_all();
    d.merge_halo(&[]);
    assert_eq!(d.cells.len(), 2);
    assert_eq!(d.suppressed, 0);
}

#[test]
fn different_peripherals_keep_their_own_names() {
    let input = serde_json::json!({"running":true,"updated_unix":1000,"devices":[
        {"key":"mouse:0001","name":"Mouse A","online":true,"level":71},
        {"key":"mouse:0002","name":"Mouse B","online":true,"level":22},
        {"key":"headset:0003","name":"Headset C","online":true,"level":39},
        {"key":"other","name":"Keyboard D","online":true,"level":0},
        {"key":"unknown","online":true,"level":55}
    ]});
    let rows = combine(&input, &Value::Null, &Value::Null, 1000);
    assert_eq!(rows.iter().map(|r| (r.name.as_str(), r.level)).collect::<Vec<_>>(), vec![("Mouse A", 71), ("Mouse B", 22), ("Headset C", 39), ("Keyboard D", 0), ("unknown", 55)]);
}

#[test]
fn halo_charge_time() {
    let day = serde_json::json!({"devices":{
        "headset:01":[100,200,50,3, 200,400,54,3, 400,600,58,3, 600,768,62,3],
        "flat":[100,400,96,3, 400,700,96,3],
        "short":[100,200,40,3, 200,250,45,3],
        "tiny":[100,500,40,3, 500,900,42,3]
    }});
    let sec = charge_remaining(&day, "headset:01", 62).unwrap();
    let min = sec / 60.0;
    assert!((25.0..=45.0).contains(&min), "unexpected charge eta: {min:.1} min");
    assert!(charge_remaining(&day, "headset:01", 100).is_none());
    assert!(charge_remaining(&day, "flat", 96).is_none());
    assert!(charge_remaining(&day, "short", 45).is_none());
    assert!(charge_remaining(&day, "tiny", 42).is_none());

    let status = serde_json::json!({"running":true,"updated_unix":770,"devices":[
        {"key":"headset:01","name":"Headset","online":true,"charging":true,"charging_known":true,"level":62}
    ]});
    let rows = combine(&status, &Value::Null, &day, 770);
    let hs = rows.iter().find(|r| r.id == "headset:01").unwrap();
    assert_eq!(hs.note, "Заряжается");
    assert!(hs.time.starts_with("≈ ") && hs.time.ends_with(" до 100%"), "got {:?}", hs.time);

    let full = serde_json::json!({"running":true,"updated_unix":770,"devices":[
        {"key":"headset:01","name":"Headset","online":true,"charging":true,"charging_known":true,"level":100}
    ]});
    let full_rows = combine(&full, &Value::Null, &day, 770);
    assert_eq!(full_rows.iter().find(|r| r.id == "headset:01").unwrap().time, "Заряжено");
}

#[test]
fn halo_charge_spike_compensation() {
    let day = serde_json::json!({"devices":{
        "mouse:01":[1000,1364,65,5, 1364,1373,65,4, 1373,1374,70,7, 1374,1394,95,7, 1394,1397,80,7, 1397,1459,95,7]
    }});
    assert!(charge_remaining(&day, "mouse:01", 95).is_none());

    let status = serde_json::json!({"running":true,"updated_unix":1460,"devices":[
        {"key":"mouse:01","name":"Mouse","online":true,"charging":true,"full":false,"charging_known":true,"level":95}
    ]});
    let rows = combine(&status, &Value::Null, &day, 1460);
    let m = rows.iter().find(|r| r.id == "mouse:01").unwrap();
    assert!((65..=69).contains(&m.level), "expected compensated level ~67%, got {}%", m.level);
    assert!(m.time.contains("до 100%") && !m.time.contains("3 мин"), "unexpected eta: {:?}", m.time);

    let later_day = serde_json::json!({"devices":{
        "mouse:01":[1000,1364,65,5, 1364,1373,65,4, 1373,1374,70,7, 1374,2274,95,7]
    }});
    let later_status = serde_json::json!({"running":true,"updated_unix":2274,"devices":[
        {"key":"mouse:01","name":"Mouse","online":true,"charging":true,"full":false,"charging_known":true,"level":95}
    ]});
    let later_rows = combine(&later_status, &Value::Null, &later_day, 2274);
    let m2 = later_rows.iter().find(|r| r.id == "mouse:01").unwrap();
    assert!((82..=86).contains(&m2.level), "expected ~84% after 15m, got {}%", m2.level);

    let done = serde_json::json!({"running":true,"updated_unix":2300,"devices":[
        {"key":"mouse:01","name":"Mouse","online":true,"charging":true,"full":true,"charging_known":true,"level":95}
    ]});
    let done_rows = combine(&done, &Value::Null, &later_day, 2300);
    let m3 = done_rows.iter().find(|r| r.id == "mouse:01").unwrap();
    assert_eq!((m3.level, m3.time.as_str()), (100, "Заряжено"));

    let smooth_day = serde_json::json!({"devices":{
        "headset:01":[100,200,50,3, 200,400,54,3, 400,600,58,3, 600,768,62,3]
    }});
    assert!(charge_spike_estimate(&smooth_day, "headset:01", 62, false, 770).is_none());
}
