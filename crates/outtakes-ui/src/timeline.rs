use eframe::egui;

pub const TIMELINE_INSET: f32 = 12.0;
pub const TIMELINE_HEIGHT: f32 = 56.0;
pub const TIMELINE_CENTER_Y: f32 = 27.0;
pub const TRIM_TRACK_HEIGHT: f32 = 8.0;
pub const TRIM_HANDLE_WIDTH: f32 = 12.0;
pub const TRIM_HANDLE_HEIGHT: f32 = 30.0;

#[derive(Default, Debug)]
pub struct TimelineState {
    dragging: u8,
    drag_origin: f64,
    drag_start_pointer_x: f64,
    drag_width: f64,
}

#[derive(Default, Debug)]
pub struct TimelineOutput {
    pub seek: Option<f64>,
    pub start_changed: bool,
    pub end_changed: bool,
    pub loop_start: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    state: &mut TimelineState,
    width: f32,
    duration: f64,
    start: &mut f64,
    end: &mut f64,
    position: f64,
    media_loaded: bool,
) -> TimelineOutput {
    let mut output = TimelineOutput::default();
    let width = width.max(120.0);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, TIMELINE_HEIGHT),
        egui::Sense::click_and_drag(),
    );
    if !ui.is_rect_visible(rect) {
        return output;
    }
    if duration < outtakes_core::MIN_TRIM_SECONDS {
        return output;
    }
    let usable = (rect.width() - 2.0 * TIMELINE_INSET).max(1.0) as f64;
    let x_for =
        |value: f64| -> f32 { rect.left() + TIMELINE_INSET + (value / duration * usable) as f32 };
    let start_x = x_for(*start);
    let end_x = x_for(*end);
    let track_y = rect.top() + TIMELINE_CENTER_Y;

    let base = ui.visuals().widgets.inactive.bg_fill;
    let accent = ui.visuals().selection.bg_fill;
    let handle_fill = accent;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(
                rect.left() + TIMELINE_INSET,
                track_y - TRIM_TRACK_HEIGHT / 2.0,
            ),
            egui::pos2(
                rect.right() - TIMELINE_INSET,
                track_y + TRIM_TRACK_HEIGHT / 2.0,
            ),
        ),
        egui::CornerRadius::same(4),
        base,
    );
    if end_x > start_x {
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(start_x, track_y - TRIM_TRACK_HEIGHT / 2.0),
                egui::pos2(end_x, track_y + TRIM_TRACK_HEIGHT / 2.0),
            ),
            egui::CornerRadius::same(4),
            accent,
        );
    }
    for (hx, active) in [(start_x, state.dragging == 1), (end_x, state.dragging == 2)] {
        let hrect = egui::Rect::from_center_size(
            egui::pos2(hx, track_y),
            egui::vec2(TRIM_HANDLE_WIDTH, TRIM_HANDLE_HEIGHT),
        );
        painter.rect_filled(hrect, egui::CornerRadius::same(6), handle_fill);
        if active {
            painter.rect_stroke(
                hrect,
                egui::CornerRadius::same(6),
                egui::Stroke::new(2.0, egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
        }
    }
    if media_loaded {
        let pos = position.clamp(0.0, duration);
        let px = x_for(pos);
        painter.line_segment(
            [
                egui::pos2(px, track_y - 19.0),
                egui::pos2(px, track_y + 19.0),
            ],
            egui::Stroke::new(2.0, egui::Color32::WHITE),
        );
    }

    // Cursor hint over handles.
    if let Some(hover) = response.hover_pos() {
        if (hover.x - start_x).abs() <= 10.0 || (hover.x - end_x).abs() <= 10.0 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    if response.drag_started() {
        if let Some(pos) = response.interact_pointer_pos() {
            let near_start = (pos.x - start_x).abs() <= 10.0;
            let near_end = (pos.x - end_x).abs() <= 10.0;
            if near_start || near_end {
                state.dragging = if near_start { 1 } else { 2 };
                state.drag_origin = if near_start { *start } else { *end };
                state.drag_start_pointer_x = pos.x as f64;
                state.drag_width = usable;
            } else {
                state.dragging = 0;
            }
        }
    }
    if state.dragging != 0 && response.dragged() {
        if let Some(pos) = response.interact_pointer_pos() {
            let delta = (pos.x as f64 - state.drag_start_pointer_x) / state.drag_width * duration;
            let value = state.drag_origin + delta;
            if state.dragging == 1 {
                *start = outtakes_core::clamp_trim_start(value, *end, duration);
                output.start_changed = true;
            } else {
                *end = outtakes_core::clamp_trim_end(value, *start, duration);
                output.end_changed = true;
            }
        }
    }
    if response.drag_stopped() {
        if state.dragging == 1 || state.dragging == 2 {
            output.seek = Some(*start);
            output.loop_start = true;
        }
        state.dragging = 0;
    }
    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let frac = ((pos.x - rect.left() - TIMELINE_INSET) as f64 / usable).clamp(0.0, 1.0);
            output.seek = Some(frac * duration);
        }
    }
    output
}
