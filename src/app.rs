//! Aplicación principal: estado del editor, entrada de teclado/mouse y paneles.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, Event, Key, Modifiers, RichText};

use crate::audio::{self, AudioData, AudioPlayer, Waveform};
use crate::autosave;
use crate::crash;
use crate::edit::{self, Clip, Convert, NoteFilter, SegKind, SegRef, SegValue, Selection, TempoClip};
use crate::minimap::{self, MinimapInput};
use crate::notefield::{self, FieldInput, Layout, ViewSettings};
use crate::noteskin::{self, ExternalSkin, Noteskin};
use crate::simfile::notes::{Note, NoteKind};
use crate::simfile::style::{Game, PlayerMode};
use crate::simfile::timing::{self, beat_to_row, row_to_beat, ScrollMap, TimingData, TimingTable, ROWS_PER_BEAT, ROWS_PER_MEASURE};
use crate::simfile::{self, Chart, SimFormat, Song, Tag};
use crate::snap;

mod dialogs;
mod info;
mod skins_import;
mod updates;

/// Snaps de ← →, de más grueso a más fino. 1/20 no está en ArrowVortex (allí sería un snap
/// personalizado), pero se usa en pump.
const SNAPS: [i32; 11] = [4, 8, 12, 16, 20, 24, 32, 48, 64, 96, 192];
/// Tabla de la 0.3.0: allí se guardaba el índice del snap y no sus divisiones.
const SNAPS_0_3: [i32; 10] = [4, 8, 12, 16, 24, 32, 48, 64, 96, 192];
/// Snap al empezar y al restablecerlo: 1/16.
const DEFAULT_SNAP: usize = 3;
/// `snap_idx` del snap personalizado (va después de 1/192, como en ArrowVortex).
const CUSTOM_SNAP: usize = SNAPS.len();
const MAX_RECENT: usize = 12;
/// Intervalos de *Archivo → Autoguardado*, en minutos (0 = desactivado).
const AUTOSAVE_CHOICES: [u32; 5] = [1, 2, 5, 10, 0];
const AUTOSAVE_DEFAULT_MIN: u32 = 2;

enum Loaded {
    Audio(u64, Result<(Arc<AudioData>, Arc<Waveform>), String>),
    Background(u64, Result<egui::ColorImage, String>),
    /// Resultado de buscar actualizaciones (ver `updates`).
    UpdateChecked(Result<crate::update::Release, String>),
    /// Resultado de descargar e instalar una actualización.
    UpdateInstalled(Result<(), String>),
}

#[derive(Clone)]
enum Pending {
    Open(PathBuf),
    OpenDialog,
    NewFromAudio,
    Close,
    Quit,
    /// Recuperar la copia automática de esa carpeta (ver `autosave`).
    Recover(PathBuf),
    /// Cerrar y volver a abrir la app (después de actualizarla).
    Restart,
}

/// Estado guardado para deshacer: las notas de un chart o un timing completo.
enum UndoEntry {
    Notes { chart: usize, notes: Vec<Note> },
    /// `chart = None`: timing de la canción; `Some(i)`: timing propio del chart `i`.
    Timing { chart: Option<usize>, timing: Option<TimingData> },
    /// La canción completa (propiedades, charts nuevos o borrados).
    Song { header: Vec<Tag>, timing: TimingData, charts: Vec<Chart>, chart_idx: usize },
}

/// Acciones del editor de tempo (se aplican después de dibujar la ventana).
enum TempoAction {
    Set(SegKind, i32, SegValue),
    Remove(SegKind, i32),
    /// Mover un segmento de una fila a otra (editor de la caja seleccionada).
    Move(SegKind, i32, i32),
    Tool(TempoTool),
    Jump(i32),
    /// Volver al timing de la canción (descarta el propio del chart).
    DropOwn,
    /// Insertar (filas > 0) o borrar (filas < 0) en el cursor; `true` = en todos los charts.
    InsertRows(i32, bool),
}

/// Error inesperado capturado (ver `crash`): qué pasó y si se guardó la copia de los cambios.
struct CrashInfo {
    message: String,
    /// Había cambios sin guardar.
    unsaved: bool,
    /// Se escribió la copia automática con esos cambios.
    saved: bool,
    /// Veces que falló desde el aviso.
    count: u32,
}

/// Rectángulo de selección con el mouse: dónde empezó (beat y x en pantalla) y las cajas de
/// tempo que ya estaban seleccionadas si se empezó con Shift (se suman).
struct DragSel {
    beat: f64,
    x: f32,
    base: Vec<SegRef>,
}

/// Herramientas del menú *Tempo* (también como botones en el editor de tempo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TempoTool {
    /// Ctrl+B: cambios de BPM sin cambiar el valor en los extremos de la selección o en el cursor.
    BoundingBpm,
    RegionStop,
    RegionStutter,
    CopyTempo,
    PasteTempo,
}

/// Editor del valor de un segmento según su tipo. Devuelve el valor nuevo si cambió.
fn seg_value_editor(ui: &mut egui::Ui, kind: SegKind, value: &SegValue) -> Option<SegValue> {
    let mut new: Option<SegValue> = None;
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
            if ui.add(dv).changed() {
                new = Some(SegValue::Num(v));
            }
        }
        SegValue::Pair(mut a, mut b) => {
            let (ta, sep, tb) =
                if kind == SegKind::TimeSig { ("Beats por compás", "/", "Figura del beat") } else { ("Multiplicador al acertar", "·", "Multiplicador al fallar") };
            let ca = ui.add(egui::DragValue::new(&mut a).speed(0.05).range(1..=1000)).on_hover_text(ta).changed();
            ui.label(sep);
            let cb = ui.add(egui::DragValue::new(&mut b).speed(0.05).range(1..=1000)).on_hover_text(tb).changed();
            if ca || cb {
                new = Some(SegValue::Pair(a, b));
            }
        }
        SegValue::Speed(mut r, mut d, mut u) => {
            let cr = ui.add(egui::DragValue::new(&mut r).speed(0.01).range(-1000.0..=1000.0).fixed_decimals(3).suffix("x")).on_hover_text("Factor de velocidad").changed();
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
            if ui.add(egui::TextEdit::singleline(&mut t).desired_width(150.0)).on_hover_text(kind.help()).changed() {
                new = Some(SegValue::Label(t));
            }
        }
    });
    new
}

/// Una fila del editor de tempo: nombre, editor según el tipo de valor y quitar / heredado.
fn tempo_seg_row(ui: &mut egui::Ui, td: &TimingData, kind: SegKind, row: i32, actions: &mut Vec<TempoAction>) {
    let exact = edit::seg_at(td, kind, row);
    let value = edit::seg_effective(td, kind, row);
    let name = if exact.is_some() { RichText::new(kind.name()).strong() } else { RichText::new(kind.name()) };
    ui.label(name).on_hover_text(kind.help());
    let new = seg_value_editor(ui, kind, &value);
    if let Some(v) = new {
        actions.push(TempoAction::Set(kind, row, v));
    }
    ui.horizontal(|ui| {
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
    });
    ui.end_row();
}

/// ¿Hay un campo de texto con el foco? (entonces los atajos no se procesan)
fn text_input_active(ctx: &egui::Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    focused.map(|id| egui::text_edit::TextEditState::load(ctx, id).is_some()).unwrap_or(false)
}

/// Opciones de línea de comandos: `archivo [--chart N] [--beat B] [--view time|rows|scroll]`.
#[derive(Default)]
pub struct StartOptions {
    pub file: Option<PathBuf>,
    pub chart: Option<usize>,
    pub beat: Option<f64>,
    pub view: Option<String>,
    /// `--select A:B`: región de beats seleccionada al abrir.
    pub select: Option<(f64, f64)>,
    /// `--mirror h|v|hv`: aplica un espejo a la selección (para pruebas).
    pub mirror: Option<String>,
    /// `--tempo`: abre el editor de tempo.
    pub tempo: bool,
    /// `--select-tempo <tipo|todos>`: selecciona esos cambios de tempo (en la región de
    /// `--select` o en todo el chart), para pruebas.
    pub select_tempo: Option<String>,
    /// `--minimap notas|densidad`: modo del minimapa al abrir.
    pub minimap: Option<String>,
    /// `--noteskin <nombre>`: noteskin importado o del simulador a usar ("" = integrado).
    pub noteskin: Option<String>,
    /// `--dialog cancion|chart|nuevo|importar|acerca|registro|actualizar`: abre ese diálogo al iniciar.
    pub dialog: Option<String>,
    /// `--snap N`: snap de N divisiones por compás (16 = 1/16, 20 = personalizado de 20avos).
    pub snap: Option<i32>,
    /// `--simular-error`: falla a propósito en el primer cuadro, para probar el aviso de errores.
    pub simulate_crash: bool,
}

impl StartOptions {
    pub fn from_args(args: &[String]) -> Self {
        let mut o = StartOptions::default();
        let mut i = 1;
        while i < args.len() {
            let a = &args[i];
            let next = args.get(i + 1);
            match a.as_str() {
                "--chart" => {
                    o.chart = next.and_then(|v| v.parse().ok());
                    i += 1;
                }
                "--beat" => {
                    o.beat = next.and_then(|v| v.parse().ok());
                    i += 1;
                }
                "--view" => {
                    o.view = next.cloned();
                    i += 1;
                }
                "--select" => {
                    o.select = next.and_then(|v| {
                        let (a, b) = v.split_once(':')?;
                        Some((a.parse().ok()?, b.parse().ok()?))
                    });
                    i += 1;
                }
                "--mirror" => {
                    o.mirror = next.cloned();
                    i += 1;
                }
                "--tempo" => o.tempo = true,
                "--select-tempo" => {
                    o.select_tempo = next.cloned();
                    i += 1;
                }
                "--minimap" => {
                    o.minimap = next.cloned();
                    i += 1;
                }
                "--noteskin" => {
                    o.noteskin = next.cloned();
                    i += 1;
                }
                "--dialog" => {
                    o.dialog = next.cloned();
                    i += 1;
                }
                "--snap" => {
                    o.snap = next.and_then(|v| v.parse().ok());
                    i += 1;
                }
                "--simular-error" => o.simulate_crash = true,
                _ if !a.starts_with("--") && o.file.is_none() => o.file = Some(PathBuf::from(a)),
                _ => {}
            }
            i += 1;
        }
        o
    }
}

pub struct App {
    song: Option<Song>,
    chart_idx: usize,
    table: TimingTable,
    scroll_map: Arc<ScrollMap>,
    view: ViewSettings,
    cursor_time: f64,
    cursor_beat: f64,
    /// Índice en `SNAPS`, o `CUSTOM_SNAP` para el personalizado.
    snap_idx: usize,
    /// Divisiones por compás del snap personalizado (nunca uno de `SNAPS`); `None` hasta que
    /// se elige uno, y mientras tanto ← → no pasan de 1/192.
    custom_snap: Option<i32>,
    /// Valor que se está escribiendo en *Vista → Snap → Personalizado*.
    custom_snap_edit: i32,
    audio: AudioPlayer,
    music: Option<Arc<AudioData>>,
    waveform: Option<Arc<Waveform>>,
    audio_status: String,
    load_gen: u64,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    background: Option<egui::TextureHandle>,
    skin: Option<Noteskin>,
    /// Diamantes del snap de ArrowVortex (`assets/icons snap.png`).
    snap_icons: Option<noteskin::Tex>,
    messages: Vec<(Instant, String)>,
    dirty: bool,
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    /// Notas que se están poniendo con las teclas de columna (ver `press_note_key`).
    placer: Option<edit::Placer>,
    /// Teclas de columna apretadas que pusieron o quitaron una nota.
    held_keys: HeldKeys,
    /// *Jump to next note* de ArrowVortex: al soltar las teclas de nota, el cursor baja un snap.
    jump_next: bool,
    /// *Undo/redo jump* de ArrowVortex: al deshacer o rehacer notas que no se ven, el cursor
    /// va a esa fila.
    undo_jump: bool,
    current_player: u8,
    show_shortcuts: bool,
    show_side: bool,
    recent: Vec<PathBuf>,
    wheel_accum: f32,
    pending: Option<Pending>,
    confirm: Option<Pending>,
    allow_close: bool,
    layout: Option<Layout>,
    last_title: String,
    /// Región seleccionada.
    selection: Option<Selection>,
    /// Fila donde empezó una selección con Tab (se cierra con otro Tab).
    sel_anchor: Option<i32>,
    /// Selección con el mouse en curso (arrastrando un rectángulo).
    drag_start: Option<DragSel>,
    /// Cajas de tempo seleccionadas en el notefield.
    tempo_sel: Vec<SegRef>,
    clipboard: Option<Clip>,
    tab_presses: u32,
    tab_down: bool,
    show_tempo: bool,
    /// Hay una edición de tempo en curso (para agrupar un arrastre en un solo deshacer).
    tempo_edit_active: bool,
    egui_ctx: egui::Context,
    /// Noteskin externo elegido (importado o del simulador) y caché de los ya cargados.
    ext_skin: Option<Arc<ExternalSkin>>,
    skin_cache: HashMap<String, Arc<ExternalSkin>>,
    /// Noteskins por jugador del chart co-op actual (`#PRELOADNOTESKIN`).
    player_skins: Vec<Arc<ExternalSkin>>,
    /// Carpetas de noteskins, en orden de prioridad (ver `compute_skin_dirs`).
    skin_dirs: Vec<PathBuf>,
    /// Noteskins disponibles: (nombre, carpeta de origen).
    skin_list: Vec<(String, PathBuf)>,
    /// Diálogo para importar los noteskins de un simulador.
    import: Option<skins_import::ImportSkins>,
    show_song_props: bool,
    show_chart_props: bool,
    new_chart: Option<dialogs::NewChartForm>,
    confirm_delete_chart: Option<usize>,
    /// Edición de propiedades en curso (agrupa un texto escrito en un solo deshacer).
    meta_edit_active: bool,
    meta_changed: bool,
    /// Tiempo en que se detiene la reproducción del preview.
    preview_stop: Option<f64>,
    /// Editor de tempo → insertar / borrar beats: cantidad y si se aplica a todos los charts.
    insert_beats: f64,
    insert_all_charts: bool,
    /// Cambios de tempo copiados (Tempo → Copiar tempo de la selección).
    tempo_clipboard: Option<TempoClip>,
    /// Autoguardado de esta ventana (`None` si no se pudo crear su carpeta).
    autosave: Option<autosave::Session>,
    /// Minutos entre copias automáticas (0 = desactivado).
    autosave_min: u32,
    /// Cuándo toca la próxima copia (mientras haya cambios sin guardar).
    autosave_due: Option<Instant>,
    /// Cuándo se escribió la última copia (para la barra de estado).
    autosave_last: Option<Instant>,
    /// Copias de ventanas que se cerraron mal, para ofrecer recuperarlas.
    orphans: Vec<autosave::Orphan>,
    show_recovery: bool,
    /// Error inesperado pendiente de aviso; mientras esté, la copia automática no se borra.
    crash: Option<CrashInfo>,
    /// `--simular-error`.
    simulate_crash: bool,
    /// Todos los mensajes de la sesión, para el registro (F2).
    log: Vec<(Instant, String)>,
    show_log: bool,
    show_about: bool,
    about_icon: Option<egui::TextureHandle>,
    /// Actualizador (ver `updates`).
    update_state: updates::UpdateState,
    /// La búsqueda en curso se pidió desde el menú.
    update_manual: bool,
    /// Buscar actualizaciones al abrir (se guarda).
    update_check: bool,
    show_update: bool,
    /// Bytes descargados de la actualización.
    update_progress: Arc<AtomicU64>,
    /// Ruta del `.exe` al arrancar (se reemplaza al actualizar y se relanza al reiniciar).
    exe_path: Option<PathBuf>,
    /// Lanzar la app otra vez al cerrarla.
    restart_on_exit: bool,
    /// Ventanas fijadas con el pin (por título): no se pueden mover. Se guarda.
    pinned: HashSet<String>,
    /// Abrir el editor junto a la caja de tempo al seleccionar una sola (el *Selection Tempo
    /// Editor* de ArrowVortex; se guarda).
    tempo_box_auto: bool,
}

fn setup_fonts(ctx: &egui::Context) {
    // Fuentes del sistema como respaldo para títulos en coreano/japonés/chino.
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).unwrap_or_else(|_| PathBuf::from(r"C:\Windows\Fonts"));
    for (name, file) in [("malgun", "malgun.ttf"), ("meiryo", "meiryo.ttc"), ("msgothic", "msgothic.ttc"), ("msyh", "msyh.ttc")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                if let Some(list) = fonts.families.get_mut(&fam) {
                    list.push(name.to_owned());
                }
            }
        }
    }
    ctx.set_fonts(fonts);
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

/// "1 beat", "2 beats", "0.5 beats".
fn fmt_beats(beats: f64) -> String {
    let n = format!("{:.3}", beats);
    let n = n.trim_end_matches('0').trim_end_matches('.');
    format!("{} {}", n, if n == "1" { "beat" } else { "beats" })
}

fn fmt_time(t: f64) -> String {
    let sign = if t < 0.0 { "-" } else { "" };
    let t = t.abs();
    let m = (t / 60.0).floor();
    let s = t - m * 60.0;
    format!("{}{:02}:{:06.3}", sign, m as i64, s)
}

/// Multiplicador con 2 decimales sin ceros sobrantes: 1, 0.5, 2.25.
fn fmt_ratio(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn style_color(chart: &Chart) -> Color32 {
    if chart.players > 1 || chart.style.mode != PlayerMode::Single {
        return Color32::from_rgb(240, 190, 60);
    }
    match chart.style.short {
        "S" => Color32::from_rgb(240, 110, 80),
        "D" => Color32::from_rgb(90, 200, 110),
        "HD" => Color32::from_rgb(200, 130, 230),
        _ => Color32::from_rgb(170, 170, 170),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: StartOptions) -> Self {
        setup_fonts(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let (view, recent, snap_div, custom_snap, volume, jump_next, tick_offset_ms, undo_jump) = match cc.storage {
            Some(st) => (
                eframe::get_value::<ViewSettings>(st, "view").unwrap_or_default(),
                eframe::get_value::<Vec<PathBuf>>(st, "recent").unwrap_or_default(),
                // Divisiones del snap; si no están, el índice que guardaba la 0.3.0.
                eframe::get_value::<i32>(st, "snap_div")
                    .or_else(|| eframe::get_value::<usize>(st, "snap").and_then(|i| SNAPS_0_3.get(i).copied())),
                eframe::get_value::<Option<i32>>(st, "snap_custom").flatten().filter(|d| (5..=191).contains(d) && !SNAPS.contains(d)),
                eframe::get_value::<f32>(st, "volume").unwrap_or(0.8),
                eframe::get_value::<bool>(st, "jump_next").unwrap_or(false),
                eframe::get_value::<i32>(st, "tick_offset_ms").unwrap_or(0),
                eframe::get_value::<bool>(st, "undo_jump").unwrap_or(true),
            ),
            None => (ViewSettings::default(), Vec::new(), None, None, 0.8, false, 0, true),
        };

        let mut view = view;
        view.migrate();
        let autosave_min = cc.storage.and_then(|st| eframe::get_value::<u32>(st, "autosave_min")).unwrap_or(AUTOSAVE_DEFAULT_MIN);
        let update_check = cc.storage.and_then(|st| eframe::get_value::<bool>(st, "update_check")).unwrap_or(true);
        let tempo_box_auto = cc.storage.and_then(|st| eframe::get_value::<bool>(st, "tempo_box_editor")).unwrap_or(true);
        let pinned: HashSet<String> = cc.storage.and_then(|st| eframe::get_value::<Vec<String>>(st, "pinned_windows")).unwrap_or_default().into_iter().collect();
        let exe_path = std::env::current_exe().ok();
        if let Some(exe) = &exe_path {
            crate::update::cleanup_old(exe);
        }
        // Primero las copias de otras sesiones; después la de esta ventana.
        let (orphans, autosave_session, autosave_error) = match autosave::base_dir() {
            Some(base) => {
                let orphans = autosave::find_orphans(&base);
                match autosave::Session::start(&base) {
                    Ok(s) => (orphans, Some(s), None),
                    Err(e) => (orphans, None, Some(format!("Autoguardado no disponible: {}", e))),
                }
            }
            None => (Vec::new(), None, Some("Autoguardado no disponible: no se encontró la carpeta de datos".to_string())),
        };

        let audio = AudioPlayer::new();
        audio.set_volume(volume);
        audio.set_tick_offset_ms(tick_offset_ms);
        let (tx, rx) = channel();
        let mut app = App {
            song: None,
            chart_idx: 0,
            table: TimingData { bpms: vec![simfile::timing::BpmSeg { row: 0, bpm: 120.0 }], ..Default::default() }.build_table(),
            scroll_map: Arc::new(ScrollMap::new(&TimingData::default(), &TimingData::default().build_table())),
            view,
            cursor_time: 0.0,
            cursor_beat: 0.0,
            snap_idx: DEFAULT_SNAP,
            custom_snap,
            custom_snap_edit: custom_snap.unwrap_or(SNAPS[DEFAULT_SNAP]),
            audio,
            music: None,
            waveform: None,
            audio_status: String::new(),
            load_gen: 0,
            tx,
            rx,
            background: None,
            skin: Noteskin::load(&cc.egui_ctx),
            snap_icons: noteskin::load_snap_icons(&cc.egui_ctx),
            messages: Vec::new(),
            dirty: false,
            undo: Vec::new(),
            redo: Vec::new(),
            placer: None,
            held_keys: HeldKeys::default(),
            jump_next,
            undo_jump,
            current_player: 1,
            show_shortcuts: false,
            show_side: true,
            recent,
            wheel_accum: 0.0,
            pending: None,
            confirm: None,
            allow_close: false,
            layout: None,
            last_title: String::new(),
            selection: None,
            sel_anchor: None,
            drag_start: None,
            tempo_sel: Vec::new(),
            clipboard: None,
            tab_presses: 0,
            tab_down: false,
            show_tempo: false,
            tempo_edit_active: false,
            egui_ctx: cc.egui_ctx.clone(),
            ext_skin: None,
            skin_cache: HashMap::new(),
            player_skins: Vec::new(),
            skin_dirs: Vec::new(),
            skin_list: Vec::new(),
            import: None,
            show_song_props: false,
            show_chart_props: false,
            new_chart: None,
            confirm_delete_chart: None,
            meta_edit_active: false,
            meta_changed: false,
            preview_stop: None,
            insert_beats: 1.0,
            insert_all_charts: false,
            tempo_clipboard: None,
            autosave: autosave_session,
            autosave_min,
            autosave_due: None,
            autosave_last: None,
            show_recovery: !orphans.is_empty(),
            orphans,
            crash: None,
            simulate_crash: start.simulate_crash,
            log: Vec::new(),
            show_log: false,
            show_about: false,
            about_icon: None,
            update_state: updates::UpdateState::Idle,
            update_manual: false,
            update_check,
            show_update: false,
            update_progress: Arc::new(AtomicU64::new(0)),
            exe_path,
            restart_on_exit: false,
            tempo_box_auto,
            pinned,
        };
        if let Some(e) = autosave_error {
            app.msg(e);
        }
        if let Some(n) = start.noteskin.clone() {
            app.view.noteskin = n;
            app.view.vector_skin = false;
        }
        let dirs = app.compute_skin_dirs(start.file.as_deref());
        app.set_skin_dirs(dirs);
        if let Some(e) = app.audio.error.clone() {
            app.msg(format!("Audio no disponible: {}", e));
        }
        match start.view.as_deref() {
            Some("time") => app.view.time_based = true,
            Some("rows") => {
                app.view.time_based = false;
                app.view.apply_scrolls = false;
            }
            Some("scroll") | Some("game") => {
                app.view.time_based = false;
                app.view.apply_scrolls = true;
            }
            _ => {}
        }
        if let Some(p) = start.file {
            app.open_path(&p);
            if let Some(c) = start.chart {
                app.select_chart(c);
            }
            if let Some(b) = start.beat {
                app.set_cursor_beat(b);
            }
            if let Some((a, b)) = start.select {
                let cols = app.num_cols();
                app.selection = Some(Selection::rows(beat_to_row(a), beat_to_row(b), cols));
            }
            match start.mirror.as_deref() {
                Some("h") => app.mirror_selection(true, false),
                Some("v") => app.mirror_selection(false, true),
                Some("hv") => app.mirror_selection(true, true),
                _ => {}
            }
            match start.select_tempo.as_deref() {
                Some("todos") | Some("all") => app.select_tempo(None),
                Some(name) => match SegKind::parse(name) {
                    Some(k) => app.select_tempo(Some(k)),
                    None => app.msg(format!("--select-tempo: tipo desconocido \"{}\"", name)),
                },
                None => {}
            }
        }
        app.show_tempo = start.tempo;
        match start.dialog.as_deref() {
            Some("cancion") | Some("song") => app.show_song_props = true,
            Some("chart") => app.show_chart_props = true,
            Some("nuevo") | Some("new") => app.open_new_chart(),
            Some("importar") | Some("import") => app.open_import_skins(),
            Some("acerca") | Some("about") => app.show_about = true,
            Some("registro") | Some("log") => app.show_log = true,
            Some("actualizar") | Some("update") => {
                app.show_update = true;
                app.start_update_check(true);
            }
            _ => {}
        }
        if app.update_check {
            app.start_update_check(false);
        }
        match start.minimap.as_deref() {
            Some("densidad") | Some("density") => app.view.minimap_density = true,
            Some("notas") | Some("notes") => app.view.minimap_density = false,
            _ => {}
        }
        if let Some(div) = snap_div {
            app.set_snap_div(div);
        }
        if let Some(div) = start.snap {
            app.set_snap_div(div);
            app.custom_snap_edit = div;
        }
        app
    }

    fn msg(&mut self, s: impl Into<String>) {
        let s = s.into();
        eprintln!("{}", s);
        self.push_log(&s);
        self.messages.push((Instant::now(), s));
        if self.messages.len() > 6 {
            self.messages.remove(0);
        }
    }

    /// Suma un mensaje al registro (F2).
    fn push_log(&mut self, s: &str) {
        self.log.push((Instant::now(), s.to_string()));
        if self.log.len() > info::MAX_LOG {
            let extra = self.log.len() - info::MAX_LOG;
            self.log.drain(..extra);
        }
    }

    // ------------------------------------------------------------------
    // Archivos
    // ------------------------------------------------------------------

    fn request(&mut self, p: Pending) {
        if self.dirty {
            self.confirm = Some(p);
        } else {
            self.pending = Some(p);
        }
    }

    fn run_pending(&mut self, ctx: &egui::Context) {
        let Some(p) = self.pending.take() else { return };
        match p {
            Pending::Open(path) => self.open_path(&path),
            Pending::OpenDialog => {
                let mut dlg = rfd::FileDialog::new()
                    .add_filter("Simfiles", &["ssc", "sm"])
                    .add_filter("Audio (simfile nuevo)", &["ogg", "mp3", "wav", "flac"])
                    .add_filter("Todos", &["*"]);
                if let Some(dir) = self.song.as_ref().and_then(|s| s.dir()).or_else(|| self.recent.first().and_then(|p| p.parent().map(|d| d.to_path_buf()))) {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(path) = dlg.pick_file() {
                    self.open_path(&path);
                }
            }
            Pending::NewFromAudio => self.new_song_from_audio_dialog(),
            Pending::Close => self.close_song(),
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::Recover(dir) => self.recover(&dir),
            Pending::Restart => self.restart(ctx),
        }
    }

    fn close_song(&mut self) {
        self.audio.stop();
        self.audio.set_music(None);
        self.song = None;
        self.music = None;
        self.waveform = None;
        self.background = None;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.clear_selection();
        self.new_chart = None;
        self.confirm_delete_chart = None;
        self.preview_stop = None;
        self.audio_status.clear();
        self.load_gen += 1;
    }

    fn open_path(&mut self, path: &Path) {
        let is_audio = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ogg" | "mp3" | "wav" | "flac"))
            .unwrap_or(false);
        if is_audio {
            self.new_song_from_audio(path);
            return;
        }
        let song = match simfile::load(path) {
            Ok(s) => s,
            Err(e) => {
                self.msg(e);
                return;
            }
        };
        let n_charts = song.charts.len();
        self.install_song(song);
        self.add_recent(path);
        self.msg(format!("Abierto: {} ({} charts)", path.file_name().and_then(|n| n.to_str()).unwrap_or(""), n_charts));
    }

    /// Cierra la canción actual y pone esta en su lugar (al abrir un archivo o recuperar una
    /// copia automática).
    fn install_song(&mut self, song: Song) {
        self.close_song();
        for w in &song.warnings {
            self.push_log(w);
            self.messages.push((Instant::now(), w.clone()));
        }
        let first_pump = song.charts.iter().position(|c| c.style.game == Game::Pump).unwrap_or(0);
        let path = song.path.clone();
        self.song = Some(song);
        self.chart_idx = first_pump;
        self.current_player = 1;
        self.rebuild_timing();
        // La canción puede estar en otro simulador con más noteskins.
        let dirs = self.compute_skin_dirs(path.as_deref());
        if dirs != self.skin_dirs {
            self.set_skin_dirs(dirs);
        } else {
            self.refresh_player_skins();
        }
        self.set_cursor_beat(0.0);
        // Audio y fondo en segundo plano.
        self.load_media(true, true);
    }

    /// Recupera la copia automática de una ventana que se cerró mal: queda abierta con
    /// cambios sin guardar y, al guardar, va a su archivo original.
    fn recover(&mut self, dir: &Path) {
        let Some(i) = self.orphans.iter().position(|o| o.dir == dir) else { return };
        let orphan = self.orphans.remove(i);
        match orphan.load() {
            Ok(song) => {
                self.install_song(song);
                self.dirty = true;
                // Se copia a la sesión de esta ventana antes de borrar la vieja; si no se pudo,
                // la vieja se conserva para no quedarse sin ninguna.
                if self.autosave_now() {
                    orphan.discard();
                }
                let target = match &orphan.path {
                    Some(p) => format!("Ctrl+S lo guarda en {}", p.display()),
                    None => "guárdalo con Ctrl+S".to_string(),
                };
                self.msg(format!("Recuperado: {} ({}).", orphan.name(), target));
            }
            Err(e) => {
                self.msg(e);
                self.orphans.insert(i, orphan);
            }
        }
    }

    /// Escribe la copia automática de la canción (si cambió desde la última). `true` si la
    /// copia quedó al día.
    fn autosave_now(&mut self) -> bool {
        let (Some(session), Some(song)) = (self.autosave.as_mut(), self.song.as_ref()) else { return false };
        match session.write(song) {
            Ok(_) => {
                self.autosave_last = Some(Instant::now());
                true
            }
            Err(e) => {
                self.msg(format!("Autoguardado: {}", e));
                false
            }
        }
    }

    /// Llamado en cada cuadro: con cambios sin guardar, escribe la copia cada `autosave_min`
    /// minutos; sin cambios (se guardó, se descartó o se cerró), la borra.
    fn autosave_tick(&mut self, ctx: &egui::Context) {
        // Después de un error, la copia que se hizo se deja como está.
        if self.crash.is_some() {
            return;
        }
        if !self.dirty || self.song.is_none() || self.autosave_min == 0 {
            self.autosave_due = None;
            self.autosave_last = None;
            if let Some(s) = self.autosave.as_mut() {
                s.clear();
            }
            return;
        }
        if self.autosave.is_none() {
            return;
        }
        let now = Instant::now();
        let interval = Duration::from_secs(u64::from(self.autosave_min) * 60);
        let due = *self.autosave_due.get_or_insert(now + interval);
        if now >= due {
            self.autosave_now();
            self.autosave_due = Some(now + interval);
        }
        // Que el cuadro siguiente llegue a tiempo aunque no se toque nada.
        if let Some(due) = self.autosave_due {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    fn set_autosave_min(&mut self, min: u32) {
        self.autosave_min = min;
        self.autosave_due = None;
        self.msg(match min {
            0 => "Autoguardado desactivado".to_string(),
            1 => "Autoguardado cada minuto".to_string(),
            m => format!("Autoguardado cada {} minutos", m),
        });
    }

    /// Ventana para recuperar las copias que dejaron ventanas que se cerraron mal.
    fn recovery_window(&mut self, ctx: &egui::Context) {
        if !self.show_recovery || self.orphans.is_empty() || self.confirm.is_some() {
            return;
        }
        let mut chosen: Option<(PathBuf, bool)> = None;
        let mut later = false;
        egui::Window::new("Recuperar cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Step Charter no se cerró bien la última vez y quedaron copias automáticas de cambios que no se guardaron:");
                ui.add_space(6.0);
                for o in &self.orphans {
                    ui.group(|ui| {
                        ui.set_width(540.0);
                        ui.horizontal(|ui| {
                            ui.strong(o.name());
                            ui.label(RichText::new(o.age_text()).weak());
                            // De derecha a izquierda: el primero queda en el extremo.
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Descartar").on_hover_text("Borra esta copia").clicked() {
                                    chosen = Some((o.dir.clone(), false));
                                }
                                if ui.button("Recuperar").on_hover_text("Abre la copia con sus cambios; Ctrl+S la guarda en el archivo original").clicked() {
                                    chosen = Some((o.dir.clone(), true));
                                }
                            });
                        });
                        let file = match &o.path {
                            Some(p) => p.display().to_string(),
                            None => "Simfile nuevo, sin archivo".to_string(),
                        };
                        ui.label(RichText::new(file).small().weak());
                    });
                }
                ui.add_space(6.0);
                if ui.button("Decidir después").on_hover_text("Las copias se conservan: están en Archivo → Recuperar cambios sin guardar y se vuelven a ofrecer al abrir Step Charter").clicked() {
                    later = true;
                }
            });
        match chosen {
            Some((dir, true)) => self.request(Pending::Recover(dir)),
            Some((dir, false)) => {
                if let Some(i) = self.orphans.iter().position(|o| o.dir == dir) {
                    self.orphans.remove(i).discard();
                }
            }
            None => {}
        }
        if later {
            self.show_recovery = false;
        }
    }

    /// Carga en segundo plano el audio (#MUSIC) y/o el fondo (#BACKGROUND) de la canción.
    fn load_media(&mut self, music: bool, background: bool) {
        let Some(song) = self.song.as_ref() else { return };
        let music_path = song.music_path();
        let bg_path = song.file_resource("BACKGROUND");
        let gen = self.load_gen;
        if music {
            match music_path {
                Some(mp) => {
                    self.audio_status = format!("Cargando {}...", mp.file_name().and_then(|n| n.to_str()).unwrap_or(""));
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let r = audio::decode_file(&mp).map(|a| {
                            let wf = Waveform::build(&a);
                            (Arc::new(a), Arc::new(wf))
                        });
                        let _ = tx.send(Loaded::Audio(gen, r));
                    });
                }
                None => {
                    self.audio_status = "Sin audio (no se encontró #MUSIC)".into();
                    self.audio.stop();
                    self.audio.set_music(None);
                    self.music = None;
                    self.waveform = None;
                }
            }
        }
        if background {
            match bg_path {
                Some(bp) => {
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let r = image::open(&bp).map_err(|e| e.to_string()).map(|img| {
                            let img = if img.width() > 1920 || img.height() > 1080 { img.thumbnail(1920, 1080) } else { img };
                            let rgba = img.to_rgba8();
                            egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
                        });
                        let _ = tx.send(Loaded::Background(gen, r));
                    });
                }
                None => self.background = None,
            }
        }
    }

    fn poll_loaders(&mut self, ctx: &egui::Context) {
        while let Ok(l) = self.rx.try_recv() {
            match l {
                Loaded::Audio(gen, r) if gen == self.load_gen => match r {
                    Ok((a, wf)) => {
                        self.audio_status = format!("{:.0} Hz, {}", a.rate, fmt_time(a.duration()));
                        self.audio.set_music(Some(a.clone()));
                        self.music = Some(a);
                        self.waveform = Some(wf);
                        self.update_ticks();
                    }
                    Err(e) => {
                        self.audio_status = format!("Error: {}", e);
                        self.msg(format!("Audio: {}", e));
                    }
                },
                Loaded::Background(gen, r) if gen == self.load_gen => {
                    if let Ok(img) = r {
                        self.background = Some(ctx.load_texture("background", img, egui::TextureOptions::LINEAR));
                    }
                }
                Loaded::UpdateChecked(r) => self.on_update_checked(r),
                Loaded::UpdateInstalled(r) => self.on_update_installed(r),
                _ => {}
            }
        }
    }

    /// Pone el archivo al principio de los recientes.
    fn add_recent(&mut self, path: &Path) {
        let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let abs = PathBuf::from(abs.to_string_lossy().trim_start_matches(r"\\?\").to_string());
        self.recent.retain(|p| p != &abs);
        self.recent.insert(0, abs);
        self.recent.truncate(MAX_RECENT);
    }

    fn save(&mut self, save_as: bool) {
        let Some(song) = self.song.as_ref() else { return };
        let target = match (&song.path, song.format, save_as) {
            (Some(p), SimFormat::Ssc, false) => Some(p.clone()),
            (Some(p), SimFormat::Sm, false) => Some(p.with_extension("ssc")),
            _ => {
                let mut dlg = rfd::FileDialog::new().add_filter("StepMania 5 (.ssc)", &["ssc"]);
                if let Some(p) = &song.path {
                    if let Some(d) = p.parent() {
                        dlg = dlg.set_directory(d);
                    }
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        dlg = dlg.set_file_name(format!("{}.ssc", stem));
                    }
                }
                dlg.save_file()
            }
        };
        let Some(target) = target else { return };
        match simfile::save_ssc(song, &target) {
            Ok(()) => {
                let reload = simfile::load(&target);
                let song = self.song.as_mut().unwrap();
                song.path = Some(target.clone());
                song.format = SimFormat::Ssc;
                // Las notas guardadas pasan a ser el estado "original".
                if let Ok(saved) = reload {
                    for (c, s) in song.charts.iter_mut().zip(saved.charts.into_iter()) {
                        c.notes_raw = s.notes_raw;
                        c.notes_orig = s.notes_orig;
                    }
                }
                self.dirty = false;
                // Un simfile nuevo (desde un audio) o un "guardar como" también va a recientes.
                self.add_recent(&target);
                self.msg(format!("Guardado: {}", target.display()));
            }
            Err(e) => self.msg(e),
        }
    }

    // ------------------------------------------------------------------
    // Chart / timing / cursor
    // ------------------------------------------------------------------

    fn chart(&self) -> Option<&Chart> {
        self.song.as_ref().and_then(|s| s.charts.get(self.chart_idx))
    }

    fn timing(&self) -> Option<&TimingData> {
        self.song.as_ref().map(|s| s.chart_timing(self.chart_idx))
    }

    fn select_chart(&mut self, idx: usize) {
        let Some(song) = self.song.as_ref() else { return };
        if song.charts.is_empty() {
            return;
        }
        let idx = idx.min(song.charts.len() - 1);
        if idx == self.chart_idx {
            return;
        }
        let beat = self.cursor_beat;
        self.chart_idx = idx;
        self.stop_placing();
        self.held_keys.clear();
        self.clear_selection();
        self.refresh_player_skins();
        let max_p = self.chart().map(|c| c.players).unwrap_or(1).max(1);
        self.current_player = self.current_player.clamp(1, max_p);
        self.rebuild_timing();
        self.set_cursor_beat(beat);
        if self.audio.is_playing() {
            self.audio.play(self.cursor_time);
        }
    }

    /// Selecciona un chart aunque sea el mismo índice (tras crear o borrar charts).
    fn select_chart_force(&mut self, idx: usize) {
        let beat = self.cursor_beat;
        let n = self.song.as_ref().map(|s| s.charts.len()).unwrap_or(0);
        self.chart_idx = idx.min(n.saturating_sub(1));
        self.stop_placing();
        self.held_keys.clear();
        self.clear_selection();
        let max_p = self.chart().map(|c| c.players).unwrap_or(1).max(1);
        self.current_player = self.current_player.clamp(1, max_p);
        self.refresh_player_skins();
        self.rebuild_timing();
        self.set_cursor_beat(beat);
    }

    fn rebuild_timing(&mut self) {
        if let Some(td) = self.timing() {
            let table = td.build_table();
            let map = Arc::new(ScrollMap::new(td, &table));
            self.table = table;
            self.scroll_map = map;
        }
        self.update_ticks();
    }

    fn update_ticks(&mut self) {
        let Some(chart) = self.chart() else {
            self.audio.set_ticks(Vec::new(), Vec::new());
            return;
        };
        let mut rows: Vec<i32> = chart
            .notes
            .iter()
            .filter(|n| !n.fake && matches!(n.kind, NoteKind::Tap | NoteKind::Hold | NoteKind::Roll | NoteKind::Lift))
            .map(|n| n.row)
            .collect();
        rows.dedup();
        let note_ticks: Vec<f64> = rows.iter().map(|&r| self.table.time_at_row(r)).collect();
        let last_beat = row_to_beat(chart.last_row());
        let audio_end = self.music.as_ref().map(|m| self.table.beat_at_time(m.duration())).unwrap_or(0.0);
        let end = last_beat.max(audio_end).ceil() as i64 + 4;
        let beat_ticks: Vec<f64> = (0..end.min(20000)).map(|b| self.table.time_at_beat(b as f64)).collect();
        self.audio.set_ticks(note_ticks, beat_ticks);
    }

    /// Mueve el cursor a un beat. Al navegar a mano el cursor no baja del beat 0
    /// (compás 0); sólo la reproducción puede estar antes, si la música empieza antes.
    /// El cursor va del beat 0 a la fila final del chart (ver `timing::end_row`).
    fn set_cursor_beat(&mut self, beat: f64) {
        let beat = beat.clamp(0.0, row_to_beat(self.end_row()).max(0.0));
        self.cursor_beat = beat;
        self.cursor_time = self.table.time_at_beat(beat);
    }

    /// Fila final: la última nota, el último cambio de tempo o el final de la música, más 2 s.
    /// Hasta ahí llegan el cursor y el minimapa, y ahí se detiene la reproducción. Las notas que
    /// se están poniendo con las teclas no cuentan: un hold que se alarga con la música sonando
    /// no corre el final (y la reproducción no seguiría para siempre).
    fn end_row(&self) -> i32 {
        let (Some(chart), Some(td)) = (self.chart(), self.timing()) else { return 0 };
        let music = self.music.as_ref().map(|m| m.duration());
        let last = self.placer.as_ref().map(|p| p.last_row()).unwrap_or_else(|| chart.last_row());
        timing::end_row(last, td, &self.table, music)
    }

    fn set_cursor_time(&mut self, t: f64) {
        self.cursor_time = t;
        self.cursor_beat = self.table.beat_at_time(t);
    }

    /// Divisiones por compás del snap actual (16 = 1/16).
    fn snap(&self) -> i32 {
        SNAPS.get(self.snap_idx).copied().or(self.custom_snap).unwrap_or(SNAPS[DEFAULT_SNAP])
    }

    /// Elige el snap de `div` divisiones por compás: uno de la lista o, si no está, el
    /// personalizado (como el *Set Snap* de ArrowVortex).
    fn set_snap_div(&mut self, div: i32) {
        let div = div.clamp(4, ROWS_PER_MEASURE);
        match SNAPS.iter().position(|&s| s == div) {
            Some(i) => self.snap_idx = i,
            None => {
                self.custom_snap = Some(div);
                self.snap_idx = CUSTOM_SNAP;
            }
        }
    }

    /// Último snap de ← →: el personalizado si hay uno, si no 1/192.
    fn last_snap_idx(&self) -> usize {
        if self.custom_snap.is_some() {
            CUSTOM_SNAP
        } else {
            SNAPS.len() - 1
        }
    }

    /// Fila del snap actual más cercana a una posición en beats.
    fn snap_beat(&self, beat: f64) -> i32 {
        snap::closest(beat * ROWS_PER_BEAT as f64, self.snap())
    }

    fn cursor_row(&self) -> i32 {
        beat_to_row(self.cursor_beat)
    }

    /// Mueve el cursor `steps` líneas de snap (negativo = hacia atrás).
    fn move_snap(&mut self, steps: i32) {
        if steps == 0 {
            return;
        }
        let (div, forward) = (self.snap(), steps > 0);
        let mut row = snap::step_from(self.cursor_beat * ROWS_PER_BEAT as f64, div, forward);
        for _ in 1..steps.abs() {
            row = snap::step(row, div, forward);
        }
        self.jump_to_row(row);
    }

    /// Mueve el cursor al siguiente/anterior múltiplo de `rows` filas (beat o compás).
    fn move_rows(&mut self, rows: i32) {
        let unit = rows.abs().max(1);
        let r = self.cursor_row();
        let target = if rows > 0 { r.div_euclid(unit) * unit + unit } else { (r + unit - 1).div_euclid(unit) * unit - unit };
        self.jump_to_row(target);
    }

    /// Ctrl+↑ / Ctrl+↓: al inicio o al final del stream en el que está el cursor.
    fn jump_to_stream(&mut self, start: bool) {
        let target = self.chart().and_then(|c| edit::stream_bound(&c.notes, self.cursor_row(), start));
        if let Some(row) = target {
            self.jump_to_row(row);
        }
    }

    fn jump_to_row(&mut self, row: i32) {
        let was_playing = self.audio.is_playing();
        self.set_cursor_beat(row_to_beat(row));
        if was_playing {
            self.audio.play(self.cursor_time);
        }
        if let Some(a) = self.sel_anchor {
            self.selection = Some(Selection::rows(a, self.cursor_row(), self.num_cols()));
        }
        self.apply_placing();
    }

    fn toggle_play(&mut self) {
        self.preview_stop = None;
        if self.audio.is_playing() {
            self.audio.stop();
            // Al detener, el cursor vuelve a la fila más cercana del snap.
            let r = self.snap_beat(self.cursor_beat);
            self.set_cursor_beat(row_to_beat(r));
            self.apply_placing();
        } else if self.song.is_some() {
            // Las teclas de columna que se mantienen siguen poniendo su nota: el hold crece con
            // la música hasta soltarlas, como en ArrowVortex.
            self.audio.play(self.cursor_time);
        }
    }

    fn zoom(&mut self, factor: f32) {
        self.view.zoom = (self.view.zoom * factor).clamp(10.0, 3000.0);
    }

    // ------------------------------------------------------------------
    // Edición
    // ------------------------------------------------------------------

    fn push_entry(&mut self, e: UndoEntry) {
        self.undo.push(e);
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Guarda las notas del chart actual para poder deshacer.
    fn push_undo(&mut self) {
        if let Some(c) = self.chart() {
            let e = UndoEntry::Notes { chart: self.chart_idx, notes: c.notes.clone() };
            self.push_entry(e);
        }
    }

    /// Guarda el timing del chart actual para deshacer. Si usa el de la canción se guarda
    /// `None`: al deshacer vuelve a usarlo (ver `edit_timing_mut`).
    fn push_undo_timing(&mut self) {
        let Some(c) = self.song.as_ref().and_then(|s| s.charts.get(self.chart_idx)) else { return };
        let e = UndoEntry::Timing { chart: Some(self.chart_idx), timing: c.timing.clone() };
        self.push_entry(e);
    }

    fn undo_redo(&mut self, undo: bool) {
        self.stop_placing();
        let entry = if undo { self.undo.pop() } else { self.redo.pop() };
        let Some(entry) = entry else { return };
        let Some(song) = self.song.as_mut() else { return };
        // Fila del primer cambio de notas, para llevar el cursor ahí si no se ve.
        let mut changed_row = None;
        let back = match entry {
            UndoEntry::Notes { chart, notes } => {
                let Some(c) = song.charts.get_mut(chart) else { return };
                let current = std::mem::replace(&mut c.notes, notes);
                changed_row = edit::first_changed_row(&current, &c.notes);
                if self.chart_idx != chart {
                    self.chart_idx = chart;
                    self.clear_selection();
                }
                UndoEntry::Notes { chart, notes: current }
            }
            UndoEntry::Timing { chart: None, timing } => {
                let current = std::mem::replace(&mut song.timing, timing.unwrap_or_default());
                UndoEntry::Timing { chart: None, timing: Some(current) }
            }
            UndoEntry::Song { header, timing, charts, chart_idx } => {
                let back = UndoEntry::Song {
                    header: std::mem::replace(&mut song.header, header),
                    timing: std::mem::replace(&mut song.timing, timing),
                    charts: std::mem::replace(&mut song.charts, charts),
                    chart_idx: self.chart_idx,
                };
                self.chart_idx = chart_idx;
                self.clear_selection();
                back
            }
            UndoEntry::Timing { chart: Some(i), timing } => {
                let Some(c) = song.charts.get_mut(i) else { return };
                let current = std::mem::replace(&mut c.timing, timing);
                if self.chart_idx != i {
                    self.chart_idx = i;
                    self.clear_selection();
                }
                UndoEntry::Timing { chart: Some(i), timing: current }
            }
        };
        if undo {
            self.redo.push(back);
        } else {
            self.undo.push(back);
        }
        self.dirty = true;
        self.meta_edit_active = false;
        let n = self.song.as_ref().map(|s| s.charts.len()).unwrap_or(0);
        self.chart_idx = self.chart_idx.min(n.saturating_sub(1));
        self.refresh_player_skins();
        self.after_timing_change();
        // Como en ArrowVortex, el cursor sólo se mueve si el cambio no se ve en pantalla.
        if let (true, Some(row)) = (self.undo_jump, changed_row) {
            if !self.row_on_screen(row) {
                self.jump_to_row(row);
            }
        }
        self.msg(if undo { "Deshacer" } else { "Rehacer" });
    }

    /// ¿La fila se ve en el notefield (con un margen de 16 px, como en ArrowVortex)?
    fn row_on_screen(&self, row: i32) -> bool {
        let Some(l) = self.layout.as_ref() else { return false };
        let y = l.y_of_row(&self.table, row);
        y >= l.rect.top() + 16.0 && y <= l.rect.bottom() - 16.0
    }

    fn chart_mut(&mut self) -> Option<&mut Chart> {
        let idx = self.chart_idx;
        self.song.as_mut().and_then(|s| s.charts.get_mut(idx))
    }

    fn num_cols(&self) -> usize {
        self.chart().map(|c| c.num_cols).unwrap_or(1)
    }

    fn notes_changed(&mut self) {
        self.dirty = true;
        self.update_ticks();
    }

    // ------------------------------------------------------------------
    // Noteskins externos (importados o del simulador)
    // ------------------------------------------------------------------

    /// Carpetas de noteskins, en orden de prioridad: la elegida a mano, la de los importados
    /// de un simulador, `noteskins/pump` junto a la app (portátil) y la del simulador de la
    /// canción abierta (hermana de su carpeta `Songs`).
    fn compute_skin_dirs(&self, song: Option<&Path>) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if !self.view.skins_dir.is_empty() {
            let p = PathBuf::from(&self.view.skins_dir);
            if p.is_dir() {
                dirs.push(p);
            }
        }
        dirs.extend(noteskin::imported_skins_dir().filter(|d| d.is_dir()));
        dirs.extend(noteskin::portable_skins_dir());
        dirs.extend(noteskin::guess_skins_dir(song));
        let mut seen: Vec<PathBuf> = Vec::new();
        dirs.retain(|d| {
            let key = d.canonicalize().unwrap_or_else(|_| d.clone());
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        dirs
    }

    fn set_skin_dirs(&mut self, dirs: Vec<PathBuf>) {
        let mut list: Vec<(String, PathBuf)> = Vec::new();
        for d in &dirs {
            for n in noteskin::list_skins(d) {
                if !list.iter().any(|(m, _)| m.eq_ignore_ascii_case(&n)) {
                    list.push((n, d.clone()));
                }
            }
        }
        list.sort_by_key(|(n, _)| n.to_ascii_lowercase());
        self.skin_list = list;
        self.skin_dirs = dirs;
        self.skin_cache.clear();
        self.reload_skins();
    }

    /// Etiqueta de una carpeta de noteskins para el menú.
    fn skin_dir_label(&self, dir: &Path) -> &'static str {
        if !self.view.skins_dir.is_empty() && Path::new(&self.view.skins_dir) == dir {
            "Carpeta elegida"
        } else if noteskin::imported_skins_dir().as_deref() == Some(dir) {
            "Importados"
        } else if noteskin::portable_skins_dir().as_deref() == Some(dir) {
            "Junto a la app"
        } else {
            "Simulador"
        }
    }

    /// Noteskin por nombre (desde la caché o cargándolo de la carpeta).
    fn get_skin(&mut self, name: &str) -> Option<Arc<ExternalSkin>> {
        if let Some(s) = self.skin_cache.get(name) {
            return Some(s.clone());
        }
        let base = self.skin_list.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, d)| d.clone())?;
        let dir = base.join(name);
        if !dir.is_dir() {
            return None;
        }
        match noteskin::load_external(&self.egui_ctx, &dir) {
            Ok(s) => {
                let s = Arc::new(s);
                self.skin_cache.insert(name.to_string(), s.clone());
                Some(s)
            }
            Err(e) => {
                self.msg(e);
                None
            }
        }
    }

    fn reload_skins(&mut self) {
        self.ext_skin = if self.view.noteskin.is_empty() {
            None
        } else {
            let n = self.view.noteskin.clone();
            let s = self.get_skin(&n);
            if s.is_none() {
                self.msg(format!("No se encontró el noteskin \"{}\"; se usa el integrado.", n));
            }
            s
        };
        self.refresh_player_skins();
    }

    /// En charts co-op, cada jugador usa el noteskin que declara `#PRELOADNOTESKIN`.
    fn refresh_player_skins(&mut self) {
        self.player_skins.clear();
        if !self.view.coop_skins || self.skin_list.is_empty() {
            return;
        }
        let names: Vec<String> = match self.chart() {
            Some(c) if c.players > 1 => c
                .get_or("PRELOADNOTESKIN")
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        for n in names {
            match self.get_skin(&n) {
                Some(s) => self.player_skins.push(s),
                None => break,
            }
        }
    }

    fn choose_skin(&mut self, name: Option<String>, vector: bool) {
        self.view.vector_skin = vector;
        self.view.noteskin = name.unwrap_or_default();
        self.reload_skins();
        let label = if vector {
            "vectorial".to_string()
        } else if self.view.noteskin.is_empty() {
            "ArrowVortex pump (integrado)".to_string()
        } else {
            self.view.noteskin.clone()
        };
        self.msg(format!("Noteskin: {}", label));
    }

    // ------------------------------------------------------------------
    // Selección, portapapeles y espejo
    // ------------------------------------------------------------------

    fn clear_selection(&mut self) {
        self.selection = None;
        self.sel_anchor = None;
        self.drag_start = None;
        self.tempo_sel.clear();
    }

    fn need_selection(&mut self) -> Option<Selection> {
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
            let Some(song) = self.song.as_ref() else { return };
            let Some(chart) = song.charts.get(self.chart_idx) else { return };
            let filter = make(chart, song.chart_timing(self.chart_idx));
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
    fn region_key(&mut self) {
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

    fn select_all(&mut self) {
        self.sel_anchor = None;
        self.selection = self.whole_chart();
        self.tempo_sel.clear();
    }

    /// Ctrl+Shift+A: todas las notas y todos los cambios de tempo.
    fn select_everything(&mut self) {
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
    fn select_tempo(&mut self, kind: Option<SegKind>) {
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

    /// Guarda para deshacer lo que va a cambiar: las notas, el timing o, si cambian ambos, la
    /// canción completa (un solo paso).
    fn push_undo_for(&mut self, notes: bool, timing: bool) {
        match (notes, timing) {
            (true, true) => {
                if let Some(e) = self.song_snapshot() {
                    self.push_entry(e);
                }
            }
            (false, true) => self.push_undo_timing(),
            _ => self.push_undo(),
        }
    }

    /// Selecciona desde el inicio hasta el cursor (`before`) o desde el cursor hasta el final.
    fn select_from_cursor(&mut self, before: bool) {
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
    fn copy_selection(&mut self, ctx: &egui::Context, cut: bool) {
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
    fn count_text(notes: usize, tempo: usize, show_notes: bool) -> String {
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
    fn delete_selection(&mut self) {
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
    /// tempo de Step Charter se usa; si no, el portapapeles interno).
    fn paste(&mut self, text: Option<String>) {
        if self.audio.is_playing() {
            return;
        }
        let clip = text.as_deref().and_then(Clip::from_text).or_else(|| self.clipboard.clone());
        let Some(mut clip) = clip.filter(|c| c.with_notes || !c.tempo.is_empty()) else {
            self.msg("No hay nada copiado.");
            return;
        };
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
            let (sel, n) = edit::paste(&mut chart.notes, &clip, at, num_cols);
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
        self.msg(format!("Pegado: {}", Self::count_text(added, n_tempo, clip.with_notes)));
    }

    /// Códigos de los menús de selección por tipo: 0..8 tipos, 50+p jugador, 100+q cuantización.
    fn select_by_code(&mut self, code: u8) {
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
    fn mirror_selection(&mut self, horizontal: bool, vertical: bool) {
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
    fn switch_side(&mut self) {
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
        self.selection = Some(Selection { c0, c1, ..sel });
        self.notes_changed();
        self.msg(format!("{}: {} notas", what, n));
    }

    /// Convierte el tipo de las notas seleccionadas (*Editar → Convertir*).
    fn convert_selection(&mut self, conv: Convert) {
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
    fn scale_selection(&mut self, num: i32, den: i32) {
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
        let (n, truncated) = edit::scale(&mut chart.notes, &sel, num, den);
        self.notes_changed();
        let verb = if num > den { "Expandidas" } else { "Comprimidas" };
        let cut = if truncated { "; las que salían de la región se eliminaron" } else { "" };
        self.msg(format!("{} {}:{} {} notas{}", verb, num, den, n, cut));
    }

    /// Tecla `/`: con notas seleccionadas en un chart co-op, las pasa al jugador siguiente;
    /// si no, cambia el jugador de las notas nuevas (como en ArrowVortex).
    fn slash_key(&mut self) {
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
            self.msg(format!("Jugador para notas nuevas: P{}", p));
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

    /// Herramientas de tempo: BPM límite (Ctrl+B), selección → stop / stutter y copiar / pegar
    /// tempo. Actúan sobre el timing que usa el chart (el propio o el de la canción).
    fn tempo_tool(&mut self, tool: TempoTool) {
        if self.audio.is_playing() {
            return;
        }
        let idx = self.chart_idx;
        let cursor = self.cursor_row();
        let sel = self.selection.clone();
        if tool == TempoTool::CopyTempo {
            let Some(sel) = self.need_selection() else { return };
            let Some(song) = self.song.as_ref() else { return };
            let clip = edit::copy_tempo(song.chart_timing(idx), sel.r0, sel.r1);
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
        let clip = self.tempo_clipboard.clone();
        if tool == TempoTool::PasteTempo && clip.is_none() {
            self.msg("No hay tempo copiado (Tempo → Copiar tempo de la selección).");
            return;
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

    // ------------------------------------------------------------------
    // Edición de tempo
    // ------------------------------------------------------------------

    /// Timing que editan el editor de tempo, las cajas y las herramientas: siempre el del chart
    /// actual. Los gimmicks y los cambios de tempo son de cada chart: si el chart usa el timing
    /// de la canción, primero se le crea uno propio (copia del de la canción), así el cambio no
    /// llega a los demás. El offset y el BPM inicial de la canción se editan en el panel
    /// izquierdo (`set_song_offset`, `set_song_bpm`).
    fn edit_timing_mut(&mut self) -> Option<&mut TimingData> {
        let idx = self.chart_idx;
        self.song.as_mut()?.own_timing_mut(idx)
    }

    /// Cambia el offset de la canción y corre lo mismo el de los charts con timing propio (la
    /// música es la misma para todos). Un solo paso de deshacer por edición.
    fn set_song_offset(&mut self, new: f64) {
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
    fn set_song_bpm(&mut self, new: f64) {
        let Some(old) = self.song.as_ref().and_then(|s| s.timing.bpms.first()).map(|b| b.bpm) else { return };
        if new <= 0.0 || (new - old).abs() < 1e-9 {
            return;
        }
        self.meta_begin();
        if self.song.as_mut().map(|s| s.set_first_bpm_all(new)).unwrap_or(false) {
            self.dirty = true;
            self.after_timing_change();
        }
    }

    /// Tras cambiar el timing: recalcular tablas y ticks, conservando el beat del cursor.
    fn after_timing_change(&mut self) {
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

    fn apply_tempo_actions(&mut self, ctx: &egui::Context, actions: Vec<TempoAction>) {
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
                TempoAction::DropOwn => {
                    let idx = self.chart_idx;
                    let Some(song) = self.song.as_ref() else { continue };
                    let prev = song.charts.get(idx).map(|c| c.timing.clone());
                    let Some(prev) = prev else { continue };
                    self.push_entry(UndoEntry::Timing { chart: Some(idx), timing: prev });
                    let song = self.song.as_mut().unwrap();
                    song.charts[idx].timing = None;
                    self.tempo_sel.clear();
                    self.tempo_edit_active = true;
                    changed = true;
                }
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

    fn tempo_window(&mut self, ctx: &egui::Context) {
        if !self.show_tempo {
            return;
        }
        let mut open = true;
        let mut actions: Vec<TempoAction> = Vec::new();
        let row = self.cursor_row();
        let screen = ctx.screen_rect();
        let (mut ins_beats, mut ins_all) = (self.insert_beats, self.insert_all_charts);
        let pin = self.is_pinned("Tempo y sincronía");
        let win = egui::Window::new("Tempo y sincronía").movable(!pin)
            .open(&mut open)
            .default_pos(egui::pos2(screen.right() - 360.0, screen.top() + 60.0))
            .default_width(330.0)
            .resizable(false)
            .show(ctx, |ui| {
                let Some(song) = self.song.as_ref() else {
                    ui.label("Abre un simfile primero.");
                    return;
                };
                let Some(chart) = song.charts.get(self.chart_idx) else {
                    ui.label("Esta canción no tiene charts.");
                    return;
                };
                let own = chart.timing.is_some();
                let td = song.chart_timing(self.chart_idx);
                ui.label(RichText::new(format!("Gimmicks y cambios de tempo de {}", chart.display_name())).strong());
                if own {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Este chart tiene su propio timing.");
                        if ui
                            .small_button("Volver al timing de la canción")
                            .on_hover_text("Descarta los gimmicks y cambios de tempo de este chart y vuelve a usar los de la canción (Ctrl+Z lo deshace)")
                            .clicked()
                        {
                            actions.push(TempoAction::DropOwn);
                        }
                    });
                } else {
                    ui.weak("Usa el timing de la canción: al cambiar algo aquí se le crea uno propio y el cambio queda sólo en este chart.");
                }
                ui.small("El offset y el BPM inicial de la canción (para todos los charts) se editan en el panel izquierdo.");
                ui.separator();

                ui.label(format!("En el cursor: beat {:.3}  (fila {})", row_to_beat(row), row));
                egui::Grid::new("tempo_at_cursor").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                    for kind in SegKind::BASIC {
                        tempo_seg_row(ui, td, kind, row, &mut actions);
                    }
                });
                ui.small("Si cambias un valor donde no hay segmento, se crea uno en el cursor.");
                ui.horizontal_wrapped(|ui| {
                    let has_sel = self.selection.is_some();
                    let tip = if has_sel {
                        "Cambios de BPM con el mismo valor al inicio y al final de la selección: no alteran la sincronía y permiten ajustar el tempo sólo entre ellos"
                    } else {
                        "Cambio de BPM con el mismo valor en el cursor: no altera la sincronía y sirve de límite para ajustar el tempo"
                    };
                    if ui.small_button("BPM límite (Ctrl+B)").on_hover_text(tip).clicked() {
                        actions.push(TempoAction::Tool(TempoTool::BoundingBpm));
                    }
                    let stop_tip = "Un stop en el inicio de la selección que dura lo mismo que ella (lo que sigue se retrasa: luego suele borrarse esa zona)";
                    if ui.add_enabled(has_sel, egui::Button::new("Selección → stop").small()).on_hover_text(stop_tip).clicked() {
                        actions.push(TempoAction::Tool(TempoTool::RegionStop));
                    }
                    let stutter_tip = "Gimmick: la mitad del tiempo de la selección es un stop y en la otra mitad pasan sus beats más rápido. No desfasa lo que sigue";
                    if ui.add_enabled(has_sel, egui::Button::new("Selección → stutter").small()).on_hover_text(stutter_tip).clicked() {
                        actions.push(TempoAction::Tool(TempoTool::RegionStutter));
                    }
                });
                ui.separator();

                egui::CollapsingHeader::new("StepMania 5: compás, ticks, combo, speed, scroll, fakes y labels")
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::Grid::new("tempo_sm5").num_columns(3).spacing([8.0, 4.0]).show(ui, |ui| {
                            for kind in SegKind::SM5 {
                                tempo_seg_row(ui, td, kind, row, &mut actions);
                            }
                        });
                    });
                ui.separator();

                ui.label(RichText::new("Insertar o borrar beats en el cursor").strong());
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut ins_beats).speed(0.25).range(0.0..=10000.0).max_decimals(3).suffix(" beats"));
                    egui::ComboBox::from_id_salt("insert_target")
                        .selected_text(if ins_all { "Todos los charts" } else { "Este chart" })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut ins_all, false, "Este chart");
                            ui.selectable_value(&mut ins_all, true, "Todos los charts");
                        })
                        .response
                        .on_hover_text("A qué notas y cambios de tempo se aplica");
                });
                let ins_rows = (ins_beats * ROWS_PER_BEAT as f64).round() as i32;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(ins_rows > 0, egui::Button::new("Insertar"))
                        .on_hover_text("Desplaza hacia abajo las notas y los cambios de tempo desde el cursor")
                        .clicked()
                    {
                        actions.push(TempoAction::InsertRows(ins_rows, ins_all));
                    }
                    if ui
                        .add_enabled(ins_rows > 0, egui::Button::new("Borrar"))
                        .on_hover_text("Elimina las notas y los cambios de tempo de esa zona y sube lo que viene después")
                        .clicked()
                    {
                        actions.push(TempoAction::InsertRows(-ins_rows, ins_all));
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
                                    let can = edit::seg_can_remove(td, kind, r);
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
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), "Tempo y sincronía", pin);
        self.set_pinned("Tempo y sincronía", pin);
        self.show_tempo = open;
        self.insert_beats = ins_beats;
        self.insert_all_charts = ins_all;
        self.apply_tempo_actions(ctx, actions);
    }

    /// (jugador, bloque, usar tokens de StepF2) para notas nuevas en el chart actual.
    fn new_note_target(&self, chart: &Chart) -> (u8, u8, bool) {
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
    fn apply_placing(&mut self) {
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
    fn stop_placing(&mut self) {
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
        if self.held_keys.release(col) && self.jump_next && !self.audio.is_playing() {
            self.move_snap(1);
        }
    }

    /// Silencia o devuelve el sonido de la música (los ticks siguen sonando).
    fn toggle_mute(&mut self) {
        let muted = !self.audio.muted();
        self.audio.set_muted(muted);
        self.msg(if muted { "Música silenciada (M)" } else { "Música con sonido" });
    }

    fn toggle_jump_next(&mut self) {
        self.jump_next = !self.jump_next;
        self.msg(if self.jump_next { "Avanzar al poner una nota: activado" } else { "Avanzar al poner una nota: desactivado" });
    }

    // ------------------------------------------------------------------
    // Entrada
    // ------------------------------------------------------------------

    fn handle_input(&mut self, ctx: &egui::Context) {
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

        let mut actions: Vec<Box<dyn FnOnce(&mut App)>> = Vec::new();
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
            on!(shift, Key::T, |a: &mut App| a.show_tempo = !a.show_tempo);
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

            // Ctrl+C / Ctrl+X / Ctrl+V llegan como eventos propios, no como teclas.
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
                    _ => a.paste(text),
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

    fn handle_field_mouse(&mut self, ui: &egui::Ui, response: &egui::Response, layout: &Layout) {
        if response.hovered() {
            let mut steps = 0i32;
            let mut zoom_steps = 0i32;
            let mut scale_steps = 0i32;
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
                        ui.label(RichText::new(format!("{} {}", kind.name(), edit::seg_value_text(kind, &value))).strong().color(notefield::seg_color(kind)));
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

    /// Editor junto a la caja de tempo seleccionada (cuando hay sólo una y ninguna nota
    /// seleccionada): valor, beat, borrar e ir al beat.
    fn tempo_box_editor(&mut self, ctx: &egui::Context) {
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
                // Sólo el primer BPM no se puede borrar ni mover.
                let can_remove = edit::seg_can_remove(td, kind, row);
                egui::Area::new(egui::Id::new("tempo_box_editor"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .pivot(pivot)
                    .constrain(true)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(kind.name()).strong().color(notefield::seg_color(kind))).on_hover_text(kind.help());
                                if let Some(v) = seg_value_editor(ui, kind, &value) {
                                    actions.push(TempoAction::Set(kind, row, v));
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
                            });
                            ui.horizontal(|ui| {
                                ui.label("Beat");
                                let mut beat = row_to_beat(row);
                                let dv = egui::DragValue::new(&mut beat).speed(0.05).range(0.0..=100000.0).fixed_decimals(3);
                                let tip = if can_remove { "Mover este cambio de tempo a otro beat" } else { "El primer BPM no se puede mover" };
                                if ui.add_enabled(can_remove, dv).on_hover_text(tip).on_disabled_hover_text(tip).changed() {
                                    actions.push(TempoAction::Move(kind, row, beat_to_row(beat)));
                                }
                                if ui.small_button("Ir").on_hover_text("Llevar el cursor a este beat").clicked() {
                                    actions.push(TempoAction::Jump(row));
                                }
                                let tip = if can_remove { "Borrar este cambio de tempo (Supr)" } else { "El primer BPM no se puede borrar" };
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

    // ------------------------------------------------------------------
    // Interfaz
    // ------------------------------------------------------------------

    fn menu_bar(&mut self, ctx: &egui::Context) {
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
                        self.paste(None);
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
                                if ui.button(RichText::new(edit::quant_name(q)).color(noteskin::quant_color(q))).clicked() {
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
                            if ui.button(RichText::new(kind.name()).color(notefield::seg_color(kind))).on_hover_text(kind.help()).clicked() {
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
                    if self.chart().map(|c| c.players).unwrap_or(1) > 1 {
                        if ui.add_enabled(has_sel, egui::Button::new("Pasar la selección al jugador siguiente").shortcut_text("/")).clicked() {
                            ui.close_menu();
                            self.slash_key();
                        }
                    }
                });
                ui.menu_button("Tempo", |ui| {
                    if ui.add(egui::Button::new("Editor de tempo y sincronía").shortcut_text("Shift+T")).clicked() {
                        ui.close_menu();
                        self.show_tempo = true;
                    }
                    ui.checkbox(&mut self.tempo_box_auto, "Abrir el editor al seleccionar una caja de tempo")
                        .on_hover_text("Al seleccionar una sola caja (BPM, stop, scroll…) se abre a su lado su editor, como el Selection Tempo Editor de ArrowVortex. Desactivado, la caja se edita en el editor de tempo (Shift+T).");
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
                    ui.checkbox(&mut self.view.show_waveform, "Mostrar waveform");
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
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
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
                    ui.menu_button(format!("Snap: 1/{}", self.snap()), |ui| {
                        for (i, q) in SNAPS.into_iter().enumerate() {
                            ui.radio_value(&mut self.snap_idx, i, RichText::new(format!("1/{}  ({})", q, edit::quant_name(q))).color(noteskin::quant_color(q)));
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
                        ui.weak("← → cambian el snap; después de 1/192 viene el personalizado, si hay uno");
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

    fn side_panel(&mut self, ctx: &egui::Context) {
        if !self.show_side {
            return;
        }
        egui::SidePanel::left("side").resizable(true).default_width(310.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let Some(song) = self.song.as_ref() else {
                    ui.add_space(8.0);
                    ui.heading(crate::APP_NAME);
                    ui.label("Abre un archivo .ssc o .sm con Ctrl+O, desde Archivo → Recientes, o arrastrándolo a la ventana.");
                    return;
                };
                ui.heading(song.title());
                let sub = song.get_or("SUBTITLE");
                if !sub.is_empty() {
                    ui.label(sub);
                }
                let (mut new_offset, mut new_bpm): (Option<f64>, Option<f64>) = (None, None);
                egui::Grid::new("song").num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
                    ui.label("Artista");
                    ui.label(song.artist());
                    ui.end_row();
                    let credit = song.get_or("CREDIT");
                    if !credit.is_empty() {
                        ui.label("Crédito");
                        ui.label(credit);
                        ui.end_row();
                    }
                    ui.label("Audio");
                    ui.label(format!("{}  {}", song.get_or("MUSIC"), self.audio_status));
                    ui.end_row();
                    ui.label("Offset");
                    ui.horizontal_wrapped(|ui| {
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
                    ui.end_row();
                    let bpm0 = song.timing.bpms.first().map(|b| b.bpm).unwrap_or(120.0);
                    ui.label("BPM");
                    ui.horizontal_wrapped(|ui| {
                        let mut v = bpm0;
                        if ui
                            .add(egui::DragValue::new(&mut v).speed(0.05).range(0.001..=100000.0).fixed_decimals(3))
                            .on_hover_text("BPM inicial de la canción. También cambia en los charts que empezaban con el mismo BPM; los que usan otro (un gimmick) no se tocan.")
                            .changed()
                        {
                            new_bpm = Some(v);
                        }
                        let (lo, hi) = song.timing.bpm_range();
                        if (hi - lo).abs() >= 1e-3 {
                            ui.weak(format!("({:.3} – {:.3})", lo, hi));
                        }
                    });
                    ui.end_row();
                    ui.label("");
                    ui.horizontal_wrapped(|ui| {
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
                    ui.end_row();
                    ui.label("Formato");
                    ui.label(match song.format {
                        SimFormat::Ssc => format!("SSC {}", song.get_or("VERSION")),
                        SimFormat::Sm => "SM (se guardará como .ssc)".to_string(),
                    });
                    ui.end_row();
                });

                let mut open_song_props = false;
                let mut open_new = false;
                let mut step_chart: i32 = 0;
                let mut open_chart_props = false;
                let mut ask_delete = false;
                if ui.small_button("Editar propiedades (Shift+P)").clicked() {
                    open_song_props = true;
                }
                ui.separator();
                ui.horizontal(|ui| {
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
                for (i, c) in song.charts.iter().enumerate() {
                    let mut text = format!("{:<9} {}", c.short_name(), c.difficulty());
                    let desc = c.description();
                    if !desc.is_empty() {
                        text.push_str(&format!("  {}", desc));
                    }
                    if c.timing.is_some() {
                        text.push_str("  ⏱");
                    }
                    let resp = ui.selectable_label(i == self.chart_idx, RichText::new(text).monospace().color(style_color(c)));
                    let resp = resp.on_hover_text(format!(
                        "{}\n{}{}",
                        c.style.name,
                        c.display_name(),
                        if c.timing.is_some() { "\nTiene timing propio (split timing)" } else { "" }
                    ));
                    if resp.clicked() {
                        select = Some(i);
                    }
                }

                if let Some(c) = song.charts.get(self.chart_idx) {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.strong("Chart actual");
                        if ui.small_button("Propiedades").on_hover_text("Shift+C").clicked() {
                            open_chart_props = true;
                        }
                        if ui.small_button("Borrar").on_hover_text("Ctrl+Supr").clicked() {
                            ask_delete = true;
                        }
                    });
                    let counts = c.counts();
                    egui::Grid::new("chart").num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
                        ui.label("Tipo");
                        ui.label(format!("{} ({} col.)", c.steps_type(), c.num_cols));
                        ui.end_row();
                        ui.label("Nivel");
                        ui.label(format!("{} {}", c.difficulty(), c.meter()));
                        ui.end_row();
                        let credit = c.credit();
                        if !credit.is_empty() {
                            ui.label("Autor");
                            ui.label(credit);
                            ui.end_row();
                        }
                        if c.players > 1 {
                            ui.label("Jugadores");
                            ui.label(format!("{}{}", c.players, if c.separated { " (bloques &)" } else { "" }));
                            ui.end_row();
                        }
                        ui.label("Timing");
                        ui.label(if c.timing.is_some() { "propio del chart" } else { "de la canción" });
                        ui.end_row();
                        ui.label("Pasos");
                        ui.label(format!("{}  (saltos {})", counts.steps, counts.jumps));
                        ui.end_row();
                        ui.label("Holds / Rolls");
                        ui.label(format!("{} / {}", counts.holds, counts.rolls));
                        ui.end_row();
                        ui.label("Minas / Fakes");
                        ui.label(format!("{} / {}", counts.mines, counts.fakes));
                        ui.end_row();
                        if counts.other > 0 || counts.lifts > 0 {
                            ui.label("Lifts / Especiales");
                            ui.label(format!("{} / {}", counts.lifts, counts.other));
                            ui.end_row();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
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
                            Color32::from_rgb(240, 180, 80),
                            format!(
                                "Avisos al leer: {} colas sin hold, {} holds sin cola, {} notas superpuestas",
                                st.orphan_tails, st.unclosed_holds, st.collisions
                            ),
                        );
                    }
                    if c.players > 1 {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Notas nuevas para:");
                            for p in 1..=c.players {
                                let txt = RichText::new(format!("P{}", p)).color(noteskin::player_color(p)).strong();
                                if ui.selectable_label(self.current_player == p, txt).clicked() {
                                    self.current_player = p;
                                }
                            }
                        });
                        ui.small("Tecla / para cambiar de jugador.");
                    }
                }
                if let Some(i) = select {
                    self.select_chart(i);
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
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let sep = |ui: &mut egui::Ui| {
                    ui.separator();
                };
                let show = self.view.status;
                if let Some(c) = self.chart().filter(|_| show.chart) {
                    ui.label(RichText::new(c.display_name()).color(style_color(c)));
                    sep(ui);
                }
                if show.snap {
                    let q = self.snap();
                    ui.label(RichText::new(format!("Snap 1/{}", q)).color(noteskin::quant_color(q)));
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
                        ui.label(RichText::new(txt).color(Color32::from_gray(170)));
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
                        let color = |v: f64| if (v - 1.0).abs() < 1e-6 { Color32::from_gray(170) } else { Color32::from_rgb(110, 220, 240) };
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
                        ui.label(RichText::new(format!("Vol {:.0}% (silencio)", self.audio.volume() * 100.0)).color(Color32::from_rgb(240, 180, 80)));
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
                    ui.colored_label(Color32::from_rgb(130, 190, 255), txt);
                }
                if !self.tempo_sel.is_empty() {
                    sep(ui);
                    let txt = format!("{} seleccionado{}", Self::count_text(0, self.tempo_sel.len(), false), if self.tempo_sel.len() == 1 { "" } else { "s" });
                    ui.colored_label(Color32::from_rgb(130, 190, 255), txt).on_hover_text("Supr borra · Ctrl+C copia · Esc quita la selección");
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
                    ui.colored_label(Color32::from_rgb(240, 180, 80), "● sin guardar").on_hover_text(hint);
                }
                self.update_status_item(ui);
            });
        });
    }

    fn is_pinned(&self, id: &str) -> bool {
        self.pinned.contains(id)
    }

    fn set_pinned(&mut self, id: &str, pinned: bool) {
        if pinned {
            self.pinned.insert(id.to_string());
        } else {
            self.pinned.remove(id);
        }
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
    fn minimap_panel(&mut self, ctx: &egui::Context) {
        if !self.view.show_minimap || self.song.is_none() {
            return;
        }
        egui::SidePanel::right("minimap")
            .resizable(true)
            .default_width(110.0)
            .width_range(60.0..=280.0)
            .frame(egui::Frame::default().fill(Color32::from_rgb(14, 14, 18)).inner_margin(egui::Margin::same(2)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.view.minimap_density, false, RichText::new("Notas").small());
                    ui.selectable_value(&mut self.view.minimap_density, true, RichText::new("Densidad").small());
                });
                let rect = ui.available_rect_before_wrap();
                let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
                let time_axis = self.view.time_based;

                // Dibujo (sólo lecturas) y datos para la interacción.
                let info = {
                    let Some(song) = self.song.as_ref() else { return };
                    let Some(chart) = song.charts.get(self.chart_idx) else { return };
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
                        timing: song.chart_timing(self.chart_idx),
                        tempo_marks: self.view.minimap_tempo,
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
    }

    fn central(&mut self, ctx: &egui::Context) {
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

            let Some(song) = self.song.as_ref() else {
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Arrastra un .ssc aquí o pulsa Ctrl+O", egui::FontId::proportional(20.0), Color32::from_gray(140));
                return;
            };
            let Some(chart) = song.charts.get(self.chart_idx) else {
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Esta canción no tiene charts: «+ Nuevo» en el panel izquierdo (Shift+N)", egui::FontId::proportional(20.0), Color32::from_gray(140));
                return;
            };
            let input = FieldInput {
                chart,
                timing: song.chart_timing(self.chart_idx),
                table: &self.table,
                cursor_time: self.cursor_time,
                cursor_beat: self.cursor_beat,
                snap: self.snap(),
                snap_icons: self.snap_icons.as_ref(),
                view: &self.view,
                skin: self.skin.as_ref(),
                waveform: self.waveform.as_deref(),
                playing: self.audio.is_playing(),
                scroll: Some(self.scroll_map.clone()),
                selection: self.selection.as_ref(),
                ext: self.ext_skin.as_deref(),
                player_skins: &self.player_skins,
                tempo_sel: &self.tempo_sel,
                hover: response.hover_pos(),
            };
            let layout = notefield::draw(&painter, rect, &input);
            self.handle_field_mouse(ui, &response, &layout);
            self.layout = Some(layout);

            // Mensajes temporales.
            let now = Instant::now();
            self.messages.retain(|(t, _)| now.duration_since(*t).as_secs_f32() < 4.0);
            let mut y = rect.top() + 8.0;
            for (_, m) in &self.messages {
                painter.text(egui::pos2(rect.right() - 10.0, y), egui::Align2::RIGHT_TOP, m, egui::FontId::proportional(14.0), Color32::from_rgb(230, 230, 160));
                y += 18.0;
            }
            if !self.messages.is_empty() {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        });
    }

    fn shortcuts_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_shortcuts;
        let pin = self.is_pinned("Atajos de teclado");
        let win = egui::Window::new("Atajos de teclado").movable(!pin).open(&mut open).resizable(false).show(ctx, |ui| {
            egui::Grid::new("keys").num_columns(2).striped(true).show(ui, |ui| {
                for (k, d) in [
                    ("Ctrl+O / Ctrl+S / Ctrl+Shift+S", "Abrir / Guardar / Guardar como"),
                    ("Espacio", "Reproducir / pausa"),
                    ("↑ ↓ / rueda del mouse", "Mover el cursor según el snap"),
                    ("← →", "Cambiar snap (… 1/16, 1/20, 1/24 …; tras 1/192, el personalizado de Vista → Snap)"),
                    ("Re Pág / Av Pág", "Compás anterior / siguiente"),
                    ("Shift+Re Pág / Shift+Av Pág", "Beat anterior / siguiente"),
                    ("Inicio / Fin", "Inicio / final del chart"),
                    ("Ctrl+↑ / Ctrl+↓", "Inicio / final del stream (notas a la misma distancia)"),
                    ("F5 / F6", "Chart anterior / siguiente"),
                    ("+ / − , Ctrl+rueda", "Zoom"),
                    ("Ctrl + / Ctrl −, Ctrl+Alt+rueda", "Tamaño de las notas"),
                    ("1..9, 0", "Poner/quitar nota en la columna (mantener + mover el cursor = hold, hacia abajo o hacia arriba; con la música sonando, al instante)"),
                    ("Shift+1..0", "Igual, pero mantener + mover crea un roll"),
                    ("Alt+1..0", "Poner/quitar mina"),
                    ("Shift+J", "Avanzar el cursor un snap al poner una nota (activar / desactivar)"),
                    ("/", "Co-op: jugador de las notas nuevas o, con selección, pasarla al siguiente"),
                    ("Ctrl+Z / Ctrl+Y", "Deshacer / rehacer"),
                    ("Tab", "Empezar / cerrar una región en el cursor"),
                    ("Arrastrar con el mouse", "Selección rectangular (notas y cajas de tempo); con Shift suma cajas"),
                    ("Click del medio (rueda)", "Llevar el cursor ahí"),
                    ("Click", "Quitar la selección (no mueve el cursor)"),
                    ("Shift+click", "Seleccionar desde el cursor hasta ahí"),
                    ("Click en una caja de tempo", "Seleccionarla y editarla (valor, beat, borrar)"),
                    ("Shift+click en una caja", "Sumarla o quitarla de la selección"),
                    ("Ctrl+A / Esc", "Seleccionar todo / quitar selección"),
                    ("Ctrl+Shift+A", "Seleccionar todo, también los cambios de tempo"),
                    ("Shift+Inicio / Shift+Fin", "Seleccionar antes / después del cursor"),
                    ("Ctrl+Inicio / Ctrl+Fin", "Ir al inicio / final de la selección"),
                    ("Ctrl+C / Ctrl+X / Ctrl+V", "Copiar / cortar / pegar en el cursor (notas y cajas de tempo)"),
                    ("Supr", "Borrar la selección (notas y cajas de tempo)"),
                    ("Y / T / G", "Espejo horizontal / vertical / completo"),
                    ("º (tecla bajo Esc)", "Holds ↔ rolls en la selección"),
                    ("Shift+T (o Shift+S)", "Editor de tempo y sincronía"),
                    ("Ctrl+B", "Cambio de BPM límite (en el cursor o encerrando la selección)"),
                    ("Shift+P / Shift+C", "Propiedades de la canción / del chart"),
                    ("Shift+N / Ctrl+Supr", "Nuevo chart / borrar chart"),
                    ("F3 / F4", "Tick de beat / tick de notas"),
                    ("Shift+↑ / Shift+↓", "Volumen (quita el silencio)"),
                    ("M", "Silenciar la música (los ticks siguen sonando)"),
                    ("Shift+← / Shift+→", "Velocidad de reproducción"),
                    ("Shift+V", "Vista por tiempo / por filas"),
                    ("Shift+G", "Vista de juego: #SCROLLS y #SPEEDS como en XSanity"),
                    ("Shift+R", "Reverse scroll"),
                    ("Click / arrastrar en el minimapa", "Ir a esa parte del chart (rueda: de compás en compás)"),
                    ("Ctrl+rueda en el minimapa", "Zoom del minimapa"),
                    ("Shift+M", "Mostrar / ocultar el minimapa"),
                    ("F1", "Esta ventana"),
                    ("F2", "Registro de mensajes de la sesión"),
                ] {
                    ui.monospace(k);
                    ui.label(d);
                    ui.end_row();
                }
            });
        });
        let pin = window_pin(ctx, win.as_ref().map(|r| &r.response), "Atajos de teclado", pin);
        self.set_pinned("Atajos de teclado", pin);
        self.show_shortcuts = open;
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.confirm.clone() else { return };
        egui::Window::new("Cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Hay cambios sin guardar. ¿Qué quieres hacer?");
                ui.horizontal(|ui| {
                    if ui.button("Guardar").clicked() {
                        self.save(false);
                        self.confirm = None;
                        if !self.dirty {
                            self.pending = Some(p.clone());
                        }
                    }
                    if ui.button("Descartar").clicked() {
                        self.dirty = false;
                        self.confirm = None;
                        self.pending = Some(p.clone());
                    }
                    if ui.button("Cancelar").clicked() {
                        self.confirm = None;
                    }
                });
            });
    }
}

impl App {
    /// Un cuadro de la app: entrada, reproducción, paneles y ventanas.
    fn frame(&mut self, ctx: &egui::Context) {
        self.poll_loaders(ctx);
        if std::mem::take(&mut self.simulate_crash) {
            panic!("error simulado con --simular-error");
        }

        // Archivos arrastrados a la ventana.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.into_iter().find(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ssc" | "sm" | "ogg" | "mp3" | "wav" | "flac"))
                .unwrap_or(false)
        }) {
            self.request(Pending::Open(p));
        }

        // Cierre con cambios sin guardar.
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Pending::Quit);
        }

        if self.confirm.is_none() {
            self.handle_input(ctx);
        }
        self.run_pending(ctx);
        self.autosave_tick(ctx);

        // Reproducción: el cursor sigue al audio.
        if self.audio.is_playing() {
            // Se detiene al final del preview o en la fila final, el mismo tope que tiene el
            // cursor: al terminar, no se puede bajar más.
            let end_time = self.table.time_at_row(self.end_row());
            let stop_at = self.preview_stop.unwrap_or(end_time).min(end_time);
            let t = self.audio.time();
            self.set_cursor_time(t.min(stop_at));
            // Un hold que se empezó con la música en pausa sigue creciendo.
            self.apply_placing();
            if t > stop_at {
                self.audio.stop();
                self.preview_stop = None;
            }
            ctx.request_repaint();
        }

        // Título de la ventana.
        let title = match &self.song {
            Some(s) => format!("{} — {}{}", crate::APP_NAME, s.title(), if self.dirty { " *" } else { "" }),
            None => crate::APP_NAME.to_string(),
        };
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        self.menu_bar(ctx);
        self.status_bar(ctx);
        self.side_panel(ctx);
        self.minimap_panel(ctx);
        self.central(ctx);
        self.tempo_box_editor(ctx);
        self.tempo_window(ctx);
        self.song_props_window(ctx);
        self.chart_props_window(ctx);
        self.new_chart_window(ctx);
        self.delete_chart_window(ctx);
        self.import_skins_window(ctx);
        self.shortcuts_window(ctx);
        self.log_window(ctx);
        self.about_window(ctx);
        self.update_window(ctx);
        self.recovery_window(ctx);
        self.confirm_window(ctx);
        self.meta_end_frame(ctx);
    }

    /// Después de un error en un cuadro: guarda la copia de los cambios sin guardar (aunque
    /// el autoguardado esté desactivado) y prepara el aviso.
    fn after_crash(&mut self) {
        let message = crash::take_last().unwrap_or_else(|| "error desconocido".to_string());
        self.audio.stop();
        self.stop_placing();
        self.drag_start = None;
        let unsaved = self.dirty && self.song.is_some();
        let saved = unsaved && self.autosave_now();
        let (count, was_saved) = self.crash.as_ref().map(|c| (c.count + 1, c.saved)).unwrap_or((1, false));
        self.crash = Some(CrashInfo { message, unsaved, saved: saved || was_saved, count });
    }

    /// Aviso de error inesperado: cerrar (la copia queda para recuperarla) o seguir.
    fn crash_window(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.crash else { return };
        let (mut close, mut keep) = (false, false);
        egui::Window::new("Error inesperado")
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(560.0);
                ui.label("Step Charter encontró un error y puede que no siga funcionando bien.");
                ui.add_space(4.0);
                match (c.unsaved, c.saved) {
                    (true, true) => {
                        ui.label("Se guardó una copia de tus cambios sin guardar: al volver a abrir Step Charter podrás recuperarlos.");
                    }
                    (true, false) => {
                        ui.colored_label(Color32::from_rgb(240, 110, 90), "No se pudo guardar una copia de tus cambios sin guardar.");
                    }
                    _ => {
                        ui.label("No había cambios sin guardar.");
                    }
                }
                ui.add_space(4.0);
                ui.label(RichText::new(&c.message).monospace().small());
                if c.count > 1 {
                    ui.small(format!("Volvió a fallar {} veces.", c.count - 1));
                }
                if let Some(p) = crash::log_path() {
                    ui.small(format!("El detalle quedó en {}", p.display()));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Cerrar Step Charter").clicked() {
                        close = true;
                    }
                    if ui.button("Seguir de todos modos").on_hover_text("Puede volver a fallar: si sigues, guarda tu trabajo cuanto antes").clicked() {
                        keep = true;
                    }
                    if let Some(dir) = crash::log_path().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                        if ui.button("Abrir la carpeta del registro").clicked() {
                            open_folder(&dir);
                        }
                    }
                });
            });
        if close {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if keep {
            self.crash = None;
        }
    }
}

/// Pin en la barra de título de una ventana, a la izquierda de la ✕, como en los diálogos de
/// ArrowVortex: una ventana fijada no se puede mover. Devuelve el estado nuevo del pin.
fn window_pin(ctx: &egui::Context, win: Option<&egui::Response>, id: &str, pinned: bool) -> bool {
    let Some(win) = win else { return pinned };
    let style = ctx.style();
    // La misma cuenta que hace egui para su barra de título y su botón de cerrar.
    let h = ctx.fonts(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style))).max(style.spacing.interact_size.y);
    let margin = egui::Frame::window(&style).inner_margin;
    let rect = win.rect;
    let center = egui::pos2(rect.right() - margin.rightf() - h * 1.5 - style.spacing.item_spacing.x, rect.top() + margin.topf() + h / 2.0);
    let mut new = pinned;
    egui::Area::new(egui::Id::new(("window_pin", id))).order(egui::Order::Foreground).fixed_pos(center - egui::vec2(h, h) / 2.0).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::click());
        let color = if pinned {
            Color32::from_rgb(240, 180, 80)
        } else if resp.hovered() {
            ui.visuals().strong_text_color()
        } else {
            Color32::from_gray(110)
        };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "📌", egui::FontId::proportional(h * 0.7), color);
        let tip = if pinned { "Fijada: no se puede mover (clic para soltarla)" } else { "Fijar la ventana en su lugar" };
        if resp.on_hover_text(tip).clicked() {
            new = !pinned;
        }
    });
    new
}

/// Abre una carpeta en el explorador de archivos.
fn open_folder(dir: &Path) {
    #[cfg(windows)]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(dir).spawn();
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Un error en el cuadro no cierra la app sin más: se guarda la copia y se avisa.
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame(ctx))).is_ok();
        if !ok {
            self.after_crash();
        }
        self.crash_window(ctx);
    }

    /// Tab se intercepta antes de que egui lo use para mover el foco entre widgets
    /// (eso dejaría los atajos sin efecto).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if text_input_active(ctx) {
            return;
        }
        let mut presses = 0;
        let mut down = self.tab_down;
        raw.events.retain(|e| match e {
            Event::Key { key: Key::Tab, pressed, .. } => {
                if *pressed {
                    if !down {
                        presses += 1;
                    }
                    down = true;
                } else {
                    down = false;
                }
                false
            }
            _ => true,
        });
        self.tab_down = down;
        self.tab_presses += presses;
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "view", &self.view);
        eframe::set_value(storage, "recent", &self.recent);
        eframe::set_value(storage, "snap_div", &self.snap());
        eframe::set_value(storage, "snap_custom", &self.custom_snap);
        eframe::set_value(storage, "volume", &self.audio.volume());
        eframe::set_value(storage, "jump_next", &self.jump_next);
        eframe::set_value(storage, "tick_offset_ms", &self.audio.tick_offset_ms());
        eframe::set_value(storage, "undo_jump", &self.undo_jump);
        eframe::set_value(storage, "autosave_min", &self.autosave_min);
        eframe::set_value(storage, "update_check", &self.update_check);
        eframe::set_value(storage, "tempo_box_editor", &self.tempo_box_auto);
        let mut pinned: Vec<&String> = self.pinned.iter().collect();
        pinned.sort();
        eframe::set_value(storage, "pinned_windows", &pinned);
    }

    /// Cierre normal (después de guardar o descartar los cambios): se borra la copia
    /// automática. Si la app se cae, esto no se llama y la copia queda para recuperarla.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.autosave.take() {
            // Después de un error se cierra sin borrar la copia, para recuperarla al abrir.
            if self.crash.is_none() {
                s.finish();
            }
        }
        // Reiniciar después de actualizar: los ajustes ya se guardaron.
        if self.restart_on_exit {
            self.spawn_restarted();
        }
    }
}

/// Teclas de columna apretadas. Con *jump to next note* el cursor avanza cuando se suelta la
/// última, así un salto (dos teclas) avanza una sola vez.
#[derive(Default)]
struct HeldKeys(HashSet<usize>);

impl HeldKeys {
    fn press(&mut self, col: usize) {
        self.0.insert(col);
    }

    /// Suelta una tecla; `true` si estaba apretada y era la última.
    fn release(&mut self, col: usize) -> bool {
        self.0.remove(&col) && self.0.is_empty()
    }

    fn clear(&mut self) {
        self.0.clear();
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
