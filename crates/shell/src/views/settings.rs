//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Meters => (g::SPEED, tr("System widget")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    let badge=top.cut_left(22.0).center(22.0,22.0);
    ui.p.fill(badge,6.,smooth_core::color::rgb(0x09090b));
    mark(ui,badge.center(19.,19.));
    top.cut_left(10.0);
    ui.text(smooth_core::BRAND, rect(top.x, top.y + 5.0, top.w, 20.0), 14.5, 600, c.text);
    ui.text(&format!("v{} · {}", smooth_core::VERSION, smooth_core::edition()), rect(top.x, top.y + 25.0, top.w, 16.0), 11.0, 400, c.dim);
    nav.cut_top(6.0);
    for x in Page::ALL {
        let r = nav.cut_top(40.0).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        if x == Page::About && smooth_core::UPDATE_REPO.is_some() && matches!(ui.st.update, crate::updater::UpdateState::Available(_)) {
            let dot = q.cut_right(14.0);
            ui.p.circle(dot.cx(), dot.cy(), 3.5, c.accent);
        }
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
    fn kv_pair(&mut self, left: (&str, &str), right: (&str, &str)) {
        let r = self.a.cut_top(54.0).inset(0.0, 3.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        let gap = 8.0;
        let w = (r.w - gap) / 2.0;
        for (i, (k, v)) in [left, right].into_iter().enumerate() {
            let card = rect(r.x + i as f32 * (w + gap), r.y, w, r.h);
            self.ui.p.fill(card, ROW_RADIUS, c.card);
            let q = card.inset(ROW_PAD, 0.0);
            self.ui.text(k, rect(q.x, q.y + 7.0, q.w, 16.0), 11.5, 400, c.faint);
            self.ui.text(v, rect(q.x, q.y + 23.0, q.w, 19.0), 13.0, 600, c.text);
        }
    }
    fn hero(&mut self) {
        let r = self.a.cut_top(78.0).inset(0.0, 3.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, 16.0, c.card);
        let mut q = r.inset(ROW_PAD, 0.0);
        let box_r = q.cut_left(44.0).center(44.0, 44.0);
        self.ui.p.fill(box_r,12.0,smooth_core::color::rgb(0x09090b));
        mark(self.ui, box_r.center(40.0, 40.0));
        q.cut_left(14.0);
        let badge_txt = format!("v{}", smooth_core::VERSION);
        let bw = self.ui.p.measure(&badge_txt, 12.5, 600).ceil() + 22.0;
        let badge_r = q.cut_right(bw).center(bw, 28.0);
        self.ui.p.fill(badge_r, 10.0, c.accent.alpha(0.18));
        self.ui.p.stroke(badge_r, 10.0, 1.0, c.accent.alpha(0.35));
        self.ui.center(&badge_txt, badge_r, 12.5, 600, c.accent);
        q.cut_right(12.0);
        self.ui.text(smooth_core::APP, rect(q.x, q.y + 15.0, q.w, 22.0), 16.5, 600, c.text);
        self.ui.text(tr(smooth_core::EDITION_DESC), rect(q.x, q.y + 39.0, q.w, 18.0), 12.0, 400, c.dim);
    }
    fn about_tabs(&mut self, cur: AboutTab) {
        let r = self.a.cut_top(42.0).inset(0.0, 4.0);
        if self.dry {
            return;
        }
        let items = [
            (tr("Overview").to_string(), cur == AboutTab::Overview, Act::AboutTab(AboutTab::Overview)),
            (tr("Patch notes").to_string(), cur == AboutTab::Notes, Act::AboutTab(AboutTab::Notes)),
        ];
        self.ui.segments(rect(r.x, r.y, 260.0_f32.min(r.w), r.h), &items);
    }
    fn update_banner(&mut self, info: &crate::updater::ReleaseInfo) {
        let sub_text = format!("{} · {}", info.title, tr("All settings and pins are preserved"));
        let r = self.a.cut_top(74.0).inset(0.0, 3.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, 14.0, c.accent.alpha(0.12));
        self.ui.p.stroke(r, 14.0, 1.0, c.accent.alpha(0.45));
        let mut q = r.inset(ROW_PAD, 0.0);
        let upd_lbl = tr("Update now");
        let rel_lbl = tr("Release page");
        let uw = self.ui.p.measure(upd_lbl, 12.5, 600) + 28.0;
        let rw = self.ui.p.measure(rel_lbl, 12.5, 600) + 24.0;
        let ub = q.cut_right(uw).center(uw, 32.0);
        q.cut_right(8.0);
        let rb = q.cut_right(rw).center(rw, 32.0);
        q.cut_right(12.0);
        self.ui.button(ub, None, upd_lbl, Kind::Primary, Act::ApplyUpdate);
        self.ui.button(rb, None, rel_lbl, Kind::Normal, Act::Url(info.html_url.clone()));
        self.ui.text(&format!("{} {}", tr("New version available:"), info.tag), rect(q.x, q.y + 13.0, q.w, 20.0), 13.5, 600, c.text);
        self.ui.text(&sub_text, rect(q.x, q.y + 35.0, q.w, 18.0), 11.5, 400, c.dim);
    }
    fn update_progress(&mut self, tag: &str, pct: u8) {
        let r = self.a.cut_top(64.0).inset(0.0, 3.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        self.ui.text(&format!("{} {tag} ({pct}%)", tr("Downloading")), rect(q.x, q.y + 11.0, q.w, 20.0), 13.0, 600, c.text);
        let bar = rect(q.x, q.y + 37.0, q.w, 6.0);
        self.ui.p.fill(bar, 3.0, c.track);
        let fw = (bar.w * (pct as f32 / 100.0)).max(6.0);
        self.ui.p.fill(rect(bar.x, bar.y, fw, bar.h), 3.0, c.accent);
    }
    fn patch_note(&mut self, n: &smooth_core::changelog::Note, ru: bool) {
        let title = if ru { n.title_ru } else { n.title_en };
        let groups: [(&str, smooth_core::color::Color, &[&str]); 3] = [
            (tr("Added"), smooth_core::color::rgb(0x34d399), if ru { n.added_ru } else { n.added_en }),
            (tr("Improved"), self.ui.c.accent, if ru { n.improved_ru } else { n.improved_en }),
            (tr("Fixed"), smooth_core::color::rgb(0xfbbf24), if ru { n.fixed_ru } else { n.fixed_en }),
        ];
        let inner_w = self.a.w - 2.0 * ROW_PAD;
        let text_w = inner_w - 16.0;
        let mut h = 14.0 + 22.0 + 18.0 + 8.0;
        for (_, _, items) in groups {
            if items.is_empty() {
                continue;
            }
            h += 22.0;
            for item in items {
                h += self.ui.p.shared().measure(item, 12.0, 400, Some(text_w)).1 + 4.0;
            }
            h += 6.0;
        }
        h += 8.0;
        let r = self.a.cut_top(h + 8.0).inset(0.0, 4.0);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, 14.0, c.card);
        let mut y = r.y + 14.0;
        let x = r.x + ROW_PAD;
        let ver = format!("v{}", n.version);
        let vw = self.ui.p.measure(&ver, 15.0, 600).ceil() + 2.0;
        self.ui.text(&ver, rect(x, y, vw, 20.0), 15.0, 600, c.text);
        let current = n.version == smooth_core::VERSION;
        let badge = if current { tr("Current") } else { n.kind };
        let bw = self.ui.p.measure(badge, 10.5, 600).ceil() + 14.0;
        let br = rect(x + vw + 8.0, y + 1.0, bw, 18.0);
        let bc = if current { c.accent } else if n.kind == "Major" { smooth_core::color::rgb(0x34d399) } else { c.dim };
        self.ui.p.fill(br, 6.0, bc.alpha(0.18));
        self.ui.center(badge, br, 10.5, 600, bc);
        self.ui.right(n.date, rect(x, y, inner_w, 20.0), 11.5, 400, c.faint);
        y += 22.0;
        self.ui.text(title, rect(x, y, inner_w, 18.0), 12.5, 400, c.dim);
        y += 26.0;
        for (label, dot, items) in groups {
            if items.is_empty() {
                continue;
            }
            self.ui.text(label, rect(x, y, inner_w, 16.0), 11.0, 600, dot);
            y += 20.0;
            for item in items {
                let ih = self.ui.p.shared().measure(item, 12.0, 400, Some(text_w)).1;
                self.ui.p.circle(x + 4.0, y + 8.0, 2.3, dot.alpha(0.85));
                self.ui.para(item, rect(x + 14.0, y, text_w, ih), 12.0, c.text);
                y += ih + 4.0;
            }
            y += 6.0;
        }
    }
    fn slider_row(&mut self, title: &str, sub: &str, val: f32, readout: &str, slide: Slide, reset: Option<Act>) {
        let reset_w = if reset.is_some() { 54.0 } else { 0.0 };
        let ctl = 216.0 + reset_w;
        let Some(q) = self.row(title, sub, ctl) else { return };
        let mut x = q.right();
        if let Some(act) = reset {
            let rr = rect(x - 48.0, q.cy() - 12.0, 48.0, 24.0);
            self.ui.p.fill(rr, 8.0, self.ui.c.track);
            self.ui.center(tr("Auto"), rr, 11.5, 600, self.ui.c.dim);
            self.ui.spot(rr, tr("Auto"), 8.0, act);
            x -= 54.0;
        }
        let color = self.ui.c.text;
        self.ui.right(readout, rect(x - 62.0, q.y, 62.0, q.h), 12.5, 400, color);
        let slider = rect(x - 62.0 - 154.0, q.cy() - 14.0, 146.0, 28.0);
        self.ui.slider(slider, val, None, title, slide);
    }
    fn order_row(&mut self, title: &str, on: bool, can_up: bool, can_down: bool, up: Act, down: Act) {
        let r = self.a.cut_top(44.0).inset(0.0, 2.5);
        if self.dry {
            return;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let mut q = r.inset(ROW_PAD, 0.0);
        let down_r = q.cut_right(30.0).center(28.0, 28.0);
        q.cut_right(4.0);
        let up_r = q.cut_right(30.0).center(28.0, 28.0);
        q.cut_right(8.0);
        let dot_r = q.cut_left(12.0);
        self.ui.p.circle(dot_r.x + 3.0, q.cy(), 3.5, if on { c.accent } else { c.track });
        self.ui.text(title, q, 13.0, if on { 500 } else { 400 }, if on { c.text } else { c.faint });
        self.ui.p.icon(g::UP, up_r, 12.0, if can_up { c.dim } else { c.track });
        if can_up {
            self.ui.spot(up_r, tr("Move up"), 8.0, up);
        }
        self.ui.p.icon(g::DOWN, down_r, 12.0, if can_down { c.dim } else { c.track });
        if can_down {
            self.ui.spot(down_r, tr("Move down"), 8.0, down);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Gpu => tr("Graphics processor"),
        Island::Stash=>"Stash", Island::Halo=>"Halo Battery",
        Island::Vpn => "Incy VPN",
        Island::Sync => "Syncthing",
        Island::Files => "Файлы",
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section(tr("Basics"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides everything and lets go of the keyboard while a game is full screen"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Look => {
            l.section(tr("Glass"));
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            accent(l);
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.section(tr("Position"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
            l.pick(
                tr("Hide by itself"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Customisation"));
            l.toggle(tr("Hide idle pill"), tr("Shows only for media, timer, notifications or Start"), cfg.bar.hide_idle_pill, |c| c.bar.hide_idle_pill ^= true);
            l.toggle(tr("Hide meters when opening Start"), tr("Keeps right-side islands visible"), cfg.bar.start_hides_meters, |c| c.bar.start_hides_meters ^= true);
            l.section(tr("Islands"));
            let m_on = cfg.meters.enabled_count();
            let m_names: Vec<&str> = cfg.meters.enabled_in_order().into_iter().map(|m| match m {
                Meter::Memory => "RAM",
                Meter::Cpu => "CPU",
                Meter::Gpu => "GPU",
                Meter::Network => tr("Network"),
                Meter::Disk => tr("Disks"),
            }).collect();
            let m_sub = if m_on == 0 {
                tr("All blocks are hidden").to_string()
            } else {
                format!("{m_on}/5 · {}", m_names.join(" · "))
            };
            l.button(tr("System widget"), &m_sub, tr("Configure"), Act::Open(What::Settings(Page::Meters)));
            l.toggle(tr("Visible in LocalSend"), tr("Ask before saving to Downloads"), cfg.bar.receive_files, |c| c.bar.receive_files ^= true);
            l.toggle(tr("Files"), "", cfg.bar.show_files, |c| c.bar.show_files ^= true);
            l.toggle("Halo Battery", "", cfg.bar.show_halo, |c| c.bar.show_halo ^= true);
            if cfg.bar.show_halo {
                l.toggle(tr("Halo Battery inside status"), tr("Show device rings inside the right status pill"), cfg.bar.halo_in_status, |c| c.bar.halo_in_status ^= true);
                l.pick(
                    tr("Hide sleeping devices after"),
                    "",
                    picks!(cfg.bar.halo_timeout_min, bar.halo_timeout_min; tr("15 min") => 15, tr("30 min") => 30, tr("2 h") => 120, tr("Always") => 0),
                );
            }
            if smooth_core::module("Syncthing.md") { l.toggle("Syncthing", "", cfg.bar.show_sync, |c| c.bar.show_sync ^= true); }
            if smooth_core::module("servers.py") { l.toggle("Incy VPN", "", cfg.bar.show_incy, |c| c.bar.show_incy ^= true); }
            l.note(tr("Drag islands along the bar; right-click to pin."));
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed() && *i != Island::Tray && Meter::from_island(*i).is_none()) {
                let on = cfg.bar.order.contains(&i);
                l.switch(island_name(i), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
            }
            l.section(tr("Apps"));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if let Some(q) = l.row(tr("App icon size"), "", 250.0) {
                let size = cfg.bar.icon_size;
                let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
                let range = Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN;
                l.ui.slider(slider, (size - Bar::ICON_SIZE_MIN) / range, None, tr("App icon size"), Slide::IconSize);
                let color = l.ui.c.text;
                l.ui.right(&format!("{} px", size as u32), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Meters => {
            let m = &cfg.meters;
            l.section(tr("What to show"));
            l.note(tr("Each block turns on and off independently without affecting the others."));
            l.toggle(tr("Memory (RAM)"), "", m.memory, |c| c.meters.toggle(Meter::Memory));
            l.toggle(tr("Processor (CPU)"), "", m.cpu, |c| c.meters.toggle(Meter::Cpu));
            l.toggle(tr("Graphics (GPU)"), "", m.gpu, |c| c.meters.toggle(Meter::Gpu));
            l.toggle(tr("Network"), "", m.network, |c| c.meters.toggle(Meter::Network));
            l.toggle(tr("Disks"), "", m.disk, |c| c.meters.toggle(Meter::Disk));
            l.toggle(tr("Show values on bar"), tr("Hide percentages to show only rings"), m.show_values, |c| c.meters.show_values ^= true);
            if m.memory {
                l.toggle(tr("Show RAM GB on bar"), "", m.show_ram_gb, |c| c.meters.show_ram_gb ^= true);
            }
            if m.network {
                l.toggle(tr("Show network speed on bar"), tr("Display download and upload speeds instead of link load"), m.show_net_speed, |c| c.meters.show_net_speed ^= true);
            }
            if m.disk {
                l.pick(tr("Disk metric on bar"), "", picks!(m.disk_mode, meters.disk_mode; tr("Activity") => DiskShows::Activity, tr("Free space") => DiskShows::Free));
            }
            if m.cpu {
                l.pick(
                    tr("CPU temperature"),
                    tr("Off, in the expandable panel, or also on the bar"),
                    picks!(m.cpu_temp, meters.cpu_temp; tr("Off") => TempShow::Off, tr("Panel") => TempShow::Panel, tr("Everywhere") => TempShow::Both),
                );
            }
            if m.gpu {
                l.pick(
                    tr("GPU temperature"),
                    tr("Off, in the expandable panel, or also on the bar"),
                    picks!(m.gpu_temp, meters.gpu_temp; tr("Off") => TempShow::Off, tr("Panel") => TempShow::Panel, tr("Everywhere") => TempShow::Both),
                );
            }
            if (m.cpu && m.cpu_temp != TempShow::Off) || (m.gpu && m.gpu_temp != TempShow::Off) {
                l.note(tr("GPU temperature works automatically (NVIDIA, AMD, Intel). Desktop CPU temperature uses HWiNFO64 (Shared Memory), MSI Afterburner, Core Temp, or ACPI thermal zones — no admin rights or kernel drivers required."));
            }
            if m.mode == MeterLayout::Combined {
                l.toggle(tr("Dividers between blocks"), "", m.show_separators, |c| c.meters.show_separators ^= true);
            }

            l.section(tr("How to arrange"));
            l.pick(tr("Bar layout"), tr("One combined island or separate islands per block"), picks!(m.mode, meters.mode; tr("Combined") => MeterLayout::Combined, tr("Separate") => MeterLayout::Separate));
            l.pick(tr("Display style"), "", picks!(m.style, meters.style; tr("Compact") => MeterStyle::Compact, tr("Balanced") => MeterStyle::Balanced, tr("Detailed") => MeterStyle::Detailed));
            l.pick(tr("Panel columns"), tr("Adapts automatically when space is narrow"), picks!(m.columns, meters.columns; tr("Auto") => 0u8, "1" => 1u8, "2" => 2u8, "3" => 3u8));
            let order = m.order.clone();
            let last = order.len().saturating_sub(1);
            for (idx, block) in order.into_iter().enumerate() {
                let label = match block {
                    Meter::Memory => tr("Memory (RAM)"),
                    Meter::Cpu => tr("Processor (CPU)"),
                    Meter::Gpu => tr("Graphics (GPU)"),
                    Meter::Network => tr("Network"),
                    Meter::Disk => tr("Disks"),
                };
                l.order_row(
                    label,
                    m.enabled(block),
                    idx > 0,
                    idx < last,
                    Act::Set(Rc::new(move |c| c.meters.move_block(block, -1))),
                    Act::Set(Rc::new(move |c| c.meters.move_block(block, 1))),
                );
            }

            l.section(tr("Size and appearance"));
            let w_norm = if m.panel_width <= 0.0 {
                0.0
            } else {
                0.02 + 0.98 * ((m.panel_width - Meters::WIDTH_MIN) / (Meters::WIDTH_MAX - Meters::WIDTH_MIN)).clamp(0.0, 1.0)
            };
            let w_txt = if m.panel_width <= 0.0 { tr("Auto").to_string() } else { format!("{} px", m.panel_width as u32) };
            l.slider_row(
                tr("Panel width"),
                tr("Auto fits the enabled blocks; drag the corner handle to resize freely"),
                w_norm,
                &w_txt,
                Slide::MetersWidth,
                (m.panel_width > 0.0).then(|| Act::Set(Rc::new(|c| c.meters.panel_width = 0.0))),
            );
            let h_norm = if m.panel_height <= 0.0 {
                0.0
            } else {
                0.02 + 0.98 * ((m.panel_height - Meters::HEIGHT_MIN) / (Meters::HEIGHT_MAX - Meters::HEIGHT_MIN)).clamp(0.0, 1.0)
            };
            let h_txt = if m.panel_height <= 0.0 { tr("Auto").to_string() } else { format!("{} px", m.panel_height as u32) };
            l.slider_row(
                tr("Panel height"),
                "",
                h_norm,
                &h_txt,
                Slide::MetersHeight,
                (m.panel_height > 0.0).then(|| Act::Set(Rc::new(|c| c.meters.panel_height = 0.0))),
            );
            let s_norm = ((m.scale - Meters::SCALE_MIN) / (Meters::SCALE_MAX - Meters::SCALE_MIN)).clamp(0.0, 1.0);
            l.slider_row(tr("Widget scale"), "", s_norm, &format!("{}%", (m.scale * 100.0).round() as u32), Slide::MetersScale, None);
            let t_norm = ((m.text_scale - Meters::TEXT_MIN) / (Meters::TEXT_MAX - Meters::TEXT_MIN)).clamp(0.0, 1.0);
            l.slider_row(tr("Text size"), "", t_norm, &format!("{}%", (m.text_scale * 100.0).round() as u32), Slide::MetersText, None);
            let p_norm = ((m.padding - Meters::PAD_MIN) / (Meters::PAD_MAX - Meters::PAD_MIN)).clamp(0.0, 1.0);
            l.slider_row(tr("Inner padding"), "", p_norm, &format!("{} px", m.padding as u32), Slide::MetersPad, None);
            let r_norm = ((m.radius - Meters::RADIUS_MIN) / (Meters::RADIUS_MAX - Meters::RADIUS_MIN)).clamp(0.0, 1.0);
            l.slider_row(tr("Corner radius"), "", r_norm, &format!("{} px", m.radius as u32), Slide::MetersRadius, None);
            let b_norm = ((m.bar_height - Meters::BAR_H_MIN) / (Meters::BAR_H_MAX - Meters::BAR_H_MIN)).clamp(0.0, 1.0);
            l.slider_row(tr("Bar height"), "", b_norm, &format!("{} px", m.bar_height as u32), Slide::BarHeight, None);
            l.button(tr("Reset widget settings"), tr("Restores default blocks, layout, sizes and spacing"), tr("Reset"), Act::Set(Rc::new(|c| c.meters = Meters::default())));
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), "Отдельный островок буфера обмена", cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; "4 s" => 4, "6 s" => 6, "10 s" => 10, "20 s" => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+N, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + N", tr("Notifications")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Win + Ctrl + V", tr("Sound")),
                ("Ctrl + Esc", tr("Start and search")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            if let Some(n) = st.found.t3 {
                let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits"));
                l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true);
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else if st.found.claude {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            if st.found.codex {
                l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            }
            if st.found.t3.is_none() && !st.found.claude && !st.claude_ready && !st.found.codex && cfg.ai.sources.is_empty() {
                l.note(tr("Only AI tools installed on this PC appear here. Add a JSON source below or ask your AI assistant to connect your provider."));
            }
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits"),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            l.toggle(tr("Service brand colours"), tr("Distinct ring colours for each AI provider"), cfg.ai.brand_colors, |c| c.ai.brand_colors ^= true);
            l.toggle(tr("Logos inside rings"), tr("Show monochrome app logos inside limit rings"), cfg.ai.ring_logos, |c| c.ai.ring_logos ^= true);
            l.toggle(tr("Dual rings (5h + 7d)"), tr("Show the paired limit as an inner ring inside the main ring"), cfg.ai.dual_rings, |c| c.ai.dual_rings ^= true);
            l.toggle(tr("7-day usage chart"), tr("Daily token breakdown by service and chat"), cfg.ai.history, |c| c.ai.history ^= true);
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere. Login codes are forgotten when Smooth closes, unless you pin one."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.section(tr("What goes online"));
            l.note(tr("Only the features you turn on go online: public GitHub Releases checks, weather (Open-Meteo), calendars at the addresses you add, and public GitHub contributions. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::About => {
            l.hero();
            l.about_tabs(st.about_tab);
            match st.about_tab {
                AboutTab::Overview => {
                    if let Some(repo) = smooth_core::UPDATE_REPO {
                        l.section(tr("Updates"));
                        match &st.update {
                            crate::updater::UpdateState::Available(info) => {
                                l.update_banner(info);
                            }
                            crate::updater::UpdateState::Downloading(info, pct) => {
                                l.update_progress(&info.tag, *pct);
                            }
                            crate::updater::UpdateState::Installing(tag) => {
                                l.note(&format!("{} {tag}…", tr("Installing update")));
                            }
                            crate::updater::UpdateState::Checking => {
                                l.button(tr("Checking for updates…"), repo, tr("Check"), Act::None);
                            }
                            crate::updater::UpdateState::UpToDate => {
                                l.button(tr("You are up to date"), &format!("v{} ({})", smooth_core::VERSION, repo), tr("Check"), Act::CheckUpdate);
                            }
                            crate::updater::UpdateState::Error(msg) => {
                                l.button(tr("Update check failed"), msg, tr("Retry"), Act::CheckUpdate);
                                let log=smooth_platform::util::data_dir().join("updates/update.log.errors");
                                if log.is_file(){l.button("Журнал обновления", "Причина последнего сбоя", "Открыть", Act::Reveal(log.to_string_lossy().into_owned()));}
                                l.button(tr("Open Releases"), repo, tr("Open"), Act::Url(format!("https://github.com/{repo}/releases")));
                            }
                            crate::updater::UpdateState::Idle => {
                                l.button(tr("Check for updates"), repo, tr("Check"), Act::CheckUpdate);
                            }
                        }
                        l.toggle(tr("Notify about updates"), tr("Show a pill alert when a new release appears"), cfg.general.update_notify, |c| c.general.update_notify ^= true);
                    }
                    l.section(tr("Build information"));
                    let ver = format!("v{}", smooth_core::VERSION);
                    let upd_mode = if smooth_core::UPDATE_REPO.is_some() { tr("GitHub Releases") } else { tr("Local (primary)") };
                    l.kv_pair((tr("Version"), &ver), (tr("Build number"), smooth_core::BUILD));
                    l.kv_pair((tr("Edition"), smooth_core::edition()), (tr("Build date"), smooth_core::RELEASE_DATE));
                    l.kv_pair((tr("Platform"), "Windows 11 · x64"), (tr("Updates"), upd_mode));
                    l.section(tr("What's new"));
                    l.note(tr(smooth_core::HIGHLIGHTS));
                    l.button(tr("Full release history"), tr("What changed in every version"), tr("Patch notes"), Act::AboutTab(AboutTab::Notes));
                    l.section(tr("Actions"));
                    let diag = format!(
                        "{} v{} (build {}, {}, Windows 11 x64)",
                        smooth_core::APP,
                        smooth_core::VERSION,
                        smooth_core::BUILD,
                        smooth_core::RELEASE_DATE
                    );
                    l.button(tr("Build diagnostics"), &diag, tr("Copy"), Act::Copy(diag.clone()));
                    l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
                }
                AboutTab::Notes => {
                    let ru = smooth_core::i18n::russian();
                    for n in smooth_core::changelog::NOTES {
                        l.patch_note(n, ru);
                    }
                }
            }
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn accent(l: &mut List) {
    let r = l.a.cut_top(122.0).inset(0.0, 3.0);
    if l.dry {
        return;
    }
    let st = l.ui.st;
    let c = l.ui.c;
    let cur = st.cfg.look.accent.clone();
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#ff791a", "#facc15", "#4ade80", "#2dd4bf"];
    let is_custom = !cur.is_empty() && cur != "windows" && !choices.iter().any(|h| h.eq_ignore_ascii_case(&cur));

    l.ui.p.fill(r, ROW_RADIUS, c.card);
    let inner = r.inset(ROW_PAD, 0.0);

    // Top row: label + live hex pill + RGB palette button.
    let mut top = rect(inner.x, r.y + 12.0, inner.w, 44.0);
    let btn_label = tr("Colour matrix");
    let btn_w = l.ui.p.measure(btn_label, 12.5, 600).ceil() + 28.0;
    let btn_r = top.cut_right(btn_w).center(btn_w, 30.0);
    l.ui.button(btn_r, None, btn_label, Kind::Normal, Act::ChooseAccent);
    top.cut_right(8.0);
    let hex_up = c.accent.hex().to_ascii_uppercase();
    let pill_w = 96.0;
    let pill_r = top.cut_right(pill_w).center(pill_w, 30.0);
    l.ui.p.fill(pill_r, 9.0, c.track);
    if is_custom {
        l.ui.p.stroke(pill_r, 9.0, 1.0, c.accent.alpha(0.65));
    }
    l.ui.p.circle(pill_r.x + 14.0, pill_r.cy(), 5.5, c.accent);
    l.ui.text(&hex_up, rect(pill_r.x + 26.0, pill_r.y, pill_r.w - 30.0, pill_r.h), 11.5, 600, c.text);
    top.cut_right(10.0);
    l.ui.text(tr("Accent"), rect(top.x, top.y + 2.0, top.w, 20.0), 13.5, 600, c.text);
    l.ui.text(tr("Auto from wallpaper, W from Windows, or pick any colour"), rect(top.x, top.y + 22.0, top.w, 18.0), 11.5, 400, c.dim);

    // Divider between header and controls.
    l.ui.p.fill(rect(inner.x, r.y + 66.0, inner.w, 1.0), 0.0, c.line);

    // Bottom row: preset swatches on the left, compact HEX/RGB input on the right.
    let mut bot = rect(inner.x, r.y + 74.0, inner.w, 34.0);
    let field_w = 212.0_f32.min((inner.w - 312.0).max(168.0));
    let field_r = bot.cut_right(field_w).center(field_w, 32.0);
    l.ui.field(field_r, Field::Accent, "#FF791A · 255,121,26", None, 12.5);
    if let Some(s) = l.ui.out.spots.last_mut() {
        s.detail = "HEX / RGB".into();
    }
    let mut x = bot.x + 2.0;
    let cy = bot.cy();
    for hex in choices {
        let sr = rect(x, cy - 13.0, 26.0, 26.0);
        x += 30.0;
        let letter = match hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| hex == "windows").map(|v| smooth_core::color::readable(smooth_core::color::rgb(v)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(sr.cx(), sr.cy(), 10.0, col);
        if !letter.is_empty() {
            l.ui.center(letter, sr, 11.0, 600, smooth_core::color::rgb(0x101014));
        }
        let selected = hex.eq_ignore_ascii_case(&cur);
        if selected {
            l.ui.p.ring(sr.cx(), sr.cy(), 12.4, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(sr, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(selected);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}
