// SPDX-License-Identifier: MPL-2.0
//! Native modal, deliberately outside the content document and its event loop.
use super::{chrome, translations::tr, vault::Vault};
use egui::{Button, ComboBox, Context, Frame, Id, Modal, RichText, ScrollArea, TextEdit, Ui};
use servo::browser_settings::{self, Options};
use std::path::Path;
use url::Url;
use zeroize::Zeroize;

#[derive(Default)]
struct Passwords {
    vault: Option<Vault>,
    site: String,
    user: String,
    password: String,
    reveal: Option<usize>,
    confirm: Option<usize>,
    message: &'static str,
}

impl Drop for Passwords {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

pub(super) struct Panel {
    prefs: Options,
    pages: [String; 2],
    message: &'static str,
    site: String,
    passwords: Option<Passwords>,
}

fn field(ui: &mut Ui, label: &str, text: &mut String) {
    ui.label(label);
    ui.add(
        TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .char_limit(2048),
    );
}

fn choice(ui: &mut Ui, label: &'static str, value: &mut String, entries: &[(&str, &str)]) {
    let selected = entries.iter().find(|e| e.0 == value).unwrap_or(&entries[0]);
    ui.horizontal(|ui| {
        ui.label(tr(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ComboBox::from_id_salt(label)
                .width(160.0)
                .selected_text(selected.1)
                .show_ui(ui, |ui| {
                    for (key, name) in entries {
                        if ui.selectable_label(value == key, *name).clicked() {
                            *value = key.to_string();
                        }
                    }
                });
        });
    });
}

fn address(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.contains(char::is_whitespace) || raw.contains('\\') {
        return None;
    }
    crate::tabs::web_url(raw).or_else(|| {
        if raw.contains("://") || !raw.contains('.') {
            return None;
        }
        crate::tabs::web_url(&format!("https://{raw}"))
    })
}

impl Panel {
    pub(super) fn new(url: Option<Url>) -> Self {
        let prefs = browser_settings::current().as_ref().clone();
        let pages = [prefs.startup.clone(), prefs.home.clone()];
        let site = url
            .filter(|u| u.scheme() == "https")
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();
        Self {
            prefs,
            pages,
            site,
            message: "",
            passwords: None,
        }
    }

    pub(super) fn lock(&mut self) {
        self.passwords = None;
    }

    pub(super) fn show(&mut self, ctx: &Context, dir: Option<&Path>) -> bool {
        let mut close = false;
        let modal = Modal::new(Id::new("nautilus.preferences"))
            .frame(
                Frame::new()
                    .fill(chrome::SURFACE)
                    .inner_margin(20)
                    .corner_radius(16),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 60.0).clamp(220.0, 424.0));
                ui.spacing_mut().item_spacing.y = 9.0;
                ui.horizontal(|ui| {
                    ui.heading(tr("Настройки"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = chrome::button(ui, chrome::Icon::Close, tr("Закрыть"), true);
                    });
                });
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.passwords.is_none(), tr("Общие"))
                        .clicked()
                    {
                        self.lock();
                    }
                    if ui
                        .selectable_label(self.passwords.is_some(), tr("Пароли"))
                        .clicked()
                        && self.passwords.is_none()
                    {
                        self.passwords = Some(Passwords {
                            site: self.site.clone(),
                            vault: Vault::open(dir).ok(),
                            user: String::new(),
                            password: String::new(),
                            reveal: None,
                            confirm: None,
                            message: "",
                        });
                    }
                });
                ui.separator();
                ScrollArea::vertical()
                    .id_salt(self.passwords.is_some())
                    .max_height((ctx.content_rect().height() - 160.0).max(95.0))
                    .show(ui, |ui| {
                        if let Some(passwords) = self.passwords.as_mut() {
                            passwords.show(ui);
                        } else {
                            self.general(ui);
                        }
                    });
            });
        close || modal.should_close()
    }

    fn general(&mut self, ui: &mut Ui) {
        let before = self.prefs.clone();
        let p = &mut self.prefs;
        choice(
            ui,
            "Язык",
            &mut p.language,
            &[
                ("ru", "Русский"),
                ("en", "English"),
                ("uk", "Українська"),
                ("be", "Беларуская"),
            ],
        );
        choice(
            ui,
            "Поиск",
            &mut p.engine,
            &[
                ("ddg", "DuckDuckGo"),
                ("ya", tr("Яндекс")),
                ("google", "Google"),
            ],
        );
        choice(
            ui,
            "Главная",
            &mut p.theme,
            &[
                ("sea", tr("Прилив")),
                ("dusk", tr("Закат")),
                ("night", tr("Графит")),
                ("day", tr("Свет")),
            ],
        );
        ui.separator();
        ui.checkbox(&mut p.dark_sites, tr("Тёмная тема на сайтах"));
        ui.weak(tr("На сайтах с поддержкой системной темы"));
        ui.checkbox(&mut p.smooth, tr("Плавная прокрутка"));
        ui.add_enabled(
            p.smooth,
            egui::Checkbox::new(&mut p.analog, tr("Аналоговая прокрутка · тест")),
        );
        ui.horizontal(|ui| {
            ui.label(tr("Частота кадров"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = |fps: u16| {
                    if fps == 0 {
                        tr("Авто · по режиму").to_owned()
                    } else {
                        format!("{fps} FPS")
                    }
                };
                ComboBox::from_id_salt("frame-rate")
                    .width(160.0)
                    .height(260.0)
                    .selected_text(label(p.fps))
                    .show_ui(ui, |ui| {
                        for fps in [
                            0, 20, 24, 30, 40, 45, 48, 50, 60, 72, 75, 90, 100, 120, 144, 165, 180,
                            200, 240, 280, 300, 360, 400, 480,
                        ] {
                            ui.selectable_value(&mut p.fps, fps, label(fps));
                        }
                    });
            });
        });
        ui.checkbox(&mut p.restore, tr("Восстанавливать вкладки при запуске"));
        ui.collapsing(
            tr("Стартовая и домашняя страницы"),
            |ui| {
                field(ui, tr("При запуске"), &mut self.pages[0]);
                field(ui, tr("По кнопке «Домой»"), &mut self.pages[1]);
                ui.weak(tr("Пустое поле открывает новую вкладку"));
                if ui.button(tr("Применить")).clicked() {
                    let url = |raw: &str| {
                        if raw.trim().is_empty() {
                            Some(String::new())
                        } else {
                            address(raw).map(|u| u.to_string())
                        }
                    };
                    if let (Some(start), Some(home)) = (url(&self.pages[0]), url(&self.pages[1])) {
                        p.startup = start;
                        p.home = home;
                        self.message = "Сохранено";
                    } else {
                        self.message = "Проверьте адрес сайта";
                    }
                }
            },
        );
        if *p != before {
            if browser_settings::save(p.clone()).is_err() {
                *p = before;
                self.message = "Не удалось сохранить";
            } else {
                self.message = "Сохранено";
                ui.ctx().request_repaint();
            }
        }
        if !self.message.is_empty() {
            ui.label(tr(self.message));
        }
    }
}

impl Passwords {
    fn show(&mut self, ui: &mut Ui) {
        let Some(vault) = self.vault.as_mut() else {
            ui.label(tr("Хранилище Windows недоступно"));
            return;
        };
        ui.weak(tr("Шифрование Windows · Только для этой учётной записи"));
        field(ui, tr("Сайт HTTPS"), &mut self.site);
        field(ui, tr("Логин"), &mut self.user);
        ui.label(tr("Пароль"));
        let mut output = TextEdit::singleline(&mut self.password)
            .password(true)
            .char_limit(2048)
            .desired_width(f32::INFINITY)
            .show(ui);
        // Never leave an undo history of secrets in an egui state.
        output.state.clear_undoer();
        output.state.store(ui.ctx(), output.response.id);
        let origin = address(&self.site)
            .filter(|u| u.scheme() == "https")
            .map(|u| u.origin().ascii_serialization());
        let login = self.user.trim();
        let exists = vault
            .records
            .iter()
            .any(|r| Some(&r.0) == origin.as_ref() && r.1 == login);
        if ui
            .add_enabled(
                !login.is_empty() && !self.password.is_empty(),
                Button::new(
                    RichText::new(tr(if exists {
                        "Обновить пароль"
                    } else {
                        "Сохранить"
                    }))
                    .color(chrome::MINT),
                ),
            )
            .clicked()
        {
            if let Some(origin) = origin {
                self.message = if vault
                    .save(origin, login.into(), std::mem::take(&mut self.password))
                    .is_ok()
                {
                    self.user.clear();
                    "Сохранено"
                } else {
                    "Не удалось сохранить"
                };
                self.reveal = None;
                self.confirm = None;
            } else {
                self.message = "Проверьте адрес сайта";
            }
        }
        if !self.message.is_empty() {
            ui.label(tr(self.message));
        }
        ui.separator();
        ui.weak(tr("Копирование помещает пароль в буфер Windows"));
        let mut delete = None;
        for (i, (site, login, pass)) in vault.records.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.colored_label(chrome::MINT, site);
                ui.label(login);
                if self.reveal == Some(i) {
                    ui.monospace(pass);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(tr(if self.reveal == Some(i) {
                            "Скрыть"
                        } else {
                            "Показать"
                        }))
                        .clicked()
                    {
                        self.reveal = (self.reveal != Some(i)).then_some(i);
                    }
                    if ui.button(tr("Копировать")).clicked() {
                        ui.ctx().copy_text(pass.clone());
                        self.message = "Скопировано";
                    }
                    if self.confirm == Some(i) {
                        if ui.button(tr("Точно удалить?")).clicked() {
                            delete = Some(i);
                        }
                        if ui.button(tr("Отмена")).clicked() {
                            self.confirm = None;
                        }
                    } else if ui.button(tr("Удалить")).clicked() {
                        self.confirm = Some(i);
                    }
                });
                ui.separator();
            });
        }
        if let Some(i) = delete {
            self.reveal = None;
            self.confirm = None;
            self.message = if vault.delete(i).is_ok() {
                "Удалено"
            } else {
                "Не удалось сохранить"
            };
        }
    }
}
