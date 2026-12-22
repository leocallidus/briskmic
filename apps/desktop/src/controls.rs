use super::*;
use bm_domain::DirectionSnapshot;
use visual::{Palette, ms};

const DIRS: [Mode; 2] = [Mode::Mic, Mode::Speakers];

impl Desktop {
    fn flow_active(s: &Snapshot, mode: Mode) -> bool {
        let d = s.direction(mode);
        matches!(
            d.phase,
            Phase::Preparing
                | Phase::Waiting
                | Phase::Live
                | Phase::Stopping
                | Phase::Testing
                | Phase::Review
        ) || d.stream != 0
            || d.outgoing
            || d.requested
            || s.pending_add == Some(mode)
            || s.pending_intent == Some(mode)
    }
    fn any_busy(s: &Snapshot) -> bool {
        DIRS.iter().any(|m| {
            let d = s.direction(*m);
            d.phase.busy()
                || d.outgoing
                || d.requested
                || s.pending_add == Some(*m)
                || s.pending_intent == Some(*m)
        })
    }
    fn duplex_visible(s: &Snapshot) -> bool {
        Self::flow_active(s, Mode::Mic)
            || Self::flow_active(s, Mode::Speakers)
            || s.mic.phase.active()
            || s.speakers.phase.active()
    }
    fn primary_action(&self, s: &Snapshot, mode: Mode) -> (String, Action, bool) {
        let d = s.direction(mode);
        let other_active = Self::flow_active(s, mode.other())
            && !matches!(
                s.direction(mode.other()).phase,
                Phase::Ready | Phase::Muted | Phase::Paused | Phase::Idle
            );
        let add = other_active && s.duplex_capable && s.route_eligible;
        if d.phase == Phase::Stopping {
            return (
                self.t("controls.stopping"),
                Action::StopDirection(mode),
                false,
            );
        }
        if d.phase == Phase::Review && mode == Mode::Mic {
            return (self.t("controls.replay"), Action::Replay, true);
        }
        if d.phase == Phase::Testing {
            return if mode == Mode::Mic {
                (self.t("controls.finish_test"), Action::FinishTest, true)
            } else {
                (
                    self.t("controls.cancel_test"),
                    Action::StopDirection(mode),
                    true,
                )
            };
        }
        if d.phase == Phase::Preparing {
            return (
                self.t("controls.cancel_test"),
                Action::StopDirection(mode),
                true,
            );
        }
        if d.outgoing || d.requested || s.pending_add == Some(mode) {
            return (
                self.t("controls.cancel_request"),
                Action::CancelDirection(mode),
                true,
            );
        }
        match (mode, d.phase) {
            (Mode::Mic, Phase::Live | Phase::Waiting) => {
                (self.t("mic.mute"), Action::StopDirection(Mode::Mic), true)
            }
            (Mode::Speakers, Phase::Live | Phase::Waiting) => (
                self.t("spk.pause"),
                Action::StopDirection(Mode::Speakers),
                true,
            ),
            (Mode::Mic, Phase::Muted) => {
                if add {
                    (
                        self.t("duplex.add_mic"),
                        Action::AddDirection(Mode::Mic),
                        true,
                    )
                } else {
                    (self.t("mic.request"), Action::Request, true)
                }
            }
            (Mode::Speakers, Phase::Paused) => {
                if add {
                    (
                        self.t("duplex.add_speakers"),
                        Action::AddDirection(Mode::Speakers),
                        true,
                    )
                } else {
                    (self.t("spk.continue"), Action::Start, true)
                }
            }
            (Mode::Mic, _) => {
                if add {
                    (
                        self.t("duplex.add_mic"),
                        Action::AddDirection(Mode::Mic),
                        true,
                    )
                } else {
                    (self.t("mic.request"), Action::Request, true)
                }
            }
            (Mode::Speakers, _) => {
                if add {
                    (
                        self.t("duplex.add_speakers"),
                        Action::AddDirection(Mode::Speakers),
                        true,
                    )
                } else {
                    (self.t("spk.play_on_phone"), Action::Start, true)
                }
            }
        }
    }
    fn metrics_title(&self, mode: Mode) -> String {
        self.t(if mode == Mode::Mic {
            "stats.mic"
        } else {
            "stats.speakers"
        })
    }
    fn mode_label(&self, mode: Mode) -> String {
        self.t(if mode == Mode::Mic {
            "mode.mic"
        } else {
            "mode.speakers"
        })
    }
    fn route_name(mode: Mode) -> &'static str {
        if mode == Mode::Mic {
            "briskmic Microphone"
        } else {
            "briskmic Speakers"
        }
    }
    pub(super) fn controls(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let labels = [self.t("mode.mic"), self.t("mode.speakers")];
        let selected_idx = self.metrics_mode.index();
        if let Some(i) = p.tabs(ui, &[&labels[0], &labels[1]], selected_idx) {
            let mode = DIRS[i];
            self.metrics_mode = mode;
            if !Self::any_busy(s)
                && s.mode != mode
                && !s.mic.phase.busy()
                && !s.speakers.phase.busy()
                && !s.mic.phase.active()
                && !s.speakers.phase.active()
            {
                self.engine.dispatch(Action::Change(mode));
            }
        }
        match self.layout {
            ViewLayout::Standard => self.standard_layout(ui, p, s),
            ViewLayout::Compact => self.compact_layout(ui, p, s),
            ViewLayout::Diagnostics => self.diagnostics_layout(ui, p, s),
        }
    }
    fn direction_card(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, mode: Mode) {
        let dir = s.direction(mode).clone();
        let w = ui.available_width();
        p.card()
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width((w - 34.).max(120.));
                ui.horizontal(|ui| {
                    ui.label(visual::title(self.mode_label(mode), 17.));
                    ui.add(
                        Label::new(p.hint(self.t(if mode == Mode::Mic {
                            "route.input"
                        } else {
                            "route.output"
                        })))
                        .truncate(),
                    );
                    let name = Self::route_name(mode);
                    if ui
                        .link(RichText::new(name).monospace().color(p.mint))
                        .on_hover_text(self.t("route.copy_hint"))
                        .clicked()
                    {
                        ui.ctx().copy_text(name.into());
                    }
                    if dir.clipping && mode == Mode::Mic {
                        // Keep the card stable at narrow widths; the dB value
                        // is already coloured and carries the same explanation
                        // as a tooltip.
                        let text = self.t("controls.peak_limit");
                        if ui.available_width() >= visual::text_width(ui, &text, 15.) + 4. {
                            ui.add(Label::new(RichText::new(text).color(p.alert)).truncate());
                        }
                    }
                    if mode == Mode::Speakers && dir.phase == Phase::Waiting {
                        ui.add(
                            Label::new(
                                RichText::new(self.t("controls.choose_output")).color(p.violet),
                            )
                            .truncate(),
                        );
                    }
                    if mode == Mode::Mic && dir.phase == Phase::Testing {
                        ui.add(
                            Label::new(self.tf(
                                "controls.test_time",
                                &[i18n::fmt_num(self.lang, dir.test_ms as f32 / 1000., 1)],
                            ))
                            .truncate(),
                        );
                    }
                });
                p.meter(ui, &dir, mode, self.lang);
                if !dir.notice_code.is_empty() {
                    let text = i18n::notice(self.lang, &dir.notice_code);
                    ui.colored_label(
                        if dir.notice_code.starts_with("route.")
                            || dir.notice_code.contains("close")
                        {
                            p.alert
                        } else {
                            p.violet
                        },
                        text,
                    );
                }
                ui.horizontal(|ui| {
                    let (label, max, min, val, field) = if mode == Mode::Mic {
                        (self.t("controls.gain"), 24, -12, s.settings.gain, "gain")
                    } else {
                        (
                            self.t("controls.volume"),
                            100,
                            0,
                            s.settings.volume,
                            "volume",
                        )
                    };
                    ui.label(p.hint(label));
                    let gap = ui.spacing().item_spacing.x;
                    let value_w = 86.;
                    let reset_w = 72.;
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - value_w - reset_w - gap * 2.).max(80.);
                    let mut v = val;
                    if ui
                        .add(
                            Slider::new(&mut v, min..=max)
                                .show_value(false)
                                .trailing_fill(true),
                        )
                        .changed()
                    {
                        self.engine.dispatch(if field == "gain" {
                            Action::Gain(v)
                        } else {
                            Action::Volume(v)
                        });
                    }
                    let text = if field == "gain" {
                        i18n::fmt_db(self.lang, v as f32)
                    } else {
                        format!("{v} %")
                    };
                    // Fixed-width value and reset cells stop the digit count
                    // from shifting adjacent controls while dragging.
                    ui.allocate_ui_with_layout(
                        vec2(value_w, 22.),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.label(RichText::new(text).monospace().color(p.mint));
                        },
                    );
                    if ui
                        .add_sized(
                            [reset_w, 24.],
                            Button::new(RichText::new(self.t("nav.reset")).size(13.)),
                        )
                        .clicked()
                    {
                        self.engine.dispatch(if field == "gain" {
                            Action::Gain(0)
                        } else {
                            Action::Volume(80)
                        });
                    }
                });
                let (label, cmd, enabled) = self.primary_action(s, mode);
                let review = dir.phase == Phase::Review || dir.phase == Phase::Testing;
                let test_label = if review {
                    self.t("controls.delete")
                } else if mode == Mode::Mic {
                    self.t("controls.test_mic")
                } else {
                    self.t("controls.test_spk")
                };
                let space = ui.available_width();
                let pad = 28.;
                let primary_w = (visual::title_width(ui, &label, 15.) + pad).ceil();
                let secondary_w = (visual::title_width(ui, &test_label, 15.) + pad).ceil();
                let secondary = secondary_w.min(space);
                let primary = if primary_w + secondary + 10. <= space {
                    space - secondary - 10.
                } else {
                    primary_w.min(space)
                };
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        if p.action(ui, &label, true, primary).clicked() {
                            self.engine.dispatch(cmd.clone());
                        }
                    });
                    ui.add_enabled_ui(
                        !matches!(dir.phase, Phase::Stopping | Phase::Preparing),
                        |ui| {
                            if p.action(ui, &test_label, false, secondary).clicked() {
                                if review {
                                    self.engine.dispatch(Action::StopDirection(mode));
                                } else {
                                    self.dlg = Some(Dialog::Test);
                                    self.test_mode = mode;
                                }
                            }
                        },
                    );
                });
            });
    }
    fn add_direction_ui(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, active: Mode) {
        let other = active.other();
        if let Some(pending) = s.pending_add.or(s.pending_intent) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.violet, i18n::notice(self.lang, "duplex.wait_phone"));
                if ui.small_button(self.t("nav.cancel")).clicked() {
                    self.engine.dispatch(Action::CancelDirection(pending));
                }
            });
            return;
        }
        if Self::flow_active(s, other) && s.direction(other).phase != Phase::Stopping {
            return;
        }
        if s.duplex_capable && s.route_eligible {
            let label = self.t(if other == Mode::Mic {
                "duplex.add_mic"
            } else {
                "duplex.add_speakers"
            });
            if p.action(ui, &label, false, 240.).clicked() {
                self.engine.dispatch(Action::AddDirection(other));
            }
        } else if s.extension && !s.route_eligible {
            ui.horizontal_wrapped(|ui| {
                ui.label(p.hint(i18n::notice(self.lang, "duplex.not_eligible")));
                ui.label(p.hint(self.t("duplex.keep_single")));
            });
        }
    }
    fn stop_all_button(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, width: f32) {
        let enabled = Self::any_busy(s)
            || s.mic.phase.active()
            || s.speakers.phase.active()
            || s.mic.phase == Phase::Review;
        ui.add_enabled_ui(enabled, |ui| {
            if p.danger(ui, &self.t("controls.stop_all"), width).clicked() {
                self.retest = false;
                self.engine.dispatch(Action::StopAll);
            }
        });
    }
    fn stats_grid(&self, ui: &mut Ui, p: &Palette, s: &Snapshot, mode: Mode, compact: bool) {
        let d = s.direction(mode);
        let values = [
            (
                self.t("stats.current_short"),
                ms(d.delay, self.lang),
                p.mint,
            ),
            (self.t("stats.average"), ms(d.average, self.lang), p.violet),
            (
                self.t("stats.loss"),
                d.loss
                    .map(|x| i18n::fmt_pct(self.lang, x))
                    .unwrap_or_else(|| "—".into()),
                if d.warn { p.alert } else { p.text },
            ),
            (
                self.t("stats.buffer"),
                if d.target == 0 {
                    "—".into()
                } else {
                    i18n::fmt_buffer(self.lang, d.fill, d.target)
                },
                p.text,
            ),
        ];
        let _ = compact;
        for row in values.chunks(2) {
            ui.columns(row.len(), |cols| {
                for (ui, (name, value, color)) in cols.iter_mut().zip(row) {
                    let width = ui.available_width();
                    p.card()
                        .inner_margin(Margin::symmetric(12, 7))
                        .corner_radius(10)
                        .show(ui, |ui| {
                            ui.set_width((width - 26.).max(60.));
                            ui.spacing_mut().item_spacing.y = 3.;
                            ui.label(p.hint(name.clone()));
                            ui.label(
                                RichText::new(value.clone())
                                    .size(18.)
                                    .strong()
                                    .monospace()
                                    .color(*color),
                            );
                        });
                }
            });
        }
        // Reserve one row so a transient warning cannot shift the layout below.
        let (warn_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
        if d.warn {
            ui.put(
                warn_rect,
                Label::new(RichText::new(self.t("stats.warn")).color(p.alert)).truncate(),
            );
        }
    }
    fn profile_tabs(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let labels = [
            self.t("profile.auto"),
            self.t("profile.fast"),
            self.t("profile.stable"),
        ];
        let selected = (s.settings.profile.clamp(1, 3) - 1) as usize;
        if let Some(i) = p.tabs(ui, &[&labels[0], &labels[1], &labels[2]], selected) {
            self.engine.dispatch(Action::Profile(i as i32 + 1));
        }
    }
    fn graph_block(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, mode: Mode, h: f32) {
        let d = s.direction(mode);
        let lang = self.lang;
        ui.horizontal(|ui| {
            if ui
                .button(if self.expanded {
                    self.t("stats.graph_collapse")
                } else {
                    self.t("stats.graph_expand")
                })
                .clicked()
            {
                self.expanded = !self.expanded;
            }
            ui.label(p.hint(self.t("stats.graph_hint")));
            if ui.available_width() > 260. {
                ui.label(p.hint(format!("{}   {}", self.t("stats.rtt"), ms(d.rtt, lang))));
            }
        });
        if self.expanded || self.layout == ViewLayout::Diagnostics {
            self.histories.history_mut(mode).draw(ui, p, lang, h);
        }
    }
    fn extra_diagnostics(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, mode: Mode) {
        let d: &DirectionSnapshot = s.direction(mode);
        ui.add(
            Label::new(p.hint(self.tf(
                "stats.window",
                &[
                    i18n::fmt_num(self.lang, d.elapsed as f32 / 1000., 1),
                    d.missing.to_string(),
                    d.expected.to_string(),
                    i18n::fmt_num(self.lang, d.jitter, 1),
                ],
            )))
            .truncate(),
        );
        ui.add(
            Label::new(p.hint(format!(
                "{}   ·   {}   ·   {}",
                self.tf("stats.underruns", &[d.underruns.to_string()]),
                self.tf("stats.overruns", &[d.overruns.to_string()]),
                self.t("stats.buffer_note"),
            )))
            .truncate(),
        );
        ui.add(
            Label::new(p.hint(format!(
                "{}   ·   {}   ·   {}",
                self.t("delay.app"),
                self.t("stats.rtt"),
                ms(d.rtt, self.lang),
            )))
            .truncate(),
        );
        ui.horizontal_wrapped(|ui| {
            if p.action(ui, &self.t("dlg.save_report"), false, 190.)
                .clicked()
            {
                self.open_report();
            }
            if p.action(ui, &self.t("history.save"), false, 170.).clicked() {
                self.open_save_preview();
            }
            if p.action(ui, &self.t("history.open"), false, 190.).clicked() {
                self.open_history();
            }
            ui.label(p.hint(self.t(if d.rtt.is_some() {
                "stats.current"
            } else {
                "diagnostics.unavailable"
            })));
        });
        if let Some(sum) = &d.summary {
            let loss = sum
                .loss_pct()
                .map(|v| i18n::fmt_pct(self.lang, v as f32))
                .unwrap_or_else(|| "—".into());
            let p95 = sum.app.p95_us.map(|v| v as f32 / 1000.);
            ui.add(
                Label::new(p.hint(format!(
                    "{} {} · {} {} · p95 {} · {}",
                    self.t("history.active"),
                    i18n::fmt_num(self.lang, sum.active_us as f32 / 1_000_000.0, 1),
                    self.t("stats.loss"),
                    loss,
                    ms(p95, self.lang),
                    self.t(if d.summary_final {
                        "history.final"
                    } else {
                        "history.incomplete"
                    })
                )))
                .truncate(),
            );
        } else if !s.summaries {
            ui.label(p.hint(self.t("history.peer_unsupported")));
        } else {
            // summary unavailable for this direction is shown as a dash, never 0
            ui.label(p.hint(format!("{} —", self.t("history.summary_missing"))));
        }
    }
    fn standard_layout(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let selected = self.metrics_mode;
        let visible = Self::duplex_visible(s);
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if visible {
                    for mode in DIRS {
                        if Self::flow_active(s, mode)
                            || (mode == s.mode
                                && s.direction(mode).phase.online()
                                && !Self::flow_active(s, mode.other()))
                        {
                            self.direction_card(ui, p, s, mode);
                        }
                    }
                    // Show the other stopped direction only as an add control.
                    let active = if Self::flow_active(s, Mode::Mic) {
                        Mode::Mic
                    } else {
                        Mode::Speakers
                    };
                    self.add_direction_ui(ui, p, s, active);
                } else {
                    self.direction_card(ui, p, s, selected);
                }
                let show_mode = self.metrics_mode;
                ui.label(p.heading(self.metrics_title(show_mode)));
                self.stats_grid(ui, p, s, show_mode, false);
                self.graph_block(ui, p, s, show_mode, if self.expanded { 160. } else { 65. });
                if self.expanded {
                    self.extra_diagnostics(ui, p, s, show_mode);
                }
                self.profile_tabs(ui, p, s);
                ui.horizontal_wrapped(|ui| {
                    if p.action(ui, &self.t("history.save"), false, 180.).clicked() {
                        self.open_save_preview();
                    }
                    if p.action(ui, &self.t("history.open"), false, 200.).clicked() {
                        self.open_history();
                    }
                });
                ui.add_space(4.);
                self.stop_all_button(ui, p, s, ui.available_width().min(320.));
            });
    }
    fn compact_row(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, mode: Mode) {
        let d = s.direction(mode).clone();
        p.card()
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(visual::title(self.mode_label(mode), 15.));
                    let (label, cmd, enabled) = self.primary_action(s, mode);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            if ui
                                .add(Button::new(label).wrap_mode(TextWrapMode::Truncate))
                                .clicked()
                            {
                                self.engine.dispatch(cmd.clone());
                            }
                        });
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(Label::new(p.hint(Self::route_name(mode))).truncate());
                    let key = platform::status_key_for_snapshot_dir(&d);
                    ui.add(
                        Label::new(
                            RichText::new(i18n::tr(self.lang, key).unwrap_or(""))
                                .size(13.)
                                .color(p.mint),
                        )
                        .truncate(),
                    );
                });
                ui.horizontal(|ui| {
                    let (l, r) = if mode == Mode::Speakers {
                        (d.peak_l, d.peak_r)
                    } else {
                        (d.peak_l, d.peak)
                    };
                    let dl = 20. * l.max(1e-5).log10();
                    let dr = 20. * r.max(1e-5).log10();
                    let label = if mode == Mode::Speakers {
                        format!(
                            "L {}   R {}",
                            i18n::fmt_db_fixed(self.lang, dl),
                            i18n::fmt_db_fixed(self.lang, dr)
                        )
                    } else {
                        i18n::fmt_db_fixed(self.lang, dl)
                    };
                    ui.allocate_ui_with_layout(
                        vec2(104., 20.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(RichText::new(label).monospace().size(13.).color(p.mint));
                        },
                    );
                    if d.clipping && mode == Mode::Mic {
                        ui.add(
                            Label::new(RichText::new(self.t("controls.peak_limit")).color(p.alert))
                                .truncate(),
                        );
                    }
                });
            });
    }
    fn compact_layout(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.compact_body(ui, p, s));
    }

    fn compact_body(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let active_mic = Self::flow_active(s, Mode::Mic);
        let active_spk = Self::flow_active(s, Mode::Speakers);
        if active_mic || active_spk || Self::duplex_visible(s) {
            for mode in DIRS {
                if Self::flow_active(s, mode)
                    || (mode == s.mode && !Self::flow_active(s, mode.other()))
                {
                    self.compact_row(ui, p, s, mode);
                }
            }
            let active = if active_mic {
                Mode::Mic
            } else {
                Mode::Speakers
            };
            self.add_direction_ui(ui, p, s, active);
        } else {
            self.compact_row(ui, p, s, self.metrics_mode);
        }
        let show_mode = self.metrics_mode;
        ui.label(p.hint(self.metrics_title(show_mode)));
        self.stats_grid(ui, p, s, show_mode, true);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 8.) / 2.;
            self.stop_all_button(ui, p, s, w);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(self.t("nav.details")).clicked() {
                    self.expanded = !self.expanded;
                }
            });
        });
        if self.expanded {
            self.direction_card(ui, p, s, show_mode);
            self.profile_tabs(ui, p, s);
            ui.horizontal_wrapped(|ui| {
                if ui.button(self.t("history.save")).clicked() {
                    self.open_save_preview();
                }
                if ui.button(self.t("history.open")).clicked() {
                    self.open_history();
                }
            });
            self.graph_block(ui, p, s, show_mode, 90.);
        }
    }
    fn diagnostics_layout(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        // Graph height depends only on the viewport, never on transient text
        // widths, and the whole view scrolls if the window is very short.
        let view_h = ui.available_height();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.diagnostics_body(ui, p, s, view_h));
    }

    fn diagnostics_body(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, view_h: f32) {
        let active_mic = Self::flow_active(s, Mode::Mic);
        let active_spk = Self::flow_active(s, Mode::Speakers);
        for mode in DIRS {
            if Self::flow_active(s, mode) || (mode == s.mode && !Self::flow_active(s, mode.other()))
            {
                let d = s.direction(mode).clone();
                p.card()
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        let db = if d.peak > 0.0 {
                            i18n::fmt_db_fixed(self.lang, 20. * d.peak.log10())
                        } else {
                            "−∞ dBFS".into()
                        };
                        let db_color = if d.clipping { p.alert } else { p.mint };
                        let clipping = d.clipping && mode == Mode::Mic;
                        let title = visual::title(self.mode_label(mode), 16.);
                        let wide = ui.available_width() >= 620.;
                        ui.horizontal(|ui| {
                            ui.add(Label::new(title).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (label, cmd, enabled) = self.primary_action(s, mode);
                                ui.add_enabled_ui(enabled, |ui| {
                                    if ui
                                        .add(Button::new(label).wrap_mode(TextWrapMode::Truncate))
                                        .clicked()
                                    {
                                        self.engine.dispatch(cmd.clone());
                                    }
                                });
                                if wide {
                                    ui.allocate_ui_with_layout(
                                        vec2(110., 22.),
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            let resp = ui.label(
                                                RichText::new(db.as_str())
                                                    .monospace()
                                                    .color(db_color),
                                            );
                                            if clipping {
                                                resp.on_hover_text(self.t("controls.peak_limit"));
                                            }
                                        },
                                    );
                                    if clipping {
                                        ui.add(
                                            Label::new(
                                                RichText::new(self.t("controls.peak_limit"))
                                                    .color(p.alert),
                                            )
                                            .truncate(),
                                        );
                                    }
                                }
                            });
                        });
                        if !wide {
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(110., 22.),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        let resp = ui.label(
                                            RichText::new(db.as_str()).monospace().color(db_color),
                                        );
                                        if clipping {
                                            resp.on_hover_text(self.t("controls.peak_limit"));
                                        }
                                    },
                                );
                                if clipping {
                                    ui.add(
                                        Label::new(
                                            RichText::new(self.t("controls.peak_limit"))
                                                .color(p.alert),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        }
                    });
            }
        }
        if active_mic || active_spk {
            let active = if active_mic {
                Mode::Mic
            } else {
                Mode::Speakers
            };
            self.add_direction_ui(ui, p, s, active);
        }
        let show_mode = self.metrics_mode;
        ui.horizontal_wrapped(|ui| {
            ui.label(visual::title(self.metrics_title(show_mode), 18.));
            self.stop_all_button(ui, p, s, 190.);
        });
        self.stats_grid(ui, p, s, show_mode, true);
        let d = s.direction(show_mode).clone();
        ui.add(
            Label::new(p.hint(format!(
                "{} {}   ·   {} {}   ·   {} {}   ·   {} {}",
                self.t("stats.rtt"),
                ms(d.rtt, self.lang),
                self.t("stats.jitter"),
                ms(Some(d.jitter), self.lang),
                self.t("stats.underruns"),
                d.underruns,
                self.t("stats.overruns"),
                d.overruns,
            )))
            .truncate(),
        );
        let graph_h = (view_h - 500.).clamp(140., 520.);
        self.histories
            .history_mut(show_mode)
            .draw(ui, p, self.lang, graph_h);
        self.extra_diagnostics(ui, p, s, show_mode);
        self.profile_tabs(ui, p, s);
    }
}
