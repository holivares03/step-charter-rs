//! *Tempo → Lista de labels* (el *Labels* de ArrowVortex, `Dialogs/LabelBreakdown.cpp`): los
//! labels del timing que se ve (el del chart o, en modo sincronía, el de la canción), para ir a
//! cada uno con un clic, escribir el del cursor y copiar la lista al portapapeles.

use egui::RichText;

use super::{fmt_time, pinned_window, window_pin, App};
use crate::edit::{self, SegKind, SegValue};
use crate::simfile::timing::{row_to_beat, TimingTable};

/// Unidad de las posiciones de la lista (*Time / Beat / Row* de ArrowVortex).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LabelUnit {
    Time,
    Beat,
    Row,
}

impl LabelUnit {
    const ALL: [LabelUnit; 3] = [LabelUnit::Time, LabelUnit::Beat, LabelUnit::Row];

    fn name(self) -> &'static str {
        match self {
            LabelUnit::Time => "Tiempo",
            LabelUnit::Beat => "Beat",
            LabelUnit::Row => "Fila",
        }
    }

    fn format(self, row: i32, table: &TimingTable) -> String {
        match self {
            LabelUnit::Time => fmt_time(table.time_at_row(row)),
            LabelUnit::Beat => format!("{:.3}", row_to_beat(row)),
            LabelUnit::Row => row.to_string(),
        }
    }
}

/// La lista para el portapapeles: «posición: texto», uno por línea, como ArrowVortex.
fn labels_text(labels: &[(i32, String)], unit: LabelUnit, table: &TimingTable) -> String {
    labels.iter().map(|(r, t)| format!("{}: {}\n", unit.format(*r, table), t)).collect()
}

impl App {
    /// Ventana *Labels*.
    pub(super) fn labels_window(&mut self, ctx: &egui::Context) {
        if !self.show_labels {
            return;
        }
        let mut open = true;
        let title = "Labels";
        let pin = self.is_pinned(title);
        let row = self.cursor_row();
        let labels: Vec<(i32, String)> = self.timing().map(|td| td.labels.iter().map(|l| (l.row, l.text.clone())).collect()).unwrap_or_default();
        let mut text = labels.iter().find(|(r, _)| *r == row).map(|(_, t)| t.clone()).unwrap_or_default();
        let mut unit = self.labels_unit;
        let (mut jump, mut copy, mut new_text, mut lost_focus) = (None, false, None, false);
        let has_song = self.song.is_some();
        let sync = self.in_sync_mode();
        let list_h = (super::window_body_max_height(ctx) - 160.0 * self.view.ui_scale).max(80.0);
        let win = super::fit_to_screen(pinned_window(ctx, title, pin), ctx).open(&mut open).resizable(false).default_width(300.0).show(ctx, |ui| {
            if !has_song {
                ui.label("Abre un simfile primero.");
                return;
            }
            ui.horizontal(|ui| {
                ui.label("Label").on_hover_text("El del cursor: escribirlo lo crea o lo cambia, y borrarlo lo quita. Sin comas, punto y coma ni =.");
                let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("sin label en el cursor").desired_width(200.0 * self.view.ui_scale));
                if r.changed() {
                    new_text = Some(text.clone());
                }
                lost_focus = r.lost_focus();
            });
            ui.weak(format!("En el cursor: beat {:.3}{}", row_to_beat(row), if sync { " · timing de la canción" } else { "" }));
            ui.separator();
            if labels.is_empty() {
                ui.vertical_centered(|ui| ui.weak("— sin labels —"));
            } else {
                egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                    for (r, t) in &labels {
                        let pos = unit.format(*r, &self.table);
                        let item = RichText::new(format!("{:>10}  {}", pos, t)).monospace();
                        if ui.selectable_label(*r == row, item).on_hover_text("Ir al label").clicked() {
                            jump = Some(*r);
                        }
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                for u in LabelUnit::ALL {
                    ui.radio_value(&mut unit, u, u.name());
                }
                if ui.add_enabled(!labels.is_empty(), egui::Button::new("Copiar")).on_hover_text("Copia la lista al portapapeles («posición: texto», uno por línea)").clicked() {
                    copy = true;
                }
            });
        });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), title, pin);
        self.set_pinned(title, pin);
        self.show_labels = open;
        self.labels_unit = unit;

        if let Some(t) = new_text {
            self.set_label_at_cursor(t);
        }
        if lost_focus {
            self.label_edit_active = false;
        }
        if let Some(r) = jump {
            self.jump_to_row(r);
        }
        if copy {
            ctx.copy_text(labels_text(&labels, unit, &self.table));
            self.msg(format!("Lista de {} labels copiada al portapapeles", labels.len()));
        }
    }

    /// Escribe el label del cursor (vacío lo quita). Lo que se escribe de una vez es un solo
    /// paso de deshacer.
    fn set_label_at_cursor(&mut self, text: String) {
        if text.contains([',', ';', '=']) {
            self.msg("Un label no puede tener comas, punto y coma ni =: se cambian por _");
        }
        if !self.label_edit_active {
            self.push_undo_timing();
            self.label_edit_active = true;
        }
        let row = self.cursor_row();
        let Some(td) = self.edit_timing_mut() else { return };
        edit::seg_set(td, SegKind::Label, row, SegValue::Label(text));
        self.dirty = true;
        self.after_timing_change();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::timing::{TimingData, ROWS_PER_BEAT};

    #[test]
    fn lista_para_copiar() {
        let table = TimingData::default().build_table(); // 120 BPM, offset 0
        let labels = vec![(0, "intro".to_string()), (8 * ROWS_PER_BEAT, "drop".to_string())];
        assert_eq!(labels_text(&labels, LabelUnit::Beat, &table), "0.000: intro\n8.000: drop\n");
        assert_eq!(labels_text(&labels, LabelUnit::Row, &table), format!("0: intro\n{}: drop\n", 8 * ROWS_PER_BEAT));
        assert_eq!(labels_text(&labels, LabelUnit::Time, &table), "00:00.000: intro\n00:04.000: drop\n");
    }
}
