// Copyright 2026 Nautilus contributors. SPDX-License-Identifier: MPL-2.0
//! Resolution-independent controls for the native window.
use egui::{Color32, Pos2, Response, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, vec2};

pub(super) const SURFACE: Color32 = Color32::from_rgb(25, 32, 41);
pub(super) const TABS: Color32 = Color32::from_rgb(17, 23, 31);
pub(super) const SELECTED: Color32 = Color32::from_rgb(29, 71, 81);
pub(super) const TEXT: Color32 = Color32::from_rgb(229, 239, 244);
pub(super) const SUBTLE: Color32 = Color32::from_rgb(167, 186, 199);
pub(super) const MINT: Color32 = Color32::from_rgb(111, 224, 205);

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Back,
    Forward,
    Reload,
    Home,
    Download,
    Plus,
    Close,
    Settings,
    Lab(bool),
}

pub(super) fn info(response: &Response, label: &str, selected: Option<bool>) {
    response.widget_info(|| {
        let mut info = WidgetInfo::new(WidgetType::Button);
        info.label = Some(label.into());
        info.selected = selected;
        info
    });
}

pub(super) fn hover(ui: &Ui, response: &Response, radius: u8) {
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.11);
    if t > 0.0 {
        ui.painter().rect_filled(
            response.rect,
            radius,
            Color32::from_white_alpha((23.0 * t) as u8),
        );
    }
}

fn line(ui: &Ui, center: Pos2, stroke: Stroke, points: &[(f32, f32)]) {
    let points = points.iter().map(|&(x, y)| center + vec2(x, y)).collect();
    ui.painter().add(Shape::line(points, stroke));
}

pub(super) fn button(ui: &mut Ui, icon: Icon, label: &str, enabled: bool) -> bool {
    let side = if matches!(icon, Icon::Close) {
        22.0
    } else {
        30.0
    };
    let (rect, response) = ui.allocate_exact_size(
        vec2(side, side),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    info(
        &response,
        label,
        if let Icon::Lab(on) = icon {
            Some(on)
        } else {
            None
        },
    );
    let p = ui.painter();
    let down = ui.ctx().animate_bool_with_time(
        response.id.with("pressed"),
        response.is_pointer_button_down_on(),
        0.07,
    );
    let c = rect.center() + vec2(0.0, 0.9 * down);
    let color = match icon {
        Icon::Lab(true) => {
            p.rect_filled(rect, 10, Color32::from_rgb(255, 195, 92));
            TABS
        }
        Icon::Lab(false) => Color32::from_rgb(255, 198, 96),
        _ if !enabled => Color32::from_rgb(77, 93, 106),
        Icon::Plus => MINT,
        _ => TEXT,
    };
    if enabled {
        hover(ui, &response, 8);
    }
    let stroke = Stroke::new(1.55_f32, color);
    let path = |points: &[(f32, f32)]| line(ui, c, stroke, points);
    match icon {
        Icon::Back | Icon::Forward => {
            let d = if matches!(icon, Icon::Back) {
                1.0
            } else {
                -1.0
            };
            path(&[(6.0 * d, 0.0), (-6.0 * d, 0.0)]);
            path(&[(-0.5 * d, -5.5), (-6.0 * d, 0.0), (-0.5 * d, 5.5)]);
        }
        Icon::Reload => {
            let points: Vec<_> = (0..=24)
                .map(|i| {
                    let angle = 0.28 + i as f32 * 0.216;
                    c + vec2(angle.cos(), angle.sin()) * 6.1
                })
                .collect();
            p.add(Shape::line(points, stroke));
            path(&[(4.6, -7.7), (4.6, -4.3), (1.0, -4.3)]);
        }
        Icon::Download => {
            path(&[(0.0, -7.5), (0.0, 2.5)]);
            path(&[(-4.0, -1.5), (0.0, 2.5), (4.0, -1.5)]);
            path(&[(-7.0, 2.5), (-7.0, 6.5), (7.0, 6.5), (7.0, 2.5)]);
        }
        Icon::Home => {
            path(&[(-7.3, -0.6), (0.0, -6.9), (7.3, -0.6)]);
            path(&[
                (-5.4, -2.1),
                (-5.4, 5.9),
                (-1.7, 5.9),
                (-1.7, 1.4),
                (1.7, 1.4),
                (1.7, 5.9),
                (5.4, 5.9),
                (5.4, -2.1),
            ]);
        }
        Icon::Plus => {
            path(&[(-5.8, 0.0), (5.8, 0.0)]);
            path(&[(0.0, -5.8), (0.0, 5.8)]);
        }
        Icon::Close => {
            path(&[(-3.6, -3.6), (3.6, 3.6)]);
            path(&[(3.6, -3.6), (-3.6, 3.6)]);
        }
        Icon::Settings => {
            let spin =
                ui.ctx()
                    .animate_bool_with_time(response.id.with("turn"), response.hovered(), 0.2);
            let mut outline = Vec::with_capacity(33);
            for tooth in 0..8 {
                for (phase, radius) in [(-0.32, 6.3), (-0.19, 8.2), (0.19, 8.2), (0.32, 6.3)] {
                    let angle = (tooth as f32 + phase) * std::f32::consts::FRAC_PI_4 + spin * 0.4;
                    outline.push(c + vec2(angle.cos(), angle.sin()) * radius);
                }
            }
            p.add(Shape::closed_line(outline, Stroke::new(1.4_f32, color)));
            p.circle_stroke(c, 2.5, stroke);
        }
        Icon::Lab(_) => {
            // Three fan blades and a small gap around the hub, even without symbol fonts.
            for blade in 0..3 {
                let points = (0..=6)
                    .map(|i| {
                        let a = (blade * 120 + i * 10) as f32;
                        c + vec2(a.to_radians().cos(), -a.to_radians().sin()) * 9.5
                    })
                    .chain(std::iter::once(c))
                    .collect();
                p.add(Shape::convex_polygon(points, color, Stroke::NONE));
            }
            p.circle_filled(
                c,
                3.6,
                if matches!(icon, Icon::Lab(true)) {
                    Color32::from_rgb(255, 195, 92)
                } else {
                    TABS
                },
            );
            p.circle_filled(c, 2.1, color);
        }
    }
    if !enabled {
        return false;
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
}

/// A slim overlay scrollbar with an expanded hit area, in logical screen pixels.
pub(super) fn scrollbar(
    ui: &Ui,
    area: egui::Rect,
    [offset, range, visible]: [f32; 3],
    vertical: bool,
    hit: &mut Option<egui::Rect>,
) -> Option<f32> {
    let len = if vertical {
        area.height()
    } else {
        area.width()
    } - 14.0;
    if len < 40.0 || range < 1.0 || visible <= 0.0 {
        return None;
    }
    let thumb_len = (len * visible / (visible + range)).clamp(28.0, len - 1.0);
    let travel = len - thumb_len;
    let top = (offset / range).clamp(0.0, 1.0) * travel;
    let rect = |a: f32, b: f32, width: f32| {
        let (min, max) = if vertical {
            (
                egui::pos2(area.right() - width, area.top() + a + 3.0),
                egui::pos2(area.right(), area.top() + b + 3.0),
            )
        } else {
            (
                egui::pos2(area.left() + a + 3.0, area.bottom() - width),
                egui::pos2(area.left() + b + 3.0, area.bottom()),
            )
        };
        egui::Rect::from_min_max(min, max)
    };
    let track = rect(0.0, len, 11.0);
    *hit = Some(track);
    let response = ui.interact(
        track,
        ui.id().with(("scrollbar", vertical)),
        Sense::click_and_drag(),
    );
    let hovered = response.hovered() || response.dragged();
    let t = ui.ctx().animate_bool_with_time(response.id, hovered, 0.11);
    let painter = ui.ctx().layer_painter(egui::LayerId::background());
    if t > 0.0 {
        painter.rect_filled(track, 5, Color32::from_black_alpha((45.0 * t) as u8));
    }
    let thumb = rect(top, top + thumb_len, 9.0 + t * 2.0).shrink(2.0);
    painter.rect_filled(
        thumb,
        4,
        if hovered {
            Color32::from_rgb(39, 166, 157)
        } else {
            Color32::from_rgba_unmultiplied(104, 134, 150, 186)
        },
    );
    if response.dragged() {
        let delta = response.drag_delta();
        Some((if vertical { delta.y } else { delta.x }) * range / travel)
    } else if response.clicked() {
        let p = response.interact_pointer_pos()?;
        let cursor = if vertical {
            p.y - track.top()
        } else {
            p.x - track.left()
        };
        if cursor < top {
            Some(-visible * 0.9)
        } else if cursor > top + thumb_len {
            Some(visible * 0.9)
        } else {
            None
        }
    } else {
        None
    }
}

/// Keep the address text stationary. This activity line settles after a
/// second on a slow connection, so an idle page does not animate forever.
pub(super) fn navigation(
    ui: &Ui,
    area: egui::Rect,
    start: Option<std::time::Instant>,
    reveal: Option<std::time::Instant>,
    loading: bool,
) {
    let painter = ui.ctx().layer_painter(egui::LayerId::background());
    let mut animate = false;
    if let Some(since) = reveal {
        let t = (since.elapsed().as_secs_f32() / 0.125).min(1.0);
        if t < 1.0 {
            let [r, g, b] = servo::browser_settings::current().background();
            let alpha = (160.0 * (1.0 - t).powi(2)) as u8;
            painter.rect_filled(area, 0, Color32::from_rgba_unmultiplied(r, g, b, alpha));
            animate = true;
        }
    }
    if let Some(since) = start.filter(|_| loading) {
        let t = (since.elapsed().as_secs_f32() / 1.1).min(1.0);
        let width = area.width() * (0.06 + 0.8 * (1.0 - (1.0 - t).powi(3)));
        painter.rect_filled(
            egui::Rect::from_min_size(area.left_top(), vec2(width, 2.0)),
            1,
            MINT,
        );
        animate |= t < 1.0;
    }
    if animate {
        ui.ctx().request_repaint();
    }
}
