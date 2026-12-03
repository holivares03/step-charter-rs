//! Estadísticas en *Propiedades del chart*, como las de ArrowVortex: el conteo de notas (cada
//! tipo es un botón que selecciona esas notas), la duración, las notas por segundo (promedio y
//! máximo), el gráfico de densidad de toda la canción, con el cursor y el BPM, y el stream
//! breakdown (cada tramo es un botón que lo selecciona).

use egui::{pos2, vec2, Mesh, Rect, Sense, Shape, Stroke, Ui};

use super::{fmt_time, theme};
use crate::analysis::{self, StreamBreakdown};
use crate::minimap::density_color;
use crate::simfile::timing::{beat_to_row, TimingData, TimingTable, ROWS_PER_MEASURE};
use crate::simfile::Chart;

/// Alto del gráfico de densidad.
const GRAPH_H: f32 = 90.0;
/// Ancho de cada barra del gráfico (px).
const GRAPH_BAR_W: f32 = 2.0;
/// Un tramo de BPM más corto que esto (s) no cuenta para la escala de la línea del BPM: así los
/// BPM enormes de un instante (warps hechos con BPM) no aplastan el resto.
const BPM_MIN_SECS: f64 = 0.1;

/// Cómo se lee el stream breakdown (normal y comprimido).
const BREAKDOWN_TIP: &str = "Compases seguidos con 16 filas con notas o más (un salto cuenta una vez), como en ArrowVortex:
16 = compases de 1/16 · /8/ = de 1/24 (24 o más) · *4* = de 1/32 (32 o más).
Los descansos entre streams no se escriben (ArrowVortex los pone entre paréntesis).";
const COMPRESSED_TIP: &str = "Más fácil de leer, con menos detalle: sólo los streams del tipo principal, contados en ese tipo.
Descansos: - hasta 4 compases · / menos de 32 · | 32 o más.
Con más de 25 elementos, los streams separados por - se suman y llevan *.";

/// Un tipo de nota en el conteo.
struct CountItem {
    /// Código de `App::select_by_code`.
    code: u8,
    one: &'static str,
    many: &'static str,
    count: u32,
    tip: &'static str,
    /// Se muestra aunque no haya (deshabilitado); si no, sólo si hay alguna.
    always: bool,
}

impl CountItem {
    fn text(&self) -> String {
        format!("{} {}", self.count, if self.count == 1 { self.one } else { self.many })
    }
}

/// Lo que se calcula de un chart para mostrarlo.
pub(super) struct ChartStats {
    items: Vec<CountItem>,
    /// Momentos (s) de las pisadas, en orden.
    times: Vec<f64>,
    average: f64,
    /// Máximo de notas por segundo y en qué momento.
    peak: Option<(f64, f64)>,
    /// Tramos de BPM: (inicio en s, BPM), en orden.
    bpms: Vec<(f64, f64)>,
    breakdown: StreamBreakdown,
    /// El breakdown es el comprimido.
    compressed: bool,
}

impl ChartStats {
    pub(super) fn new(chart: &Chart, td: &TimingData, table: &TimingTable, compressed: bool) -> Self {
        let c = chart.counts();
        let warped = chart.notes.iter().filter(|n| td.is_unjudgable(n.row)).count() as u32;
        let item = |code, one, many, count, tip, always| CountItem { code, one, many, count, tip, always };
        let items = vec![
            item(0, "paso", "pasos", c.steps, "Seleccionar los pasos (un salto es un paso)", true),
            item(1, "salto", "saltos", c.jumps, "Seleccionar los saltos", true),
            item(2, "mina", "minas", c.mines, "Seleccionar las minas", true),
            item(3, "hold", "holds", c.holds, "Seleccionar los holds", true),
            item(4, "roll", "rolls", c.rolls, "Seleccionar los rolls", true),
            item(6, "fake", "fakes", c.fakes, "Seleccionar los fakes", true),
            item(5, "lift", "lifts", c.lifts, "Seleccionar los lifts", false),
            item(8, "nota especial", "notas especiales", c.other, "Seleccionar las notas especiales (StepF2)", false),
            item(7, "nota en warp", "notas en warps", warped, "Seleccionar las notas dentro de warps o fakes (no se evalúan)", false),
        ];
        let times = analysis::step_times(chart, td, table);
        ChartStats {
            items,
            average: analysis::average_nps(&times),
            peak: analysis::peak_nps(&times),
            bpms: td.bpms.iter().map(|b| (table.time_at_row(b.row), b.bpm)).collect(),
            times,
            breakdown: analysis::stream_breakdown(chart, td, compressed),
            compressed,
        }
    }

    /// De la primera a la última pisada (s).
    fn duration(&self) -> Option<f64> {
        Some(self.times.last()? - self.times.first()?)
    }

    /// El texto que copia *Copiar*: los tipos de nota que hay y, si hay pisadas, la duración y
    /// las notas por segundo.
    pub(super) fn text(&self) -> String {
        let counts: Vec<String> = self.items.iter().filter(|i| i.count > 0).map(CountItem::text).collect();
        let mut out = if counts.is_empty() { "Sin notas".to_string() } else { counts.join(", ") };
        if let (Some(d), Some((peak, _))) = (self.duration(), self.peak) {
            out.push_str(&format!("\nDuración {} · NPS promedio {:.1} · máximo {:.1}", fmt_duration(d), self.average, peak));
        }
        out
    }
}

/// Lo que se pidió desde las estadísticas.
#[derive(Default)]
pub(super) struct StatsAction {
    /// Seleccionar un tipo de nota (código de `App::select_by_code`).
    pub select: Option<u8>,
    /// Llevar el cursor a este momento (s).
    pub seek: Option<f64>,
    /// Copiar este texto.
    pub copy: Option<String>,
    /// Seleccionar las filas de un tramo del breakdown (de `r0` a `r1`, sin incluirla) y qué es.
    pub select_rows: Option<(i32, i32, String)>,
    /// Breakdown comprimido (sí o no), si se cambió.
    pub compressed: Option<bool>,
}

/// Lo que el gráfico necesita además de las estadísticas.
pub(super) struct GraphView<'a> {
    /// De qué momento a qué momento (s) va el gráfico: toda la canción.
    pub range: (f64, f64),
    /// Momento (s) del cursor.
    pub cursor: f64,
    pub table: &'a TimingTable,
    pub timing: &'a TimingData,
}

/// "1:52" (minutos y segundos redondeados).
fn fmt_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Compás de un momento (s).
fn measure_at(table: &TimingTable, t: f64) -> i32 {
    beat_to_row(table.beat_at_time(t)).div_euclid(ROWS_PER_MEASURE)
}

/// Texto con el mouse sobre el gráfico.
fn hover_text(stats: &ChartStats, view: &GraphView, t: f64) -> String {
    let row = beat_to_row(view.table.beat_at_time(t));
    format!(
        "Compás {} · {}\n{:.1} NPS · BPM {}",
        row.div_euclid(ROWS_PER_MEASURE),
        fmt_time(t),
        analysis::nps_at(&stats.times, t),
        fmt_bpm(view.timing.bpm_at_row(row))
    )
}

/// BPM con hasta 3 decimales, sin ceros sobrantes.
fn fmt_bpm(bpm: f64) -> String {
    let s = format!("{:.3}", bpm);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Escala de la línea del BPM: el menor y el mayor BPM positivo de los tramos que duran al menos
/// `BPM_MIN_SECS` dentro de `range`. `None` si es uno solo (no hay nada que mostrar).
fn bpm_scale(bpms: &[(f64, f64)], range: (f64, f64)) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (i, &(start, bpm)) in bpms.iter().enumerate() {
        let end = bpms.get(i + 1).map(|b| b.0).unwrap_or(range.1).min(range.1);
        if bpm > 0.0 && end - start.max(range.0) >= BPM_MIN_SECS {
            lo = lo.min(bpm);
            hi = hi.max(bpm);
        }
    }
    (hi - lo > 1e-6).then_some((lo, hi))
}

/// La sección de estadísticas (va dentro de *Propiedades del chart*).
pub(super) fn stats_ui(ui: &mut Ui, stats: &ChartStats, view: &GraphView) -> StatsAction {
    let mut act = StatsAction::default();
    ui.horizontal(|ui| {
        ui.strong("Notas");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Copiar").on_hover_text("Copiar el conteo de notas y las notas por segundo").clicked() {
                act.copy = Some(stats.text());
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for item in stats.items.iter().filter(|i| i.always || i.count > 0) {
            let b = ui.add_enabled(item.count > 0, egui::Button::new(item.text()).small()).on_hover_text(item.tip);
            if b.clicked() {
                act.select = Some(item.code);
            }
        }
    });
    if let (Some(d), Some((peak, peak_t))) = (stats.duration(), stats.peak) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(format!("Duración {}", fmt_duration(d))).on_hover_text("De la primera a la última pisada");
            ui.weak("·");
            ui.label(format!("NPS promedio {:.1}", stats.average))
                .on_hover_text("Notas por segundo de la primera a la última pisada. Un salto cuenta como una pisada; las minas, los fakes y las notas en warps no cuentan.");
            ui.weak("·");
            ui.label("máximo");
            let link = ui
                .link(format!("{:.1}", peak))
                .on_hover_text(format!("El mismo máximo del minimapa en modo densidad.\nClic: ir al tramo más denso (compás {}).", measure_at(view.table, peak_t)));
            if link.clicked() {
                act.seek = Some(peak_t);
            }
        });
    }
    if let Some(t) = density_graph(ui, stats, view) {
        act.seek = Some(t);
    }
    ui.separator();
    breakdown_ui(ui, stats, &mut act);
    act
}

/// Compases (para el texto) de un tramo del breakdown: "compás 12" o "compases 12 a 27".
fn measures_text(r0: i32, r1: i32) -> String {
    let (m0, m1) = (r0.div_euclid(ROWS_PER_MEASURE), (r1 - 1).div_euclid(ROWS_PER_MEASURE));
    if m1 <= m0 {
        format!("compás {}", m0)
    } else {
        format!("compases {} a {}", m0, m1)
    }
}

/// El stream breakdown: cada tramo es un botón que lo selecciona (y lleva el cursor a su
/// inicio), como en ArrowVortex.
fn breakdown_ui(ui: &mut Ui, stats: &ChartStats, act: &mut StatsAction) {
    let b = &stats.breakdown;
    ui.horizontal(|ui| {
        ui.strong("Stream breakdown").on_hover_text(BREAKDOWN_TIP);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let copy = ui.add_enabled(!b.items.is_empty(), egui::Button::new("Copiar").small()).on_hover_text("Copiar el stream breakdown");
            if copy.clicked() {
                act.copy = Some(b.text(stats.compressed));
            }
            let mut compressed = stats.compressed;
            if ui.checkbox(&mut compressed, "Comprimido").on_hover_text(COMPRESSED_TIP).changed() {
                act.compressed = Some(compressed);
            }
        });
    });
    if b.items.is_empty() {
        ui.weak("Sin streams: ningún compás tiene 16 filas con notas o más.");
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = if stats.compressed { 2.0 } else { 4.0 };
        for item in &b.items {
            let where_ = measures_text(item.r0, item.r1);
            if ui.add(egui::Button::new(&item.text).small()).on_hover_text(format!("{} · clic: seleccionar", where_)).clicked() {
                act.select_rows = Some((item.r0, item.r1, format!("«{}» ({})", item.text, where_)));
            }
        }
    });
    ui.label(format!("Stream: {} compases ({:.1} %) · en 1/16: {}", b.measures, b.percent, b.measures16)).on_hover_text(
        "Compases de stream y qué parte son de lo que va del primer stream al final del último.
En 1/16: un compás de 1/24 cuenta 1.5 y uno de 1/32, 2.",
    );
}

/// Gráfico de la densidad (notas por segundo) a lo largo de la canción, con los colores del
/// minimapa, la línea del BPM (si cambia) y la del cursor. Clic o arrastre: lleva el cursor
/// a ese momento.
fn density_graph(ui: &mut Ui, stats: &ChartStats, view: &GraphView) -> Option<f64> {
    let w = ui.available_width().max(200.0);
    let (rect, response) = ui.allocate_exact_size(vec2(w, GRAPH_H), Sense::click_and_drag());
    let (t0, t1) = view.range;
    let span = (t1 - t0).max(1e-6);
    let x_of = |t: f64| rect.left() + (((t - t0) / span) as f32 * rect.width()).clamp(0.0, rect.width());
    let t_of = |x: f32| t0 + ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * span;
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    // Barras: arriba queda un margen para que el máximo no toque el borde.
    let body = rect.height() - 4.0;
    if let Some((peak, _)) = stats.peak.filter(|p| p.0 > 0.0) {
        let mut mesh = Mesh::default();
        let n = (rect.width() / GRAPH_BAR_W).ceil() as usize;
        for i in 0..n {
            let x = rect.left() + i as f32 * GRAPH_BAR_W;
            let v = analysis::nps_at(&stats.times, t_of(x + GRAPH_BAR_W * 0.5));
            if v <= 0.0 {
                continue;
            }
            let k = (v / peak).min(1.0) as f32;
            let bar = Rect::from_min_max(pos2(x, rect.bottom() - k * body), pos2((x + GRAPH_BAR_W).min(rect.right()), rect.bottom()));
            mesh.add_colored_rect(bar, density_color(k));
        }
        painter.add(Shape::mesh(mesh));
    }
    // Línea del BPM: escalones entre el menor (a un 20 % del alto) y el mayor BPM de la canción
    // (a un 85 %), con un contorno del color del fondo para que se lea sobre las barras.
    if let Some((lo, hi)) = bpm_scale(&stats.bpms, view.range) {
        let y_of = |bpm: f64| rect.bottom() - rect.height() * (0.2 + 0.65 * ((bpm - lo) / (hi - lo)).clamp(0.0, 1.0) as f32);
        let mut points = Vec::new();
        for (i, &(start, bpm)) in stats.bpms.iter().enumerate() {
            let end = stats.bpms.get(i + 1).map(|b| b.0).unwrap_or(t1);
            let (a, b) = (start.max(t0), end.min(t1));
            if b <= a {
                continue;
            }
            let y = y_of(bpm);
            points.push(pos2(x_of(a), y));
            points.push(pos2(x_of(b), y));
        }
        painter.add(Shape::line(points.clone(), Stroke::new(4.0_f32, visuals.extreme_bg_color)));
        painter.add(Shape::line(points, Stroke::new(1.5_f32, theme::palette(visuals).info)));
    }
    let x = x_of(view.cursor.clamp(t0, t1));
    painter.vline(x, rect.y_range(), Stroke::new(1.5_f32, visuals.strong_text_color()));

    let mut seek = None;
    if response.is_pointer_button_down_on() {
        if let Some(p) = response.interact_pointer_pos() {
            seek = Some(t_of(p.x));
        }
    } else if let Some(p) = response.hover_pos() {
        response.on_hover_text_at_pointer(hover_text(stats, view, t_of(p.x)));
    }
    seek
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::notes::{Note, NoteKind};
    use crate::simfile::timing::{BpmSeg, ROWS_PER_BEAT};

    fn stats_of(notes: Vec<Note>, td: &TimingData) -> ChartStats {
        let mut chart = Chart::new(*crate::simfile::style::find("pump-single").unwrap());
        chart.notes = notes;
        ChartStats::new(&chart, td, &TimingTable::new(td), false)
    }

    #[test]
    fn texto_para_copiar() {
        let td = TimingData { bpms: vec![BpmSeg { row: 0, bpm: 120.0 }], ..Default::default() };
        // Una nota por beat durante 60 beats (30 s a 120 BPM), con un salto y una mina.
        let mut notes: Vec<Note> = (0..61).map(|b| Note::new(b * ROWS_PER_BEAT, (b % 5) as u8, NoteKind::Tap)).collect();
        notes.push(Note::new(0, 4, NoteKind::Tap));
        notes.push(Note::new(ROWS_PER_BEAT / 2, 2, NoteKind::Mine));
        let text = stats_of(notes, &td).text();
        assert_eq!(text, "61 pasos, 1 salto, 1 mina\nDuración 0:30 · NPS promedio 2.0 · máximo 2.0");
        assert_eq!(stats_of(Vec::new(), &td).text(), "Sin notas");
    }

    #[test]
    fn duracion_y_bpm() {
        assert_eq!(fmt_duration(112.4), "1:52");
        assert_eq!(fmt_duration(59.6), "1:00");
        assert_eq!(fmt_bpm(150.0), "150");
        assert_eq!(fmt_bpm(17.75), "17.75");
    }

    #[test]
    fn escala_del_bpm_sin_los_tramos_de_un_instante() {
        // Un solo BPM: no hay línea.
        assert_eq!(bpm_scale(&[(0.0, 150.0)], (0.0, 100.0)), None);
        // 150 → 300 → 150, con un BPM enorme de 1 ms (un warp hecho con BPM) y uno negativo.
        let bpms = [(0.0, 150.0), (30.0, 300.0), (60.0, 100_000.0), (60.001, -50.0), (60.5, 150.0)];
        assert_eq!(bpm_scale(&bpms, (0.0, 100.0)), Some((150.0, 300.0)));
        // Lo que empieza después del final del gráfico no cuenta.
        assert_eq!(bpm_scale(&[(0.0, 150.0), (120.0, 300.0)], (0.0, 100.0)), None);
    }
}
