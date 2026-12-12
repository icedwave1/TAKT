//! Screens: overview, module detail, journal.

use egui::{pos2, vec2, Align, Align2, CornerRadius, Margin, RichText, Sense, Stroke, Ui};

use takt_core::types::{ModuleId, Tier, TweakSpec, TweakState};

use crate::app::TaktApp;
use crate::theme as t;
use crate::widgets as w;

/// Width of the right-hand control column on a tweak row.
const ROW_SIDE: f32 = 196.0;

impl TaktApp {
    // -----------------------------------------------------------------------
    // Overview
    // -----------------------------------------------------------------------

    pub(crate) fn view_overview(&mut self, ui: &mut Ui) {
        let (applied, total) = self.total_counts();
        let frac = if total > 0 {
            applied as f32 / total as f32
        } else {
            0.0
        };

        // ---- headline metric ---------------------------------------------
        egui::Frame::new()
            .fill(t::PANEL_HI)
            .stroke(Stroke::new(1.0, t::LINE_SOFT))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("СОСТОЯНИЕ ТВИКОВ")
                                .font(t::mono_bold(9.0))
                                .color(t::TEXT_FAINT),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{applied}"))
                                    .font(t::mono_bold(34.0))
                                    .color(if applied > 0 { t::ACCENT } else { t::TEXT }),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("/ {total}"))
                                    .font(t::mono(15.0))
                                    .color(t::TEXT_FAINT),
                            );
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(verdict(frac))
                                    .font(t::body(11.5))
                                    .color(t::TEXT_DIM),
                            );
                        });
                        ui.add_space(10.0);
                        ui.set_width(ui.available_width().min(360.0));
                        w::progress(ui, frac, t::ACCENT, 4.0);
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        tier_counts(ui, self);
                    });
                });
            });

        ui.add_space(14.0);

        // ---- two columns -------------------------------------------------
        let full = ui.available_width();
        let gap = 14.0;
        let col = ((full - gap) * 0.5).floor();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(col, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                ui.set_width(col);
                self.hardware_card(ui);
                ui.add_space(14.0);
                self.booster_card(ui);
            });
            ui.add_space(gap);
            ui.allocate_ui_with_layout(vec2(col, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                ui.set_width(col);
                self.readiness_card(ui);
                ui.add_space(14.0);
                self.module_progress(ui);
            });
        });
    }

    fn hardware_card(&mut self, ui: &mut Ui) {
        let hw = self.engine.hardware.clone();
        w::card(ui, |ui| {
            card_head(ui, "ЖЕЛЕЗО");
            ui.add_space(10.0);
            field(
                ui,
                &format!("ПРОЦЕССОР · {}", hw.cpu_vendor_kind.label_ru()),
            );
            ui.label(
                RichText::new(hw.cpu_class())
                    .font(t::semi(13.0))
                    .color(t::TEXT),
            );
            ui.add_space(8.0);
            w::leader(ui, "архитектура", &hw.cpu.architecture_ru(), t::TEXT_DIM);
            w::leader(
                ui,
                "ядра / потоки",
                &hw.cpu.cores_text_ru(&hw.topology),
                t::TEXT_DIM,
            );
            for (label, value) in hw.cpu.topology_lines(&hw.topology) {
                w::leader(ui, label, &value, t::TEXT_DIM);
            }
            if hw.cpu.keep_game_mode() {
                w::leader(ui, "game mode", "обязателен (не трогаем)", t::OK);
            }
            ui.add_space(12.0);
            field(ui, "ВИДЕОКАРТА");
            ui.label(
                RichText::new(clean_gpu(&hw.gpu_name))
                    .font(t::semi(13.0))
                    .color(t::TEXT),
            );
            ui.add_space(8.0);
            w::leader(
                ui,
                "драйвер",
                hw.nvidia_driver_version.as_deref().unwrap_or("—"),
                t::TEXT_DIM,
            );
            w::leader(
                ui,
                "NVAPI-класс",
                if hw.nvidia_class_subkey.is_some() {
                    "найден"
                } else {
                    "не найден"
                },
                if hw.nvidia_class_subkey.is_some() {
                    t::OK
                } else {
                    t::TEXT_FAINT
                },
            );
            ui.add_space(12.0);
            field(ui, "ПАМЯТЬ И ОС");
            w::leader(
                ui,
                "ОЗУ",
                &format!("{:.1} ГБ", hw.ram_total_mb as f64 / 1024.0),
                t::TEXT_DIM,
            );
            w::leader(
                ui,
                "Windows",
                &format!("{} · build {}", hw.os_display_version, hw.os_build),
                t::TEXT_DIM,
            );
            w::leader(
                ui,
                "Windows 11",
                if hw.is_win11 { "да" } else { "нет" },
                if hw.is_win11 { t::OK } else { t::WARN },
            );
        });
    }

    fn readiness_card(&mut self, ui: &mut Ui) {
        let elev = self.engine.elevation;
        let backups = self.journal.len();
        w::card(ui, |ui| {
            card_head(ui, "ГОТОВНОСТЬ");
            ui.add_space(10.0);
            let (label, color, detail) = if elev.is_admin {
                ("ПРАВА АДМИНИСТРАТОРА", t::OK, "защищённые ключи доступны")
            } else {
                (
                    "БЕЗ ПРАВ АДМИНИСТРАТОРА",
                    t::WARN,
                    "изменения будут отклонены системой",
                )
            };
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            ui.painter()
                .circle_filled(pos2(rect.left() + 4.0, rect.top() + 9.0), 3.0, color);
            w::tracked(
                ui.painter(),
                pos2(rect.left() + 14.0, rect.top() + 4.0),
                label,
                t::mono(9.0),
                color,
                1.2,
            );
            ui.painter().text(
                pos2(rect.left() + 4.0, rect.top() + 18.0),
                Align2::LEFT_TOP,
                detail,
                t::body(10.5),
                t::TEXT_FAINT,
            );
            ui.add_space(4.0);
            w::leader(
                ui,
                "точка восстановления",
                if self.restore_point {
                    "вкл"
                } else {
                    "выкл"
                },
                if self.restore_point {
                    t::OK
                } else {
                    t::TEXT_FAINT
                },
            );
            w::leader(
                ui,
                "бэкапов в журнале",
                &backups.to_string(),
                if backups > 0 {
                    t::TEXT_DIM
                } else {
                    t::TEXT_FAINT
                },
            );
            ui.add_space(12.0);
            w::hairline(ui);
            ui.add_space(10.0);
            field(ui, "ПРОФИЛЬ");
            ui.label(
                RichText::new(self.profile.label_ru())
                    .font(t::semi(13.0))
                    .color(t::ACCENT),
            );
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    RichText::new(self.profile_blurb())
                        .font(t::body(10.5))
                        .color(t::TEXT_FAINT),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if w::button(
                    ui,
                    "Проверить состояние",
                    w::ButtonKind::Quiet,
                    !self.busy(),
                )
                .clicked()
                {
                    self.rescan();
                }
                if !elev.is_admin {
                    ui.add_space(4.0);
                    if w::button(ui, "Запустить от админа", w::ButtonKind::Ghost, true).clicked()
                    {
                        crate::app::relaunch_elevated();
                    }
                }
            });
        });
    }

    fn booster_card(&mut self, ui: &mut Ui) {
        w::card(ui, |ui| {
            card_head(ui, "GAME BOOSTER · РАНТАЙМ");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let mut on = self.booster_on;
                if w::toggle(ui, &mut on).changed() {
                    self.toggle_booster();
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(if self.booster_on {
                            "АКТИВЕН"
                        } else {
                            "ВЫКЛЮЧЕН"
                        })
                        .font(t::mono(9.0))
                        .color(if self.booster_on {
                            t::OK
                        } else {
                            t::TEXT_FAINT
                        }),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(if self.booster_on {
                            "следит за играми и держит таймер 0.5 мс"
                        } else {
                            "включайте на время игровой сессии"
                        })
                        .font(t::body(10.5))
                        .color(t::TEXT_FAINT),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if w::button(ui, "Настройки", w::ButtonKind::Quiet, true).clicked() {
                        self.open_booster_editor();
                    }
                    ui.add_space(4.0);
                    if w::button(ui, "Сбросить standby", w::ButtonKind::Quiet, true).clicked()
                    {
                        let _ = takt_core::purge_standby_list();
                    }
                });
            });
            ui.add_space(6.0);
            w::leader(
                ui,
                "следит за играми",
                &self.booster_cfg.watched_games.len().to_string(),
                t::TEXT_DIM,
            );
            w::leader(
                ui,
                "порог standby",
                &format!("{}%", self.booster_cfg.purge_below_free_pct),
                t::TEXT_DIM,
            );
            ui.add_space(8.0);
            let st = self.booster_status.clone();
            w::leader(
                ui,
                "свободная ОЗУ",
                &format!("{}%", st.free_ram_pct),
                if st.free_ram_pct < 20 {
                    t::WARN
                } else {
                    t::TEXT_DIM
                },
            );
            w::leader(
                ui,
                "активная игра",
                st.active_game.as_deref().unwrap_or("—"),
                if st.active_game.is_some() {
                    t::ACCENT
                } else {
                    t::TEXT_FAINT
                },
            );
            w::leader(
                ui,
                "таймер 0.5 мс",
                if st.timer_05ms_active {
                    "держится"
                } else {
                    "нет"
                },
                if st.timer_05ms_active {
                    t::OK
                } else {
                    t::TEXT_FAINT
                },
            );
            w::leader(
                ui,
                "purge standby",
                &st.standby_purges.to_string(),
                t::TEXT_DIM,
            );
        });
    }

    fn module_progress(&mut self, ui: &mut Ui) {
        w::card(ui, |ui| {
            card_head(ui, "ПРОГРЕСС ПО МОДУЛЯМ");
            ui.add_space(6.0);
            let mut open: Option<ModuleId> = None;
            for module in ModuleId::ALL {
                let (applied, total) = self.module_counts(module);
                if total == 0 {
                    continue;
                }
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    open = Some(module);
                }
                let painter = ui.painter();
                if resp.hovered() {
                    painter.rect_filled(rect, CornerRadius::same(3), t::ROW_HOVER);
                }
                painter.text(
                    pos2(rect.left() + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("{:02}", module.number()),
                    t::mono(8.5),
                    t::TEXT_FAINT,
                );
                painter.text(
                    pos2(rect.left() + 32.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    short_title(module),
                    t::body(11.5),
                    t::TEXT_DIM,
                );
                let bar_w = 70.0;
                let bar = egui::Rect::from_min_size(
                    pos2(rect.right() - bar_w - 52.0, rect.center().y - 1.5),
                    vec2(bar_w, 3.0),
                );
                painter.rect_filled(bar, CornerRadius::same(2), t::alpha(t::TEXT, 0.07));
                let f = applied as f32 / total as f32;
                if f > 0.0 {
                    let mut fbar = bar;
                    fbar.set_width(bar.width() * f);
                    painter.rect_filled(
                        fbar,
                        CornerRadius::same(2),
                        if applied == total { t::OK } else { t::ACCENT },
                    );
                }
                painter.text(
                    pos2(rect.right() - 6.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{applied}/{total}"),
                    t::mono(9.0),
                    t::TEXT_FAINT,
                );
            }
            if let Some(module) = open {
                self.view = crate::app::View::Module(module);
            }
        });
    }

    // -----------------------------------------------------------------------
    // Module
    // -----------------------------------------------------------------------

    pub(crate) fn view_module(&mut self, ui: &mut Ui, id: ModuleId) {
        let Some(info) = self.modules.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        let (applied, total) = self.module_counts(id);

        // Header: captions and title start after the oversized watermark number.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        let painter = ui.painter();
        painter.text(
            pos2(rect.left() - 4.0, rect.top() - 20.0),
            Align2::LEFT_TOP,
            format!("{:02}", id.number()),
            t::mono_bold(96.0),
            t::alpha(t::TEXT, 0.06),
        );
        let text_x = rect.left() + 116.0;
        painter.text(
            pos2(text_x, rect.top() + 6.0),
            Align2::LEFT_TOP,
            format!("МОДУЛЬ {:02}", id.number()),
            t::mono(9.0),
            t::TEXT_FAINT,
        );
        painter.text(
            pos2(text_x, rect.top() + 24.0),
            Align2::LEFT_TOP,
            id.title_ru(),
            t::semi(19.0),
            t::TEXT,
        );
        painter.text(
            pos2(text_x, rect.top() + 54.0),
            Align2::LEFT_TOP,
            format!("{applied} из {total} применено"),
            t::mono(10.0),
            if applied == total && total > 0 {
                t::OK
            } else {
                t::TEXT_FAINT
            },
        );

        ui.horizontal(|ui| {
            if w::button(ui, "Выбрать всё", w::ButtonKind::Ghost, !self.busy()).clicked()
            {
                self.select_module(id, true);
            }
            if w::button(ui, "Снять всё", w::ButtonKind::Quiet, !self.busy()).clicked() {
                self.select_module(id, false);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if w::button(
                    ui,
                    "Проверить состояние",
                    w::ButtonKind::Quiet,
                    !self.busy(),
                )
                .clicked()
                {
                    self.rescan();
                }
            });
        });
        ui.add_space(10.0);

        if info.tweaks.is_empty() {
            empty_state(
                ui,
                "Рантайм-модуль",
                "Этот модуль не меняет реестр: он работает демоном во время игры. \
                 Включается на экране обзора.",
            );
            return;
        }

        for spec in info.tweaks.clone() {
            self.tweak_row(ui, &spec);
            ui.add_space(6.0);
        }
        ui.add_space(8.0);
    }

    fn tweak_row(&mut self, ui: &mut Ui, spec: &TweakSpec) {
        let id = spec.id.to_string();
        let state = self.state_of(&id);
        let selected = self.selected.contains(&id);
        let expanded = self.expanded.as_deref() == Some(spec.id);
        let busy = self.busy();
        let mut toggle_to: Option<bool> = None;
        let mut expand_toggle = false;

        egui::Frame::new()
            .fill(if expanded { t::ROW_HOVER } else { t::ROW })
            .stroke(Stroke::new(1.0, t::LINE_SOFT))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(16, 13))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let side = ROW_SIDE;
                    let left_w = (ui.available_width() - side).max(160.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 0.0),
                        egui::Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            ui.horizontal(|ui| {
                                w::state_dot(ui, state);
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(spec.name).font(t::semi(13.0)).color(t::TEXT),
                                    )
                                    .wrap(),
                                );
                            });
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(spec.description)
                                        .font(t::body(11.5))
                                        .color(t::TEXT_DIM),
                                )
                                .wrap(),
                            );
                            ui.add_space(6.0);
                            if w::expander(ui, expanded).clicked() {
                                expand_toggle = true;
                            }
                            if expanded {
                                ui.add_space(8.0);
                                self.tweak_detail(ui, spec, state);
                            }
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                        ui.set_width(side);
                        let mut on = selected;
                        if busy {
                            w::toggle_disabled(ui, on);
                        } else {
                            let r = w::toggle(ui, &mut on);
                            if r.changed() {
                                toggle_to = Some(on);
                            }
                            r.on_hover_text(if on {
                                "Убрать из применения"
                            } else {
                                "Добавить к применению"
                            });
                        }
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                w::tier_pill(ui, spec.tier);
                            });
                            ui.add_space(5.0);
                            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                if spec.requires_reboot {
                                    w::chip(ui, "REBOOT", t::TEXT_FAINT);
                                }
                                if spec.requires_trusted_installer {
                                    ui.add_space(4.0);
                                    w::chip(ui, "TI", t::WARN);
                                }
                            });
                            ui.add_space(5.0);
                            ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                                ui.label(
                                    RichText::new(w::state_label(state))
                                        .font(t::mono(8.0))
                                        .color(t::alpha(w::state_color(state), 0.9)),
                                );
                            });
                        });
                    });
                });
            });

        if let Some(on) = toggle_to {
            if on {
                self.selected.insert(id.clone());
            } else {
                self.selected.remove(&id);
            }
            self.confirm = false;
        }
        if expand_toggle {
            self.expanded = if expanded { None } else { Some(id.clone()) };
        }
    }

    fn tweak_detail(&mut self, ui: &mut Ui, spec: &TweakSpec, state: TweakState) {
        ui.add_space(2.0);
        egui::Frame::new()
            .fill(t::alpha(t::BG, 0.5))
            .stroke(Stroke::new(1.0, t::LINE_SOFT))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                w::leader(ui, "id", spec.id, t::TEXT_DIM);
                w::leader(
                    ui,
                    "состояние",
                    w::state_label(state),
                    w::state_color(state),
                );
                if let Some(warning) = spec.warning {
                    ui.add_space(6.0);
                    let color = t::WARN;
                    let mut job = ui.painter().layout(
                        warning.to_string(),
                        t::body(11.0),
                        color,
                        ui.available_width() - 18.0,
                    );
                    let jh = job.size().y;
                    let (rect, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), jh + 2.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(
                        egui::Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())),
                        CornerRadius::same(1),
                        color,
                    );
                    job = ui.painter().layout(
                        job.text().to_string(),
                        t::body(11.0),
                        color,
                        ui.available_width() - 18.0,
                    );
                    painter.galley(pos2(rect.left() + 10.0, rect.top()), job, color);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let enabled = !self.busy();
                    if w::button(ui, "Применить только это", w::ButtonKind::Ghost, enabled)
                        .on_hover_text("Один твик в отдельной транзакции с бэкапом")
                        .clicked()
                    {
                        self.apply_single(spec.id);
                    }
                    ui.add_space(6.0);
                    if w::button(ui, "Скопировать id", w::ButtonKind::Quiet, true).clicked()
                    {
                        ui.ctx().copy_text(spec.id.to_string());
                    }
                });
            });
    }

    // -----------------------------------------------------------------------
    // Journal
    // -----------------------------------------------------------------------

    pub(crate) fn view_journal(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Журнал").font(t::semi(21.0)).color(t::TEXT));
                ui.add_space(3.0);
                ui.label(
                    RichText::new("каждое изменение сохранено с точным откатом")
                        .font(t::body(11.5))
                        .color(t::TEXT_FAINT),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if w::button(ui, "Обновить", w::ButtonKind::Quiet, true).clicked() {
                    self.reload_journal();
                }
            });
        });
        ui.add_space(16.0);

        if self.journal.is_empty() {
            empty_state(
                ui,
                "Журнал пуст",
                "Здесь появятся снимки системы, создаваемые перед применением изменений. \
                 Пока ничего не менялось — откатывать нечего.",
            );
            return;
        }

        let items: Vec<_> = self.journal.clone();
        for (path, snap) in items {
            egui::Frame::new()
                .fill(t::PANEL_HI)
                .stroke(Stroke::new(1.0, t::LINE_SOFT))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(16, 13))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("{} · {}", snap.id, snap.label))
                                    .font(t::mono(10.0))
                                    .color(t::TEXT),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(counts_line(&snap))
                                    .font(t::body(11.0))
                                    .color(t::TEXT_FAINT),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let busy = self.busy();
                            if w::button(ui, "Откатить", w::ButtonKind::Danger, !busy).clicked()
                            {
                                self.start_rollback(Some(snap.clone()));
                                let _ = path;
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
    }

    fn profile_blurb(&self) -> &'static str {
        match self.profile {
            Tier::Base => "Безопасные настройки. Без потери функциональности ОС.",
            Tier::Aggressive => "Отключает фоновые службы и сервисы, которые нужны не всем.",
            Tier::Extreme => "Максимальная производительность ценой стабильности и защиты.",
        }
    }

    // -----------------------------------------------------------------------
    // Search results
    // -----------------------------------------------------------------------

    pub(crate) fn view_search(&mut self, ui: &mut Ui) {
        let query = self.search.trim().to_string();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(if query.is_empty() {
                        "Поиск".to_string()
                    } else {
                        format!("Поиск · «{query}»")
                    })
                    .font(t::semi(21.0))
                    .color(t::TEXT),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new("по названию, описанию и техническому идентификатору")
                        .font(t::body(11.5))
                        .color(t::TEXT_FAINT),
                );
            });
        });
        ui.add_space(16.0);

        if query.is_empty() {
            let recent = self.settings.recent_searches.clone();
            if recent.is_empty() {
                empty_state(
                    ui,
                    "Начните печатать",
                    "Поиск ищет по всем 13 модулям одновременно. Ctrl+F — фокус на поле, Esc — сбросить.",
                );
            } else {
                w::caption(ui, "недавние запросы");
                ui.add_space(8.0);
                let mut picked: Option<String> = None;
                ui.horizontal_wrapped(|ui| {
                    for q in &recent {
                        if w::button(ui, q, w::ButtonKind::Ghost, true).clicked() {
                            picked = Some(q.clone());
                        }
                        ui.add_space(4.0);
                    }
                });
                if let Some(q) = picked {
                    self.search = q;
                    self.search_changed();
                }
            }
            return;
        }

        let results: Vec<TweakSpec> = self.search_results().into_iter().cloned().collect();
        if results.is_empty() {
            empty_state(
                ui,
                "Ничего не найдено",
                "Попробуйте короче: «nagle», «hags», «x3d», «defender», «таймер».",
            );
            return;
        }
        w::caption(ui, &format!("найдено {}", results.len()));
        ui.add_space(10.0);
        for spec in results {
            let module = spec.module;
            ui.horizontal(|ui| {
                w::tracked(
                    ui.painter(),
                    ui.cursor().left_top(),
                    &format!("{:02}", module.number()),
                    t::mono(9.0),
                    t::TEXT_FAINT,
                    1.2,
                );
                ui.add_space(18.0);
                ui.label(
                    RichText::new(short_title(module))
                        .font(t::body(10.5))
                        .color(t::TEXT_FAINT),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if w::button(ui, "Открыть модуль", w::ButtonKind::Quiet, true).clicked()
                    {
                        self.view = crate::app::View::Module(module);
                        self.search.clear();
                    }
                });
            });
            ui.add_space(2.0);
            self.tweak_row(ui, &spec);
            ui.add_space(6.0);
        }
    }

    // -----------------------------------------------------------------------
    // About
    // -----------------------------------------------------------------------

    pub(crate) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        egui::Window::new("О программе")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(t::PANEL)
                    .stroke(Stroke::new(1.0, t::LINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                ui.set_width(420.0);
                w::tracked(
                    ui.painter(),
                    ui.cursor().left_top(),
                    "TAKT",
                    t::mono_bold(26.0),
                    t::TEXT,
                    6.0,
                );
                ui.add_space(34.0);
                ui.label(
                    RichText::new(format!("версия {}", env!("CARGO_PKG_VERSION")))
                        .font(t::mono(10.0))
                        .color(t::TEXT_FAINT),
                );
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Оптимизатор Windows 11 Pro x64 для AMD / Intel CPU и NVIDIA GPU")
                        .font(t::body(12.0))
                        .color(t::TEXT_DIM),
                );
                ui.add_space(14.0);
                w::hairline(ui);
                ui.add_space(12.0);
                let hw = self.engine.hardware.clone();
                w::leader(ui, "процессор", &clean_cpu(&hw.cpu_name), t::TEXT_DIM);
                w::leader(ui, "архитектура", &hw.cpu.architecture_ru(), t::TEXT_DIM);
                w::leader(ui, "профиль CPU", hw.cpu.class_ru(), t::TEXT_DIM);
                w::leader(ui, "видеокарта", &clean_gpu(&hw.gpu_name), t::TEXT_DIM);
                w::leader(
                    ui,
                    "Windows",
                    &format!("{} · build {}", hw.os_display_version, hw.os_build),
                    t::TEXT_DIM,
                );
                w::leader(
                    ui,
                    "сборка",
                    "Rust · egui 0.38",
                    t::TEXT_DIM,
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(hw.cpu.scheduling_verdict_ru())
                            .font(t::body(11.0))
                            .color(t::TEXT_FAINT),
                    )
                    .wrap(),
                );
                ui.add_space(14.0);
                w::hairline(ui);
                ui.add_space(12.0);
                w::caption(ui, "безопасность");
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Каждое изменение сначала попадает в журнал с точным прежним значением. \
                             «Откатить всё» возвращает реестр, службы, задачи, BCD и схему питания. \
                             Твики уровня «Экстрим» снижают защиту системы — включайте осознанно.",
                        )
                        .font(t::body(11.0))
                        .color(t::TEXT_DIM),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                w::caption(ui, "лицензии");
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "JetBrains Mono — SIL Open Font License 1.1, текст в assets/fonts/OFL.txt. \
                             Остальной код — собственность автора проекта.",
                        )
                        .font(t::body(11.0))
                        .color(t::TEXT_FAINT),
                    )
                    .wrap(),
                );
            });
        self.about_open = open;
    }

    // -----------------------------------------------------------------------
    // Game Booster config
    // -----------------------------------------------------------------------

    pub(crate) fn booster_window(&mut self, ctx: &egui::Context) {
        if !self.booster_window {
            return;
        }
        let mut open = self.booster_window;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Game Booster")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::new()
                    .fill(t::PANEL)
                    .stroke(Stroke::new(1.0, t::LINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(22, 18)),
            )
            .show(ctx, |ui| {
                ui.set_width(480.0);
                w::caption(ui, "игры, за которыми следит бустер");
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.booster_edit_games)
                        .font(t::mono(11.0))
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("по одному .exe на строку"),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("например: cs2.exe, dota2.exe, r5apex.exe")
                        .font(t::body(10.0))
                        .color(t::TEXT_FAINT),
                );
                ui.add_space(12.0);
                w::caption(ui, "фоновые процессы, которым снижается приоритет");
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.booster_edit_background)
                        .font(t::mono(11.0))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("порог очистки standby")
                            .font(t::body(11.5))
                            .color(t::TEXT_DIM),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.booster_cfg.purge_below_free_pct, 5..=60)
                            .suffix(" %"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("интервал опроса")
                            .font(t::body(11.5))
                            .color(t::TEXT_DIM),
                    );
                    let mut seconds = (self.booster_cfg.poll_interval_ms / 1000).max(1);
                    if ui
                        .add(egui::Slider::new(&mut seconds, 1..=15).suffix(" с"))
                        .changed()
                    {
                        self.booster_cfg.poll_interval_ms = seconds * 1000;
                    }
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(format!(
                            "таймер: {:.1} мс",
                            self.booster_cfg.timer_resolution_100ns as f64 / 10_000.0
                        ))
                        .font(t::mono(10.0))
                        .color(t::TEXT_FAINT),
                    );
                });
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if w::button(ui, "Сохранить", w::ButtonKind::Primary, true).clicked() {
                        save = true;
                    }
                    ui.add_space(8.0);
                    if w::button(ui, "Отмена", w::ButtonKind::Quiet, true).clicked() {
                        cancel = true;
                    }
                });
            });
        if save {
            self.save_booster_editor();
            self.booster_window = false;
            return;
        }
        if cancel {
            self.booster_window = false;
            return;
        }
        self.booster_window = open;
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

fn verdict(frac: f32) -> &'static str {
    if frac >= 0.999 {
        "всё применено"
    } else if frac > 0.6 {
        "почти готово"
    } else if frac > 0.0 {
        "частично настроено"
    } else {
        "система в заводском состоянии"
    }
}

fn tier_counts(ui: &mut Ui, app: &TaktApp) {
    let mut base = 0;
    let mut aggro = 0;
    let mut extreme = 0;
    for spec in app.all_specs() {
        if app.selected.contains(spec.id) {
            match spec.tier {
                Tier::Base => base += 1,
                Tier::Aggressive => aggro += 1,
                Tier::Extreme => extreme += 1,
            }
        }
    }
    ui.vertical(|ui| {
        for (label, n, color) in [
            ("BASE", base, t::OK),
            ("AGGRO", aggro, t::WARN),
            ("XTREME", extreme, t::DANGER),
        ] {
            let (rect, _) = ui.allocate_exact_size(vec2(96.0, 17.0), Sense::hover());
            ui.painter().text(
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                label,
                t::mono(8.5),
                t::alpha(color, 0.8),
            );
            ui.painter().text(
                pos2(rect.right(), rect.center().y),
                Align2::RIGHT_CENTER,
                format!("{n:02}"),
                t::mono(10.0),
                t::TEXT_DIM,
            );
        }
    });
}

fn card_head(ui: &mut Ui, text: &str) {
    w::tracked(
        ui.painter(),
        ui.cursor().left_top(),
        text,
        t::mono_bold(9.0),
        t::TEXT_FAINT,
        1.8,
    );
    ui.add_space(16.0);
}

fn field(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(t::mono(8.5)).color(t::TEXT_FAINT));
    ui.add_space(3.0);
}

fn counts_line(snap: &takt_core::BackupSnapshot) -> String {
    let mut parts = Vec::new();
    if !snap.registry_entries.is_empty() {
        parts.push(format!("реестр: {}", snap.registry_entries.len()));
    }
    if !snap.services.is_empty() {
        parts.push(format!("службы: {}", snap.services.len()));
    }
    if !snap.tasks.is_empty() {
        parts.push(format!("задачи: {}", snap.tasks.len()));
    }
    if snap.bcd_backup_path.is_some() {
        parts.push("BCD".into());
    }
    if snap.restore_point_created {
        parts.push("точка восстановления".into());
    }
    if parts.is_empty() {
        "без изменений".to_string()
    } else {
        parts.join(" · ")
    }
}

fn empty_state(ui: &mut Ui, title: &str, text: &str) {
    egui::Frame::new()
        .fill(t::PANEL_HI)
        .stroke(Stroke::new(1.0, t::LINE_SOFT))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(22, 20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(t::semi(14.0)).color(t::TEXT_DIM));
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(RichText::new(text).font(t::body(11.5)).color(t::TEXT_FAINT))
                    .wrap(),
            );
        });
}

fn short_title(id: ModuleId) -> &'static str {
    match id {
        ModuleId::KernelAndBcd => "Ядро и BCD",
        ModuleId::InterruptsAndMsi => "Прерывания",
        ModuleId::AutostartAndServices => "Автозагрузка и службы",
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

fn clean_cpu(name: &str) -> String {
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

fn clean_gpu(name: &str) -> String {
    name.replace("NVIDIA ", "")
        .replace("GeForce ", "")
        .replace("AMD ", "")
        .replace("Radeon ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
