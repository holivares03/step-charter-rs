//! Estimador de nivel para charts de pump (single y double).
//!
//! Como el de ArrowVortex, mira qué tan intensos son los trozos más difíciles del chart (los
//! segundos con más pisadas), pero está entrenado con los charts oficiales de pump (de 1st a
//! Phoenix 2) en vez de con los de ITG. Además de la densidad usa medidas propias de pump: saltos,
//! taps con un hold apretado, cuánto se mueven los pies, cruces, giros (un pie delante del otro),
//! jacks y, en double, los cambios de pad y el ancho que se usa. Los cruces y los giros salen de
//! la forma de pisar más cómoda que encuentra `feet`. Las pisadas son las de
//! `analysis::pressed_notes`: los holds seguidos en un panel cuentan una vez.
//!
//! El modelo es una suma de tramos rectos por medida (un modelo aditivo con bisagras), con un
//! juego de pesos para single y otro para double. Los calcula la prueba `entrenar_estimador`
//! (ignorada: necesita la biblioteca de canciones), que también mide la precisión. Como Phoenix
//! pone más nivel que las versiones viejas a igual chart, el entrenamiento aprende un ajuste por
//! época y los pesos estiman en la escala de Phoenix.
//!
//! `docs/estimador-nivel.png` lo explica con un ejemplo (fuente: `docs/estimador-nivel.html`): si
//! cambian las medidas o los pesos, hay que actualizarla.

use crate::analysis::{judged, pressed_notes};
use crate::simfile::notes::NoteKind;
use crate::simfile::timing::{TimingData, TimingTable};
use crate::simfile::Chart;

/// Cuántas medidas usa el modelo (con el término constante).
const N: usize = 62;

/// Los tipos de chart que se estiman.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Single,
    Double,
}

impl Kind {
    /// Single o double de pump (no Performance, co-op, half-double ni dance).
    pub fn of(chart: &Chart) -> Option<Kind> {
        match chart.style.id {
            "pump-single" => Some(Kind::Single),
            "pump-double" => Some(Kind::Double),
            _ => None,
        }
    }
}

/// Nivel estimado en la escala de Phoenix, con decimales (de 1 a 28). `None` si el chart no es
/// single ni double de pump o tiene menos de dos pisadas.
pub fn estimate(chart: &Chart, timing: &TimingData, table: &TimingTable) -> Option<f64> {
    let kind = Kind::of(chart)?;
    let f = features(chart, timing, table)?;
    Some(predict(weights(kind), &f))
}

fn weights(kind: Kind) -> &'static [f64; N] {
    match kind {
        Kind::Single => &SINGLE,
        Kind::Double => &DOUBLE,
    }
}

fn predict(w: &[f64], f: &[f64]) -> f64 {
    f.iter().zip(w).map(|(a, b)| a * b).sum::<f64>().clamp(1.0, 28.0)
}

/// Una fila con pisadas: su fila, su momento (s) y sus columnas.
struct Row {
    row: i32,
    t: f64,
    cols: Vec<u8>,
}

/// Posición (x, y) de un panel en la pad: en single, abajo a la izquierda (0, 0), arriba a la
/// izquierda (0, 2), centro (1, 1), arriba a la derecha (2, 2) y abajo a la derecha (2, 0); el
/// segundo pad de double va 3 más a la derecha.
fn panel_pos(col: u8) -> (f64, f64) {
    let (x, y) = [(0.0, 0.0), (0.0, 2.0), (1.0, 1.0), (2.0, 2.0), (2.0, 0.0)][(col % 5) as usize];
    (x + 3.0 * (col / 5) as f64, y)
}

/// El centro de los paneles de una fila.
fn center(r: &Row) -> (f64, f64) {
    let n = r.cols.len() as f64;
    let (x, y) = r.cols.iter().map(|&c| panel_pos(c)).fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    (x / n, y / n)
}

/// Trozos de un segundo o un poco más, como en ArrowVortex: cada uno va de la fila `a` a la `b`
/// (sin incluirla) y dura de `t[a]` a `t[b]`. Lo que queda al final no cuenta.
fn chunks(rows: &[Row]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut a = 0;
    for (b, r) in rows.iter().enumerate() {
        if r.t > rows[a].t + 1.0 {
            out.push((a, b));
            a = b;
        }
    }
    out
}

/// Promedio de los `k` valores más altos, o 0 si hay menos de `k` (un chart corto).
fn densest(values: &[f64], k: usize) -> f64 {
    if values.len() < k {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| b.total_cmp(a));
    v[..k].iter().sum::<f64>() / k as f64
}

/// `x` y, por cada nodo, lo que `x` lo pasa: así el modelo es recto por tramos en `x`.
fn hinge(out: &mut Vec<f64>, x: f64, knots: &[f64]) {
    out.push(x);
    out.extend(knots.iter().map(|&k| (x - k).max(0.0)));
}

/// 1 en las filas que se pisan mientras otro panel tiene un hold apretado (entre la cabeza y la
/// cola), 0 en las demás.
fn holding(chart: &Chart, timing: &TimingData, rows: &[Row]) -> Vec<f64> {
    let mut holds: Vec<(i32, i32, u8)> = chart
        .notes
        .iter()
        .filter(|n| judged(n, timing) && matches!(n.kind, NoteKind::Hold | NoteKind::Roll) && n.end_row > n.row)
        .map(|n| (n.row, n.end_row, n.col))
        .collect();
    holds.sort_unstable();
    let (mut next, mut active) = (0, Vec::<(i32, u8)>::new());
    rows.iter()
        .map(|r| {
            while next < holds.len() && holds[next].0 < r.row {
                active.push((holds[next].1, holds[next].2));
                next += 1;
            }
            active.retain(|&(end, _)| end > r.row);
            f64::from(u8::from(active.iter().any(|&(_, col)| !r.cols.contains(&col))))
        })
        .collect()
}

/// Cruces, giros y jacks (1 en esas filas de los tramos rápidos, a 0.3 s o menos de la anterior).
/// Busca la forma de pisar que menos cuesta. Cada pisada cuesta según hacia dónde mira el cuerpo
/// (la dirección del pie izquierdo al derecho): nada mirando al frente o en diagonal (hasta 45°),
/// 0.5 con un pie delante del otro (giro, 90°) y 1 o más con los pies cruzados. Pisar dos paneles
/// seguidos con el mismo pie en un tramo rápido, sin un hold apretado, cuesta `DOUBLE`: así un
/// cambio de pie no hace que todo lo que sigue cuente como cruzado. Los saltos se pisan con el
/// izquierdo en el panel de más a la izquierda y el derecho en el de más a la derecha. Un jack es
/// el mismo panel dos veces seguidas.
fn feet(rows: &[Row], hold: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    const FAST: f64 = 0.3;
    const DOUBLE: f64 = 2.5;
    let n = rows.len();
    // Estado: panel de cada pie (`none` si todavía no pisó) y el último pie que pisó (0 izquierdo,
    // 1 derecho, 2 los dos).
    let none = rows.iter().flat_map(|r| r.cols.iter()).map(|&c| c as usize + 1).max().unwrap_or(0);
    let p = none + 1;
    let states = p * p * 3;
    let id = |l: usize, r: usize, last: usize| (l * p + r) * 3 + last;
    // Ángulo (0 a 180°) entre el frente y la dirección del pie izquierdo al derecho.
    let angle = |l: usize, r: usize| -> f64 {
        if l == none || r == none || l == r {
            return 0.0;
        }
        let (a, b) = (panel_pos(l as u8), panel_pos(r as u8));
        (b.1 - a.1).atan2(b.0 - a.0).abs().to_degrees()
    };
    let pose: Vec<f64> = (0..p * p).map(|i| ((angle(i / p, i % p) - 45.0) / 90.0).max(0.0)).collect();
    let fast = |k: usize| k > 0 && rows[k].t - rows[k - 1].t <= FAST;

    let mut cost = vec![f64::INFINITY; states];
    cost[id(none, none, 2)] = 0.0;
    let mut from = vec![0u16; n * states];
    for (k, r) in rows.iter().enumerate() {
        let mut next = vec![f64::INFINITY; states];
        let mut relax = |to: usize, s: usize, v: f64| {
            if v < next[to] {
                next[to] = v;
                from[k * states + to] = s as u16;
            }
        };
        if r.cols.len() >= 2 {
            let by_x = |a: &&u8, b: &&u8| panel_pos(**a).0.total_cmp(&panel_pos(**b).0).then(a.cmp(b));
            let l = *r.cols.iter().min_by(by_x).unwrap_or(&0) as usize;
            let rt = *r.cols.iter().max_by(by_x).unwrap_or(&0) as usize;
            let to = id(l, rt, 2);
            for (s, &c) in cost.iter().enumerate().filter(|(_, c)| c.is_finite()) {
                relax(to, s, c + pose[l * p + rt]);
            }
        } else {
            let col = r.cols[0] as usize;
            for (s, &c) in cost.iter().enumerate().filter(|(_, c)| c.is_finite()) {
                let (l, rt, last) = (s / 3 / p, s / 3 % p, s % 3);
                for foot in 0..2 {
                    let (nl, nr, prev) = if foot == 0 { (col, rt, l) } else { (l, col, rt) };
                    let mut v = c + pose[nl * p + nr];
                    if fast(k) && last == foot && prev != col && hold[k] == 0.0 {
                        v += DOUBLE;
                    }
                    relax(id(nl, nr, foot), s, v);
                }
            }
        }
        cost = next;
    }

    let (mut cross, mut twist, mut jack) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    let mut s = (0..states).min_by(|&a, &b| cost[a].total_cmp(&cost[b])).unwrap_or(0);
    for k in (0..n).rev() {
        if fast(k) && rows[k].cols.len() == 1 {
            let a = angle(s / 3 / p, s / 3 % p);
            if rows[k - 1].cols.len() == 1 && rows[k - 1].cols[0] == rows[k].cols[0] {
                jack[k] = 1.0;
            } else if a > 100.0 {
                cross[k] = 1.0;
            } else if a > 60.0 {
                twist[k] = 1.0;
            }
        }
        s = from[k * states + s] as usize;
    }
    (cross, twist, jack)
}

/// Las medidas del chart que usa el modelo (con topes, para que los gimmicks de cientos de notas
/// en un instante no se disparen). `None` con menos de dos pisadas.
fn features(chart: &Chart, timing: &TimingData, table: &TimingTable) -> Option<Vec<f64>> {
    let mut rows: Vec<Row> = Vec::new();
    for n in pressed_notes(chart, timing) {
        match rows.last_mut() {
            Some(r) if r.row == n.row => r.cols.push(n.col),
            _ => rows.push(Row { row: n.row, t: table.time_at_row(n.row), cols: vec![n.col] }),
        }
    }
    if rows.len() < 2 {
        return None;
    }
    let n = rows.len();
    // Por fila: notas, salto, tap con un hold apretado, movimiento, cambio de pad, cruce y jack.
    let notes: Vec<f64> = rows.iter().map(|r| r.cols.len() as f64).collect();
    let jump: Vec<f64> = rows.iter().map(|r| f64::from(u8::from(r.cols.len() >= 2))).collect();
    let hold = holding(chart, timing, &rows);
    let (mut moves, mut switch) = (vec![0.0; n], vec![0.0; n]);
    for k in 1..n {
        let (a, b) = (center(&rows[k - 1]), center(&rows[k]));
        moves[k] = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        switch[k] = f64::from(u8::from((a.0 - 2.5) * (b.0 - 2.5) < 0.0));
    }
    let (cross, twist, jack) = feet(&rows, &hold);

    // Lo mismo por segundo en cada trozo, y el ancho de pad que se usa en cada trozo.
    let ch = chunks(&rows);
    let rate = |w: &[f64]| -> Vec<f64> { ch.iter().map(|&(a, b)| w[a..b].iter().sum::<f64>() / (rows[b].t - rows[a].t)).collect() };
    let steps = rate(&vec![1.0; n]);
    let (notes_s, jump_s, hold_s, moves_s) = (rate(&notes), rate(&jump), rate(&hold), rate(&moves));
    let (switch_s, cross_s, jack_s, twist_s) = (rate(&switch), rate(&cross), rate(&jack), rate(&twist));
    let span: Vec<f64> = ch
        .iter()
        .map(|&(a, b)| {
            let xs = rows[a..b].iter().flat_map(|r| r.cols.iter().map(|&c| panel_pos(c).0));
            let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
            hi - lo
        })
        .collect();
    let share = |w: &[f64]| w.iter().sum::<f64>() / n as f64;
    let top = |v: &[f64], k: usize, max: f64| densest(v, k).min(max);

    let mut f = Vec::with_capacity(N);
    f.push(1.0);
    hinge(&mut f, top(&steps, 7, 20.0), &[2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0]);
    hinge(&mut f, top(&steps, 22, 20.0), &[2.0, 4.0, 6.0, 8.0, 10.0, 12.0]);
    hinge(&mut f, top(&steps, 2, 20.0), &[4.0, 8.0, 12.0, 16.0]);
    hinge(&mut f, top(&notes_s, 7, 30.0), &[6.0, 10.0, 14.0, 18.0]);
    f.push(share(&jump));
    f.push(share(&hold));
    hinge(&mut f, top(&moves_s, 7, 30.0), &[4.0, 8.0, 12.0]);
    hinge(&mut f, top(&moves_s, 22, 30.0), &[4.0, 8.0]);
    f.push(top(&hold_s, 7, 20.0));
    f.push(top(&jump_s, 7, 20.0));
    f.push(top(&jump_s, 22, 20.0));
    f.push(share(&cross));
    f.push(share(&jack));
    hinge(&mut f, top(&cross_s, 7, 10.0), &[1.0, 2.0, 3.0]);
    f.push(top(&cross_s, 22, 10.0));
    f.push(top(&jack_s, 7, 10.0));
    f.push(top(&jack_s, 22, 10.0));
    hinge(&mut f, top(&switch_s, 7, 10.0), &[0.5, 1.0, 1.5]);
    f.push(top(&switch_s, 22, 10.0));
    hinge(&mut f, top(&span, 7, 5.0), &[2.0, 3.0, 4.0]);
    f.push(top(&span, 22, 5.0));
    f.push(share(&twist));
    hinge(&mut f, top(&twist_s, 7, 10.0), &[1.0, 2.0]);
    f.push(top(&twist_s, 22, 10.0));
    debug_assert_eq!(f.len(), N);
    Some(f)
}

// Pesos calculados por `entrenar_estimador` (en el orden de `features`).
#[rustfmt::skip]
const SINGLE: [f64; N] = [
     0.945522, -0.221369,  0.002247, -0.085191, -0.267982, -0.488791,  0.901370,  0.130833,
     0.129383,  0.666897,  0.294181, -0.030941, -0.736216,  0.109836, -0.147999, -0.027905,
     0.239930,  0.317606, -0.538724,  0.029780, -0.418207,  0.329708,  1.330597, -0.968942,
    -0.533399, -0.325926,  2.619978,  3.321639, -0.164007, -0.104120, -0.175240,  0.357134,
     0.365594, -0.052682, -0.059815,  0.091382, -0.162609,  0.029493,  1.099509,  0.777261,
     0.357565, -0.354739,  0.154314, -0.663272,  0.624315, -0.084986,  0.323002,  0.000000,
     0.000000,  0.000000,  0.000000,  0.000000, -0.020297,  0.000000,  0.000000,  0.000000,
     0.241470,  0.964439,  1.123267, -1.068369, -0.165979,  0.383107,
];
#[rustfmt::skip]
const DOUBLE: [f64; N] = [
     7.000301, -0.475894,  0.303078, -0.017183, -0.304340, -0.258669,  0.812224,  0.173545,
    -0.436252,  0.237298,  0.890404, -0.347116, -0.694347,  0.379671, -0.222087,  0.079225,
     0.026535,  0.423506, -0.494740, -0.040116, -0.194080,  0.486398,  0.780289, -0.663232,
    -0.431970, -0.397537,  1.854292,  4.174032, -0.477054,  0.303408, -0.065463,  0.157804,
    -0.440849,  0.875075, -0.128794,  0.047191,  0.015194, -0.076448,  0.513247,  0.448033,
     0.238894, -0.241979,  0.317284, -0.332502,  0.585423, -0.106701,  0.334889,  0.036280,
     0.194910,  0.468937, -0.821015, -0.006112, -0.376581, -0.054416,  0.647583, -0.159219,
     0.975179,  2.873153,  0.040121,  0.008774, -0.164999,  0.029947,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simfile::notes::Note;
    use crate::simfile::timing::{BpmSeg, ROWS_PER_BEAT};
    use std::path::{Path, PathBuf};

    /// Un chart de `secs` segundos a 150 BPM con `per_beat` notas por beat, que recorre `cols`.
    fn chart(style: &str, per_beat: i32, cols: &[u8], secs: f64) -> (Chart, TimingData) {
        let td = TimingData { bpms: vec![BpmSeg { row: 0, bpm: 150.0 }], ..Default::default() };
        let mut c = Chart::new(*crate::simfile::style::find(style).unwrap());
        let total = (secs * 150.0 / 60.0 * per_beat as f64) as i32;
        c.notes = (0..total).map(|i| Note::new(i * ROWS_PER_BEAT / per_beat, cols[i as usize % cols.len()], NoteKind::Tap)).collect();
        (c, td)
    }

    fn est(c: &(Chart, TimingData)) -> Option<f64> {
        estimate(&c.0, &c.1, &TimingTable::new(&c.1))
    }

    #[test]
    fn solo_single_y_double_de_pump() {
        assert!(est(&chart("pump-single", 2, &[0, 2, 4], 60.0)).is_some());
        assert!(est(&chart("pump-double", 2, &[0, 2, 4, 6], 60.0)).is_some());
        assert!(est(&chart("dance-single", 2, &[0, 1, 2, 3], 60.0)).is_none());
        assert!(est(&chart("pump-double-p", 2, &[0, 2, 4], 60.0)).is_none());
        assert!(est(&chart("pump-single", 2, &[0], 0.1)).is_none());
    }

    #[test]
    fn mas_rapido_es_mas_dificil() {
        for (style, cols) in [("pump-single", &[0u8, 2, 4, 2, 1, 3][..]), ("pump-double", &[0u8, 2, 4, 5, 7, 9, 7, 5][..])] {
            let levels: Vec<f64> = [1, 2, 4].iter().map(|&pb| est(&chart(style, pb, cols, 100.0)).unwrap()).collect();
            assert!(levels.windows(2).all(|w| w[0] + 1.0 < w[1]), "{} {:?}", style, levels);
            assert!(levels.iter().all(|l| (1.0..=28.0).contains(l)), "{} {:?}", style, levels);
        }
    }

    #[test]
    fn cruces_giros_y_jacks() {
        let row = |t: f64, col: u8| Row { row: 0, t, cols: vec![col] };
        // Izquierda abajo, derecha arriba, izquierda arriba: sin cruces. Luego el derecho va al
        // centro y el izquierdo abajo a la derecha (cruce), y otra vez abajo a la derecha (jack).
        let rows = [row(0.0, 0), row(0.2, 3), row(0.4, 1), row(0.6, 2), row(0.8, 4), row(1.0, 4)];
        let (cross, _, jack) = feet(&rows, &[0.0; 6]);
        assert_eq!(cross, vec![0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        assert_eq!(jack, vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        // Tras una pausa se puede cambiar de pie sin costo: no hay cruce.
        let rows = [row(0.0, 0), row(0.2, 2), row(1.0, 4), row(1.2, 0)];
        assert_eq!(feet(&rows, &[0.0; 4]).0, vec![0.0; 4]);
        // Un trino abajo, arriba a la izquierda y otro trino abajo: alternando, el segundo trino
        // iría cruzado; conviene un cambio de pie (arriba y abajo a la izquierda con el mismo pie).
        let cols = [0, 4, 0, 4, 1, 0, 4, 0, 4, 0, 4];
        let rows: Vec<Row> = cols.iter().enumerate().map(|(i, &c)| row(i as f64 * 0.15, c)).collect();
        assert_eq!(feet(&rows, &[0.0; 11]).0, vec![0.0; 11]);
        // Abajo izquierda, abajo derecha y arriba a la derecha: el izquierdo va arriba a la
        // derecha, delante del derecho (giro), mejor que pisar dos seguidas con el derecho.
        let rows = [row(0.0, 0), row(0.15, 4), row(0.3, 3)];
        let (cross, twist, _) = feet(&rows, &[0.0; 3]);
        assert_eq!((cross, twist), (vec![0.0; 3], vec![0.0, 0.0, 1.0]));
    }

    // ------------------------------------------------------------------------------------------
    // Entrenamiento
    // ------------------------------------------------------------------------------------------

    /// Los packs oficiales de pump con que se entrena (los demás de la biblioteca usan niveles de
    /// ITG o son de la comunidad), con su época: 0 hasta Fiesta, 1 XX y 2 Phoenix. A igual chart,
    /// Phoenix pone más nivel que las versiones viejas (alrededor de uno en los niveles medios), así
    /// que el modelo aprende un ajuste por época y estima en la escala de Phoenix.
    const PACKS: [(&str, usize); 8] = [
        ("04.1ST~PERFECT", 0),
        ("05.EXTRA~PREX 3", 0),
        ("06.EXCEED~ZERO", 0),
        ("07.NX~NXA", 0),
        ("08.FIESTA", 0),
        ("13.XX", 1),
        ("14.PHOENIX", 2),
        ("22-PHOENIX 2", 2),
    ];
    const PHOENIX: usize = 2;

    /// Las medidas con las marcas de época al final (XX y Phoenix).
    fn with_era(f: &[f64], era: usize) -> Vec<f64> {
        let mut v = f.to_vec();
        v.extend([f64::from(u8::from(era == 1)), f64::from(u8::from(era == PHOENIX))]);
        v
    }

    fn simfiles(dir: &Path) -> Vec<PathBuf> {
        let (mut files, mut stack) = (Vec::new(), vec![dir.to_path_buf()]);
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for p in rd.flatten().map(|e| e.path()) {
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ssc") || x.eq_ignore_ascii_case("sm")) {
                    files.push(p);
                }
            }
        }
        files.sort();
        files
    }

    /// Resuelve `a x = b` (eliminación de Gauss con pivoteo).
    fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
        let n = b.len();
        for c in 0..n {
            let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
            a.swap(c, p);
            b.swap(c, p);
            if a[c][c].abs() <= 1e-12 {
                continue;
            }
            let (pivot, pb) = (a[c].clone(), b[c]);
            for r in (0..n).filter(|&r| r != c) {
                let f = a[r][c] / pivot[c];
                for (x, p) in a[r][c..].iter_mut().zip(&pivot[c..]) {
                    *x -= f * p;
                }
                b[r] -= f * pb;
            }
        }
        (0..n).map(|i| if a[i][i].abs() > 1e-12 { b[i] / a[i][i] } else { 0.0 }).collect()
    }

    /// Mínimos cuadrados con pesos por muestra y un poco de ridge (no en la constante).
    fn ridge(x: &[&Vec<f64>], y: &[f64], wts: &[f64]) -> Vec<f64> {
        let d = x[0].len();
        let (mut a, mut b) = (vec![vec![0.0; d]; d], vec![0.0; d]);
        for ((xi, &yi), &w) in x.iter().zip(y).zip(wts) {
            for i in 0..d {
                b[i] += w * xi[i] * yi;
                for j in 0..d {
                    a[i][j] += w * xi[i] * xi[j];
                }
            }
        }
        for (i, row) in a.iter_mut().enumerate().skip(1) {
            row[i] += 1e-3 * x.len() as f64;
        }
        solve(a, b)
    }

    /// Ajuste robusto (Huber): los charts que el modelo no puede explicar (gimmicks) pesan menos.
    fn fit(x: &[&Vec<f64>], y: &[f64]) -> Vec<f64> {
        let mut wts = vec![1.0; x.len()];
        let mut w = ridge(x, y, &wts);
        for _ in 0..5 {
            for ((xi, &yi), wt) in x.iter().zip(y).zip(wts.iter_mut()) {
                let r = (yi - xi.iter().zip(&w).map(|(a, b)| a * b).sum::<f64>()).abs();
                *wt = if r <= 1.5 { 1.0 } else { 1.5 / r };
            }
            w = ridge(x, y, &wts);
        }
        w
    }

    /// Un chart de entrenamiento: su canción, su época, sus medidas (con la época) y su nivel.
    struct Sample {
        song: String,
        era: usize,
        f: Vec<f64>,
        meter: f64,
    }

    /// Grupo de la validación cruzada: por canción, para no medir con canciones vistas.
    fn fold(song: &str) -> usize {
        let h = song.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
        (h % 5) as usize
    }

    #[test]
    #[ignore]
    fn entrenar_estimador() {
        let root = std::env::var("STEPCHARTER_SONGS").unwrap_or_else(|_| "D:/XSanity/Songs".into());
        let mut samples: [Vec<Sample>; 2] = [Vec::new(), Vec::new()];
        for (pack, era) in PACKS {
            for path in simfiles(&Path::new(&root).join(pack)) {
                let Ok(song) = crate::simfile::load(&path) else { continue };
                let key = format!("{}/{}", pack, path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy());
                for (i, c) in song.charts.iter().enumerate() {
                    let meter = c.meter();
                    // Los charts UCS son de la comunidad; 50 y 99 son co-op.
                    if !(1..=28).contains(&meter) || c.get_or("DESCRIPTION").to_uppercase().contains("UCS") {
                        continue;
                    }
                    let Some(kind) = Kind::of(c) else { continue };
                    let td = song.chart_timing(i);
                    if let Some(f) = features(c, td, &TimingTable::new(td)) {
                        samples[kind as usize].push(Sample { song: key.clone(), era, f: with_era(&f, era), meter: meter as f64 });
                    }
                }
            }
        }
        for (s, name) in samples.iter().zip(["SINGLE", "DOUBLE"]) {
            let mut preds = vec![0.0; s.len()];
            for k in 0..5 {
                let train: Vec<&Sample> = s.iter().filter(|t| fold(&t.song) != k).collect();
                let x: Vec<&Vec<f64>> = train.iter().map(|t| &t.f).collect();
                let y: Vec<f64> = train.iter().map(|t| t.meter).collect();
                let w = fit(&x, &y);
                for (p, t) in preds.iter_mut().zip(s) {
                    if fold(&t.song) == k {
                        *p = predict(&w, &t.f);
                    }
                }
            }
            // Cada chart se mide en la escala de su época; la que usa la app es la de Phoenix.
            for (label, only_phoenix) in [("todos", false), ("Phoenix y Phoenix 2", true)] {
                let err: Vec<f64> = preds.iter().zip(s).filter(|(_, t)| !only_phoenix || t.era == PHOENIX).map(|(p, t)| p - t.meter).collect();
                let pct = |ok: &dyn Fn(f64) -> bool| err.iter().filter(|&&e| ok(e)).count() as f64 * 100.0 / err.len() as f64;
                eprintln!(
                    "{} ({}): {} charts · error medio {:.2} · sesgo {:+.2} · redondeado exacto {:.0} % · ±1 {:.0} % · ±2 {:.0} %",
                    name,
                    label,
                    err.len(),
                    err.iter().map(|e| e.abs()).sum::<f64>() / err.len() as f64,
                    err.iter().sum::<f64>() / err.len() as f64,
                    pct(&|e| e.round() == 0.0),
                    pct(&|e| e.abs() <= 1.0),
                    pct(&|e| e.abs() <= 2.0)
                );
            }
            // Los pesos de la app: el ajuste de Phoenix va sumado a la constante.
            let x: Vec<&Vec<f64>> = s.iter().map(|t| &t.f).collect();
            let y: Vec<f64> = s.iter().map(|t| t.meter).collect();
            let mut w = fit(&x, &y);
            w[0] += w[N + 1];
            let list: Vec<String> = w[..N].iter().map(|v| format!("{:.6}", v)).collect();
            eprintln!("const {}: [f64; N] = [{}];", name, list.join(", "));
        }
    }
}
