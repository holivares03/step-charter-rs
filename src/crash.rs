//! Errores inesperados. Si la app falla (un `panic`), el error se anota en `errores.log`, en la
//! carpeta de datos, y la ventana guarda una copia de los cambios sin guardar (ver `autosave`)
//! antes de avisar.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const LOG_FILE: &str = "errores.log";
const OLD_LOG_FILE: &str = "errores.anterior.log";
/// Pasado este tamaño, el registro se renombra a `errores.anterior.log` y empieza de nuevo.
const MAX_LOG_BYTES: u64 = 512 * 1024;

/// Resumen del último error, para la ventana del aviso.
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// `%APPDATA%\Step Charter\data\errores.log` en Windows.
pub fn log_path() -> Option<PathBuf> {
    eframe::storage_dir(crate::APP_NAME).map(|d| d.join(LOG_FILE))
}

/// Anota cada error en el registro y lo guarda para el aviso; después sigue como siempre
/// (el mensaje también sale por la consola).
pub fn install_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = payload_text(info.payload());
        let place = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let summary = if place.is_empty() { message.clone() } else { format!("{} ({})", message, place) };
        if let Ok(mut last) = LAST.lock() {
            *last = Some(summary);
        }
        if let Some(path) = log_path() {
            let thread = std::thread::current().name().unwrap_or("sin nombre").to_string();
            let backtrace = std::backtrace::Backtrace::force_capture();
            let entry = format!(
                "==== {} · {} {} · hilo {} ====\nError: {}\nDónde: {}\nBacktrace:\n{}\n\n",
                fmt_utc(now_secs()),
                crate::APP_NAME,
                env!("CARGO_PKG_VERSION"),
                thread,
                message,
                if place.is_empty() { "(desconocido)" } else { &place },
                backtrace
            );
            let _ = append_log(&path, &entry);
        }
        previous(info);
    }));
}

/// Resumen del último error (y lo olvida).
pub fn take_last() -> Option<String> {
    LAST.lock().ok().and_then(|mut last| last.take())
}

fn payload_text(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "(sin mensaje)".to_string()
    }
}

fn append_log(path: &Path, entry: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if fs::metadata(path).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false) {
        let _ = fs::rename(path, path.with_file_name(OLD_LOG_FILE));
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(entry.as_bytes())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Fecha y hora UTC de un instante en segundos desde 1970 ("2026-11-29 23:34:37 UTC").
pub fn fmt_utc(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Días desde 1970-01-01 → (año, mes, día) del calendario gregoriano (algoritmo de H. Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe as i64 + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fecha_utc() {
        assert_eq!(fmt_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(fmt_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(fmt_utc(1_795_995_277), "2026-11-29 23:34:37 UTC");
    }

    #[test]
    fn registro_se_renueva_al_pasar_el_limite() {
        let dir = std::env::temp_dir().join(format!("step-charter-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log = dir.join(LOG_FILE);
        append_log(&log, "uno\n").unwrap();
        append_log(&log, "dos\n").unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "uno\ndos\n");
        fs::write(&log, vec![b'x'; MAX_LOG_BYTES as usize + 1]).unwrap();
        append_log(&log, "tres\n").unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "tres\n");
        assert!(dir.join(OLD_LOG_FILE).is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn texto_del_error() {
        let a: Box<dyn std::any::Any + Send> = Box::new("fijo");
        let b: Box<dyn std::any::Any + Send> = Box::new(String::from("armado"));
        let c: Box<dyn std::any::Any + Send> = Box::new(42);
        assert_eq!(payload_text(a.as_ref()), "fijo");
        assert_eq!(payload_text(b.as_ref()), "armado");
        assert_eq!(payload_text(c.as_ref()), "(sin mensaje)");
    }
}
