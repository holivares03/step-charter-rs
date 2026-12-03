//! Waveform del notefield: picos del audio, ajustes (*Vista → Ajustes del waveform*), filtro de
//! frecuencias y dibujo.
//!
//! Sigue al waveform de ArrowVortex (`Editor/Waveform.cpp` y `Dialogs/WaveformSettings.cpp`):
//! colores de fondo, onda y filtro, presets *Vortex* y *DDReam*, luminancia uniforme o según la
//! amplitud, forma rectificada o con signo, suavizado de 1× a 4× y el filtro Butterworth de
//! orden 3, pasa altos o pasa bajos, con la misma relación entre la intensidad y la frecuencia
//! de corte. A diferencia de ArrowVortex, que dibuja un waveform por canal, aquí es uno solo al
//! centro de las columnas: el canal izquierdo hacia la izquierda y el derecho hacia la derecha.

use std::sync::Arc;

use egui::{pos2, Color32, Mesh, Painter, Rect};
use serde::{Deserialize, Serialize};

use crate::audio::AudioData;

/// Frames por pico de los dos niveles de detalle.
const FINE: usize = 16;
const COARSE: usize = 256;

/// Picos del audio para dibujar el waveform, con el audio para los acercamientos en que un
/// píxel tiene menos frames que un pico.
pub struct Waveform {
    audio: Arc<AudioData>,
    /// (mín izq, máx izq, mín der, máx der) cada `FINE` frames.
    fine: Vec<[f32; 4]>,
    /// Lo mismo cada `COARSE` frames (para las vistas alejadas).
    coarse: Vec<[f32; 4]>,
}

fn peaks(a: &AudioData, block: usize) -> Vec<[f32; 4]> {
    a.samples
        .chunks(block * 2)
        .map(|c| {
            let mut p = [0.0f32; 4];
            for f in c.as_chunks::<2>().0 {
                p[0] = p[0].min(f[0]);
                p[1] = p[1].max(f[0]);
                p[2] = p[2].min(f[1]);
                p[3] = p[3].max(f[1]);
            }
            p
        })
        .collect()
}

fn fold(fine: &[[f32; 4]], n: usize) -> Vec<[f32; 4]> {
    fine.chunks(n)
        .map(|c| {
            c.iter().fold([0.0f32; 4], |a, p| [a[0].min(p[0]), a[1].max(p[1]), a[2].min(p[2]), a[3].max(p[3])])
        })
        .collect()
}

impl Waveform {
    pub fn build(audio: Arc<AudioData>) -> Self {
        let fine = peaks(&audio, FINE);
        let coarse = fold(&fine, COARSE / FINE);
        Waveform { audio, fine, coarse }
    }

    /// (mínimo, máximo) de un canal (0 = izquierdo, 1 = derecho) en [t0, t1), con el 0 incluido.
    pub fn min_max(&self, ch: usize, t0: f64, t1: f64) -> (f32, f32) {
        let rate = self.audio.rate as f64;
        let n = self.audio.frames();
        let (f0, f1) = ((t0 * rate).floor(), (t1 * rate).ceil());
        let f1 = f1.max(f0 + 1.0);
        if f1 <= 0.0 || f0 >= n as f64 {
            return (0.0, 0.0);
        }
        let (f0, f1) = (f0.max(0.0) as usize, (f1 as usize).min(n));
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        if f1 - f0 <= FINE {
            for f in f0..f1 {
                let s = self.audio.samples[f * 2 + ch];
                lo = lo.min(s);
                hi = hi.max(s);
            }
        } else {
            let (level, size) = if f1 - f0 <= 2 * COARSE { (&self.fine, FINE) } else { (&self.coarse, COARSE) };
            let (b0, b1) = (f0 / size, f1.div_ceil(size).min(level.len()));
            for p in &level[b0.min(b1)..b1] {
                lo = lo.min(p[ch * 2]);
                hi = hi.max(p[ch * 2 + 1]);
            }
        }
        (lo, hi)
    }
}

// ------------------------------------------------------------------ ajustes

/// Forma de los picos (*Wave shape* de ArrowVortex).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaveShape {
    /// El pico más alto (positivo o negativo) de cada canal: el izquierdo hacia la izquierda y
    /// el derecho hacia la derecha.
    #[default]
    Rectified,
    /// La parte negativa de la onda hacia la izquierda y la positiva hacia la derecha (de los
    /// dos canales juntos).
    Signed,
}

/// Brillo de los picos (*Luminance* de ArrowVortex).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaveLuminance {
    #[default]
    Uniform,
    /// Más brillante cuanto más fuerte.
    Amplitude,
}

/// Tipo de filtro de frecuencias.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterKind {
    /// Deja los agudos (platillos, hi-hats): marca bien el ataque de cada golpe.
    #[default]
    HighPass,
    /// Deja los graves (bombo, bajo).
    LowPass,
}

/// Estilos de fábrica: el de Step Charter y los dos de ArrowVortex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    StepCharter,
    Vortex,
    DDReam,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::StepCharter, Preset::Vortex, Preset::DDReam];

    pub fn name(self) -> &'static str {
        match self {
            Preset::StepCharter => "Step Charter",
            Preset::Vortex => "Vortex",
            Preset::DDReam => "DDReam",
        }
    }
}

/// Ajustes del waveform (se guardan con la vista). Los colores van sin premultiplicar.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaveformSettings {
    /// Fondo de las columnas del notefield.
    pub bg: [u8; 4],
    pub wave: [u8; 4],
    /// Color del waveform filtrado cuando va superpuesto.
    pub filter_color: [u8; 4],
    pub luminance: WaveLuminance,
    pub shape: WaveShape,
    /// Suavizado: 0 = ninguno, 1 a 3 = 2× a 4× (*Anti-aliasing* de ArrowVortex).
    pub smoothing: u8,
    pub filter_on: bool,
    pub filter_kind: FilterKind,
    /// Intensidad del filtro, de 0 a 1 (ver `cutoff_hz`).
    pub filter_strength: f32,
    /// El waveform filtrado va encima del original, con su color; si no, sólo el filtrado.
    pub filter_overlay: bool,
}

impl Default for WaveformSettings {
    fn default() -> Self {
        let mut s = WaveformSettings {
            bg: [0; 4],
            wave: [0; 4],
            filter_color: [0; 4],
            luminance: WaveLuminance::Uniform,
            shape: WaveShape::Rectified,
            smoothing: 0,
            filter_on: false,
            filter_kind: FilterKind::HighPass,
            filter_strength: 0.75,
            filter_overlay: true,
        };
        s.apply_preset(Preset::StepCharter);
        s
    }
}

impl WaveformSettings {
    /// Pone los colores, la forma, la luminancia y el suavizado de un preset (el filtro queda).
    pub fn apply_preset(&mut self, p: Preset) {
        let (bg, wave, filter, shape, smoothing) = match p {
            // El de antes de tener ajustes, con el suavizado del de ArrowVortex.
            Preset::StepCharter => ([0, 0, 0, 150], [100, 155, 100, 170], [204, 204, 128, 230], WaveShape::Rectified, 1),
            // Los de ArrowVortex (`Waveform::setPreset`), pasados de 0..1 a 0..255.
            Preset::Vortex => ([0, 0, 0, 255], [102, 153, 102, 255], [204, 204, 128, 255], WaveShape::Rectified, 1),
            Preset::DDReam => ([115, 153, 28, 204], [230, 230, 84, 255], [204, 77, 77, 255], WaveShape::Signed, 0),
        };
        self.bg = bg;
        self.wave = wave;
        self.filter_color = filter;
        self.shape = shape;
        self.luminance = WaveLuminance::Uniform;
        self.smoothing = smoothing;
    }

    /// El preset que coincide con los ajustes de apariencia, si hay uno.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|&p| {
            let mut s = *self;
            s.apply_preset(p);
            s == *self
        })
    }

    pub fn bg_color(&self) -> Color32 {
        rgba(self.bg)
    }
}

fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

// ------------------------------------------------------------------ filtro

/// Frecuencia de corte (Hz) para una intensidad de 0 a 1, como en ArrowVortex: el pasa altos
/// sube de 2 Hz a 20 kHz y el pasa bajos baja de 20 kHz a 51 Hz, en escala logarítmica.
pub fn cutoff_hz(kind: FilterKind, strength: f32) -> f64 {
    let s = strength.clamp(0.0, 1.0) as f64;
    match kind {
        FilterKind::HighPass => (2.0 * 10f64.powf(4.0 * s)).clamp(0.5, 20000.0),
        FilterKind::LowPass => (2.0 * 10f64.powf(4.0 * (1.0 - s)) + 49.0).clamp(50.0, 20050.0),
    }
}

/// Coeficientes de un Butterworth de orden 3: una sección de primer orden y una de segundo
/// con Q = 1 (los polos de (s + 1)(s² + s + 1)), por transformación bilineal.
struct Butter3 {
    /// Primer orden: y = b0·x + b1·x₁ − a1·y₁.
    p: [f64; 3],
    /// Segundo orden (normalizado): b0, b1, b2, a1, a2.
    q: [f64; 5],
}

impl Butter3 {
    fn new(kind: FilterKind, fc: f64, fs: f64) -> Self {
        let w0 = std::f64::consts::TAU * fc / fs;
        let k = (w0 / 2.0).tan();
        let (cs, alpha) = (w0.cos(), w0.sin() / 2.0);
        let a0 = 1.0 + alpha;
        let (p, b) = match kind {
            FilterKind::LowPass => ([k / (1.0 + k), k / (1.0 + k), (k - 1.0) / (k + 1.0)], [(1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0]),
            FilterKind::HighPass => ([1.0 / (1.0 + k), -1.0 / (1.0 + k), (k - 1.0) / (k + 1.0)], [(1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0]),
        };
        Butter3 { p, q: [b[0] / a0, b[1] / a0, b[2] / a0, -2.0 * cs / a0, (1.0 - alpha) / a0] }
    }

    /// Filtra un canal de un audio intercalado estéreo.
    fn run(&self, src: &[f32], dst: &mut [f32], ch: usize) {
        let [pb0, pb1, pa1] = self.p;
        let [b0, b1, b2, a1, a2] = self.q;
        let (mut x1, mut y1) = (0.0f64, 0.0f64);
        let (mut u1, mut u2, mut v1, mut v2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for i in (ch..src.len()).step_by(2) {
            let x = src[i] as f64;
            let y = pb0 * x + pb1 * x1 - pa1 * y1;
            x1 = x;
            y1 = y;
            let v = b0 * y + b1 * u1 + b2 * u2 - a1 * v1 - a2 * v2;
            u2 = u1;
            u1 = y;
            v2 = v1;
            v1 = v;
            dst[i] = v as f32;
        }
    }
}

/// El audio filtrado, para su waveform (se calcula en segundo plano).
pub fn filter_audio(a: &AudioData, kind: FilterKind, strength: f32) -> AudioData {
    let fs = a.rate as f64;
    let fc = cutoff_hz(kind, strength).min(fs * 0.45);
    let f = Butter3::new(kind, fc, fs);
    let mut out = vec![0.0f32; a.samples.len()];
    f.run(&a.samples, &mut out, 0);
    f.run(&a.samples, &mut out, 1);
    AudioData { samples: out, rate: a.rate }
}

// ------------------------------------------------------------------ dibujo

/// Extensión hacia la izquierda y hacia la derecha (de 0 a 1) y su luminancia, para los
/// (mínimo, máximo) de los dos canales en una submuestra.
fn extents(s: &WaveformSettings, (lo_l, hi_l): (f32, f32), (lo_r, hi_r): (f32, f32)) -> ((f32, f32), (f32, f32)) {
    let lum = |mag: f32| match s.luminance {
        WaveLuminance::Uniform => 1.0,
        WaveLuminance::Amplitude => mag,
    };
    match s.shape {
        WaveShape::Rectified => {
            let (l, r) = (hi_l.max(-lo_l).min(1.0), hi_r.max(-lo_r).min(1.0));
            ((l, lum(l)), (r, lum(r)))
        }
        WaveShape::Signed => {
            let (l, r) = ((-lo_l.min(lo_r)).clamp(0.0, 1.0), hi_l.max(hi_r).clamp(0.0, 1.0));
            let m = lum(l.max(r));
            ((l, m), (r, m))
        }
    }
}

/// Dibuja el waveform entre `x0` y `x1` (las columnas) y de `top` a `bottom`, uno solo al centro
/// (ver `WaveShape`). `time_of(y)` da el segundo de cada y. Con `filtered`, el waveform
/// filtrado va encima del original (si `filter_overlay`) o en su lugar.
pub fn draw(painter: &Painter, (x0, x1): (f32, f32), (top, bottom): (f32, f32), s: &WaveformSettings, main: &Waveform, filtered: Option<&Waveform>, time_of: impl Fn(f32) -> f64) {
    let width = x1 - x0;
    if width <= 4.0 || bottom <= top {
        return;
    }
    let half = width / 2.0;
    let cx = x0 + half;
    let layers: Vec<(&Waveform, Color32)> = match filtered {
        Some(f) if s.filter_overlay => vec![(main, rgba(s.wave)), (f, rgba(s.filter_color))],
        Some(f) => vec![(f, rgba(s.wave))],
        None => vec![(main, rgba(s.wave))],
    };
    let n = s.smoothing.min(3) as usize + 1;
    let mut times = vec![0.0f64; n + 1];
    let mut mesh = Mesh::default();
    // (extensión en px, luminancia) de cada submuestra, a cada lado.
    let mut left = vec![(0.0f32, 0.0f32); n];
    let mut right = vec![(0.0f32, 0.0f32); n];
    let mut y = top;
    while y < bottom {
        for (k, t) in times.iter_mut().enumerate() {
            *t = time_of(y + k as f32 / n as f32);
        }
        for &(wf, color) in &layers {
            for k in 0..n {
                let (a, b) = (times[k].min(times[k + 1]), times[k].max(times[k + 1]));
                let ((l, lum_l), (r, lum_r)) = extents(s, wf.min_max(0, a, b), wf.min_max(1, a, b));
                left[k] = (l * half, lum_l);
                right[k] = (r * half, lum_r);
            }
            add_bands(&mut mesh, cx, y, -1.0, &mut left, color);
            add_bands(&mut mesh, cx, y, 1.0, &mut right, color);
        }
        y += 1.0;
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Un lado de una fila del waveform con `n` submuestras: con el suavizado, cada franja entre dos
/// extensiones lleva la parte de las submuestras que la cubren (un promedio, como el
/// *anti-aliasing* de ArrowVortex).
fn add_bands(mesh: &mut Mesh, cx: f32, y: f32, side: f32, ext: &mut [(f32, f32)], color: Color32) {
    let n = ext.len();
    ext.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut lum = 0.0;
    for k in 0..n {
        lum += ext[k].1;
        let outer = ext[k].0;
        let inner = if k + 1 < n { ext[k + 1].0 } else { 0.0 };
        if outer - inner < 0.05 || lum <= 0.0 {
            continue;
        }
        let (xa, xb) = (cx + side * inner, cx + side * outer);
        let c = color.gamma_multiply((lum / n as f32).min(1.0));
        mesh.add_colored_rect(Rect::from_min_max(pos2(xa.min(xb), y), pos2(xa.max(xb), y + 1.0)), c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, secs: f64, rate: u32) -> AudioData {
        let n = (secs * rate as f64) as usize;
        let samples = (0..n)
            .flat_map(|i| {
                let v = (std::f64::consts::TAU * freq * i as f64 / rate as f64).sin() as f32;
                [v, v]
            })
            .collect();
        AudioData { samples, rate }
    }

    /// Amplitud (pico) del segundo medio segundo, ya asentado el filtro.
    fn peak_after_settle(a: &AudioData) -> f32 {
        let half = a.samples.len() / 2;
        a.samples[half..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    #[test]
    fn corte_como_arrowvortex() {
        // La intensidad por defecto de ArrowVortex (0,75).
        assert!((cutoff_hz(FilterKind::HighPass, 0.75) - 2000.0).abs() < 1e-6);
        assert!((cutoff_hz(FilterKind::LowPass, 0.75) - 69.0).abs() < 1e-6);
        assert_eq!(cutoff_hz(FilterKind::HighPass, 1.0), 20000.0);
        assert!((cutoff_hz(FilterKind::LowPass, 0.0) - 20049.0).abs() < 1e-6);
    }

    #[test]
    fn butterworth_de_orden_3() {
        let rate = 44100;
        // En la frecuencia de corte, −3 dB (0,707) en los dos tipos.
        for (kind, s) in [(FilterKind::HighPass, 0.75f32), (FilterKind::LowPass, 0.5)] {
            let fc = cutoff_hz(kind, s);
            let out = filter_audio(&sine(fc, 1.0, rate), kind, s);
            let p = peak_after_settle(&out);
            assert!((p - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02, "{kind:?} {fc} Hz: {p}");
        }
        // Una octava por debajo del corte, el pasa altos baja 18 dB (orden 3): ~0,124.
        let out = filter_audio(&sine(1000.0, 1.0, rate), FilterKind::HighPass, 0.75);
        let p = peak_after_settle(&out);
        assert!((0.10..0.15).contains(&p), "{p}");
        // El pasa bajos deja pasar lo grave entero.
        let out = filter_audio(&sine(20.0, 1.0, rate), FilterKind::LowPass, 0.5);
        assert!((peak_after_settle(&out) - 1.0).abs() < 0.02);
    }

    #[test]
    fn picos_por_rango() {
        // Rampa de -1 a 1 en un segundo, igual en los dos canales.
        let rate = 1000;
        let samples: Vec<f32> = (0..1000).flat_map(|i| [i as f32 / 500.0 - 1.0; 2]).collect();
        let wf = Waveform::build(Arc::new(AudioData { samples, rate }));
        // Pocos frames: del audio. Muchos: de los picos (redondeados al bloque, nunca menos).
        let (lo, hi) = wf.min_max(0, 0.100, 0.105);
        assert!((lo - (-0.8)).abs() < 0.01 && hi == 0.0, "{lo} {hi}");
        let (lo, hi) = wf.min_max(1, 0.6, 0.9);
        assert!(lo == 0.0 && (0.796..0.84).contains(&hi), "{lo} {hi}");
        // Fuera del audio, nada.
        assert_eq!(wf.min_max(0, 2.0, 3.0), (0.0, 0.0));
        assert_eq!(wf.min_max(0, -2.0, -1.0), (0.0, 0.0));
    }

    #[test]
    fn un_solo_waveform() {
        let mut s = WaveformSettings::default();
        // Rectificada: cada canal hacia su lado, con su pico más alto.
        let (l, r) = extents(&s, (-0.5, 0.25), (-0.1, 0.75));
        assert_eq!((l.0, r.0), (0.5, 0.75));
        // Con signo: lo negativo a la izquierda y lo positivo a la derecha, de los dos canales.
        s.shape = WaveShape::Signed;
        let (l, r) = extents(&s, (-0.5, 0.25), (-0.1, 0.75));
        assert_eq!((l.0, r.0), (0.5, 0.75));
        let (l, r) = extents(&s, (-0.2, 0.25), (-0.6, 0.1));
        assert_eq!((l.0, r.0), (0.6, 0.25));
        // Según la amplitud: más brillo cuanto más fuerte.
        s.luminance = WaveLuminance::Amplitude;
        assert_eq!(extents(&s, (-0.2, 0.25), (-0.6, 0.1)).0 .1, 0.6);
        // Nunca pasa del borde.
        assert_eq!(extents(&s, (-3.0, 0.0), (0.0, 0.0)).0 .0, 1.0);
    }

    #[test]
    fn presets() {
        let mut s = WaveformSettings::default();
        assert_eq!(s.preset(), Some(Preset::StepCharter));
        s.filter_on = true;
        s.apply_preset(Preset::DDReam);
        assert_eq!(s.preset(), Some(Preset::DDReam));
        assert_eq!(s.shape, WaveShape::Signed);
        assert!(s.filter_on, "el preset no toca el filtro");
        s.wave[0] = 1;
        assert_eq!(s.preset(), None);
    }
}
