//! Teclado y mouse: atajos, poner notas con las teclas 1–0 y el mouse sobre el notefield
//! (cursor, selección y cajas de tempo).

use std::collections::HashSet;

use egui::{Color32, Event, Key, Modifiers, RichText};

use super::{App, Pending, text_input_active};
use super::tempo::TempoTool;
use crate::edit::{self, Convert, SegKind, SegRef, Selection};
use crate::notefield::{self, Layout};
use crate::simfile::notes::NoteKind;
use crate::simfile::timing::{beat_to_row, row_to_beat, ROWS_PER_BEAT, ROWS_PER_MEASURE};
use crate::simfile::Chart;

/// Lo que hace un atajo: se junta al leer el teclado y se ejecuta después.
type Action = Box<dyn FnOnce(&mut App)>;

/// Píxeles que mueve el cursor cada paso de la rueda sin snap (los mismos que ArrowVortex).
const FREE_WHEEL_PX: f32 = 128.0;

/// Rectángulo de selección con el mouse: dónde empezó (beat y x en pantalla) y las cajas de
/// tempo que ya estaban seleccionadas si se empezó con Shift (se suman).
pub(super) struct DragSel {
    beat: f64,
    x: f32,
    base: Vec<SegRef>,
}

/// Consume las pulsaciones de `key` con exactamente estos modificadores.
fn take_key(i: &mut egui::InputState, mods: Modifiers, key: Key) -> usize {
    let mut n = 0;
    i.events.retain(|e| match e {
        Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.matches_exact(mods) => {
            n += 1;
            false
        }
        _ => true,
    });
    n
}

/// Teclas de columna apretadas. Con *jump to next note* el cursor avanza cuando se suelta la
/// última, así un salto (dos teclas) avanza una sola vez.
#[derive(Default)]
pub(super) struct HeldKeys(HashSet<usize>);

impl HeldKeys {
    pub(super) fn press(&mut self, col: usize) {
        self.0.insert(col);
    }

    /// Suelta una tecla; `true` si estaba apretada y era la última.
    pub(super) fn release(&mut self, col: usize) -> bool {
        self.0.remove(&col) && self.0.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

impl App {
    /// (jugador, bloque, usar tokens de StepF2) para notas nuevas en el chart actual.
    pub(super) fn new_note_target(&self, chart: &Chart) -> (u8, u8, bool) {
        if chart.players > 1 {
            let p = self.current_player.clamp(1, chart.players);
            let block = if chart.separated { p - 1 } else { 0 };
            let has_tokens = chart.notes.iter().any(|n| n.token.as_deref().map(|t| t.starts_with('{')).unwrap_or(false));
            (p, block, has_tokens || !chart.separated)
        } else {
            (0, 0, false)
        }
    }

    /// Se apretó la tecla de una columna: pone o quita una nota como en ArrowVortex (ver
    /// `edit::Placer`). Con la música en pausa, la nota va desde la fila del cursor (la del snap
    /// más cercana) hasta donde esté el cursor al soltar la tecla, hacia abajo o hacia arriba;
    /// con la música sonando se pone al instante. Las teclas apretadas juntas (un salto, un
    /// bracket) son un solo paso de deshacer. Devuelve `false` si no hizo nada (sin chart o
    /// columna fuera del estilo).
    fn press_note_key(&mut self, col: usize, kind: NoteKind, roll: bool) -> bool {
        let Some(chart) = self.chart() else { return false };
        if col >= chart.num_cols {
            return false;
        }
        let live = self.audio.is_playing();
        let (player, block, tokens) = self.new_note_target(chart);
        let row = self.snap_beat(self.cursor_beat).clamp(0, self.end_row());
        if self.placer.is_none() {
            self.push_undo();
            let notes = self.chart().map(|c| c.notes.clone()).unwrap_or_default();
            self.placer = Some(edit::Placer::new(notes));
        }
        if !live {
            self.set_cursor_beat(row_to_beat(row));
        }
        if let Some(p) = self.placer.as_mut() {
            p.press(col as u8, row, kind, edit::NoteOwner { player, block, roll, tokens }, live);
        }
        self.apply_placing();
        if !self.placer.as_ref().map(|p| p.is_active()).unwrap_or(false) {
            self.placer = None;
        }
        true
    }

    /// Fila hasta donde llegan las notas que se están poniendo: la del cursor; con la música
    /// sonando, la del snap más cercana (como las notas que se ponen al instante).
    fn placing_row(&self) -> i32 {
        if self.audio.is_playing() {
            self.snap_beat(self.cursor_beat).clamp(0, self.end_row())
        } else {
            self.cursor_row()
        }
    }

    /// Recalcula las notas del chart con las que se están poniendo, hasta `placing_row`.
    pub(super) fn apply_placing(&mut self) {
        let Some(p) = self.placer.as_ref() else { return };
        let notes = p.notes(self.placing_row());
        let Some(chart) = self.song.as_mut().and_then(|s| s.charts.get_mut(self.chart_idx)) else { return };
        if chart.notes != notes {
            chart.notes = notes;
            self.dirty = true;
            self.update_ticks();
        }
    }

    /// Termina de poner notas (cambio de chart, preview, deshacer, ventana sin foco): lo que ya
    /// se ve en el chart queda así.
    pub(super) fn stop_placing(&mut self) {
        self.placer = None;
    }

    /// Se soltó la tecla de una columna: su nota queda puesta y, con *jump to next note*, al
    /// soltar la última tecla el cursor baja un snap (como en ArrowVortex: con la música en
    /// pausa, una vez por salto y desde el final del hold).
    fn release_note_key(&mut self, col: usize) {
        let cur = self.placing_row();
        if let Some(p) = self.placer.as_mut() {
            p.release(col as u8, cur);
            self.apply_placing();
            if !self.placer.as_ref().map(|p| p.is_active()).unwrap_or(false) {
                self.placer = None;
            }
        }
        // Sin snap no avanza (como en ArrowVortex).
        if self.held_keys.release(col) && self.jump_next && !self.audio.is_playing() && self.has_snap() {
            self.move_snap(1);
        }
    }

    /// Silencia o devuelve el sonido de la música (los ticks siguen sonando).
    pub(super) fn toggle_mute(&mut self) {
        let muted = !self.audio.muted();
        self.audio.set_muted(muted);
        self.msg(if muted { "Música silenciada (M)" } else { "Música con sonido" });
    }

    fn toggle_jump_next(&mut self) {
        self.jump_next = !self.jump_next;
        self.msg(if self.jump_next { "Avanzar al poner una nota: activado" } else { "Avanzar al poner una nota: desactivado" });
    }

    pub(super) fn handle_input(&mut self, ctx: &egui::Context) {
        if text_input_active(ctx) {
            self.tab_presses = 0;
            return;
        }
        for _ in 0..std::mem::take(&mut self.tab_presses) {
            self.region_key();
        }
        let none = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND;
        let shift = Modifiers::SHIFT;
        let alt = Modifiers::ALT;
        let ctrl_shift = Modifiers { shift: true, ..Modifiers::COMMAND };

        let mut actions: Vec<Action> = Vec::new();
        ctx.input_mut(|i| {
            macro_rules! on {
                ($m:expr, $k:expr, $f:expr) => {
                    let n = take_key(i, $m, $k);
                    for _ in 0..n {
                        actions.push(Box::new($f));
                    }
                };
            }
            on!(ctrl, Key::O, |a: &mut App| a.request(Pending::OpenDialog));
            on!(ctrl_shift, Key::S, |a: &mut App| a.save(true));
            on!(ctrl, Key::S, |a: &mut App| a.save(false));
            on!(ctrl, Key::Z, |a: &mut App| a.undo_redo(true));
            on!(ctrl_shift, Key::Z, |a: &mut App| a.undo_redo(false));
            on!(ctrl, Key::Y, |a: &mut App| a.undo_redo(false));
            on!(none, Key::Space, |a: &mut App| a.toggle_play());
            on!(none, Key::L, |a: &mut App| a.toggle_loop());
            // Visual sync: mantener B (sin destruir) o Alt+B (destructivo) y mover el mouse.
            on!(none, Key::B, |a: &mut App| a.start_visual_sync(false));
            on!(alt, Key::B, |a: &mut App| a.start_visual_sync(true));
            // Editar un tipo de tempo en la fila del ancla (los atajos de ArrowVortex).
            let ctrl_alt = Modifiers { alt: true, ..Modifiers::COMMAND };
            for (key, kind) in [
                (Key::Q, SegKind::Bpm),
                (Key::W, SegKind::Stop),
                (Key::E, SegKind::Delay),
                (Key::R, SegKind::Warp),
                (Key::T, SegKind::TimeSig),
                (Key::Y, SegKind::Ticks),
                (Key::U, SegKind::Combo),
                (Key::I, SegKind::Speed),
                (Key::O, SegKind::Scroll),
                (Key::P, SegKind::Fake),
                (Key::L, SegKind::Label),
            ] {
                on!(ctrl_alt, key, move |a: &mut App| a.open_tempo_at_anchor(kind));
            }
            on!(none, Key::ArrowUp, |a: &mut App| a.move_snap(-1));
            on!(none, Key::ArrowDown, |a: &mut App| a.move_snap(1));
            on!(ctrl, Key::ArrowUp, |a: &mut App| a.jump_to_stream(true));
            on!(ctrl, Key::ArrowDown, |a: &mut App| a.jump_to_stream(false));
            on!(none, Key::ArrowLeft, |a: &mut App| a.snap_idx = a.snap_idx.saturating_sub(1));
            on!(none, Key::ArrowRight, |a: &mut App| a.snap_idx = (a.snap_idx + 1).min(a.last_snap_idx()));
            on!(shift, Key::PageUp, |a: &mut App| a.move_rows(-ROWS_PER_BEAT));
            on!(shift, Key::PageDown, |a: &mut App| a.move_rows(ROWS_PER_BEAT));
            on!(none, Key::PageUp, |a: &mut App| a.move_rows(-ROWS_PER_MEASURE));
            on!(none, Key::PageDown, |a: &mut App| a.move_rows(ROWS_PER_MEASURE));
            on!(none, Key::Home, |a: &mut App| a.jump_to_row(0));
            on!(none, Key::End, |a: &mut App| {
                let r = a.chart().map(|c| c.last_row()).unwrap_or(0);
                a.jump_to_row(r)
            });
            on!(none, Key::F5, |a: &mut App| a.select_chart(a.chart_idx.saturating_sub(1)));
            on!(none, Key::F6, |a: &mut App| a.select_chart(a.chart_idx + 1));
            on!(none, Key::F1, |a: &mut App| a.show_shortcuts = !a.show_shortcuts);
            on!(none, Key::F2, |a: &mut App| a.show_log = !a.show_log);
            on!(none, Key::F3, |a: &mut App| {
                let (b, n) = a.audio.ticks_enabled();
                a.audio.set_ticks_enabled(!b, n);
            });
            on!(none, Key::F4, |a: &mut App| {
                let (b, n) = a.audio.ticks_enabled();
                a.audio.set_ticks_enabled(b, !n);
            });
            on!(shift, Key::ArrowUp, |a: &mut App| a.audio.set_volume(a.audio.volume() + 0.05));
            on!(shift, Key::ArrowDown, |a: &mut App| a.audio.set_volume(a.audio.volume() - 0.05));
            on!(shift, Key::ArrowRight, |a: &mut App| a.audio.set_speed(a.audio.speed() + 0.05));
            on!(shift, Key::ArrowLeft, |a: &mut App| a.audio.set_speed(a.audio.speed() - 0.05));
            on!(ctrl, Key::Plus, |a: &mut App| a.view.scale_notes(1.1));
            on!(ctrl, Key::Equals, |a: &mut App| a.view.scale_notes(1.1));
            on!(ctrl, Key::Minus, |a: &mut App| a.view.scale_notes(1.0 / 1.1));
            on!(none, Key::Plus, |a: &mut App| a.zoom(1.2));
            on!(none, Key::Equals, |a: &mut App| a.zoom(1.2));
            on!(none, Key::Minus, |a: &mut App| a.zoom(1.0 / 1.2));
            on!(ctrl, Key::B, |a: &mut App| a.tempo_tool(TempoTool::BoundingBpm));
            on!(ctrl, Key::R, |a: &mut App| a.requantize_selection());
            on!(none, Key::Slash, |a: &mut App| a.slash_key());
            // En teclados españoles `/` se escribe con Shift+7.
            on!(shift, Key::Slash, |a: &mut App| a.slash_key());
            // La tecla bajo Esc (` en inglés, º en español), como "accent" en ArrowVortex.
            on!(none, Key::Backtick, |a: &mut App| a.convert_selection(Convert::HoldsRolls));
            on!(shift, Key::R, |a: &mut App| a.view.reverse = !a.view.reverse);
            on!(shift, Key::V, |a: &mut App| a.view.time_based = !a.view.time_based);
            on!(shift, Key::M, |a: &mut App| a.view.show_minimap = !a.view.show_minimap);
            on!(none, Key::M, |a: &mut App| a.toggle_mute());
            on!(shift, Key::J, |a: &mut App| a.toggle_jump_next());
            on!(shift, Key::T, |a: &mut App| {
                a.show_tempo = !a.show_tempo;
                a.tempo_row_pin = None;
            });
            on!(shift, Key::P, |a: &mut App| a.show_song_props = !a.show_song_props);
            on!(shift, Key::C, |a: &mut App| a.show_chart_props = !a.show_chart_props);
            on!(shift, Key::N, |a: &mut App| a.open_new_chart());
            on!(ctrl, Key::Delete, |a: &mut App| a.ask_delete_chart());
            on!(shift, Key::S, |a: &mut App| a.show_tempo = true);

            // Selección y espejo (teclas de ArrowVortex: T vertical, Y horizontal, G completo).
            on!(none, Key::Escape, |a: &mut App| a.clear_selection());
            on!(none, Key::Delete, |a: &mut App| a.delete_selection());
            on!(none, Key::Backspace, |a: &mut App| a.delete_selection());
            on!(ctrl_shift, Key::A, |a: &mut App| a.select_everything());
            on!(ctrl, Key::A, |a: &mut App| a.select_all());
            on!(ctrl, Key::Home, |a: &mut App| {
                if let Some(sel) = a.need_selection() {
                    a.jump_to_row(sel.r0);
                }
            });
            on!(ctrl, Key::End, |a: &mut App| {
                if let Some(sel) = a.need_selection() {
                    a.jump_to_row(sel.r1);
                }
            });
            on!(shift, Key::Home, |a: &mut App| a.select_from_cursor(true));
            on!(shift, Key::End, |a: &mut App| a.select_from_cursor(false));
            on!(none, Key::T, |a: &mut App| a.mirror_selection(false, true));
            on!(none, Key::Y, |a: &mut App| a.mirror_selection(true, false));
            on!(none, Key::G, |a: &mut App| a.mirror_selection(true, true));

            // Ctrl+C / Ctrl+X / Ctrl+V llegan como eventos propios, no como teclas. Ctrl+Shift+V
            // también llega como Paste: es *Insert Paste* (Shift+Insert, que Windows también
            // usa para pegar, no lleva Ctrl y es el pegado normal).
            let insert_paste = i.modifiers.command && i.modifiers.shift;
            let mut clip_events: Vec<(u8, Option<String>)> = Vec::new();
            i.events.retain(|e| match e {
                Event::Copy => {
                    clip_events.push((0, None));
                    false
                }
                Event::Cut => {
                    clip_events.push((1, None));
                    false
                }
                Event::Paste(t) => {
                    clip_events.push((2, Some(t.clone())));
                    false
                }
                _ => true,
            });
            for (kind, text) in clip_events {
                let ctx2 = ctx.clone();
                actions.push(Box::new(move |a: &mut App| match kind {
                    0 => a.copy_selection(&ctx2, false),
                    1 => a.copy_selection(&ctx2, true),
                    _ => a.paste(text, insert_paste),
                }));
            }
            on!(shift, Key::G, |a: &mut App| {
                a.view.apply_scrolls = !a.view.apply_scrolls;
                if a.view.apply_scrolls {
                    a.view.time_based = false;
                }
            });

            // Teclas de columna: 1..9, 0.
            const COL_KEYS: [Key; 10] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0];
            let mut presses: Vec<(usize, Modifiers)> = Vec::new();
            let mut releases: Vec<usize> = Vec::new();
            i.events.retain(|e| match e {
                Event::Key { key, pressed, repeat, modifiers, .. } => {
                    if let Some(col) = COL_KEYS.iter().position(|k| k == key) {
                        if *pressed && !*repeat && !modifiers.command {
                            presses.push((col, *modifiers));
                        } else if !*pressed {
                            releases.push(col);
                        }
                        false
                    } else {
                        true
                    }
                }
                _ => true,
            });
            for (col, m) in presses {
                actions.push(Box::new(move |a: &mut App| {
                    let acted = if m.alt { a.press_note_key(col, NoteKind::Mine, false) } else { a.press_note_key(col, NoteKind::Tap, m.shift) };
                    if acted {
                        a.held_keys.press(col);
                    }
                }));
            }
            for col in releases {
                actions.push(Box::new(move |a: &mut App| a.release_note_key(col)));
            }
            // Si la ventana pierde el foco con una tecla apretada, su "soltar" no llega.
            if i.events.iter().any(|e| matches!(e, Event::WindowFocused(false))) {
                actions.push(Box::new(|a: &mut App| {
                    a.held_keys.clear();
                    a.stop_placing();
                }));
            }
            let _ = alt;
        });
        for f in actions {
            f(self);
        }
    }

    pub(super) fn handle_field_mouse(&mut self, ui: &egui::Ui, response: &egui::Response, layout: &Layout) {
        if response.hovered() {
            let mut steps = 0i32;
            let mut zoom_steps = 0i32;
            let mut scale_steps = 0i32;
            // Sin snap, la rueda mueve el cursor libre (en pasos de la rueda, con fracciones).
            let free = !self.has_snap();
            let mut free_steps = 0.0f32;
            ui.input(|i| {
                for e in &i.events {
                    if let Event::MouseWheel { unit, delta, modifiers } = e {
                        let d = match unit {
                            egui::MouseWheelUnit::Point => delta.y / 50.0,
                            egui::MouseWheelUnit::Line => delta.y,
                            egui::MouseWheelUnit::Page => delta.y * 4.0,
                        };
                        if free && !modifiers.command {
                            free_steps += d;
                            continue;
                        }
                        self.wheel_accum += d;
                        let whole = self.wheel_accum.trunc() as i32;
                        self.wheel_accum -= whole as f32;
                        if modifiers.command && modifiers.alt {
                            scale_steps += whole;
                        } else if modifiers.command {
                            zoom_steps += whole;
                        } else {
                            steps += whole;
                        }
                    }
                }
            });
            if zoom_steps != 0 {
                self.zoom(1.2f32.powi(zoom_steps));
            }
            if scale_steps != 0 {
                self.view.scale_notes(1.1f32.powi(scale_steps));
            }
            if steps != 0 {
                let dir = if self.view.reverse { 1 } else { -1 };
                self.move_snap(steps * dir);
            }
            if free_steps != 0.0 {
                // Como ArrowVortex: 128 px por paso de la rueda, hacia arriba en la pantalla con
                // la rueda hacia arriba (en reverse, hacia adelante en el chart).
                let y = layout.base_y - free_steps * FREE_WHEEL_PX;
                let beat = layout.beat_at_y(&self.table, y);
                self.jump_to_beat(beat);
            }
        }
        // Caja de tempo bajo el mouse: cursor de mano y ayuda (como el *tempo help* de ArrowVortex).
        let box_at = |pos: egui::Pos2| layout.boxes.iter().rev().find(|b| b.rect.contains(pos)).map(|b| (b.kind, b.row));
        let pointer_down = ui.input(|i| i.pointer.any_down());
        if let Some((kind, row)) = response.hover_pos().and_then(box_at) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if !pointer_down && self.drag_start.is_none() {
                let value = self.timing().and_then(|td| edit::seg_at(td, kind, row));
                if let Some(value) = value {
                    response.clone().on_hover_ui_at_pointer(|ui| {
                        ui.label(RichText::new(format!("{} {}", kind.name(), edit::seg_value_text(kind, &value))).strong().color(super::theme::readable(notefield::seg_color(kind), ui.visuals())));
                        ui.label(format!("Beat {:.3}", row_to_beat(row)));
                        ui.weak(kind.help());
                        ui.small("Clic: editar · Shift+clic: sumar o quitar de la selección");
                    });
                }
            }
        }

        // Arrastrar: rectángulo que selecciona notas (filas × columnas) y cajas de tempo.
        if response.drag_started_by(egui::PointerButton::Primary) {
            let start = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
            if let Some(pos) = start {
                let shift = ui.input(|i| i.modifiers.shift);
                let base = if shift { self.tempo_sel.clone() } else { Vec::new() };
                self.drag_start = Some(DragSel { beat: layout.beat_at_y(&self.table, pos.y), x: pos.x, base });
                self.sel_anchor = None;
            }
        }
        if let (Some(d), true) = (&self.drag_start, response.dragged_by(egui::PointerButton::Primary)) {
            if let Some(pos) = response.interact_pointer_pos() {
                let b1 = layout.beat_at_y(&self.table, pos.y);
                let (lo, hi) = (d.beat.min(b1), d.beat.max(b1));
                let r0 = (lo * ROWS_PER_BEAT as f64 - 1e-6).ceil() as i32;
                let r1 = (hi * ROWS_PER_BEAT as f64 + 1e-6).floor() as i32;
                let (x0, x1) = (d.x.min(pos.x), d.x.max(pos.x));
                // Notas: sólo si el rectángulo toca las columnas.
                let touches_field = x1 >= layout.left && x0 <= layout.right();
                let (c0, c1) = (layout.col_at_x_clamped(x0), layout.col_at_x_clamped(x1));
                // Cajas de tempo: las que el rectángulo toca en pantalla.
                let y0 = layout.y_of_row(&self.table, beat_to_row(d.beat));
                let area = egui::Rect::from_two_pos(egui::pos2(x0, y0), egui::pos2(x1, pos.y));
                let mut boxes = d.base.clone();
                for b in layout.boxes.iter().filter(|b| b.rect.intersects(area)) {
                    if !boxes.contains(&(b.kind, b.row)) {
                        boxes.push((b.kind, b.row));
                    }
                }
                self.selection = if touches_field && r1 >= r0 { Some(Selection { from_mouse: true, ..Selection::new(r0, r1, c0, c1) }) } else { None };
                self.tempo_sel = boxes;
                ui.painter().rect(
                    area,
                    0.0,
                    Color32::from_rgba_unmultiplied(130, 190, 255, 20),
                    egui::Stroke::new(1.0f32, Color32::from_rgb(130, 190, 255)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if response.drag_stopped() {
            self.drag_start = None;
            // La región del mouse se ajusta a las notas que agarró (de la primera a la última):
            // al copiar y pegar, la primera queda en el cursor, y Ctrl+B, stop y stutter usan
            // esos límites y no los bordes invisibles del rectángulo. Sin notas, no queda región
            // (y al copiar sólo cajas de tempo no se borran notas al pegar).
            let trimmed = match (&self.selection, self.chart()) {
                (Some(s), Some(c)) if s.from_mouse => Some(edit::trim_to_notes(&c.notes, s)),
                _ => None,
            };
            if let Some(t) = trimmed {
                self.selection = t;
            }
        }

        // Fila del snap más cercana a una posición del mouse.
        let snapped_row = |app: &App, y: f32| app.snap_beat(layout.beat_at_y(&app.table, y));

        // Clic del medio: llevar el cursor a esa fila (como en ArrowVortex).
        if response.middle_clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let row = snapped_row(self, pos.y);
                self.jump_to_row(row);
            }
        }

        // Clic izquierdo, como en ArrowVortex: sobre una caja de tempo la selecciona (con
        // Shift, la suma o la quita); en otro lugar quita la selección, sin mover el cursor.
        // Shift+clic sobre las columnas selecciona desde el cursor hasta ahí.
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let shift = ui.input(|i| i.modifiers.shift);
                if let Some(b) = box_at(pos) {
                    if shift {
                        match self.tempo_sel.iter().position(|s| *s == b) {
                            Some(i) => {
                                self.tempo_sel.remove(i);
                            }
                            None => self.tempo_sel.push(b),
                        }
                    } else {
                        self.selection = None;
                        self.sel_anchor = None;
                        self.tempo_sel = vec![b];
                    }
                    return;
                }
                let margin = 12.0;
                let on_field = pos.x >= layout.left - margin && pos.x <= layout.right() + margin;
                if shift && on_field {
                    let row = snapped_row(self, pos.y);
                    let cur = self.cursor_row();
                    self.selection = Some(Selection::rows(cur, row, self.num_cols()));
                    self.sel_anchor = None;
                } else {
                    self.clear_selection();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HeldKeys;

    #[test]
    fn held_keys_fire_once_per_jump() {
        let mut k = HeldKeys::default();
        // Un paso: apretar y soltar.
        k.press(2);
        assert!(k.release(2));
        // Un salto: sólo al soltar la segunda tecla.
        k.press(0);
        k.press(4);
        assert!(!k.release(0));
        assert!(k.release(4));
        // Soltar una tecla que no puso nada (columna fuera del estilo, Ctrl+número) no avanza.
        assert!(!k.release(7));
        // Tras perder el foco, la tecla que quedó apretada ya no cuenta.
        k.press(1);
        k.clear();
        assert!(!k.release(1));
    }
}
