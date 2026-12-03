//! Minimapa: el chart completo a escala fija en una columna a la derecha, con un
//! recuadro que marca la parte visible del notefield. Si el chart es más largo que
//! el panel, el minimapa se desplaza en proporción al avance (como en ArrowVortex),
//! así que al llegar al final del chart se ve el final del minimapa.
//! Modo "notas" o "densidad". A los lados de los carriles se marcan los cambios de tempo
//! (BPM, stops, delays y warps a la izquierda; speeds, scrolls y fakes a la derecha, como las
//! cajas del notefield) y detrás de las notas, las zonas de warps, fakes, stops y delays.

use egui::{pos2, Align2, Color32, FontId, Mesh, Painter, Rect, Stroke};

use crate::edit::SegKind;
use crate::notefield::{scroll_color, seg_color, segment_labels, speed_end_row, with_alpha, DELAY_COLOR, FAKE_COLOR, LOOP_COLOR, PREVIEW_COLOR, SPEED_COLOR, STOP_COLOR, WARP_COLOR};
use crate::noteskin;
use crate::simfile::notes::NoteKind;
use crate::simfile::style::{Arrow, PlayerMode};
use crate::simfile::timing::{row_to_beat, TimingData, TimingTable, ROWS_PER_BEAT, ROWS_PER_MEASURE};
use crate::simfile::Chart;

/// Ancho máximo de cada columna en el minimapa (px).
const MAX_LANE_W: f32 = 14.0;
/// Alto mínimo del recuadro de la vista (px).
const MIN_VIEW_H: f32 = 12.0;
/// Ancho de las franjas de los cambios de tempo, a cada lado de los carriles (px).
const TEMPO_STRIP_W: f32 = 4.0;
/// Separación entre las franjas de tempo y los carriles (px).
const TEMPO_STRIP_GAP: f32 = 2.0;
/// Distancia (px) hasta la que el mouse muestra los cambios de tempo de una fila.
const TEMPO_HOVER_PX: f32 = 4.0;
/// Filas como máximo en el texto de los cambios de tempo bajo el mouse.
const TEMPO_HOVER_MAX: usize = 8;
/// Margen entre el borde del minimapa y su contenido, a los lados y arriba/abajo (px).
const INNER_MARGIN: egui::Vec2 = egui::vec2(4.0, 6.0);

/// Ancho del minimapa con los carriles a su ancho máximo, las franjas de tempo (si se marcan)
/// y los márgenes: más angosto, los carriles se achican. El panel no baja de esto.
pub fn full_width(num_cols: usize, tempo_marks: bool) -> f32 {
    let side = if tempo_marks { TEMPO_STRIP_W + TEMPO_STRIP_GAP } else { 0.0 };
    num_cols.max(1) as f32 * MAX_LANE_W + 2.0 * side + 2.0 * INNER_MARGIN.x
}

pub struct MinimapInput<'a> {
    pub chart: &'a Chart,
    pub table: &'a TimingTable,
    /// Eje en segundos (vista por tiempo) o en beats (vista por filas).
    pub time_axis: bool,
    pub reverse: bool,
    /// Rango completo del eje (inicio y fin del chart).
    pub range: (f64, f64),
    /// Parte visible del notefield, en unidades del eje (el recuadro).
    pub view: Option<(f64, f64)>,
    /// La parte visible sin los scrolls ni speeds de la vista de juego (en las demás vistas,
    /// igual a `view`). Con ella se fijan el eje y el desplazamiento del minimapa, así no se
    /// mueve (ni cambia la densidad) al ritmo de los gimmicks; también va en
    /// `MinimapMap::cursor_for_pointer`.
    pub nav_view: Option<(f64, f64)>,
    pub cursor: f64,
    /// Filas de la región seleccionada.
    pub selection: Option<(i32, i32)>,
    pub density: bool,
    /// Píxeles por unidad del eje; `None` = ajustar todo el chart al alto del panel.
    pub scale: Option<f64>,
    /// Timing del chart.
    pub timing: &'a TimingData,
    /// Marcar los cambios de tempo y las zonas de gimmicks.
    pub tempo_marks: bool,
    /// Región que se repite en bucle (filas de inicio y fin).
    pub loop_rows: Option<(i32, i32)>,
    /// Preview de la música (`#SAMPLESTART` / `#SAMPLELENGTH`), en segundos.
    pub preview: Option<(f64, f64)>,
}

/// Conversión entre posiciones del eje y coordenadas y del minimapa.
#[derive(Clone, Copy)]
pub struct MinimapMap {
    pub rect: Rect,
    lo: f64,
    hi: f64,
    /// Píxeles por unidad del eje.
    scale: f64,
    /// Desplazamiento del contenido (px) cuando no cabe en el panel.
    offset: f64,
    reverse: bool,
}

impl MinimapMap {
    fn content_h(&self) -> f64 {
        (self.hi - self.lo) * self.scale
    }

    /// Distancia en px desde el borde de inicio del panel (arriba, o abajo si es reverse).
    fn local(&self, y: f32) -> f64 {
        if self.reverse {
            (self.rect.bottom() - y) as f64
        } else {
            (y - self.rect.top()) as f64
        }
    }

    pub fn y_of(&self, p: f64) -> f32 {
        let d = ((p - self.lo) * self.scale - self.offset) as f32;
        if self.reverse {
            self.rect.bottom() - d
        } else {
            self.rect.top() + d
        }
    }

    pub fn p_of(&self, y: f32) -> f64 {
        self.lo + (self.local(y) + self.offset) / self.scale
    }

    /// Nueva posición del cursor (en unidades del eje) para que el recuadro de la
    /// vista quede centrado en `y`. Funciona como una barra de scroll: depende sólo
    /// de `y`, así el contenido no "salta" bajo el mouse mientras se arrastra.
    pub fn cursor_for_pointer(&self, y: f32, view: Option<(f64, f64)>, cursor: f64) -> f64 {
        let Some((v0, v1)) = view else { return self.p_of(y) };
        let view_len = v1 - v0;
        let view_px = (view_len * self.scale).max(MIN_VIEW_H as f64);
        let panel = self.rect.height() as f64;
        let start = self.local(y) - view_px * 0.5;
        let new_v0 = if self.content_h() <= panel || panel <= view_px {
            self.lo + start / self.scale
        } else {
            let progress = (start / (panel - view_px)).clamp(0.0, 1.0);
            self.lo + progress * ((self.hi - self.lo) - view_len).max(0.0)
        };
        new_v0 + (cursor - v0)
    }
}

/// Eje del minimapa: el rango del chart más lo que la vista muestra antes del cursor (el
/// espacio sobre los receptores) y después de él. Así, con el recuadro de la vista en el tope
/// el cursor queda en el inicio del chart, y con el recuadro en el fondo, en el final.
fn axis_range(range: (f64, f64), view: Option<(f64, f64)>, cursor: f64) -> (f64, f64) {
    let (lo, hi) = range;
    let Some((v0, v1)) = view else { return range };
    // Límite por si la vista es enorme (scrolls casi en 0 en la vista de juego).
    let max = (hi - lo).max(0.0) * 0.5;
    (lo - (cursor - v0).clamp(0.0, max), hi + (v1 - cursor).clamp(0.0, max))
}

fn axis(inp: &MinimapInput, row: i32) -> f64 {
    if inp.time_axis {
        inp.table.time_at_row(row)
    } else {
        row_to_beat(row)
    }
}

fn density_color(t: f32) -> Color32 {
    let lerp = |a: (f32, f32, f32), b: (f32, f32, f32), k: f32| {
        Color32::from_rgb((a.0 + (b.0 - a.0) * k) as u8, (a.1 + (b.1 - a.1) * k) as u8, (a.2 + (b.2 - a.2) * k) as u8)
    };
    let green = (80.0, 200.0, 90.0);
    let yellow = (240.0, 210.0, 60.0);
    let red = (240.0, 70.0, 60.0);
    if t < 0.5 {
        lerp(green, yellow, t * 2.0)
    } else {
        lerp(yellow, red, (t - 0.5) * 2.0)
    }
}

pub fn draw(painter: &Painter, rect: Rect, inp: &MinimapInput) -> MinimapMap {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(14, 14, 18));
    let (chart_lo, mut chart_hi) = inp.range;
    if chart_hi - chart_lo < 1e-6 {
        chart_hi = chart_lo + 1.0;
    }
    let (lo, hi) = axis_range((chart_lo, chart_hi), inp.nav_view, inp.cursor);
    let inner = rect.shrink2(INNER_MARGIN);
    let panel = inner.height() as f64;
    let scale = inp.scale.unwrap_or(panel / (hi - lo)).max(1e-6);
    let content = (hi - lo) * scale;
    // Desplazamiento proporcional al avance de la vista.
    let offset = match inp.nav_view {
        Some((v0, v1)) if content > panel => {
            let view_len = v1 - v0;
            let view_px = (view_len * scale).max(MIN_VIEW_H as f64);
            let scrollable = (hi - lo) - view_len;
            let progress = if scrollable > 0.0 { ((v0 - lo) / scrollable).clamp(0.0, 1.0) } else { 0.0 };
            // Posición del recuadro en el panel: de arriba a abajo según el avance.
            let rect_start = progress * (panel - view_px).max(0.0);
            ((v0 - lo) * scale - rect_start).clamp(0.0, content - panel)
        }
        _ => 0.0,
    };
    let map = MinimapMap { rect: inner, lo, hi, scale, offset, reverse: inp.reverse };
    let chart = inp.chart;
    let num_cols = chart.num_cols.max(1);

    // Rango visible del eje dentro del panel.
    let (pa, pb) = (map.p_of(inner.top()), map.p_of(inner.bottom()));
    let (p_min, p_max) = (pa.min(pb), pa.max(pb));

    // Carriles: ancho máximo por columna y centrados, para que en single no se peguen. Con
    // los cambios de tempo, dejan lugar a cada lado para sus franjas.
    let side = if inp.tempo_marks { TEMPO_STRIP_W + TEMPO_STRIP_GAP } else { 0.0 };
    let lane_w = ((inner.width() - 2.0 * side) / num_cols as f32).min(MAX_LANE_W);
    let lanes_left = inner.center().x - lane_w * num_cols as f32 * 0.5;
    let lanes_right = lanes_left + lane_w * num_cols as f32;
    let mark_w = (lane_w * 0.68).max(1.0);
    let lane_cx = |c: usize| lanes_left + (c as f32 + 0.5) * lane_w;
    let content_top = map.y_of(chart_lo).min(map.y_of(chart_hi)).max(inner.top());
    let content_bot = map.y_of(chart_lo).max(map.y_of(chart_hi)).min(inner.bottom());
    // Franjas de tempo: junto a los carriles en modo notas; en modo densidad, en los bordes,
    // con las barras entre medio.
    let geom = if inp.density {
        TempoGeom { left_x: inner.left(), right_x: inner.right() - TEMPO_STRIP_W, body: (inner.left() + side, inner.right() - side) }
    } else {
        TempoGeom { left_x: lanes_left - side, right_x: lanes_right + TEMPO_STRIP_GAP, body: (lanes_left, lanes_right) }
    };

    // Fondo tenue de cada carril (sólo donde hay chart, y no en modo densidad).
    for c in (0..num_cols).filter(|_| !inp.density) {
        let cx = lane_cx(c);
        painter.rect_filled(
            Rect::from_min_max(pos2(cx - mark_w * 0.5, content_top), pos2(cx + mark_w * 0.5, content_bot)),
            0.0,
            Color32::from_white_alpha(7),
        );
    }

    // Separador entre pads (doubles).
    let pad = chart.style.pad_cols;
    if !inp.density && pad > 0 && num_cols > pad && num_cols.is_multiple_of(pad) {
        let mut c = pad;
        while c < num_cols {
            let x = lanes_left + c as f32 * lane_w;
            painter.line_segment([pos2(x, content_top), pos2(x, content_bot)], Stroke::new(1.0f32, Color32::from_white_alpha(35)));
            c += pad;
        }
    }

    // Zonas de gimmicks, detrás de las notas.
    if inp.tempo_marks {
        draw_gimmick_zones(painter, &map, inp, inp.timing, geom.body);
    }

    // Región seleccionada.
    if let Some((r0, r1)) = inp.selection {
        let (y0, y1) = (map.y_of(axis(inp, r0)), map.y_of(axis(inp, r1)));
        let r = Rect::from_min_max(pos2(inner.left(), y0.min(y1) - 1.0), pos2(inner.right(), y0.max(y1) + 1.0));
        painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(70, 130, 255, 60));
    }

    // Preview de la canción: franja rosada con sus bordes a todo el ancho (debajo del bucle).
    if let Some((t0, t1)) = inp.preview {
        let p = |t: f64| if inp.time_axis { t } else { inp.table.beat_at_time(t) };
        let (y0, y1) = (map.y_of(p(t0)), map.y_of(p(t1)));
        let r = Rect::from_min_max(pos2(inner.left(), y0.min(y1)), pos2(inner.right(), y0.max(y1)));
        painter.rect_filled(r, 0.0, with_alpha(PREVIEW_COLOR, 0.14));
        for y in [y0, y1] {
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0f32, with_alpha(PREVIEW_COLOR, 0.8)));
        }
    }

    // Región en bucle: franja verde con sus bordes a todo el ancho.
    if let Some((r0, r1)) = inp.loop_rows {
        let (y0, y1) = (map.y_of(axis(inp, r0)), map.y_of(axis(inp, r1)));
        let r = Rect::from_min_max(pos2(inner.left(), y0.min(y1)), pos2(inner.right(), y0.max(y1)));
        painter.rect_filled(r, 0.0, with_alpha(LOOP_COLOR, 0.18));
        for y in [y0, y1] {
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.5f32, LOOP_COLOR));
        }
    }

    if inp.density {
        draw_density(painter, &map, inp, geom.body);
    } else {
        let coop = chart.players > 1 || chart.style.mode != PlayerMode::Single;
        // Si una columna tiene más notas que píxeles de alto, marcas de 1 px para que no se fundan.
        let mut per_col = vec![0usize; num_cols];
        for n in chart.notes.iter().filter(|n| (n.col as usize) < num_cols) {
            per_col[n.col as usize] += 1;
        }
        let busiest = per_col.iter().copied().max().unwrap_or(0) as f64;
        let half_h = if busiest > content * 0.6 { 0.5 } else { 1.0 };
        let visible = |a: f64, b: f64| a.max(b) >= p_min && a.min(b) <= p_max;

        let mut mesh = Mesh::default();
        // Cuerpos de holds/rolls (debajo de las cabezas).
        for n in chart.notes.iter().filter(|n| n.is_long() && (n.col as usize) < num_cols) {
            let (a, b) = (axis(inp, n.row), axis(inp, n.end_row));
            if !visible(a, b) {
                continue;
            }
            let (ya, yb) = (map.y_of(a), map.y_of(b));
            let cx = lane_cx(n.col as usize);
            let w = (mark_w * 0.4).max(1.0);
            let base = if coop && n.player > 0 { noteskin::player_color(n.player) } else { arrow_color(chart, n.col as usize) };
            let c = if n.kind == NoteKind::Roll { Color32::from_rgb(90, 200, 110) } else { base };
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(cx - w * 0.5, ya.min(yb)), pos2(cx + w * 0.5, ya.max(yb))),
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 100),
            );
        }
        for n in chart.notes.iter().filter(|n| (n.col as usize) < num_cols) {
            let p = axis(inp, n.row);
            if !visible(p, p) {
                continue;
            }
            let y = map.y_of(p);
            let cx = lane_cx(n.col as usize);
            let c = match n.kind {
                NoteKind::Mine => Color32::from_rgb(150, 60, 60),
                NoteKind::Special(_) | NoteKind::AutoKeysound => Color32::from_rgb(150, 100, 200),
                _ if coop && n.player > 0 => noteskin::player_color(n.player),
                _ => arrow_color(chart, n.col as usize),
            };
            let c = if n.fake { Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 90) } else { c };
            // Las minas, más angostas para distinguirlas.
            let w = if n.kind == NoteKind::Mine { mark_w * 0.5 } else { mark_w };
            mesh.add_colored_rect(Rect::from_min_max(pos2(cx - w * 0.5, y - half_h), pos2(cx + w * 0.5, y + half_h)), c);
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    if inp.tempo_marks {
        draw_tempo_marks(painter, &map, inp, inp.timing, &geom, (content_top, content_bot));
    }

    // Cursor.
    let yc = map.y_of(inp.cursor);
    painter.line_segment([pos2(rect.left(), yc), pos2(rect.right(), yc)], Stroke::new(1.0f32, Color32::from_rgb(240, 220, 90)));

    // Recuadro de la vista actual.
    if let Some((v0, v1)) = inp.view {
        let (y0, y1) = (map.y_of(v0), map.y_of(v1));
        let (mut top, mut bot) = (y0.min(y1), y0.max(y1));
        if bot - top < MIN_VIEW_H {
            // Alto mínimo, anclado al inicio de la vista (igual que el cálculo del desplazamiento).
            if inp.reverse {
                top = bot - MIN_VIEW_H;
            } else {
                bot = top + MIN_VIEW_H;
            }
        }
        let r = Rect::from_min_max(pos2(rect.left() + 1.0, top), pos2(rect.right() - 1.0, bot));
        painter.rect_filled(r, 2.0, Color32::from_white_alpha(45));
        painter.rect_stroke(r, 2.0, Stroke::new(2.0f32, Color32::from_rgba_unmultiplied(255, 255, 255, 235)), egui::StrokeKind::Inside);
    }

    // Degradado en los bordes cuando hay más chart arriba / abajo.
    if content > panel {
        let more_before = offset > 0.5;
        let more_after = offset < content - panel - 0.5;
        let (top_more, bot_more) = if inp.reverse { (more_after, more_before) } else { (more_before, more_after) };
        let fade = |edge: f32, inward: f32| {
            let mut m = Mesh::default();
            let r = Rect::from_min_max(pos2(rect.left(), edge.min(inward)), pos2(rect.right(), edge.max(inward)));
            let dark = Color32::from_rgba_unmultiplied(14, 14, 18, 220);
            let clear = Color32::from_rgba_unmultiplied(14, 14, 18, 0);
            let (ct, cb) = if edge < inward { (dark, clear) } else { (clear, dark) };
            m.colored_vertex(r.left_top(), ct);
            m.colored_vertex(r.right_top(), ct);
            m.colored_vertex(r.right_bottom(), cb);
            m.colored_vertex(r.left_bottom(), cb);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(m));
        };
        if top_more {
            fade(rect.top(), rect.top() + 14.0);
        }
        if bot_more {
            fade(rect.bottom(), rect.bottom() - 14.0);
        }
    }
    map
}

fn arrow_color(chart: &Chart, col: usize) -> Color32 {
    noteskin::arrow_color(chart.style.arrows.get(col).copied().unwrap_or(Arrow::Generic))
}

/// Media ventana (s) con la que se cuentan las notas por segundo de la densidad.
const DENSITY_WINDOW_SECS: f64 = 1.0;
/// Cada cuánto (s) se mide la densidad para buscar su máximo.
const DENSITY_MAX_STEP_SECS: f64 = 0.1;

/// Momentos (s) de las pisadas del chart, en orden: sin minas, fakes, notas especiales ni
/// notas dentro de warps o fakes (no se evalúan), y un salto cuenta como una sola pisada.
fn step_times(inp: &MinimapInput) -> Vec<f64> {
    let mut rows: Vec<(u8, i32)> = inp
        .chart
        .notes
        .iter()
        .filter(|n| !n.fake && !matches!(n.kind, NoteKind::Mine | NoteKind::Special(_) | NoteKind::AutoKeysound))
        .filter(|n| !inp.timing.is_unjudgable(n.row))
        .map(|n| (n.player, n.row))
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let mut times: Vec<f64> = rows.iter().map(|&(_, r)| inp.table.time_at_row(r)).collect();
    times.sort_by(f64::total_cmp);
    times
}

/// Notas por segundo alrededor del momento `t`: cada pisada a menos de
/// `DENSITY_WINDOW_SECS` pesa según lo cerca que esté (un triángulo), así la curva sale suave y
/// una nota por beat a 120 BPM da 2. Se mide en el tiempo, no en el eje del minimapa: no cambia
/// con la vista (por tiempo, por filas o de juego) ni con los warps, stops o scrolls.
fn nps_at(times: &[f64], t: f64) -> f64 {
    let w = DENSITY_WINDOW_SECS;
    let first = times.partition_point(|&x| x <= t - w);
    times[first..].iter().take_while(|&&x| x < t + w).map(|&x| 1.0 - (x - t).abs() / w).sum::<f64>() / w
}

/// Máximo de notas por segundo del chart, medido cada `DENSITY_MAX_STEP_SECS` (no depende de
/// la vista ni del zoom del minimapa, así los colores no cambian).
fn max_nps(times: &[f64]) -> f64 {
    let (Some(&first), Some(&last)) = (times.first(), times.last()) else { return 0.0 };
    let n = (((last - first) / DENSITY_MAX_STEP_SECS).ceil() as usize).min(1_000_000);
    (0..=n).map(|i| nps_at(times, first + i as f64 * DENSITY_MAX_STEP_SECS)).fold(0.0, f64::max)
}

/// Barras de densidad (notas por segundo) entre las x de `body`, en cubetas de 2 px desde el
/// inicio del chart. La escala de color es la del chart completo, así no cambia al desplazarse.
fn draw_density(painter: &Painter, map: &MinimapMap, inp: &MinimapInput, body: (f32, f32)) {
    let inner = map.rect;
    let times = step_times(inp);
    let max = max_nps(&times);
    if max <= 0.0 {
        return;
    }
    // Sólo las cubetas visibles, de una grilla fija desde el inicio del chart.
    let (origin, end) = inp.range;
    let unit = (2.0 / map.scale).max(1e-9);
    let (pa, pb) = (map.p_of(inner.top()), map.p_of(inner.bottom()));
    let (p_min, p_max) = (pa.min(pb).max(origin), pa.max(pb).min(end));
    let (i0, i1) = (((p_min - origin) / unit).floor() as i64, ((p_max - origin) / unit).ceil() as i64);
    let mut mesh = Mesh::default();
    for i in i0.max(0)..i1.min(i0.max(0) + 100_000) {
        let a = origin + i as f64 * unit;
        let center = a + unit * 0.5;
        // En el eje por filas, dentro de un warp o un fake no hay notas que se evalúen.
        if !inp.time_axis && inp.timing.is_unjudgable(crate::simfile::timing::beat_to_row(center)) {
            continue;
        }
        let t = if inp.time_axis { center } else { inp.table.time_at_beat(center) };
        let v = nps_at(&times, t);
        if v <= 0.0 {
            continue;
        }
        let (ya, yb) = (map.y_of(a), map.y_of(a + unit));
        let k = (v / max).min(1.0) as f32;
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(body.0, ya.min(yb)), pos2(body.0 + k * (body.1 - body.0), ya.max(yb))),
            density_color(k),
        );
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.text(
        pos2(inner.right(), inner.top()),
        Align2::RIGHT_TOP,
        format!("máx {:.1} NPS", max),
        FontId::proportional(10.0),
        Color32::from_white_alpha(200),
    );
}

/// Dónde van las marcas de tempo: x de la franja izquierda y de la derecha, y entre qué x van
/// las zonas de gimmicks (los carriles, o las barras de densidad).
struct TempoGeom {
    left_x: f32,
    right_x: f32,
    body: (f32, f32),
}

/// Cambios de tempo que se marcan en el minimapa, en orden de dibujo (primero los BPM, que
/// pueden ser muchos, así los gimmicks quedan encima): los BPM, speeds y scrolls que cambian
/// algo (no el BPM inicial ni un valor igual al anterior) y los stops, delays, warps y fakes.
fn tempo_marks(td: &TimingData) -> Vec<(i32, SegKind)> {
    let mut out = Vec::new();
    // Sólo cuando el valor cambia respecto del anterior (en orden de fila).
    let mut changes = |mut items: Vec<(i32, f64)>, start: Option<f64>, kind: SegKind| {
        items.sort_by_key(|i| i.0);
        let mut prev = start;
        for (row, v) in items {
            if prev.is_some_and(|p| (p - v).abs() > 1e-6) {
                out.push((row, kind));
            }
            prev = Some(v);
        }
    };
    changes(td.bpms.iter().map(|s| (s.row, s.bpm)).collect(), None, SegKind::Bpm);
    changes(td.speeds.iter().map(|s| (s.row, s.ratio)).collect(), Some(1.0), SegKind::Speed);
    changes(td.scrolls.iter().map(|s| (s.row, s.ratio)).collect(), Some(1.0), SegKind::Scroll);
    out.extend(td.stops.iter().filter(|s| s.seconds != 0.0).map(|s| (s.row, SegKind::Stop)));
    out.extend(td.delays.iter().filter(|s| s.seconds != 0.0).map(|s| (s.row, SegKind::Delay)));
    out.extend(td.warps.iter().filter(|s| s.beats > 0.0).map(|s| (s.row, SegKind::Warp)));
    out.extend(td.fakes.iter().filter(|s| s.beats > 0.0).map(|s| (s.row, SegKind::Fake)));
    out
}

/// Zonas de warps y fakes (y de stops y delays en la vista por tiempo) entre las x de `body`,
/// como las bandas del notefield.
fn draw_gimmick_zones(painter: &Painter, map: &MinimapMap, inp: &MinimapInput, td: &TimingData, body: (f32, f32)) {
    let rows_of = |beats: f64| (beats * ROWS_PER_BEAT as f64).round() as i32;
    let mut mesh = Mesh::default();
    let mut band = |a: f64, b: f64, color: Color32| {
        let (ya, yb) = (map.y_of(a), map.y_of(b));
        let (top, bot) = (ya.min(yb).max(map.rect.top()), ya.max(yb).min(map.rect.bottom()));
        // Las que no llegan a un píxel quedan sólo como marca en la franja.
        if bot - top >= 1.0 {
            mesh.add_colored_rect(Rect::from_min_max(pos2(body.0, top), pos2(body.1, bot)), with_alpha(color, 0.22));
        }
    };
    for w in td.warps.iter().filter(|w| w.beats > 0.0) {
        band(axis(inp, w.row), axis(inp, w.row + rows_of(w.beats)), WARP_COLOR);
    }
    for f in td.fakes.iter().filter(|f| f.beats > 0.0) {
        band(axis(inp, f.row), axis(inp, f.row + rows_of(f.beats)), FAKE_COLOR);
    }
    if inp.time_axis {
        // Un delay ocurre antes de la nota; un stop, después.
        for s in &td.stops {
            let t = inp.table.time_at_row(s.row);
            band(t, t + s.seconds, STOP_COLOR);
        }
        for d in &td.delays {
            let t = inp.table.time_at_row(d.row);
            band(t - d.seconds, t, DELAY_COLOR);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Franjas de tempo a los lados de los carriles: una marca por cada cambio (con el color de
/// su caja en el notefield), los tramos de #SCROLLS coloreados según el ratio y las
/// transiciones de #SPEEDS.
fn draw_tempo_marks(painter: &Painter, map: &MinimapMap, inp: &MinimapInput, td: &TimingData, g: &TempoGeom, content: (f32, f32)) {
    let strip = |x: f32| Rect::from_min_max(pos2(x, content.0), pos2(x + TEMPO_STRIP_W, content.1));
    let (left, right) = (strip(g.left_x), strip(g.right_x));
    let (top, bottom) = (map.rect.top(), map.rect.bottom());
    // Tramo vertical de una franja entre dos posiciones del eje (recortado al panel).
    let span = |x0: f32, x1: f32, a: f64, b: f64| {
        let (ya, yb) = (map.y_of(a), map.y_of(b));
        let (y0, y1) = (ya.min(yb).max(top), ya.max(yb).min(bottom));
        (y1 > y0).then(|| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1.max(y0 + 1.0))))
    };
    let mut mesh = Mesh::default();
    mesh.add_colored_rect(left, Color32::from_white_alpha(6));
    mesh.add_colored_rect(right, Color32::from_white_alpha(6));

    // Scrolls: cada tramo hasta el cambio siguiente (o el final del chart).
    let mut scrolls: Vec<(i32, f64)> = td.scrolls.iter().map(|s| (s.row, s.ratio)).collect();
    scrolls.sort_by_key(|s| s.0);
    for (i, &(row, ratio)) in scrolls.iter().enumerate() {
        let Some(color) = scroll_color(ratio) else { continue };
        let end = scrolls.get(i + 1).map(|s| axis(inp, s.0)).unwrap_or(inp.range.1);
        if let Some(r) = span(right.left(), right.right(), axis(inp, row), end) {
            mesh.add_colored_rect(r, color);
        }
    }
    // Transiciones de speeds: una línea por el borde de adentro de la franja derecha.
    for s in &td.speeds {
        let end = speed_end_row(inp.table, s);
        if end > s.row {
            if let Some(r) = span(right.left(), right.left() + 1.5, axis(inp, s.row), axis(inp, end)) {
                mesh.add_colored_rect(r, SPEED_COLOR);
            }
        }
    }
    // Una marca por cambio, que entra un poco en la separación con los carriles para que se
    // vea también sobre un tramo de scroll.
    for (row, kind) in tempo_marks(td) {
        let y = map.y_of(axis(inp, row));
        if y < top - 1.0 || y > bottom + 1.0 {
            continue;
        }
        let (x0, x1) = if kind.left_side() { (left.left(), left.right() + TEMPO_STRIP_GAP) } else { (right.left() - TEMPO_STRIP_GAP, right.right()) };
        mesh.add_colored_rect(Rect::from_min_max(pos2(x0, y - 1.0), pos2(x1, y + 1.0)), seg_color(kind));
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Texto con los cambios de tempo marcados cerca de la altura `y` del minimapa (para mostrarlo
/// con el mouse encima), una línea por fila; `None` si no hay ninguno.
pub fn tempo_hover_text(map: &MinimapMap, inp: &MinimapInput, y: f32) -> Option<String> {
    if !inp.tempo_marks {
        return None;
    }
    let td = inp.timing;
    let (a, b) = (map.p_of(y - TEMPO_HOVER_PX), map.p_of(y + TEMPO_HOVER_PX));
    let (lo, hi) = (a.min(b), a.max(b));
    let marks: Vec<(i32, SegKind)> = tempo_marks(td).into_iter().filter(|&(row, _)| (lo..=hi).contains(&axis(inp, row))).collect();
    let row_min = marks.iter().map(|m| m.0).min()?;
    let row_max = marks.iter().map(|m| m.0).max()?;
    let mut rows: Vec<(i32, Vec<String>)> = Vec::new();
    let mut labels = segment_labels(td, row_min, row_max);
    labels.sort_by_key(|l| l.0);
    for (row, kind, text) in labels.into_iter().filter(|(row, kind, _)| marks.contains(&(*row, *kind))) {
        let text = if kind == SegKind::Bpm { format!("BPM {}", text) } else { text };
        match rows.last_mut() {
            Some((r, items)) if *r == row => items.push(text),
            _ => rows.push((row, vec![text])),
        }
    }
    let mut lines: Vec<String> = rows
        .iter()
        .take(TEMPO_HOVER_MAX)
        .map(|(row, items)| {
            let measure = row.div_euclid(ROWS_PER_MEASURE);
            let beat = row.rem_euclid(ROWS_PER_MEASURE) as f64 / ROWS_PER_BEAT as f64;
            format!("Compás {} · beat {:.3}: {}", measure, beat, items.join(" · "))
        })
        .collect();
    if rows.len() > TEMPO_HOVER_MAX {
        lines.push(format!("… y {} filas más (acerca el minimapa con Ctrl+rueda)", rows.len() - TEMPO_HOVER_MAX));
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::timing::{BpmSeg, ScrollSeg, SpeedSeg, StopSeg};
    use crate::simfile::timing::ROWS_PER_BEAT;

    #[test]
    fn ancho_completo() {
        // Con ese ancho, cada carril queda en su ancho máximo (el mismo cálculo que `draw`).
        for (cols, marks) in [(5, true), (6, true), (10, true), (10, false), (4, false)] {
            let side = if marks { TEMPO_STRIP_W + TEMPO_STRIP_GAP } else { 0.0 };
            let inner = full_width(cols, marks) - 2.0 * INNER_MARGIN.x;
            let lane_w = ((inner - 2.0 * side) / cols as f32).min(MAX_LANE_W);
            assert_eq!(lane_w, MAX_LANE_W);
        }
        assert_eq!(full_width(5, true), 5.0 * 14.0 + 12.0 + 8.0);
        assert_eq!(full_width(10, true), 160.0);
    }

    #[test]
    fn marca_solo_los_cambios() {
        let td = TimingData {
            bpms: vec![BpmSeg { row: 0, bpm: 150.0 }, BpmSeg { row: 192, bpm: 150.0 }, BpmSeg { row: 384, bpm: 75.0 }],
            speeds: vec![SpeedSeg { row: 0, ratio: 1.0, duration: 0.0, unit: 0 }, SpeedSeg { row: 96, ratio: 2.0, duration: 1.0, unit: 0 }],
            scrolls: vec![ScrollSeg { row: 48, ratio: 0.5 }, ScrollSeg { row: 0, ratio: 1.0 }],
            stops: vec![StopSeg { row: 240, seconds: 0.5 }, StopSeg { row: 288, seconds: 0.0 }],
            ..Default::default()
        };
        // El BPM inicial, uno igual al anterior, el speed y el scroll normales del inicio y
        // el stop de 0 s no se marcan.
        assert_eq!(
            tempo_marks(&td),
            vec![(384, SegKind::Bpm), (96, SegKind::Speed), (48, SegKind::Scroll), (240, SegKind::Stop)]
        );
    }

    #[test]
    fn texto_de_los_cambios_bajo_el_mouse() {
        let td = TimingData {
            bpms: vec![BpmSeg { row: 0, bpm: 150.0 }, BpmSeg { row: 384, bpm: 75.0 }],
            scrolls: vec![ScrollSeg { row: 384, ratio: 2.0 }],
            stops: vec![StopSeg { row: 432, seconds: 0.5 }],
            ..Default::default()
        };
        let table = TimingTable::new(&td);
        let chart = Chart::new(*crate::simfile::style::find("pump-single").unwrap());
        let inp = MinimapInput {
            chart: &chart,
            table: &table,
            time_axis: false,
            reverse: false,
            range: (0.0, 16.0),
            view: None,
            cursor: 0.0,
            selection: None,
            density: false,
            scale: Some(10.0),
            timing: &td,
            tempo_marks: true,
            loop_rows: None,
            preview: None,
            nav_view: None,
        };
        // 10 px por beat: el compás 2 (beat 8) está en y = 80 y el stop (beat 9) en y = 90.
        let m = MinimapMap { lo: 0.0, hi: 16.0, ..map(16.0, 10.0, 0.0) };
        let at_8 = tempo_hover_text(&m, &inp, 81.0).unwrap();
        assert_eq!(at_8, "Compás 2 · beat 0.000: BPM 75.000 · Scroll 2.00x");
        let both = tempo_hover_text(&MinimapMap { scale: 1.0, ..m }, &inp, 8.5).unwrap();
        assert_eq!(both.lines().count(), 2, "{}", both);
        assert!(tempo_hover_text(&m, &inp, 40.0).is_none());
        let sin_marcas = MinimapInput { tempo_marks: false, ..inp };
        assert!(tempo_hover_text(&m, &sin_marcas, 81.0).is_none());
    }

    fn map(content_units: f64, scale: f64, offset: f64) -> MinimapMap {
        MinimapMap {
            rect: Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 500.0)),
            lo: 0.0,
            hi: content_units,
            scale,
            offset,
            reverse: false,
        }
    }

    #[test]
    fn y_and_p_are_inverse() {
        let m = map(300.0, 10.0, 1234.0);
        for p in [0.0, 50.5, 123.4, 299.0] {
            assert!((m.p_of(m.y_of(p)) - p).abs() < 1e-3);
        }
    }

    #[test]
    fn pointer_reaches_both_ends() {
        // Canción de 300 s a 10 px/s (3000 px) en un panel de 500 px; vista de 3 s.
        let m = map(300.0, 10.0, 0.0);
        let view = Some((10.0, 13.0));
        let cursor = 11.0; // receptores 1 s después del inicio de la vista
        let top = m.cursor_for_pointer(0.0, view, cursor);
        let bottom = m.cursor_for_pointer(500.0, view, cursor);
        assert!((top - 1.0).abs() < 1e-9, "{}", top); // vista en 0..3
        assert!((bottom - 298.0).abs() < 1e-9, "{}", bottom); // vista en 297..300
    }

    #[test]
    fn pointer_reaches_chart_start_and_end() {
        // Vista de 3 s con los receptores 1 s después de su inicio: el eje va de -1 (vista con
        // el cursor en 0) a 302 (vista con el cursor en 300).
        let view = Some((10.0, 13.0));
        let (lo, hi) = axis_range((0.0, 300.0), view, 11.0);
        assert!((lo + 1.0).abs() < 1e-9 && (hi - 302.0).abs() < 1e-9, "{} {}", lo, hi);
        // Canción larga (se desplaza): el tope y el fondo llevan el cursor al inicio y al final.
        let m = MinimapMap { lo, hi, ..map(300.0, 10.0, 0.0) };
        let top = m.cursor_for_pointer(0.0, view, 11.0);
        let bottom = m.cursor_for_pointer(500.0, view, 11.0);
        assert!(top.abs() < 1e-9, "tope: {}", top);
        assert!((bottom - 300.0).abs() < 1e-9, "fondo: {}", bottom);
        // Canción corta (cabe en el panel): en los bordes el cursor llega al menos al inicio y
        // al final (después se ajusta a esos límites).
        let (lo, hi) = axis_range((0.0, 30.0), view, 11.0);
        let m = MinimapMap { lo, hi, ..map(0.0, 500.0 / (hi - lo), 0.0) };
        assert!(m.cursor_for_pointer(0.0, view, 11.0) <= 0.0);
        assert!(m.cursor_for_pointer(500.0, view, 11.0) >= 30.0);
        // Sin vista, el eje es el del chart.
        assert_eq!(axis_range((0.0, 300.0), None, 5.0), (0.0, 300.0));
    }

    #[test]
    fn densidad_en_notas_por_segundo_sin_picos_en_los_warps() {
        // Una nota por beat a 120 BPM = 2 notas por segundo; un warp de 4 beats en el beat 32.
        let td = TimingData {
            bpms: vec![BpmSeg { row: 0, bpm: 120.0 }],
            warps: vec![crate::simfile::timing::WarpSeg { row: 32 * ROWS_PER_BEAT, beats: 4.0 }],
            ..Default::default()
        };
        let table = TimingTable::new(&td);
        let mut chart = Chart::new(*crate::simfile::style::find("pump-single").unwrap());
        chart.notes = (0..64).map(|b| crate::simfile::notes::Note::new(b * ROWS_PER_BEAT, (b % 5) as u8, NoteKind::Tap)).collect();
        let inp = MinimapInput {
            chart: &chart,
            table: &table,
            time_axis: false,
            reverse: false,
            range: (0.0, 64.0),
            view: None,
            nav_view: None,
            cursor: 0.0,
            selection: None,
            density: true,
            scale: None,
            timing: &td,
            tempo_marks: false,
            loop_rows: None,
            preview: None,
        };
        let times = step_times(&inp);
        // Las 3 notas dentro del warp (beats 33 a 35) no cuentan.
        assert_eq!(times.len(), 61);
        assert!((nps_at(&times, 5.0) - 2.0).abs() < 1e-9);
        assert!((nps_at(&times, 5.2) - 2.0).abs() < 1e-9);
        // Sin picos: el máximo es 3, donde la nota del inicio del warp y la que sigue al warp
        // caen en el mismo momento (como un salto), más las dos vecinas a medio segundo.
        let max = max_nps(&times);
        assert!((max - 3.0).abs() < 1e-9, "{}", max);
        assert_eq!(nps_at(&[], 1.0), 0.0);
        assert_eq!(max_nps(&[]), 0.0);
    }

    #[test]
    fn short_chart_does_not_scroll() {
        // 30 s a 10 px/s = 300 px: cabe en el panel; el click va directo a esa posición.
        let m = map(30.0, 10.0, 0.0);
        let c = m.cursor_for_pointer(100.0, Some((0.0, 2.0)), 0.5);
        // Vista de 2 s = 20 px, centrada en y=100 => empieza en 90 px = 9 s; el cursor va 0.5 s después.
        assert!((c - 9.5).abs() < 1e-9, "{}", c);
    }
}
