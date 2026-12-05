//! Barra de menús (*Archivo*, *Editar*, *Tempo*, *Vista*, *Audio* y *Ayuda*).

use egui::RichText;

use super::{App, Pending, AUTOSAVE_CHOICES, CUSTOM_SNAP, DEFAULT_SNAP, NO_SNAP, SNAPS};
use super::{appearance, looping, theme, visual_sync};
use super::tempo::TempoTool;
use crate::audio;
use crate::edit::{self, Convert, SegKind};
use crate::notefield::{self, UiTheme, ViewSettings};
use crate::noteskin;
use crate::simfile::timing::ROWS_PER_MEASURE;

impl App {
    pub(super) fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Archivo", |ui| {
                    if ui.add(egui::Button::new("Abrir...").shortcut_text("Ctrl+O")).clicked() {
                        ui.close_menu();
                        self.request(Pending::OpenDialog);
                    }
                    if ui.button("Nuevo simfile desde audio...").on_hover_text("Elige un .ogg/.mp3/.wav y se crea un .ssc junto a él").clicked() {
                        ui.close_menu();
                        self.request(Pending::NewFromAudio);
                    }
                    if ui
                        .button("Importar UCS...")
                        .on_hover_text("Agrega un .ucs de Andamiro (Step Edit Lite, canal U.C.S) como chart nuevo de la canción abierta, con su propio tempo. Sin canción abierta, crea una con el audio del mismo nombre.")
                        .clicked()
                    {
                        ui.close_menu();
                        // Agregar un chart no pierde nada: sin confirmar aunque haya cambios.
                        if self.song.is_some() {
                            self.pending = Some(Pending::ImportUcs);
                        } else {
                            self.request(Pending::ImportUcs);
                        }
                    }
                    ui.menu_button("Recientes", |ui| {
                        if self.recent.is_empty() {
                            ui.label("(vacío)");
                        }
                        let mut open = None;
                        for p in &self.recent {
                            let name = p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).unwrap_or("");
                            let file = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            if ui.button(format!("{}  —  {}", name, file)).on_hover_text(p.display().to_string()).clicked() {
                                open = Some(p.clone());
                            }
                        }
                        if let Some(p) = open {
                            ui.close_menu();
                            self.request(Pending::Open(p));
                        }
                        if !self.recent.is_empty() {
                            ui.separator();
                            if ui.button("Limpiar lista").clicked() {
                                ui.close_menu();
                                self.recent.clear();
                                self.msg("Lista de recientes vacía");
                            }
                        }
                    });
                    ui.separator();
                    let has = self.song.is_some();
                    if ui.add_enabled(has, egui::Button::new("Guardar").shortcut_text("Ctrl+S")).clicked() {
                        ui.close_menu();
                        self.save(false);
                    }
                    if ui.add_enabled(has, egui::Button::new("Guardar como...").shortcut_text("Ctrl+Shift+S")).clicked() {
                        ui.close_menu();
                        self.save(true);
                    }
                    if ui.add_enabled(has, egui::Button::new("Propiedades de la canción...").shortcut_text("Shift+P")).clicked() {
                        ui.close_menu();
                        self.show_song_props = true;
                    }
                    if ui.add_enabled(has, egui::Button::new("Cerrar")).clicked() {
                        ui.close_menu();
                        self.request(Pending::Close);
                    }
                    ui.separator();
                    ui.menu_button("Autoguardado", |ui| {
                        ui.label("Mientras haya cambios sin guardar, guarda una copia aparte para recuperarla si la app se cierra mal (no toca el archivo de la canción).");
                        ui.separator();
                        let mut pick = None;
                        for m in AUTOSAVE_CHOICES {
                            let label = match m {
                                0 => "Desactivado".to_string(),
                                1 => "Cada minuto".to_string(),
                                m => format!("Cada {} minutos", m),
                            };
                            if ui.radio(self.autosave_min == m, label).clicked() {
                                pick = Some(m);
                            }
                        }
                        if let Some(m) = pick {
                            ui.close_menu();
                            self.set_autosave_min(m);
                        }
                    });
                    if !self.orphans.is_empty() && ui.button(format!("Recuperar cambios sin guardar ({})...", self.orphans.len())).clicked() {
                        ui.close_menu();
                        self.show_recovery = true;
                    }
                    ui.separator();
                    if ui.button("Salir").clicked() {
                        ui.close_menu();
                        self.request(Pending::Quit);
                    }
                });
                ui.menu_button("Editar", |ui| {
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Deshacer").shortcut_text("Ctrl+Z")).clicked() {
                        ui.close_menu();
                        self.undo_redo(true);
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Rehacer").shortcut_text("Ctrl+Y")).clicked() {
                        ui.close_menu();
                        self.undo_redo(false);
                    }
                    ui.separator();
                    let has_sel = self.selection.is_some();
                    let has_any = has_sel || !self.tempo_sel.is_empty();
                    if ui.add_enabled(has_any, egui::Button::new("Cortar").shortcut_text("Ctrl+X")).clicked() {
                        ui.close_menu();
                        self.copy_selection(ctx, true);
                    }
                    if ui.add_enabled(has_any, egui::Button::new("Copiar").shortcut_text("Ctrl+C")).clicked() {
                        ui.close_menu();
                        self.copy_selection(ctx, false);
                    }
                    if ui.add_enabled(self.clipboard.is_some(), egui::Button::new("Pegar en el cursor").shortcut_text("Ctrl+V")).clicked() {
                        ui.close_menu();
                        self.paste(None, false);
                    }
                    if ui
                        .add_enabled(self.clipboard.is_some(), egui::Button::new("Pegar sin borrar (Insert Paste)").shortcut_text("Ctrl+Shift+V"))
                        .on_hover_text("Pega en el cursor sin borrar las notas que ya hay en la región")
                        .clicked()
                    {
                        ui.close_menu();
                        self.paste(None, true);
                    }
                    if ui.add_enabled(has_any, egui::Button::new("Borrar selección").shortcut_text("Supr")).clicked() {
                        ui.close_menu();
                        self.delete_selection();
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Seleccionar región").shortcut_text("Tab")).clicked() {
                        ui.close_menu();
                        self.region_key();
                    }
                    if ui.add(egui::Button::new("Seleccionar todo").shortcut_text("Ctrl+A")).clicked() {
                        ui.close_menu();
                        self.select_all();
                    }
                    if ui.add(egui::Button::new("Seleccionar todo y el tempo").shortcut_text("Ctrl+Shift+A")).clicked() {
                        ui.close_menu();
                        self.select_everything();
                    }
                    if ui.add(egui::Button::new("Seleccionar antes del cursor").shortcut_text("Shift+Inicio")).clicked() {
                        ui.close_menu();
                        self.select_from_cursor(true);
                    }
                    if ui.add(egui::Button::new("Seleccionar después del cursor").shortcut_text("Shift+Fin")).clicked() {
                        ui.close_menu();
                        self.select_from_cursor(false);
                    }
                    ui.menu_button("Seleccionar por tipo", |ui| {
                        ui.weak(if has_sel { "Dentro de la región actual" } else { "En todo el chart" });
                        let mut pick: Option<u8> = None;
                        for (i, label) in ["Pasos", "Saltos", "Minas", "Holds", "Rolls", "Lifts", "Fakes", "Notas en warps / fakes", "Notas especiales (StepF2)"].iter().enumerate() {
                            if ui.button(*label).clicked() {
                                pick = Some(i as u8);
                            }
                        }
                        ui.menu_button("Por cuantización", |ui| {
                            for q in [4, 8, 12, 16, 24, 32, 48, 64, 192] {
                                if ui.button(RichText::new(edit::quant_name(q)).color(theme::readable(noteskin::quant_color(q), ui.visuals()))).clicked() {
                                    pick = Some(100 + (q.min(155)) as u8);
                                }
                            }
                        });
                        let players = self.chart().map(|c| c.players).unwrap_or(1);
                        if players > 1 {
                            ui.menu_button("Por jugador", |ui| {
                                for p in 1..=players {
                                    if ui.button(RichText::new(format!("P{}", p)).color(noteskin::player_color(p))).clicked() {
                                        pick = Some(50 + p);
                                    }
                                }
                            });
                        }
                        if let Some(code) = pick {
                            ui.close_menu();
                            self.select_by_code(code);
                        }
                    });
                    ui.menu_button("Seleccionar cambios de tempo", |ui| {
                        ui.weak(if has_sel { "Dentro de la región actual" } else { "En todo el chart" });
                        let mut pick: Option<Option<SegKind>> = None;
                        if ui.button("Todos").clicked() {
                            pick = Some(None);
                        }
                        ui.separator();
                        for kind in SegKind::ALL {
                            if ui.button(RichText::new(kind.name()).color(theme::readable(notefield::seg_color(kind), ui.visuals()))).on_hover_text(kind.help()).clicked() {
                                pick = Some(Some(kind));
                            }
                        }
                        if let Some(kind) = pick {
                            ui.close_menu();
                            self.select_tempo(kind);
                        }
                    });
                    if ui.add_enabled(has_any, egui::Button::new("Quitar selección").shortcut_text("Esc")).clicked() {
                        ui.close_menu();
                        self.clear_selection();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.jump_next, "Avanzar el cursor al poner una nota (Shift+J)").on_hover_text(
                        "Con la música en pausa, al soltar las teclas de las notas el cursor baja un snap (jump to next note de ArrowVortex)",
                    );
                    ui.checkbox(&mut self.undo_jump, "Al deshacer o rehacer, ir al cambio").on_hover_text(
                        "Si las notas que cambian al deshacer o rehacer no se ven en pantalla, el cursor va a esa fila (undo/redo jump de ArrowVortex)",
                    );
                    ui.separator();
                    if ui.add_enabled(has_sel, egui::Button::new("Espejo horizontal").shortcut_text("Y")).clicked() {
                        ui.close_menu();
                        self.mirror_selection(true, false);
                    }
                    if ui.add_enabled(has_sel, egui::Button::new("Espejo vertical").shortcut_text("T")).clicked() {
                        ui.close_menu();
                        self.mirror_selection(false, true);
                    }
                    if ui.add_enabled(has_sel, egui::Button::new("Espejo completo").shortcut_text("G")).clicked() {
                        ui.close_menu();
                        self.mirror_selection(true, true);
                    }
                    let num_cols = self.num_cols();
                    if ui
                        .add_enabled(has_sel && num_cols >= 6, egui::Button::new("Cambiar de lado (izquierda ↔ derecha)"))
                        .on_hover_text("Pasa las notas a la otra mitad del pad sin espejarlas (en double, del pad de P1 al de P2)")
                        .clicked()
                    {
                        ui.close_menu();
                        self.switch_side();
                    }
                    ui.separator();
                    let mut conv: Option<Convert> = None;
                    let mut scale: Option<(i32, i32)> = None;
                    ui.add_enabled_ui(has_sel, |ui| {
                        ui.menu_button("Convertir", |ui| {
                            for (i, (a, b)) in Convert::TYPES.into_iter().enumerate() {
                                if i == 3 || i == 6 {
                                    ui.separator();
                                }
                                let c = Convert::Type(a, b);
                                if ui.button(c.label()).clicked() {
                                    conv = Some(c);
                                }
                            }
                            ui.separator();
                            for c in [Convert::HoldsToSteps, Convert::HoldsToMines] {
                                if ui.button(c.label()).clicked() {
                                    conv = Some(c);
                                }
                            }
                            if ui.add(egui::Button::new(Convert::HoldsRolls.label()).shortcut_text("º / `")).clicked() {
                                conv = Some(Convert::HoldsRolls);
                            }
                        });
                        ui.menu_button("Escalar", |ui| {
                            ui.weak("Respecto a la primera nota de la selección");
                            for (num, den, label) in [
                                (2, 1, "2:1  expandir al doble"),
                                (3, 2, "3:2  expandir ×1.5"),
                                (4, 3, "4:3  expandir ×1.33"),
                                (1, 2, "1:2  comprimir a la mitad"),
                                (2, 3, "2:3  comprimir ×0.67"),
                                (3, 4, "3:4  comprimir ×0.75"),
                            ] {
                                if num == 1 {
                                    ui.separator();
                                }
                                if ui.button(label).clicked() {
                                    scale = Some((num, den));
                                }
                            }
                        });
                    });
                    if let Some(c) = conv {
                        ui.close_menu();
                        self.convert_selection(c);
                    }
                    if let Some((num, den)) = scale {
                        ui.close_menu();
                        self.scale_selection(num, den);
                    }
                    let requantize = if self.has_snap() { format!("Recuantizar al snap 1/{}", self.snap()) } else { "Recuantizar (elige un snap)".to_string() };
                    if ui
                        .add_enabled(has_sel && self.has_snap(), egui::Button::new(requantize).shortcut_text("Ctrl+R"))
                        .on_hover_text("Lleva las notas seleccionadas que no caen en el snap a la línea más cercana, sin desfasarlas: cambia el BPM alrededor de cada una (y agrega scrolls para que en el juego se vean igual). Las que ya están en el snap no se tocan.")
                        .clicked()
                    {
                        ui.close_menu();
                        self.requantize_selection();
                    }
                    if self.chart().map(|c| c.players).unwrap_or(1) > 1
                        && ui.add_enabled(has_sel, egui::Button::new("Pasar la selección al jugador siguiente").shortcut_text("/")).clicked()
                    {
                        ui.close_menu();
                        self.slash_key();
                    }
                });
                ui.menu_button("Tempo", |ui| {
                    if ui.add(egui::Button::new("Editor de tempo y sincronía").shortcut_text("Shift+T")).clicked() {
                        ui.close_menu();
                        self.show_tempo = true;
                    }
                    ui.checkbox(&mut self.tempo_box_auto, "Abrir el editor al seleccionar una caja de tempo")
                        .on_hover_text("Al seleccionar una sola caja (BPM, stop, scroll…) se abre a su lado su editor, como el Selection Tempo Editor de ArrowVortex. Desactivado, la caja se edita en el editor de tempo (Shift+T).");
                    let has_charts = self.song.as_ref().is_some_and(|s| !s.charts.is_empty());
                    let mut sync = self.in_sync_mode();
                    let sync_tip = "Cierra el chart para sincronizar sólo con la música: sin notas, con el waveform, los beats y el tempo de la canción (el Sync mode de ArrowVortex). Los cambios de tempo van a la canción. Elegir un chart vuelve a él.";
                    if ui.add_enabled(has_charts, egui::Checkbox::new(&mut sync, "Modo sincronía (sin chart)")).on_hover_text(sync_tip).on_disabled_hover_text("La canción no tiene charts: ya estás en modo sincronía").changed() {
                        ui.close_menu();
                        self.set_sync_mode(sync);
                    }
                    if ui.add_enabled(self.song.is_some(), egui::Button::new("Lista de labels…")).on_hover_text("Los labels del timing: ir a cada uno, escribir el del cursor y copiarlos").clicked() {
                        ui.close_menu();
                        self.show_labels = true;
                    }
                    if ui
                        .add_enabled(self.song.is_some(), egui::Button::new("Detectar BPM y offset…"))
                        .on_hover_text("Busca el BPM y el offset en la música, como el Find BPM de ArrowVortex: de toda la canción o, con selección, de ese tramo")
                        .clicked()
                    {
                        ui.close_menu();
                        self.show_detect = true;
                    }
                    ui.menu_button("Ancla de la edición de tempo", |ui| {
                        for a in visual_sync::Anchor::ALL {
                            if ui.radio(self.tempo_anchor == a, a.name()).clicked() {
                                self.tempo_anchor = a;
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        ui.weak("Dónde se crea el tempo con Ctrl+B (sin selección) y con Ctrl+Alt+Q…P, que abren el editor de tempo en esa fila con un tipo listo para escribir: Q BPM, W stop, E delay, R warp, T compás, Y ticks, U combo, I speed, O scroll, P fake, L label.");
                    });
                    ui.menu_button("Ancla del visual sync", |ui| {
                        for a in visual_sync::Anchor::ALL {
                            if ui.radio(self.sync_anchor == a, a.name()).clicked() {
                                self.sync_anchor = a;
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        ui.weak("La línea de beat que mueve el visual sync, en la vista por tiempo: mantén B y mueve el mouse hasta el golpe del waveform. B no corre lo demás (sólo hasta las notas o cambios de tempo vecinos); Alt+B cambia el BPM anterior y corre todo lo que sigue. En el beat 0 mueve el offset.");
                    });
                    ui.separator();
                    let has_sel = self.selection.is_some();
                    let mut tool: Option<TempoTool> = None;
                    let bpm_label = if has_sel { "Cambio de BPM que encierra la selección" } else { "Cambio de BPM límite en el cursor" };
                    if ui
                        .add(egui::Button::new(bpm_label).shortcut_text("Ctrl+B"))
                        .on_hover_text("Con el mismo BPM que ya rige: no altera la sincronía y permite ajustar el tempo sólo en esa zona")
                        .clicked()
                    {
                        tool = Some(TempoTool::BoundingBpm);
                    }
                    if ui.add_enabled(has_sel, egui::Button::new("Convertir la selección en stop")).clicked() {
                        tool = Some(TempoTool::RegionStop);
                    }
                    if ui.add_enabled(has_sel, egui::Button::new("Convertir la selección en stutter")).clicked() {
                        tool = Some(TempoTool::RegionStutter);
                    }
                    ui.separator();
                    if ui.add_enabled(has_sel, egui::Button::new("Copiar tempo de la selección")).clicked() {
                        tool = Some(TempoTool::CopyTempo);
                    }
                    if ui.add_enabled(self.tempo_clipboard.is_some(), egui::Button::new("Pegar tempo en el cursor")).clicked() {
                        tool = Some(TempoTool::PasteTempo);
                    }
                    if let Some(t) = tool {
                        ui.close_menu();
                        self.tempo_tool(t);
                    }
                });
                ui.menu_button("Vista", |ui| {
                    ui.menu_button(format!("Tamaño de la interfaz: {}", appearance::ui_scale_label(self.view.ui_scale)), |ui| {
                        ui.weak("Agranda los menús, las ventanas, los paneles y la barra de estado. El notefield no cambia: para eso está el tamaño de las notas.");
                        ui.separator();
                        for p in appearance::UI_SCALE_PRESETS {
                            let label = if p == 1.0 { format!("{} (normal)", appearance::ui_scale_label(p)) } else { appearance::ui_scale_label(p) };
                            if ui.radio((self.view.ui_scale - p).abs() < 0.001, label).clicked() {
                                self.view.ui_scale = p;
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.label("Otro:");
                            let mut pct = (self.view.ui_scale * 100.0).round() as i32;
                            let (min, max) = ((appearance::UI_SCALE_MIN * 100.0) as i32, (appearance::UI_SCALE_MAX * 100.0) as i32);
                            if ui.add(egui::DragValue::new(&mut pct).range(min..=max).suffix(" %")).on_hover_text("De 100 % a 150 %").changed() {
                                self.view.ui_scale = pct as f32 / 100.0;
                            }
                        });
                    });
                    ui.menu_button(format!("Tema: {}", theme::theme_label(self.view.theme)), |ui| {
                        ui.weak("El notefield y el minimapa siguen oscuros con cualquier tema, como en el juego.");
                        ui.separator();
                        for t in [UiTheme::Dark, UiTheme::Light] {
                            if ui.radio(self.view.theme == t, theme::theme_label(t)).clicked() {
                                self.view.theme = t;
                            }
                        }
                        if ui
                            .radio(self.view.theme == UiTheme::System, theme::theme_label(UiTheme::System))
                            .on_hover_text("Claro u oscuro según Windows (Configuración → Personalización → Colores). Cambia solo cuando lo cambias en Windows.")
                            .clicked()
                        {
                            self.view.theme = UiTheme::System;
                        }
                        for (title, presets) in [("Oscuros", &theme::PRESETS[..4]), ("Claros", &theme::PRESETS[4..])] {
                            ui.separator();
                            ui.weak(title);
                            for &t in presets {
                                ui.horizontal(|ui| {
                                    if ui.radio(self.view.theme == t, theme::theme_label(t)).on_hover_text(theme::preset_hint(t)).clicked() {
                                        self.view.theme = t;
                                    }
                                    if let Some(c) = theme::preset_colors(t) {
                                        theme::swatches(ui, &c);
                                    }
                                });
                            }
                        }
                        ui.separator();
                        if ui
                            .radio(self.view.theme == UiTheme::Custom, "Personalizado…")
                            .on_hover_text("Eliges el color de fondo y el de acento")
                            .clicked()
                        {
                            self.view.theme = UiTheme::Custom;
                            self.show_theme_colors = true;
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    ui.checkbox(&mut self.view.time_based, "Vista basada en tiempo (Shift+V)");
                    let mut game = self.view.apply_scrolls && !self.view.time_based;
                    if ui
                        .checkbox(&mut game, "Vista de juego: #SCROLLS y #SPEEDS como en XSanity (Shift+G)")
                        .on_hover_text("Vista por filas con los scrolls aplicados y el zoom de los speeds según la posición del cursor. Al reproducir, los stops congelan la vista y los warps saltan, igual que en el juego.")
                        .changed()
                    {
                        self.view.apply_scrolls = game;
                        if game {
                            self.view.time_based = false;
                        }
                    }
                    ui.add_enabled_ui(game, |ui| {
                        ui.indent("speeds", |ui| ui.checkbox(&mut self.view.apply_speeds, "Aplicar #SPEEDS"));
                    });
                    ui.checkbox(&mut self.view.show_gimmick_zones, "Mostrar zonas de gimmicks (warps, fakes, stops, speeds, scrolls)");
                    ui.checkbox(&mut self.view.reverse, "Reverse scroll (Shift+R)");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.view.show_waveform, "Mostrar waveform");
                        if ui.button("Ajustes…").on_hover_text("Colores, forma, suavizado y filtro de frecuencias del waveform").clicked() {
                            ui.close_menu();
                            self.show_waveform_settings = true;
                        }
                    });
                    ui.checkbox(&mut self.view.show_notes, "Mostrar notas")
                        .on_hover_text("Ocultarlas sirve para sincronizar mirando sólo el waveform y las líneas de beat");
                    ui.checkbox(&mut self.view.show_beat_lines, "Mostrar líneas de beat");
                    ui.checkbox(&mut self.view.show_tempo, "Mostrar cambios de tempo");
                    ui.menu_button("Barra de estado", |ui| {
                        for (on, name) in self.view.status.entries() {
                            ui.checkbox(on, name);
                        }
                        ui.separator();
                        if ui.button("Mostrar todo").clicked() {
                            self.view.status = notefield::StatusItems::default();
                        }
                    });
                    ui.checkbox(&mut self.view.show_background, "Mostrar fondo");
                    ui.checkbox(&mut self.view.color_players, "Color por jugador (co-op)");
                    ui.menu_button("Noteskin", |ui| {
                        let mut choose: Option<(Option<String>, bool)> = None;
                        let builtin = !self.view.vector_skin && self.view.noteskin.is_empty();
                        if ui.radio(builtin, "ArrowVortex pump (integrado)").clicked() {
                            choose = Some((None, false));
                        }
                        if ui.radio(self.view.vector_skin, "Vectorial").clicked() {
                            choose = Some((None, true));
                        }
                        ui.separator();
                        if ui.button("Importar noteskins de un simulador...").clicked() {
                            ui.close_menu();
                            self.open_import_skins();
                        }
                        if self.skin_list.is_empty() {
                            ui.weak("Sólo está el noteskin integrado: importa los de tu simulador (XSanity, StepF2, StepMania…).");
                        }
                        for d in &self.skin_dirs {
                            let n = self.skin_list.iter().filter(|(_, sd)| sd == d).count();
                            ui.weak(format!("{} ({}): {}", self.skin_dir_label(d), n, d.display()));
                        }
                        let first_dir = self.skin_dirs.first().cloned();
                        // La lista usa lo que queda de la pantalla después del resto del menú (lo de
                        // arriba ya está puesto; abajo van un botón, una línea y dos casillas), así
                        // sólo se recorre con la rueda si no cabe entera.
                        let sp = ui.spacing();
                        let row = sp.interact_size.y + sp.item_spacing.y;
                        let below = 3.0 * row + 2.0 * sp.item_spacing.y + 6.0;
                        let frame = egui::Frame::menu(ui.style());
                        let chrome = frame.inner_margin.sum().y + 2.0 * frame.stroke.width + 2.0 * sp.item_spacing.y;
                        let list_h = (ctx.screen_rect().height() - ui.min_rect().height() - below - chrome).max(4.0 * row);
                        egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                            for (name, dir) in &self.skin_list {
                                let on = !self.view.vector_skin && self.view.noteskin == *name;
                                let label = if Some(dir) != first_dir.as_ref() { format!("{}  ({})", name, self.skin_dir_label(dir)) } else { name.clone() };
                                if ui.radio(on, label).clicked() {
                                    choose = Some((Some(name.clone()), false));
                                }
                            }
                        });
                        if ui.button("Leer noteskins de otra carpeta (sin copiarlos)...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.view.skins_dir = dir.to_string_lossy().to_string();
                                let path = self.song.as_ref().and_then(|s| s.path.clone());
                                let dirs = self.compute_skin_dirs(path.as_deref());
                                self.set_skin_dirs(dirs);
                            }
                        }
                        ui.separator();
                        if ui.checkbox(&mut self.view.coop_skins, "Co-op: noteskin de cada jugador (#PRELOADNOTESKIN)").changed() {
                            self.refresh_player_skins();
                        }
                        ui.checkbox(&mut self.view.beat_anim, "Animar notas, holds y receptores con el beat");
                        if let Some((name, vector)) = choose {
                            ui.close_menu();
                            self.choose_skin(name, vector);
                        }
                    });
                    ui.menu_button(self.snap_label(": "), |ui| {
                        ui.radio_value(&mut self.snap_idx, NO_SNAP, "Sin snap").on_hover_text("El cursor y las notas van fila por fila (1/192) y la rueda mueve el cursor libre");
                        for (i, q) in SNAPS.into_iter().enumerate() {
                            ui.radio_value(&mut self.snap_idx, i + 1, RichText::new(format!("1/{}  ({})", q, edit::quant_name(q))).color(theme::readable(noteskin::quant_color(q), ui.visuals())));
                        }
                        if let Some(c) = self.custom_snap {
                            ui.radio_value(&mut self.snap_idx, CUSTOM_SNAP, format!("1/{}  (personalizado)", c));
                        }
                        ui.horizontal(|ui| {
                            ui.label("Personalizado: 1/");
                            let r = ui
                                .add(egui::DragValue::new(&mut self.custom_snap_edit).range(4..=ROWS_PER_MEASURE))
                                .on_hover_text("Divisiones por compás, de 4 a 192 (p. ej. 20 = 20avos). Si es un snap estándar, se elige ése.");
                            if r.changed() {
                                self.set_snap_div(self.custom_snap_edit);
                            }
                        });
                        ui.separator();
                        if ui.button("Restablecer (1/16)").clicked() {
                            ui.close_menu();
                            self.snap_idx = DEFAULT_SNAP;
                        }
                        ui.weak("← → cambian el snap: antes de 1/4 está «sin snap» y después de 1/192, el personalizado si hay uno");
                    });
                    ui.checkbox(&mut self.show_side, "Panel lateral");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.view.show_minimap, "Minimapa (Shift+M)");
                        ui.add_enabled_ui(self.view.show_minimap, |ui| {
                            ui.radio_value(&mut self.view.minimap_density, false, "notas");
                            ui.radio_value(&mut self.view.minimap_density, true, "densidad");
                        });
                    });
                    ui.add_enabled_ui(self.view.show_minimap, |ui| {
                        let mode = if self.view.minimap_density { "densidad" } else { "notas" };
                        ui.weak(format!("Minimapa en modo {} (cada modo tiene su propio zoom):", mode));
                        ui.checkbox(self.view.minimap_fit_mut(), "Todo el chart en pantalla (sin desplazamiento)");
                        ui.checkbox(&mut self.view.minimap_tempo, "Marcar los cambios de BPM y de gimmicks")
                            .on_hover_text("A la izquierda de los carriles, BPM, stops, delays y warps; a la derecha, speeds, scrolls y fakes. Con el mouse quieto sobre una marca se ve qué cambio es.");
                        let fit = self.view.minimap_fit_active();
                        ui.add_enabled(
                            !fit,
                            egui::Slider::new(self.view.minimap_scale_mut(), 1.0..=150.0).logarithmic(true).text("Escala del minimapa"),
                        )
                        .on_hover_text("También con Ctrl+rueda con el mouse sobre el minimapa");
                    });
                    ui.separator();
                    ui.add(egui::Slider::new(&mut self.view.zoom, 10.0..=3000.0).logarithmic(true).text("Zoom (Ctrl+rueda)"))
                        .on_hover_text("Ctrl+rueda sobre el chart, o + y −");
                    ui.add(egui::Slider::new(&mut self.view.note_size, notefield::NOTE_SIZE_MIN..=notefield::NOTE_SIZE_MAX).max_decimals(2).text("Tamaño de las notas (Ctrl+Alt+rueda)"))
                        .on_hover_text("1 = tamaño normal. Ctrl+Alt+rueda sobre el chart, o Ctrl + y Ctrl −");
                    if ui.button("Restablecer el zoom y el tamaño de las notas").clicked() {
                        let d = ViewSettings::default();
                        self.view.zoom = d.zoom;
                        self.view.note_size = d.note_size;
                    }
                    ui.add(egui::Slider::new(&mut self.view.receptor_offset, 20.0..=600.0).text("Posición receptores"));
                    ui.add(egui::Slider::new(&mut self.view.background_alpha, 0.0..=1.0).text("Opacidad del fondo"));
                });
                ui.menu_button("Audio", |ui| {
                    if ui.add(egui::Button::new(if self.audio.is_playing() { "Pausa" } else { "Reproducir" }).shortcut_text("Espacio")).clicked() {
                        ui.close_menu();
                        self.toggle_play();
                    }
                    let loop_text = match (self.loop_rows, self.loop_candidate().2) {
                        (Some(_), _) => "Quitar el bucle",
                        (None, true) => "Repetir la selección en bucle",
                        (None, false) => "Repetir el compás en bucle",
                    };
                    if ui.add_enabled(self.song.is_some(), egui::Button::new(loop_text).shortcut_text("L")).on_hover_text(looping::LOOP_HELP).clicked() {
                        ui.close_menu();
                        self.toggle_loop();
                    }
                    if let Some((r0, r1)) = self.loop_rows {
                        ui.weak(format!("En bucle: {}", looping::loop_label(r0, r1)));
                    }
                    ui.separator();
                    let (mut b, mut n) = self.audio.ticks_enabled();
                    let (b0, n0) = (b, n);
                    ui.checkbox(&mut b, "Tick de beat (F3)");
                    ui.checkbox(&mut n, "Tick de notas (F4)");
                    if (b, n) != (b0, n0) {
                        self.audio.set_ticks_enabled(b, n);
                    }
                    ui.horizontal(|ui| {
                        let mut ms = self.audio.tick_offset_ms();
                        ui.label("Latencia de los ticks:");
                        let r = ui
                            .add(egui::DragValue::new(&mut ms).range(-audio::TICK_OFFSET_MAX_MS..=audio::TICK_OFFSET_MAX_MS).suffix(" ms"))
                            .on_hover_text("Corre los ticks respecto a la música (tickOffsetMs de ArrowVortex): positivo = suenan más tarde, negativo = antes. Ajústalo si en tu equipo los ticks se oyen corridos.");
                        if r.changed() {
                            self.audio.set_tick_offset_ms(ms);
                        }
                        if ms != 0 && ui.small_button("0").on_hover_text("Volver a 0 ms").clicked() {
                            self.audio.set_tick_offset_ms(0);
                        }
                    });
                    let mut vol = self.audio.volume() * 100.0;
                    if ui.add(egui::Slider::new(&mut vol, 0.0..=100.0).text("Volumen %")).changed() {
                        self.audio.set_volume(vol / 100.0);
                    }
                    let mut muted = self.audio.muted();
                    if ui
                        .checkbox(&mut muted, "Silenciar la música (M)")
                        .on_hover_text("Los ticks siguen sonando. Cambiar el volumen quita el silencio, como en ArrowVortex.")
                        .changed()
                    {
                        self.toggle_mute();
                    }
                    let mut speed = self.audio.speed() * 100.0;
                    if ui.add(egui::Slider::new(&mut speed, 10.0..=300.0).text("Velocidad %")).changed() {
                        self.audio.set_speed(speed / 100.0);
                    }
                    if ui.button("Restablecer volumen y velocidad").on_hover_text("Volumen y velocidad al 100 % y sin silencio").clicked() {
                        self.audio.set_volume(1.0);
                        self.audio.set_muted(false);
                        self.audio.set_speed(1.0);
                    }
                });
                ui.menu_button("Ayuda", |ui| {
                    if ui.add(egui::Button::new("Atajos de teclado").shortcut_text("F1")).clicked() {
                        ui.close_menu();
                        self.show_shortcuts = true;
                    }
                    if ui.add(egui::Button::new("Registro de mensajes").shortcut_text("F2")).clicked() {
                        ui.close_menu();
                        self.show_log = true;
                    }
                    ui.separator();
                    if ui.button("Buscar actualizaciones...").clicked() {
                        ui.close_menu();
                        self.show_update = true;
                        self.start_update_check(true);
                    }
                    ui.checkbox(&mut self.update_check, "Buscar actualizaciones al abrir")
                        .on_hover_text("Consulta a GitHub la última versión publicada cada vez que se abre la app");
                    ui.separator();
                    if ui.button("Acerca de Step Charter...").clicked() {
                        ui.close_menu();
                        self.show_about = true;
                    }
                });
            });
        });
    }
}
