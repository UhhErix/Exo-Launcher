use crate::devices_audio::format_thousands;
use crate::devices_stage::{
    DetailPage, Marker, detail_page, detail_section, device_row, device_switch_press, port_advice,
    port_advice_row, product_bounds, product_element, row_below, segmented, slider_width,
    value_words,
};
use crate::shell::release_slider;
use crate::state::{AppState, HostStatus};
use exo_hid_devices::auto_profiles::{
    AntiCheatClass, AutoProfileEngine, AutoSwitchDecision, GameProfileRule, MouseRemapMode,
};
use exo_hid_devices::drivers::{ClickMode, DpiStage, LodLevel, MouseConfig, WritePersistence};
use exo_hid_devices::irq_core::{CpuCoreDescriptor, IrqAffinityPlan, plan_xhci_irq_affinity};
use exo_hid_devices::poll_diag::{PollingAnalyzer, PollingHealth, PollingReport};
use exo_hid_devices::transport::HidWriteRateLimiter;
use exo_hid_devices::usb_topology::UsbPortClass;
use exo_hid_devices::{
    ManagedMouseDevice, NamedMouseProfile, default_game_rules, default_named_profiles,
    dev_mock_devices,
};
use exo_kit::{
    Btn, Chip, ListRow, MOTION_FLIGHT, Metric, PendingBar, Tone, chip_row, controls, divider,
    number_badge, slider_range, slider_with_value, value_field,
};
use exo_rpc::{
    ActionResult, METHOD_MOUSE_PROFILES_GET, METHOD_MOUSE_PROFILES_SET, MouseDataReply,
    PeripheralCard,
};
use rune::{El, col};
use serde_json::json;
use std::time::{Duration, Instant};

const TOP_DOWN_ASPECT: f32 = 0.7;
const MOUSE_MARKERS: &[(usize, f32, f32)] = &[(1, 0.24, 0.24), (2, 0.76, 0.24)];
const RECEIVER_LED_CHOICES: &[(&str, &str)] = &[
    ("#FFFFFF", "White"),
    ("#3DD68C", "Green"),
    ("#3B82F6", "Blue"),
    ("#FFB340", "Amber"),
    ("#FF5C5C", "Red"),
    ("#A855F7", "Violet"),
];

const STAGE_COLORS: &[&str] = &[
    "#FF5C5C", "#3DD68C", "#3B82F6", "#FFB340", "#A855F7", "#00C8FF",
];

#[derive(Clone, Debug)]
pub struct NativeMouseUiState {
    pub devices: Vec<ManagedMouseDevice>,
    pub selected_index: usize,
    pub profiles: Vec<NamedMouseProfile>,
    pub active_profile_id: String,
    pub flash_profile_id: String,
    pub game_rules: Vec<GameProfileRule>,
    pub auto_engine: AutoProfileEngine,
    pub rate_limiter: HidWriteRateLimiter,
    pub irq_plan: Option<IrqAffinityPlan>,
    pub last_polling: Option<PollingReport>,
    pub write_error: Option<String>,
    pub notice: Option<String>,
    pub total_writes: usize,
    pub skipped_redundant_writes: usize,
    pub rate_limited_count: usize,
    pub dirty_flash: bool,
    pub profiles_loaded: bool,
    pub mock_active_game: Option<String>,
}

impl Default for NativeMouseUiState {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            selected_index: 0,
            profiles: Vec::new(),
            active_profile_id: String::new(),
            flash_profile_id: String::new(),
            game_rules: Vec::new(),
            auto_engine: AutoProfileEngine::new(MouseConfig::default(), 500),
            rate_limiter: HidWriteRateLimiter::default(),
            irq_plan: None,
            last_polling: None,
            write_error: None,
            notice: None,
            total_writes: 0,
            skipped_redundant_writes: 0,
            rate_limited_count: 0,
            dirty_flash: false,
            profiles_loaded: false,
            mock_active_game: None,
        }
    }
}

impl NativeMouseUiState {
    pub fn demo() -> Self {
        let devices = dev_mock_devices();
        let Some(first) = devices.first().cloned() else {
            return Self::default();
        };
        let profiles = default_named_profiles(&first.config, &first.capabilities);
        let rules = default_game_rules(&first.config, &first.capabilities);
        let mut auto_engine = AutoProfileEngine::new(first.config.clone(), 500);
        auto_engine.set_applied_state(first.config.clone());
        for r in &rules {
            auto_engine.upsert_rule(r.clone());
        }
        let irq_plan = plan_xhci_irq_affinity(
            first
                .usb_topology
                .controller_id
                .as_deref()
                .unwrap_or("PCI\\VEN_1022&DEV_149C"),
            &default_cpu_cores(),
        );
        let mut analyzer = PollingAnalyzer::new();
        let nominal_us = 1_000_000.0 / first.config.polling_hz.max(125) as f64;
        for i in 0..160 {
            let jitter = if i % 7 == 0 { 6.0 } else { -2.0 };
            analyzer.push_interval_us((nominal_us + jitter).max(60.0));
        }
        Self {
            devices,
            selected_index: 0,
            profiles,
            active_profile_id: "profile-default".into(),
            flash_profile_id: "profile-default".into(),
            game_rules: rules,
            auto_engine,
            rate_limiter: HidWriteRateLimiter::default(),
            irq_plan,
            last_polling: analyzer.report(),
            write_error: None,
            notice: None,
            total_writes: 0,
            skipped_redundant_writes: 0,
            rate_limited_count: 0,
            dirty_flash: false,
            profiles_loaded: false,
            mock_active_game: None,
        }
    }

    pub fn active_device(&self) -> Option<&ManagedMouseDevice> {
        self.devices
            .get(self.selected_index)
            .or_else(|| self.devices.first())
    }

    pub fn active_device_mut(&mut self) -> Option<&mut ManagedMouseDevice> {
        let idx = if self.selected_index < self.devices.len() {
            self.selected_index
        } else {
            0
        };
        self.devices.get_mut(idx)
    }

    pub fn select_device(&mut self, index: usize) {
        if index >= self.devices.len() {
            return;
        }
        self.selected_index = index;
        self.write_error = None;
        self.notice = None;
        self.dirty_flash = false;
        if let Some(dev) = self.devices.get(index).cloned() {
            self.profiles = default_named_profiles(&dev.config, &dev.capabilities);
            self.active_profile_id = "profile-default".into();
            self.flash_profile_id = "profile-default".into();
            self.game_rules = default_game_rules(&dev.config, &dev.capabilities);
            self.auto_engine = AutoProfileEngine::new(dev.config.clone(), 500);
            self.auto_engine.set_applied_state(dev.config.clone());
            for r in &self.game_rules {
                self.auto_engine.upsert_rule(r.clone());
            }
            self.irq_plan = plan_xhci_irq_affinity(
                dev.usb_topology
                    .controller_id
                    .as_deref()
                    .unwrap_or("PCI\\VEN_1022&DEV_149C"),
                &default_cpu_cores(),
            );
            self.run_mock_polling_sample();
        }
    }

    pub fn run_mock_polling_sample(&mut self) {
        let Some(dev) = self.active_device() else {
            return;
        };
        let mut analyzer = PollingAnalyzer::new();
        let nominal_us = 1_000_000.0 / dev.config.polling_hz.max(125) as f64;
        let spread = match dev.usb_topology.port_class {
            UsbPortClass::CpuDirect => 0.03,
            UsbPortClass::Chipset => 0.17,
            UsbPortClass::ExternalHub => 0.28,
            UsbPortClass::Unknown => 0.08,
        };
        for i in 0..240usize {
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            let delta = nominal_us * (1.0 + sign * spread);
            analyzer.push_interval_us(delta.max(55.0));
        }
        self.last_polling = analyzer.report();
    }

    pub fn apply_edit(
        &mut self,
        now: Instant,
        persistence: WritePersistence,
        edit: impl FnOnce(&mut MouseConfig),
    ) {
        let Some(dev) = self.active_device() else {
            return;
        };
        let key = dev.key.clone();
        let is_mock = dev.is_mock;
        let caps = dev.capabilities.clone();
        let current = dev.config.clone();
        let mut target = current.clone();
        edit(&mut target);
        target.clamp_to(&caps);

        if target == current && persistence == WritePersistence::VolatileRam {
            self.skipped_redundant_writes = self.skipped_redundant_writes.saturating_add(1);
            return;
        }

        if !is_mock && let Err(_err) = self.rate_limiter.check_and_record(&key, now) {
            self.rate_limited_count = self.rate_limited_count.saturating_add(1);
            self.write_error =
                Some("Too many changes at once. Wait a moment and try again.".into());
            return;
        }

        self.write_error = None;
        if let Some(dev_mut) = self.active_device_mut() {
            dev_mut.config = target.clone();
        }
        self.auto_engine.set_applied_state(target.clone());
        self.total_writes = self.total_writes.saturating_add(1);
        match persistence {
            WritePersistence::VolatileRam => {
                self.dirty_flash = true;
                self.notice = None;
            }
            WritePersistence::CommitFlash => {
                if let Some(prof) = self
                    .profiles
                    .iter_mut()
                    .find(|p| p.id == self.active_profile_id)
                {
                    prof.config = target;
                }
                self.flash_profile_id = self.active_profile_id.clone();
                self.dirty_flash = false;
                self.notice = Some("Saved profile to your mouse.".into());
            }
        }
    }

    pub fn activate_named_profile(&mut self, profile_id: &str, now: Instant) {
        let Some(prof) = self.profiles.iter().find(|p| p.id == profile_id).cloned() else {
            return;
        };
        self.active_profile_id = prof.id.clone();
        let cfg = prof.config.clone();
        self.apply_edit(now, WritePersistence::VolatileRam, |c| *c = cfg);
        self.run_mock_polling_sample();
    }

    pub fn saved_on_mouse(&self) -> Option<&MouseConfig> {
        self.profiles
            .iter()
            .find(|p| p.id == self.flash_profile_id)
            .map(|p| &p.config)
    }

    pub fn simulate_game_focus(&mut self, game_id: Option<&str>) {
        let now = Instant::now();
        self.mock_active_game = game_id.map(str::to_string);
        self.auto_engine.on_foreground_changed(game_id, now);
        let settled = now + Duration::from_millis(self.auto_engine.debounce_ms() + 10);
        match self.auto_engine.poll(settled) {
            AutoSwitchDecision::Apply {
                profile_name,
                config,
                persistence,
                ..
            } => {
                let target = config.clone();
                self.apply_edit(settled, persistence, |c| *c = target);
                self.notice = Some(format!("Switched to {profile_name}."));
                self.run_mock_polling_sample();
            }
            AutoSwitchDecision::RateLimited { .. } => {
                self.rate_limited_count = self.rate_limited_count.saturating_add(1);
                self.notice = Some("Switching paused briefly. Try again in a moment.".into());
            }
            AutoSwitchDecision::SkippedUnchanged => {
                self.skipped_redundant_writes = self.skipped_redundant_writes.saturating_add(1);
                self.notice = Some("Already using these mouse settings.".into());
            }
            AutoSwitchDecision::PendingDebounce { .. } => {
                self.notice = Some("Switching profile…".into());
            }
        }
    }

    pub fn remove_game_rule(&mut self, game_id: &str) {
        self.game_rules.retain(|r| r.game_id != game_id);
        self.auto_engine.remove_rule(game_id);
    }

    pub fn add_current_as_game_rule(&mut self, game_id: &str, game_name: &str) {
        let Some(dev) = self.active_device() else {
            return;
        };
        let rule = GameProfileRule {
            id: format!("rule-{}", game_id.replace(':', "-")),
            game_id: game_id.to_string(),
            game_name: game_name.to_string(),
            profile_name: self
                .profiles
                .iter()
                .find(|p| p.id == self.active_profile_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| "Custom".into()),
            config: dev.config.clone(),
            anti_cheat_class: AntiCheatClass::Unknown,
            remap_mode: MouseRemapMode::HardwareOnboard,
        };
        self.game_rules.retain(|r| r.game_id != game_id);
        self.game_rules.push(rule.clone());
        self.auto_engine.upsert_rule(rule);
        self.notice = Some(format!("Linked {game_name} to current mouse profile."));
    }
}

fn default_cpu_cores() -> Vec<CpuCoreDescriptor> {
    (0..12u32)
        .map(|i| CpuCoreDescriptor {
            logical_index: i,
            physical_core: i / 2,
            ccd_index: 0,
            is_efficiency_core: false,
            is_smt_sibling: i % 2 == 1,
        })
        .collect()
}

impl AppState {
    pub fn open_mouse_page(&mut self, dev_id: String) {
        self.pc.selected_device_id = Some(dev_id.clone());
        let use_host_panel = self.status != HostStatus::Standalone;
        self.pc.mouse_panel_open = use_host_panel;
        self.pc.mouse_panel_loading = use_host_panel;
        self.pc.mouse_panel_error = None;
        self.pc.mouse_panel_rect = None;
        self.pc.mouse_panel_visible = false;

        if let Some(dev_name) = self
            .pc
            .devices
            .as_ref()
            .and_then(|d| d.devices.iter().find(|item| item.id == dev_id))
            .map(|d| d.name.to_ascii_lowercase())
            && let Some(idx) = self.pc.mouse_ui.devices.iter().position(|m| {
                let model = m.model_name.to_ascii_lowercase();
                model.contains(&dev_name)
                    || dev_name.contains(&m.vendor.display_name().to_ascii_lowercase())
            })
        {
            self.pc.mouse_ui.select_device(idx);
        }

        if !use_host_panel
            && self.status != HostStatus::Standalone
            && !self.pc.mouse_ui.profiles_loaded
        {
            self.load_mouse_profiles_from_host();
        }
    }

    pub fn close_mouse_page(&mut self) {
        self.close_mouse_panel();
    }

    pub fn load_mouse_profiles_from_host(&mut self) {
        self.pc.mouse_ui.profiles_loaded = true;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, MouseDataReply>(METHOD_MOUSE_PROFILES_GET, &json!({}), move |res| {
                if let Ok(reply) = res
                    && reply.ok
                    && let Some(data) = reply.data
                {
                    let parsed: Option<Vec<GameProfileRule>> = data
                        .get("rules")
                        .and_then(|v| serde_json::from_value(v.clone()).ok());
                    if let Some(rules) = parsed {
                        handle.update(move |s: &mut AppState, _| {
                            if !rules.is_empty() {
                                s.pc.mouse_ui.game_rules = rules.clone();
                                for r in rules {
                                    s.pc.mouse_ui.auto_engine.upsert_rule(r);
                                }
                            }
                        });
                    }
                }
            });
        }
    }

    pub fn apply_persist_mouse_profiles_result(&mut self, ok: bool) {
        if !ok {
            self.pc.mouse_ui.write_error =
                Some("Couldn’t save your mouse profiles. Try again.".into());
        }
    }

    pub fn persist_mouse_profiles_to_host(&mut self) {
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let payload = json!({
                "data": {
                    "profiles": self.pc.mouse_ui.profiles,
                    "rules": self.pc.mouse_ui.game_rules,
                }
            });
            rpc.call::<_, ActionResult>(METHOD_MOUSE_PROFILES_SET, &payload, move |res| {
                let ok = matches!(&res, Ok(r) if r.ok);
                if !ok {
                    eprintln!("mouse profile save failed: {res:?}");
                    handle.update(|s: &mut AppState, _| {
                        s.apply_persist_mouse_profiles_result(false);
                    });
                }
            });
        }
    }
}

fn format_hz(hz: u16) -> String {
    if hz >= 1000 && hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{hz} Hz")
    }
}

fn port_class_words(class: UsbPortClass) -> (&'static str, Tone) {
    match class {
        UsbPortClass::CpuDirect => ("CPU-direct USB", Tone::Good),
        UsbPortClass::Chipset => ("Chipset USB", Tone::Warn),
        UsbPortClass::ExternalHub => ("External hub", Tone::Bad),
        UsbPortClass::Unknown => ("USB port", Tone::Neutral),
    }
}

fn changed_fields(now: &MouseConfig, saved: &MouseConfig) -> usize {
    let stages = now.dpi_stages.len().max(saved.dpi_stages.len());
    let stage_edits = (0..stages)
        .filter(|&i| now.dpi_stages.get(i).map(|s| s.dpi) != saved.dpi_stages.get(i).map(|s| s.dpi))
        .count();
    stage_edits
        + [
            now.active_dpi_stage != saved.active_dpi_stage,
            now.polling_hz != saved.polling_hz,
            now.lod != saved.lod,
            now.motion_sync != saved.motion_sync,
            now.angle_snapping != saved.angle_snapping,
            now.ripple_control != saved.ripple_control,
            now.sensor_rotation_deg != saved.sensor_rotation_deg,
            now.debounce_ms != saved.debounce_ms,
            now.click_mode_left != saved.click_mode_left,
            now.click_mode_right != saved.click_mode_right,
            !now.receiver_led_hex
                .eq_ignore_ascii_case(&saved.receiver_led_hex),
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count()
}

fn save_to_mouse(s: &mut AppState) {
    s.pc.mouse_ui
        .apply_edit(Instant::now(), WritePersistence::CommitFlash, |_| {});
    s.persist_mouse_profiles_to_host();
}

fn discard_mouse_changes(s: &mut AppState) {
    let ui = &mut s.pc.mouse_ui;
    let id = ui.flash_profile_id.clone();
    ui.activate_named_profile(&id, Instant::now());
    let reverted = ui
        .active_device()
        .zip(ui.saved_on_mouse())
        .is_some_and(|(device, saved)| changed_fields(&device.config, saved) == 0);
    if reverted {
        ui.dirty_flash = false;
        ui.notice = None;
    }
}

fn edit_ram(s: &mut AppState, edit: impl FnOnce(&mut MouseConfig)) {
    s.pc.mouse_ui
        .apply_edit(Instant::now(), WritePersistence::VolatileRam, edit);
}

fn step_button(
    key: &'static str,
    words: String,
    name: String,
    disabled: bool,
    edit: impl Fn(&mut MouseConfig) + 'static,
) -> El {
    Btn::quiet(key, words)
        .aria_label(name)
        .disabled(disabled)
        .on_press(move |s: &mut AppState| edit_ram(s, |c| edit(c)))
}

fn set_active_dpi(config: &mut MouseConfig, change: impl FnOnce(u32) -> u32) {
    let idx = config.active_dpi_stage as usize;
    if let Some(stage) = config.dpi_stages.get_mut(idx) {
        stage.dpi = change(stage.dpi);
    }
}

pub(crate) fn mouse_page(
    s: &AppState,
    dev: &PeripheralCard,
    display_name: String,
    scale: f32,
) -> El {
    let ui = &s.pc.mouse_ui;
    let is_standalone = s.status == HostStatus::Standalone;
    let picture =
        crate::pc_devices::product_picture_url(s, dev).and_then(|u| s.product_picture(u, scale));
    let top_down = picture
        .as_ref()
        .is_some_and(|p| p.aspect() <= TOP_DOWN_ASPECT);
    let Some(active) = ui.active_device() else {
        let empty_detail = if is_standalone {
            "Connect a supported mouse or pick a sample mouse."
        } else {
            "Connect a supported mouse to configure it here."
        };
        let (max_w, max_h) = product_bounds(s, &display_name, false);
        return detail_page(
            s,
            DetailPage {
                key: "room-devices-mouse",
                name: display_name,
                tone: crate::pc_devices::device_tone(dev),
                meta: crate::pc_devices::connection_line(dev),
                metrics: Vec::new(),
                product: product_element(
                    "dev-hero".into(),
                    picture,
                    crate::pc_devices::device_fallback_icon("mouse", None),
                    max_w,
                    max_h,
                    &[],
                )
                .matched(format!("device-media-{}", dev.id))
                .motion(MOTION_FLIGHT),
                sections: vec![detail_section(
                    "Mouse",
                    None,
                    vec![device_row(
                        "No supported mouse detected",
                        Some(empty_detail.into()),
                        None,
                        None,
                    )],
                )],
                footnote: None,
                pending: None,
                layers: Vec::new(),
            },
            |s: &mut AppState| s.close_mouse_page(),
        );
    };

    let cfg = &active.config;
    let caps = &active.capabilities;
    let saved = ui.saved_on_mouse();
    let was = |read: &dyn Fn(&MouseConfig) -> Option<String>| -> Option<String> {
        let saved = saved.filter(|_| ui.dirty_flash)?;
        let from = read(saved)?;
        (Some(&from) != read(cfg).as_ref()).then(|| format!("Changed from {from}"))
    };

    let mut sections = Vec::new();
    let mut alerts = Vec::new();
    alerts.extend(port_advice_row(dev.port.as_ref()));
    if let Some(ref err) = ui.write_error {
        alerts.push(
            ListRow::new("Changes paused")
                .key("mouse-write-error")
                .error(Some(err.clone()))
                .control(
                    Btn::quiet("mouse-clear-err", "Dismiss").on_press(|s: &mut AppState| {
                        s.pc.mouse_ui.write_error = None;
                    }),
                )
                .build(),
        );
    }
    if let Some(ref note) = ui.notice {
        let badge = if note.starts_with("Saved") {
            "Saved"
        } else {
            "Updated"
        };
        alerts.push(
            ListRow::new(note.clone())
                .key("mouse-notice")
                .control(value_words(badge, Tone::Good))
                .build(),
        );
    }
    if !alerts.is_empty() {
        sections.push(col().w_full().children(alerts));
    }

    let sample = if is_standalone && active.is_mock {
        let models = chip_row(ui.devices.iter().enumerate().map(|(idx, m)| {
            let is_selected = idx == ui.selected_index;
            Chip::new(
                format!("mouse-mock-{idx}"),
                m.model_name.clone(),
                is_selected,
            )
            .on_press(move |s: &mut AppState| {
                s.pc.mouse_ui.select_device(idx);
            })
        }))
        .w_full();
        Some(detail_section(
            "Sample mice",
            Some("Preview".into()),
            vec![
                ListRow::new("Preview supported models")
                    .detail(Some(
                        "Try mouse settings without changing connected hardware.",
                    ))
                    .build_stacked(models),
            ],
        ))
    } else {
        None
    };

    let profiles = segmented(
        "mouse-prof",
        "Mouse profile",
        ui.active_profile_id.clone(),
        ui.profiles
            .iter()
            .map(|p| (p.id.clone(), p.name.clone()))
            .collect(),
        false,
        |s, id| {
            s.pc.mouse_ui.activate_named_profile(id, Instant::now());
        },
    );
    let mut save_controls = Vec::new();
    if !ui.dirty_flash {
        save_controls.push(
            Btn::quiet("mouse-save-flash", "Save to mouse")
                .disabled(true)
                .on_press(save_to_mouse),
        );
    }
    save_controls.push(
        Btn::quiet("mouse-reset", "Reset")
            .aria_label("Reset to the default profile")
            .on_press(|s: &mut AppState| {
                s.pc.mouse_ui
                    .activate_named_profile("profile-default", Instant::now());
            }),
    );
    let profiles_section = detail_section(
        "Profiles",
        None,
        vec![
            row_below(profiles),
            divider(),
            ListRow::new(if ui.dirty_flash {
                "Unsaved changes"
            } else {
                "Saved on your mouse"
            })
            .detail(Some(if ui.dirty_flash {
                "Active now — save to keep these settings after unplugging."
            } else {
                "Your onboard mouse memory matches these settings."
            }))
            .control(controls(save_controls))
            .build(),
        ],
    );

    let step = caps.dpi_step.max(50);
    let active_dpi = cfg.active_dpi();
    let stage_index = cfg.active_dpi_stage as usize;
    let at_min_dpi = active_dpi <= caps.min_dpi;
    let at_max_dpi = active_dpi >= caps.max_dpi;
    let (min_dpi, max_dpi) = (caps.min_dpi, caps.max_dpi);
    let snap_dpi = move |ratio: f32| -> u32 {
        let raw = min_dpi as f32 + ratio * max_dpi.saturating_sub(min_dpi) as f32;
        let steps = (raw / step as f32).round() as u32;
        (steps * step).clamp(min_dpi, max_dpi)
    };
    let span = (max_dpi.saturating_sub(min_dpi) as f32).max(1.0);
    let dpi_track = release_slider(
        s,
        "mouse-dpi-slider",
        "Active stage DPI",
        slider_width(s),
        active_dpi.saturating_sub(min_dpi) as f32 / span,
        false,
        move |s: &mut AppState, ratio| {
            let next = snap_dpi(ratio);
            edit_ram(s, |c| set_active_dpi(c, |_| next));
        },
    );
    let dpi_track = slider_range(
        dpi_track,
        f64::from(active_dpi),
        f64::from(min_dpi),
        f64::from(max_dpi),
        f64::from(step),
        true,
        move |s: &mut AppState, value| {
            let next = value.round().clamp(f64::from(min_dpi), f64::from(max_dpi)) as u32;
            edit_ram(s, |c| set_active_dpi(c, |_| next));
        },
    );
    let stages = segmented(
        "mouse-dpi-stage",
        "DPI stage",
        stage_index.to_string(),
        cfg.dpi_stages
            .iter()
            .enumerate()
            .map(|(idx, st)| (idx.to_string(), st.dpi.to_string()))
            .collect(),
        false,
        |s, value| {
            if let Ok(idx) = value.parse() {
                edit_ram(s, |c| c.active_dpi_stage = idx);
            }
        },
    );
    let can_add_stage = cfg.dpi_stages.len() < caps.max_dpi_stages as usize;
    let can_remove_stage = cfg.dpi_stages.len() > 1;
    let stage_name = format!("Stage {}", stage_index + 1);
    let mut dpi_rows = vec![
        ListRow::new("DPI stages")
            .detail(Some("Pick the stage the mouse uses now"))
            .changed(was(&|c| {
                Some(format!("stage {}", u16::from(c.active_dpi_stage) + 1))
            }))
            .control(stages)
            .build(),
        ListRow::new(stage_name.clone())
            .key("mouse-stage")
            .detail(Some(format!(
                "{} to {} DPI, in steps of {step}",
                format_thousands(min_dpi as usize),
                format_thousands(max_dpi as usize),
            )))
            .changed(was(&|c| {
                c.dpi_stages
                    .get(stage_index)
                    .map(|st| format!("{} DPI", st.dpi))
            }))
            .control(slider_with_value(
                dpi_track,
                value_field(active_dpi.to_string(), Some("DPI")),
            ))
            .build(),
        device_row(
            "Fine steps",
            None,
            None,
            Some(controls(vec![
                step_button(
                    "mouse-dpi-minus-big",
                    "−200".into(),
                    "Decrease DPI by 200".into(),
                    at_min_dpi,
                    |c| set_active_dpi(c, |d| d.saturating_sub(200)),
                ),
                step_button(
                    "mouse-dpi-minus",
                    format!("−{step}"),
                    format!("Decrease DPI by {step}"),
                    at_min_dpi,
                    move |c| set_active_dpi(c, |d| d.saturating_sub(step)),
                ),
                step_button(
                    "mouse-dpi-plus",
                    format!("+{step}"),
                    format!("Increase DPI by {step}"),
                    at_max_dpi,
                    move |c| set_active_dpi(c, |d| d.saturating_add(step)),
                ),
                step_button(
                    "mouse-dpi-plus-big",
                    "+200".into(),
                    "Increase DPI by 200".into(),
                    at_max_dpi,
                    |c| set_active_dpi(c, |d| d.saturating_add(200)),
                ),
            ])),
        ),
        device_row(
            "Number of stages",
            Some(format!(
                "{} of {}",
                cfg.dpi_stages.len(),
                caps.max_dpi_stages
            )),
            None,
            Some(controls(vec![
                step_button(
                    "mouse-dpi-add",
                    "Add stage".into(),
                    "Add a DPI stage".into(),
                    !can_add_stage,
                    |c| {
                        let dpi = c.active_dpi().saturating_add(400);
                        let color = STAGE_COLORS[c.dpi_stages.len() % STAGE_COLORS.len()];
                        c.dpi_stages.push(DpiStage {
                            dpi,
                            color: color.into(),
                        });
                    },
                ),
                step_button(
                    "mouse-dpi-remove",
                    "Remove stage".into(),
                    "Remove this DPI stage".into(),
                    !can_remove_stage,
                    |c| {
                        if c.dpi_stages.len() > 1 {
                            let idx = (c.active_dpi_stage as usize).min(c.dpi_stages.len() - 1);
                            c.dpi_stages.remove(idx);
                            c.active_dpi_stage =
                                c.active_dpi_stage.min((c.dpi_stages.len() - 1) as u8);
                        }
                    },
                ),
            ])),
        ),
    ];
    let mut motion_rows = vec![
        ListRow::new("Polling rate")
            .changed(was(&|c| Some(format_hz(c.polling_hz))))
            .control(segmented(
                "mouse-poll",
                "Polling rate",
                cfg.polling_hz.to_string(),
                caps.polling_rates_hz
                    .iter()
                    .map(|&hz| (hz.to_string(), format_hz(hz)))
                    .collect(),
                false,
                |s, value| {
                    if let Ok(hz) = value.parse() {
                        edit_ram(s, |c| c.polling_hz = hz);
                        s.pc.mouse_ui.run_mock_polling_sample();
                    }
                },
            ))
            .build(),
    ];

    if caps.has_lod {
        let selected = match cfg.lod {
            LodLevel::Low1Mm => "1",
            LodLevel::High2Mm => "2",
        };
        motion_rows.push(
            ListRow::new("Lift-off distance")
                .detail(Some("How high the mouse can lift before it stops tracking"))
                .changed(was(&|c| Some(c.lod.label().to_string())))
                .control(segmented(
                    "mouse-lod",
                    "Lift-off distance",
                    selected,
                    vec![("1".into(), "1 mm".into()), ("2".into(), "2 mm".into())],
                    false,
                    |s, value| {
                        let lod = if value == "1" {
                            LodLevel::Low1Mm
                        } else {
                            LodLevel::High2Mm
                        };
                        edit_ram(s, |c| c.lod = lod);
                    },
                ))
                .build(),
        );
    }

    let steps_at = dpi_rows.len().min(2);
    let fine_rows = dpi_rows.split_off(steps_at);
    dpi_rows.extend(motion_rows);
    dpi_rows.extend(fine_rows);
    sections.push(detail_section(
        "Sensitivity",
        Some(format!("{stage_name} is active")),
        dpi_rows,
    ));

    let mut sensor_rows = Vec::new();
    let on_off = |on: bool| Some(if on { "On" } else { "Off" }.to_string());
    if caps.has_motion_sync {
        sensor_rows.push(
            ListRow::new("Motion sync")
                .detail(Some("Aligns sensor reads with USB polling intervals."))
                .changed(was(&|c| on_off(c.motion_sync)))
                .control(device_switch_press(
                    "mouse-motion-sync",
                    "Motion sync",
                    cfg.motion_sync,
                    false,
                    |s| edit_ram(s, |c| c.motion_sync = !c.motion_sync),
                ))
                .build(),
        );
    }
    if caps.has_angle_snapping {
        sensor_rows.push(
            ListRow::new("Angle snapping")
                .changed(was(&|c| on_off(c.angle_snapping)))
                .control(device_switch_press(
                    "mouse-angle-snap",
                    "Angle snapping",
                    cfg.angle_snapping,
                    false,
                    |s| edit_ram(s, |c| c.angle_snapping = !c.angle_snapping),
                ))
                .build(),
        );
    }
    if caps.has_ripple_control {
        sensor_rows.push(
            ListRow::new("Ripple control")
                .changed(was(&|c| on_off(c.ripple_control)))
                .control(device_switch_press(
                    "mouse-ripple",
                    "Ripple control",
                    cfg.ripple_control,
                    false,
                    |s| edit_ram(s, |c| c.ripple_control = !c.ripple_control),
                ))
                .build(),
        );
    }
    if caps.has_sensor_rotation {
        let deg = cfg.sensor_rotation_deg;
        sensor_rows.push(
            ListRow::new("Sensor rotation")
                .detail(Some("Compensates for natural wrist tilt (−30° to +30°)."))
                .changed(was(&|c| Some(format!("{:+}°", c.sensor_rotation_deg))))
                .control(controls(vec![
                    step_button(
                        "mouse-rot-minus",
                        "−1°".into(),
                        "Decrease sensor rotation by one degree".into(),
                        deg <= caps.rotation_min_deg,
                        |c| c.sensor_rotation_deg = c.sensor_rotation_deg.saturating_sub(1),
                    ),
                    value_field(format!("{deg:+}"), Some("°")),
                    step_button(
                        "mouse-rot-plus",
                        "+1°".into(),
                        "Increase sensor rotation by one degree".into(),
                        deg >= caps.rotation_max_deg,
                        |c| c.sensor_rotation_deg = c.sensor_rotation_deg.saturating_add(1),
                    ),
                ]))
                .build(),
        );
    }
    if caps.has_debounce_ms {
        let ms = cfg.debounce_ms;
        sensor_rows.push(
            ListRow::new("Click delay")
                .detail(Some("Helps prevent accidental double-clicks."))
                .changed(was(&|c| Some(format!("{} ms", c.debounce_ms))))
                .control(controls(vec![
                    step_button(
                        "mouse-deb-minus",
                        "−1 ms".into(),
                        "Decrease click delay by one millisecond".into(),
                        ms <= caps.debounce_min_ms,
                        |c| c.debounce_ms = c.debounce_ms.saturating_sub(1),
                    ),
                    value_field(ms.to_string(), Some("ms")),
                    step_button(
                        "mouse-deb-plus",
                        "+1 ms".into(),
                        "Increase click delay by one millisecond".into(),
                        ms >= caps.debounce_max_ms,
                        |c| c.debounce_ms = c.debounce_ms.saturating_add(1),
                    ),
                ]))
                .build(),
        );
    }
    let marked = caps.has_tmr_ds_click_modes && top_down;
    if caps.has_tmr_ds_click_modes {
        let mode_row = |number: usize, key: &'static str, title: &'static str, left: bool| {
            let current = if left {
                cfg.click_mode_left
            } else {
                cfg.click_mode_right
            };
            let modes = [
                ClickMode::Standard,
                ClickMode::IntentTrigger,
                ClickMode::UltraClick,
            ];
            let mut item = ListRow::new(title)
                .changed_inline(was(&|c| {
                    let mode = if left {
                        c.click_mode_left
                    } else {
                        c.click_mode_right
                    };
                    Some(mode.label().to_string())
                }))
                .control(segmented(
                    key,
                    &format!("{title} click mode"),
                    format!("{current:?}"),
                    modes
                        .iter()
                        .map(|m| (format!("{m:?}"), m.label().to_string()))
                        .collect(),
                    false,
                    move |s, value| {
                        if let Some(mode) = modes.iter().find(|m| format!("{m:?}") == value) {
                            let mode = *mode;
                            edit_ram(s, |c| {
                                if left {
                                    c.click_mode_left = mode;
                                } else {
                                    c.click_mode_right = mode;
                                }
                            });
                        }
                    },
                ));
            if marked {
                item = item.icon(number_badge(number));
            }
            item.build()
        };
        sections.push(detail_section(
            "Buttons",
            marked.then(|| "Numbers match the picture".to_string()),
            vec![
                mode_row(1, "mouse-tmr-l", "Left button", true),
                mode_row(2, "mouse-tmr-r", "Right button", false),
            ],
        ));
    }

    sections.push(detail_section("Sensor", None, sensor_rows));
    sections.push(profiles_section);

    if caps.has_receiver_led {
        let selected = RECEIVER_LED_CHOICES
            .iter()
            .find(|(hex, _)| cfg.receiver_led_hex.eq_ignore_ascii_case(hex))
            .map_or("", |(_, name)| name);
        let led = segmented(
            "mouse-led",
            "Receiver LED color",
            selected,
            RECEIVER_LED_CHOICES
                .iter()
                .map(|(_, name)| ((*name).to_string(), (*name).to_string()))
                .collect(),
            false,
            |s, value| {
                if let Some((hex, _)) = RECEIVER_LED_CHOICES.iter().find(|(_, n)| *n == value) {
                    edit_ram(s, |c| c.receiver_led_hex = (*hex).into());
                }
            },
        );
        sections.push(detail_section(
            "Wireless receiver",
            None,
            vec![
                ListRow::new("Receiver LED color")
                    .changed(was(&|c| {
                        RECEIVER_LED_CHOICES
                            .iter()
                            .find(|(hex, _)| c.receiver_led_hex.eq_ignore_ascii_case(hex))
                            .map(|(_, name)| (*name).to_string())
                    }))
                    .build_stacked(led),
            ],
        ));
    }

    let rule_count = ui.game_rules.len();
    let rule_word = if rule_count == 1 { "game" } else { "games" };
    let mut auto_rows = vec![device_row(
        "Automatic profile switching",
        Some("Switches your mouse profile when a linked game comes into focus.".into()),
        None,
        Some(value_words(
            format!("{rule_count} {rule_word}"),
            if rule_count > 0 {
                Tone::Good
            } else {
                Tone::Neutral
            },
        )),
    )];
    for rule in &ui.game_rules {
        let gid = rule.game_id.clone();
        let gid_remove = rule.game_id.clone();
        let is_active = ui.mock_active_game.as_deref() == Some(rule.game_id.as_str());
        let summary = format!(
            "{} · {} DPI · {}",
            rule.profile_name,
            rule.config.active_dpi(),
            format_hz(rule.config.polling_hz)
        );
        let mut row_actions = Vec::new();
        if is_standalone {
            row_actions.push(
                Chip::new(
                    format!("mouse-rule-test-{}", rule.id),
                    if is_active { "Active" } else { "Switch" },
                    is_active,
                )
                .on_press(move |s: &mut AppState| {
                    s.pc.mouse_ui.simulate_game_focus(Some(&gid));
                }),
            );
        }
        row_actions.push(
            Btn::quiet(format!("mouse-rule-del-{}", rule.id), "Remove")
                .aria_label(format!("Remove {}", rule.game_name))
                .on_press(move |s: &mut AppState| {
                    s.pc.mouse_ui.remove_game_rule(&gid_remove);
                    s.persist_mouse_profiles_to_host();
                }),
        );
        auto_rows.push(device_row(
            rule.game_name.clone(),
            Some(summary),
            None,
            Some(controls(row_actions)),
        ));
    }
    if is_standalone {
        auto_rows.push(row_below(controls(vec![
            Btn::quiet("mouse-auto-desktop", "Return to desktop").on_press(|s: &mut AppState| {
                s.pc.mouse_ui.simulate_game_focus(None);
            }),
            Btn::quiet("mouse-rule-add-apex", "Link Apex Legends").on_press(|s: &mut AppState| {
                s.pc.mouse_ui
                    .add_current_as_game_rule("steam:1172470", "Apex Legends");
                s.persist_mouse_profiles_to_host();
            }),
        ])));
    }
    sections.push(detail_section("Per-game auto-switch", None, auto_rows));

    let (port_label, port_tone) = port_class_words(active.usb_topology.port_class);
    let mut diag_rows = vec![device_row(
        "USB port",
        active.usb_topology.warning.clone(),
        None,
        Some(value_words(port_label, port_tone)),
    )];
    if let Some(ref poll) = ui.last_polling {
        let tone = match poll.health {
            PollingHealth::Good => Tone::Good,
            PollingHealth::Warn => Tone::Warn,
            PollingHealth::Bad => Tone::Bad,
        };
        let desc = format!(
            "{} Hz measured · {:.1}% jitter",
            format_thousands(poll.measured_hz.round() as usize),
            poll.jitter_pct
        );
        let mut poll_controls = vec![value_words(format!("{:.1}% jitter", poll.jitter_pct), tone)];
        if is_standalone {
            poll_controls.push(Btn::quiet("mouse-poll-remeasure", "Measure").on_press(
                |s: &mut AppState| {
                    s.pc.mouse_ui.run_mock_polling_sample();
                },
            ));
        }
        diag_rows.push(device_row(
            "Polling stability",
            Some(desc),
            None,
            Some(controls(poll_controls)),
        ));
    }
    if let Some(ref plan) = ui.irq_plan {
        diag_rows.push(device_row(
            "USB interrupt core",
            Some("Keeps mouse input on a dedicated processor core.".into()),
            None,
            Some(value_words(
                format!("Core {}", plan.recommended_logical_cpu),
                Tone::Good,
            )),
        ));
    }
    if let Some(suite) = active.vendor.retired_vendor_suite() {
        diag_rows.push(device_row(
            format!("{suite} not needed"),
            Some("Exo talks to this mouse directly with no extra background app.".into()),
            None,
            Some(value_words("Built in", Tone::Good)),
        ));
    }
    sections.push(detail_section(
        "Hardware health and diagnostics",
        None,
        diag_rows,
    ));
    sections.extend(sample);

    let battery = active.battery_pct.or(dev.battery.map(|x| {
        if (0.0..=1.0).contains(&x) {
            (x * 100.0).round() as u8
        } else {
            x.round() as u8
        }
    }));
    let mut metrics = Vec::new();
    if let Some(b) = battery {
        metrics.push(
            Metric::new("Battery", b.to_string())
                .unit("%")
                .detail(if b <= 20 { "Charge soon" } else { "Remaining" })
                .build(),
        );
    }
    metrics.push(
        Metric::new("DPI", format_thousands(active_dpi as usize))
            .detail(stage_name)
            .build(),
    );
    metrics.push(
        Metric::new("Polling", format_thousands(usize::from(cfg.polling_hz)))
            .unit("Hz")
            .detail(format!("Lift-off {}", cfg.lod.label()))
            .build(),
    );

    let connection = if active.is_mock {
        if active.battery_pct.is_some() {
            "Wireless".to_string()
        } else {
            "Wired".to_string()
        }
    } else {
        crate::pc_devices::connection_line(dev)
    };
    let mut meta = vec![connection];
    if !active.firmware.is_empty() {
        meta.push(format!("Firmware {}", active.firmware));
    }
    meta.push(port_label.to_string());

    let markers = if marked {
        MOUSE_MARKERS
            .iter()
            .map(|&(number, x, y)| Marker {
                number,
                x,
                y,
                held: false,
            })
            .collect()
    } else {
        Vec::new()
    };
    let name = if active.is_mock {
        active.model_name.clone()
    } else {
        display_name
    };
    let (max_w, max_h) = product_bounds(s, &name, true);
    let product = product_element(
        "dev-hero".into(),
        picture,
        crate::pc_devices::device_fallback_icon("mouse", None),
        max_w,
        max_h,
        &markers,
    )
    .matched(format!("device-media-{}", dev.id))
    .motion(MOTION_FLIGHT);

    let pending = ui.dirty_flash.then(|| {
        let count = saved.map_or(0, |saved| changed_fields(cfg, saved));
        let label = match count {
            0 => "Unsaved changes".to_string(),
            1 => "1 change".to_string(),
            n => format!("{n} changes"),
        };
        PendingBar::new(
            "mouse-pending",
            label,
            |s: &mut AppState, _| discard_mouse_changes(s),
            |s: &mut AppState, _| save_to_mouse(s),
        )
        .apply_label("Save to mouse")
        .build()
    });

    detail_page(
        s,
        DetailPage {
            key: "room-devices-mouse",
            name,
            tone: if dev.port.as_ref().and_then(port_advice).is_some() {
                Tone::Warn
            } else {
                Tone::Good
            },
            meta: meta.join(" · "),
            metrics,
            product,
            sections,
            footnote: None,
            pending,
            layers: Vec::new(),
        },
        |s: &mut AppState| s.close_mouse_page(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell;
    use crate::state::Room;
    use rune::{Env, Runtime};

    #[test]
    fn persist_mouse_profiles_failure_surfaces_error() {
        let mut s = AppState::default();
        assert!(s.pc.mouse_ui.write_error.is_none());
        s.apply_persist_mouse_profiles_result(false);
        assert!(s.pc.mouse_ui.write_error.is_some());
    }

    #[test]
    fn disabled_mouse_controls_drop_handlers() {
        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:mouse".into());
        s.pc.mouse_ui.select_device(1);
        if let Some(dev) = s.pc.mouse_ui.active_device_mut() {
            let min_dpi = dev.capabilities.min_dpi;
            let min_rot = dev.capabilities.rotation_min_deg;
            dev.config.dpi_stages.truncate(1);
            dev.config.active_dpi_stage = 0;
            dev.config.dpi_stages[0].dpi = min_dpi;
            dev.config.sensor_rotation_deg = min_rot;
        }
        s.pc.mouse_ui.dirty_flash = false;
        let writes_start = s.pc.mouse_ui.total_writes;

        let mut rt = Runtime::new(s, shell::view, (1280.0, 2200.0), Env::new(true, 1.0));
        rt.frame(0.0);

        for key in [
            "mouse-save-flash",
            "mouse-dpi-minus",
            "mouse-dpi-remove",
            "mouse-rot-minus",
        ] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.pc.mouse_ui.total_writes, writes_start,
            "disabled mouse controls must not trigger writes"
        );
    }

    #[test]
    fn connected_mode_hides_mock_and_simulation_controls() {
        let mut s = AppState::default();
        s.status = HostStatus::Connected;
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:mouse".into());
        s.pc.mouse_panel_open = false;

        let mut rt = Runtime::new(s, shell::view, (1280.0, 2200.0), Env::new(true, 1.0));
        rt.frame(0.0);

        assert!(rt.find("mouse-mock-0").is_none());
        assert!(rt.find("mouse-auto-desktop").is_none());
        assert!(rt.find("mouse-rule-add-apex").is_none());
        assert!(rt.find("mouse-poll-remeasure").is_none());
    }

    #[test]
    fn mouse_write_error_and_save_row_do_not_overlap_buttons() {
        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:mouse".into());
        s.pc.mouse_ui.dirty_flash = true;
        s.pc.mouse_ui.write_error = Some(
            "Couldn’t save your mouse profiles because the device disconnected while writing onboard memory. Reconnect it and try again."
                .into(),
        );

        let mut rt = Runtime::new(s, shell::view, (1280.0, 1400.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let (sub_rect, _) = rt
            .presented("set-sub-Unsaved changes")
            .expect("save row detail");
        let (reset_rect, _) = rt.presented("mouse-reset").expect("reset button");
        assert!(
            sub_rect[0] + sub_rect[2] <= reset_rect[0] + 1.0,
            "save row text ({sub_rect:?}) must not run under its button ({reset_rect:?})"
        );
        let (bar, _) = rt.presented("mouse-pending").expect("pending bar");
        let (save_rect, _) = rt
            .presented("mouse-pending-apply")
            .expect("save to mouse button");
        assert!(save_rect[0] >= bar[0] && save_rect[0] + save_rect[2] <= bar[0] + bar[2] + 1.0);
        assert!(
            bar[1] + bar[3] <= 1400.0,
            "the pending bar stays in the window"
        );
        let (err_card, _) = rt.presented("mouse-write-error").expect("error card");
        let (dismiss_rect, _) = rt.presented("mouse-clear-err").expect("dismiss button");
        assert!(dismiss_rect[0] + dismiss_rect[2] <= err_card[0] + err_card[2] + 1.0);
    }

    #[test]
    fn pending_bar_discards_back_to_the_saved_profile_or_saves_to_the_mouse() {
        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:mouse".into());
        let mut rt = Runtime::new(s, shell::view, (1280.0, 2400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("mouse-pending").is_none(), "nothing to save yet");
        let before = rt
            .state
            .pc
            .mouse_ui
            .active_device()
            .expect("mouse")
            .config
            .clone();

        let press = |rt: &mut Runtime<AppState>, key: &str, at: f64| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(at);
            rt.settle_all();
            rt.frame(at + 0.5);
        };
        press(&mut rt, "mouse-poll-8000", 1.0);
        assert!(rt.state.pc.mouse_ui.dirty_flash);
        assert!(rt.a11y_json().contains("1 change"));
        assert!(rt.a11y_json().contains("Changed from"));

        press(&mut rt, "mouse-pending-discard", 2.0);
        assert_eq!(
            rt.state.pc.mouse_ui.active_device().expect("mouse").config,
            before
        );
        assert!(!rt.state.pc.mouse_ui.dirty_flash);

        let competitive = rt
            .state
            .pc
            .mouse_ui
            .profiles
            .iter()
            .find(|p| p.id != "profile-default" && p.config != before)
            .map(|p| p.id.clone())
            .expect("a second profile with its own settings");
        press(&mut rt, &format!("mouse-prof-{competitive}"), 2.5);
        assert!(rt.state.pc.mouse_ui.dirty_flash);
        press(&mut rt, "mouse-pending-discard", 2.75);
        assert_eq!(rt.state.pc.mouse_ui.active_profile_id, "profile-default");
        assert_eq!(
            rt.state.pc.mouse_ui.active_device().expect("mouse").config,
            before,
            "discard returns to what the mouse has saved, not to the profile just picked"
        );

        press(&mut rt, "mouse-poll-8000", 3.0);
        press(&mut rt, "mouse-pending-apply", 4.0);
        let ui = &rt.state.pc.mouse_ui;
        assert!(!ui.dirty_flash);
        assert_eq!(ui.active_device().expect("mouse").config.polling_hz, 8000);
        assert_eq!(ui.notice.as_deref(), Some("Saved profile to your mouse."));
    }

    #[test]
    fn only_a_changed_value_counts_as_a_change() {
        let base = MouseConfig::default();
        assert_eq!(changed_fields(&base, &base), 0);
        let mut edited = base.clone();
        edited.motion_sync = !edited.motion_sync;
        edited.polling_hz += 1;
        assert_eq!(changed_fields(&edited, &base), 2);
    }
}
