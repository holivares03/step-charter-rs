//! Noteskins externos: carpetas donde se buscan (importados o del simulador), carga y
//! elección del noteskin, también el de cada jugador en co-op.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::App;
use crate::noteskin::{self, ExternalSkin};

impl App {
    /// Carpetas de noteskins, en orden de prioridad: la elegida a mano, la de los importados
    /// de un simulador, `noteskins/pump` junto a la app (portátil) y la del simulador de la
    /// canción abierta (hermana de su carpeta `Songs`).
    pub(super) fn compute_skin_dirs(&self, song: Option<&Path>) -> Vec<PathBuf> {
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

    pub(super) fn set_skin_dirs(&mut self, dirs: Vec<PathBuf>) {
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
    pub(super) fn skin_dir_label(&self, dir: &Path) -> &'static str {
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
    pub(super) fn refresh_player_skins(&mut self) {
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

    pub(super) fn choose_skin(&mut self, name: Option<String>, vector: bool) {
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
}
