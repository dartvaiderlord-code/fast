// SPDX-License-Identifier: MPL-2.0
//! Native download approval. The content document cannot press these buttons.
use super::{chrome, translations::tr};
use egui::{Context, Frame, Id, Modal, RichText, ScrollArea, Ui};
use servo::browser_settings::downloads::{self, Job, State};
use std::time::Duration;

fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024.0 || unit == "TiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.0;
    }
    unreachable!()
}

fn row(ui: &mut Ui, job: &Job) {
    let state = job.state();
    ui.label(RichText::new(job.name()).strong().color(chrome::TEXT));
    ui.label(RichText::new(&job.source).small().color(chrome::SUBTLE));
    let n = job.received();
    let status = match state {
        State::Waiting => tr("Скачать файл?"),
        State::Running => tr("Загрузка"),
        State::Finishing => tr("Сохранение"),
        State::Saved => tr("Сохранено"),
        State::Cancelled => tr("Отменено"),
        State::Failed => tr("Ошибка загрузки"),
    };
    if state == State::Running {
        if let Some(total) = job.total.filter(|t| *t > 0) {
            ui.add(
                egui::ProgressBar::new(n as f32 / total as f32)
                    .fill(chrome::MINT)
                    .desired_height(4.0),
            );
        }
        ui.ctx().request_repaint_after(Duration::from_millis(125));
    }
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(
            if state == State::Saved {
                chrome::MINT
            } else {
                chrome::SUBTLE
            },
            status,
        );
        match (state, job.total) {
            (State::Waiting, None) => (),
            (State::Waiting, Some(total)) => {
                ui.label(size(total));
            }
            (State::Running, Some(total)) => {
                ui.label(format!("{} / {}", size(n), size(total)));
            }
            _ => {
                ui.label(size(n));
            }
        }
        if matches!(state, State::Waiting | State::Running) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state == State::Waiting {
                    // Do not inherit clicks from the page as the dialog appears.
                    let ready = job.offered.elapsed() >= Duration::from_millis(400);
                    if !ready {
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                    }
                    let button =
                        egui::Button::new(RichText::new(tr("Сохранить")).color(chrome::TABS))
                            .fill(chrome::MINT);
                    if ui.add_enabled(ready, button).clicked() {
                        job.change(State::Waiting, State::Running);
                    }
                }
                if ui.button(tr("Отмена")).clicked() {
                    job.cancel();
                }
            });
        }
    });
}

pub(super) fn show(ctx: &Context) -> bool {
    let mut close = false;
    let modal = Modal::new(Id::new("nautilus.downloads"))
        .frame(
            Frame::new()
                .fill(chrome::SURFACE)
                .inner_margin(20)
                .corner_radius(16),
        )
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.0).clamp(220.0, 448.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                ui.heading(tr("Загрузки"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = chrome::button(ui, chrome::Icon::Close, tr("Закрыть"), true);
                });
            });
            let jobs = downloads::list();
            if jobs.is_empty() {
                ui.label(tr("Здесь появятся скачанные файлы"));
            }
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 205.0).max(100.0))
                .show(ui, |ui| {
                    for job in jobs.iter().rev() {
                        ui.push_id(job.id, |ui| {
                            ui.separator();
                            row(ui, job);
                        });
                    }
                });
            ui.separator();
            if let Some(dir) = downloads::directory() {
                ui.weak(dir.display().to_string());
                ui.horizontal_wrapped(|ui| {
                    #[cfg(windows)]
                    if ui.button(tr("Открыть папку")).clicked() {
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                    if jobs.iter().any(|j| !j.state().live())
                        && ui.button(tr("Очистить список")).clicked()
                    {
                        downloads::clear_finished();
                    }
                });
            }
        });
    close || modal.should_close()
}
