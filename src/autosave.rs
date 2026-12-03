//! Autoguardado y recuperación.
//!
//! Mientras haya cambios sin guardar, cada pocos minutos se escribe una copia de la canción en
//! la carpeta de datos (`autosave/<sesión>/`). Al guardar, cerrar la canción o salir bien, la
//! copia se borra. Si la app se cierra mal (se cae, se corta la luz, se mata el proceso), la
//! copia queda y la próxima vez se ofrece recuperarla.
//!
//! Cada ventana abierta tiene su propia sesión con un archivo `lock` abierto en exclusiva
//! mientras corre: Windows no deja borrarlo, y así una ventana no ofrece recuperar la copia de
//! otra que sigue abierta. Cuando el proceso termina, de la forma que sea, el candado se suelta.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::simfile::{self, SimFormat, Song};

const SONG_FILE: &str = "cancion.ssc";
const INFO_FILE: &str = "info.txt";
const LOCK_FILE: &str = "lock";

/// Carpeta de las copias: `%APPDATA%\Step Charter\data\autosave` en Windows.
pub fn base_dir() -> Option<PathBuf> {
    eframe::storage_dir(crate::APP_NAME).map(|d| d.join("autosave"))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(windows)]
fn open_lock(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Sin compartir: nadie más puede abrirlo ni borrarlo mientras esta ventana siga abierta.
    fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(path)
}

#[cfg(not(windows))]
fn open_lock(path: &Path) -> std::io::Result<File> {
    fs::OpenOptions::new().write(true).create(true).truncate(true).open(path)
}

/// La sesión de autoguardado de esta ventana.
pub struct Session {
    dir: PathBuf,
    _lock: File,
    /// Huella de la última copia escrita; `None` = no hay copia.
    last: Option<u64>,
}

impl Session {
    pub fn start(base: &Path) -> std::io::Result<Session> {
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let dir = base.join(format!("{}-{}", millis, std::process::id()));
        fs::create_dir_all(&dir)?;
        let lock = open_lock(&dir.join(LOCK_FILE))?;
        Ok(Session { dir, _lock: lock, last: None })
    }

    /// Escribe la copia de la canción si cambió desde la anterior. `Ok(true)` si la escribió.
    pub fn write(&mut self, song: &Song) -> Result<bool, String> {
        let text = simfile::ssc::write_string(song);
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        song.path.hash(&mut h);
        (song.format == SimFormat::Sm).hash(&mut h);
        let hash = h.finish();
        if self.last == Some(hash) {
            return Ok(false);
        }
        let err = |e: std::io::Error| format!("no se pudo escribir la copia en {}: {}", self.dir.display(), e);
        fs::create_dir_all(&self.dir).map_err(err)?;
        // Primero la canción y después los datos: una copia sin `info.txt` no se ofrece.
        simfile::write_atomic(&self.dir.join(SONG_FILE), text.as_bytes()).map_err(err)?;
        let info = Info { path: song.path.clone(), format: song.format, title: song.title(), saved: now_secs() };
        simfile::write_atomic(&self.dir.join(INFO_FILE), info.to_text().as_bytes()).map_err(err)?;
        self.last = Some(hash);
        Ok(true)
    }

    /// Hay una copia escrita.
    #[cfg(test)]
    pub fn has_copy(&self) -> bool {
        self.last.is_some()
    }

    /// Borra la copia (se guardó, se descartó o se cerró la canción). La sesión sigue.
    pub fn clear(&mut self) {
        if self.last.take().is_some() {
            let _ = fs::remove_file(self.dir.join(INFO_FILE));
            let _ = fs::remove_file(self.dir.join(SONG_FILE));
        }
    }

    /// Cierre normal de la app: borra la carpeta de la sesión. No se hace al soltar la sesión
    /// (`Drop`) porque eso también pasa cuando la app se cae, y ahí la copia hace falta.
    pub fn finish(self) {
        let dir = self.dir.clone();
        drop(self);
        let _ = fs::remove_dir_all(dir);
    }
}

/// Datos de una copia: a qué archivo corresponde, cómo se llama y cuándo se escribió.
struct Info {
    path: Option<PathBuf>,
    format: SimFormat,
    title: String,
    saved: u64,
}

impl Info {
    fn to_text(&self) -> String {
        let path = self.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let format = if self.format == SimFormat::Sm { "sm" } else { "ssc" };
        let title = self.title.replace(['\r', '\n'], " ");
        format!("ruta={}\nformato={}\ntitulo={}\nguardado={}\n", path, format, title, self.saved)
    }

    fn parse(text: &str) -> Option<Info> {
        let mut info = Info { path: None, format: SimFormat::Ssc, title: String::new(), saved: 0 };
        let mut saved = None;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "ruta" if !v.is_empty() => info.path = Some(PathBuf::from(v)),
                "formato" if v == "sm" => info.format = SimFormat::Sm,
                "titulo" => info.title = v.to_string(),
                "guardado" => saved = v.trim().parse().ok(),
                _ => {}
            }
        }
        info.saved = saved?;
        Some(info)
    }
}

/// Copia que dejó una ventana que se cerró mal.
pub struct Orphan {
    pub dir: PathBuf,
    /// Archivo original (donde se guardará al recuperarla); `None` si nunca tuvo uno.
    pub path: Option<PathBuf>,
    format: SimFormat,
    title: String,
    /// Cuándo se escribió (segundos desde 1970).
    pub saved: u64,
}

impl Orphan {
    /// Nombre para mostrar: el título, o el nombre del archivo si no tiene.
    pub fn name(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Simfile sin nombre".to_string())
    }

    /// Hace cuánto se escribió, en texto ("hace 5 min").
    pub fn age_text(&self) -> String {
        let s = now_secs().saturating_sub(self.saved);
        match s {
            0..=59 => "hace menos de un minuto".to_string(),
            60..=3599 => format!("hace {} min", s / 60),
            3600..=86399 => format!("hace {} h", s / 3600),
            _ if s < 2 * 86400 => "hace 1 día".to_string(),
            _ => format!("hace {} días", s / 86400),
        }
    }

    /// Lee la canción de la copia, con la ruta y el formato del archivo original.
    pub fn load(&self) -> Result<Song, String> {
        let file = self.dir.join(SONG_FILE);
        let text = simfile::read_text(&file).map_err(|e| format!("No se pudo leer la copia {}: {}", file.display(), e))?;
        let mut song = simfile::ssc::load_str(&text);
        song.path = self.path.clone();
        song.format = self.format;
        Ok(song)
    }

    /// Borra la copia.
    pub fn discard(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Busca las copias de ventanas que ya no están abiertas, de la más nueva a la más vieja.
/// Las sesiones sin copia (de una ventana que se cerró mal sin cambios pendientes) se borran.
pub fn find_orphans(base: &Path) -> Vec<Orphan> {
    let Ok(entries) = fs::read_dir(base) else { return Vec::new() };
    let mut out = Vec::new();
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let lock = dir.join(LOCK_FILE);
        // Si otra ventana sigue abierta, Windows no deja borrar su candado.
        if lock.exists() && fs::remove_file(&lock).is_err() {
            continue;
        }
        let info = fs::read_to_string(dir.join(INFO_FILE)).ok().and_then(|t| Info::parse(&t));
        match info {
            Some(info) if dir.join(SONG_FILE).is_file() => out.push(Orphan {
                dir,
                path: info.path,
                format: info.format,
                title: info.title,
                saved: info.saved,
            }),
            _ => {
                let _ = fs::remove_dir_all(&dir);
            }
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.saved));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("step-charter-autosave-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&base);
        base
    }

    fn song(title: &str) -> Song {
        let mut s = Song::new_for_audio(Path::new("C:/canciones/prueba/musica.ogg"));
        s.set("TITLE", title);
        s
    }

    #[test]
    fn escribe_solo_si_cambia_y_borra_la_copia() {
        let base = temp_base("escribe");
        let mut ses = Session::start(&base).unwrap();
        assert!(!ses.has_copy());
        assert_eq!(ses.write(&song("Uno")), Ok(true));
        assert_eq!(ses.write(&song("Uno")), Ok(false));
        assert_eq!(ses.write(&song("Dos")), Ok(true));
        assert!(ses.dir.join(SONG_FILE).is_file());
        ses.clear();
        assert!(!ses.has_copy());
        assert!(!ses.dir.join(SONG_FILE).exists());
        // Después de borrarla, la misma canción se vuelve a escribir.
        assert_eq!(ses.write(&song("Dos")), Ok(true));
        let dir = ses.dir.clone();
        ses.finish();
        assert!(!dir.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn recupera_la_copia_de_una_sesion_que_se_cerro_mal() {
        let base = temp_base("recupera");
        let mut ses = Session::start(&base).unwrap();
        ses.write(&song("Rolling Christmas")).unwrap();
        // Con la ventana abierta, su copia no se ofrece (sólo en Windows hay candado).
        if cfg!(windows) {
            assert!(find_orphans(&base).is_empty());
        }
        // Cerrarse mal = soltar la sesión sin `finish`.
        drop(ses);
        let orphans = find_orphans(&base);
        assert_eq!(orphans.len(), 1);
        let o = &orphans[0];
        assert_eq!(o.name(), "Rolling Christmas");
        assert_eq!(o.path.as_deref(), Some(Path::new("C:/canciones/prueba/musica.ssc")));
        let back = o.load().unwrap();
        assert_eq!(back.title(), "Rolling Christmas");
        assert_eq!(back.path, o.path);
        o.discard();
        assert!(find_orphans(&base).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn borra_las_sesiones_sin_copia() {
        let base = temp_base("vacias");
        let ses = Session::start(&base).unwrap();
        let dir = ses.dir.clone();
        drop(ses);
        assert!(find_orphans(&base).is_empty());
        assert!(!dir.exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn info_ida_y_vuelta() {
        let info = Info { path: Some(PathBuf::from(r"D:\XSanity\Songs\a=b\c.sm")), format: SimFormat::Sm, title: "Uno\ndos".into(), saved: 42 };
        let back = Info::parse(&info.to_text()).unwrap();
        assert_eq!(back.path, info.path);
        assert_eq!(back.format, SimFormat::Sm);
        assert_eq!(back.title, "Uno dos");
        assert_eq!(back.saved, 42);
        assert!(Info::parse("ruta=\n").is_none());
    }
}
