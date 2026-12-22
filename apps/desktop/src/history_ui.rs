use super::*;
use bm_history::{self as hist, *};

#[derive(Clone, Debug)]
pub enum DeleteTarget {
    One(String, IndexEntry),
    All(usize),
}

#[derive(Clone)]
pub struct PreviewState {
    pub session: SavedSession,
    pub source_key: String,
    pub update_id: Option<String>,
}

#[derive(Default)]
pub struct HistoryUi {
    pub filter_transport: Option<TransportKind>,
    pub filter_direction: Option<Mode>,
    pub selected: Vec<String>,
    pub replace_prompt: Option<String>,
    pub cache: std::collections::BTreeMap<String, Result<SavedSession, HistoryError>>,
    pub detail_id: Option<String>,
    pub compare_open: bool,
    pub compare_direction: Option<Mode>,
    pub compare_boundary: Option<DelayBoundary>,
    pub preview: Option<PreviewState>,
    pub delete_target: Option<DeleteTarget>,
    pub error: String,
    pub compare_error: String,
    pub last_saved: Option<(String, String)>,
    pub last_session_key: String,
    pub last_attempt: u64,
}
fn history_lang(lang: i18n::Lang) -> HistoryLang {
    match lang {
        i18n::Lang::Ru => HistoryLang::Ru,
        i18n::Lang::En => HistoryLang::En,
    }
}
fn condition_raw(field: ConditionField, v: &str) -> String {
    match field {
        ConditionField::Os => match v {
            "Linux" => "Linux".into(),
            "Windows" => "Windows".into(),
            "Android" => "Android".into(),
            _ => "unknown".into(),
        },
        _ => v.to_string(),
    }
}
fn format_time_utc(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, mi) = (rem / 3600, (rem % 3600) / 60);
    // Civil date from Unix days (Howard Hinnant algorithm).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}")
}

impl Desktop {
    pub(crate) fn open_history(&mut self) {
        self.history_ui.error.clear();
        self.history_ui.compare_error.clear();
        if self.history_store.is_some() && self.history_ui.cache.len() > 64 {
            self.history_ui.cache.clear();
        }
        self.dlg = Some(Dialog::History);
    }
    pub(crate) fn open_save_preview(&mut self) {
        self.message_code.clear();
        let s = self.engine.snapshot();
        let now = Self::now_utc();
        let capture = hist::capture_for_snapshot(&s);
        let payload = match hist::draft_from_snapshot(&s, capture, env!("CARGO_PKG_VERSION"), now) {
            Ok(p) => p,
            Err(e) => {
                self.set_message(e.code());
                return;
            }
        };
        let source_key = if !self.history_ui.last_session_key.is_empty()
            && self.history_ui.last_attempt == s.attempt_generation
        {
            format!(
                "{}-{}",
                self.history_ui.last_session_key,
                if capture == CaptureKind::CurrentSlice {
                    "slice"
                } else {
                    "final"
                }
            )
        } else if s.session != 0 {
            format!(
                "{}-{}-{}",
                s.attempt_generation,
                s.session,
                if capture == CaptureKind::CurrentSlice {
                    "slice"
                } else {
                    "final"
                }
            )
        } else {
            format!(
                "{}-{}-{}",
                s.attempt_generation,
                s.profile_id,
                if capture == CaptureKind::CurrentSlice {
                    "slice"
                } else {
                    "final"
                }
            )
        };
        let existing = self
            .history_ui
            .last_saved
            .as_ref()
            .filter(|(k, _)| k == &source_key)
            .map(|(_, id)| id.clone())
            .filter(|id| self.history_ui.cache.contains_key(id) || self.history_store.is_some());
        let Some(store) = self.history_store.as_mut() else {
            let code = if self.history_error.is_empty() {
                "storage.unavailable".to_string()
            } else {
                self.history_error.clone()
            };
            self.set_message(&code);
            return;
        };
        let result = if let Some(id) = &existing {
            store
                .preview_update(id, payload, now)
                .map(|session| (session, Some(id.clone())))
        } else {
            store.preview(payload, now).map(|session| (session, None))
        };
        match result {
            Ok((session, update_id)) => {
                self.history_ui.error.clear();
                self.history_ui.preview = Some(PreviewState {
                    session,
                    source_key,
                    update_id,
                });
                self.dlg = Some(Dialog::SavePreview);
            }
            Err(e) => {
                self.history_ui.error = e.code().into();
                self.set_message(e.code());
            }
        }
    }

    pub(crate) fn save_preview_dialog(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let w = visual::dialog_width(ui, 560.);
        ui.set_width(w);
        ui.label(p.heading(self.t("history.preview")));
        self.quick_stop_row(ui, p, s, w);
        ui.separator();
        let Some(preview) = self.history_ui.preview.clone() else {
            self.dlg = Some(Dialog::History);
            return;
        };
        let lang = history_lang(self.lang);
        let preview_h = (ui.ctx().content_rect().height() - 300.).clamp(80., 360.);
        ScrollArea::vertical().max_height(preview_h).show(ui, |ui| {
            ui.label(p.hint(self.t("history.preview_note")));
            ui.label(p.hint(self.t("history.privacy_note")));
            let c = &preview.session.payload.conditions;
            ui.label(visual::title(self.t("history.conditions"), 16.));
            for (field, raw) in [
                (ConditionField::AppVersion, c.app_version.clone()),
                (ConditionField::Os, format!("{:?}", c.os_family)),
                (
                    ConditionField::Transport,
                    c.transport
                        .map(|t| t.key().to_string())
                        .unwrap_or_else(|| "unknown".into()),
                ),
                (ConditionField::Duplex, c.duplex.to_string()),
                (ConditionField::Capture, format!("{:?}", c.capture)),
                (
                    ConditionField::SummariesNegotiated,
                    c.summaries_negotiated.to_string(),
                ),
            ] {
                ui.label(format!(
                    "{}: {}",
                    hist::condition_label(field, lang),
                    hist::condition_value(field, &condition_raw(field, &raw), lang)
                ));
            }
            for mode in [Mode::Mic, Mode::Speakers] {
                if let Some(d) = preview.session.payload.direction(mode) {
                    ui.separator();
                    ui.label(visual::title(
                        format!(
                            "{} · {}",
                            self.t(if mode == Mode::Mic {
                                "mode.mic"
                            } else {
                                "mode.speakers"
                            }),
                            match d.summary.direction {
                                Mode::Mic => "PCM16 · 48 kHz · mono · 5 ms",
                                Mode::Speakers => "PCM16 · 48 kHz · stereo · 5 ms",
                            }
                        ),
                        16.,
                    ));
                    if d.incomplete_reason.is_some() || !d.comparable(c.capture) {
                        ui.colored_label(p.alert, self.t("history.incomplete"));
                    }
                    ui.label(format!(
                        "{}: {} / {}",
                        self.t("history.active"),
                        hist::fmt_decimal(lang, d.summary.active_us as f64 / 1_000_000.0, 1, 2),
                        self.t("history.seconds")
                    ));
                    let loss = d
                        .summary
                        .loss_pct()
                        .map(|v| format!("{:.4}", v))
                        .unwrap_or_else(|| "—".into());
                    let _ = loss;
                    for row in preview_rows(&d.summary) {
                        let fmt = hist::format_row(&row, lang);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(fmt.label).strong());
                            ui.label(&fmt.a);
                            if let Some(r) = fmt.reason {
                                ui.label(format!("— ({r})"));
                            }
                        });
                    }
                }
            }
        });
        if !self.history_ui.error.is_empty() {
            ui.colored_label(p.alert, self.message_text());
        }
        if let Some(st) = &self.history_store
            && st.total_bytes() > 0
        {
            ui.label(p.hint(format!(
                "{}: {} / {} · {} / {}",
                self.t("history.quota"),
                st.count(),
                hist::MAX_RECORDS,
                st.total_bytes() / 1024,
                hist::MAX_HISTORY_BYTES / 1024
            )));
        }
        let update = preview.update_id.is_some();
        ui.horizontal_wrapped(|ui| {
            let label = self.t(if update {
                "history.update"
            } else {
                "history.save_confirm"
            });
            if p.action(ui, &label, true, 250.).clicked() {
                let result = self
                    .history_store
                    .as_mut()
                    .ok_or(HistoryError::Io)
                    .and_then(|st| st.save(&preview.session));
                match result {
                    Ok(out) => {
                        let id = out.saved.shell.id.clone();
                        self.history_ui
                            .cache
                            .insert(id.clone(), Ok(out.saved.clone()));
                        self.history_ui.last_saved = Some((preview.source_key.clone(), id));
                        self.history_ui.error.clear();
                        self.history_ui.preview = None;
                        self.message_code = "history.saved".into();
                        self.message_arg.clear();
                        self.dlg = Some(Dialog::History);
                    }
                    Err(e) => {
                        self.history_ui.error = e.code().into();
                    }
                }
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.history_ui.preview = None;
                self.history_ui.error.clear();
                self.dlg = Some(Dialog::History);
            }
        });
        if !self.history_ui.error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.history_ui.error));
        }
    }

    fn history_load(&mut self, id: &str) -> Result<SavedSession, HistoryError> {
        if let Some(v) = self.history_ui.cache.get(id) {
            return v.clone();
        }
        let Some(st) = self.history_store.as_ref() else {
            return Err(HistoryError::Io);
        };
        let res = st.load(id);
        self.history_ui.cache.insert(id.to_string(), res.clone());
        res
    }

    pub(crate) fn history_dialog(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        s: &Snapshot,
        embedded: bool,
    ) {
        let _ = embedded;
        let lang = history_lang(self.lang);
        let width = visual::dialog_width(ui, 760.);
        ui.set_width(width);
        ui.label(p.heading(self.t("history.title")));
        self.quick_stop_row(ui, p, s, width);
        ui.separator();
        if let Some(preview) = self.history_ui.preview.clone() {
            ui.label(p.hint(format!(
                "{}: {} · {}",
                self.t("history.pending_slice"),
                hist::condition_value(
                    ConditionField::Capture,
                    &format!("{:?}", preview.session.payload.conditions.capture),
                    lang
                ),
                self.t("history.open_preview")
            )));
        }
        let mut filter = HistoryFilter {
            transport: self.history_ui.filter_transport,
            direction: self.history_ui.filter_direction,
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(p.hint(self.t("history.filter_transport")));
            let tlabels = [
                self.t("history.all"),
                self.t("transport.wifi_lan"),
                self.t("transport.usb_network"),
                self.t("transport.usb_adb"),
            ];
            let cur = match filter.transport {
                None => 0,
                Some(TransportKind::WifiLan) => 1,
                Some(TransportKind::UsbNetwork) => 2,
                Some(TransportKind::UsbAdb) => 3,
            };
            if let Some(i) = p.tabs(
                ui,
                &[&tlabels[0], &tlabels[1], &tlabels[2], &tlabels[3]],
                cur,
            ) {
                filter.transport = [
                    None,
                    Some(TransportKind::WifiLan),
                    Some(TransportKind::UsbNetwork),
                    Some(TransportKind::UsbAdb),
                ][i];
                self.history_ui.filter_transport = filter.transport;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(p.hint(self.t("history.filter_direction")));
            let dlabels = [
                self.t("history.all"),
                self.t("mode.mic"),
                self.t("mode.speakers"),
            ];
            let cur = match filter.direction {
                None => 0,
                Some(Mode::Mic) => 1,
                Some(Mode::Speakers) => 2,
            };
            if let Some(i) = p.tabs(ui, &[&dlabels[0], &dlabels[1], &dlabels[2]], cur) {
                filter.direction = [None, Some(Mode::Mic), Some(Mode::Speakers)][i];
                self.history_ui.filter_direction = filter.direction;
            }
        });
        if self.history_store.is_some() {
            let entries = self.history_store.as_ref().unwrap().list(filter);
            let total_count = self.history_store.as_ref().unwrap().count();
            ui.label(p.hint(format!(
                "{}: {} · {}: {}",
                self.t("history.saved_count"),
                entries.len(),
                self.t("history.total_count"),
                total_count
            )));
            let mut open_save = false;
            let mut open_delete_all = false;
            ui.horizontal_wrapped(|ui| {
                if ui.button(self.t("history.save")).clicked() {
                    open_save = true;
                }
                if p.action(ui, &self.t("compare.swap"), false, 170.).clicked()
                    && self.history_ui.selected.len() == 2
                {
                    self.history_ui.selected.swap(0, 1);
                }
                if p.action(ui, &self.t("history.compare"), true, 160.)
                    .clicked()
                {
                    if self.history_ui.selected.len() == 2 {
                        self.history_ui.compare_open = true;
                        self.history_ui.compare_error.clear();
                    } else {
                        self.history_ui.compare_error = "history.select_two".into();
                    }
                }
                if total_count > 0 && p.danger(ui, &self.t("history.delete_all"), 180.).clicked() {
                    open_delete_all = true;
                }
            });
            if open_save {
                self.open_save_preview();
            }
            if open_delete_all {
                self.history_ui.delete_target = Some(DeleteTarget::All(total_count));
                self.dlg = Some(Dialog::DeleteConfirm);
            }
            let list_h = (ui.ctx().content_rect().height() - 330.).clamp(80., 230.);
            ScrollArea::vertical()
                .min_scrolled_height(48.)
                .max_height(list_h)
                .show(ui, |ui| {
                    if entries.is_empty() {
                        ui.label(p.hint(self.t("history.empty")));
                    }
                    for entry in &entries {
                        let row_label = format!(
                            "{} · {} · {} · {}",
                            format_time_utc(entry.saved_at_utc),
                            entry
                                .transport
                                .map(|t| self.t(match t {
                                    TransportKind::WifiLan => "transport.wifi_lan",
                                    TransportKind::UsbAdb => "transport.usb_adb",
                                    TransportKind::UsbNetwork => "transport.usb_network",
                                }))
                                .unwrap_or_else(|| self.t("history.unknown")),
                            entry
                                .directions
                                .iter()
                                .map(|m| self.t(if *m == Mode::Mic {
                                    "mode.mic"
                                } else {
                                    "mode.speakers"
                                }))
                                .collect::<Vec<_>>()
                                .join(" + "),
                            hist::fmt_decimal(lang, entry.active_us as f64 / 1_000_000.0, 1, 2)
                        );
                        p.card()
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(pos) =
                                        self.history_ui.selected.iter().position(|x| x == &entry.id)
                                    {
                                        ui.label(
                                            RichText::new(if pos == 0 { "A" } else { "B" })
                                                .strong()
                                                .color(p.mint),
                                        );
                                    }
                                    ui.label(row_label);
                                    if !entry.complete {
                                        ui.colored_label(p.alert, self.t("history.incomplete"));
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .small_button(
                                            if self.history_ui.detail_id.as_deref()
                                                == Some(&entry.id)
                                            {
                                                self.t("nav.close")
                                            } else {
                                                self.t("nav.details")
                                            },
                                        )
                                        .clicked()
                                    {
                                        self.history_ui.detail_id =
                                            if self.history_ui.detail_id.as_deref()
                                                == Some(&entry.id)
                                            {
                                                None
                                            } else {
                                                Some(entry.id.clone())
                                            };
                                    }
                                    if self.history_ui.selected.contains(&entry.id) {
                                        if ui.small_button(self.t("history.unselect")).clicked() {
                                            self.history_ui.selected.retain(|x| x != &entry.id);
                                            self.history_ui.compare_open = false;
                                        }
                                    } else if ui.small_button(self.t("history.select")).clicked() {
                                        if self.history_ui.selected.len() >= 2 {
                                            self.history_ui.replace_prompt = Some(entry.id.clone());
                                        } else {
                                            self.history_ui.selected.push(entry.id.clone());
                                            self.history_ui.compare_direction = None;
                                        }
                                    }
                                    if p.danger(ui, &self.t("controls.delete"), 110.).clicked() {
                                        self.history_ui.delete_target = Some(DeleteTarget::One(
                                            entry.id.clone(),
                                            entry.clone(),
                                        ));
                                        self.dlg = Some(Dialog::DeleteConfirm);
                                    }
                                });
                                if self.history_ui.detail_id.as_deref() == Some(&entry.id) {
                                    match self.history_load(&entry.id) {
                                        Ok(rec) => {
                                            ui.label(p.hint(self.t("history.details_privacy")));
                                            for field in [
                                                ConditionField::AppVersion,
                                                ConditionField::Os,
                                                ConditionField::Transport,
                                                ConditionField::Duplex,
                                                ConditionField::Capture,
                                            ] {
                                                let (raw, _) = match field {
                                                    ConditionField::AppVersion => (
                                                        rec.payload.conditions.app_version.clone(),
                                                        (),
                                                    ),
                                                    ConditionField::Os => (
                                                        format!(
                                                            "{:?}",
                                                            rec.payload.conditions.os_family
                                                        ),
                                                        (),
                                                    ),
                                                    ConditionField::Transport => (
                                                        rec.payload
                                                            .conditions
                                                            .transport
                                                            .map(|t| t.key().to_string())
                                                            .unwrap_or_else(|| "unknown".into()),
                                                        (),
                                                    ),
                                                    ConditionField::Duplex => (
                                                        rec.payload.conditions.duplex.to_string(),
                                                        (),
                                                    ),
                                                    _ => (
                                                        format!(
                                                            "{:?}",
                                                            rec.payload.conditions.capture
                                                        ),
                                                        (),
                                                    ),
                                                };
                                                ui.label(format!(
                                                    "{}: {}",
                                                    hist::condition_label(field, lang),
                                                    hist::condition_value(
                                                        field,
                                                        &condition_raw(field, &raw),
                                                        lang
                                                    )
                                                ));
                                            }
                                            for mode in [Mode::Mic, Mode::Speakers] {
                                                if let Some(d) = rec.payload.direction(mode) {
                                                    ui.label(visual::title(
                                                        self.t(if mode == Mode::Mic {
                                                            "mode.mic"
                                                        } else {
                                                            "mode.speakers"
                                                        }),
                                                        14.,
                                                    ));
                                                    for row in preview_rows(&d.summary) {
                                                        let f = hist::format_row(&row, lang);
                                                        ui.label(format!(
                                                            "{}: {} · {}",
                                                            f.label,
                                                            f.a,
                                                            f.reason.unwrap_or_default()
                                                        ));
                                                    }
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            ui.colored_label(
                                                p.alert,
                                                format!(
                                                    "{} ({})",
                                                    self.t("history.unavailable"),
                                                    self.t(&format!("notice.{}", e.code()))
                                                ),
                                            );
                                        }
                                    }
                                }
                            });
                    }
                });
            if let Some(third) = self.history_ui.replace_prompt.clone() {
                let a = self
                    .history_ui
                    .selected
                    .first()
                    .cloned()
                    .unwrap_or_default();
                let b = self.history_ui.selected.get(1).cloned().unwrap_or_default();
                ui.colored_label(p.warn, self.t("history.replace_prompt"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button(self.t("history.replace_a")).clicked() {
                        self.history_ui.selected = vec![third.clone(), b.clone()];
                        self.history_ui.replace_prompt = None;
                        self.history_ui.compare_open = false;
                    }
                    if ui.button(self.t("history.replace_b")).clicked() {
                        self.history_ui.selected = vec![a.clone(), third.clone()];
                        self.history_ui.replace_prompt = None;
                        self.history_ui.compare_open = false;
                    }
                    if ui.button(self.t("nav.cancel")).clicked() {
                        self.history_ui.replace_prompt = None;
                    }
                });
            }
            if self.history_ui.compare_open && self.history_ui.selected.len() == 2 {
                ui.separator();
                let id_a = self.history_ui.selected[0].clone();
                let id_b = self.history_ui.selected[1].clone();
                let a = self.history_load(&id_a);
                let b = self.history_load(&id_b);
                match (a, b) {
                    (Ok(a), Ok(b)) => self.compare_block(ui, p, &a, &b, lang),
                    _ => {
                        self.history_ui.selected.clear();
                        self.history_ui.compare_open = false;
                        ui.colored_label(p.alert, self.t("history.unavailable"));
                    }
                }
            }
        } else {
            ui.colored_label(
                p.alert,
                self.t(&format!(
                    "notice.{}",
                    if self.history_error.is_empty() {
                        "storage.unavailable".to_string()
                    } else {
                        self.history_error.clone()
                    }
                )),
            );
        }
        if !self.history_ui.compare_error.is_empty() {
            ui.colored_label(p.warn, self.t(&self.history_ui.compare_error));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(self.t("nav.close")).clicked() {
                self.dlg = None;
            }
        });
    }

    fn compare_block(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        a: &SavedSession,
        b: &SavedSession,
        lang: HistoryLang,
    ) {
        let prefs: Vec<ConditionDiff> = Vec::new();
        let _ = prefs;
        let mut cmp: Comparison = hist::compare_sessions(a, b, self.history_ui.compare_boundary);
        // Boundary selector when both directions have both boundaries.
        if let Some(d) = cmp.directions.first()
            && d.available_boundaries.len() > 1
            && cmp.directions.len() == 1
        {
            let labels = [self.t("delay.app"), self.t("history.system_boundary")];
            let cur = match self.history_ui.compare_boundary {
                Some(DelayBoundary::System) => 1,
                _ => 0,
            };
            if let Some(i) = p.tabs(ui, &[&labels[0], &labels[1]], cur) {
                let chosen = if i == 0 {
                    DelayBoundary::App
                } else {
                    DelayBoundary::System
                };
                self.history_ui.compare_boundary = Some(chosen);
                cmp = hist::compare_sessions(a, b, Some(chosen));
            }
        }
        ui.label(visual::title(self.t("history.conditions"), 15.));
        for c in &cmp.conditions {
            ui.label(format!(
                "{}: A = {} · B = {}",
                hist::condition_label(c.field, lang),
                hist::condition_value(c.field, &condition_raw(c.field, &c.a), lang),
                hist::condition_value(c.field, &condition_raw(c.field, &c.b), lang)
            ));
        }
        if cmp.common_directions.is_empty() {
            ui.colored_label(p.warn, self.t("compare.direction"));
            return;
        }
        let mut dir = self
            .history_ui
            .compare_direction
            .filter(|d| cmp.common_directions.contains(d))
            .unwrap_or(cmp.common_directions[0]);
        if cmp.common_directions.len() > 1 {
            let labels = [self.t("mode.mic"), self.t("mode.speakers")];
            let cur = if dir == Mode::Mic { 0 } else { 1 };
            if let Some(i) = p.tabs(ui, &[&labels[0], &labels[1]], cur) {
                dir = if i == 0 { Mode::Mic } else { Mode::Speakers };
                self.history_ui.compare_direction = Some(dir);
                self.history_ui.compare_boundary = None;
                cmp = hist::compare_sessions(a, b, None);
            }
        }
        let Some(dc) = cmp.directions.iter().find(|d| d.direction == dir) else {
            ui.colored_label(p.warn, self.t("compare.direction"));
            return;
        };
        ui.label(format!(
            "{}: {} / {}",
            self.t("history.direction"),
            self.t(if dir == Mode::Mic {
                "mode.mic"
            } else {
                "mode.speakers"
            }),
            self.t("history.boundary")
        ));
        ui.label(p.hint(format!(
            "{} · A: {} · B: {}",
            self.t("history.measurement_boundary"),
            hist::boundary_label(dc.boundary_a, lang),
            hist::boundary_label(dc.boundary_b, lang)
        )));
        if dc.boundary.is_none() && (dc.boundary_a.is_some() || dc.boundary_b.is_some()) {
            ui.colored_label(p.warn, self.t("compare.boundary"));
        }
        ui.label(p.hint(format!(
            "A {} · B {}",
            self.t(
                if a.payload.conditions.transport == Some(TransportKind::WifiLan) {
                    "transport.wifi_lan"
                } else if a.payload.conditions.transport == Some(TransportKind::UsbNetwork) {
                    "transport.usb_network"
                } else {
                    "transport.usb_adb"
                }
            ),
            self.t(
                if b.payload.conditions.transport == Some(TransportKind::WifiLan) {
                    "transport.wifi_lan"
                } else if b.payload.conditions.transport == Some(TransportKind::UsbNetwork) {
                    "transport.usb_network"
                } else {
                    "transport.usb_adb"
                }
            ),
        )));
        ui.label(p.hint(hist::summary_sentence(&cmp, lang)));
        // Accessible summary sentence repeats table values.
        ScrollArea::horizontal()
            .id_salt("compare_grid_scroll")
            .show(ui, |ui| {
                Grid::new("compare_grid")
                    .num_columns(4)
                    .striped(true)
                    .spacing([12., 4.])
                    .show(ui, |ui| {
                        ui.strong(self.t("history.metric"));
                        ui.strong("A");
                        ui.strong("B");
                        ui.strong("B − A");
                        ui.end_row();
                        for row in &dc.rows {
                            let f = hist::format_row(row, lang);
                            ui.label(f.label);
                            ui.label(&f.a);
                            ui.label(&f.b);
                            if let Some(r) = f.reason {
                                ui.colored_label(p.warn, format!("— · {r}"));
                            } else {
                                ui.label(&f.delta);
                            }
                            ui.end_row();
                        }
                    });
            });
        if !dc.complete_a || !dc.complete_b {
            ui.colored_label(p.alert, self.t("history.incomplete"));
        }
        ui.label(p.hint(self.t("compare.winner_note")));
        if let Some(note) = cmp.notes.first() {
            ui.label(p.hint(hist::reason_text(*note, lang)));
        }
    }

    pub(crate) fn history_delete_dialog(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let w = visual::dialog_width(ui, 430.);
        ui.set_width(w);
        ui.label(p.heading(self.t("history.delete_title")));
        self.quick_stop_row(ui, p, s, w);
        ui.separator();
        let Some(target) = self.history_ui.delete_target.clone() else {
            self.dlg = Some(Dialog::History);
            return;
        };
        match &target {
            DeleteTarget::One(_, e) => {
                ui.label(self.t("history.delete_one_details"));
                ui.label(p.hint(format!(
                    "{} · {}",
                    format_time_utc(e.saved_at_utc),
                    e.directions.len()
                )));
            }
            DeleteTarget::All(count) => {
                ui.label(self.tf("history.delete_all_details", &[count.to_string()]));
                ui.label(p.hint(self.t("history.delete_all_filter_note")));
            }
        }
        ui.label(p.hint(self.t("history.delete_keep_trust")));
        if !self.history_ui.error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.history_ui.error));
        }
        ui.horizontal_wrapped(|ui| {
            if p.danger(ui, &self.t("history.delete_confirm"), 200.)
                .clicked()
            {
                let result = self.history_store.as_mut().map(|st| match &target {
                    DeleteTarget::One(id, _) => st.delete_one(id),
                    DeleteTarget::All(_) => st.delete_all(),
                });
                match result {
                    Some(Ok(rep)) => {
                        match &target {
                            DeleteTarget::One(id, _) => {
                                self.history_ui.selected.retain(|x| x != id);
                                self.history_ui.cache.remove(id);
                                if self.history_ui.detail_id.as_deref() == Some(id) {
                                    self.history_ui.detail_id = None;
                                }
                                if self
                                    .history_ui
                                    .preview
                                    .as_ref()
                                    .is_some_and(|pr| pr.session.shell.id == *id)
                                {
                                    self.history_ui.preview = None;
                                }
                                if self
                                    .history_ui
                                    .last_saved
                                    .as_ref()
                                    .is_some_and(|(_, x)| x == id)
                                {
                                    self.history_ui.last_saved = None;
                                }
                            }
                            DeleteTarget::All(_) => {
                                self.history_ui.selected.clear();
                                self.history_ui.cache.clear();
                                self.history_ui.detail_id = None;
                                self.history_ui.compare_open = false;
                                self.history_ui.preview = None;
                                self.history_ui.last_saved = None;
                            }
                        }
                        self.history_ui.delete_target = None;
                        self.history_ui.error.clear();
                        if rep.failed > 0 {
                            self.history_ui.error = "history.delete_partial".into();
                            self.set_message("history.delete_partial");
                        } else {
                            self.set_message("history.deleted");
                        }
                        self.dlg = Some(Dialog::History);
                    }
                    Some(Err(e)) => {
                        self.history_ui.error = e.code().into();
                    }
                    None => self.history_ui.error = "storage.unavailable".into(),
                }
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.history_ui.delete_target = None;
                self.dlg = Some(Dialog::History);
            }
        });
    }
}

fn preview_rows(s: &bm_domain::SessionSummary) -> Vec<MetricRow> {
    let mut rows = Vec::new();
    rows.push(MetricRow {
        key: MetricKey::Expected,
        a: Some(MetricValue::Count(s.expected.min(i64::MAX as u64) as i64)),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::Missing,
        a: Some(MetricValue::Count(s.missing.min(i64::MAX as u64) as i64)),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::LossPct,
        a: s.loss_fraction().map(|(m, e)| MetricValue::Loss {
            missing: m as i64,
            expected: e as i64,
        }),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    for key in [
        MetricKey::DelayP50,
        MetricKey::DelayMean,
        MetricKey::DelayP95,
        MetricKey::DelayMax,
    ] {
        let value = match key {
            MetricKey::DelayP50 => s.app.p50_us,
            MetricKey::DelayMean => s.app.mean_us(),
            MetricKey::DelayP95 => s.app.p95_us,
            _ => s.app.max_us,
        };
        rows.push(MetricRow {
            key,
            a: value.map(MetricValue::TimeUs),
            b: None,
            delta: None,
            reason: None,
            approx: key.is_quantile(),
        });
    }
    rows.push(MetricRow {
        key: MetricKey::RttMean,
        a: (s.rtt_n > 0).then(|| MetricValue::TimeUs(s.rtt_sum_us / s.rtt_n as i64)),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::JitterP95,
        a: s.jitter_p95_us.map(MetricValue::TimeUs),
        b: None,
        delta: None,
        reason: None,
        approx: true,
    });
    rows.push(MetricRow {
        key: MetricKey::Underruns,
        a: s.underruns
            .map(|v| MetricValue::Count(v.min(i64::MAX as u64) as i64)),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::Overruns,
        a: s.overruns
            .map(|v| MetricValue::Count(v.min(i64::MAX as u64) as i64)),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::BufferFill,
        a: s.fill_us.map(MetricValue::TimeUs),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows.push(MetricRow {
        key: MetricKey::BufferTarget,
        a: s.target_us.map(MetricValue::TimeUs),
        b: None,
        delta: None,
        reason: None,
        approx: false,
    });
    rows
}
