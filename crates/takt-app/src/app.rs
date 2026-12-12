//! Application shell: state, background jobs, top bar, rail and action dock.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, Margin, Response, RichText, Sense, Stroke,
    StrokeKind, Ui,
};

use takt_core::booster::{BoosterConfig, BoosterStatus, GameBooster};
use takt_core::types::{
    ApplyReport, ModuleId, ModuleInfo, RollbackReport, Tier, TweakSpec, TweakState,
};
use takt_core::{BackupSnapshot, TaktEngine};

use crate::settings::UiSettings;
use crate::theme as t;
use crate::widgets as w;

// ---------------------------------------------------------------------------
// View model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Module(ModuleId),
    Journal,
    /// Full-text results across every module.
    Search,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JobKind {
    Scan,
    Apply,
    Rollback,
}

enum Msg {
    ScanDone(HashMap<String, TweakState>),
    ApplyDone(ApplyReport),
    RollbackDone(RollbackReport),
    Failed(String),
}

struct Job {
    kind: JobKind,
    title: String,
    rx: Receiver<Msg>,
    started: Instant,
}

pub struct TaktApp {
    pub(crate) engine: TaktEngine,
    pub(crate) modules: Vec<ModuleInfo>,
    pub(crate) states: HashMap<String, TweakState>,
    pub(crate) selected: HashSet<String>,
    pub(crate) profile: Tier,
    pub(crate) view: View,
    pub(crate) expanded: Option<String>,
    pub(crate) log: Vec<(String, bool)>,
    pub(crate) journal: Vec<(PathBuf, BackupSnapshot)>,
    job: Option<Job>,
    pub(crate) confirm: bool,
    pub(crate) restore_point: bool,
    pub(crate) reboot_pending: bool,
    pub(crate) toast: Option<(String, Instant)>,
    pub(crate) booster: Option<GameBooster>,
    pub(crate) booster_status: BoosterStatus,
    pub(crate) booster_on: bool,
    pub(crate) time: f64,
    // --- preferences and secondary windows ---
    pub(crate) settings: UiSettings,
    pub(crate) search: String,
    pub(crate) search_focus: bool,
    pub(crate) booster_cfg: BoosterConfig,
    pub(crate) booster_window: bool,
    pub(crate) about_open: bool,
    pub(crate) booster_edit_games: String,
    pub(crate) booster_edit_background: String,
}

impl TaktApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        t::install_fonts(&cc.egui_ctx);
        t::apply_style(&cc.egui_ctx);

        let engine = TaktEngine::new();
        let modules = engine.modules();
        let settings = UiSettings::load();
        let booster_cfg = engine.booster_config();
        let profile = settings.tier();
        let mut app = TaktApp {
            engine,
            modules,
            states: HashMap::new(),
            selected: HashSet::new(),
            profile,
            view: View::Overview,
            expanded: None,
            log: Vec::new(),
            journal: Vec::new(),
            job: None,
            confirm: false,
            restore_point: settings.restore_point,
            reboot_pending: false,
            toast: None,
            booster: None,
            booster_status: BoosterStatus::default(),
            booster_on: false,
            time: 0.0,
            settings,
            search: String::new(),
            search_focus: false,
            booster_cfg,
            booster_window: false,
            about_open: false,
            booster_edit_games: String::new(),
            booster_edit_background: String::new(),
        };
        app.apply_profile(profile);
        app.reload_journal();
        app.start_scan();
        app
    }

    // -----------------------------------------------------------------------
    // Selection
    // -----------------------------------------------------------------------

    pub fn all_specs(&self) -> Vec<&TweakSpec> {
        self.modules.iter().flat_map(|m| m.tweaks.iter()).collect()
    }

    pub fn spec(&self, id: &str) -> Option<&TweakSpec> {
        self.modules
            .iter()
            .flat_map(|m| m.tweaks.iter())
            .find(|s| s.id == id)
    }

    fn apply_profile(&mut self, tier: Tier) {
        self.profile = tier;
        let ids: Vec<String> = self
            .modules
            .iter()
            .flat_map(|m| m.tweaks.iter())
            .filter(|s| s.tier <= tier)
            .map(|s| s.id.to_string())
            .collect();
        self.selected = ids.into_iter().collect();
        self.confirm = false;
        self.settings.set_tier(tier);
        self.settings.save();
    }

    pub(crate) fn set_restore_point(&mut self, on: bool) {
        self.restore_point = on;
        self.settings.restore_point = on;
        self.settings.save();
    }

    // -----------------------------------------------------------------------
    // Search
    // -----------------------------------------------------------------------

    /// Case-insensitive match over title, description and technical id.
    pub(crate) fn search_matches(&self, spec: &TweakSpec) -> bool {
        let query = self.search.trim().to_lowercase();
        if query.is_empty() {
            return false;
        }
        let haystack = format!("{} {} {}", spec.name, spec.description, spec.id).to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(word))
    }

    pub(crate) fn search_results(&self) -> Vec<&TweakSpec> {
        self.all_specs()
            .into_iter()
            .filter(|spec| self.search_matches(spec))
            .collect()
    }

    pub(crate) fn search_changed(&mut self) {
        let has_query = !self.search.trim().is_empty();
        if has_query {
            if self.view != View::Search {
                self.view = View::Search;
            }
        } else if self.view == View::Search {
            self.view = View::Overview;
        }
    }

    // -----------------------------------------------------------------------
    // Booster editor
    // -----------------------------------------------------------------------

    pub(crate) fn open_booster_editor(&mut self) {
        self.booster_edit_games = self.booster_cfg.watched_games.join("\n");
        self.booster_edit_background = self.booster_cfg.throttle_background.join("\n");
        self.booster_window = true;
    }

    pub(crate) fn save_booster_editor(&mut self) {
        self.booster_cfg.watched_games = parse_list(&self.booster_edit_games);
        self.booster_cfg.throttle_background = parse_list(&self.booster_edit_background);
        let _ = self.engine.save_booster_config(&self.booster_cfg);
        // Restart the watcher so the new rules apply immediately.
        if self.booster_on {
            if let Some(mut old) = self.booster.take() {
                old.stop();
            }
            self.booster = Some(GameBooster::start(self.booster_cfg.clone()));
        }
        self.booster_window = false;
        self.toast = Some(("Настройки бустера сохранены".into(), Instant::now()));
    }

    pub(crate) fn select_module(&mut self, id: ModuleId, on: bool) {
        let ids: Vec<String> = self
            .modules
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.tweaks.iter().map(|s| s.id.to_string()).collect())
            .unwrap_or_default();
        for id in ids {
            if on {
                self.selected.insert(id);
            } else {
                self.selected.remove(&id);
            }
        }
    }

    pub fn state_of(&self, id: &str) -> TweakState {
        self.states.get(id).copied().unwrap_or(TweakState::Unknown)
    }

    pub fn module_counts(&self, id: ModuleId) -> (usize, usize) {
        let mut total = 0;
        let mut applied = 0;
        if let Some(m) = self.modules.iter().find(|m| m.id == id) {
            for s in &m.tweaks {
                total += 1;
                if self.state_of(s.id) == TweakState::Applied {
                    applied += 1;
                }
            }
        }
        (applied, total)
    }

    pub fn total_counts(&self) -> (usize, usize) {
        let mut total = 0;
        let mut applied = 0;
        for s in self.all_specs() {
            total += 1;
            if self.state_of(s.id) == TweakState::Applied {
                applied += 1;
            }
        }
        (applied, total)
    }

    // -----------------------------------------------------------------------
    // Background work
    // -----------------------------------------------------------------------

    fn start_scan(&mut self) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
        std::thread::spawn(move || {
            let engine = TaktEngine::new();
            let mut map = HashMap::new();
            for module in engine.modules() {
                for spec in module.tweaks {
                    let state = engine.inspect(spec.id);
                    map.insert(spec.id.to_string(), state);
                }
            }
            let _ = tx.send(Msg::ScanDone(map));
        });
        self.job = Some(Job {
            kind: JobKind::Scan,
            title: "Проверяю состояние системы".into(),
            rx,
            started: Instant::now(),
        });
    }

    fn start_apply(&mut self, dry_run: bool) {
        let mut ids: Vec<String> = self.selected.iter().cloned().collect();
        ids.sort();
        self.start_apply_ids(ids, dry_run, None);
    }

    /// Apply an explicit set of tweaks. `label` is shown in the journal of the
    /// snapshot; single-tweak applies pass their own id.
    pub(crate) fn start_apply_ids(
        &mut self,
        ids: Vec<String>,
        dry_run: bool,
        label: Option<String>,
    ) {
        if self.job.is_some() {
            return;
        }
        if ids.is_empty() {
            self.toast = Some(("Ничего не выбрано".into(), Instant::now()));
            return;
        }
        let label = label.unwrap_or_else(|| {
            if dry_run {
                "Проверка (без изменений)".to_string()
            } else {
                format!("Профиль {}", self.profile.label_ru())
            }
        });
        let count = ids.len();
        let rp = self.restore_point;
        let (tx, rx) = channel();
        let thread_label = label.clone();
        std::thread::spawn(move || {
            let engine = TaktEngine::new();
            let (report, _path) = engine.apply_tweaks(&ids, &thread_label, rp, dry_run);
            let _ = tx.send(Msg::ApplyDone(report));
        });
        self.confirm = false;
        self.log.clear();
        self.log.push((format!("{label}: {count} операций"), false));
        self.job = Some(Job {
            kind: JobKind::Apply,
            title: if dry_run {
                "Проверяю изменения".into()
            } else {
                "Применяю изменения".into()
            },
            rx,
            started: Instant::now(),
        });
    }

    /// "Применить только это" from the expanded tweak row.
    pub(crate) fn apply_single(&mut self, tweak_id: &str) {
        self.start_apply_ids(
            vec![tweak_id.to_string()],
            false,
            Some(format!("Один твик: {tweak_id}")),
        );
    }

    pub(crate) fn start_rollback(&mut self, snapshot: Option<BackupSnapshot>) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result: std::result::Result<RollbackReport, takt_core::Error> = match snapshot {
                Some(snap) => Ok(takt_core::rollback_snapshot(&snap)),
                None => TaktEngine::new().rollback_latest(),
            };
            match result {
                Ok(report) => {
                    let _ = tx.send(Msg::RollbackDone(report));
                }
                Err(e) => {
                    let _ = tx.send(Msg::Failed(e.to_string()));
                }
            }
        });
        self.log.clear();
        self.log.push(("Откатываю изменения…".into(), false));
        self.job = Some(Job {
            kind: JobKind::Rollback,
            title: "Откатываю изменения".into(),
            rx,
            started: Instant::now(),
        });
    }

    pub fn reload_journal(&mut self) {
        let dir = self.engine.backup_dir.clone();
        self.journal = BackupSnapshot::list_snapshots(&dir)
            .into_iter()
            .filter_map(|p| BackupSnapshot::load_from_disk(&p).ok().map(|s| (p, s)))
            .collect();
    }

    fn poll_jobs(&mut self) {
        let Some(job) = &self.job else { return };
        let mut done = false;
        let mut msgs = Vec::new();
        while let Ok(msg) = job.rx.try_recv() {
            msgs.push(msg);
        }
        for msg in msgs {
            match msg {
                Msg::ScanDone(map) => {
                    self.states = map;
                    done = true;
                }
                Msg::ApplyDone(report) => {
                    let ok = report.succeeded_count();
                    let failed = report.failed_count();
                    for o in &report.outcomes {
                        self.log.push((
                            format!(
                                "{} — {}{}",
                                o.tweak_id,
                                if o.success { "ок" } else { "ошибка" },
                                if o.skipped {
                                    " (пропущено)"
                                } else {
                                    ""
                                }
                            ),
                            !o.success,
                        ));
                        if !o.success {
                            self.log.push((format!("    {}", o.message), true));
                        }
                    }
                    let text = if report.dry_run {
                        format!("Проверка: {ok} готово, {failed} требуют внимания")
                    } else {
                        format!("Применено: {ok}, ошибок: {failed}")
                    };
                    self.toast = Some((text, Instant::now()));
                    self.log.push((
                        format!("Готово. Применено {ok}, ошибок {failed}."),
                        failed > 0,
                    ));
                    if report.requires_reboot {
                        self.log.push(("Требуется перезагрузка.".into(), false));
                        if !report.dry_run {
                            self.reboot_pending = true;
                        }
                    }
                    self.reload_journal();
                    done = true;
                }
                Msg::RollbackDone(report) => {
                    let mut total = report.restored_registry_entries
                        + report.restored_services
                        + report.restored_tasks;
                    if report.restored_bcd {
                        total += 1;
                    }
                    if report.restored_power_scheme {
                        total += 1;
                    }
                    for e in &report.errors {
                        self.log.push((e.clone(), true));
                    }
                    let text = if report.errors.is_empty() {
                        format!("Откат завершён: восстановлено {total}")
                    } else {
                        format!(
                            "Откат с ошибками: {total} восстановлено, {} ошибок",
                            report.errors.len()
                        )
                    };
                    self.toast = Some((text.clone(), Instant::now()));
                    self.log.push((text, !report.errors.is_empty()));
                    self.reload_journal();
                    done = true;
                }
                Msg::Failed(err) => {
                    self.log.push((err.clone(), true));
                    self.toast = Some((err, Instant::now()));
                    done = true;
                }
            }
        }
        if done {
            let kind = self.job.as_ref().map(|j| j.kind);
            self.job = None;
            if matches!(kind, Some(JobKind::Apply) | Some(JobKind::Rollback)) {
                self.start_scan();
            }
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn job_title(&self) -> Option<&str> {
        self.job.as_ref().map(|j| j.title.as_str())
    }

    fn job_elapsed(&self) -> f32 {
        self.job
            .as_ref()
            .map(|j| j.started.elapsed().as_secs_f32())
            .unwrap_or(0.0)
    }

    pub(crate) fn toggle_booster(&mut self) {
        if self.booster_on {
            if let Some(mut b) = self.booster.take() {
                b.stop();
            }
            self.booster_on = false;
            self.booster_status = BoosterStatus::default();
        } else {
            let cfg = takt_core::BoosterConfig::default();
            self.booster = Some(GameBooster::start(cfg));
            self.booster_on = true;
        }
    }

    fn poll_booster(&mut self) {
        if let Some(b) = &self.booster {
            self.booster_status = b.status();
        }
    }

    // -----------------------------------------------------------------------
    // Chrome
    // -----------------------------------------------------------------------

    fn rail(&mut self, ui_root: &mut Ui) {
        egui::Panel::left("rail")
            .resizable(false)
            .exact_size(252.0)
            .frame(
                egui::Frame::new()
                    .fill(t::PANEL)
                    .stroke(Stroke::new(1.0, t::LINE_SOFT))
                    .inner_margin(Margin {
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(ui_root, |ui| {
                ui.painter().vline(
                    ui.max_rect().right(),
                    ui.max_rect().y_range(),
                    Stroke::new(1.0, t::LINE_SOFT),
                );
                // Brand
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
                w::tracked(
                    ui.painter(),
                    pos2(rect.left() + 22.0, rect.top() + 20.0),
                    "TAKT",
                    t::mono_bold(21.0),
                    t::TEXT,
                    5.0,
                );
                w::tracked(
                    ui.painter(),
                    pos2(rect.left() + 23.0, rect.top() + 47.0),
                    "СИСТЕМНЫЙ ТЮНИНГ",
                    t::mono(8.5),
                    t::TEXT_FAINT,
                    1.4,
                );
                let (r2, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                // version tag
                let tag = "v0.1";
                let tw = w::tracked_width(tag, 8.5, 1.0) + 12.0;
                let trect = egui::Rect::from_min_size(
                    pos2(r2.right() - tw - 18.0, r2.top() + 3.0),
                    vec2(tw, 16.0),
                );
                ui.painter()
                    .rect_filled(trect, CornerRadius::same(3), t::ROW);
                w::tracked(
                    ui.painter(),
                    pos2(trect.left() + 6.0, trect.top() + 4.0),
                    tag,
                    t::mono(8.5),
                    t::TEXT_FAINT,
                    1.0,
                );

                ui.add_space(6.0);
                let resp = self.nav_item(
                    ui,
                    "ОБЗОР",
                    "00",
                    self.view == View::Overview,
                    None,
                    "BRIEF",
                );
                if resp.clicked() {
                    self.search.clear();
                    self.view = View::Overview;
                    self.expanded = None;
                    self.confirm = false;
                }

                ui.add_space(14.0);
                w::caption(ui, "модули");
                ui.add_space(4.0);
                for module in ModuleId::ALL {
                    let counts = self.module_counts(module);
                    let active = self.view == View::Module(module);
                    let resp = self.nav_item(
                        ui,
                        module_short(module),
                        &format!("{:02}", module.number()),
                        active,
                        Some(counts),
                        "",
                    );
                    if resp.clicked() {
                        self.search.clear();
                        self.view = View::Module(module);
                        self.expanded = None;
                        self.confirm = false;
                    }
                }

                ui.add_space(14.0);
                w::caption(ui, "служебное");
                ui.add_space(4.0);
                let jcount = self.journal.len();
                let resp = self.nav_item(
                    ui,
                    "Журнал изменений",
                    "LOG",
                    self.view == View::Journal,
                    None,
                    if jcount > 0 { "записи" } else { "" },
                );
                if resp.clicked() {
                    self.reload_journal();
                    self.search.clear();
                    self.view = View::Journal;
                }
                let resp = self.nav_item(ui, "О программе", "ABT", self.about_open, None, "");
                if resp.clicked() {
                    self.about_open = !self.about_open;
                }

                // Bottom: elevation badge
                let avail = ui.available_height();
                if avail > 100.0 {
                    ui.add_space(avail - 96.0);
                }
                w::hairline(ui);
                ui.add_space(10.0);
                let elev = self.engine.elevation;
                let (accent, label, detail) = if elev.is_admin {
                    (t::OK, "АДМИНИСТРАТОР", "полный доступ к системе")
                } else {
                    (t::WARN, "БЕЗ ПРАВ", "запустите от администратора")
                };
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
                ui.painter()
                    .circle_filled(pos2(rect.left() + 22.0, rect.top() + 8.0), 3.0, accent);
                w::tracked(
                    ui.painter(),
                    pos2(rect.left() + 32.0, rect.top() + 3.0),
                    label,
                    t::mono(9.0),
                    accent,
                    1.3,
                );
                ui.painter().text(
                    pos2(rect.left() + 22.0, rect.top() + 18.0),
                    Align2::LEFT_TOP,
                    detail,
                    t::body(10.5),
                    t::TEXT_FAINT,
                );
                if !elev.is_admin {
                    ui.add_space(2.0);
                    if w::button(ui, "Запустить от админа", w::ButtonKind::Ghost, true).clicked()
                    {
                        relaunch_elevated();
                    }
                    ui.add_space(14.0);
                }
            });
    }

    fn nav_item(
        &self,
        ui: &mut Ui,
        label: &str,
        code: &str,
        active: bool,
        counts: Option<(usize, usize)>,
        tag: &str,
    ) -> Response {
        let h = 29.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hovered = resp.hovered();
        let bg = if active {
            t::ROW_ACTIVE
        } else if hovered {
            t::ROW_HOVER
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(0), bg);
        if active {
            painter.rect_filled(
                egui::Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())),
                CornerRadius::same(0),
                t::ACCENT,
            );
        }
        let code_color = if active { t::ACCENT } else { t::TEXT_FAINT };
        painter.text(
            pos2(rect.left() + 20.0, rect.center().y),
            Align2::LEFT_CENTER,
            code,
            t::mono(9.0),
            code_color,
        );
        let text_color = if active {
            t::TEXT
        } else if hovered {
            t::TEXT
        } else {
            t::TEXT_DIM
        };
        painter.text(
            pos2(rect.left() + 54.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            t::semi(12.0),
            text_color,
        );
        if let Some((applied, total)) = counts {
            let s = format!("{applied}/{total}");
            let color = if applied == total && total > 0 {
                t::OK
            } else {
                t::TEXT_FAINT
            };
            painter.text(
                pos2(rect.right() - 18.0, rect.center().y),
                Align2::RIGHT_CENTER,
                s,
                t::mono(9.0),
                color,
            );
        } else if !tag.is_empty() {
            painter.text(
                pos2(rect.right() - 18.0, rect.center().y),
                Align2::RIGHT_CENTER,
                tag,
                t::mono(8.0),
                t::TEXT_FAINT,
            );
        }
        resp
    }

    fn top_bar(&mut self, ui_root: &mut Ui) {
        egui::Panel::top("top")
            .exact_size(64.0)
            .frame(
                egui::Frame::new()
                    .fill(t::BG)
                    .inner_margin(Margin::symmetric(26, 0)),
            )
            .show(ui_root, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().bottom(),
                    Stroke::new(1.0, t::LINE_SOFT),
                );
                ui.horizontal_centered(|ui| {
                    let (breadcrumb, sub) = match self.view {
                        View::Overview => ("Обзор системы".to_string(), "СОСТОЯНИЕ"),
                        View::Module(id) => (format!("Модуль {:02}", id.number()), "РАЗДЕЛ"),
                        View::Journal => ("Журнал изменений".to_string(), "ИСТОРИЯ"),
                        View::Search => (format!("Поиск: {}", self.search.trim()), "РЕЗУЛЬТАТЫ"),
                    };
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        w::tracked(
                            ui.painter(),
                            pos2(ui.cursor().left(), ui.cursor().top()),
                            sub,
                            t::mono(8.5),
                            t::TEXT_FAINT,
                            1.6,
                        );
                        ui.add_space(12.0);
                        ui.label(RichText::new(breadcrumb).font(t::semi(14.0)).color(t::TEXT));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let hw = self.engine.hardware.clone();
                        machine_chip(ui, &hw);
                        ui.add_space(10.0);
                        self.search_box(ui);
                        ui.add_space(10.0);
                        if w::button(ui, "?", w::ButtonKind::Quiet, true)
                            .on_hover_text("О программе")
                            .clicked()
                        {
                            self.about_open = true;
                        }
                        if self.busy() {
                            ui.add_space(6.0);
                            w::spinner(ui, self.time);
                            if let Some(title) = self.job_title().map(|s| s.to_string()) {
                                ui.label(
                                    RichText::new(title).font(t::body(11.5)).color(t::TEXT_DIM),
                                );
                            }
                            ui.add_space(6.0);
                        }
                    });
                });
            });
    }

    /// Compact search field with a focus shortcut (Ctrl+F).
    fn search_box(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new()
            .fill(t::ROW)
            .stroke(Stroke::new(1.0, t::LINE_SOFT))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(9, 5));
        let mut changed = false;
        let resp = frame
            .show(ui, |ui| {
                let edit = egui::TextEdit::singleline(&mut self.search)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new("Поиск твика").font(t::body(11.0)))
                    .font(t::body(11.5))
                    .text_color(t::TEXT)
                    .desired_width(158.0)
                    .align(Align2::CENTER_CENTER);
                let resp = ui.add(edit);
                changed = resp.changed();
                if self.search_focus {
                    resp.request_focus();
                    self.search_focus = false;
                }
                if !self.search.is_empty()
                    && ui
                        .add(egui::Label::new(
                            RichText::new("✕").font(t::body(10.5)).color(t::TEXT_FAINT),
                        ))
                        .on_hover_text("Сбросить")
                        .clicked()
                {
                    self.search.clear();
                    changed = true;
                }
                resp
            })
            .inner;
        let _ = resp;
        if changed {
            self.search_changed();
            if self.search.trim().len() > 2 {
                self.settings.remember_search(&self.search);
            }
        }
    }

    fn dock(&mut self, ui_root: &mut Ui) {
        let height = if self.confirm { 92.0 } else { 66.0 };
        egui::Panel::bottom("dock")
            .exact_size(height)
            .frame(
                egui::Frame::new()
                    .fill(t::PANEL_HI)
                    .inner_margin(Margin::symmetric(26, 0)),
            )
            .show(ui_root, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().top(),
                    Stroke::new(1.0, t::LINE),
                );
                let busy = self.busy();
                if self.confirm {
                    ui.add_space(14.0);
                    let n = self.selected.len();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Применить {n} изменений?"))
                                .font(t::semi(14.0))
                                .color(t::TEXT),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(if self.restore_point {
                                "Будет создана точка восстановления и бэкап реестра, служб и задач."
                            } else {
                                "Точка восстановления отключена — откат будет только по бэкапу параметров."
                            })
                            .font(t::body(11.5))
                            .color(t::TEXT_DIM),
                        );
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if w::button(ui, "Отмена", w::ButtonKind::Quiet, true).clicked() {
                            self.confirm = false;
                        }
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if w::button(ui, "Применить изменения", w::ButtonKind::Primary, true)
                                .clicked()
                            {
                                self.start_apply(false);
                            }
                            ui.add_space(8.0);
                            self.restore_point_toggle(ui);
                        });
                    });
                } else {
                    ui.add_space(16.0);
                    ui.horizontal_centered(|ui| {
                        self.profile_switch(ui);
                        ui.add_space(18.0);
                        let n = self.selected.len();
                        let total = self.all_specs().len();
                        let reboot = self
                            .selected
                            .iter()
                            .filter_map(|id| self.spec(id))
                            .any(|s| s.requires_reboot);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("Выбрано {n} из {total}"))
                                    .font(t::mono(10.0))
                                    .color(t::TEXT_DIM),
                            );
                            ui.add_space(2.0);
                            let hint = if reboot {
                                "потребуется перезагрузка"
                            } else {
                                "перезагрузка не нужна"
                            };
                            ui.label(
                                RichText::new(hint).font(t::body(10.5)).color(t::TEXT_FAINT),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let can_apply = !busy && !self.selected.is_empty();
                            if w::button(ui, "Применить", w::ButtonKind::Primary, can_apply)
                                .clicked()
                            {
                                self.confirm = true;
                            }
                            ui.add_space(8.0);
                            if w::button(ui, "Проверка", w::ButtonKind::Ghost, !busy)
                                .clicked()
                            {
                                self.start_apply(true);
                            }
                            ui.add_space(8.0);
                            let has_backup = !self.journal.is_empty();
                            if w::button(ui, "Откатить всё", w::ButtonKind::Danger, has_backup && !busy)
                                .clicked()
                            {
                                self.start_rollback(None);
                            }
                            if self.reboot_pending && !busy {
                                ui.add_space(8.0);
                                if w::button(ui, "Перезагрузить ПК", w::ButtonKind::Primary, true)
                                    .clicked()
                                {
                                    reboot_now();
                                }
                            }
                            if busy {
                                ui.add_space(12.0);
                                w::spinner(ui, self.time);
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("{:.1} с", self.job_elapsed()))
                                        .font(t::mono(10.0))
                                        .color(t::TEXT_FAINT),
                                );
                            }
                        });
                    });
                }
                if busy {
                    // indeterminate hairline along the very top edge of the dock
                    let frac = (self.time * 0.7).fract() as f32;
                    let r = ui.max_rect();
                    let x0 = r.left() + r.width() * frac * 0.8;
                    ui.painter().hline(
                        egui::Rangef::new(x0, (x0 + r.width() * 0.18).min(r.right())),
                        r.top() + 0.5,
                        Stroke::new(1.5, t::ACCENT),
                    );
                }
            });
    }

    fn restore_point_toggle(&mut self, ui: &mut Ui) {
        let mut on = self.restore_point;
        if w::toggle(ui, &mut on).changed() {
            self.set_restore_point(on);
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new("точка восстановления")
                .font(t::body(10.5))
                .color(t::TEXT_DIM),
        );
    }

    fn profile_switch(&mut self, ui: &mut Ui) {
        let tiers = [Tier::Base, Tier::Aggressive, Tier::Extreme];
        let mut clicked: Option<Tier> = None;
        ui.horizontal(|ui| {
            for tier in tiers {
                let active = self.profile == tier;
                let label = match tier {
                    Tier::Base => "БАЗОВЫЙ",
                    Tier::Aggressive => "АГРЕССИВНЫЙ",
                    Tier::Extreme => "ЭКСТРИМ",
                };
                let tw = w::tracked_width(label, 9.0, 1.3) + 30.0;
                let (rect, resp) = ui.allocate_exact_size(vec2(tw, 30.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    clicked = Some(tier);
                }
                if resp.hovered() && !active {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, t::LINE),
                        StrokeKind::Inside,
                    );
                }
                let painter = ui.painter();
                if active {
                    painter.rect_filled(rect, CornerRadius::same(4), t::ACCENT_WASH);
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0, t::alpha(t::ACCENT, 0.65)),
                        StrokeKind::Inside,
                    );
                }
                let color = if active {
                    t::ACCENT
                } else if resp.hovered() {
                    t::TEXT
                } else {
                    t::TEXT_FAINT
                };
                w::tracked(
                    painter,
                    pos2(rect.left() + 15.0, rect.center().y - 4.5),
                    label,
                    t::mono(9.0),
                    color,
                    1.3,
                );
            }
        });
        if let Some(tier) = clicked {
            self.apply_profile(tier);
        }
    }

    fn log_panel(&mut self, ui_root: &mut Ui) {
        if self.log.is_empty() {
            return;
        }
        egui::Panel::bottom("log")
            .exact_size(118.0)
            .frame(egui::Frame::new().fill(t::BG).inner_margin(Margin {
                left: 26,
                right: 20,
                top: 10,
                bottom: 8,
            }))
            .show(ui_root, |ui| {
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().top(),
                    Stroke::new(1.0, t::LINE_SOFT),
                );
                ui.horizontal(|ui| {
                    w::caption(ui, "журнал операций");
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if w::button(ui, "Очистить", w::ButtonKind::Quiet, true).clicked() {
                            self.log.clear();
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for (line, err) in &self.log {
                            ui.label(RichText::new(line).font(t::mono(10.0)).color(if *err {
                                t::DANGER
                            } else {
                                t::TEXT_DIM
                            }));
                        }
                    });
            });
    }

    #[allow(deprecated)]
    fn toast(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = &self.toast else {
            return;
        };
        let age = at.elapsed().as_secs_f32();
        if age > 6.0 {
            self.toast = None;
            return;
        }
        let fade = if age > 5.0 { 1.0 - (age - 5.0) } else { 1.0 };
        egui::Area::new(egui::Id::new("toast"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-26.0, -84.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(t::alpha(t::PANEL_HI, fade))
                    .stroke(Stroke::new(1.0, t::alpha(t::LINE, fade)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(text.clone())
                                .font(t::body(11.5))
                                .color(t::alpha(t::TEXT, fade)),
                        );
                    });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
}

fn module_short(id: ModuleId) -> &'static str {
    match id {
        ModuleId::KernelAndBcd => "Ядро и BCD",
        ModuleId::InterruptsAndMsi => "Прерывания",
        ModuleId::AutostartAndServices => "Автозагрузка",
        ModuleId::NvidiaDriver => "NVIDIA",
        ModuleId::MemoryAndPower => "Память и питание",
        ModuleId::NetworkStack => "Сеть",
        ModuleId::GameBooster => "Game Booster",
        ModuleId::EtwAutologger => "ETW",
        ModuleId::NtfsAndNvme => "NTFS и NVMe",
        ModuleId::UsbAndInput => "USB и ввод",
        ModuleId::AudioStack => "Аудио",
        ModuleId::DesktopAndDwm => "Оболочка",
        ModuleId::DefenderExclusions => "Defender",
    }
}

fn machine_chip(ui: &mut Ui, hw: &takt_core::hardware::HardwareProfile) {
    let cpu = short_cpu(&hw.cpu_name);
    let gpu = short_gpu(&hw.gpu_name);
    let mem = if hw.ram_total_mb > 0 {
        format!("{:.0} ГБ", hw.ram_total_mb as f64 / 1024.0)
    } else {
        "—".into()
    };
    let parts = [cpu, gpu, mem];
    let mut widths = Vec::new();
    for p in &parts {
        widths.push(
            ui.painter()
                .layout_no_wrap(p.clone(), t::mono(9.5), t::TEXT_DIM)
                .size()
                .x,
        );
    }
    let total: f32 = widths.iter().sum::<f32>() + 2.0 * 18.0 + 22.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 26.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(5), t::ROW);
    painter.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, t::LINE_SOFT),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 11.0;
    for (i, part) in parts.iter().enumerate() {
        painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            part,
            t::mono(9.5),
            t::TEXT_DIM,
        );
        x += widths[i] + 9.0;
        if i < parts.len() - 1 {
            painter.circle_filled(pos2(x, rect.center().y), 1.0, t::TEXT_FAINT);
            x += 9.0;
        }
    }
}

fn short_cpu(name: &str) -> String {
    let mut s = name
        .replace("AMD ", "")
        .replace("(R)", "")
        .replace("(TM)", "");
    if let Some(idx) = s.find("-Core Processor") {
        let mut cut = idx;
        while cut > 0 && s.as_bytes()[cut - 1].is_ascii_digit() {
            cut -= 1;
        }
        let tail = s[idx + "-Core Processor".len()..].to_string();
        s = format!("{}{}", &s[..cut], tail);
    }
    s = s.replace("Core Processor", "");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short_gpu(name: &str) -> String {
    name.replace("NVIDIA ", "")
        .replace("GeForce ", "")
        .replace("AMD ", "")
        .replace("Radeon ", "")
        .replace("Laptop GPU", "")
        .trim()
        .to_string()
}

/// One item per line; blanks and `#` comments dropped, names lowercased so they
/// compare directly against process names.
fn parse_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.to_ascii_lowercase())
        .collect()
}

pub(crate) fn relaunch_elevated() {
    if let Ok(exe) = std::env::current_exe() {
        let exe = exe.display().to_string().replace('\'', "''");
        let _ = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("Start-Process -FilePath '{exe}' -Verb RunAs"),
            ])
            .spawn();
        std::process::exit(0);
    }
}

pub(crate) fn reboot_now() {
    let _ = std::process::Command::new("shutdown.exe")
        .args([
            "/r",
            "/t",
            "3",
            "/c",
            "TAKT: перезагрузка для применения твиков",
        ])
        .spawn();
}

impl eframe::App for TaktApp {
    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.time = ctx.input(|i| i.time);
        self.poll_jobs();
        self.poll_booster();
        if self.job.is_some() || self.booster_on {
            ctx.request_repaint_after(std::time::Duration::from_millis(90));
        }
        if self.toast.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // Global shortcuts: Ctrl+F search, Esc dismisses overlays.
        let (ctrl_f, esc) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if ctrl_f {
            self.search_focus = true;
            self.view = View::Search;
        }
        if esc {
            if self.about_open {
                self.about_open = false;
            } else if self.booster_window {
                self.booster_window = false;
            } else if self.confirm {
                self.confirm = false;
            } else if !self.search.is_empty() {
                self.search.clear();
                self.search_changed();
            } else if self.view == View::Search {
                self.view = View::Overview;
            }
        }

        self.rail(root);
        self.dock(root);
        self.log_panel(root);
        self.top_bar(root);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t::BG).inner_margin(Margin {
                left: 26,
                right: 26,
                top: 18,
                bottom: 12,
            }))
            .show(root, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.view {
                        View::Overview => self.view_overview(ui),
                        View::Module(id) => self.view_module(ui, id),
                        View::Journal => self.view_journal(ui),
                        View::Search => self.view_search(ui),
                    });
            });

        self.about_window(&ctx);
        self.booster_window(&ctx);
        self.toast(&ctx);
    }
}

impl TaktApp {
    pub(crate) fn rescan(&mut self) {
        self.start_scan();
    }

    /// Debug/screenshot entry points: open a specific screen and state.
    pub(crate) fn apply_start_args(
        &mut self,
        view: Option<View>,
        expand_first: bool,
        confirm: bool,
    ) {
        if let Some(view) = view {
            self.view = view;
        }
        if expand_first {
            if let View::Module(id) = self.view {
                if let Some(module) = self.modules.iter().find(|m| m.id == id) {
                    if let Some(first) = module.tweaks.first() {
                        self.expanded = Some(first.id.to_string());
                    }
                }
            }
        }
        if confirm && !self.selected.is_empty() {
            self.confirm = true;
        }
    }
}
