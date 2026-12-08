//! Visual sync (mantener B o Alt+B y mover el mouse) y el ancla de la edición de tempo, como en
//! la versión actual de ArrowVortex (`Editing.cpp`, `TempoMan.cpp`: *Shift row*, *Tempo edit
//! anchor* y *Visual sync anchor*).
//!
//! El visual sync lleva una línea de beat (la del ancla: la fila del mouse en el snap o la de
//! los receptores) al segundo que marca el mouse, ajustando el BPM:
//! - **B, sin destruir**: sólo entre los vecinos de esa fila (notas o cambios de tempo, a lo
//!   sumo un beat a cada lado): lo de antes y lo de después queda donde estaba.
//! - **Alt+B, destructivo**: cambia el BPM del cambio de BPM anterior, así que corre todo lo
//!   que sigue.
//! - En el beat 0 mueve el offset. En una muestra oficial UCS (el BPM bloqueado), en cualquier
//!   beat.
//!
//! Sólo en la vista por tiempo, como en ArrowVortex: el waveform queda quieto y la línea se
//! acomoda sobre el golpe. A diferencia de ArrowVortex, la cuenta incluye los stops y delays
//! del tramo, así sirve también en charts con gimmicks.

use serde::{Deserialize, Serialize};

use super::App;
use crate::edit::{self, SegKind, SegValue};
use crate::simfile::notes::Note;
use crate::simfile::timing::{row_to_beat, TimingData, ROWS_PER_BEAT};

/// Dónde se edita el tempo o se toma la línea del visual sync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Anchor {
    /// La fila del cursor (la de los receptores).
    #[default]
    Receptors,
    /// La línea del snap más cercana al puntero del mouse sobre el notefield.
    Mouse,
}

impl Anchor {
    pub(super) const ALL: [Anchor; 2] = [Anchor::Receptors, Anchor::Mouse];

    pub(super) fn name(self) -> &'static str {
        match self {
            Anchor::Receptors => "Fila de los receptores (el cursor)",
            Anchor::Mouse => "Fila del mouse (en el snap)",
        }
    }
}

/// Modo del visual sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SyncMode {
    NonDestructive,
    Destructive,
    Offset,
}

/// Visual sync en curso (mientras se mantiene B).
pub(super) struct VisualSync {
    mode: SyncMode,
    /// Fila que se mueve.
    pub(super) target: i32,
    /// Límites: el cambio de BPM anterior (destructivo) o los vecinos (sin destruir).
    pub(super) left: i32,
    pub(super) right: i32,
    /// El timing al empezar: cada movimiento se calcula desde él.
    base: TimingData,
    /// El cursor no se mueve mientras dura (la vista queda quieta).
    cursor_time: f64,
    /// Ya se avisó que el mouse pasó de un límite.
    warned: bool,
}

impl VisualSync {
    /// Los límites que se dibujan (sólo sin destruir; en el destructivo, el cambio de BPM).
    pub(super) fn bounds(&self) -> Option<(i32, i32)> {
        match self.mode {
            SyncMode::NonDestructive => Some((self.left, self.right)),
            SyncMode::Destructive => Some((self.left, self.left)),
            SyncMode::Offset => None,
        }
    }
}

/// Límites del visual sync sin destruir: la fila más cercana antes y después de `target` entre
/// los cambios de tempo y las notas (también el final de los holds), a lo sumo un beat a cada
/// lado, como en ArrowVortex.
pub(super) fn sync_bounds(target: i32, td: &TimingData, notes: &[&[Note]]) -> (i32, i32) {
    let mut left = ROWS_PER_BEAT * (target - 1).div_euclid(ROWS_PER_BEAT);
    let mut right = ROWS_PER_BEAT * target.div_euclid(ROWS_PER_BEAT) + ROWS_PER_BEAT;
    let mut take = |r: i32| {
        if left < r && r < target {
            left = r;
        }
        if target < r && r < right {
            right = r;
        }
    };
    for kind in SegKind::ALL {
        for (r, _) in edit::seg_list(td, kind) {
            take(r);
        }
    }
    for n in notes.iter().flat_map(|ns| ns.iter()) {
        take(n.row);
        if n.end_row > n.row {
            take(n.end_row);
        }
    }
    (left, right)
}

/// El cambio de BPM que rige justo antes de `target` (el que cambia el visual sync destructivo).
pub(super) fn previous_bpm_row(td: &TimingData, target: i32) -> i32 {
    td.bpms.iter().rfind(|b| b.row < target).map_or(0, |b| b.row)
}

/// BPM para que `beats` duren `span` segundos, si queda en un rango razonable.
fn bpm_for(beats: f64, span: f64) -> Option<f64> {
    let bpm = 60.0 * beats / span;
    (span > 1e-4 && bpm.is_finite() && bpm <= 100_000.0).then_some(bpm)
}

/// El timing con la fila `target` en el segundo `t`, a partir de `base`. El tiempo de stops y
/// delays entre los límites se conserva. Error si `t` pasa de un límite.
pub(super) fn shifted_timing(base: &TimingData, mode: SyncMode, target: i32, left: i32, right: i32, t: f64) -> Result<TimingData, &'static str> {
    let table = base.build_table();
    let beats = |a: i32, b: i32| (b - a) as f64 / ROWS_PER_BEAT as f64;
    // Lo que dura el tramo sin contar los beats (stops, delays…), con su BPM de antes.
    let extra = |a: i32, b: i32| (table.time_at_row(b) - table.time_at_row(a)) - beats(a, b) * 60.0 / base.bpm_at_row(a);
    let mut td = base.clone();
    // El BPM del principio, explícito: si no, uno nuevo más adelante regiría desde el beat 0.
    if td.bpms.first().is_none_or(|b| b.row > 0) {
        edit::seg_set(&mut td, SegKind::Bpm, 0, SegValue::Num(base.bpm_at_row(0)));
    }
    match mode {
        SyncMode::Destructive => {
            let span = t - table.time_at_row(left) - extra(left, target);
            let bpm = bpm_for(beats(left, target), span).ok_or("No se puede pasar del cambio de BPM anterior.")?;
            edit::seg_set(&mut td, SegKind::Bpm, left, SegValue::Num(bpm));
        }
        SyncMode::NonDestructive => {
            let (ex_l, ex_r) = (extra(left, target), extra(target, right));
            let after = base.bpm_at_row(right);
            let span_l = t - table.time_at_row(left) - ex_l;
            let span_r = table.time_at_row(right) - t - ex_r;
            let msg = "No se puede pasar de las notas o los cambios de tempo vecinos (con Alt+B se corre todo lo que sigue).";
            let bpm_l = bpm_for(beats(left, target), span_l).ok_or(msg)?;
            let bpm_r = bpm_for(beats(target, right), span_r).ok_or(msg)?;
            edit::seg_set(&mut td, SegKind::Bpm, left, SegValue::Num(bpm_l));
            edit::seg_set(&mut td, SegKind::Bpm, target, SegValue::Num(bpm_r));
            edit::seg_set(&mut td, SegKind::Bpm, right, SegValue::Num(after));
        }
        // Corre todo lo mismo: en el beat 0, el offset queda en −t.
        SyncMode::Offset => td.offset = base.offset + table.time_at_row(target) - t,
    }
    Ok(td)
}

impl App {
    /// La línea del snap más cercana al mouse sobre el notefield (`None` si no está encima).
    pub(super) fn mouse_row(&self) -> Option<i32> {
        let pos = self.egui_ctx.pointer_hover_pos()?;
        let layout = self.layout.as_ref()?;
        if !layout.rect.contains(pos) {
            return None;
        }
        Some(self.snap_beat(layout.beat_at_y(&self.table, pos.y)).max(0))
    }

    /// La fila de un ancla. Con la del mouse y el mouse fuera del notefield (un menú, una
    /// ventana), la del cursor.
    pub(super) fn anchor_row(&self, anchor: Anchor) -> i32 {
        match anchor {
            Anchor::Receptors => self.cursor_row(),
            Anchor::Mouse => self.mouse_row().unwrap_or_else(|| self.cursor_row()),
        }
    }

    /// Ctrl+Alt+Q…P: abre el editor de tempo en la fila del ancla con ese tipo listo para
    /// escribir (*Edit tempo* de ArrowVortex).
    pub(super) fn open_tempo_at_anchor(&mut self, kind: SegKind) {
        if self.song.is_none() {
            return;
        }
        self.tempo_row_pin = match self.tempo_anchor {
            Anchor::Mouse => self.mouse_row(),
            Anchor::Receptors => None,
        };
        self.tempo_focus = Some(kind);
        self.show_tempo = true;
    }

    /// B / Alt+B: empieza el visual sync con la línea del ancla.
    pub(super) fn start_visual_sync(&mut self, destructive: bool) {
        if self.visual_sync.is_some() || self.song.is_none() {
            return;
        }
        if self.audio.is_playing() {
            self.msg("Pausa la música para el visual sync.");
            return;
        }
        if !self.view.time_based {
            self.msg("El visual sync sólo funciona en la vista por tiempo (Shift+V), como en ArrowVortex.");
            return;
        }
        if self.mouse_row().is_none() {
            self.msg("Visual sync: pon el mouse sobre el notefield, mantén B y muévelo.");
            return;
        }
        let Some(base) = self.timing().cloned() else { return };
        let target = self.anchor_row(self.sync_anchor);
        // En una muestra oficial UCS el BPM está bloqueado: siempre se mueve el offset.
        let locked = self.ucs_sample().is_some();
        let (mode, left, right) = if target <= 0 || locked {
            (SyncMode::Offset, 0, 0)
        } else if destructive {
            (SyncMode::Destructive, previous_bpm_row(&base, target), 0)
        } else {
            // En modo sincronía el timing es el de la canción: también cuentan las notas de
            // los charts que lo usan.
            let notes: Vec<&[Note]> = match (self.chart(), self.song.as_ref()) {
                (Some(c), _) => vec![&c.notes[..]],
                (None, Some(s)) => s.charts.iter().filter(|c| c.timing.is_none()).map(|c| &c.notes[..]).collect(),
                _ => Vec::new(),
            };
            let (l, r) = sync_bounds(target, &base, &notes);
            (SyncMode::NonDestructive, l, r)
        };
        self.stop_placing();
        self.tempo_edit_active = false;
        // Un solo paso de deshacer. El offset es de la canción y de todos los charts.
        if mode == SyncMode::Offset {
            if let Some(e) = self.song_snapshot() {
                self.push_entry(e);
            }
        } else {
            self.push_undo_timing();
        }
        let what = match mode {
            SyncMode::Offset if target > 0 => format!("el beat {:.3} moviendo el offset (el BPM de la muestra oficial está bloqueado)", row_to_beat(target)),
            SyncMode::Offset => "el beat 0 (el offset)".to_string(),
            _ => format!("el beat {:.3}", row_to_beat(target)),
        };
        self.msg(format!("Visual sync: mueve el mouse para llevar {} al golpe; suelta B para terminar", what));
        self.visual_sync = Some(VisualSync { mode, target, left, right, base, cursor_time: self.cursor_time, warned: false });
    }

    /// Cada cuadro mientras dura: sigue al mouse, o termina al soltar B.
    pub(super) fn tick_visual_sync(&mut self, ctx: &egui::Context) {
        let Some(vs) = self.visual_sync.as_ref() else { return };
        if !ctx.input(|i| i.key_down(egui::Key::B)) {
            self.end_visual_sync();
            return;
        }
        let (Some(pos), Some(layout)) = (ctx.pointer_hover_pos(), self.layout.as_ref()) else { return };
        let t = layout.time_at_y(pos.y);
        let (mode, cursor_time) = (vs.mode, vs.cursor_time);
        match shifted_timing(&vs.base, vs.mode, vs.target, vs.left, vs.right, t) {
            Ok(td) => {
                if let Some(vs) = self.visual_sync.as_mut() {
                    vs.warned = false;
                }
                if mode == SyncMode::Offset {
                    if let Some(song) = self.song.as_mut() {
                        song.set_offset_all(td.offset);
                    }
                } else if let Some(dst) = self.edit_timing_mut() {
                    *dst = td;
                }
                self.dirty = true;
                self.rebuild_timing();
                // La vista no se mueve: el waveform queda quieto bajo el mouse.
                self.set_cursor_time(cursor_time);
            }
            Err(m) => {
                if let Some(vs) = self.visual_sync.as_mut().filter(|v| !v.warned) {
                    vs.warned = true;
                    self.msg(m);
                }
            }
        }
        ctx.request_repaint();
    }

    /// Termina el visual sync (al soltar B) y dice qué cambió.
    pub(super) fn end_visual_sync(&mut self) {
        let Some(vs) = self.visual_sync.take() else { return };
        let Some(td) = self.timing() else { return };
        let m = match vs.mode {
            SyncMode::Destructive => format!(
                "Visual sync: BPM del beat {:.3} de {:.3} a {:.3}",
                row_to_beat(vs.left),
                vs.base.bpm_at_row(vs.left),
                td.bpm_at_row(vs.left)
            ),
            SyncMode::NonDestructive => format!(
                "Visual sync: beat {:.3} movido sin correr lo demás (BPM {:.3} y {:.3} entre los beats {:.3} y {:.3})",
                row_to_beat(vs.target),
                td.bpm_at_row(vs.left),
                td.bpm_at_row(vs.target),
                row_to_beat(vs.left),
                row_to_beat(vs.right)
            ),
            SyncMode::Offset => format!("Visual sync: offset {:.3} s", td.offset),
        };
        self.msg(m);
        self.after_timing_change();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::notes::NoteKind;
    use crate::simfile::timing::{BpmSeg, StopSeg};

    const B: i32 = ROWS_PER_BEAT;

    #[test]
    fn destructivo_cambia_el_bpm_anterior() {
        let base = TimingData::default(); // 120 BPM: el beat 4 a los 2 s
        let td = shifted_timing(&base, SyncMode::Destructive, 4 * B, 0, 0, 2.2).unwrap();
        let table = td.build_table();
        assert!((table.time_at_row(4 * B) - 2.2).abs() < 1e-9);
        assert!((td.bpm_at_row(0) - 240.0 / 2.2).abs() < 1e-9);
        // Corre lo que sigue.
        assert!(table.time_at_row(8 * B) > 4.0);
        // No puede pasar del cambio de BPM anterior.
        assert!(shifted_timing(&base, SyncMode::Destructive, 4 * B, 0, 0, -0.5).is_err());
    }

    #[test]
    fn destructivo_con_un_stop_en_el_tramo() {
        let mut base = TimingData::default();
        base.stops.push(StopSeg { row: 2 * B, seconds: 0.5 });
        // El beat 4 a los 2,5 s (2 s de beats + 0,5 de stop); llevarlo a 3 s.
        let td = shifted_timing(&base, SyncMode::Destructive, 4 * B, 0, 0, 3.0).unwrap();
        assert!((td.build_table().time_at_row(4 * B) - 3.0).abs() < 1e-9);
        assert!((td.bpm_at_row(0) - 96.0).abs() < 1e-9);
    }

    #[test]
    fn sin_destruir_no_corre_lo_demas() {
        let base = TimingData::default();
        let (l, r) = sync_bounds(4 * B, &base, &[]);
        assert_eq!((l, r), (3 * B, 5 * B));
        let td = shifted_timing(&base, SyncMode::NonDestructive, 4 * B, l, r, 2.1).unwrap();
        let table = td.build_table();
        assert!((table.time_at_row(4 * B) - 2.1).abs() < 1e-9);
        assert!((table.time_at_row(3 * B) - 1.5).abs() < 1e-9, "antes, igual");
        assert!((table.time_at_row(5 * B) - 2.5).abs() < 1e-9, "el límite, igual");
        assert!((table.time_at_row(16 * B) - 8.0).abs() < 1e-9, "después, igual");
        assert!((td.bpm_at_row(5 * B) - 120.0).abs() < 1e-9);
        // No pasa de los límites.
        assert!(shifted_timing(&base, SyncMode::NonDestructive, 4 * B, l, r, 2.6).is_err());
        assert!(shifted_timing(&base, SyncMode::NonDestructive, 4 * B, l, r, 1.4).is_err());
    }

    #[test]
    fn limites_por_notas_y_tempo() {
        let mut base = TimingData::default();
        base.stops.push(StopSeg { row: 4 * B + 12, seconds: 0.1 });
        let notes = vec![Note::new(3 * B + 24, 0, NoteKind::Tap)];
        let (l, r) = sync_bounds(4 * B, &base, &[&notes]);
        assert_eq!((l, r), (3 * B + 24, 4 * B + 12));
        // Una fila entre beats: los beats de alrededor.
        assert_eq!(sync_bounds(4 * B + 6, &TimingData::default(), &[]), (4 * B, 5 * B));
    }

    #[test]
    fn offset_en_el_beat_0() {
        let td = shifted_timing(&TimingData::default(), SyncMode::Offset, 0, 0, 0, 0.25).unwrap();
        assert!((td.build_table().time_at_row(0) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn offset_desde_otro_beat() {
        // Muestra UCS (BPM bloqueado): llevar el beat 4 0,174 s más tarde corre sólo el offset.
        let mut base = TimingData { offset: -0.045, bpms: vec![BpmSeg { row: 0, bpm: 130.0 }], ..Default::default() };
        base.stops.push(StopSeg { row: B, seconds: 0.1 });
        let before = base.build_table().time_at_row(4 * B);
        let td = shifted_timing(&base, SyncMode::Offset, 4 * B, 0, 0, before + 0.174).unwrap();
        let table = td.build_table();
        assert!((table.time_at_row(4 * B) - (before + 0.174)).abs() < 1e-9);
        assert!((td.offset - (-0.045 - 0.174)).abs() < 1e-9);
        assert_eq!(td.bpms, base.bpms, "el BPM no cambia");
    }

    #[test]
    fn bpm_anterior() {
        let mut base = TimingData::default();
        edit::seg_set(&mut base, SegKind::Bpm, 8 * B, SegValue::Num(150.0));
        assert_eq!(previous_bpm_row(&base, 8 * B), 0, "el de la misma fila no cuenta");
        assert_eq!(previous_bpm_row(&base, 8 * B + 1), 8 * B);
    }
}
