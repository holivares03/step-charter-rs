//! Snap del cursor: divisiones por compás de 192 filas (4 = negras, 16 = semicorcheas…).
//!
//! Sirve también para los snaps personalizados que no dividen 192 (20avos, 28avos…): como en
//! ArrowVortex (`View::snapRow`), la división `i` de un compás cae en la fila
//! `round(i × 192 / div)`. Para los snaps estándar eso da los múltiplos de `192 / div`.

use crate::simfile::timing::ROWS_PER_MEASURE;

/// Fila de la división `i` dentro de un compás (de 0 a `ROWS_PER_MEASURE`).
fn pos(div: i32, i: i32) -> i32 {
    (i as f64 * ROWS_PER_MEASURE as f64 / div as f64).round() as i32
}

/// Fila del snap siguiente (`forward`) o anterior, estrictamente después o antes de `row`.
pub fn step(row: i32, div: i32, forward: bool) -> i32 {
    let div = div.clamp(1, ROWS_PER_MEASURE);
    let r = if forward { row + 1 } else { row - 1 };
    let (measure, in_measure) = (r.div_euclid(ROWS_PER_MEASURE), r.rem_euclid(ROWS_PER_MEASURE));
    // Siempre hay una: la división 0 cae en la fila 0 y la última en ROWS_PER_MEASURE.
    let p = if forward {
        (0..=div).map(|i| pos(div, i)).find(|&p| p >= in_measure)
    } else {
        (0..=div).rev().map(|i| pos(div, i)).find(|&p| p <= in_measure)
    };
    measure * ROWS_PER_MEASURE + p.unwrap_or(0)
}

/// Fila del snap siguiente o anterior a una posición `exact` en filas, que puede caer entre
/// dos filas (el cursor tras reproducir). Si `exact` ya está en una fila del snap, pasa a
/// la siguiente.
pub fn step_from(exact: f64, div: i32, forward: bool) -> i32 {
    if forward {
        step((exact + 1e-6).floor() as i32, div, true)
    } else {
        step((exact - 1e-6).ceil() as i32, div, false)
    }
}

/// Fila del snap más cercana a `exact` (en filas). En un empate gana la de después.
pub fn closest(exact: f64, div: i32) -> i32 {
    let lo = step((exact + 1e-6).floor() as i32 + 1, div, false);
    let hi = step(lo, div, true);
    if exact - (lo as f64) < (hi as f64) - exact {
        lo
    } else {
        hi
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Snaps que dividen 192 (todos los de la lista menos 1/20).
    const DIVISORS: [i32; 10] = [4, 8, 12, 16, 24, 32, 48, 64, 96, 192];

    /// Posiciones de prueba: filas exactas y entre filas, también en el compás 0 y cruzando
    /// compases.
    fn positions() -> Vec<f64> {
        let mut v = Vec::new();
        for r in 0..420 {
            v.push(r as f64);
            v.push(r as f64 + 0.3);
            v.push(r as f64 + 0.5);
            v.push(r as f64 + 0.7);
        }
        v
    }

    /// Con los snaps estándar, el cursor se mueve exactamente como antes del snap
    /// personalizado (múltiplos de 192 / div).
    #[test]
    fn standard_snaps_match_the_old_formula() {
        for div in DIVISORS {
            let rows = (ROWS_PER_MEASURE / div) as f64;
            for exact in positions() {
                let cur = exact / rows;
                let next = (((cur + 1e-6).floor() + 1.0) * rows).round() as i32;
                let prev = (((cur - 1e-6).ceil() - 1.0) * rows).round() as i32;
                let near = ((exact / rows).round() * rows) as i32;
                assert_eq!(step_from(exact, div, true), next, "div {} desde {} adelante", div, exact);
                assert_eq!(step_from(exact, div, false), prev, "div {} desde {} atrás", div, exact);
                assert_eq!(closest(exact, div), near, "div {} cerca de {}", div, exact);
            }
        }
    }

    /// 20avos: 20 pasos por compás en filas redondeadas, y en 20 pasos se llega al compás
    /// siguiente (ida y vuelta).
    #[test]
    fn custom_snap_20() {
        let mut r = 0;
        let mut rows = vec![r];
        for _ in 0..20 {
            r = step(r, 20, true);
            rows.push(r);
        }
        assert_eq!(&rows[..6], &[0, 10, 19, 29, 38, 48]);
        assert_eq!(r, 192);
        for _ in 0..20 {
            r = step(r, 20, false);
        }
        assert_eq!(r, 0);
        // Desde fuera del snap: a la fila siguiente o anterior del snap.
        assert_eq!(step(12, 20, true), 19);
        assert_eq!(step(12, 20, false), 10);
        assert_eq!(closest(14.0, 20), 10);
        assert_eq!(closest(15.0, 20), 19);
        // También antes del beat 0 (filas negativas).
        assert_eq!(step(0, 20, false), -10);
    }
}
