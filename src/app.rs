//! Aplicación principal: estado del editor, chart y cursor, deshacer y el cuadro de cada frame.
//!
//! El resto está en los submódulos: `files` (abrir, guardar, autoguardado), `input` (teclado
//! y mouse), `menus`, `panels` (panel izquierdo, barra de estado, minimapa y notefield),
//! `selection` (selección, portapapeles y transformaciones), `tempo` (edición de tempo),
//! `noteskins`, `dialogs` (canción y charts), `info` (atajos, registro y *Acerca de*),
//! `updates` (y `markdown`, para sus notas), `skins_import`, `appearance` (tamaño de la
//! interfaz) y `theme` (tema y paleta).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, Event, Key, RichText};

use crate::audio::{AudioData, AudioPlayer};
use crate::autosave;
use crate::waveform::Waveform;
use crate::crash;
use crate::edit::{self, Clip, SegKind, SegRef, Selection, TempoClip};
use crate::notefield::{Layout, UiTheme, ViewSettings};
use crate::noteskin::{self, ExternalSkin, Noteskin};
use crate::simfile::notes::{Note, NoteKind};
use crate::simfile::style::PlayerMode;
use crate::simfile::timing::{self, beat_to_row, row_to_beat, ScrollMap, TimingData, TimingTable, ROWS_PER_BEAT, ROWS_PER_MEASURE};
use crate::simfile::{self, Chart, Song, Tag};
use crate::snap;

mod appearance;
mod chart_stats;
mod detect;
mod dialogs;
mod files;
mod info;
mod input;
mod labels;
mod looping;
mod markdown;
mod menus;
mod noteskins;
mod panels;
mod selection;
mod skins_import;
mod tempo;
mod theme;
mod ucs;
mod updates;
mod visual_sync;
mod waveform_ui;

use input::{DragSel, HeldKeys};

/// Snaps de ← →, de más grueso a más fino. 1/20 no está en ArrowVortex (allí sería un snap
/// personalizado), pero se usa en pump.
const SNAPS: [i32; 11] = [4, 8, 12, 16, 20, 24, 32, 48, 64, 96, 192];
/// Tabla de la 0.3.0: allí se guardaba el índice del snap y no sus divisiones.
const SNAPS_0_3: [i32; 10] = [4, 8, 12, 16, 24, 32, 48, 64, 96, 192];
/// `snap_idx` sin snap (el *None* de ArrowVortex), el primero de ← →: el cursor y las notas van
/// fila por fila y la rueda mueve el cursor libre. Los demás son el índice en `SNAPS` + 1.
const NO_SNAP: usize = 0;
/// Snap al empezar y al restablecerlo: 1/16.
const DEFAULT_SNAP: usize = 4;
const DEFAULT_DIV: i32 = 16;
const _: () = assert!(SNAPS[DEFAULT_SNAP - 1] == DEFAULT_DIV);
/// `snap_idx` del snap personalizado (va después de 1/192, como en ArrowVortex).
const CUSTOM_SNAP: usize = SNAPS.len() + 1;
const MAX_RECENT: usize = 12;
/// Intervalos de *Archivo → Autoguardado*, en minutos (0 = desactivado).
const AUTOSAVE_CHOICES: [u32; 5] = [1, 2, 5, 10, 0];
const AUTOSAVE_DEFAULT_MIN: u32 = 2;

enum Loaded {
    Audio(u64, Result<(Arc<AudioData>, Arc<Waveform>), String>),
    Background(u64, Result<egui::ColorImage, String>),
    /// Waveform filtrado (ver `waveform_ui`), con el filtro con que se calculó.
    Filtered(u64, (crate::waveform::FilterKind, f32), Arc<Waveform>),
    /// Resultado de buscar actualizaciones (ver `updates`).
    UpdateChecked(Result<crate::update::Release, String>),
    /// Resultado de descargar e instalar una actualización.
    UpdateInstalled(Result<(), String>),
    /// BPM detectados (ver `detect`), o `None` si se canceló.
    Tempo(u64, Option<Vec<crate::tempo_detect::TempoResult>>),
}

#[derive(Clone)]
enum Pending {
    Open(PathBuf),
    OpenDialog,
    NewFromAudio,
    /// Elegir un `.ucs` y agregarlo como chart de la canción abierta.
    ImportUcs,
    /// Elegir un `.ucs` (una muestra `CS###.ucs`) y abrirlo como canción nueva.
    OpenUcs,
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
    /// `--dialog cancion|chart|nuevo|importar|acerca|registro|atajos|tema|waveform|actualizar|ucs`: abre ese diálogo al iniciar.
    pub dialog: Option<String>,
    /// `--player N`: en un chart co-op, ver sólo al jugador N (y ponerle las notas nuevas).
    pub player: Option<u8>,
    /// `--snap N`: snap de N divisiones por compás (16 = 1/16, 20 = personalizado de 20avos,
    /// 0 = sin snap).
    pub snap: Option<i32>,
    /// `--simular-error`: falla a propósito en el primer cuadro, para probar el aviso de errores.
    pub simulate_crash: bool,
    /// `--bucle`: repite en bucle la región de `--select` (o el compás del cursor), como L.
    pub loop_region: bool,
    /// `--sincronia`: abre en modo sincronía (sin chart, con el timing de la canción).
    pub sync_mode: bool,
    /// `--interfaz N`: tamaño de la interfaz en porcentaje (100 a 150).
    pub ui_percent: Option<f32>,
    /// `--tema oscuro|claro|windows|personalizado|pizarra|bosque|grafito|indigo|papel|arena`:
    /// abre con ese tema.
    pub theme: Option<UiTheme>,
    /// `--waveform stepcharter|vortex|ddream`: muestra el waveform con ese preset.
    pub waveform: Option<crate::waveform::Preset>,
    /// `--filtro altos|bajos[:intensidad]`: activa el filtro de frecuencias del waveform.
    pub filter: Option<(crate::waveform::FilterKind, Option<f32>)>,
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
                "--bucle" | "--loop" => o.loop_region = true,
                "--sincronia" | "--sincronía" | "--sync" => o.sync_mode = true,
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
                "--player" => {
                    o.player = next.and_then(|v| v.parse().ok());
                    i += 1;
                }
                "--snap" => {
                    o.snap = next.and_then(|v| v.parse().ok());
                    i += 1;
                }
                "--interfaz" => {
                    o.ui_percent = next.and_then(|v| v.trim_end_matches('%').parse().ok());
                    i += 1;
                }
                "--tema" => {
                    o.theme = match next.map(|v| v.to_lowercase()).as_deref() {
                        Some("oscuro") | Some("dark") => Some(UiTheme::Dark),
                        Some("claro") | Some("light") => Some(UiTheme::Light),
                        Some("windows") | Some("sistema") | Some("system") => Some(UiTheme::System),
                        Some("personalizado") | Some("custom") => Some(UiTheme::Custom),
                        Some("pizarra") => Some(UiTheme::Slate),
                        Some("bosque") => Some(UiTheme::Forest),
                        Some("grafito") | Some("ambar") | Some("ámbar") => Some(UiTheme::Amber),
                        Some("indigo") | Some("índigo") => Some(UiTheme::Indigo),
                        Some("papel") => Some(UiTheme::Paper),
                        Some("arena") => Some(UiTheme::Sand),
                        _ => None,
                    };
                    i += 1;
                }
                "--waveform" => {
                    use crate::waveform::Preset;
                    o.waveform = match next.map(|v| v.to_lowercase()).as_deref() {
                        Some("stepcharter") | Some("step") => Some(Preset::StepCharter),
                        Some("vortex") => Some(Preset::Vortex),
                        Some("ddream") => Some(Preset::DDReam),
                        _ => None,
                    };
                    i += 1;
                }
                "--filtro" | "--filter" => {
                    use crate::waveform::FilterKind;
                    o.filter = next.and_then(|v| {
                        let (kind, strength) = v.split_once(':').map_or((v.as_str(), None), |(k, s)| (k, s.parse().ok()));
                        let kind = match kind.to_lowercase().as_str() {
                            "altos" | "high" => FilterKind::HighPass,
                            "bajos" | "low" => FilterKind::LowPass,
                            _ => return None,
                        };
                        Some((kind, strength))
                    });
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
    /// `NO_SNAP`, índice en `SNAPS` + 1, o `CUSTOM_SNAP` para el personalizado.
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
    /// Jugador que se ve en un chart co-op (0 = todos); los demás se ven atenuados. Mientras
    /// se ve uno, las notas nuevas van a ese jugador.
    view_player: u8,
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
    /// Región que se repite en bucle (filas de inicio y fin), ver `looping`.
    loop_rows: Option<(i32, i32)>,
    /// Bucle que tiene el audio, en segundos (para mandarlo sólo cuando cambia).
    applied_loop: Option<(f64, f64)>,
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
    /// Ventana *UCS de Andamiro* (ver `ucs`).
    show_ucs: bool,
    about_icon: Option<egui::TextureHandle>,
    /// Actualizador (ver `updates`).
    update_state: updates::UpdateState,
    /// La búsqueda en curso se pidió desde el menú.
    update_manual: bool,
    /// Buscar actualizaciones al abrir (se guarda).
    update_check: bool,
    show_update: bool,
    /// Última versión nueva que se mostró en la ventana *Actualizaciones* (se guarda): al abrir,
    /// la ventana se abre sola una vez por versión.
    update_seen: Option<crate::update::Version>,
    /// Abrir la ventana *Actualizaciones* apenas no haya otro aviso (la recuperación) abierto.
    update_auto_open: bool,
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
    /// Ancla de la edición de tempo y del visual sync (*Tempo → Ancla…*, ver `visual_sync`).
    tempo_anchor: visual_sync::Anchor,
    sync_anchor: visual_sync::Anchor,
    /// Stream breakdown con todo (también los descansos) en *Propiedades del chart* (se guarda).
    breakdown_all: bool,
    /// Visual sync en curso (mientras se mantiene B).
    visual_sync: Option<visual_sync::VisualSync>,
    /// El editor de tempo quedó en esta fila (la del mouse, con Ctrl+Alt+Q…P); `None` = sigue
    /// al cursor.
    tempo_row_pin: Option<i32>,
    /// Tipo que el editor de tempo deja listo para escribir (una vez).
    tempo_focus: Option<SegKind>,
    /// Tamaño de la interfaz aplicado a egui (se vuelve a aplicar cuando `view.ui_scale` cambia).
    applied_ui_scale: f32,
    /// Tema aplicado a egui (se vuelve a aplicar cuando cambia el tema o sus colores).
    applied_theme: Option<theme::ThemeKey>,
    /// Ventana *Colores del tema* (tema personalizado).
    show_theme_colors: bool,
    /// Ventana *Vista → Ajustes del waveform*.
    show_waveform_settings: bool,
    /// Ventana *Tempo → Lista de labels* y la unidad de sus tiempos (ver `labels`).
    show_labels: bool,
    labels_unit: labels::LabelUnit,
    /// Se está escribiendo el label del cursor (un solo paso de deshacer por edición).
    label_edit_active: bool,
    /// Ventana *Tempo → Detectar BPM y offset* y su detección (ver `detect`).
    show_detect: bool,
    detection: Option<detect::Detection>,
    /// `--dialog detectar`: empezar a detectar en cuanto cargue la música.
    detect_autostart: bool,
    /// Modo sincronía (*Tempo → Modo sincronía*, el *Sync mode* de ArrowVortex): sin chart
    /// abierto, con el timing de la canción. Una canción sin charts también se ve así (ver
    /// `in_sync_mode`).
    sync_mode: bool,
    /// Chart vacío para dibujar el notefield y el minimapa en modo sincronía (con el estilo del
    /// chart que se cerró).
    sync_chart: Option<Chart>,
    /// Waveform filtrado y el filtro con que se calculó (ver `waveform_ui`).
    filtered: Option<((crate::waveform::FilterKind, f32), Arc<Waveform>)>,
    /// Filtro que se está calculando en segundo plano (con la generación de la carga).
    filter_job: Option<(u64, (crate::waveform::FilterKind, f32))>,
    /// Ancho mínimo del panel izquierdo: el de su fila de botones más ancha (ver `panels`).
    side_min_w: f32,
    /// Ancho mínimo del panel del minimapa: el del minimapa completo (ver `panels`).
    minimap_min_w: f32,
    /// Los paneles izquierdo y del minimapa van pegados a su ancho mínimo (así abren, para dejarle
    /// al notefield todo el espacio) hasta que el usuario los ensancha; al volver a angostarlos
    /// hasta el mínimo se pegan de nuevo (ver `panels::stuck_to_min`).
    side_stick: bool,
    minimap_stick: bool,
    /// Ancho de las pestañas *Notas / Densidad* (del cuadro anterior), para centrarlas.
    minimap_tabs_w: f32,
    /// Ancho del panel del minimapa en el cuadro anterior (0 si no se ve), para el máximo del
    /// panel izquierdo (ver `panels::side_max_width`).
    minimap_w: f32,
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

/// Color del tipo de chart en el panel izquierdo y en las propiedades del chart.
fn style_color(chart: &Chart, pal: &theme::Palette) -> Color32 {
    if chart.players > 1 || chart.style.mode != PlayerMode::Single {
        return pal.multi;
    }
    match chart.style.short {
        "S" => pal.single,
        "D" => pal.double,
        "HD" => pal.half_double,
        _ => pal.other_style,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: StartOptions) -> Self {
        setup_fonts(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);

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
        if let Some(p) = start.ui_percent {
            view.ui_scale = p / 100.0;
        }
        view.ui_scale = appearance::clamp_ui_scale(view.ui_scale);
        if let Some(t) = start.theme {
            view.theme = t;
        }
        if let Some(p) = start.waveform {
            view.show_waveform = true;
            view.waveform.apply_preset(p);
        }
        if let Some((kind, strength)) = start.filter {
            view.waveform.filter_on = true;
            view.waveform.filter_kind = kind;
            if let Some(s) = strength {
                view.waveform.filter_strength = s.clamp(0.0, 1.0);
            }
        }
        let autosave_min = cc.storage.and_then(|st| eframe::get_value::<u32>(st, "autosave_min")).unwrap_or(AUTOSAVE_DEFAULT_MIN);
        let update_check = cc.storage.and_then(|st| eframe::get_value::<bool>(st, "update_check")).unwrap_or(true);
        let update_seen = cc.storage.and_then(|st| eframe::get_value::<crate::update::Version>(st, "update_seen"));
        let tempo_box_auto = cc.storage.and_then(|st| eframe::get_value::<bool>(st, "tempo_box_editor")).unwrap_or(true);
        let tempo_anchor = cc.storage.and_then(|st| eframe::get_value::<visual_sync::Anchor>(st, "tempo_anchor")).unwrap_or(visual_sync::Anchor::Receptors);
        // Como en ArrowVortex, el visual sync toma la línea del mouse.
        let sync_anchor = cc.storage.and_then(|st| eframe::get_value::<visual_sync::Anchor>(st, "sync_anchor")).unwrap_or(visual_sync::Anchor::Mouse);
        let breakdown_all = cc.storage.and_then(|st| eframe::get_value::<bool>(st, "breakdown_all")).unwrap_or(false);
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
            custom_snap_edit: custom_snap.unwrap_or(DEFAULT_DIV),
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
            view_player: 0,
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
            loop_rows: None,
            applied_loop: None,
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
            show_ucs: false,
            about_icon: None,
            update_state: updates::UpdateState::Idle,
            update_manual: false,
            update_check,
            show_update: false,
            update_seen,
            update_auto_open: false,
            update_progress: Arc::new(AtomicU64::new(0)),
            exe_path,
            restart_on_exit: false,
            tempo_box_auto,
            tempo_anchor,
            sync_anchor,
            breakdown_all,
            visual_sync: None,
            tempo_row_pin: None,
            tempo_focus: None,
            pinned,
            applied_ui_scale: 0.0,
            applied_theme: None,
            show_theme_colors: false,
            show_waveform_settings: false,
            show_labels: false,
            labels_unit: labels::LabelUnit::Time,
            label_edit_active: false,
            show_detect: false,
            detection: None,
            detect_autostart: false,
            sync_mode: false,
            sync_chart: None,
            filtered: None,
            filter_job: None,
            side_min_w: panels::SIDE_MIN_W,
            minimap_min_w: panels::MINIMAP_MIN_W,
            side_stick: true,
            minimap_stick: true,
            minimap_tabs_w: 0.0,
            minimap_w: 0.0,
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
            if let Some(p) = start.player {
                app.set_view_player(p);
            }
            // Antes del cursor y la selección: entrar en modo sincronía borra la selección.
            if start.sync_mode {
                app.set_sync_mode(true);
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
            if start.loop_region {
                app.toggle_loop();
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
            Some("ucs") => app.show_ucs = true,
            Some("registro") | Some("log") => app.show_log = true,
            Some("atajos") | Some("shortcuts") => app.show_shortcuts = true,
            Some("tema") | Some("theme") => app.show_theme_colors = true,
            Some("waveform") => app.show_waveform_settings = true,
            Some("labels") => app.show_labels = true,
            Some("detectar") | Some("detect") => {
                app.show_detect = true;
                app.detect_autostart = true;
            }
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
            if div > 0 {
                app.custom_snap_edit = div;
            }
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
    // Chart / timing / cursor
    // ------------------------------------------------------------------

    /// El chart abierto; ninguno en modo sincronía.
    fn chart(&self) -> Option<&Chart> {
        if self.sync_mode {
            return None;
        }
        self.song.as_ref().and_then(|s| s.charts.get(self.chart_idx))
    }

    /// El timing que se ve y se edita: el del chart abierto o, en modo sincronía (o sin charts),
    /// el de la canción.
    fn timing(&self) -> Option<&TimingData> {
        let song = self.song.as_ref()?;
        Some(if self.in_sync_mode() { &song.timing } else { song.chart_timing(self.chart_idx) })
    }

    /// Modo sincronía: pedido (*Tempo → Modo sincronía*) o porque la canción no tiene charts.
    fn in_sync_mode(&self) -> bool {
        self.song.as_ref().is_some_and(|s| self.sync_mode || s.charts.is_empty())
    }

    /// Entra o sale del modo sincronía. El cursor queda en el mismo beat.
    fn set_sync_mode(&mut self, on: bool) {
        let has_charts = self.song.as_ref().is_some_and(|s| !s.charts.is_empty());
        if self.song.is_none() || self.sync_mode == on || (!on && !has_charts) {
            return;
        }
        let beat = self.cursor_beat;
        self.sync_mode = on;
        self.stop_placing();
        self.held_keys.clear();
        self.clear_selection();
        self.refresh_player_skins();
        self.rebuild_timing();
        self.set_cursor_beat(beat);
        if self.audio.is_playing() {
            self.audio.play(self.cursor_time);
        }
        if on {
            self.msg("Modo sincronía: sin chart, con el waveform y el tempo de la canción");
        } else if let Some(c) = self.chart() {
            let name = c.display_name();
            self.msg(format!("Volviste a {}", name));
        }
    }

    /// Prepara el chart vacío que se dibuja en modo sincronía (con el estilo del último chart,
    /// o pump single si la canción no tiene).
    fn ensure_sync_chart(&mut self) {
        if !self.in_sync_mode() {
            self.sync_chart = None;
            return;
        }
        let style = self.song.as_ref().and_then(|s| s.charts.get(self.chart_idx).or(s.charts.first())).map(|c| c.style);
        let style = style.or_else(|| crate::simfile::style::find("pump-single").copied());
        let Some(style) = style else { return };
        if self.sync_chart.as_ref().is_none_or(|c| c.style.id != style.id) {
            self.sync_chart = Some(Chart::new(style));
        }
    }

    /// El chart que se dibuja: el abierto o, en modo sincronía, uno vacío.
    fn display_chart(&self) -> Option<&Chart> {
        self.chart().or(self.sync_chart.as_ref().filter(|_| self.in_sync_mode()))
    }

    fn select_chart(&mut self, idx: usize) {
        let Some(song) = self.song.as_ref() else { return };
        if song.charts.is_empty() {
            return;
        }
        let idx = idx.min(song.charts.len() - 1);
        if idx == self.chart_idx && !self.sync_mode {
            return;
        }
        let beat = self.cursor_beat;
        self.chart_idx = idx;
        // Elegir un chart sale del modo sincronía.
        self.sync_mode = false;
        self.stop_placing();
        self.held_keys.clear();
        self.clear_selection();
        self.refresh_player_skins();
        self.clamp_players();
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
        self.sync_mode = false;
        self.stop_placing();
        self.held_keys.clear();
        self.clear_selection();
        self.clamp_players();
        self.refresh_player_skins();
        self.rebuild_timing();
        self.set_cursor_beat(beat);
    }

    /// El jugador de las notas nuevas y el que se ve no pasan de los que tiene el chart.
    fn clamp_players(&mut self) {
        let max_p = self.chart().map(|c| c.players).unwrap_or(1).max(1);
        self.current_player = self.current_player.clamp(1, max_p);
        if self.view_player > max_p || max_p <= 1 {
            self.view_player = 0;
        }
    }

    /// Ver sólo al jugador `p` (0 = todos). Al ver uno, las notas nuevas van a ese jugador.
    fn set_view_player(&mut self, p: u8) {
        let max_p = self.chart().map(|c| c.players).unwrap_or(1).max(1);
        self.view_player = if max_p > 1 && p <= max_p { p } else { 0 };
        if self.view_player > 0 {
            self.current_player = self.view_player;
        }
    }

    /// Choques entre jugadores del chart actual (ver `edit::player_collisions`); vacío si no
    /// es co-op.
    fn collisions(&self) -> Vec<(i32, u8)> {
        match self.chart() {
            Some(c) if c.players > 1 => edit::player_collisions(&c.notes),
            _ => Vec::new(),
        }
    }

    /// Lleva el cursor al choque siguiente (o anterior) entre jugadores.
    fn jump_to_collision(&mut self, forward: bool) {
        let rows: Vec<i32> = self.collisions().iter().map(|c| c.0).collect();
        if rows.is_empty() {
            self.msg("No hay choques entre jugadores.");
            return;
        }
        let cur = self.cursor_row();
        let target = if forward { rows.iter().copied().find(|&r| r > cur) } else { rows.iter().rev().copied().find(|&r| r < cur) };
        // Al pasar el último (o el primero), vuelve a empezar.
        let row = target.unwrap_or(if forward { rows[0] } else { rows[rows.len() - 1] });
        self.jump_to_row(row);
        let mut distinct = rows.clone();
        distinct.dedup();
        let k = distinct.iter().position(|&r| r == row).map(|k| k + 1).unwrap_or(0);
        let beat = row_to_beat(row);
        self.msg(format!("Choque {} de {}: compás {}, beat {:.2}", k, distinct.len(), (beat / 4.0).floor() as i64, beat));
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
        if self.song.is_none() {
            self.audio.set_ticks(Vec::new(), Vec::new());
            return;
        }
        // En modo sincronía no hay notas, pero el tick de beat sigue al tempo de la canción.
        let mut rows: Vec<i32> = self
            .chart()
            .map(|c| &c.notes[..])
            .unwrap_or_default()
            .iter()
            .filter(|n| !n.fake && matches!(n.kind, NoteKind::Tap | NoteKind::Hold | NoteKind::Roll | NoteKind::Lift))
            .map(|n| n.row)
            .collect();
        rows.dedup();
        let note_ticks: Vec<f64> = rows.iter().map(|&r| self.table.time_at_row(r)).collect();
        let last_beat = row_to_beat(self.chart().map(|c| c.last_row()).unwrap_or(0));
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
        let Some(td) = self.timing() else { return 0 };
        if self.chart().is_none() && !self.in_sync_mode() {
            return 0;
        }
        let music = self.music.as_ref().map(|m| m.duration());
        // En modo sincronía no hay notas: hasta el final de la música (o del tempo).
        let last = self.placer.as_ref().map(|p| p.last_row()).unwrap_or_else(|| self.chart().map(|c| c.last_row()).unwrap_or(0));
        timing::end_row(last, td, &self.table, music)
    }

    fn set_cursor_time(&mut self, t: f64) {
        self.cursor_time = t;
        self.cursor_beat = self.table.beat_at_time(t);
    }

    /// Divisiones por compás del snap actual (16 = 1/16). Sin snap son 192: el cursor y las
    /// notas van fila por fila, como el *None* de ArrowVortex.
    fn snap(&self) -> i32 {
        snap_div(self.snap_idx, self.custom_snap)
    }

    /// `false` sin snap.
    fn has_snap(&self) -> bool {
        self.snap_idx != NO_SNAP
    }

    /// "Snap 1/16" (con `sep` entre las dos palabras) o "Sin snap", para el menú y la barra
    /// de estado.
    fn snap_label(&self, sep: &str) -> String {
        if self.has_snap() {
            format!("Snap{}1/{}", sep, self.snap())
        } else {
            "Sin snap".to_string()
        }
    }

    /// Elige el snap de `div` divisiones por compás: uno de la lista o, si no está, el
    /// personalizado (como el *Set Snap* de ArrowVortex). 0 = sin snap.
    fn set_snap_div(&mut self, div: i32) {
        let (idx, custom) = snap_idx_of(div);
        self.snap_idx = idx;
        if custom.is_some() {
            self.custom_snap = custom;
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
        self.jump_to_beat(row_to_beat(row));
    }

    /// Lleva el cursor a un beat, que puede caer entre filas (la rueda sin snap). Si la música
    /// suena, sigue desde ahí; con una región en curso (Shift), la extiende.
    fn jump_to_beat(&mut self, beat: f64) {
        let was_playing = self.audio.is_playing();
        self.set_cursor_beat(beat);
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
            self.cursor_into_loop();
            self.audio.play(self.cursor_time);
        }
    }

    fn zoom(&mut self, factor: f32) {
        self.view.zoom = (self.view.zoom * factor).clamp(10.0, 3000.0);
    }

    // ------------------------------------------------------------------
    // Deshacer / rehacer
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
        if self.in_sync_mode() {
            let Some(song) = self.song.as_ref() else { return };
            let e = UndoEntry::Timing { chart: None, timing: Some(song.timing.clone()) };
            self.push_entry(e);
            return;
        }
        let Some(c) = self.song.as_ref().and_then(|s| s.charts.get(self.chart_idx)) else { return };
        let e = UndoEntry::Timing { chart: Some(self.chart_idx), timing: c.timing.clone() };
        self.push_entry(e);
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
                self.sync_mode = false;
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
                // Es un cambio de un chart: se vuelve a él (también desde el modo sincronía).
                self.sync_mode = false;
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
        if self.sync_mode {
            return None;
        }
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
    // Ventanas fijadas (pin)
    // ------------------------------------------------------------------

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
}

impl App {
    /// Un cuadro de la app: entrada, reproducción, paneles y ventanas.
    fn frame(&mut self, ctx: &egui::Context) {
        if self.view.ui_scale != self.applied_ui_scale {
            self.view.ui_scale = appearance::clamp_ui_scale(self.view.ui_scale);
            appearance::apply_ui_scale(ctx, self.view.ui_scale);
            self.applied_ui_scale = self.view.ui_scale;
        }
        appearance::apply_combo_height(ctx);
        let theme_key = (self.view.theme, self.view.theme_bg, self.view.theme_accent);
        if self.applied_theme != Some(theme_key) {
            theme::apply_theme(ctx, theme_key);
            self.applied_theme = Some(theme_key);
        }
        self.poll_loaders(ctx);
        self.update_filter();
        self.ensure_sync_chart();
        if std::mem::take(&mut self.simulate_crash) {
            panic!("error simulado con --simular-error");
        }

        // Archivos arrastrados a la ventana.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.into_iter().find(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ssc" | "sm" | "ucs" | "ogg" | "mp3" | "wav" | "flac"))
                .unwrap_or(false)
        }) {
            // Un UCS arrastrado se agrega a la canción abierta (no hay nada que perder).
            if ucs::is_ucs(&p) && self.song.is_some() {
                self.import_ucs(&p);
            } else {
                self.request(Pending::Open(p));
            }
        }

        // Cierre con cambios sin guardar.
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Pending::Quit);
        }

        if self.confirm.is_none() {
            self.handle_input(ctx);
        }
        self.tick_visual_sync(ctx);
        self.run_pending(ctx);
        self.autosave_tick(ctx);

        // Reproducción: el cursor sigue al audio.
        self.sync_audio_loop();
        if self.audio.is_playing() {
            // Se detiene al final del preview o en la fila final, el mismo tope que tiene el
            // cursor: al terminar, no se puede bajar más.
            let end_time = self.table.time_at_row(self.end_row());
            let stop_at = self.preview_stop.unwrap_or(end_time).min(end_time);
            let t = self.audio.time();
            // Al volver al inicio del bucle, el hold que se estaba poniendo queda como está.
            if self.applied_loop.is_some() && t + 0.05 < self.cursor_time {
                self.stop_placing();
            }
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
        self.theme_window(ctx);
        self.waveform_window(ctx);
        self.labels_window(ctx);
        self.detect_window(ctx);
        self.log_window(ctx);
        self.about_window(ctx);
        self.ucs_window(ctx);
        self.update_window(ctx);
        self.recovery_window(ctx);
        self.confirm_window(ctx);
        self.meta_end_frame(ctx);
        self.enforce_ucs_bpm();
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
                        ui.colored_label(theme::palette(ui.visuals()).error, "No se pudo guardar una copia de tus cambios sin guardar.");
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

/// Divisiones por compás del `snap_idx` (ver `NO_SNAP`): sin snap, 192 (fila por fila).
fn snap_div(idx: usize, custom: Option<i32>) -> i32 {
    match idx {
        NO_SNAP => ROWS_PER_MEASURE,
        i => SNAPS.get(i - 1).copied().or(custom).unwrap_or(DEFAULT_DIV),
    }
}

/// `snap_idx` para `div` divisiones por compás y, si no es uno de `SNAPS`, el snap
/// personalizado que hay que guardar. 0 (o menos) = sin snap.
fn snap_idx_of(div: i32) -> (usize, Option<i32>) {
    if div <= 0 {
        return (NO_SNAP, None);
    }
    let div = div.clamp(4, ROWS_PER_MEASURE);
    match SNAPS.iter().position(|&s| s == div) {
        Some(i) => (i + 1, None),
        None => (CUSTOM_SNAP, Some(div)),
    }
}

/// Una ventana con pin (ver [`window_pin`]): fijada no se puede mover, y nunca es más angosta
/// que su título más los botones de la barra, para que el título no quede debajo del pin.
fn pinned_window<'a>(ctx: &egui::Context, title: &'a str, pinned: bool) -> egui::Window<'a> {
    egui::Window::new(title).movable(!pinned).min_width(title_min_width(ctx, title))
}

/// Ancho interior que necesita una ventana para que su título no toque los botones: egui centra
/// el título en la barra, a la derecha van la ✕ y el pin (dos botones del alto de la barra) y a
/// la izquierda el de plegar, así que el título necesita ese espacio a los dos lados.
fn title_min_width(ctx: &egui::Context, title: &str) -> f32 {
    let style = ctx.style();
    let font = egui::TextStyle::Heading.resolve(&style);
    let h = ctx.fonts(|f| f.row_height(&font)).max(style.spacing.interact_size.y);
    let text = ctx.fonts(|f| f.layout_no_wrap(title.to_owned(), font, Color32::WHITE).size().x);
    (text + 2.0 * (2.0 * h + 2.0 * style.spacing.item_spacing.x)).ceil()
}

/// Alto máximo del contenido de una ventana para que entre entera en la pantalla: el alto de la
/// pantalla menos la barra de título, los márgenes y un respiro (la misma cuenta con la que egui
/// limita las ventanas). Un `ScrollArea` de este alto deja lo que no cabe a un giro de rueda en
/// vez de fuera de la pantalla, sobre todo con la interfaz agrandada.
fn window_body_max_height(ctx: &egui::Context) -> f32 {
    let style = ctx.style();
    let title = ctx.fonts(|f| f.row_height(&egui::TextStyle::Heading.resolve(&style))).max(style.spacing.interact_size.y);
    let frame = egui::Frame::window(&style);
    let chrome = title + 2.0 * frame.inner_margin.sum().y + 2.0 * frame.stroke.width;
    (ctx.screen_rect().height() - chrome - 4.0 * style.spacing.item_spacing.y).max(120.0)
}

/// Le da a una ventana cuyo contenido va en un `ScrollArea` de alto [`window_body_max_height`]
/// lugar hasta el alto de la pantalla. egui reserva 420 px para el contenido de cada ventana (y
/// los recuerda entre sesiones) y un `ScrollArea` no pasa de ahí, así que la ventana quedaba en
/// 420 px y se recorría con la rueda aunque sobrara pantalla. Así mide lo que su contenido y sólo
/// se recorre si no cabe en la pantalla. No sirve para un `ScrollArea` que llena todo el alto
/// (`auto_shrink` en `false`, como el del registro): la ventana crecería hasta abajo.
fn fit_to_screen<'a>(win: egui::Window<'a>, ctx: &egui::Context) -> egui::Window<'a> {
    win.min_height(window_body_max_height(ctx))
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
        let pal = theme::palette(ui.visuals());
        let color = if pinned {
            pal.warning
        } else if resp.hovered() {
            ui.visuals().strong_text_color()
        } else {
            pal.subtle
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
        // 0 = sin snap.
        eframe::set_value(storage, "snap_div", &if self.has_snap() { self.snap() } else { 0 });
        eframe::set_value(storage, "snap_custom", &self.custom_snap);
        eframe::set_value(storage, "volume", &self.audio.volume());
        eframe::set_value(storage, "jump_next", &self.jump_next);
        eframe::set_value(storage, "tick_offset_ms", &self.audio.tick_offset_ms());
        eframe::set_value(storage, "undo_jump", &self.undo_jump);
        eframe::set_value(storage, "autosave_min", &self.autosave_min);
        eframe::set_value(storage, "update_check", &self.update_check);
        if let Some(v) = self.update_seen {
            eframe::set_value(storage, "update_seen", &v);
        }
        eframe::set_value(storage, "tempo_box_editor", &self.tempo_box_auto);
        eframe::set_value(storage, "tempo_anchor", &self.tempo_anchor);
        eframe::set_value(storage, "sync_anchor", &self.sync_anchor);
        eframe::set_value(storage, "breakdown_all", &self.breakdown_all);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_indices() {
        // Cada snap de la lista va y vuelve por su índice.
        for &div in &SNAPS {
            let (idx, custom) = snap_idx_of(div);
            assert_eq!(custom, None);
            assert_eq!(snap_div(idx, None), div);
        }
        assert_eq!(snap_div(DEFAULT_SNAP, None), 16);
        // Sin snap: el primero de ← → y fila por fila.
        assert_eq!(snap_idx_of(0), (NO_SNAP, None));
        assert_eq!(snap_div(NO_SNAP, None), ROWS_PER_MEASURE);
        // El personalizado va después de 1/192.
        assert_eq!(snap_idx_of(28), (CUSTOM_SNAP, Some(28)));
        assert_eq!(snap_div(CUSTOM_SNAP, Some(28)), 28);
        assert_eq!(snap_div(SNAPS.len(), None), 192);
        // Fuera de rango se ajusta a 1/4 … 1/192.
        assert_eq!(snap_idx_of(2), (1, None));
        assert_eq!(snap_idx_of(500), (SNAPS.len(), None));
    }
}
