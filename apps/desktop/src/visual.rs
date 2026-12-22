use crate::i18n::{self, Lang};
use crate::platform;
use bm_domain::{DirectionSnapshot, Mode, Phase, Snapshot};
use eframe::egui::*;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const MARK: &[u8] = include_bytes!("../../../assets/brand/briskmic-64.png");
pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let mut bold = defs.families[&FontFamily::Proportional].clone();
    for (family, names) in [
        (
            "interface",
            [
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "C:\\Windows\\Fonts\\arial.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ],
        ),
        (
            "title",
            [
                "C:\\Windows\\Fonts\\segoeuib.ttf",
                "C:\\Windows\\Fonts\\arialbd.ttf",
                "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            ],
        ),
    ] {
        if let Some(data) = names.into_iter().find_map(|p| std::fs::read(p).ok()) {
            defs.font_data
                .insert(family.into(), FontData::from_owned(data).into());
            if family == "title" {
                bold.insert(0, family.into())
            } else {
                defs.families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .insert(0, family.into())
            }
        }
    }
    defs.families.insert(FontFamily::Name("title".into()), bold);
    ctx.set_fonts(defs)
}
/// Width for a modal dialog: respects the design width but never overflows the viewport.
pub fn dialog_width(ui: &Ui, desired: f32) -> f32 {
    let max = (ui.ctx().content_rect().width() - 56.).max(280.);
    desired.min(max)
}

pub fn text_width(ui: &Ui, t: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(t.to_owned(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

pub fn title_width(ui: &Ui, t: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            t.to_owned(),
            FontId::new(size, FontFamily::Name("title".into())),
            Color32::WHITE,
        )
        .size()
        .x
}
pub fn title(t: impl Into<String>, size: f32) -> RichText {
    RichText::new(t).font(FontId::new(size, FontFamily::Name("title".into())))
}
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub sub: Color32,
    pub mint: Color32,
    pub ink: Color32,
    pub alert: Color32,
    pub violet: Color32,
    pub warn: Color32,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let c = |d: u32, l: u32| {
            let v = if dark { d } else { l };
            Color32::from_rgb((v >> 16) as _, (v >> 8) as _, v as _)
        };
        Self {
            bg: c(0x171a1e, 0xf3f5f7),
            panel: c(0x22262b, 0xffffff),
            raised: c(0x292f35, 0xe8edee),
            border: c(0x3a424a, 0xd0d9de),
            text: c(0xf2f5f7, 0x15202a),
            sub: c(0xacb9c4, 0x4e5e70),
            mint: c(0x74e6c1, 0x006b56),
            ink: c(0x08251c, 0xffffff),
            alert: c(0xff868d, 0xad2336),
            violet: c(0x86bdff, 0x205dab),
            warn: c(0xffb876, 0x884a00),
        }
    }
    pub fn card(&self) -> Frame {
        Frame::new()
            .fill(self.panel)
            .stroke((1., self.border))
            .inner_margin(18)
            .corner_radius(16)
    }
    pub fn hint(&self, t: impl Into<String>) -> RichText {
        RichText::new(t).size(14.).color(self.sub)
    }
    pub fn heading(&self, t: impl Into<String>) -> RichText {
        title(t, 23.).color(self.text)
    }
    pub fn action(&self, ui: &mut Ui, label: &str, active: bool, width: f32) -> Response {
        ui.add_sized(
            [width.max(0.), 40.],
            Button::new(title(label, 15.).color(if active { self.ink } else { self.text }))
                .fill(if active { self.mint } else { self.raised })
                .stroke(Stroke::NONE)
                .corner_radius(10)
                .wrap_mode(TextWrapMode::Truncate),
        )
    }
    pub fn danger(&self, ui: &mut Ui, label: &str, width: f32) -> Response {
        ui.add_sized(
            [width.max(0.), 40.],
            Button::new(title(label, 15.).color(Color32::WHITE))
                .fill(self.alert)
                .stroke(Stroke::NONE)
                .corner_radius(10)
                .wrap_mode(TextWrapMode::Truncate),
        )
    }
    pub fn tabs(&self, ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
        if labels.is_empty() {
            return None;
        }
        let gap = 6.0;
        let avail = ui.available_width().max(1.0);
        let pad = ui.spacing().button_padding.x * 2.0;
        let font = FontId::proportional(15.);
        let widths: Vec<f32> = labels
            .iter()
            .map(|label| {
                let text = ui
                    .painter()
                    .layout_no_wrap((*label).to_owned(), font.clone(), self.text)
                    .size()
                    .x;
                (text + pad + 2.).ceil().min(avail)
            })
            .collect();
        let rows = pack_tab_rows(&widths, gap, avail);
        let mut clicked = None;
        for row in rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, w) in row {
                    let label = labels[i];
                    let on = i == selected;
                    if ui
                        .add_sized(
                            [w, 35.],
                            Button::new(RichText::new(label).size(15.).color(if on {
                                self.mint
                            } else {
                                self.sub
                            }))
                            .selected(on)
                            .corner_radius(9)
                            .fill(if on {
                                self.mint.gamma_multiply(0.10)
                            } else {
                                self.raised
                            })
                            .stroke(if on {
                                Stroke::new(1., self.mint.gamma_multiply(0.48))
                            } else {
                                Stroke::NONE
                            })
                            .wrap_mode(TextWrapMode::Truncate),
                        )
                        .clicked()
                    {
                        clicked = Some(i);
                    }
                }
            });
        }
        clicked
    }
    pub fn setup(&self, ui: &mut Ui, reduced: bool) {
        let style = ui.style_mut();
        style.spacing.item_spacing = vec2(10., 10.);
        style.spacing.button_padding = vec2(12., 7.);
        style.spacing.interact_size.y = 30.;
        style.animation_time = if reduced { 0. } else { 0.14 };
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
        style.visuals.override_text_color = Some(self.text);
        style.visuals.extreme_bg_color = self.bg;
        style.visuals.selection.bg_fill = self.mint.gamma_multiply(0.35);
        style.visuals.selection.stroke = Stroke::new(1., self.mint);
        style.visuals.widgets.inactive.weak_bg_fill = self.raised;
        style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1., self.border);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1., self.mint);
        style.visuals.widgets.active.bg_stroke = Stroke::new(2., self.violet);
    }
    pub fn illustration(&self, ui: &mut Ui, paired: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.), Sense::hover());
        let p = ui.painter_at(r);
        let c = r.center();
        let w = r.width().min(330.) / 330.;
        for y in -4..=4 {
            for x in -11..=11 {
                p.circle_filled(
                    c + vec2(x as f32 * 14. * w, y as f32 * 14.),
                    1.1,
                    self.border,
                );
            }
        }
        let line = Stroke::new(2., self.mint);
        let phone = c - vec2(116. * w, 0.);
        let monitor = c + vec2(108. * w, -3.);
        let frame = |center: Pos2, size: Vec2, radius: u8| {
            let rect = Rect::from_center_size(center, size * w);
            p.rect_filled(rect, radius, self.bg);
            p.rect_stroke(rect, radius, line, StrokeKind::Inside);
        };
        frame(phone, vec2(45., 82.), 9);
        p.circle_filled(phone - vec2(0., 33. * w), 1.8, self.mint);
        p.line_segment(
            [phone + vec2(-7., 33.) * w, phone + vec2(7., 33.) * w],
            line,
        );
        frame(monitor, vec2(88., 59.), 6);
        p.line_segment(
            [monitor + vec2(-43., 19.) * w, monitor + vec2(43., 19.) * w],
            line,
        );
        p.line_segment(
            [monitor + vec2(0., 29.) * w, monitor + vec2(0., 40.) * w],
            line,
        );
        p.line_segment(
            [monitor + vec2(-17., 40.) * w, monitor + vec2(17., 40.) * w],
            line,
        );
        let t = ui.ctx().animate_bool(ui.scope_id().with("paired"), paired);
        for (i, n) in [
            6., 13., 20., 11., 22., 40., 55., 27., 16., 32., 62., 41., 29., 17., 34., 22., 10.,
            15., 6.,
        ]
        .iter()
        .enumerate()
        {
            let h = (n * (1. + 0.25 * t) * w).max(4.);
            p.rect_filled(
                Rect::from_center_size(c + vec2((i as f32 * 7. - 77.) * w, 0.), vec2(3.5 * w, h)),
                2,
                if i % 3 == 0 { self.violet } else { self.mint },
            );
        }
    }
    fn bar(&self, ui: &mut Ui, _p: &Palette, db: f32, label: Option<&str>) {
        ui.horizontal(|ui| {
            if let Some(l) = label {
                ui.label(RichText::new(l).monospace().size(12.).color(self.sub));
            }
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
            for i in 0..64 {
                let x = r.left() + i as f32 * r.width() / 64.;
                let col = if (db + 60.) * 64. <= i as f32 * 60. {
                    self.raised
                } else if i > 59 {
                    self.alert
                } else if i > 51 {
                    self.violet
                } else {
                    self.mint
                };
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x, r.top()), vec2(r.width() / 64. - 2., 10.)),
                    2,
                    col,
                );
            }
        });
    }
    pub fn meter(&self, ui: &mut Ui, d: &DirectionSnapshot, mode: Mode, lang: Lang) {
        let db = 20. * d.peak.max(1e-5).log10();
        let db_l = 20. * d.peak_l.max(1e-5).log10();
        let db_r = 20. * d.peak_r.max(1e-5).log10();
        let db_text = if d.peak <= 0.0 {
            "−∞ dBFS".into()
        } else {
            i18n::fmt_db_fixed(lang, db)
        };
        ui.horizontal(|ui| {
            let key = platform::status_key_for_snapshot_dir(d);
            let status = i18n::tr(lang, key).unwrap_or("");
            ui.label(title(status, 17.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Reserve a fixed-width cell so changing digits never nudge
                // neighbouring widgets, and keep the number on the right.
                ui.allocate_ui_with_layout(
                    vec2(110., 22.),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let resp =
                            ui.label(RichText::new(db_text).monospace().color(if d.clipping {
                                self.alert
                            } else {
                                self.mint
                            }));
                        if d.clipping {
                            resp.on_hover_text(i18n::tr(lang, "controls.peak_limit").unwrap_or(""));
                        }
                    },
                );
            });
        });
        if mode == Mode::Speakers {
            self.bar(ui, self, db_l, Some("L"));
            self.bar(ui, self, db_r, Some("R"));
        } else {
            self.bar(ui, self, db, None);
        }
    }
}

/// Packs tab widths into rows that never exceed `avail` and stretches each
/// row to fill the available width. Keeps the UI from overflowing the window
/// when localized labels are longer than an equal share of one row.
fn pack_tab_rows(widths: &[f32], gap: f32, avail: f32) -> Vec<Vec<(usize, f32)>> {
    let avail = avail.max(1.0);
    let mut rows: Vec<Vec<(usize, f32)>> = Vec::new();
    let mut row: Vec<(usize, f32)> = Vec::new();
    let mut used = 0.0;
    for (i, &raw) in widths.iter().enumerate() {
        let w = raw.max(1.0).min(avail);
        let extra = if row.is_empty() { w } else { gap + w };
        if !row.is_empty() && used + extra > avail + 0.01 {
            rows.push(std::mem::take(&mut row));
            used = 0.0;
        }
        used += if row.is_empty() { w } else { gap + w };
        row.push((i, w));
    }
    if !row.is_empty() {
        rows.push(row);
    }
    for row in &mut rows {
        let total: f32 =
            row.iter().map(|(_, w)| *w).sum::<f32>() + gap * row.len().saturating_sub(1) as f32;
        let extra = (avail - total).max(0.0) / row.len() as f32;
        for (_, w) in row.iter_mut() {
            *w += extra;
        }
    }
    rows
}

pub fn ms(v: Option<f32>, lang: Lang) -> String {
    i18n::fmt_ms(lang, v)
}

#[derive(Default)]
pub struct History {
    values: VecDeque<[Option<f32>; 2]>,
    events: VecDeque<(usize, u8)>, // 0 pause, 1 loss, 2 profile, 3 reconnect
    last: Option<Instant>,
    stream: u64,
    cursor: Option<usize>,
    last_phase: Option<Phase>,
    last_profile: i32,
}
impl History {
    pub fn collect(&mut self, d: &DirectionSnapshot, profile: i32) {
        if self.stream != d.stream {
            let had = self.stream != 0;
            self.stream = d.stream;
            self.values.clear();
            self.events.clear();
            self.last = None;
            self.cursor = None;
            if had && d.stream != 0 {
                self.events.push_back((0, 3));
            }
        }
        if d.stream == 0 {
            return;
        }
        if self
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        {
            if let Some(t) = self.last {
                let missing = (t.elapsed().as_millis() / 250).min(240) as usize;
                for _ in 1..missing {
                    self.values.push_front([None, None])
                }
                if missing > 1 {
                    self.events.push_back((0, 1));
                }
            }
            self.last = Some(Instant::now());
            self.values.push_front([d.delay, d.average]);
            self.values.truncate(240);
            if self.last_phase != Some(d.phase)
                && matches!(d.phase, Phase::Paused | Phase::Muted | Phase::Stopping)
            {
                self.events.push_back((0, 0));
            }
            if self.last_profile != profile && self.last_profile != 0 {
                self.events.push_back((0, 2));
            }
            self.last_phase = Some(d.phase);
            self.last_profile = profile;
            while self.events.len() > 32 {
                self.events.pop_front();
            }
        }
    }
    pub fn recent(&self) -> Vec<Option<f32>> {
        self.values.iter().take(120).map(|p| p[0]).collect()
    }
    pub fn draw(&mut self, ui: &mut Ui, p: &Palette, lang: Lang, h: f32) {
        let (r, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), h.max(40.)),
            Sense::click_and_drag(),
        );
        if response.clicked() {
            response.request_focus();
        }
        let a = ui.painter_at(r);
        let max = self
            .values
            .iter()
            .flatten()
            .flatten()
            .copied()
            .fold(40., f32::max);
        let max = (max / 20.).ceil() * 20.;
        let plot = r.shrink2(vec2(0., 10.));
        let width = r.width() - 45.;
        let x = |i: usize| r.right() - i as f32 * width / 239.;
        for i in 0..=4 {
            let y = plot.top() + i as f32 * plot.height() / 4.;
            a.line_segment([pos2(x(239), y), pos2(x(0), y)], (1., p.border));
            if i % 2 == 0 {
                a.text(
                    pos2(r.left(), y),
                    Align2::LEFT_CENTER,
                    format!("{:.0}", max * (4 - i) as f32 / 4.),
                    FontId::monospace(11.),
                    p.sub,
                );
            }
        }
        for (idx, kind) in &self.events {
            let ex = r.right() - (*idx as f32) * width / 239.;
            let col = match kind {
                0 => p.warn,
                1 => p.alert,
                2 => p.violet,
                _ => p.sub,
            };
            a.line_segment([pos2(ex, plot.top()), pos2(ex, plot.bottom())], (1., col));
        }
        for j in 0..2 {
            let mut prev = None;
            for (i, v) in self.values.iter().enumerate() {
                let now = v[j].map(|n| pos2(x(i), plot.bottom() - n / max * plot.height()));
                if let (Some(old), Some(cur)) = (prev, now)
                    && (j == 0 || i % 4 < 2)
                {
                    a.line_segment([old, cur], (1.8, if j == 0 { p.mint } else { p.violet }));
                }
                prev = now;
            }
        }
        if !self.values.iter().any(|v| v[0].is_some()) {
            a.text(
                plot.center(),
                Align2::CENTER_CENTER,
                i18n::tr(lang, "stats.graph_empty").unwrap_or(""),
                FontId::proportional(14.),
                p.sub,
            );
        }
        if response.has_focus() {
            let i = self.cursor.get_or_insert(0);
            if ui.input(|k| k.key_pressed(Key::ArrowLeft)) {
                *i = (*i + 4).min(239)
            }
            if ui.input(|k| k.key_pressed(Key::ArrowRight)) {
                *i = i.saturating_sub(4)
            }
        } else {
            self.cursor = None;
        }
        let cursor = response
            .hover_pos()
            .map(|pos| ((r.right() - pos.x) / width * 239.).round().clamp(0., 239.) as usize)
            .or(self.cursor);
        if let Some(i) = cursor {
            let v = self.values.get(i).copied().unwrap_or_default();
            a.line_segment(
                [pos2(x(i), plot.top()), pos2(x(i), plot.bottom())],
                (1., p.text),
            );
            let seconds = i18n::fmt_num(lang, i as f32 / 4., 2);
            let label = format!(
                "{} {}    {}    {} {}",
                i18n::minus(lang),
                seconds,
                ms(v[0], lang),
                i18n::tr(lang, "stats.average").unwrap_or(""),
                ms(v[1], lang),
            );
            let rect = Rect::from_min_size(
                pos2((x(i) - 120.).clamp(r.left(), r.right() - 250.), r.top()),
                vec2(250., 22.),
            );
            a.rect_filled(rect, 6, p.raised);
            a.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.),
                p.text,
            );
        }
    }
}

#[derive(Default)]
pub struct HistorySet {
    pub mic: History,
    pub speakers: History,
}
impl HistorySet {
    pub fn collect(&mut self, s: &Snapshot) {
        self.mic.collect(&s.mic, s.settings.profile);
        self.speakers.collect(&s.speakers, s.settings.profile);
    }
    pub fn history(&self, mode: Mode) -> &History {
        match mode {
            Mode::Mic => &self.mic,
            Mode::Speakers => &self.speakers,
        }
    }
    pub fn history_mut(&mut self, mode: Mode) -> &mut History {
        match mode {
            Mode::Mic => &mut self.mic,
            Mode::Speakers => &mut self.speakers,
        }
    }
    pub fn recent(&self, mode: Mode) -> Vec<Option<f32>> {
        self.history(mode).recent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_rows_fit_available_width_and_keep_order() {
        let widths = [140., 80., 210., 120., 230., 200.];
        for avail in [460., 520., 760., 900.] {
            let rows = pack_tab_rows(&widths, 6., avail);
            let mut seen = Vec::new();
            for row in &rows {
                let total: f32 = row.iter().map(|(_, w)| *w).sum::<f32>()
                    + 6. * row.len().saturating_sub(1) as f32;
                assert!(total <= avail + 0.05, "row {total} > {avail}");
                for (i, w) in row {
                    assert!(*w > 0.);
                    seen.push(*i);
                }
            }
            assert_eq!(seen, (0..widths.len()).collect::<Vec<_>>());
        }
        // A single label wider than the viewport is clamped, never overflowed.
        let rows = pack_tab_rows(&[800.], 6., 400.);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0].1, 400.);
    }

    #[test]
    fn histories_are_independent_and_preserved_on_tab_switch() {
        let mut s = Snapshot::default();
        s.mic.stream = 41;
        s.mic.delay = Some(20.0);
        s.speakers.stream = 42;
        s.speakers.delay = Some(50.0);
        let mut h = HistorySet::default();
        h.collect(&s);
        h.collect(&s);
        assert!(h.mic.recent().contains(&Some(20.0)));
        assert!(h.speakers.recent().contains(&Some(50.0)));
        // collecting the same snapshot never resets the other direction
        assert_eq!(h.mic.recent().len(), 1);
        assert_eq!(h.speakers.recent().len(), 1);
    }
}
