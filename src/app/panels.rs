//! Paneles de la ventana principal: panel izquierdo, barra de estado, minimapa y notefield.

use std::time::Instant;

use egui::{Color32, Event, RichText};

use super::{looping, App, fmt_ratio, fmt_time, style_color, theme};
use crate::edit;
use crate::minimap::{self, MinimapInput};
use crate::notefield::{self, FieldInput, Layout};
use crate::noteskin;
use crate::simfile::style::Game;
use crate::simfile::timing::{beat_to_row, row_to_beat, ScrollMap, ROWS_PER_MEASURE};
use crate::simfile::ucs::Sample;
use crate::simfile::SimFormat;

/// Olvida el ancho guardado de un panel: egui usa entonces su `default_width`, que es el mínimo.
/// Así un panel pegado al mínimo abre en el mínimo y lo sigue cuando cambia (otro chart, otro
/// tamaño de la interfaz).
fn forget_width(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| d.remove::<egui::containers::panel::PanelState>(id));
}

/// Si un panel queda pegado a su mínimo después de este cuadro: sí mientras mida el mínimo con
/// que se dibujó (también si el usuario lo angostó hasta ahí, o si el mínimo creció hasta su
/// ancho); no si el usuario lo ensanchó.
fn stuck_to_min(width: f32, min: f32) -> bool {
    width <= min + 1.0
}

/// Ancho mínimo del panel izquierdo sin canción abierta (el de egui por defecto).
pub(super) const SIDE_MIN_W: f32 = 96.0;
/// Ancho mínimo y máximo del panel del minimapa (el mínimo real es el del minimapa completo:
/// ver `minimap::full_width`).
pub(super) const MINIMAP_MIN_W: f32 = 60.0;
const MINIMAP_MAX_W: f32 = 280.0;

/// Columnas de margen que el panel izquierdo deja a cada lado del notefield cuando está en su
/// ancho máximo: ahí van los diamantes del snap y las cajas de tempo más cercanas.
const SIDE_MAX_MARGIN_COLS: f32 = 2.0;

/// Ancho máximo del panel izquierdo: el que deja a la vista el notefield (con
/// `SIDE_MAX_MARGIN_COLS` columnas a cada lado) junto al minimapa. Nunca menos que el mínimo. El
/// notefield es el del cuadro anterior: si cambia (otro chart, la escala de las notas), egui
/// angosta el panel en el cuadro siguiente.
fn side_max_width(screen_w: f32, minimap_w: f32, field_w: f32, col_w: f32, min_w: f32) -> f32 {
    (screen_w - minimap_w - field_w - 2.0 * SIDE_MAX_MARGIN_COLS * col_w).max(min_w)
}

/// Fila de botones del panel izquierdo: va en una sola línea y anota su ancho en `need`, que
/// pasa a ser el ancho mínimo del panel.
fn button_row<R>(ui: &mut egui::Ui, need: &mut f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = ui.horizontal(add);
    *need = need.max(r.response.rect.width());
    r.inner
}

/// Ancho de un texto con la letra normal.
fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(text.to_string(), egui::TextStyle::Body.resolve(ui.style()), Color32::WHITE).size().x)
}

/// Fila «nombre  valor» del panel izquierdo (artista, audio, autor…), con el nombre en una
/// columna de ancho `name_w`. El valor va en una sola línea y, si no cabe, se corta con «…» (al
/// pasar el mouse se ve entero): si no, un nombre largo, como el del audio, ensancharía el panel
/// más allá de su mínimo. Va sin `Grid` porque el `Grid` recuerda el ancho de sus columnas del
/// cuadro anterior: una columna que se ensanchó una vez desbordaba el panel en el cuadro
/// siguiente y su ancho oscilaba.
fn panel_field(ui: &mut egui::Ui, name_w: f32, name: &str, value: impl Into<egui::WidgetText>) -> egui::Response {
    let value: egui::WidgetText = value.into();
    ui.horizontal(|ui| {
        let start = ui.cursor().left();
        let r = ui.label(name);
        // Sin valor (un artista vacío, por ejemplo) no se agrega nada: un `Label` vacío y
        // cortable queda fuera de la grilla de píxeles de egui.
        if value.is_empty() {
            return r;
        }
        // El valor empieza en la columna, redondeada como egui redondea los widgets: si no, queda
        // en una posición fraccionaria (y el exe de depuración lo marca con «Unaligned»).
        let col = egui::emath::GuiRounding::round_ui(start + name_w + ui.spacing().item_spacing.x);
        ui.add_space((col - ui.cursor().left()).max(0.0));
        ui.add(egui::Label::new(value).truncate())
    })
    .inner
}

impl App {
    pub(super) fn side_panel(&mut self, ctx: &egui::Context) {
        if !self.show_side {
            return;
        }
        let collisions = self.collisions();
        // Ancho de la fila de botones más ancha (offset, BPM, charts, *Seleccionar*, co-op): el
        // panel no se puede angostar más que eso, así ningún botón pasa a otra línea. Se mide en
        // cada cuadro y se aplica en el siguiente (crece con el tamaño de la interfaz).
        let mut need = 0.0f32;
        let min_w = self.side_min_w;
        let id = egui::Id::new("side");
        if self.side_stick {
            forget_width(ctx, id);
        }
        // Sin canción no hay notefield que tapar.
        let max_w = match self.layout.as_ref().filter(|_| self.song.is_some()) {
            Some(l) => side_max_width(ctx.screen_rect().width(), self.minimap_w, l.field_width(), l.col_w, min_w),
            None => f32::INFINITY,
        };
        let panel = egui::SidePanel::left(id).resizable(true).default_width(min_w).width_range(min_w..=max_w).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let Some(song) = self.song.as_ref() else {
                    ui.add_space(8.0);
                    // Sin canción, el mínimo es el del título entero (o 200 px, para que el texto de
                    // abajo no quede en una columna angosta).
                    let title = ui.add(egui::Label::new(RichText::new(crate::APP_NAME).heading()).extend());
                    need = title.rect.width().max(200.0 * self.view.ui_scale);
                    ui.label("Abre un archivo .ssc o .sm con Ctrl+O, desde Archivo → Recientes, o arrastrándolo a la ventana.");
                    return;
                };
                ui.heading(song.title());
                let sub = song.get_or("SUBTITLE");
                if !sub.is_empty() {
                    ui.label(sub);
                }
                let (mut new_offset, mut new_bpm): (Option<f64>, Option<f64>) = (None, None);
                // Primera columna (nombres) con el mismo ancho en todas las filas, también en las
                // de offset y BPM (filas de botones: ver `button_row`).
                let gap = ui.spacing().item_spacing.x;
                let name_w = ["Artista", "Crédito", "Audio", "Duración", "Offset", "BPM", "Formato"].iter().map(|s| text_width(ui, s)).fold(0.0, f32::max);
                let row_h = ui.spacing().interact_size.y;
                let name = |ui: &mut egui::Ui, s: &str| {
                    ui.allocate_ui_with_layout(egui::vec2(name_w, row_h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(name_w);
                        ui.label(s);
                    });
                };
                panel_field(ui, name_w, "Artista", song.artist());
                let credit = song.get_or("CREDIT");
                if !credit.is_empty() {
                    panel_field(ui, name_w, "Crédito", credit);
                }
                panel_field(ui, name_w, "Audio", song.get_or("MUSIC"));
                // Duración y frecuencia, o el estado mientras carga (o el error).
                panel_field(ui, name_w, "Duración", self.audio_status.as_str());
                button_row(ui, &mut need, |ui| {
                    name(ui, "Offset");
                    let mut off = song.timing.offset;
                    if ui
                        .add(egui::DragValue::new(&mut off).speed(0.001).fixed_decimals(3).suffix(" s"))
                        .on_hover_text("Inicio de la música respecto al primer beat (#OFFSET). Se aplica a todos los charts.")
                        .changed()
                    {
                        new_offset = Some(off);
                    }
                    for (lbl, d) in [("−10", -0.010), ("−1", -0.001), ("+1", 0.001), ("+10", 0.010)] {
                        if ui.small_button(lbl).on_hover_text(format!("{} ms", lbl)).clicked() {
                            new_offset = Some(song.timing.offset + d);
                        }
                    }
                });
                let bpm0 = song.timing.bpms.first().map(|b| b.bpm).unwrap_or(120.0);
                let sample = Sample::from_song(song);
                button_row(ui, &mut need, |ui| {
                    name(ui, "BPM");
                    let mut v = bpm0;
                    let locked = sample.as_ref().map(|s| {
                        format!("BPM oficial de la muestra {}: está bloqueado para que el chart funcione en la máquina. Para acomodar el audio, mueve el offset.", s.code)
                    });
                    if ui
                        .add_enabled(locked.is_none(), egui::DragValue::new(&mut v).speed(0.05).range(0.001..=100000.0).fixed_decimals(3))
                        .on_hover_text("BPM inicial de la canción. También cambia en los charts que empezaban con el mismo BPM; los que usan otro (un gimmick) no se tocan.")
                        .on_disabled_hover_text(locked.unwrap_or_default())
                        .changed()
                    {
                        new_bpm = Some(v);
                    }
                    let (lo, hi) = song.timing.bpm_range();
                    if (hi - lo).abs() >= 1e-3 {
                        ui.weak(format!("({:.3} – {:.3})", lo, hi));
                    }
                });
                button_row(ui, &mut need, |ui| {
                    ui.add_space(name_w + gap);
                    ui.small("Mover el primer beat:");
                    let beat = 60.0 / bpm0.max(0.001);
                    for (lbl, k, tip) in [
                        ("−1", -1.0, "Un beat antes (offset − 1 beat)"),
                        ("−½", -0.5, "Medio beat antes (offset − ½ beat)"),
                        ("+½", 0.5, "Medio beat después (offset + ½ beat)"),
                        ("+1", 1.0, "Un beat después (offset + 1 beat)"),
                    ] {
                        if ui.small_button(lbl).on_hover_text(tip).clicked() {
                            new_offset = Some(song.timing.offset + k * beat);
                        }
                    }
                });
                if let Some(s) = &sample {
                    let (text, tip, far) = super::ucs::bpm_lock_offset_text(s, song.timing.offset);
                    let pal = theme::palette(ui.visuals());
                    let text = if far { RichText::new(format!("⚠ {}", text)).color(pal.warning) } else { RichText::new(text).weak() };
                    ui.add(egui::Label::new(text.small()).wrap()).on_hover_text(tip);
                }
                let format = match song.format {
                    SimFormat::Ssc => format!("SSC {}", song.get_or("VERSION")),
                    SimFormat::Sm => "SM (se guardará como .ssc)".to_string(),
                };
                panel_field(ui, name_w, "Formato", format);

                let mut open_song_props = false;
                let mut open_new = false;
                let mut step_chart: i32 = 0;
                let mut open_chart_props = false;
                let mut ask_delete = false;
                let mut leave_sync = false;
                if ui.small_button("Editar propiedades (Shift+P)").clicked() {
                    open_song_props = true;
                }
                ui.separator();
                button_row(ui, &mut need, |ui| {
                    ui.strong(format!("Charts ({})", song.charts.len()));
                    if ui.small_button("+ Nuevo").on_hover_text("Nuevo chart (Shift+N)").clicked() {
                        open_new = true;
                    }
                    let n = song.charts.len();
                    if ui.add_enabled(self.chart_idx > 0, egui::Button::new("◀").small()).on_hover_text("Chart anterior (F5)").clicked() {
                        step_chart = -1;
                    }
                    if ui.add_enabled(self.chart_idx + 1 < n, egui::Button::new("▶").small()).on_hover_text("Chart siguiente (F6)").clicked() {
                        step_chart = 1;
                    }
                });
                if song.charts.is_empty() {
                    ui.weak("Sin charts todavía. Crea uno con «+ Nuevo».");
                }
                let mut select = None;
                let mut quick_select: Option<u8> = None;
                let (mut view_player, mut new_player, mut jump_collision): (Option<u8>, Option<u8>, Option<bool>) = (None, None, None);
                for (i, c) in song.charts.iter().enumerate() {
                    let mut text = format!("{:<9} {}", c.short_name(), c.difficulty());
                    let desc = c.description();
                    if !desc.is_empty() {
                        text.push_str(&format!("  {}", desc));
                    }
                    if c.timing.is_some() {
                        text.push_str("  ⏱");
                    }
                    let resp = ui.selectable_label(i == self.chart_idx && !self.sync_mode, RichText::new(text).monospace().color(style_color(c, theme::palette(ui.visuals()))));
                    let resp = resp.on_hover_text(format!(
                        "{}\n{}{}",
                        c.style_name(),
                        c.display_name(),
                        if c.timing.is_some() { "\nTiene timing propio (split timing)" } else { "" }
                    ));
                    if resp.clicked() {
                        select = Some(i);
                    }
                }

                if self.in_sync_mode() {
                    ui.separator();
                    ui.strong("Modo sincronía");
                    ui.add(egui::Label::new(RichText::new("Sin chart: el waveform, los beats y el tempo de la canción.").weak()).wrap());
                    if let Some(c) = song.charts.get(self.chart_idx) {
                        let name = c.display_name();
                        if ui.small_button(format!("Volver a {}", name)).on_hover_text("O elige un chart de la lista").clicked() {
                            leave_sync = true;
                        }
                    }
                }
                if let Some(c) = song.charts.get(self.chart_idx).filter(|_| !self.sync_mode) {
                    ui.separator();
                    button_row(ui, &mut need, |ui| {
                        ui.strong("Chart actual");
                        if ui.small_button("Propiedades").on_hover_text("Shift+C").clicked() {
                            open_chart_props = true;
                        }
                        if ui.small_button("Borrar").on_hover_text("Ctrl+Supr").clicked() {
                            ask_delete = true;
                        }
                    });
                    let counts = c.counts();
                    let lifts = counts.other > 0 || counts.lifts > 0;
                    let names = ["Tipo", "Nivel", "Autor", "Jugadores", "Timing", "Pasos", "Holds / Rolls", "Minas / Fakes", if lifts { "Lifts / Especiales" } else { "" }];
                    let chart_w = names.iter().map(|s| text_width(ui, s)).fold(0.0, f32::max);
                    panel_field(ui, chart_w, "Tipo", format!("{} ({} col.)", c.style_name(), c.num_cols)).on_hover_text(format!("#STEPSTYPE:{}", c.steps_type()));
                    panel_field(ui, chart_w, "Nivel", format!("{} {}", c.difficulty(), c.meter()));
                    let credit = c.credit();
                    if !credit.is_empty() {
                        panel_field(ui, chart_w, "Autor", credit);
                    }
                    if c.players > 1 {
                        // Sólo si de verdad hay bloques `&` (los co-op de StepF2 dicen
                        // #SEPARATENOTES:YES pero llevan el jugador en cada nota).
                        let blocks = c.separated && c.notes.iter().any(|n| n.block > 0);
                        panel_field(ui, chart_w, "Jugadores", format!("{}{}", c.players, if blocks { " (bloques &)" } else { "" }));
                    }
                    panel_field(ui, chart_w, "Timing", if c.timing.is_some() { "propio del chart" } else { "de la canción" });
                    panel_field(ui, chart_w, "Pasos", format!("{}  (saltos {})", counts.steps, counts.jumps));
                    panel_field(ui, chart_w, "Holds / Rolls", format!("{} / {}", counts.holds, counts.rolls));
                    panel_field(ui, chart_w, "Minas / Fakes", format!("{} / {}", counts.mines, counts.fakes));
                    if lifts {
                        panel_field(ui, chart_w, "Lifts / Especiales", format!("{} / {}", counts.lifts, counts.other));
                    }
                    button_row(ui, &mut need, |ui| {
                        ui.small("Seleccionar:");
                        for (code, label) in [(0u8, "pasos"), (1, "saltos"), (2, "minas"), (3, "holds"), (4, "rolls"), (6, "fakes")] {
                            if ui.small_button(label).clicked() {
                                quick_select = Some(code);
                            }
                        }
                    });
                    let st = &c.stats;
                    if st.orphan_tails + st.unclosed_holds + st.collisions > 0 {
                        ui.colored_label(
                            theme::palette(ui.visuals()).warning,
                            format!(
                                "Avisos al leer: {} colas sin hold, {} holds sin cola, {} notas superpuestas",
                                st.orphan_tails, st.unclosed_holds, st.collisions
                            ),
                        );
                    }
                    if c.players > 1 {
                        ui.separator();
                        button_row(ui, &mut need, |ui| {
                            ui.label("Ver:");
                            if ui.selectable_label(self.view_player == 0, "Todos").clicked() {
                                view_player = Some(0);
                            }
                            for p in 1..=c.players {
                                let txt = RichText::new(format!("P{}", p)).color(noteskin::player_color(p)).strong();
                                if ui.selectable_label(self.view_player == p, txt).on_hover_text(format!("Ver sólo a P{} (los demás, atenuados); las notas nuevas van a P{}", p, p)).clicked() {
                                    view_player = Some(p);
                                }
                            }
                        });
                        button_row(ui, &mut need, |ui| {
                            ui.label("Notas nuevas para:");
                            for p in 1..=c.players {
                                let txt = RichText::new(format!("P{}", p)).color(noteskin::player_color(p)).strong();
                                if ui.selectable_label(self.current_player == p, txt).clicked() {
                                    new_player = Some(p);
                                }
                            }
                        });
                        ui.small("Tecla / para cambiar de jugador.");
                        let n = collisions.len();
                        if n == 0 {
                            ui.colored_label(theme::palette(ui.visuals()).ok, "Sin choques entre jugadores");
                        } else {
                            button_row(ui, &mut need, |ui| {
                                ui.colored_label(theme::palette(ui.visuals()).error, format!("⚠ {} nota{} en choque entre jugadores", n, if n == 1 { "" } else { "s" }))
                                    .on_hover_text("Notas de distintos jugadores en la misma flecha: el mismo panel en la misma fila, o una nota en un panel que otro jugador mantiene con un hold. Se marcan en rojo en el chart.");
                                if ui.small_button("◀").on_hover_text("Choque anterior").clicked() {
                                    jump_collision = Some(false);
                                }
                                if ui.small_button("▶").on_hover_text("Choque siguiente").clicked() {
                                    jump_collision = Some(true);
                                }
                            });
                        }
                    }
                }
                if let Some(p) = view_player {
                    self.set_view_player(p);
                }
                if let Some(p) = new_player {
                    self.current_player = p;
                    // Mientras se ve un solo jugador, las notas nuevas van a ése: cambian juntos.
                    if self.view_player > 0 {
                        self.view_player = p;
                    }
                }
                if let Some(forward) = jump_collision {
                    self.jump_to_collision(forward);
                }
                if let Some(i) = select {
                    self.select_chart(i);
                }
                if leave_sync {
                    self.set_sync_mode(false);
                }
                if step_chart != 0 {
                    self.select_chart((self.chart_idx as i32 + step_chart).max(0) as usize);
                }
                if let Some(code) = quick_select {
                    self.select_by_code(code);
                }
                if let Some(v) = new_offset {
                    self.set_song_offset(v);
                }
                if let Some(v) = new_bpm {
                    self.set_song_bpm(v);
                }
                if open_song_props {
                    self.show_song_props = true;
                }
                if open_new {
                    self.open_new_chart();
                }
                if open_chart_props {
                    self.show_chart_props = true;
                }
                if ask_delete {
                    self.ask_delete_chart();
                }
            });
        });
        // Mínimo = la fila más ancha más los márgenes del panel y la barra del scroll (si ocupa
        // lugar). Salen del estilo: medidos (ancho del panel menos el del contenido), cuando algo
        // desbordaba el panel daban de más, el mínimo saltaba y el ancho oscilaba cada cuadro.
        let style = ctx.style();
        let extra = egui::Frame::side_top_panel(&style).inner_margin.sum().x + style.spacing.scroll.allocated_width();
        self.side_min_w = if need > 0.0 { (need + extra).ceil() } else { SIDE_MIN_W };
        self.side_stick = stuck_to_min(panel.response.rect.width(), min_w);
    }

    pub(super) fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let sep = |ui: &mut egui::Ui| {
                    ui.separator();
                };
                let show = self.view.status;
                if let Some(c) = self.chart().filter(|_| show.chart) {
                    ui.label(RichText::new(c.display_name()).color(style_color(c, theme::palette(ui.visuals()))));
                    sep(ui);
                } else if show.chart && self.in_sync_mode() {
                    ui.colored_label(theme::palette(ui.visuals()).info, "Modo sincronía");
                    sep(ui);
                }
                if show.snap {
                    let q = if self.has_snap() { self.snap() } else { 0 };
                    ui.label(RichText::new(self.snap_label(" ")).color(theme::readable(noteskin::quant_color(q), ui.visuals())));
                    sep(ui);
                }
                if let Some(td) = self.timing() {
                    let row = self.cursor_row();
                    if show.bpm {
                        ui.label(format!("BPM {:.3}", td.bpm_at_row(row)));
                        sep(ui);
                    }
                    if show.beat {
                        let measure = row.div_euclid(ROWS_PER_MEASURE);
                        let beat_in = (self.cursor_beat - measure as f64 * 4.0).max(0.0);
                        ui.label(format!("Compás {} · beat {:.3}", measure, beat_in));
                        sep(ui);
                    }
                    if show.row {
                        ui.label(format!("Fila {}", row));
                        sep(ui);
                    }
                }
                if show.time {
                    ui.label(format!("Tiempo {}", fmt_time(self.cursor_time)));
                    sep(ui);
                }
                if show.mouse {
                    if let Some(txt) = self.mouse_position_text(ctx) {
                        ui.label(RichText::new(txt).color(ui.visuals().widgets.inactive.fg_stroke.color));
                        sep(ui);
                    }
                }
                if show.view {
                    if self.view.time_based {
                        ui.label("Vista: tiempo");
                    } else if self.view.apply_scrolls {
                        ui.label("Vista: juego");
                        let scroll = self.scroll_map.ratio_at(self.cursor_beat);
                        let speed = if self.view.apply_speeds { self.scroll_map.speed_at(self.cursor_beat, self.cursor_time) } else { 1.0 };
                        let (normal, changed) = (ui.visuals().widgets.inactive.fg_stroke.color, theme::palette(ui.visuals()).changed);
                        let color = |v: f64| if (v - 1.0).abs() < 1e-6 { normal } else { changed };
                        if self.view.apply_speeds {
                            ui.label(RichText::new(format!("Speed {}x", fmt_ratio(speed))).color(color(speed)));
                        }
                        ui.label(RichText::new(format!("Scroll {}x", fmt_ratio(scroll))).color(color(scroll)));
                    } else {
                        ui.label("Vista: filas");
                    }
                    sep(ui);
                }
                // El silencio se avisa siempre.
                if show.audio || self.audio.muted() {
                    if self.audio.muted() {
                        ui.label(RichText::new(format!("Vol {:.0}% (silencio)", self.audio.volume() * 100.0)).color(theme::palette(ui.visuals()).warning));
                        ui.label(format!("Vel {:.0}%", self.audio.speed() * 100.0));
                    } else {
                        ui.label(format!("Vol {:.0}%  Vel {:.0}%", self.audio.volume() * 100.0, self.audio.speed() * 100.0));
                    }
                }
                let (b, n) = self.audio.ticks_enabled();
                if show.ticks && (b || n) {
                    sep(ui);
                    ui.label(format!("Ticks:{}{}", if b { " beat" } else { "" }, if n { " notas" } else { "" }));
                }
                if let Some(sel) = &self.selection {
                    sep(ui);
                    let n = self.chart().map(|c| edit::count_selected(&c.notes, sel)).unwrap_or(0);
                    let what = sel.filter.as_ref().map(|f| f.name()).unwrap_or_else(|| "notas".into());
                    let txt = format!(
                        "Selección: {} {} (beats {:.2}–{:.2}){}",
                        n,
                        what,
                        row_to_beat(sel.r0),
                        row_to_beat(sel.r1),
                        if self.sel_anchor.is_some() { " · Tab para cerrar" } else { "" }
                    );
                    ui.colored_label(theme::palette(ui.visuals()).info, txt);
                }
                if let Some((r0, r1)) = self.loop_rows {
                    sep(ui);
                    let color = theme::readable(notefield::LOOP_COLOR, ui.visuals());
                    ui.colored_label(color, format!("Bucle: {}", looping::loop_label(r0, r1))).on_hover_text("L para quitarlo");
                }
                if !self.tempo_sel.is_empty() {
                    sep(ui);
                    let txt = format!("{} seleccionado{}", Self::count_text(0, self.tempo_sel.len(), false), if self.tempo_sel.len() == 1 { "" } else { "s" });
                    ui.colored_label(theme::palette(ui.visuals()).info, txt).on_hover_text("Supr borra · Ctrl+C copia · Esc quita la selección");
                }
                if self.dirty {
                    sep(ui);
                    let hint = match (self.autosave_min, self.autosave_last) {
                        (0, _) => "Autoguardado desactivado (Archivo → Autoguardado)".to_string(),
                        (_, Some(t)) => match t.elapsed().as_secs() / 60 {
                            0 => "Copia automática: hace menos de un minuto".to_string(),
                            m => format!("Copia automática: hace {} min", m),
                        },
                        (m, None) => format!("La primera copia automática se hace a los {} min de cambiar algo", m),
                    };
                    ui.colored_label(theme::palette(ui.visuals()).warning, "● sin guardar").on_hover_text(hint);
                }
                self.update_status_item(ui);
            });
        });
    }

    /// "Mouse: compás 3 · beat 1.500 · 00:12.345" si el mouse está sobre el notefield.
    fn mouse_position_text(&self, ctx: &egui::Context) -> Option<String> {
        self.song.as_ref()?;
        let pos = ctx.pointer_hover_pos()?;
        let layout = self.layout.as_ref()?;
        if !layout.rect.contains(pos) {
            return None;
        }
        let beat = layout.beat_at_y(&self.table, pos.y).max(0.0);
        let row = beat_to_row(beat);
        let measure = row.div_euclid(ROWS_PER_MEASURE);
        Some(format!("Mouse: compás {} · beat {:.3} · {}", measure, beat - measure as f64 * 4.0, fmt_time(self.table.time_at_beat(beat))))
    }

    /// Minimapa a la derecha: todo el chart, recuadro de la vista y navegación con el mouse.
    pub(super) fn minimap_panel(&mut self, ctx: &egui::Context) {
        if !self.view.show_minimap || self.song.is_none() {
            self.minimap_w = 0.0;
            return;
        }
        // El panel no se angosta más que el minimapa completo (carriles a su ancho normal) ni que
        // las pestañas *Notas / Densidad*: se mide en cada cuadro y se aplica en el siguiente.
        let mut need = 0.0f32;
        let mut inner_w = 0.0f32;
        let min_w = self.minimap_min_w;
        let id = egui::Id::new("minimap");
        if self.minimap_stick {
            forget_width(ctx, id);
        }
        let panel = egui::SidePanel::right(id)
            .resizable(true)
            .default_width(min_w)
            .width_range(min_w..=MINIMAP_MAX_W.max(min_w))
            .frame(egui::Frame::default().fill(Color32::from_rgb(14, 14, 18)).inner_margin(egui::Margin::same(2)))
            .show(ctx, |ui| {
                // El minimapa es oscuro con cualquier tema: con uno claro, sus pestañas usan los
                // colores oscuros de egui.
                if !ui.visuals().dark_mode {
                    *ui.visuals_mut() = egui::Visuals::dark();
                }
                inner_w = ui.max_rect().width();
                // Pestañas centradas: con el ancho que midieron en el cuadro anterior (en un chart de
                // 10 columnas el panel es más ancho que ellas).
                let pad = ((ui.available_width() - self.minimap_tabs_w) / 2.0).max(0.0).floor();
                let tabs = ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.selectable_value(&mut self.view.minimap_density, false, RichText::new("Notas").small());
                    ui.selectable_value(&mut self.view.minimap_density, true, RichText::new("Densidad").small());
                });
                need = tabs.response.rect.width() - pad;
                self.minimap_tabs_w = need;
                let rect = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
                let time_axis = self.view.time_based;

                // Dibujo (sólo lecturas) y datos para la interacción.
                let info = {
                    let Some(song) = self.song.as_ref() else { return };
                    let (Some(chart), Some(chart_timing)) = (self.display_chart(), self.timing()) else { return };
                    need = need.max(minimap::full_width(chart.num_cols, self.view.minimap_tempo));
                    let table = &self.table;
                    // Del beat 0 a la fila final, los mismos límites que tiene el cursor.
                    let end_row = self.end_row();
                    let range = if time_axis {
                        (table.time_at_beat(0.0), table.time_at_row(end_row))
                    } else {
                        (0.0, row_to_beat(end_row))
                    };
                    let pump = chart.style.game == Game::Pump;
                    // Parte visible del notefield con el cursor actual.
                    let visible = |scroll: Option<std::sync::Arc<ScrollMap>>| {
                        self.layout.as_ref().map(|l| {
                            let lay = Layout::new(l.rect, chart.num_cols.max(1), &self.view, pump, self.cursor_time, self.cursor_beat, scroll);
                            if time_axis {
                                let (a, b) = (lay.time_at_y(l.rect.top()), lay.time_at_y(l.rect.bottom()));
                                (a.min(b), a.max(b))
                            } else {
                                lay.visible_beats(table)
                            }
                        })
                    };
                    let view = visible(Some(self.scroll_map.clone()));
                    // En la vista de juego, la parte visible crece y se achica con los scrolls y
                    // speeds; el minimapa se fija con la de la vista por filas, así no se mueve
                    // (ni cambia la densidad) al ritmo de los gimmicks.
                    let nav_view = if self.view.apply_scrolls && !time_axis { visible(None) } else { view };
                    let cursor = if time_axis { self.cursor_time } else { self.cursor_beat };
                    let input = MinimapInput {
                        chart,
                        table,
                        time_axis,
                        reverse: self.view.reverse,
                        range,
                        view,
                        nav_view,
                        cursor,
                        selection: self.selection.as_ref().map(|s| (s.r0, s.r1)),
                        density: self.view.minimap_density,
                        scale: if self.view.minimap_fit_active() {
                            None
                        } else {
                            // En la vista por filas: 1 beat = medio segundo a 120 BPM.
                            let s = self.view.minimap_scale_active() as f64;
                            Some(if time_axis { s } else { s * 0.5 })
                        },
                        timing: chart_timing,
                        tempo_marks: self.view.minimap_tempo,
                        loop_rows: self.loop_rows,
                        // Como en ArrowVortex, sólo con las propiedades de la canción abiertas.
                        preview: song.music_preview().filter(|_| self.show_song_props),
                    };
                    let map = minimap::draw(&ui.painter_at(rect), rect, &input);
                    // Con el mouse quieto sobre una marca de tempo, qué cambio es.
                    let hover = response
                        .hover_pos()
                        .filter(|_| !response.is_pointer_button_down_on())
                        .and_then(|p| minimap::tempo_hover_text(&map, &input, p.y));
                    (map, nav_view, cursor, hover)
                };
                let (map, nav_view, cursor, hover) = info;
                let response = match hover {
                    Some(text) => response.on_hover_text_at_pointer(text),
                    None => response,
                };

                // Click o arrastre: centrar la vista en el mouse.
                if response.is_pointer_button_down_on() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let new_cursor = map.cursor_for_pointer(pos.y, nav_view, cursor);
                        let beat = if time_axis { self.table.beat_at_time(new_cursor) } else { new_cursor };
                        let row = self.snap_beat(beat);
                        if row != self.cursor_row() {
                            self.jump_to_row(row);
                        }
                    }
                }
                // Rueda: de compás en compás. Ctrl+rueda: zoom del minimapa.
                if response.hovered() {
                    let mut steps = 0i32;
                    let mut zoom_steps = 0i32;
                    ui.input(|i| {
                        for e in &i.events {
                            if let Event::MouseWheel { unit, delta, modifiers } = e {
                                let d = match unit {
                                    egui::MouseWheelUnit::Point => delta.y / 50.0,
                                    egui::MouseWheelUnit::Line => delta.y,
                                    egui::MouseWheelUnit::Page => delta.y * 4.0,
                                };
                                self.wheel_accum += d;
                                let whole = self.wheel_accum.trunc() as i32;
                                self.wheel_accum -= whole as f32;
                                if modifiers.command {
                                    zoom_steps += whole;
                                } else {
                                    steps += whole;
                                }
                            }
                        }
                    });
                    if zoom_steps != 0 {
                        // Cada modo (notas / densidad) tiene su propio zoom.
                        *self.view.minimap_fit_mut() = false;
                        let s = self.view.minimap_scale_mut();
                        *s = (*s * 1.2f32.powi(zoom_steps)).clamp(1.0, 150.0);
                    }
                    if steps != 0 {
                        let dir = if self.view.reverse { 1 } else { -1 };
                        for _ in 0..steps.abs() {
                            self.move_rows(ROWS_PER_MEASURE * dir * steps.signum());
                        }
                    }
                }
            });
        let extra = (panel.response.rect.width() - inner_w).max(0.0);
        self.minimap_min_w = (need + extra).ceil().max(MINIMAP_MIN_W);
        self.minimap_stick = stuck_to_min(panel.response.rect.width(), min_w);
        self.minimap_w = panel.response.rect.width();
    }

    pub(super) fn central(&mut self, ctx: &egui::Context) {
        let collisions = self.collisions();
        egui::CentralPanel::default().frame(egui::Frame::default().fill(Color32::from_rgb(18, 18, 22))).show(ctx, |ui| {
            let rect = ui.max_rect();
            let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
            let painter = ui.painter_at(rect);

            if self.view.show_background {
                if let Some(bg) = &self.background {
                    let a = (self.view.background_alpha.clamp(0.0, 1.0) * 255.0) as u8;
                    let size = bg.size_vec2();
                    // Recorte para llenar (cover).
                    let s = (rect.width() / size.x).max(rect.height() / size.y);
                    let dst = egui::Rect::from_center_size(rect.center(), size * s);
                    painter.image(bg.id(), dst, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(a));
                }
            }

            if self.song.is_none() {
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Arrastra un .ssc aquí o pulsa Ctrl+O", egui::FontId::proportional(20.0 * self.view.ui_scale), Color32::from_gray(140));
                return;
            }
            // En modo sincronía (o sin charts), un chart vacío con el timing de la canción.
            let (Some(chart), Some(timing)) = (self.display_chart(), self.timing()) else {
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Esta canción no tiene charts: «+ Nuevo» en el panel izquierdo (Shift+N)", egui::FontId::proportional(20.0 * self.view.ui_scale), Color32::from_gray(140));
                return;
            };
            let input = FieldInput {
                chart,
                timing,
                table: &self.table,
                cursor_time: self.cursor_time,
                cursor_beat: self.cursor_beat,
                snap: if self.has_snap() { self.snap() } else { 0 },
                snap_icons: self.snap_icons.as_ref(),
                view: &self.view,
                skin: self.skin.as_ref(),
                waveform: self.waveform.as_deref(),
                filtered_waveform: self.filtered_waveform(),
                playing: self.audio.is_playing(),
                scroll: Some(self.scroll_map.clone()),
                selection: self.selection.as_ref(),
                ext: self.ext_skin.as_deref(),
                player_skins: &self.player_skins,
                tempo_sel: &self.tempo_sel,
                hover: response.hover_pos(),
                view_player: self.view_player,
                collisions: &collisions,
                loop_rows: self.loop_rows,
                // Como en ArrowVortex, sólo con las propiedades de la canción abiertas.
                preview: self.song.as_ref().filter(|_| self.show_song_props).and_then(|s| s.music_preview()),
                visual_sync: self.visual_sync.as_ref().map(|v| notefield::SyncMark { target: v.target, bounds: v.bounds() }),
            };
            let layout = notefield::draw(&painter, rect, &input);
            self.handle_field_mouse(ui, &response, &layout);
            self.layout = Some(layout);

            // Mensajes temporales.
            let now = Instant::now();
            self.messages.retain(|(t, _)| now.duration_since(*t).as_secs_f32() < 4.0);
            let s = self.view.ui_scale;
            let mut y = rect.top() + 8.0;
            for (_, m) in &self.messages {
                painter.text(egui::pos2(rect.right() - 10.0, y), egui::Align2::RIGHT_TOP, m, egui::FontId::proportional(14.0 * s), Color32::from_rgb(230, 230, 160));
                y += 18.0 * s;
            }
            if !self.messages.is_empty() {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximo_del_panel_izquierdo() {
        // 1920 px, minimapa de 100, single de 5 columnas de 60: quedan 300 + 4 · 60 = 540.
        assert_eq!(side_max_width(1920.0, 100.0, 300.0, 60.0, 342.0), 1280.0);
        // Ventana chica: nunca menos que el mínimo.
        assert_eq!(side_max_width(800.0, 100.0, 600.0, 60.0, 342.0), 342.0);
    }
}
