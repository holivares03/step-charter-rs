//! Edición de tempo: herramientas del menú *Tempo*, insertar o borrar beats, offset y BPM de
//! la canción, editor de tempo (Shift+T) y editor de la caja de tempo seleccionada.

use egui::RichText;

use super::{App, fmt_beats, text_input_active, window_pin};
use crate::edit::{self, SegKind, SegValue, TempoClip};
use crate::notefield;
use crate::simfile::timing::{beat_to_row, row_to_beat, TimingData, ROWS_PER_BEAT};
use crate::simfile::ucs::Sample;

/// Acciones del editor de tempo (se aplican después de dibujar la ventana).
enum TempoAction {
    Set(SegKind, i32, SegValue),
    Remove(SegKind, i32),
    /// Mover un segmento de una fila a otra (editor de la caja seleccionada).
    Move(SegKind, i32, i32),
    Tool(TempoTool),
    /// Una herramienta en una fila dada (el editor de tempo fijo en la fila del mouse).
    ToolAt(TempoTool, i32),
    /// El editor de tempo vuelve a seguir al cursor.
    FollowCursor,
    Jump(i32),
    /// Insertar (filas > 0) o borrar (filas < 0) en el cursor; `true` = en todos los charts.
    InsertRows(i32, bool),
}

/// Herramientas del menú *Tempo* (también como botones en el editor de tempo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TempoTool {
    /// Ctrl+B: cambios de BPM sin cambiar el valor en los extremos de la selección o en el cursor.
    BoundingBpm,
    RegionStop,
    RegionStutter,
    CopyTempo,
    PasteTempo,
}

/// Editor del valor de un segmento según su tipo. Devuelve el valor nuevo si cambió.
/// Con `focus`, el primer campo queda listo para escribir (Ctrl+Alt+Q…P).
fn seg_value_editor(ui: &mut egui::Ui, kind: SegKind, value: &SegValue, focus: bool) -> Option<SegValue> {
    let mut new: Option<SegValue> = None;
    let focus_on = |r: egui::Response| {
        if focus {
            r.request_focus();
        }
        r
    };
    ui.horizontal(|ui| match value.clone() {
        SegValue::Num(mut v) => {
            let unit = kind.unit();
            let mut dv = egui::DragValue::new(&mut v).suffix(if unit.is_empty() { String::new() } else { format!(" {}", unit) });
            dv = match kind {
                SegKind::Ticks => dv.speed(0.05).range(0.0..=1000.0).fixed_decimals(0),
                SegKind::Bpm => dv.speed(0.1).range(kind.min()..=100000.0).fixed_decimals(3),
                SegKind::Scroll | SegKind::Warp | SegKind::Fake => dv.speed(0.01).range(kind.min()..=100000.0).fixed_decimals(3),
                _ => dv.speed(0.001).range(kind.min()..=100000.0).fixed_decimals(3),
            };
            if focus_on(ui.add(dv)).changed() {
                new = Some(SegValue::Num(v));
            }
        }
        SegValue::Pair(mut a, mut b) => {
            let (ta, sep, tb) =
                if kind == SegKind::TimeSig { ("Beats por compás", "/", "Figura del beat") } else { ("Multiplicador al acertar", "·", "Multiplicador al fallar") };
            let ca = focus_on(ui.add(egui::DragValue::new(&mut a).speed(0.05).range(1..=1000))).on_hover_text(ta).changed();
            ui.label(sep);
            let cb = ui.add(egui::DragValue::new(&mut b).speed(0.05).range(1..=1000)).on_hover_text(tb).changed();
            if ca || cb {
                new = Some(SegValue::Pair(a, b));
            }
        }
        SegValue::Speed(mut r, mut d, mut u) => {
            let cr = focus_on(ui.add(egui::DragValue::new(&mut r).speed(0.01).range(-1000.0..=1000.0).fixed_decimals(3).suffix("x"))).on_hover_text("Factor de velocidad").changed();
            let cd = ui
                .add(egui::DragValue::new(&mut d).speed(0.01).range(0.0..=1000.0).fixed_decimals(3))
                .on_hover_text("Duración de la transición hasta el nuevo factor")
                .changed();
            let before = u;
            egui::ComboBox::from_id_salt("speed_unit").width(70.0).selected_text(if u == 1 { "segundos" } else { "beats" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut u, 0, "beats");
                ui.selectable_value(&mut u, 1, "segundos");
            });
            if cr || cd || u != before {
                new = Some(SegValue::Speed(r, d, u));
            }
        }
        SegValue::Label(mut t) => {
            if focus_on(ui.add(egui::TextEdit::singleline(&mut t).desired_width(150.0))).on_hover_text(kind.help()).changed() {
                new = Some(SegValue::Label(t));
            }
        }
    });
    new
}

/// Por qué no se pueden tocar los BPM de una muestra oficial UCS.
const BPM_LOCKED_TIP: &str = "BPM oficial de la muestra UCS: está bloqueado para que el chart funcione en la máquina. Para acomodar el audio, mueve el offset (panel izquierdo).";

/// Una fila del editor de tempo: nombre, editor según el tipo de valor y quitar / heredado.
/// Con `locked` (el BPM de una muestra oficial) se ve pero no se puede cambiar.
fn tempo_seg_row(ui: &mut egui::Ui, td: &TimingData, kind: SegKind, row: i32, actions: &mut Vec<TempoAction>, focus: bool, locked: bool) {
    let exact = edit::seg_at(td, kind, row);
    let value = edit::seg_effective(td, kind, row);
    let name = if exact.is_some() { RichText::new(kind.name()).strong() } else { RichText::new(kind.name()) };
    ui.label(name).on_hover_text(if locked { BPM_LOCKED_TIP } else { kind.help() });
    let new = ui.add_enabled_ui(!locked, |ui| seg_value_editor(ui, kind, &value, focus && !locked)).inner;
    if let Some(v) = new {
        actions.push(TempoAction::Set(kind, row, v));
    }
    ui.add_enabled_ui(!locked, |ui| ui.horizontal(|ui| {
        if exact.is_some() {
            let can = edit::seg_can_remove(td, kind, row);
            if ui.add_enabled(can, egui::Button::new("✖").small()).on_hover_text("Quitar este segmento").clicked() {
                actions.push(TempoAction::Remove(kind, row));
            }
        } else {
            ui.weak(if kind.inherits() { "heredado" } else { "—" });
        }
        if matches!(kind, SegKind::Bpm | SegKind::Scroll) {
            let v = value.num();
            if ui.small_button("×2").on_hover_text("Doblar").clicked() {
                actions.push(TempoAction::Set(kind, row, SegValue::Num(v * 2.0)));
            }
            if ui.small_button("÷2").on_hover_text("Mitad").clicked() {
                actions.push(TempoAction::Set(kind, row, SegValue::Num(v / 2.0)));
            }
        }
    }));
    ui.end_row();
}

impl App {
    /// Herramientas de tempo: BPM límite (Ctrl+B), selección → stop / stutter y copiar / pegar
    /// tempo. Actúan sobre el timing que usa el chart (el propio o el de la canción).
    pub(super) fn tempo_tool(&mut self, tool: TempoTool) {
        // Sin fila dada: la del ancla de la edición de tempo (el cursor o el mouse).
        let row = self.anchor_row(self.tempo_anchor);
        self.tempo_tool_at(tool, row);
    }

    /// Una herramienta de tempo con el BPM límite (sin selección) en `cursor`.
    pub(super) fn tempo_tool_at(&mut self, tool: TempoTool, cursor: i32) {
        if self.audio.is_playing() {
            return;
        }
        if matches!(tool, TempoTool::BoundingBpm | TempoTool::RegionStutter) && self.bpm_locked_notice() {
            return;
        }
        let sel = self.selection.clone();
        if tool == TempoTool::CopyTempo {
            let Some(sel) = self.need_selection() else { return };
            let Some(td) = self.timing() else { return };
            let clip = edit::copy_tempo(td, sel.r0, sel.r1);
            if clip.segs.is_empty() {
                self.msg("No hay cambios de tempo en la selección.");
            } else {
                self.msg(format!("Copiados {} cambios de tempo", clip.segs.len()));
                self.tempo_clipboard = Some(clip);
            }
            return;
        }
        let region = match (tool, &sel) {
            (TempoTool::RegionStop | TempoTool::RegionStutter, None) => {
                self.need_selection();
                return;
            }
            (_, Some(s)) => Some((s.r0, s.r1)),
            _ => None,
        };
        let mut clip = self.tempo_clipboard.clone();
        if tool == TempoTool::PasteTempo && clip.is_none() {
            self.msg("No hay tempo copiado (Tempo → Copiar tempo de la selección).");
            return;
        }
        // En una muestra oficial se pega todo menos los BPM.
        if let Some(c) = clip.as_mut().filter(|c| c.segs.iter().any(|s| s.0 == SegKind::Bpm)) {
            if self.bpm_locked_notice() {
                c.segs.retain(|s| s.0 != SegKind::Bpm);
                if c.segs.is_empty() {
                    return;
                }
            }
        }
        self.tempo_edit_active = false;
        self.push_undo_timing();
        let Some(td) = self.edit_timing_mut() else { return };
        let beat = |r: i32| row_to_beat(r);
        let result: Result<String, String> = match tool {
            TempoTool::BoundingBpm => {
                let rows = match region {
                    Some((r0, r1)) => vec![r0, r1],
                    None => vec![cursor],
                };
                match edit::add_bounding_bpms(td, &rows) {
                    0 => Err("Ya hay un cambio de BPM ahí (o es el beat 0).".to_string()),
                    1 => Ok("Agregado 1 cambio de BPM con el mismo valor".to_string()),
                    n => Ok(format!("Agregados {} cambios de BPM con el mismo valor", n)),
                }
            }
            TempoTool::RegionStop => {
                let (r0, r1) = region.unwrap_or((cursor, cursor));
                edit::region_to_stop(td, r0, r1)
                    .map(|s| format!("Stop de {:.3} s en el beat {:.3}; para no retrasar lo que sigue, borra esos beats", s, beat(r0)))
                    .ok_or_else(|| "La selección no dura nada.".to_string())
            }
            TempoTool::RegionStutter => {
                let (r0, r1) = region.unwrap_or((cursor, cursor));
                edit::region_to_stutter(td, r0, r1)
                    .map(|(half, bpm)| format!("Stutter en el beat {:.3}: stop de {:.3} s y {:.3} BPM", beat(r0), half, bpm))
                    .ok_or_else(|| "La selección es demasiado corta para un stutter.".to_string())
            }
            TempoTool::PasteTempo => {
                let clip = clip.unwrap_or(TempoClip { span: 0, segs: Vec::new() });
                let n = edit::paste_tempo(td, &clip, cursor);
                Ok(format!("Pegados {} cambios de tempo en el beat {:.3}", n, beat(cursor)))
            }
            TempoTool::CopyTempo => unreachable!(),
        };
        match result {
            Ok(m) => {
                self.dirty = true;
                self.after_timing_change();
                self.msg(m);
            }
            Err(m) => {
                // No cambió nada: se descarta el paso de deshacer.
                self.undo.pop();
                self.msg(m);
            }
        }
    }

    /// Inserta (`rows > 0`) o borra (`rows < 0`) filas en el cursor, desplazando notas y
    /// segmentos de timing: en este chart (y el timing que usa) o en todos los charts.
    fn insert_rows(&mut self, rows: i32, all_charts: bool) {
        if rows == 0 || self.audio.is_playing() {
            return;
        }
        let at = self.cursor_row();
        // En una muestra oficial, los cambios de BPM no se corren (ni se borran).
        if let (Some(_), Some(song)) = (self.ucs_sample(), self.song.as_ref()) {
            let moves = if all_charts {
                std::iter::once(&song.timing).chain(song.charts.iter().filter_map(|c| c.timing.as_ref())).any(|td| super::ucs::insert_moves_bpm(&td.bpms, at))
            } else {
                super::ucs::insert_moves_bpm(&song.chart_timing(self.chart_idx).bpms, at)
            };
            if moves {
                self.bpm_locked_notice();
                self.msg("No se insertaron ni borraron beats: correrían un cambio de BPM de la muestra oficial.");
                return;
            }
        }
        let Some(snap) = self.song_snapshot() else { return };
        self.push_entry(snap);
        self.tempo_edit_active = false;
        let idx = self.chart_idx;
        let Some(song) = self.song.as_mut() else { return };
        let mut removed = 0;
        if all_charts {
            edit::insert_rows_timing(&mut song.timing, at, rows);
            for c in song.charts.iter_mut() {
                if let Some(td) = c.timing.as_mut() {
                    edit::insert_rows_timing(td, at, rows);
                }
                removed += edit::insert_rows_notes(&mut c.notes, at, rows);
            }
        } else if idx < song.charts.len() {
            // Como cualquier cambio de tempo, queda sólo en este chart.
            let base = song.timing.clone();
            let td = song.charts[idx].timing.get_or_insert(base);
            edit::insert_rows_timing(td, at, rows);
            removed += edit::insert_rows_notes(&mut song.charts[idx].notes, at, rows);
        }
        self.selection = None;
        self.sel_anchor = None;
        self.notes_changed();
        let beats = rows.abs() as f64 / ROWS_PER_BEAT as f64;
        let what = match (rows > 0, rows.abs() == ROWS_PER_BEAT) {
            (true, true) => "Insertado",
            (true, false) => "Insertados",
            (false, true) => "Borrado",
            (false, false) => "Borrados",
        };
        let scope = if all_charts { "todos los charts" } else { "este chart" };
        let gone = if removed > 0 { format!("; {} notas eliminadas", removed) } else { String::new() };
        self.msg(format!("{} {} en el beat {:.3} ({}){}", what, fmt_beats(beats), row_to_beat(at), scope, gone));
    }

    /// Timing que editan el editor de tempo, las cajas y las herramientas: siempre el del chart
    /// actual. Los gimmicks y los cambios de tempo son de cada chart: si el chart usa el timing
    /// de la canción, primero se le crea uno propio (copia del de la canción), así el cambio no
    /// llega a los demás. El offset y el BPM inicial de la canción se editan en el panel
    /// izquierdo (`set_song_offset`, `set_song_bpm`).
    pub(super) fn edit_timing_mut(&mut self) -> Option<&mut TimingData> {
        // En modo sincronía (o sin charts) se edita el de la canción.
        if self.in_sync_mode() {
            return self.song.as_mut().map(|s| &mut s.timing);
        }
        let idx = self.chart_idx;
        self.song.as_mut()?.own_timing_mut(idx)
    }

    /// Cambia el offset de la canción y corre lo mismo el de los charts con timing propio (la
    /// música es la misma para todos). Un solo paso de deshacer por edición.
    pub(super) fn set_song_offset(&mut self, new: f64) {
        let Some(old) = self.song.as_ref().map(|s| s.timing.offset) else { return };
        if (new - old).abs() < 1e-9 {
            return;
        }
        self.meta_begin();
        if self.song.as_mut().map(|s| s.set_offset_all(new)).unwrap_or(false) {
            self.dirty = true;
            self.after_timing_change();
        }
    }

    /// Cambia el BPM inicial de la canción y el de los charts con timing propio que empezaban
    /// con ese mismo BPM. Los que empiezan con otro (un gimmick, como D5 de Rolling Christmas a
    /// 17,75) no se tocan.
    pub(super) fn set_song_bpm(&mut self, new: f64) {
        let Some(old) = self.song.as_ref().and_then(|s| s.timing.bpms.first()).map(|b| b.bpm) else { return };
        if new <= 0.0 || (new - old).abs() < 1e-9 || self.bpm_locked_notice() {
            return;
        }
        self.meta_begin();
        if self.song.as_mut().map(|s| s.set_first_bpm_all(new)).unwrap_or(false) {
            self.dirty = true;
            self.after_timing_change();
        }
    }

    /// Tras cambiar el timing: recalcular tablas y ticks, conservando el beat del cursor.
    pub(super) fn after_timing_change(&mut self) {
        let beat = self.cursor_beat;
        let playing = self.audio.is_playing();
        if !self.tempo_sel.is_empty() {
            let mut sel = std::mem::take(&mut self.tempo_sel);
            if let Some(td) = self.timing() {
                sel.retain(|&(k, r)| edit::seg_exists(td, k, r));
                self.tempo_sel = sel;
            }
        }
        self.rebuild_timing();
        self.set_cursor_beat(beat);
        if playing {
            self.audio.play(self.cursor_time);
        }
    }

    fn apply_tempo_actions(&mut self, ctx: &egui::Context, mut actions: Vec<TempoAction>) {
        // Los BPM de una muestra oficial no se tocan (los controles ya vienen desactivados).
        let touches_bpm = |a: &TempoAction| matches!(a, TempoAction::Set(SegKind::Bpm, ..) | TempoAction::Remove(SegKind::Bpm, _) | TempoAction::Move(SegKind::Bpm, ..));
        if actions.iter().any(touches_bpm) && self.bpm_locked_notice() {
            actions.retain(|a| !touches_bpm(a));
        }
        if actions.is_empty() {
            if !ctx.input(|i| i.pointer.any_down()) && !text_input_active(ctx) {
                self.tempo_edit_active = false;
            }
            return;
        }
        let mut changed = false;
        for a in actions {
            match a {
                TempoAction::Jump(r) => self.jump_to_row(r),
                TempoAction::InsertRows(rows, all) => {
                    self.insert_rows(rows, all);
                    changed = true;
                }
                TempoAction::Tool(tool) => self.tempo_tool(tool),
                TempoAction::ToolAt(tool, row) => self.tempo_tool_at(tool, row),
                TempoAction::FollowCursor => self.tempo_row_pin = None,
                TempoAction::Move(k, from, to) => {
                    let Some(td) = self.timing() else { continue };
                    let mut probe = td.clone();
                    match edit::seg_move(&mut probe, k, from, to) {
                        Ok(()) if from != to => {
                            if !self.tempo_edit_active {
                                self.push_undo_timing();
                                self.tempo_edit_active = true;
                            }
                            if let Some(td) = self.edit_timing_mut() {
                                *td = probe;
                            }
                            for s in self.tempo_sel.iter_mut().filter(|s| **s == (k, from)) {
                                s.1 = to;
                            }
                            changed = true;
                            // Si quedó fuera de la pantalla, el cursor la sigue (y con él su editor).
                            let visible = self.layout.as_ref().map(|l| l.visible_beats(&self.table));
                            if let Some((b0, b1)) = visible {
                                let b = row_to_beat(to);
                                if b < b0 || b > b1 {
                                    self.jump_to_row(to);
                                }
                            }
                        }
                        Ok(()) => {}
                        Err(m) => {
                            if self.messages.last().map(|(_, t)| t != &m).unwrap_or(true) {
                                self.msg(m);
                            }
                        }
                    }
                }
                TempoAction::Set(..) | TempoAction::Remove(..) => {
                    if !self.tempo_edit_active {
                        self.push_undo_timing();
                        self.tempo_edit_active = true;
                    }
                    let Some(td) = self.edit_timing_mut() else { continue };
                    match a {
                        TempoAction::Set(k, r, v) => edit::seg_set(td, k, r, v),
                        TempoAction::Remove(k, r) => {
                            edit::seg_remove(td, k, r);
                        }
                        _ => {}
                    }
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty = true;
            self.after_timing_change();
        }
    }

    pub(super) fn tempo_window(&mut self, ctx: &egui::Context) {
        if !self.show_tempo {
            return;
        }
        let mut open = true;
        let mut actions: Vec<TempoAction> = Vec::new();
        // La fila del mouse (Ctrl+Alt+Q…P con el ancla del mouse) o la del cursor.
        let pinned = self.tempo_row_pin;
        let row = pinned.unwrap_or_else(|| self.cursor_row());
        let focus = self.tempo_focus.take();
        let screen = ctx.screen_rect();
        let (mut ins_beats, mut ins_all) = (self.insert_beats, self.insert_all_charts);
        let pin = self.is_pinned("Tempo y sincronía");
        let win = super::fit_to_screen(super::pinned_window(ctx, "Tempo y sincronía", pin), ctx)
            .open(&mut open)
            .default_pos(egui::pos2(screen.right() - 360.0, screen.top() + 60.0))
            .default_width(330.0)
            .resizable(false)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("tempo_body").max_height(super::window_body_max_height(ctx)).show(ui, |ui| {
                    let Some(song) = self.song.as_ref() else {
                        ui.label("Abre un simfile primero.");
                        return;
                    };
                    let sync = self.in_sync_mode();
                    let td = if sync { &song.timing } else { song.chart_timing(self.chart_idx) };
                    let bpm_locked = Sample::from_song(song).is_some();
                    match song.charts.get(self.chart_idx).filter(|_| !sync) {
                        Some(chart) => {
                            ui.label(RichText::new(format!("Gimmicks y cambios de tempo de {}", chart.display_name())).strong());
                        }
                        None => {
                            ui.label(RichText::new("Tempo de la canción (modo sincronía)").strong());
                            ui.weak("Los cambios van al timing de la canción, el que usan los charts sin timing propio.");
                        }
                    }
                    ui.separator();

                    match pinned {
                        Some(_) => {
                            ui.horizontal(|ui| {
                                ui.label(format!("En la fila del mouse: beat {:.3}  (fila {})", row_to_beat(row), row));
                                if ui.small_button("Seguir el cursor").on_hover_text("Editar el tempo en la fila del cursor, como antes").clicked() {
                                    actions.push(TempoAction::FollowCursor);
                                }
                            });
                        }
                        None => {
                            ui.label(format!("En el cursor: beat {:.3}  (fila {})", row_to_beat(row), row));
                        }
                    }
                    egui::Grid::new("tempo_at_cursor").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                        for kind in SegKind::BASIC {
                            tempo_seg_row(ui, td, kind, row, &mut actions, focus == Some(kind), bpm_locked && kind == SegKind::Bpm);
                        }
                    });
                    ui.small("Si cambias un valor donde no hay segmento, se crea uno en esa fila.");
                    if bpm_locked {
                        ui.small("El BPM es el de la muestra oficial UCS: está bloqueado. Para acomodar el audio, mueve el offset en el panel izquierdo.");
                    }
                    ui.horizontal_wrapped(|ui| {
                        let has_sel = self.selection.is_some();
                        let tip = if has_sel {
                            "Cambios de BPM con el mismo valor al inicio y al final de la selección: no alteran la sincronía y permiten ajustar el tempo sólo entre ellos"
                        } else {
                            "Cambio de BPM con el mismo valor en el cursor: no altera la sincronía y sirve de límite para ajustar el tempo"
                        };
                        if ui.add_enabled(!bpm_locked, egui::Button::new("BPM límite (Ctrl+B)").small()).on_hover_text(tip).on_disabled_hover_text(BPM_LOCKED_TIP).clicked() {
                            actions.push(TempoAction::ToolAt(TempoTool::BoundingBpm, row));
                        }
                        let stop_tip = "Un stop en el inicio de la selección que dura lo mismo que ella (lo que sigue se retrasa: luego suele borrarse esa zona)";
                        if ui.add_enabled(has_sel, egui::Button::new("Selección → stop").small()).on_hover_text(stop_tip).clicked() {
                            actions.push(TempoAction::Tool(TempoTool::RegionStop));
                        }
                        let stutter_tip = "Gimmick: la mitad del tiempo de la selección es un stop y en la otra mitad pasan sus beats más rápido. No desfasa lo que sigue";
                        let stutter_off = if bpm_locked { BPM_LOCKED_TIP } else { "Selecciona un tramo primero" };
                        if ui.add_enabled(has_sel && !bpm_locked, egui::Button::new("Selección → stutter").small()).on_hover_text(stutter_tip).on_disabled_hover_text(stutter_off).clicked() {
                            actions.push(TempoAction::Tool(TempoTool::RegionStutter));
                        }
                    });
                    ui.separator();

                    // Con Ctrl+Alt+T…P (un tipo de StepMania 5), la sección se abre.
                    let open_sm5 = focus.is_some_and(|k| SegKind::SM5.contains(&k)).then_some(true);
                    egui::CollapsingHeader::new("StepMania 5: compás, ticks, combo, speed, scroll, fakes y labels")
                        .default_open(true)
                        .open(open_sm5)
                        .show(ui, |ui| {
                            egui::Grid::new("tempo_sm5").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                                for kind in SegKind::SM5 {
                                    tempo_seg_row(ui, td, kind, row, &mut actions, focus == Some(kind), false);
                                }
                            });
                        });
                    ui.separator();

                    ui.label(RichText::new("Insertar o borrar beats en el cursor").strong());
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut ins_beats).speed(0.25).range(0.0..=10000.0).max_decimals(3).suffix(" beats"));
                        if sync {
                            // Sin chart abierto, va a la canción y a todos los charts.
                            ui.weak("en la canción y todos los charts");
                        } else {
                            egui::ComboBox::from_id_salt("insert_target")
                                .selected_text(if ins_all { "Todos los charts" } else { "Este chart" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut ins_all, false, "Este chart");
                                    ui.selectable_value(&mut ins_all, true, "Todos los charts");
                                })
                                .response
                                .on_hover_text("A qué notas y cambios de tempo se aplica");
                        }
                    });
                    let ins_target = ins_all || sync;
                    let ins_rows = (ins_beats * ROWS_PER_BEAT as f64).round() as i32;
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(ins_rows > 0, egui::Button::new("Insertar"))
                            .on_hover_text("Desplaza hacia abajo las notas y los cambios de tempo desde el cursor")
                            .clicked()
                        {
                            actions.push(TempoAction::InsertRows(ins_rows, ins_target));
                        }
                        if ui
                            .add_enabled(ins_rows > 0, egui::Button::new("Borrar"))
                            .on_hover_text("Elimina las notas y los cambios de tempo de esa zona y sube lo que viene después")
                            .clicked()
                        {
                            actions.push(TempoAction::InsertRows(-ins_rows, ins_target));
                        }
                    });
                    ui.separator();

                    egui::CollapsingHeader::new("Todos los segmentos").default_open(false).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for kind in SegKind::ALL {
                                let list = edit::seg_list(td, kind);
                                if list.is_empty() {
                                    continue;
                                }
                                ui.strong(format!("{} ({})", kind.name(), list.len()));
                                for (r, v) in list {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("ir").clicked() {
                                            actions.push(TempoAction::Jump(r));
                                        }
                                        let can = edit::seg_can_remove(td, kind, r) && !(bpm_locked && kind == SegKind::Bpm);
                                        if ui.add_enabled(can, egui::Button::new("✖").small()).clicked() {
                                            actions.push(TempoAction::Remove(kind, r));
                                        }
                                        let txt = RichText::new(edit::seg_label(kind, r, &v)).monospace();
                                        ui.label(if r == row { txt.strong() } else { txt });
                                    });
                                }
                            }
                        });
                    });
                });
            });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), "Tempo y sincronía", pin);
        self.set_pinned("Tempo y sincronía", pin);
        self.show_tempo = open;
        self.insert_beats = ins_beats;
        self.insert_all_charts = ins_all;
        self.apply_tempo_actions(ctx, actions);
    }

    /// Editor junto a la caja de tempo seleccionada (cuando hay sólo una y ninguna nota
    /// seleccionada): valor, beat, borrar e ir al beat.
    pub(super) fn tempo_box_editor(&mut self, ctx: &egui::Context) {
        let mut actions: Vec<TempoAction> = Vec::new();
        let target = match (&self.selection, self.tempo_sel.as_slice(), &self.drag_start) {
            (None, [one], None) if self.tempo_box_auto => Some(*one),
            _ => None,
        };
        let rect = target.and_then(|(k, r)| self.layout.as_ref()?.boxes.iter().find(|b| b.kind == k && b.row == r).map(|b| b.rect));
        if let (Some((kind, row)), Some(rect), Some(td)) = (target, rect, self.timing()) {
            if let Some(value) = edit::seg_at(td, kind, row) {
                let (pivot, pos) = if kind.left_side() {
                    (egui::Align2::RIGHT_TOP, rect.right_bottom() + egui::vec2(0.0, 6.0))
                } else {
                    (egui::Align2::LEFT_TOP, rect.left_bottom() + egui::vec2(0.0, 6.0))
                };
                // Sólo el primer BPM no se puede borrar ni mover; en una muestra oficial, ningún BPM.
                let locked = kind == SegKind::Bpm && self.ucs_sample().is_some();
                let can_remove = edit::seg_can_remove(td, kind, row) && !locked;
                egui::Area::new(egui::Id::new("tempo_box_editor"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .pivot(pivot)
                    .constrain(true)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(kind.name()).strong().color(super::theme::readable(notefield::seg_color(kind), ui.visuals())))
                                    .on_hover_text(if locked { BPM_LOCKED_TIP } else { kind.help() });
                                if let Some(v) = ui.add_enabled_ui(!locked, |ui| seg_value_editor(ui, kind, &value, false)).inner {
                                    actions.push(TempoAction::Set(kind, row, v));
                                }
                                if matches!(kind, SegKind::Bpm | SegKind::Scroll) && !locked {
                                    let v = value.num();
                                    if ui.small_button("×2").on_hover_text("Doblar").clicked() {
                                        actions.push(TempoAction::Set(kind, row, SegValue::Num(v * 2.0)));
                                    }
                                    if ui.small_button("÷2").on_hover_text("Mitad").clicked() {
                                        actions.push(TempoAction::Set(kind, row, SegValue::Num(v / 2.0)));
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Beat");
                                let mut beat = row_to_beat(row);
                                let dv = egui::DragValue::new(&mut beat).speed(0.05).range(0.0..=100000.0).fixed_decimals(3);
                                let tip = match (can_remove, locked) {
                                    (true, _) => "Mover este cambio de tempo a otro beat",
                                    (false, true) => BPM_LOCKED_TIP,
                                    (false, false) => "El primer BPM no se puede mover",
                                };
                                if ui.add_enabled(can_remove, dv).on_hover_text(tip).on_disabled_hover_text(tip).changed() {
                                    actions.push(TempoAction::Move(kind, row, beat_to_row(beat)));
                                }
                                if ui.small_button("Ir").on_hover_text("Llevar el cursor a este beat").clicked() {
                                    actions.push(TempoAction::Jump(row));
                                }
                                let tip = match (can_remove, locked) {
                                    (true, _) => "Borrar este cambio de tempo (Supr)",
                                    (false, true) => BPM_LOCKED_TIP,
                                    (false, false) => "El primer BPM no se puede borrar",
                                };
                                if ui.add_enabled(can_remove, egui::Button::new("Borrar").small()).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                                    actions.push(TempoAction::Remove(kind, row));
                                }
                            });
                        });
                    });
            }
        }
        self.apply_tempo_actions(ctx, actions);
    }
}
