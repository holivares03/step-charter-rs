//! Repetir una región en bucle (*Audio → Repetir en bucle*, L) para afinar la sincronía: al
//! llegar al final de la región, la música sigue desde su inicio, así se escucha un pedazo una
//! y otra vez mientras se mueven el offset o el BPM.
//!
//! La región va en filas, así sigue a las notas aunque cambie el timing; sus segundos se
//! recalculan en cada cuadro y van al audio, que hace el salto al sample (ver
//! `AudioPlayer::set_loop`). No se guarda en el simfile ni se deshace: es de la sesión.

use super::App;
use crate::simfile::timing::{row_to_beat, ROWS_PER_MEASURE};

/// Bucle más corto que se acepta, en segundos: uno más corto sería un zumbido.
const MIN_LOOP_SECONDS: f64 = 0.1;

/// Qué hace el bucle (tooltip del menú).
pub(super) const LOOP_HELP: &str = "Al llegar al final de la región, la música sigue desde su inicio: sirve para escuchar un pedazo una y otra vez mientras afinas el offset o el BPM. Sin selección, repite el compás del cursor. Si la música empieza fuera del bucle, salta a su inicio.";

/// Nombre de una región de filas: «compás 3», «compases 3–4» o «beats 12.50–14.00».
pub(super) fn loop_label(r0: i32, r1: i32) -> String {
    if r0 % ROWS_PER_MEASURE == 0 && r1 % ROWS_PER_MEASURE == 0 {
        let (m0, m1) = (r0 / ROWS_PER_MEASURE, r1 / ROWS_PER_MEASURE - 1);
        if m0 == m1 {
            return format!("compás {}", m0);
        }
        return format!("compases {}–{}", m0, m1);
    }
    format!("beats {:.2}–{:.2}", row_to_beat(r0), row_to_beat(r1))
}

impl App {
    /// Filas que repetiría L ahora y si son las de la selección (si no, el compás del cursor).
    pub(super) fn loop_candidate(&self) -> (i32, i32, bool) {
        match self.selection.as_ref().filter(|s| s.r1 > s.r0) {
            Some(s) => (s.r0, s.r1, true),
            None => {
                let r0 = self.cursor_row().div_euclid(ROWS_PER_MEASURE) * ROWS_PER_MEASURE;
                (r0, r0 + ROWS_PER_MEASURE, false)
            }
        }
    }

    /// Segundos del bucle con el timing del chart actual.
    pub(super) fn loop_times(&self) -> Option<(f64, f64)> {
        self.loop_rows.map(|(r0, r1)| (self.table.time_at_row(r0), self.table.time_at_row(r1)))
    }

    /// L: repite en bucle la selección (o el compás del cursor); si ya hay un bucle, lo quita.
    pub(super) fn toggle_loop(&mut self) {
        if self.loop_rows.take().is_some() {
            self.msg("Bucle quitado");
            return;
        }
        if self.song.is_none() {
            return;
        }
        let (r0, r1, _) = self.loop_candidate();
        let (t0, t1) = (self.table.time_at_row(r0), self.table.time_at_row(r1));
        if t1 - t0 < MIN_LOOP_SECONDS {
            self.msg("La región es muy corta para repetirla en bucle.");
            return;
        }
        self.loop_rows = Some((r0, r1));
        // Si la música suena fuera del bucle, salta a su inicio.
        if self.audio.is_playing() && !(t0..t1).contains(&self.cursor_time) {
            self.stop_placing();
            self.set_cursor_beat(row_to_beat(r0));
            self.audio.play(self.cursor_time);
        }
        self.msg(format!("Bucle: {} ({:.2} s). Espacio para reproducirlo; L para quitarlo", loop_label(r0, r1), t1 - t0));
    }

    /// Antes de reproducir: con bucle, si el cursor está fuera, va a su inicio.
    pub(super) fn cursor_into_loop(&mut self) {
        let Some(((t0, t1), (r0, _))) = self.loop_times().zip(self.loop_rows) else { return };
        if !(t0..t1).contains(&self.cursor_time) {
            self.set_cursor_beat(row_to_beat(r0));
        }
    }

    /// Pasa el bucle al audio, en segundos (cambian si cambia el timing). El preview de la
    /// canción no se repite.
    pub(super) fn sync_audio_loop(&mut self) {
        let want = self.loop_times().filter(|_| self.preview_stop.is_none());
        if want != self.applied_loop {
            self.audio.set_loop(want);
            self.applied_loop = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombre_del_bucle() {
        assert_eq!(loop_label(0, ROWS_PER_MEASURE), "compás 0");
        assert_eq!(loop_label(3 * ROWS_PER_MEASURE, 5 * ROWS_PER_MEASURE), "compases 3–4");
        assert_eq!(loop_label(48 * 12 + 24, 48 * 14), "beats 12.50–14.00");
    }
}
