//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Island, Meter, MeterLayout, MeterStyle, TempShow};
use smooth_core::date::{countdown, minutes, span, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 42.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn island_height(st: &State) -> f32 {
    st.cfg.meters.bar_height.clamp(smooth_core::config::Meters::BAR_H_MIN, smooth_core::config::Meters::BAR_H_MAX)
}
pub fn pill_height_base(st: &State) -> f32 {
    (island_height(st) + 6.0).max(38.0)
}
pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let base_h = island_height(st);
    let h = if i == Island::Pill {
        pill_height(st)
    } else if i == Island::Stash && st.shot.is_some() {
        pill_height_base(st)
    } else {
        base_h
    };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0_f32.max(pill_height_base(st) + 12.0),
        _ => pill_height_base(st),
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = if i != Island::Apps { Act::Open(What::Menu(Menu::Island(i))) } else { Act::Open(What::Menu(Menu::Bar)) };
        s.detail = detail(st, i);
        if i==Island::Stash {
            s.take=st.shot.map(|s|s.id).or(st.flash.map(|f|f.0)).filter(|id|st.stash.get(*id).is_some());
            s.alt=Act::Toggle(What::Clips);
        }
        // Without words on it, it says them when pointed at.
        s.tip = if i==Island::Vpn {Some(st.vpn.tip().into())} else if i==Island::Sync {Some(if st.sync_state==1 {"Открываю Syncthing…"}else{"Syncthing"}.into())} else if matches!(i, Island::Halo | Island::Cpu | Island::Memory | Island::Gpu | Island::Disk | Island::Network) {(!s.detail.is_empty()).then(|| s.detail.clone())} else {(i == Island::Ai && matches!(st.cfg.ai.detail, Detail::Rings | Detail::Numbers)).then(|| s.detail.clone())};
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

fn meter_detail(st: &State, m: Meter) -> String {
    let s = &st.stats;
    match m {
        Meter::Memory if s.mem_total > 0 => format!("RAM {} ({})", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Meter::Memory => "RAM —".into(),
        Meter::Cpu => match (st.cfg.meters.cpu_temp != TempShow::Off, s.cpu_temp) {
            (true, Some(t)) => format!("CPU {} · {t}°C", percent(s.cpu)),
            _ => format!("CPU {}", percent(s.cpu)),
        },
        Meter::Gpu => match (s.gpu, st.cfg.meters.gpu_temp != TempShow::Off, s.gpu_temp) {
            (Some(v), true, Some(t)) => format!("GPU {v}% · {t}°C"),
            (Some(v), _, _) => format!("GPU {v}%"),
            (None, true, Some(t)) => format!("GPU {t}°C"),
            (None, _, _) => "GPU —".into(),
        },
        Meter::Network => format!("↓ {} · ↑ {}", speed(s.down), speed(s.up)),
        Meter::Disk => {
            let d = if st.cfg.meters.disk_mode == DiskShows::Free {
                s.disks.first()
            } else {
                s.disks.iter().max_by(|a, b| a.busy.total_cmp(&b.busy))
            };
            d.map_or_else(|| tr("Disks").into(), |d| match st.cfg.meters.disk_mode {
                DiskShows::Free => format!("{}: {} {}", d.letter, bytes(d.free), tr("free")),
                DiskShows::Activity => format!("{}: {} {}", d.letter, percent(d.busy), tr("active")),
            })
        }
    }
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    match i {
        Island::Cpu if st.cfg.meters.mode == MeterLayout::Combined => st
            .cfg
            .meters
            .enabled_in_order()
            .into_iter()
            .map(|m| meter_detail(st, m))
            .collect::<Vec<_>>()
            .join(" · "),
        Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network => {
            Meter::from_island(i).map_or_else(String::new, |m| meter_detail(st, m))
        }
        Island::Ai => {
            let all: Vec<_> = on_bar(st)
                .map(|(p, w, sub)| {
                    let main_txt = percent(st.cfg.ai.shown(w.used / 100.0));
                    match sub.filter(|_| st.cfg.ai.dual_rings) {
                        Some(s) => format!("{} {main_txt} ({})", p.name, percent(st.cfg.ai.shown(s.used / 100.0))),
                        None => format!("{} {main_txt}", p.name),
                    }
                })
                .collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::Halo => st.devices.cells.iter().map(|d| format!("{} {}%", d.name, d.level)).collect::<Vec<_>>().join(" · "),
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::About => Act::Open(What::Settings(Page::About)),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Player)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => Some((
            if st.cfg.meters.mode == MeterLayout::Combined { tr("System widget") } else { tr("Processor") }.to_string(),
            Act::Toggle(What::Widget(Island::Cpu)),
        )),
        Island::Gpu => w("Graphics processor"),
        Island::Vpn => w("Incy VPN"),Island::Stash=>Some(("Stash".into(),if st.shot.is_some(){Act::Open(What::Shot)}else{Act::Toggle(What::Clips)})),
        Island::Halo=>w("Halo Battery"),
        Island::Sync => Some(("Открыть Syncthing".into(),Act::SyncNow)),
        Island::Files => Some(("LocalSend · Отправка и приём".into(),Act::Parcel("dashboard".into()))),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Status | Island::Apps | Island::Tray => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it and an optional secondary window (e.g. 5h).
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window, Option<smooth_core::usage::Window>)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts
        .iter()
        .zip(seats)
        .filter(|x| x.1 == smooth_core::config::Seat::Bar)
        .filter_map(|(p, _)| {
            let (main_w, sub_w) = p.pair(st.cfg.ai.number, utc(st))?;
            Some((p, main_w, sub_w))
        })
}

// A dual-fan graphics card, drawn in DIPs at the same weight as the CPU glyph.
pub(super) fn gpu_icon(ui: &Ui, r: Rect, col: Color) {
    let (x, y) = (r.cx() - 9.0, r.cy() - 6.0);
    ui.p.stroke(rect(x + 1.5, y + 1.0, 16.0, 9.5), 1.8, 1.1, col);
    for dx in [6.0, 13.0] {
        ui.p.stroke(rect(x + dx - 2.4, y + 3.35, 4.8, 4.8), 2.4, 1.0, col);
        ui.p.circle(x + dx, y + 5.75, 0.68, col);
    }
    ui.p.fill(rect(x + 1.0, y - 0.5, 1.1, 13.0), 0.5, col);
    ui.p.fill(rect(x + 4.0, y + 11.5, 7.0, 1.1), 0.5, col);
    ui.p.fill(rect(x + 12.0, y + 11.5, 2.2, 1.1), 0.5, col);
}

pub(super) fn samples(history: &std::collections::VecDeque<f32>, n: usize) -> Vec<f32> {
    let mut values = vec![0.0; n.saturating_sub(history.len())];
    values.extend(history.iter().skip(history.len().saturating_sub(n)).copied());
    values
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn ai_color(name: &str, c: &Palette, v: f32) -> Color {
    if v >= 0.80 {
        return c.bad;
    }
    let n = name.to_ascii_lowercase();
    if n.contains("codex") || n.contains("openai") || n.contains("chatgpt") {
        smooth_core::color::rgb(0x19C37D)
    } else if n.contains("antigravity") || n.contains("gemini") || n.contains("google") {
        smooth_core::color::rgb(0x4C8DFF)
    } else if n.contains("claude") || n.contains("anthropic") {
        smooth_core::color::rgb(0xD97757)
    } else if n.contains("cursor") {
        smooth_core::color::rgb(0x38BDF8)
    } else if n.contains("copilot") || n.contains("github") {
        smooth_core::color::rgb(0xA78BFA)
    } else if n.contains("opencode") {
        smooth_core::color::rgb(0xF59E0B)
    } else {
        c.accent
    }
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
pub fn temp_color(c: &Palette, t: u32) -> Color {
    if t >= 85 {
        c.bad
    } else if t >= 72 {
        c.warn
    } else {
        c.text
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    visible_pins(&st.cfg.bar.tray_pins, &st.tray)
}

// HaloBattery creates a different owner window per device but reuses the notification ID.
fn visible_pins<'a>(keys: &'a [String], tray: &'a [smooth_platform::tray::Icon]) -> impl Iterator<Item = usize> + 'a {
    keys.iter().flat_map(move |key| {
        let limit = if key.starts_with("app:halobattery:") { usize::MAX } else { 1 };
        tray.iter().enumerate().filter_map(move |(i,t)| (t.available() && t.pin_key == *key).then_some(i)).take(limit)
    })
}

#[test]
fn halobattery_three_devices() {
    let keys = vec![String::from("app:chat:1"), String::from("app:halobattery:19728")];
    let mut icons = Vec::new();
    for (i,k) in [1,0,1,1,0].into_iter().enumerate() {
        let mut t = smooth_platform::tray::Icon::default();
        t.hwnd = i as isize + 1;
        t.pin_key = keys[k].clone();
        t.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        icons.push(t);
    }
    assert_eq!(visible_pins(&keys,&icons).collect::<Vec<_>>(), [1,0,2,3]);
    icons[2].hidden = true;
    assert_eq!(visible_pins(&keys,&icons).collect::<Vec<_>>(), [1,0,3]);
    assert_eq!(visible_pins(&keys[..1],&icons).collect::<Vec<_>>(), [1]);
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st,st.pill()),
        Island::Stash=>{
            if st.shot.is_some(){return pill(f,st,Pill::Shot)}
            if let Some(item)=st.flash.and_then(|f|st.stash.get(f.0)){
                use smooth_core::stash::StashKind;
                let label=match &item.kind{
                    StashKind::Files(_)=>"Файлы",StashKind::Image(_)=>"Изображение",
                    StashKind::Text(_) if item.link().is_some()=>"Ссылка",_=>"Текст"
                };
                f.gap(7.);
                f.add(28.,|ui,r|super::clips::tile(ui,item,r.center(28.,28.),8.));
                f.gap(9.);
                f.add(104.,|ui,r|{
                    ui.text(label,rect(r.x,3.,r.w,18.),13.,600,c.text);
                    ui.text("Скопировано",rect(r.x,20.,r.w,16.),11.5,400,c.dim);
                });
            }else{
                f.add(H,|ui,r|ui.p.icon(g::STASH,r,18.,c.accent));
            }
            return;
        }
        Island::Halo=>{
            if st.devices.cells.is_empty(){
                f.gap(12.);
                f.icon(g::BATTERY[0],19.,c.dim);
                f.gap(6.);
                f.sized("—","100%",12.5,600,c.dim);
                f.gap(10.);
                return;
            }
            f.gap(10.);
            for (idx, cell) in st.devices.cells.iter().take(4).enumerate() {
                if idx > 0 { f.gap(8.); }
                let v = cell.level as f32 / 100.0;
                let base_col = if cell.level <= 20 { c.accent } else { smooth_core::color::rgb(0x54DDA0) };
                let fresh = cell.active || cell.asleep;
                let col = if fresh { base_col } else { base_col.alpha(0.65) };
                let glyph = if cell.icon == g::BATTERY[7] { g::BATTERY[(cell.level as usize / 10).min(10)] } else { cell.icon };
                f.add(24., |ui, r| {
                    ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, col, c.track);
                    ui.p.icon(glyph, r, 10.5, if fresh { c.dim } else { c.faint });
                });
                f.gap(5.);
                f.sized(&format!("{}%", cell.level), "88%", 12.5, 600, if fresh { c.text } else { c.dim });
            }
            if st.devices.cells.len() > 4 {
                f.gap(6.);
                f.text(&format!("+{}", st.devices.cells.len() - 4), 12., 600, c.dim);
            }
            f.gap(12.);
            return;
        }
        Island::Vpn => {
            use crate::incy::Vpn;
            let col=match st.vpn{
                Vpn::On=>smooth_core::color::rgb(0x54DDA0),
                Vpn::Off=>c.dim,
                Vpn::Unknown=>c.faint,
                Vpn::Pending=>c.accent,
            };
            f.gap(12.0);
            f.icon(g::SHIELD,17.0,col);
            f.gap(6.0);
            f.text("VPN",12.5,600,c.text);
            f.gap(8.0);
            f.add(10.0,|ui,r|match st.vpn{
                Vpn::Unknown=>ui.center("?",r,12.0,600,c.dim),
                Vpn::Off=>ui.p.stroke(r.center(7.0,7.0),3.5,1.3,col),
                _=>{ui.p.circle(r.cx(),r.cy(),6.2,col.alpha(0.18));ui.p.circle(r.cx(),r.cy(),3.4,col);}
            });
            f.gap(12.0);
            return;
        }
        Island::Sync => {
            f.add(44.0,|ui,r|{
                let (glyph,tint)=match st.sync_state {
                    1=>('\u{E712}',c.accent),
                    2=>(g::CHECK,smooth_core::color::rgb(0x53D69A)),
                    3=>('\u{E823}',c.accent),
                    4=>('\u{E7BA}',smooth_core::color::rgb(0xFF886B)),
                    _=>('\u{E895}',c.accent)
                };
                if st.sync_state!=0 {ui.p.circle(r.cx(),r.cy(),15.5,tint.alpha(0.15));}
                ui.p.icon(glyph,r,19.5,tint);
            });
            return;
        }
        Island::Files => {
            f.add(H,|ui,r|{
                crate::parcel::waves_icon(ui,r,st.cfg.bar.receive_files,c.accent);
            });
            return;
        }
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, tip: bool, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Island(Island::Status)));
                    if tip && !detail.is_empty() {
                        s.tip = Some(detail.clone());
                    }
                    s.detail = detail;
                }
            };
            if st.cfg.bar.show_halo && st.cfg.bar.halo_in_status {
                let halo_tip = detail(st, Island::Halo);
                chunk(f, "Halo Battery", halo_tip, Act::Toggle(What::Widget(Island::Halo)), true, &mut |f| {
                    if st.devices.cells.is_empty() {
                        f.icon(g::BATTERY[0], 16.0, c.dim);
                    } else {
                        for (idx, cell) in st.devices.cells.iter().take(4).enumerate() {
                            if idx > 0 { f.gap(7.0); }
                            let v = cell.level as f32 / 100.0;
                            let base_col = if cell.level <= 20 { c.accent } else { smooth_core::color::rgb(0x54DDA0) };
                            let fresh = cell.active || cell.asleep;
                            let col = if fresh { base_col } else { base_col.alpha(0.65) };
                            let glyph = if cell.icon == g::BATTERY[7] { g::BATTERY[(cell.level as usize / 10).min(10)] } else { cell.icon };
                            f.add(22.0, |ui, r| {
                                ui.p.ring(r.cx(), r.cy(), 10.0, 2.2, v, col, c.track);
                                ui.p.icon(glyph, r, 9.5, if fresh { c.dim } else { c.faint });
                            });
                            f.gap(4.0);
                            f.sized(&format!("{}%", cell.level), "88%", 12.5, 600, if fresh { c.text } else { c.dim });
                        }
                        if st.devices.cells.len() > 4 {
                            f.gap(5.0);
                            f.text(&format!("+{}", st.devices.cells.len() - 4), 11.5, 600, c.dim);
                        }
                    }
                });
                f.gap(2.0);
                f.add(1.0, |ui, r| ui.p.fill(r.inset(0.0, 12.0), 0.5, c.dim.alpha(0.22)));
                f.gap(2.0);
            }
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), false, &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), false, &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            chunk(f, "Язык клавиатуры", format!("Текущая раскладка: {} · Win+Пробел — сменить", st.input_language),
                Act::Launch("ms-settings:regionlanguage".into()), true, &mut |f| {
                    f.sized(&st.input_language, "ENG", 12.5, 600, c.text);
                });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, "Календарь", now, Act::Toggle(What::Home), false, &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network => {
            let m_cfg = &st.cfg.meters;
            let list: Vec<Meter> = if i == Island::Cpu && m_cfg.mode == MeterLayout::Combined {
                m_cfg.enabled_in_order()
            } else {
                Meter::from_island(i).into_iter().collect()
            };
            if list.is_empty() {
                return;
            }
            f.x = (8.0 * m_cfg.scale).clamp(6.0, 14.0);
            let sep_gap = (5.0 * m_cfg.scale).clamp(3.0, 9.0);
            let div_inset = (f.h * 0.28).clamp(8.0, 14.0);
            for (idx, m) in list.iter().copied().enumerate() {
                if idx > 0 {
                    if m_cfg.show_separators {
                        f.gap(sep_gap);
                        f.add(1.0, |ui, r| ui.p.fill(r.inset(0.0, div_inset), 0.5, c.dim.alpha(0.24)));
                        f.gap(sep_gap);
                    } else {
                        f.gap(sep_gap * 1.4);
                    }
                }
                draw_bar_meter(f, st, m);
            }
            f.gap((9.0 * m_cfg.scale).clamp(7.0, 14.0));
            return;
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                f.x = 8.0;
                for (p, w, sub) in on_bar(st) {
                    if any { f.gap(6.0); }
                    any = true;
                    let v = w.used / 100.0;
                    let sub_pair = sub.filter(|_| cfg.dual_rings).map(|s| {
                        let sv = s.used / 100.0;
                        (cfg.shown(sv), sv)
                    });
                    let slot = if sub_pair.is_some() { 30.0 } else { 24.0 };
                    f.add(slot, |ui, r| ai_ring(ui, r, p, cfg.shown(v), v, sub_pair, &c));
                }
                f.gap(8.0);
                return;
            }
            if on_bar(st).next().is_some() {
                f.x = 10.0;
                for (p, w, sub) in on_bar(st) {
                    let v = w.used / 100.0;
                    let shown = cfg.shown(v);
                    let sub_pair = sub.filter(|_| cfg.dual_rings).map(|s| {
                        let sv = s.used / 100.0;
                        (cfg.shown(sv), sv)
                    });
                    if any { f.gap(9.0); }
                    any = true;
                    let slot = if sub_pair.is_some() { 30.0 } else { 24.0 };
                    f.add(slot, |ui, r| ai_ring(ui, r, p, shown, v, sub_pair, &c));
                    f.gap(5.0);
                    if cfg.detail == Detail::Names {
                        f.text(&p.name, 12.5, 400, c.dim);
                        f.gap(5.0);
                    }
                    f.sized(&percent(shown), "88%", 12.5, 600, if v >= 0.80 { c.bad } else { c.text });
                }
                f.gap(12.0);
                return;
            }
            f.icon(g::BOLT, 14.0, c.dim);
            f.gap(7.0);
            f.text(tr("AI limits"), 12.5, 400, c.dim);
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Find an installed app id matching an AI provider so its real logo can sit inside the radial ring.
fn ai_icon_key(st: &State, name: &str, maker: &str) -> Option<String> {
    let hay = format!("{name} {maker}").to_ascii_lowercase();
    let needles: &[&str] = if hay.contains("codex") || hay.contains("openai") || hay.contains("chatgpt") {
        &["codex", "chatgpt", "openai"]
    } else if hay.contains("antigravity") {
        &["antigravity"]
    } else if hay.contains("claude") || hay.contains("anthropic") {
        &["claude"]
    } else if hay.contains("cursor") {
        &["cursor"]
    } else if hay.contains("copilot") {
        &["copilot"]
    } else if hay.contains("opencode") {
        &["opencode"]
    } else {
        return None;
    };
    for needle in needles {
        if let Some(a) = st.apps.iter().find(|a| a.id.to_ascii_lowercase().contains(needle) || a.name.to_ascii_lowercase().contains(needle)) {
            return Some(a.id.clone());
        }
        if let Some(pins) = &st.cfg.bar.pins {
            if let Some(id) = pins.iter().find(|id| id.to_ascii_lowercase().contains(needle)) {
                return Some(id.clone());
            }
        }
    }
    None
}

fn ai_ring_color(hay: &str, c: &Palette, used: f32, brand_colors: bool) -> Color {
    if used >= 0.80 {
        return c.bad;
    }
    if brand_colors {
        ai_color(hay, c, used)
    } else {
        load_color(c, used)
    }
}

fn ai_ring(ui: &Ui, r: Rect, p: &smooth_core::usage::Plan, shown: f32, used_frac: f32, sub: Option<(f32, f32)>, c: &Palette) {
    let hay = format!("{} {}", p.name, p.maker);
    let brand_on = ui.st.cfg.ai.brand_colors;
    let col = ai_ring_color(&hay, c, used_frac, brand_on);
    let track = if used_frac >= 0.80 { c.bad.alpha(0.35) } else { c.track };
    let is_ag = hay.to_ascii_lowercase().contains("antigravity");

    if let Some((sub_shown, sub_used)) = sub {
        let r_out = (r.h * 0.34).clamp(11.0, 13.0);
        let r_in = r_out - 3.5;
        let sub_col = ai_ring_color(&hay, c, sub_used, brand_on);
        let sub_track = if sub_used >= 0.80 { c.bad.alpha(0.35) } else { c.track };
        ui.p.ring(r.cx(), r.cy(), r_out, 2.2, shown, col, track);
        ui.p.ring(r.cx(), r.cy(), r_in, 2.0, sub_shown, sub_col, sub_track);
        if !ui.st.cfg.ai.ring_logos {
            return;
        }
        let inner_hole = (r_in - 1.0) * 2.0;
        if let Some(key) = ai_icon_key(ui.st, &p.name, &p.maker) {
            if let Some(b) = ui.st.mono_icon(&key, c.text) {
                let icon_r = if is_ag {
                    let s = (inner_hole * 0.56).clamp(8.0, 9.6);
                    rect(r.cx() - s * 0.5, r.cy() - s * 0.5 - 0.5, s, s)
                } else {
                    let s = (inner_hole * 0.65).clamp(9.0, 11.2);
                    r.center(s, s)
                };
                ui.p.image_fit(&b, icon_r, 1.0);
                return;
            }
        }
        let ch = p.name.chars().find(|ch| ch.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string();
        ui.center(&ch, r, 9.0, 700, col.mix(c.text, 0.35));
        return;
    }

    ui.p.ring(r.cx(), r.cy(), 10.5, 2.3, shown, col, track);
    if !ui.st.cfg.ai.ring_logos {
        return;
    }
    if let Some(key) = ai_icon_key(ui.st, &p.name, &p.maker) {
        if let Some(b) = ui.st.mono_icon(&key, c.text) {
            let icon_r = if is_ag {
                rect(r.cx() - 5.25, r.cy() - 5.75, 10.5, 10.5)
            } else {
                r.center(12.5, 12.5)
            };
            ui.p.image_fit(&b, icon_r, 1.0);
            return;
        }
    }
    let ch = p.name.chars().find(|ch| ch.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string();
    ui.center(&ch, r, 10.0, 700, col.mix(c.text, 0.35));
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn draw_bar_meter(f: &mut Flow, st: &State, m: Meter) {
    let c = f.c;
    let s = &st.stats;
    let mc = &st.cfg.meters;
    let scale = mc.scale;
    let ts = mc.text_scale;
    let ring_r = (9.5 * scale).clamp(7.5, (f.h * 0.34).max(7.5).min(13.0));
    let slot = (ring_r * 2.0 + 3.0).ceil();
    let stroke_w = (2.2 * scale).clamp(1.7, 2.8);
    let icon_sz = (ring_r * 0.94).clamp(7.5, 12.5);
    let val_sz = (12.5 * ts).clamp(10.0, 16.5);
    let sub_sz = (11.5 * ts).clamp(9.5, 15.0);
    let gap_s = (4.0 * scale).clamp(2.5, 7.0);
    let show_vals = mc.show_values;
    let detailed = mc.style == MeterStyle::Detailed;
    let ring = |f: &mut Flow, v: f32, glyph: char| {
        f.add(slot, |ui, r| {
            ui.p.ring(r.cx(), r.cy(), ring_r, stroke_w, v, load_color(&c, v), c.track);
            ui.p.icon(glyph, r, icon_sz, c.dim);
        });
    };
    match m {
        Meter::Memory => {
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            ring(f, v, g::MEMORY);
            if show_vals {
                f.gap(gap_s);
                f.sized(&percent(v), "88%", val_sz, 600, c.text);
                if (mc.show_ram_gb || detailed) && s.mem_total > 0 {
                    f.gap(gap_s + 1.0);
                    f.sized(&bytes(s.mem_used), &bytes(s.mem_total), sub_sz, 400, c.dim);
                }
            }
        }
        Meter::Cpu => {
            ring(f, s.cpu, g::CPU);
            if show_vals {
                f.gap(gap_s);
                f.sized(&percent(s.cpu), "88%", val_sz, 600, c.text);
            }
            if mc.cpu_temp == TempShow::Both {
                if let Some(t) = s.cpu_temp {
                    f.gap(gap_s);
                    let col = if t >= 72 || !show_vals { temp_color(&c, t) } else { c.dim.mix(c.text, 0.5) };
                    let (txt, sample) = if show_vals { (format!("{t}°"), "88°") } else { (format!("{t}°C"), "88°C") };
                    f.sized(&txt, sample, sub_sz, 600, col);
                }
            }
        }
        Meter::Gpu => {
            let v = s.gpu.map_or(0.0, |load| load as f32 / 100.0);
            let k = ring_r / 10.0;
            f.add(slot, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), ring_r, stroke_w, v, load_color(&c, v), c.track);
                let (x, y) = (r.cx(), r.cy());
                ui.p.stroke(rect(x - 5.2 * k, y - 3.3 * k, 10.4 * k, 6.2 * k), 1.3 * k, 0.95, c.dim);
                for dx in [-2.35 * k, 2.35 * k] {
                    ui.p.stroke(rect(x + dx - 1.25 * k, y - 1.45 * k, 2.5 * k, 2.5 * k), 1.25 * k, 0.85, c.dim);
                }
                ui.p.fill(rect(x - 3.5 * k, y + 3.8 * k, 5.2 * k, 0.9 * k), 0.45 * k, c.dim);
            });
            if show_vals {
                f.gap(gap_s);
                let label = s.gpu.map_or_else(|| "—".into(), |load| percent(load as f32 / 100.0));
                f.sized(&label, "88%", val_sz, 600, c.text);
            }
            if mc.gpu_temp == TempShow::Both {
                if let Some(t) = s.gpu_temp {
                    f.gap(gap_s);
                    let col = if t >= 72 || !show_vals { temp_color(&c, t) } else { c.dim.mix(c.text, 0.5) };
                    let (txt, sample) = if show_vals { (format!("{t}°"), "88°") } else { (format!("{t}°C"), "88°C") };
                    f.sized(&txt, sample, sub_sz, 600, col);
                }
            }
        }
        Meter::Network => {
            if show_vals && (mc.show_net_speed || detailed) {
                for (glyph, v, col) in [('↓', s.down, c.accent), ('↑', s.up, c.good)] {
                    f.text(&glyph.to_string(), val_sz, 600, col);
                    f.gap(3.0);
                    f.sized(&speed(v), "88.8 MB/s", sub_sz, 500, c.text);
                    if glyph == '↓' {
                        f.gap(gap_s + 3.0);
                    }
                }
            } else {
                let load = s.link_load.unwrap_or(0.0);
                ring(f, load, g::ETHERNET);
                if show_vals {
                    f.gap(gap_s);
                    let value = match s.link_load {
                        Some(v) if v > 0.0 && v < 0.005 => "<1%".into(),
                        Some(v) => percent(v),
                        None => "—".into(),
                    };
                    f.sized(&value, "88%", val_sz, 600, c.text);
                }
            }
        }
        Meter::Disk => {
            let d = if mc.disk_mode == DiskShows::Free {
                s.disks.first().cloned().unwrap_or_default()
            } else {
                s.disks.iter().max_by(|a, b| a.busy.total_cmp(&b.busy)).cloned().unwrap_or_default()
            };
            match mc.disk_mode {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    ring(f, v, g::DISK);
                    if show_vals {
                        f.gap(gap_s);
                        f.text(&bytes(d.free), val_sz, 600, c.text);
                        if detailed {
                            f.gap(gap_s);
                            f.text(tr("free"), sub_sz, 400, c.dim);
                        }
                    }
                }
                DiskShows::Activity => {
                    ring(f, d.busy, g::DISK);
                    if show_vals {
                        f.gap(gap_s);
                        f.sized(&percent(d.busy), "88%", val_sz, 600, c.text);
                    }
                }
            }
        }
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size.min(f.h - 10.0).max(14.0);
    let btn_h = (f.h - 6.0).clamp(24.0, 34.0);
    let btn_w = (btn_h + 4.0).clamp(28.0, 38.0);
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center((btn_w - 2.0).max(26.0), (btn_h - 2.0).max(24.0));
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(r.center(btn_w, btn_h), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = st.cfg.bar.labels.then(|| name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State, mode:Pill) {
    let c = f.c;
    match mode {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(16.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
