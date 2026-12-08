//! *Tempo → Detectar BPM y offset* (el *Find BPM* de *Adjust sync* en ArrowVortex,
//! `Dialogs/AdjustSync.cpp`): analiza la música en segundo plano (`tempo_detect`) y propone
//! hasta 3 BPM. Sin selección analiza toda la canción (hasta 10 minutos) y «Aplicar» cambia el
//! BPM inicial y el offset de la canción, como el panel izquierdo; con selección analiza ese
//! tramo y «Aplicar» pone un cambio de BPM al inicio de la selección. En una muestra oficial
//! UCS el BPM está bloqueado: «Aplicar» sólo cambia el offset, con un candidato del BPM oficial.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::{fmt_time, pinned_window, window_pin, App, Loaded};
use crate::edit::{self, SegKind, SegValue};
use crate::simfile::timing::row_to_beat;
use crate::tempo_detect::{self, Progress, TempoResult};

/// Lo más largo que se analiza sin selección, como ArrowVortex.
const MAX_SECONDS: f64 = 600.0;
/// Lo más corto que se analiza: con menos no hay suficientes beats que medir.
const MIN_SECONDS: f64 = 3.0;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Una detección, en curso o terminada. Al soltarla se cancela si sigue corriendo.
pub(super) struct Detection {
    id: u64,
    /// `load_gen` de la canción analizada: si se abre otra, la detección se descarta.
    gen: u64,
    /// Fila donde empieza la selección analizada; `None` = toda la canción.
    row: Option<i32>,
    /// Qué se analizó, para mostrarlo.
    what: String,
    progress: Arc<Progress>,
    /// `None` mientras corre.
    results: Option<Vec<TempoResult>>,
    chosen: usize,
}

impl Drop for Detection {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}

/// El offset (#OFFSET) que pone un beat en los golpes de `t` moviendo lo menos posible el
/// actual: los beats detectados caen en `t.offset` más beats enteros, y el offset es menos el
/// segundo del beat 0. Así, si la sincronía ya estaba cerca, las notas no se corren beats
/// enteros. Redondeado al milisegundo, como lo muestra el panel.
fn offset_near(t: &TempoResult, current: f64) -> f64 {
    let spb = 60.0 / t.bpm;
    let k = ((-current - t.offset) / spb).round();
    (-(t.offset + k * spb) * 1000.0).round() / 1000.0
}

/// Por qué no se aplica el offset detectado en una muestra que viene corrida.
const SHIFTED_SAMPLE: &str = "El audio de esta muestra viene corrido más de un cuarto de beat respecto del Delay oficial: no se puede saber en qué beat calza, y si queda en otro, en la máquina todas las notas quedan un beat corridas. Mueve el offset a mano (revisa el aviso del panel izquierdo) o usa el audio de la canción oficial.";

/// ¿Es el mismo BPM? (el detector redondea a centésimas).
fn same_bpm(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

/// Un BPM sin ceros de más: 150, 135.5, 108.092.
fn fmt_bpm(bpm: f64) -> String {
    let s = format!("{:.3}", bpm);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl App {
    /// Empieza a detectar el BPM de la selección o, sin selección, de toda la canción.
    pub(super) fn start_detection(&mut self) {
        let Some(music) = self.music.clone() else {
            self.msg("La música todavía no termina de cargar.");
            return;
        };
        let sel = self.selection.as_ref().filter(|s| s.r1 > s.r0).map(|s| (s.r0, s.r1));
        let duration = music.duration();
        let (t0, t1, row, what) = match sel {
            Some((r0, r1)) => {
                let (t0, t1) = (self.table.time_at_row(r0).max(0.0), self.table.time_at_row(r1).min(duration));
                (t0, t1, Some(r0), format!("la selección, beats {:.2}–{:.2} ({:.1} s)", row_to_beat(r0), row_to_beat(r1), (t1 - t0).max(0.0)))
            }
            None => {
                let t1 = duration.min(MAX_SECONDS);
                let what = if duration > MAX_SECONDS { format!("los primeros {}", fmt_time(t1)) } else { format!("toda la canción ({})", fmt_time(t1)) };
                (0.0, t1, None, what)
            }
        };
        if t1 - t0 < MIN_SECONDS {
            self.msg(format!("Hay muy poca música que analizar: se necesitan al menos {:.0} segundos.", MIN_SECONDS));
            return;
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let progress = Arc::new(Progress::default());
        let (tx, ctx, p) = (self.tx.clone(), self.egui_ctx.clone(), progress.clone());
        std::thread::spawn(move || {
            let f0 = (t0 * music.rate as f64) as usize;
            let f1 = ((t1 * music.rate as f64) as usize).min(music.frames());
            let mono: Vec<f32> = music.samples[f0 * 2..f1 * 2].as_chunks::<2>().0.iter().map(|c| (c[0] + c[1]) * 0.5).collect();
            let r = tempo_detect::detect(&mono, music.rate, &p);
            let _ = tx.send(Loaded::Tempo(id, r));
            ctx.request_repaint();
        });
        self.detection = Some(Detection { id, gen: self.load_gen, row, what, progress, results: None, chosen: 0 });
    }

    /// Llegó el resultado de una detección (`None` si se canceló).
    pub(super) fn on_detected(&mut self, id: u64, results: Option<Vec<TempoResult>>) {
        if !self.detection.as_ref().is_some_and(|d| d.id == id) {
            return;
        }
        match results {
            Some(r) => {
                if let Some(d) = self.detection.as_mut() {
                    d.results = Some(r);
                }
            }
            None => self.detection = None,
        }
    }

    /// Aplica el BPM elegido: a la canción (BPM inicial y offset, un solo paso de deshacer) o,
    /// si se analizó una selección, como cambio de BPM al inicio de ella.
    fn apply_detection(&mut self) {
        let Some(d) = self.detection.as_ref() else { return };
        let Some(t) = d.results.as_ref().and_then(|r| r.get(d.chosen)).copied() else { return };
        let row = d.row;
        // Muestra oficial UCS: el BPM está bloqueado; sólo el offset, y sólo con el BPM oficial.
        if let Some(s) = self.ucs_sample() {
            if row.is_some() {
                self.bpm_locked_notice();
                return;
            }
            let bpm = s.bpms.first().map_or(t.bpm, |b| b.bpm);
            if !same_bpm(t.bpm, bpm) {
                self.msg(format!("El BPM de la muestra oficial {} está bloqueado ({} BPM): elige un candidato con ese BPM.", s.code, s.bpm_text()));
                return;
            }
            let offset = offset_near(&t, s.offset());
            if super::ucs::offset_shift(&s, offset).1 {
                self.msg(SHIFTED_SAMPLE);
                return;
            }
            self.set_song_offset(offset);
            self.msg(format!("Offset {:.3} s aplicado a la canción (el BPM de la muestra oficial {} está bloqueado)", offset, s.code));
            return;
        }
        match row {
            None => {
                let Some(current) = self.song.as_ref().map(|s| s.timing.offset) else { return };
                let offset = offset_near(&t, current);
                self.set_song_bpm(t.bpm);
                self.set_song_offset(offset);
                self.msg(format!("BPM {} y offset {:.3} s aplicados a la canción (todos los charts)", fmt_bpm(t.bpm), offset));
            }
            Some(row) => {
                self.push_undo_timing();
                let Some(td) = self.edit_timing_mut() else { return };
                edit::seg_set(td, SegKind::Bpm, row, SegValue::Num(t.bpm));
                self.dirty = true;
                self.after_timing_change();
                let scope = if self.in_sync_mode() { "canción" } else { "este chart" };
                self.msg(format!("Cambio de BPM {} en el beat {:.3} ({})", fmt_bpm(t.bpm), row_to_beat(row), scope));
            }
        }
    }

    /// Ventana *Detectar BPM y offset*.
    pub(super) fn detect_window(&mut self, ctx: &egui::Context) {
        if self.detection.as_ref().is_some_and(|d| d.gen != self.load_gen) {
            self.detection = None;
        }
        if !self.show_detect {
            // Cerrar la ventana cancela la detección en curso.
            if self.detection.as_ref().is_some_and(|d| d.results.is_none()) {
                self.detection = None;
            }
            return;
        }
        if self.detect_autostart && self.music.is_some() {
            self.detect_autostart = false;
            self.start_detection();
        }
        let mut open = true;
        let title = "Detectar BPM y offset";
        let pin = self.is_pinned(title);
        let has_song = self.song.is_some();
        let has_music = self.music.is_some();
        let sel = self.selection.as_ref().filter(|s| s.r1 > s.r0).map(|s| (s.r0, s.r1));
        let current_offset = self.song.as_ref().map(|s| s.timing.offset).unwrap_or(0.0);
        let bpm_changes = self.song.as_ref().map(|s| s.timing.bpms.len()).unwrap_or(0);
        // Muestra oficial UCS: (BPM oficial, offset oficial). El offset propuesto es el más
        // cercano al oficial, así el beat 0 sigue siendo el de la máquina.
        let full_sample = self.ucs_sample();
        let sample = full_sample.as_ref().map(|s| (s.bpms.first().map_or(0.0, |b| b.bpm), s.offset(), s.bpm_text()));
        let offset_ref = sample.as_ref().map_or(current_offset, |s| s.1);
        // Si el offset detectado queda a más de un cuarto de beat del oficial, no se aplica.
        let too_far = |t: &TempoResult| full_sample.as_ref().is_some_and(|s| super::ucs::offset_shift(s, offset_near(t, s.offset())).1);
        let sync = self.in_sync_mode();
        let (mut start, mut cancel, mut apply, mut chosen) = (false, false, false, None);
        let running = self.detection.as_ref().is_some_and(|d| d.results.is_none());
        if running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let width = 330.0 * self.view.ui_scale;
        let win = super::fit_to_screen(pinned_window(ctx, title, pin), ctx).open(&mut open).resizable(false).default_width(width).show(ctx, |ui| {
            ui.set_max_width(width);
            if !has_song {
                ui.label("Abre un simfile primero.");
                return;
            }
            match (sel, &sample) {
                (Some((r0, r1)), Some(_)) => {
                    ui.label(format!(
                        "Analiza la selección (beats {:.2}–{:.2}). El BPM de la muestra oficial está bloqueado: no se puede aplicar un cambio de BPM.",
                        row_to_beat(r0),
                        row_to_beat(r1)
                    ));
                }
                (None, Some((_, _, bpm))) => {
                    ui.label(format!(
                        "Analiza toda la canción. El BPM de la muestra oficial está bloqueado ({} BPM): «Aplicar» sólo cambia el offset, con un candidato de ese BPM.",
                        bpm
                    ));
                }
                (Some((r0, r1)), None) => {
                    let scope = if sync { "la canción" } else { "este chart" };
                    ui.label(format!("Analiza la selección (beats {:.2}–{:.2}). «Aplicar» pone un cambio de BPM en el beat {:.2} ({}).", row_to_beat(r0), row_to_beat(r1), row_to_beat(r0), scope));
                }
                (None, None) => {
                    ui.label("Analiza toda la canción. «Aplicar» cambia el BPM inicial y el offset de la canción, en todos los charts.");
                    if bpm_changes > 1 {
                        ui.weak(format!("La canción tiene {} cambios de BPM: sólo cambia el primero. Para un tramo, selecciónalo antes de detectar.", bpm_changes));
                    }
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| match self.detection.as_ref().filter(|d| d.results.is_none()) {
                Some(d) => {
                    if ui.button("Cancelar").clicked() {
                        cancel = true;
                    }
                    ui.spinner();
                    ui.label(tempo_detect::STEPS[(d.progress.step.load(Ordering::Relaxed) as usize).min(tempo_detect::STEPS.len() - 1)]);
                }
                None => {
                    let label = if self.detection.is_some() { "Detectar de nuevo" } else { "Detectar" };
                    if ui.add_enabled(has_music, egui::Button::new(label)).on_disabled_hover_text("La música todavía no termina de cargar").clicked() {
                        start = true;
                    }
                }
            });
            let Some(d) = self.detection.as_ref() else { return };
            let Some(results) = d.results.as_ref() else { return };
            ui.separator();
            ui.weak(format!("Analizado: {}", d.what));
            if results.is_empty() {
                ui.vertical_centered(|ui| ui.weak("— no se encontró un BPM —"));
                return;
            }
            let official = |t: &TempoResult| sample.as_ref().is_none_or(|s| same_bpm(t.bpm, s.0));
            for (i, t) in results.iter().enumerate() {
                let text = match d.row {
                    None if !official(t) => format!("{} BPM · no es el BPM oficial · {:.0} %", fmt_bpm(t.bpm), t.fitness * 100.0),
                    None if too_far(t) => format!(
                        "{} BPM · offset {:.3} s: corrido más de ¼ de beat del oficial · {:.0} %",
                        fmt_bpm(t.bpm),
                        offset_near(t, offset_ref),
                        t.fitness * 100.0
                    ),
                    None => format!("{} BPM · offset {:.3} s · {:.0} %", fmt_bpm(t.bpm), offset_near(t, offset_ref), t.fitness * 100.0),
                    Some(_) => format!("{} BPM · {:.0} %", fmt_bpm(t.bpm), t.fitness * 100.0),
                };
                if ui.radio(d.chosen == i, text).on_hover_text("El porcentaje dice cuánto mejor encaja con los golpes que los otros candidatos").clicked() {
                    chosen = Some(i);
                }
            }
            ui.add_space(4.0);
            let chosen_t = results.get(d.chosen);
            let can_apply = sample.is_none() || (d.row.is_none() && chosen_t.is_some_and(|t| official(t) && !too_far(t)));
            let why_not = match chosen_t {
                _ if d.row.is_some() => "El BPM de la muestra oficial está bloqueado",
                Some(t) if official(t) => SHIFTED_SAMPLE,
                _ => "Ese candidato no tiene el BPM oficial de la muestra",
            };
            if ui.add_enabled(can_apply, egui::Button::new("Aplicar")).on_disabled_hover_text(why_not).clicked() {
                apply = true;
            }
            if d.row.is_none() && sample.is_some() {
                ui.weak(
                    "El offset sólo acomoda el audio con que charteas: al exportar se usa el Delay oficial. Si el detectado queda \
                     a más de un cuarto de beat del oficial, no se aplica: no se puede saber en qué beat calza el audio.",
                );
            } else if d.row.is_none() {
                ui.weak("Si las notas quedan en el contratiempo, corre el primer beat con −½ o +½ en el panel izquierdo. Un BPM al doble o a la mitad también sirve: elige el que tenga sentido para el chart.");
            }
        });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), title, pin);
        self.set_pinned(title, pin);
        self.show_detect = open;

        if let (Some(i), Some(d)) = (chosen, self.detection.as_mut()) {
            d.chosen = i;
        }
        if cancel {
            self.detection = None;
        }
        if start {
            self.start_detection();
        }
        if apply {
            self.apply_detection();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_mas_cercano_al_actual() {
        let t = TempoResult { bpm: 150.0, offset: 0.045, fitness: 1.0 }; // un beat = 0,4 s
        assert_eq!(offset_near(&t, 0.0), -0.045);
        assert_eq!(offset_near(&t, -0.3), -0.445);
        // Offset positivo: la música empieza después del beat 0.
        assert_eq!(offset_near(&t, 0.3), 0.355);
    }

    #[test]
    fn muestra_corrida_no_se_aplica() {
        use crate::simfile::timing::BpmSeg;
        use crate::simfile::ucs::Sample;
        // CS833: 130 BPM, Delay 45; en su mp3 el detector encuentra los beats a 257 ms.
        let s = Sample { code: "CS833".into(), delay_ms: 45.0, bpms: vec![BpmSeg { row: 0, bpm: 130.0 }] };
        let t = TempoResult { bpm: 130.0, offset: 0.257, fitness: 1.0 };
        let off = offset_near(&t, s.offset());
        assert_eq!(off, -0.257);
        assert!(crate::app::ucs::offset_shift(&s, off).1, "−212 ms: más de un cuarto de beat");
        // CS019: 142 BPM, Delay 160, beats a 156 ms: se aplica.
        let s = Sample { code: "CS019".into(), delay_ms: 160.0, bpms: vec![BpmSeg { row: 0, bpm: 142.0 }] };
        let t = TempoResult { bpm: 142.0, offset: 0.156, fitness: 1.0 };
        assert!(!crate::app::ucs::offset_shift(&s, offset_near(&t, s.offset())).1);
        assert!(same_bpm(130.004, 130.0) && !same_bpm(130.5, 130.0));
    }

    #[test]
    fn bpm_sin_ceros_de_mas() {
        assert_eq!(fmt_bpm(150.0), "150");
        assert_eq!(fmt_bpm(135.5), "135.5");
        assert_eq!(fmt_bpm(108.0921), "108.092");
    }
}
