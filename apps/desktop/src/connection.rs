use super::*;
impl Desktop {
    pub(super) fn connection(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        // The connection flow has no other scroll container; keep all controls
        // reachable at the minimum window height instead of clipping them.
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.connection_body(ui, p, s));
    }

    fn connection_body(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot) {
        let wide = ui.available_width() >= 590.;
        let idle = matches!(s.phase, Phase::Idle | Phase::Failed);
        let title_key = match s.phase {
            Phase::Listening if s.trusted => "conn.title_listening_trusted",
            Phase::Listening => "conn.title_enter_code",
            Phase::Pairing => "conn.title_pairing",
            Phase::Confirm => "conn.title_confirm",
            Phase::Connecting => "conn.title_connecting",
            Phase::Recovering => "conn.title_recovering",
            Phase::Held => "conn.title_held",
            _ => "conn.title_idle",
        };
        if wide {
            ui.add_space(5.);
        }
        ui.label(p.heading(self.t(title_key)));
        if !s.notice_code.is_empty() && s.phase != Phase::Confirm {
            ui.colored_label(p.alert, self.notice_text(&s.notice_code));
        } else if self.profile_missing {
            ui.colored_label(p.alert, self.t("pair.secret_missing"));
        } else {
            let hint_key = if idle {
                "conn.hint_idle"
            } else if s.phase == Phase::Confirm {
                "conn.hint_confirm"
            } else {
                "conn.hint_sound_off"
            };
            ui.label(p.hint(self.t(hint_key)));
        }
        if wide {
            ui.add_space(3.);
            let left = ui.available_width() * 0.44;
            let right = ui.available_width() - left - 16.;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                ui.allocate_ui_with_layout(vec2(left, 320.), Layout::top_down(Align::Min), |ui| {
                    p.card().show(ui, |ui| {
                        ui.set_min_height(288.);
                        ui.set_width(left - 38.);
                        ui.vertical_centered(|ui| {
                            p.illustration(ui, s.phase == Phase::Confirm);
                            let name = if !s.profile_alias.is_empty()
                                && (self.reconfirming
                                    || self.profile_missing
                                    || self.transport != TransportKind::WifiLan)
                            {
                                s.profile_alias.clone()
                            } else if !s.peer_name.is_empty() {
                                s.peer_name.clone()
                            } else if self.transport == TransportKind::WifiLan {
                                self.t("conn.network")
                            } else {
                                self.t("profiles.new")
                            };
                            ui.label(visual::title(name, 20.));
                            ui.label(p.hint(self.t(transport_label_key(s.transport))));
                            ui.add_space(2.);
                            let state_key = if s.trusted {
                                "conn.trusted"
                            } else if s.phase == Phase::Confirm {
                                "conn.code_confirmed"
                            } else if self.profile_missing {
                                "pair.secret_missing"
                            } else if self.transport == TransportKind::WifiLan {
                                "conn.in_network"
                            } else if self.transport == TransportKind::UsbNetwork {
                                if self.usb_candidates.is_empty() {
                                    "usb_net.waiting"
                                } else if self.usb_candidates.len() > 1 {
                                    "usb_net.multiple"
                                } else {
                                    "usb_net.ready"
                                }
                            } else if self
                                .phones
                                .get(self.selected)
                                .is_some_and(|d| d.state == "device")
                            {
                                "conn.phone_found"
                            } else {
                                "conn.waiting_device"
                            };
                            ui.label(RichText::new(self.t(state_key)).size(14.).color(p.mint));
                            if !self.profile_list_error.is_empty() {
                                ui.label(
                                    RichText::new(self.t("notice.pair.corrupt"))
                                        .size(12.)
                                        .color(p.alert),
                                );
                            }
                        });
                    });
                });
                ui.allocate_ui_with_layout(vec2(right, 320.), Layout::top_down(Align::Min), |ui| {
                    self.connect_form(ui, p, s, idle, right)
                });
            });
        } else {
            self.connect_form(ui, p, s, idle, ui.available_width());
        }
        if wide {
            ui.add_space(3.);
        }
        ui.label(p.hint(self.t(match self.transport {
            TransportKind::WifiLan => "conn.hint_wifi",
            TransportKind::UsbAdb => "conn.hint_usb",
            TransportKind::UsbNetwork => "conn.usb_network_hint",
        })));
    }

    fn connect_form(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, idle: bool, width: f32) {
        p.card().show(ui, |ui| {
            ui.set_width((width - 38.).max(120.));
            ui.set_min_height(248.);
            if idle {
                let selected_id = s.profile_id.clone();
                self.profile_controls(ui, p, s, &selected_id);
                ui.add_space(2.);
                let labels = [
                    self.t("transport.wifi_lan"),
                    self.t("transport.usb_adb"),
                    self.t("transport.usb_network"),
                ];
                let sel = match self.transport {
                    TransportKind::WifiLan => 0,
                    TransportKind::UsbAdb => 1,
                    TransportKind::UsbNetwork => 2,
                };
                if let Some(i) = p.tabs(ui, &[&labels[0], &labels[1], &labels[2]], sel) {
                    self.transport = [
                        TransportKind::WifiLan,
                        TransportKind::UsbAdb,
                        TransportKind::UsbNetwork,
                    ][i];
                    if self.transport != TransportKind::UsbAdb {
                        self.phones.clear();
                        self.scan_error.clear();
                    }
                    self.refresh_local_networks();
                }
                let allow;
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.t(match self.transport {
                            TransportKind::WifiLan => "conn.interface",
                            TransportKind::UsbAdb => "conn.device",
                            TransportKind::UsbNetwork => "conn.usb_adapter",
                        }))
                        .strong()
                        .size(15.),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button(self.t(if self.transport == TransportKind::UsbAdb {
                                "conn.find_phone"
                            } else {
                                "nav.refresh"
                            }))
                            .clicked()
                        {
                            match self.transport {
                                TransportKind::UsbAdb => self.scan_adb(),
                                _ => self.refresh_local_networks(),
                            }
                        }
                    });
                });
                let w = ui.available_width();
                ui.spacing_mut().interact_size.y = 36.;
                match self.transport {
                    TransportKind::WifiLan => {
                        let label = |v: &(String, Ipv4Addr)| format!("{}   ·   {}", v.0, v.1);
                        ComboBox::from_id_salt("network")
                            .width(w)
                            .selected_text(
                                self.networks
                                    .get(self.net)
                                    .map_or_else(|| self.t("conn.no_network"), label),
                            )
                            .show_ui(ui, |ui| {
                                for (i, v) in self.networks.iter().enumerate() {
                                    ui.selectable_value(&mut self.net, i, label(v));
                                }
                            });
                        allow = self.networks.get(self.net).is_some();
                        ui.label(p.hint(self.t("conn.manual_hint")));
                    }
                    TransportKind::UsbAdb => {
                        ui.label(p.hint(self.t("conn.usb_adb_warn")));
                        let name = |d: &Phone| {
                            if self.phones.len() == 1 {
                                d.name.clone()
                            } else {
                                format!(
                                    "{}    ·    …{}",
                                    d.name,
                                    d.serial
                                        .chars()
                                        .rev()
                                        .take(4)
                                        .collect::<String>()
                                        .chars()
                                        .rev()
                                        .collect::<String>()
                                )
                            }
                        };
                        let label = self.phones.get(self.selected).map_or_else(
                            || {
                                if self.scan.is_some() {
                                    self.t("conn.searching")
                                } else if self.phones.is_empty() {
                                    self.t("conn.not_found")
                                } else {
                                    self.t("conn.select_phone")
                                }
                            },
                            name,
                        );
                        ComboBox::from_id_salt("device")
                            .width(w)
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for (i, d) in self.phones.iter().enumerate() {
                                    ui.selectable_value(&mut self.selected, i, name(d));
                                }
                            });
                        let state = self.phones.get(self.selected).map(|d| d.state.as_str());
                        allow = state == Some("device") && self.scan.is_none();
                        let detail = match state {
                            Some("device") => self.t("conn.state_device"),
                            Some("unauthorized") => self.t("conn.state_unauthorized"),
                            Some(_) => self.t("conn.state_other"),
                            None if !self.scan_error.is_empty() => {
                                i18n::notice(self.lang, &self.scan_error)
                            }
                            _ => self.t("conn.state_none_explicit"),
                        };
                        ui.label(p.hint(detail));
                    }
                    TransportKind::UsbNetwork => {
                        ui.colored_label(p.warn, self.t("usb.warn_traffic"));
                        if self.usb_candidates.is_empty() {
                            allow = false;
                            ui.label(p.hint(self.t("usb_net.waiting_detail")));
                        } else if self.usb_candidates.len() > 1 {
                            ui.label(p.hint(self.t("usb_net.multiple")));
                            let lab = |c: &InterfaceSnapshot| {
                                format!("{} · {} · {}", c.name, c.ipv4, format_prefix(c.prefix_len))
                            };
                            let cur = self
                                .usb_candidates
                                .iter()
                                .find(|c| c.id == self.usb_adapter)
                                .map(lab)
                                .unwrap_or_else(|| self.t("conn.select_adapter"));
                            ComboBox::from_id_salt("usb_adapter")
                                .width(w)
                                .selected_text(cur)
                                .show_ui(ui, |ui| {
                                    for c in &self.usb_candidates {
                                        ui.selectable_value(
                                            &mut self.usb_adapter,
                                            c.id.clone(),
                                            lab(c),
                                        );
                                    }
                                });
                            allow = self.usb_candidates.iter().any(|c| c.id == self.usb_adapter);
                        } else {
                            let c = &self.usb_candidates[0];
                            ui.label(
                                RichText::new(format!(
                                    "{}   ·   {}   ·   {}",
                                    c.name,
                                    c.ipv4,
                                    format_prefix(c.prefix_len)
                                ))
                                .monospace(),
                            );
                            allow = true;
                            if self.usb_adapter != c.id {
                                self.usb_adapter = c.id.clone();
                            }
                        }
                        if let Some(c) = self
                            .usb_candidates
                            .iter()
                            .find(|c| c.id == self.usb_adapter)
                        {
                            ui.label(
                                RichText::new(format!("{}:47619", c.ipv4))
                                    .monospace()
                                    .size(16.)
                                    .color(p.mint),
                            );
                        }
                        ui.label(p.hint(self.t("usb_net.instructions")));
                        ui.label(p.hint(self.t("usb_net.manual_hint")));
                    }
                }
                if s.profile_id.is_empty() {
                    let remember = self.t("pair.remember");
                    ui.checkbox(&mut self.remember_pair, remember);
                }
                ui.add_space(4.);
                let profile_blocked =
                    !s.profile_id.is_empty() && (!s.trusted && !self.reconfirming);
                let can_connect = allow
                    && !profile_blocked
                    && !self.profile_missing
                    && self.loading.is_none()
                    && !self.engine.active();
                ui.add_enabled_ui(can_connect, |ui| {
                    let label = self.t(if s.trusted && !self.reconfirming {
                        "conn.connect"
                    } else {
                        "conn.get_code"
                    });
                    if p.action(ui, &label, true, w).clicked() {
                        self.start();
                    }
                });
            } else {
                let w = ui.available_width();
                ui.label(
                    RichText::new(self.t(transport_label_key(self.transport)))
                        .strong()
                        .size(15.)
                        .color(p.mint),
                );
                match self.transport {
                    TransportKind::WifiLan => {
                        if let Some((_, addr)) = self.networks.get(self.net) {
                            ui.label(
                                RichText::new(format!("{addr}:47619"))
                                    .monospace()
                                    .size(18.)
                                    .color(p.mint),
                            );
                        }
                    }
                    TransportKind::UsbAdb => {
                        ui.label(p.hint(self.t("conn.usb_adb_proto")));
                    }
                    TransportKind::UsbNetwork => {
                        if !s.listen_addr.is_empty() {
                            ui.label(
                                RichText::new(&s.listen_addr)
                                    .monospace()
                                    .size(22.)
                                    .color(p.mint),
                            );
                            ui.label(p.hint(self.t("usb_net.phone_enter")));
                        } else {
                            ui.label(p.hint(self.t("usb_net.waiting")));
                        }
                    }
                }
                if s.phase == Phase::Confirm {
                    ui.label(
                        RichText::new(self.t("conn.confirm_request"))
                            .size(18.)
                            .strong(),
                    );
                    ui.label(p.hint(self.t("conn.confirm_no_mic")));
                    if p.action(ui, &self.t("conn.allow"), true, w).clicked() {
                        self.engine.dispatch(Action::Allow)
                    }
                } else if s.phase == Phase::Held {
                    ui.label(self.t("conn.held_hint"));
                } else if s.code.len() == 8 {
                    ui.label(
                        RichText::new(format!("{}  {}", &s.code[..4], &s.code[4..]))
                            .monospace()
                            .size(34.)
                            .color(p.mint),
                    );
                    let t = self
                        .deadline
                        .map_or(0, |t| t.saturating_duration_since(Instant::now()).as_secs());
                    ui.label(p.hint(self.tf(
                        "conn.code_valid",
                        &[format!("{}", t / 60), format!("{:02}", t % 60)],
                    )));
                    ui.label(self.t("conn.enter_code_hint"));
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(self.t(if s.phase == Phase::Listening {
                            "conn.press_connect_phone"
                        } else {
                            "conn.waiting_answer"
                        }));
                    });
                    if s.phase == Phase::Recovering && ui.button(self.t("conn.retry_now")).clicked()
                    {
                        self.engine.dispatch(Action::Request);
                    }
                }
                if !s.peer_name.is_empty() {
                    ui.label(
                        p.hint(self.tf("conn.peer_device", std::slice::from_ref(&s.peer_name))),
                    );
                }
                if !s.profile_alias.is_empty() {
                    ui.label(p.hint(format!(
                        "{}: {}",
                        self.t("profiles.selected"),
                        s.profile_alias
                    )));
                }
                ui.add_space(4.);
                let action_label = if s.phase == Phase::Confirm {
                    self.t("conn.decline")
                } else if s.phase == Phase::Held {
                    self.t("conn.remove_output")
                } else {
                    self.t("conn.cancel")
                };
                if p.action(ui, &action_label, false, w).clicked() {
                    if self.platform_busy(s) {
                        self.dlg = Some(Dialog::Disconnect)
                    } else {
                        self.engine.dispatch(Action::Disconnect)
                    }
                }
            }
        });
    }

    fn profile_controls(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, selected: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(self.t("profiles.title")).strong().size(15.));
            if ui.small_button(self.t("profiles.add")).clicked() {
                self.begin_new_pair();
            }
            if !selected.is_empty() {
                if ui.small_button(self.t("profiles.rename")).clicked()
                    && let Some(rec) = self.engine.profile_record(selected)
                {
                    self.profile_rename_text = rec.alias.clone();
                    self.profile_dialog_error.clear();
                    self.dlg = Some(Dialog::RenameProfile(rec.id, rec.record_revision));
                }
                if ui.small_button(self.t("profiles.forget")).clicked()
                    && let Some(rec) = self.engine.profile_record(selected)
                {
                    self.profile_dialog_error.clear();
                    self.dlg = Some(Dialog::ForgetProfile(rec.id));
                }
            }
        });
        let selected_text = if selected.is_empty() {
            self.t("profiles.new")
        } else {
            self.engine
                .profile_record(selected)
                .map(|r| format_profile_row(&r, self.lang))
                .unwrap_or_else(|| self.t("pair.secret_missing"))
        };
        let mut chosen = selected.to_string();
        ComboBox::from_id_salt("saved_profiles")
            .width(ui.available_width())
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, String::new(), self.t("profiles.new"));
                for rec in &self.profiles {
                    ui.selectable_value(
                        &mut chosen,
                        rec.id.clone(),
                        format_profile_row(rec, self.lang),
                    );
                }
            });
        if chosen != selected {
            self.request_profile_choice(chosen, s);
        }
        if !selected.is_empty() && self.profile_missing {
            ui.colored_label(p.alert, self.t("pair.secret_missing"));
            ui.horizontal_wrapped(|ui| {
                if let Some(rec) = self.engine.profile_record(selected)
                    && p.action(ui, &self.t("pair.confirm_again"), false, 190.)
                        .clicked()
                {
                    self.profile_dialog_error.clear();
                    self.dlg = Some(Dialog::ReplaceTrust(rec.id, rec.record_revision));
                }
                if p.action(ui, &self.t("profiles.forget"), false, 150.)
                    .clicked()
                    && let Some(rec) = self.engine.profile_record(selected)
                {
                    self.profile_dialog_error.clear();
                    self.dlg = Some(Dialog::ForgetProfile(rec.id));
                }
            });
        } else if !selected.is_empty() && !s.trusted && !self.reconfirming {
            ui.label(p.hint(self.t("profiles.loading")));
        }
    }

    fn request_profile_choice(&mut self, chosen: String, s: &Snapshot) {
        if chosen.is_empty() {
            self.begin_new_pair();
            return;
        }
        if self.engine.active() || s.any_online() {
            self.profile_dialog_error.clear();
            self.dlg = Some(Dialog::SwitchProfile(chosen));
        } else {
            self.apply_select_profile(&chosen);
        }
    }

    fn begin_new_pair(&mut self) {
        if self.engine.active() {
            self.set_message("link.busy");
            return;
        }
        match self.engine.profile_clear_selection() {
            Ok(()) => {
                self.refresh_profiles();
                self.profile_missing = false;
                self.reconfirming = false;
                self.trusted = false;
                self.trust_saved = false;
                self.profile_saved_audio = (0, 80, 1);
                self.message_code.clear();
                self.remember_pair = true;
            }
            Err(e) => self.set_message(e.code()),
        }
    }

    pub(crate) fn rename_profile_dialog(&mut self, ui: &mut Ui, p: &Palette, id: &str, rev: u64) {
        let w = visual::dialog_width(ui, 410.);
        ui.set_width(w);
        ui.label(p.heading(self.t("profiles.rename")));
        self.quick_stop_row(ui, p, &self.engine.snapshot(), w);
        ui.separator();
        ui.label(p.hint(self.t("profiles.alias_hint")));
        ui.add(TextEdit::singleline(&mut self.profile_rename_text).desired_width(f32::INFINITY));
        if !self.profile_dialog_error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.profile_dialog_error));
        }
        ui.horizontal_wrapped(|ui| {
            if p.action(ui, &self.t("nav.apply"), true, 150.).clicked() {
                match self
                    .engine
                    .profile_rename(id, &self.profile_rename_text, rev)
                {
                    Ok(_) => {
                        self.refresh_profiles();
                        self.dlg = None;
                    }
                    Err(e) => self.profile_dialog_error = e.code().into(),
                }
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.dlg = None;
            }
        });
    }

    pub(crate) fn forget_profile_dialog(&mut self, ui: &mut Ui, p: &Palette, id: &str) {
        let s = self.engine.snapshot();
        let rec = self.engine.profile_record(id);
        let w = visual::dialog_width(ui, 410.);
        ui.set_width(w);
        ui.label(p.heading(self.t("profiles.forget")));
        self.quick_stop_row(ui, p, &s, w);
        ui.separator();
        if let Some(rec) = &rec {
            ui.label(visual::title(&rec.alias, 17.));
        }
        ui.label(self.t("dlg.forget_details"));
        ui.label(p.hint(self.t("profiles.forget_history_note")));
        if s.profile_id == id && self.platform_busy(&s) {
            ui.colored_label(p.alert, self.t("dlg.player_warning"));
        }
        if !self.profile_dialog_error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.profile_dialog_error));
        }
        ui.horizontal_wrapped(|ui| {
            if p.danger(ui, &self.t("dlg.forget_button"), 190.).clicked() {
                match self.engine.profile_remove(id) {
                    Ok(removed) => {
                        let slots = platform::secret_slots();
                        let deleted =
                            migration::request_revocation(&self.data_dir, slots.as_ref(), &removed)
                                .unwrap_or(false);
                        self.refresh_profiles();
                        if s.profile_id == id {
                            self.trusted = false;
                            self.reconfirming = false;
                            self.profile_saved_audio = (0, 80, 1);
                            self.reset_pair_audio_settings();
                        }
                        self.profile_missing = false;
                        if !deleted {
                            self.set_message("pair.remove_pending");
                        } else {
                            self.set_message("pair.removed");
                        }
                        self.dlg = None;
                    }
                    Err(e) => self.profile_dialog_error = e.code().into(),
                }
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.dlg = None;
            }
        });
    }

    pub(crate) fn switch_profile_dialog(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        s: &Snapshot,
        id: &str,
    ) {
        let w = visual::dialog_width(ui, 410.);
        ui.set_width(w);
        ui.label(p.heading(self.t("profiles.switch_title")));
        self.quick_stop_row(ui, p, s, w);
        ui.separator();
        ui.label(self.t("profiles.switch_details"));
        if self.platform_busy(s) {
            ui.colored_label(p.alert, self.t("dlg.player_warning"));
        }
        if let Some(rec) = self.engine.profile_record(id) {
            ui.label(p.hint(rec.alias.clone()));
        }
        if !self.profile_dialog_error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.profile_dialog_error));
        }
        ui.horizontal_wrapped(|ui| {
            if p.action(ui, &self.t("profiles.switch_confirm"), true, 200.)
                .clicked()
            {
                self.pending_switch = Some(id.to_string());
                self.engine.dispatch(Action::Disconnect);
                self.dlg = None;
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.dlg = None;
            }
        });
    }

    pub(crate) fn replace_trust_dialog(&mut self, ui: &mut Ui, p: &Palette, id: &str, rev: u64) {
        let w = visual::dialog_width(ui, 410.);
        ui.set_width(w);
        let s = self.engine.snapshot();
        ui.label(p.heading(self.t("pair.confirm_again")));
        self.quick_stop_row(ui, p, &s, w);
        ui.separator();
        ui.label(self.t("pair.replace_details"));
        if !self.profile_dialog_error.is_empty() {
            ui.colored_label(p.alert, self.t(&self.profile_dialog_error));
        }
        ui.horizontal_wrapped(|ui| {
            if p.action(ui, &self.t("pair.confirm_again"), true, 220.)
                .clicked()
            {
                match self.engine.profile_replace_trust(id, rev) {
                    Ok((rec, _old_slot)) => {
                        self.refresh_profiles();
                        self.profile_missing = false;
                        self.reconfirming = true;
                        self.trusted = false;
                        self.trust_saved = false;
                        self.profile_saved_audio = (0, 80, 1);
                        self.profile_dialog_error.clear();
                        self.set_message("pair.enter_code_new");
                        self.dlg = None;
                        let _ = rec;
                    }
                    Err(e) => self.profile_dialog_error = e.code().into(),
                }
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.dlg = None;
            }
        });
    }
}

fn transport_label_key(t: TransportKind) -> &'static str {
    match t {
        TransportKind::WifiLan => "transport.wifi_lan",
        TransportKind::UsbAdb => "transport.usb_adb",
        TransportKind::UsbNetwork => "transport.usb_network",
    }
}
fn format_prefix(p: u8) -> String {
    format!("/{p}")
}
fn format_profile_row(r: &ProfileRecord, lang: i18n::Lang) -> String {
    let _ = lang;
    let transport = r
        .last_transport
        .map(|t| match t {
            TransportKind::WifiLan => "Wi-Fi",
            TransportKind::UsbAdb => "USB ADB",
            TransportKind::UsbNetwork => "USB",
        })
        .unwrap_or("—");
    format!("{} · {}", r.alias, transport)
}
