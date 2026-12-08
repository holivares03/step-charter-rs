//! Selección de notas y cajas de tempo, portapapeles y transformaciones (espejos, convertir,
//! escalar, cambiar de lado o de jugador).

use super::App;
use crate::edit::{self, Clip, Convert, NoteFilter, SegKind, SegRef, Selection};
use crate::simfile::timing::TimingData;
use crate::simfile::Chart;

impl App {
    pub(super) fn clear_selection(&mut self) {
        self.selection = None;
        self.sel_anchor = None;
        self.drag_start = None;
        self.tempo_sel.clear();
    }

    pub(super) fn need_selection(&mut self) -> Option<Selection> {
        if self.selection.is_none() {
            self.msg("Primero selecciona una región (Tab, arrastrar con el mouse o Ctrl+A).");
        }
        self.selection.clone()
    }

    /// Región de todo el chart (todas las filas con notas y todas las columnas).
    fn whole_chart(&self) -> Option<Selection> {
        let c = self.chart()?;
        let first = c.notes.iter().map(|n| n.row).min().unwrap_or(0).min(0);
        Some(Selection::rows(first, c.last_row(), c.num_cols))
    }

    /// Selecciona por tipo de nota: dentro de la región actual o, si no hay, en todo el chart.
    fn select_filtered(&mut self, make: impl FnOnce(&Chart, &TimingData) -> NoteFilter) {
        let region = match &self.selection {
            Some(s) => Selection { filter: None, ..s.clone() },
            None => match self.whole_chart() {
                Some(r) => r,
                None => return,
            },
        };
        let (sel, n) = {
            let (Some(chart), Some(td)) = (self.chart(), self.timing()) else { return };
            let filter = make(chart, td);
            let sel = region.with_filter(filter);
            let n = edit::count_selected(&chart.notes, &sel);
            (sel, n)
        };
        let name = sel.filter.as_ref().map(|f| f.name()).unwrap_or_default();
        self.sel_anchor = None;
        self.selection = Some(sel);
        self.tempo_sel.clear();
        self.msg(format!("Seleccionadas {} {}", n, name));
    }

    /// Tab: empieza una región en el cursor; el segundo Tab la cierra.
    pub(super) fn region_key(&mut self) {
        let cur = self.cursor_row();
        let cols = self.num_cols();
        self.tempo_sel.clear();
        match self.sel_anchor.take() {
            Some(a) => {
                let sel = Selection::rows(a, cur, cols);
                let n = self.chart().map(|c| edit::count_selected(&c.notes, &sel)).unwrap_or(0);
                self.selection = Some(sel);
                self.msg(format!("Región seleccionada: {} notas", n));
            }
            None => {
                self.sel_anchor = Some(cur);
                self.selection = Some(Selection::rows(cur, cur, cols));
            }
        }
    }

    pub(super) fn select_all(&mut self) {
        self.sel_anchor = None;
        self.selection = self.whole_chart();
        self.tempo_sel.clear();
    }

    /// Ctrl+Shift+A: todas las notas y todos los cambios de tempo.
    pub(super) fn select_everything(&mut self) {
        self.select_all();
        if let Some(td) = self.timing() {
            self.tempo_sel = edit::segs_in_range(td, &SegKind::ALL, i32::MIN, i32::MAX);
        }
        let n = self.tempo_sel.len();
        self.msg(format!("Seleccionado todo el chart y {}", Self::count_text(0, n, false)));
    }

    /// Selecciona cambios de tempo de un tipo (o de todos): dentro de la región actual o, si no
    /// hay, en todo el chart. Quita la selección de notas, así lo que se haga después (borrar,
    /// copiar) sólo afecta a esos cambios de tempo.
    pub(super) fn select_tempo(&mut self, kind: Option<SegKind>) {
        let (r0, r1) = self.selection.as_ref().map(|s| (s.r0, s.r1)).unwrap_or((i32::MIN, i32::MAX));
        let kinds: Vec<SegKind> = match kind {
            Some(k) => vec![k],
            None => SegKind::ALL.to_vec(),
        };
        let Some(td) = self.timing() else { return };
        let refs = edit::segs_in_range(td, &kinds, r0, r1);
        let what = kind.map(|k| k.name().to_string()).unwrap_or_else(|| "todos los tipos".into());
        if refs.is_empty() {
            self.msg(format!("No hay cambios de tempo ({}) ahí.", what));
            return;
        }
        let n = refs.len();
        self.selection = None;
        self.sel_anchor = None;
        self.tempo_sel = refs;
        let verb = if n == 1 { "Seleccionado" } else { "Seleccionados" };
        self.msg(format!("{} {} ({})", verb, Self::count_text(0, n, false), what));
    }

    /// Selecciona las filas de `r0` a `r1` (incluidas) y lleva el cursor a `r0`, como los botones
    /// del stream breakdown de ArrowVortex. `what` va en el mensaje.
    pub(super) fn select_rows(&mut self, r0: i32, r1: i32, what: &str) {
        let Some(c) = self.chart() else { return };
        let sel = Selection::rows(r0, r1, c.num_cols);
        let n = edit::count_selected(&c.notes, &sel);
        self.sel_anchor = None;
        self.jump_to_row(r0);
        self.selection = Some(sel);
        self.tempo_sel.clear();
        self.msg(format!("Seleccionado {}: {} notas", what, n));
    }

    /// Selecciona desde el inicio hasta el cursor (`before`) o desde el cursor hasta el final.
    pub(super) fn select_from_cursor(&mut self, before: bool) {
        let Some(c) = self.chart() else { return };
        let cur = self.cursor_row();
        let (a, b) = if before {
            (c.notes.iter().map(|n| n.row).min().unwrap_or(0).min(0), cur)
        } else {
            (cur, c.last_row().max(cur))
        };
        let cols = c.num_cols;
        self.sel_anchor = None;
        self.selection = Some(Selection::rows(a, b, cols));
        self.tempo_sel.clear();
    }

    /// Ctrl+C / Ctrl+X: las notas de la selección y las cajas de tempo seleccionadas.
    pub(super) fn copy_selection(&mut self, ctx: &egui::Context, cut: bool) {
        let boxes = self.tempo_sel.clone();
        if boxes.is_empty() && self.need_selection().is_none() {
            return;
        }
        let sel = self.selection.clone();
        let (Some(chart), Some(td)) = (self.chart(), self.timing()) else { return };
        // Los cambios de tempo se copian relativos al inicio de la región (o al primero de ellos).
        let origin = sel.as_ref().map(|s| s.r0).unwrap_or_else(|| boxes.iter().map(|b| b.1).min().unwrap_or(0));
        let tempo = edit::copy_segs(td, &boxes, origin);
        let clip = match &sel {
            Some(s) => Clip { tempo, ..edit::copy(&chart.notes, s) },
            None => Clip::tempo_only(tempo),
        };
        let n_notes = clip.notes.len();
        let n_tempo = clip.tempo.len();
        ctx.copy_text(clip.to_text());
        self.clipboard = Some(clip);
        let what = Self::count_text(n_notes, n_tempo, sel.is_some());
        if cut && (n_notes > 0 || n_tempo > 0) && !self.audio.is_playing() {
            self.remove_selected(sel.as_ref(), &boxes, n_notes > 0);
            self.msg(format!("Cortado: {}", what));
        } else {
            self.msg(format!("Copiado: {}", what));
        }
    }

    /// "12 notas y 2 cambios de tempo" (sin las notas si `show_notes` es `false`).
    pub(super) fn count_text(notes: usize, tempo: usize, show_notes: bool) -> String {
        let n = if notes == 1 { "1 nota".to_string() } else { format!("{} notas", notes) };
        let t = if tempo == 1 { "1 cambio de tempo".to_string() } else { format!("{} cambios de tempo", tempo) };
        match (show_notes, tempo > 0) {
            (true, true) => format!("{} y {}", n, t),
            (true, false) => n,
            (false, _) => t,
        }
    }

    /// Borra las notas de `sel` (si `notes`) y los cambios de tempo `boxes`, en un solo paso de
    /// deshacer. Devuelve (notas borradas, cambios de tempo borrados).
    fn remove_selected(&mut self, sel: Option<&Selection>, boxes: &[SegRef], notes: bool) -> (usize, usize) {
        // Los BPM de una muestra oficial no se borran.
        let kept: Vec<SegRef>;
        let boxes = if boxes.iter().any(|b| b.0 == SegKind::Bpm) && self.bpm_locked_notice() {
            kept = boxes.iter().filter(|b| b.0 != SegKind::Bpm).copied().collect();
            &kept[..]
        } else {
            boxes
        };
        let timing = !boxes.is_empty();
        self.push_undo_for(notes, timing);
        let mut n_notes = 0;
        if notes {
            if let (Some(sel), Some(chart)) = (sel, self.chart_mut()) {
                n_notes = edit::delete(&mut chart.notes, sel);
            }
        }
        let n_tempo = match self.edit_timing_mut() {
            Some(td) if timing => edit::remove_segs(td, boxes),
            _ => 0,
        };
        if n_notes == 0 && n_tempo == 0 {
            // No cambió nada: se descarta el paso de deshacer.
            self.undo.pop();
            return (0, 0);
        }
        self.tempo_sel.clear();
        self.tempo_edit_active = false;
        self.dirty = true;
        if n_tempo > 0 {
            self.after_timing_change();
        }
        self.notes_changed();
        (n_notes, n_tempo)
    }

    /// Supr: borra las notas de la selección y las cajas de tempo seleccionadas.
    pub(super) fn delete_selection(&mut self) {
        if self.audio.is_playing() {
            return;
        }
        let boxes = self.tempo_sel.clone();
        if boxes.is_empty() && self.need_selection().is_none() {
            return;
        }
        let sel = self.selection.clone();
        let n = match (&sel, self.chart()) {
            (Some(s), Some(c)) => edit::count_selected(&c.notes, s),
            _ => 0,
        };
        if n == 0 && boxes.is_empty() {
            return;
        }
        let (n_notes, n_tempo) = self.remove_selected(sel.as_ref(), &boxes, n > 0);
        if n_notes == 0 && n_tempo == 0 {
            self.msg("El primer BPM no se puede borrar.");
            return;
        }
        let mut m = format!("Borrado: {}", Self::count_text(n_notes, n_tempo, n_notes > 0 || n_tempo == 0));
        if n_tempo < boxes.len() {
            m.push_str(" (el primer BPM no se borra)");
        }
        self.msg(m);
    }

    /// Pega en el cursor. `text` es el portapapeles del sistema (si trae notas o cambios de
    /// tempo de Step Charter se usa; si no, el portapapeles interno). Con `insert` (*Insert
    /// Paste*, Ctrl+Shift+V) no vacía la región: las notas que ya estaban se conservan y quedan
    /// seleccionadas sólo las pegadas.
    pub(super) fn paste(&mut self, text: Option<String>, insert: bool) {
        if self.audio.is_playing() {
            return;
        }
        let clip = text.as_deref().and_then(Clip::from_text).or_else(|| self.clipboard.clone());
        let Some(mut clip) = clip.filter(|c| c.with_notes || !c.tempo.is_empty()) else {
            self.msg("No hay nada copiado.");
            return;
        };
        // En una muestra oficial se pega todo menos los BPM.
        if clip.tempo.iter().any(|s| s.0 == SegKind::Bpm) && self.bpm_locked_notice() {
            clip.tempo.retain(|s| s.0 != SegKind::Bpm);
            if !clip.with_notes && clip.tempo.is_empty() {
                return;
            }
        }
        let Some(chart) = self.chart() else { return };
        // Adaptar los jugadores al chart de destino.
        let (target_player, _, use_tokens) = self.new_note_target(chart);
        let players = chart.players;
        let separated = chart.separated;
        for n in clip.notes.iter_mut() {
            if players <= 1 {
                if n.player != 0 || n.block != 0 {
                    edit::set_note_player(n, 0, false, false);
                }
            } else if n.player == 0 || n.player > players {
                edit::set_note_player(n, target_player, separated, use_tokens);
            } else {
                n.block = if separated { n.player - 1 } else { 0 };
            }
        }
        let at = self.cursor_row();
        let num_cols = chart.num_cols;
        let has_tempo = !clip.tempo.is_empty();
        self.push_undo_for(clip.with_notes, has_tempo);
        let mut added = 0;
        if clip.with_notes {
            let Some(chart) = self.chart_mut() else { return };
            let (sel, n) = if insert { edit::insert_paste(&mut chart.notes, &clip, at, num_cols) } else { edit::paste(&mut chart.notes, &clip, at, num_cols) };
            added = n;
            self.selection = Some(sel);
        } else {
            self.selection = None;
        }
        self.sel_anchor = None;
        self.tempo_sel.clear();
        if has_tempo {
            if let Some(td) = self.edit_timing_mut() {
                self.tempo_sel = edit::paste_segs(td, &clip.tempo, at);
            }
            self.tempo_edit_active = false;
            self.dirty = true;
            self.after_timing_change();
        }
        self.notes_changed();
        let n_tempo = self.tempo_sel.len();
        let verb = if insert && clip.with_notes { "Pegado sin borrar" } else { "Pegado" };
        self.msg(format!("{}: {}", verb, Self::count_text(added, n_tempo, clip.with_notes)));
    }

    /// Códigos de los menús de selección por tipo: 0..8 tipos, 50+p jugador, 100+q cuantización.
    pub(super) fn select_by_code(&mut self, code: u8) {
        match code {
            0 => self.select_filtered(|_, _| NoteFilter::Steps),
            1 => self.select_filtered(|c, _| NoteFilter::jumps(&c.notes)),
            2 => self.select_filtered(|_, _| NoteFilter::Mines),
            3 => self.select_filtered(|_, _| NoteFilter::Holds),
            4 => self.select_filtered(|_, _| NoteFilter::Rolls),
            5 => self.select_filtered(|_, _| NoteFilter::Lifts),
            6 => self.select_filtered(|_, _| NoteFilter::Fakes),
            7 => self.select_filtered(|c, td| NoteFilter::warped(&c.notes, td)),
            8 => self.select_filtered(|_, _| NoteFilter::Specials),
            51..=59 => self.select_filtered(move |_, _| NoteFilter::Player(code - 50)),
            100.. => {
                let q = (code - 100) as i32;
                let q = if q == 155 { 192 } else { q };
                self.select_filtered(move |_, _| NoteFilter::Quant(q));
            }
            _ => {}
        }
    }

    /// Espejo de la selección: horizontal (izq↔der), vertical (arriba↔abajo) o ambos.
    pub(super) fn mirror_selection(&mut self, horizontal: bool, vertical: bool) {
        let Some(chart) = self.chart() else { return };
        let mut perm: Vec<usize> = (0..chart.num_cols).collect();
        for (on, h) in [(horizontal, true), (vertical, false)] {
            if on {
                let p = chart.style.mirror_perm(h);
                perm = perm.iter().map(|&c| p.get(c).copied().unwrap_or(c)).collect();
            }
        }
        let what = match (horizontal, vertical) {
            (true, true) => "Espejo completo",
            (true, false) => "Espejo horizontal",
            _ => "Espejo vertical",
        };
        self.permute_selection(perm, what);
    }

    /// Pasa las notas seleccionadas a la otra mitad del pad (en double, de P1 a P2) sin espejarlas.
    pub(super) fn switch_side(&mut self) {
        let perm = edit::side_perm(self.num_cols());
        self.permute_selection(perm, "Cambio de lado");
    }

    /// Mueve de columna las notas seleccionadas según `perm` (espejos y cambio de lado).
    fn permute_selection(&mut self, perm: Vec<usize>, what: &str) {
        let Some(sel) = self.need_selection() else { return };
        if self.audio.is_playing() {
            return;
        }
        let Some(chart) = self.chart() else { return };
        if edit::count_selected(&chart.notes, &sel) == 0 {
            self.msg("No hay notas en la selección.");
            return;
        }
        self.push_undo();
        let Some(chart) = self.chart_mut() else { return };
        let n = edit::mirror(&mut chart.notes, &sel, &perm);
        // Las columnas de la región también se mueven.
        let mapped: Vec<usize> = (sel.c0..=sel.c1).map(|c| perm.get(c).copied().unwrap_or(c)).collect();
        let c0 = mapped.iter().copied().min().unwrap_or(sel.c0);
        let c1 = mapped.iter().copied().max().unwrap_or(sel.c1);
        // Una selección de notas pegadas (por celdas) sigue a las notas a su columna nueva.
        let moved = |r: i32, c: u8| (r, perm.get(c as usize).map(|&p| p as u8).unwrap_or(c));
        let filter = sel.filter.as_ref().map(|f| f.map_cells(moved).unwrap_or_else(|| f.clone()));
        self.selection = Some(Selection { c0, c1, filter, ..sel });
        self.notes_changed();
        self.msg(format!("{}: {} notas", what, n));
    }

    /// Convierte el tipo de las notas seleccionadas (*Editar → Convertir*).
    pub(super) fn convert_selection(&mut self, conv: Convert) {
        let Some(sel) = self.need_selection() else { return };
        if self.audio.is_playing() {
            return;
        }
        let Some(chart) = self.chart() else { return };
        // Se prueba sobre una copia para no dejar un paso de deshacer vacío.
        let mut notes = chart.notes.clone();
        let n = edit::convert(&mut notes, &sel, conv);
        if n == 0 {
            self.msg(format!("{}: no hay notas de ese tipo en la selección.", conv.label()));
            return;
        }
        self.push_undo();
        if let Some(chart) = self.chart_mut() {
            chart.notes = notes;
        }
        // Si la selección filtraba por el tipo de origen, pasa a seguir a las notas convertidas.
        if let Some(f) = sel.filter.as_ref().and_then(|f| edit::filter_after_convert(f, conv)) {
            self.selection = Some(Selection { filter: Some(f), ..sel });
        }
        self.notes_changed();
        self.msg(format!("{}: {} notas", conv.label(), n));
    }

    /// Escala la selección por `num/den` (*Editar → Escalar*).
    pub(super) fn scale_selection(&mut self, num: i32, den: i32) {
        let Some(sel) = self.need_selection() else { return };
        if self.audio.is_playing() {
            return;
        }
        let Some(chart) = self.chart() else { return };
        if edit::count_selected(&chart.notes, &sel) == 0 {
            self.msg("No hay notas en la selección.");
            return;
        }
        // Fila de la primera nota: la escala se cuenta desde ahí (ver `edit::scale`).
        let top = chart.notes.iter().filter(|n| sel.contains(n)).map(|n| n.row).min().unwrap_or(sel.r0);
        self.push_undo();
        let Some(chart) = self.chart_mut() else { return };
        let (n, truncated) = edit::scale(&mut chart.notes, &sel, num, den);
        // Una selección de notas pegadas (por celdas) sigue a las notas a su fila nueva.
        if let Some(f) = sel.filter.as_ref().and_then(|f| f.map_cells(|r, c| (top + (r - top) * num / den.max(1), c))) {
            self.selection = Some(Selection { filter: Some(f), ..sel });
        }
        self.notes_changed();
        let verb = if num > den { "Expandidas" } else { "Comprimidas" };
        let cut = if truncated { "; las que salían de la región se eliminaron" } else { "" };
        self.msg(format!("{} {}:{} {} notas{}", verb, num, den, n, cut));
    }

    /// Recuantizar (Ctrl+R, el *Requantize* de ArrowVortex sin recolorear): las notas
    /// seleccionadas que no caen en el snap van a la línea más cercana y el BPM cambia alrededor
    /// para que sigan sonando a tiempo, con scrolls que lo compensan (ver `edit::requantize`).
    /// Como cualquier cambio de tempo, queda en el timing propio del chart.
    pub(super) fn requantize_selection(&mut self) {
        let Some(sel) = self.need_selection() else { return };
        if self.audio.is_playing() {
            return;
        }
        if !self.has_snap() {
            self.msg("Sin snap todas las notas están en una fila: elige un snap (← →) para recuantizar.");
            return;
        }
        let div = self.snap();
        let (Some(chart), Some(td)) = (self.chart(), self.timing()) else { return };
        let rows: Vec<i32> = chart.notes.iter().filter(|n| sel.contains(n)).flat_map(|n| [n.row, n.end_row]).collect();
        if rows.is_empty() {
            self.msg("No hay notas en la selección.");
            return;
        }
        // Se prueba sobre copias: si nada se mueve, no queda un paso de deshacer vacío ni un
        // timing propio nuevo.
        let mut notes = chart.notes.clone();
        let mut timing = td.clone();
        let r = edit::requantize(&mut notes, &mut timing, &rows, div);
        let blocked = |n: usize| format!("{} no se pudieron mover (no hay una línea del snap libre entre las notas vecinas, o hay un stop, un label u otro cambio de tempo en su fila)", n);
        if r.moved.is_empty() {
            self.msg(if r.skipped == 0 { format!("Las notas seleccionadas ya están en el snap 1/{}.", div) } else { format!("No se recuantizó nada: {}.", blocked(r.skipped)) });
            return;
        }
        self.push_undo_for(true, true);
        if let Some(c) = self.chart_mut() {
            c.notes = notes;
        }
        if let Some(td) = self.edit_timing_mut() {
            *td = timing;
        }
        // La selección sigue a las notas: abarca sus filas nuevas y, si es de notas pegadas, las
        // celdas cambian de fila.
        let map_row = |row: i32| r.moved.iter().find(|m| m.0 == row).map(|m| m.1).unwrap_or(row);
        let r0 = r.moved.iter().map(|m| m.1).fold(sel.r0, i32::min);
        let r1 = r.moved.iter().map(|m| m.1).fold(sel.r1, i32::max);
        let filter = sel.filter.as_ref().map(|f| f.map_cells(|row, c| (map_row(row), c)).unwrap_or_else(|| f.clone()));
        self.selection = Some(Selection { r0, r1, filter, ..sel });
        self.tempo_edit_active = false;
        self.dirty = true;
        self.after_timing_change();
        self.notes_changed();
        let n = r.moved.len();
        let rest = if r.skipped > 0 { format!("; {}", blocked(r.skipped)) } else { String::new() };
        self.msg(format!("Recuantizada{} {} fila{} al snap 1/{} (con cambios de BPM y scrolls para que suenen igual){}", if n == 1 { "" } else { "s" }, n, if n == 1 { "" } else { "s" }, div, rest));
    }

    /// Tecla `/`: con notas seleccionadas en un chart co-op, las pasa al jugador siguiente;
    /// si no, cambia el jugador de las notas nuevas (como en ArrowVortex).
    pub(super) fn slash_key(&mut self) {
        let Some(chart) = self.chart() else { return };
        let players = chart.players.max(1);
        if players <= 1 {
            self.msg("Este chart tiene un solo jugador.");
            return;
        }
        let sel = self.selection.clone().filter(|s| edit::count_selected(&chart.notes, s) > 0);
        let Some(sel) = sel else {
            self.current_player = self.current_player % players + 1;
            let p = self.current_player;
            if self.view_player > 0 {
                self.view_player = p;
                self.msg(format!("Viendo sólo a P{} (las notas nuevas van a P{})", p, p));
            } else {
                self.msg(format!("Jugador para notas nuevas: P{}", p));
            }
            return;
        };
        if self.audio.is_playing() {
            return;
        }
        let separated = chart.separated;
        let (_, _, use_tokens) = self.new_note_target(chart);
        self.push_undo();
        let Some(chart) = self.chart_mut() else { return };
        let (n, to) = edit::cycle_players(&mut chart.notes, &sel, players, separated, use_tokens);
        // Una selección por jugador sigue a las notas al jugador nuevo.
        if let (Some(NoteFilter::Player(_)), Some(p)) = (&sel.filter, to) {
            self.selection = Some(Selection { filter: Some(NoteFilter::Player(p)), ..sel });
        }
        self.notes_changed();
        self.msg(match to {
            Some(p) => format!("{} notas pasadas a P{}", n, p),
            None => format!("Jugador cambiado en {} notas", n),
        });
    }
}
