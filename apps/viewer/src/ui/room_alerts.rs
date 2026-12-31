//! The right column of the Room map design (#113): how many alerts are open,
//! the newest possible fall as a card, then every other alert as one row. Like the alert rail, it reports
//! the pipeline IDs whose titles it really drew.

use bevy_egui::egui::{self, Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::{
    ViewMode,
    icons::Icon,
    places, telemetry,
    widgets::{self, ButtonKind},
};
use crate::{
    alarms::{Alarm, AlarmId, Condition, Priority, flash_on},
    alert_log::AlertLog,
    theme::{Theme, TypeStep},
};

enum Action {
    Later(AlarmId),
    Acknowledge(AlarmId),
    AcknowledgeRoutine,
}

enum Row<'a> {
    Alert(&'a Alarm),
    /// The heading above acknowledged alerts.
    Earlier,
}

/// Scroll state of the list.
#[derive(Default)]
pub(super) struct RoomAlerts {
    raised: u64,
}

/// What the column needs to know besides the alerts themselves.
pub(super) struct Context<'a> {
    pub(super) theme: &'a Theme,
    pub(super) mode: ViewMode,
    pub(super) now: f64,
    /// Set while the feed is lost: where and when a person was last seen.
    pub(super) lost: Option<String>,
}

/// Care shows only what a caregiver can act on, so not the viewer's own
/// timing conditions. Engineering shows every entry.
fn relevant(alarm: &Alarm, mode: ViewMode) -> bool {
    mode == ViewMode::Engineering
        || !matches!(
            alarm.condition(),
            Some(Condition::OverTarget | Condition::UpdatesDropped)
        )
}

impl RoomAlerts {
    /// Returns the pipeline IDs whose titles were visible on this pass.
    pub(super) fn show(&mut self, ui: &mut Ui, cx: &Context, log: &mut AlertLog) -> Vec<u64> {
        let theme = cx.theme;
        let mut area = ui.max_rect();
        let gap = theme.space(1.5).clamp(8.0, 16.0);
        let mut drawn = Vec::new();
        let mut action = None;
        let mut below = |height: f32| {
            let card = area.with_max_y((area.top() + height).min(area.bottom()));
            area.min.y = card.bottom() + gap;
            card
        };
        let shown: Vec<_> = log.ordered().filter(|a| relevant(a, cx.mode)).collect();
        let open = shown.iter().filter(|a| !a.acknowledged).count();
        let routine = (shown.iter()).any(|a| !a.acknowledged && a.priority() != Priority::High);
        // The count covers the fall card too, so it goes above both.
        let head = below(theme.control());
        if heading(
            &mut ui.new_child(UiBuilder::new().max_rect(head)),
            cx,
            open,
            routine,
        ) {
            action = Some(Action::AcknowledgeRoutine);
        }
        let fall = log.popup();
        if let Some(alarm) = fall {
            let rect = below(fall_height(theme));
            action = action.or(fall_card(ui, cx, rect, alarm, &mut drawn));
        }
        if let Some(seen) = &cx.lost {
            lost_card(ui, theme, below(lost_height(theme)), seen);
        }
        let hero = fall.map(Alarm::id);
        let mut rows = Vec::with_capacity(shown.len() + 1);
        for (index, alarm) in shown.iter().enumerate() {
            if index == open {
                rows.push(Row::Earlier);
            }
            if Some(alarm.id()) != hero {
                rows.push(Row::Alert(alarm));
            }
        }
        // Bring a new alert into view, unless someone is using the list.
        let busy = ui.rect_contains_pointer(area);
        let jump = log.raised() != self.raised && !busy;
        if !busy {
            self.raised = log.raised();
        }
        if let Some(chosen) = list(ui, cx, area, &rows, jump, &mut drawn) {
            action = Some(chosen);
        }
        match action {
            Some(Action::Later(id)) => log.dismiss_popup(id),
            Some(Action::Acknowledge(id)) => {
                log.acknowledge(id);
            }
            Some(Action::AcknowledgeRoutine) => {
                log.acknowledge_routine(|alarm| relevant(alarm, cx.mode));
            }
            None => {}
        }
        drawn
    }
}

fn fall_height(theme: &Theme) -> f32 {
    theme.size.body * 4.6 + theme.control() + theme.inset() * 2.0
}

fn lost_height(theme: &Theme) -> f32 {
    theme.size.body * 4.6 + theme.inset() * 1.5
}

/// The newest possible fall that nobody has acknowledged or put aside.
fn fall_card(
    ui: &mut Ui,
    cx: &Context,
    rect: Rect,
    alarm: &Alarm,
    drawn: &mut Vec<u64>,
) -> Option<Action> {
    let theme = cx.theme;
    let mut ui = ui.new_child(UiBuilder::new().id_salt(alarm.id()).max_rect(rect));
    ui.shrink_clip_rect(rect);
    let steady = theme.behaviour.reduced_motion;
    let on = steady || flash_on(cx.now, theme.behaviour.flash_hz);
    let edge = if on {
        theme.alarm.high
    } else {
        theme.alarm.high_line
    };
    let p = ui.painter();
    p.rect(
        rect,
        theme.radius(),
        theme.alarm.high_soft.egui(),
        Stroke::new(2.0, edge.egui()),
        StrokeKind::Inside,
    );
    let body = theme.size.body;
    let inner = rect.shrink(theme.inset());
    let icon = Rect::from_min_size(inner.min, vec2(body * 3.0, body * 3.0));
    p.circle_filled(icon.center(), body * 1.5, theme.alarm.high.egui());
    let ink = theme.text.on_accent.egui();
    Icon::Warning.paint(p, icon.center(), body * 1.8, ink);
    let text = inner.with_min_x(icon.right() + theme.space(1.5));
    let title = text.with_max_y(text.top() + body * 1.8);
    widgets::line(
        p,
        title,
        alarm.title(),
        theme.strong(TypeStep::Panel),
        theme.text.primary.egui(),
    );
    if ui.clip_rect().contains_rect(title)
        && let Some(id) = alarm.pipeline_id()
    {
        drawn.push(id);
    }
    widgets::line(
        p,
        title.translate(vec2(0.0, body * 1.7)),
        &subtitle(cx, alarm),
        theme.strong(TypeStep::Body),
        theme.alarm.high.egui(),
    );
    let gap = theme.space(1.0);
    let buttons = inner.with_min_y(inner.bottom() - theme.control());
    // On a narrow column, shorten one label and give the other more room.
    let narrow = buttons.width() < theme.size.body * 17.0;
    let (label, share) = if narrow {
        ("Dismiss", 0.42)
    } else {
        ("Dismiss for now", 0.5)
    };
    let split = buttons.left() + (buttons.width() - gap) * share;
    let left = buttons.with_max_x(split);
    let right = buttons.with_min_x(split + gap);
    ui.spacing_mut().button_padding.x = theme.space(0.5);
    let mut action = None;
    let later = widgets::button(theme, label, ButtonKind::DangerOutline);
    let later = ui
        .put(left, later)
        .on_hover_text("Moves this alert into the list. It stays open.");
    if later.clicked() {
        action = Some(Action::Later(alarm.id()));
    }
    let seen = widgets::button(theme, "Mark as seen", ButtonKind::Danger);
    if (ui.put(right, seen))
        .on_hover_text("Moves this alert to Earlier. It says nothing about the person.")
        .clicked()
    {
        action = Some(Action::Acknowledge(alarm.id()));
    }
    action
}

/// Shown while no positions arrive, so an empty room is not read as safe.
fn lost_card(ui: &Ui, theme: &Theme, rect: Rect, seen: &str) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let warning = theme.status.warning;
    p.rect(
        rect,
        theme.radius(),
        theme.surface.panel.mix(warning, 0.14).egui(),
        Stroke::new(1.5, warning.egui()),
        StrokeKind::Inside,
    );
    let body = theme.size.body;
    let inner = rect.shrink2(vec2(theme.inset(), theme.inset() * 0.75));
    Icon::Warning.paint(
        &p,
        inner.left_top() + vec2(body, body * 0.8),
        body * 1.6,
        warning.egui(),
    );
    let title = Rect::from_min_max(
        inner.min + vec2(body * 2.6, 0.0),
        pos2(inner.right(), inner.top() + body * 1.6),
    );
    let lines = [
        ("Not monitoring", TypeStep::Section, warning),
        (
            "The sensor feed stopped.",
            TypeStep::Meta,
            theme.text.primary,
        ),
        (seen, TypeStep::Meta, theme.text.primary),
    ];
    for (index, (text, step, ink)) in lines.into_iter().enumerate() {
        let font = if index == 0 {
            theme.strong(step)
        } else {
            theme.font(step)
        };
        let row = title.translate(vec2(0.0, body * 1.55 * index as f32));
        widgets::line(&p, row, text, font, ink.egui());
    }
}

/// Place and age. Engineering also gets the measured latency.
fn subtitle(cx: &Context, alarm: &Alarm) -> String {
    let text = places::where_and_when(alarm, cx.now);
    if cx.mode == ViewMode::Engineering && alarm.latency.is_some() {
        format!("{text} · {}", telemetry::millis(alarm.latency))
    } else {
        text
    }
}

/// How many alerts are open, and the action for all of them. Returns whether
/// the routine alerts were acknowledged.
fn heading(ui: &mut Ui, cx: &Context, open: usize, routine: bool) -> bool {
    let theme = cx.theme;
    let head = ui.max_rect();
    let h = theme.control();
    let text = match open {
        0 => "No open alerts".to_owned(),
        1 => "1 open alert".to_owned(),
        n => format!("{n} open alerts"),
    };
    widgets::line(
        ui.painter(),
        head.with_max_x(head.right() - h),
        &text,
        theme.strong(TypeStep::Section),
        theme.text.primary.egui(),
    );
    let more = Rect::from_center_size(head.right_center() - vec2(h * 0.5, 0.0), vec2(h, h));
    let menu = widgets::tool(ui, theme, more, Icon::More, "Alert actions");
    let mut acknowledge = false;
    egui::Popup::menu(&menu).show(|ui| {
        let button = egui::Button::new("Mark all but falls as seen");
        if ui.add_enabled(routine, button).clicked() {
            acknowledge = true;
            ui.close();
        }
        ui.label(widgets::muted(theme, "Mark each fall as seen separately."));
    });
    acknowledge
}

fn list(
    ui: &mut Ui,
    cx: &Context,
    area: Rect,
    rows: &[Row],
    jump: bool,
    drawn: &mut Vec<u64>,
) -> Option<Action> {
    let theme = cx.theme;
    let mut action = None;
    super::panel_at(ui, theme, area, "room-alerts", |ui| {
        ui.spacing_mut().item_spacing.y = theme.space(0.5);
        if rows.is_empty() {
            ui.label(widgets::muted(theme, "New alerts appear here."));
            return;
        }
        let mut scroll = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .id_salt("room-alert-rows");
        if jump {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let height = theme.size.body * 3.4;
        scroll.show_rows(ui, height, rows.len(), |ui, range| {
            for item in &rows[range] {
                let size = vec2(ui.available_width(), height);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                match item {
                    Row::Alert(alarm) if ui.is_rect_visible(rect) => {
                        if row(ui, cx, rect, alarm, drawn) {
                            action = Some(Action::Acknowledge(alarm.id()));
                        }
                    }
                    Row::Alert(_) => {}
                    Row::Earlier => {
                        let line = rect.with_min_y(rect.bottom() - theme.size.body * 1.8);
                        ui.painter().text(
                            line.left_center(),
                            Align2::LEFT_CENTER,
                            "Earlier",
                            theme.strong(TypeStep::Meta),
                            theme.text.muted.egui(),
                        );
                    }
                }
            }
        });
    });
    action
}

/// One alert. Returns whether it was acknowledged.
fn row(ui: &mut Ui, cx: &Context, rect: Rect, alarm: &Alarm, drawn: &mut Vec<u64>) -> bool {
    let theme = cx.theme;
    let mut ui = ui.new_child(UiBuilder::new().id_salt(alarm.id()).max_rect(rect));
    let body = theme.size.body;
    let gap = theme.space(0.75);
    let p = ui.painter();
    let badge = body * 2.0;
    let centre = rect.left_center() + vec2(badge * 0.5, 0.0);
    let badge = Rect::from_center_size(centre, vec2(badge, badge));
    widgets::priority_icon(p, theme, alarm.priority(), badge);
    let wide = rect.width() > body * 19.0;
    let width = if wide { body * 7.6 } else { theme.control() };
    let size = vec2(width, theme.control().min(rect.height()));
    let button = Rect::from_center_size(rect.right_center() - vec2(width * 0.5, 0.0), size);
    let text = Rect::from_min_max(
        pos2(badge.right() + gap, rect.top()),
        pos2(button.left() - gap, rect.bottom()),
    );
    // Keep the title clear of the row's edges. At the very top of the list a
    // rounding error would otherwise count it as cut off, and unconfirmed.
    let middle = rect.center().y;
    let title = text.with_min_y(middle - body * 1.5).with_max_y(middle);
    let ink = match alarm.priority() {
        _ if alarm.acknowledged => theme.text.muted,
        Priority::High => theme.alarm.high,
        _ => theme.text.primary,
    };
    let mut name = title;
    if cx.mode == ViewMode::Engineering && alarm.latency.is_some() {
        let latency = p.text(
            title.right_center(),
            Align2::RIGHT_CENTER,
            telemetry::millis(alarm.latency),
            theme.mono(),
            telemetry::latency_ink(theme, alarm.latency),
        );
        name.max.x = latency.left() - theme.space(0.5);
    }
    widgets::line(
        p,
        name,
        alarm.title(),
        theme.strong(TypeStep::Body),
        ink.egui(),
    );
    if ui.clip_rect().contains_rect(title)
        && let Some(id) = alarm.pipeline_id()
    {
        drawn.push(id);
    }
    let below = text.with_min_y(middle).with_max_y(middle + body * 1.5);
    let detail = places::where_and_when(alarm, cx.now);
    let muted = theme.text.muted.egui();
    widgets::line(p, below, &detail, theme.font(TypeStep::Meta), muted);
    if cx.mode == ViewMode::Engineering {
        ui.interact(text, ui.id().with("detail"), Sense::hover())
            .on_hover_text(alarm.detail());
    }
    if alarm.acknowledged {
        let check = button.right_center() - vec2(body, 0.0);
        Icon::Check.paint(ui.painter(), check, body * 1.2, muted);
        return false;
    }
    if !wide {
        return widgets::tool(&ui, theme, button, Icon::Check, "Mark as seen").clicked();
    }
    ui.spacing_mut().button_padding.x = theme.space(0.5);
    let kind = if alarm.priority() == Priority::High {
        ButtonKind::Danger
    } else {
        ButtonKind::Soft
    };
    ui.put(button, widgets::button(theme, "Mark as seen", kind))
        .clicked()
}
