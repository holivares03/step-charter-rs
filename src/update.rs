//! Actualizador: busca la última versión en las Releases de GitHub, descarga su `.zip`,
//! comprueba el SHA-256 y reemplaza el `.exe`.
//!
//! Windows deja renombrar el `.exe` que está corriendo: el actual pasa a
//! `step-charter.exe.old` y el nuevo ocupa su lugar. La versión nueva se usa al volver a
//! abrir la app, que borra el `.old` al arrancar.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Versión como (mayor, menor, parche).
pub type Version = (u32, u32, u32);

/// Nombre del ejecutable dentro del `.zip` de la Release.
const EXE_NAME: &str = "step-charter.exe";
/// Archivos de la Release que se actualizan si ya están junto al `.exe`.
const DOCS: [&str; 3] = ["README.md", "CHANGELOG.md", "LICENSE"];
/// Tamaño máximo que se acepta descargar.
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

/// Una versión publicada.
#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    /// Página de la Release en GitHub.
    pub page: String,
    /// Notas de la versión (Markdown del CHANGELOG).
    pub notes: String,
    /// El `.zip` para Windows, si la Release lo tiene.
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// SHA-256 en hexadecimal (de GitHub o del `.sha256` publicado junto al `.zip`).
    pub sha256: Option<String>,
    /// URL del `.sha256` publicado junto al `.zip`, si lo hay.
    sha256_url: Option<String>,
}

pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn fmt_version(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// Versión de esta app. `STEP_CHARTER_VERSION_PRUEBA` la cambia, para probar el actualizador
/// haciéndose pasar por una versión vieja.
pub fn current_version() -> Version {
    std::env::var("STEP_CHARTER_VERSION_PRUEBA")
        .ok()
        .and_then(|v| parse_version(&v))
        .or_else(|| parse_version(env!("CARGO_PKG_VERSION")))
        .unwrap_or((0, 0, 0))
}

/// `https://api.github.com/repos/<dueño>/<repo>/releases/latest`, a partir del repositorio de
/// `Cargo.toml`.
fn latest_url() -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    let path = repo.trim_start_matches("https://github.com/");
    format!("https://api.github.com/repos/{}/releases/latest", path)
}

fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .user_agent(format!("step-charter/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn net_error(what: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(404) => format!("{}: todavía no hay versiones publicadas", what),
        ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) => {
            format!("{}: GitHub limitó las consultas por un rato; prueba más tarde", what)
        }
        ureq::Error::StatusCode(c) => format!("{}: GitHub respondió con el código {}", what, c),
        e => format!("{}: {} (¿hay conexión a internet?)", what, e),
    }
}

/// Lee la respuesta de `releases/latest`.
fn parse_release(v: &serde_json::Value) -> Result<Release, String> {
    let tag = v["tag_name"].as_str().ok_or("la respuesta de GitHub no trae la versión")?.to_string();
    let version = parse_version(&tag).ok_or_else(|| format!("versión desconocida: {}", tag))?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let named = |pred: &dyn Fn(&str) -> bool| {
        assets.iter().find(|a| a["name"].as_str().map(|n| pred(&n.to_ascii_lowercase())).unwrap_or(false)).cloned()
    };
    let asset = named(&|n| n.ends_with("-windows-x64.zip")).map(|a| {
        let name = a["name"].as_str().unwrap_or_default().to_string();
        let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| h.to_ascii_lowercase());
        let sha_name = format!("{}.sha256", name.to_ascii_lowercase());
        let sha256_url = named(&|n| n == sha_name).and_then(|s| s["browser_download_url"].as_str().map(String::from));
        Asset {
            url: a["browser_download_url"].as_str().unwrap_or_default().to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            sha256,
            sha256_url,
        }
    });
    Ok(Release {
        version,
        page: v["html_url"].as_str().unwrap_or(env!("CARGO_PKG_REPOSITORY")).to_string(),
        notes: v["body"].as_str().unwrap_or_default().replace("\r\n", "\n"),
        asset,
    })
}

/// Consulta la última versión publicada.
pub fn fetch_latest() -> Result<Release, String> {
    let agent = agent(Duration::from_secs(20));
    let mut resp = agent
        .get(&latest_url())
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| net_error("No se pudo consultar la última versión", e))?;
    let json: serde_json::Value = resp.body_mut().read_json().map_err(|e| format!("Respuesta de GitHub no válida: {}", e))?;
    let mut release = parse_release(&json)?;
    // Si GitHub no da el SHA-256, se usa el `.sha256` que publica release.yml.
    if let Some(asset) = release.asset.as_mut() {
        if asset.sha256.is_none() {
            if let Some(url) = asset.sha256_url.clone() {
                let text = agent
                    .get(&url)
                    .call()
                    .and_then(|mut r| r.body_mut().read_to_string())
                    .map_err(|e| net_error("No se pudo leer el SHA-256 de la versión", e))?;
                asset.sha256 = text.split_whitespace().next().map(|h| h.to_ascii_lowercase());
            }
        }
    }
    Ok(release)
}

/// Descarga un archivo; `progress` lleva los bytes recibidos.
pub fn download(url: &str, progress: &AtomicU64) -> Result<Vec<u8>, String> {
    let resp = agent(Duration::from_secs(600)).get(url).call().map_err(|e| net_error("No se pudo descargar la versión", e))?;
    let mut reader = resp.into_body().into_with_config().limit(MAX_DOWNLOAD).reader();
    let mut data = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Se cortó la descarga: {}", e))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        progress.store(data.len() as u64, Ordering::Relaxed);
    }
    Ok(data)
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{:02x}", b)).collect()
}

/// Lo que trae el `.zip` de una Release: el `.exe` y los documentos (nombre, contenido).
pub type Extracted = (Vec<u8>, Vec<(&'static str, Vec<u8>)>);

/// Saca del `.zip` el `.exe` y los documentos de la Release.
pub fn extract(zip_bytes: &[u8]) -> Result<Extracted, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| format!("El .zip descargado no es válido: {}", e))?;
    let mut exe = None;
    let mut docs = Vec::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| format!("El .zip descargado no es válido: {}", e))?;
        if !file.is_file() {
            continue;
        }
        let full = file.name().map(|n| n.into_owned()).unwrap_or_default();
        let base = full.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let wanted: Option<&'static str> = if base.eq_ignore_ascii_case(EXE_NAME) {
            Some(EXE_NAME)
        } else {
            DOCS.iter().copied().find(|d| base.eq_ignore_ascii_case(d))
        };
        let Some(name) = wanted else { continue };
        let mut data = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut data).map_err(|e| format!("No se pudo leer {} del .zip: {}", base, e))?;
        if name == EXE_NAME {
            exe = Some(data);
        } else {
            docs.push((name, data));
        }
    }
    let exe = exe.ok_or("el .zip descargado no trae step-charter.exe")?;
    Ok((exe, docs))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Pone el `.exe` nuevo en lugar de `exe` (que puede estar corriendo). Los documentos sólo se
/// reemplazan si ya estaban en la carpeta.
pub fn install(exe: &Path, new_exe: &[u8], docs: &[(&str, Vec<u8>)]) -> Result<(), String> {
    let new = with_suffix(exe, ".new");
    let old = with_suffix(exe, ".old");
    let denied = |e: std::io::Error| {
        format!(
            "No se pudo escribir en {}: {}. Si la app está en una carpeta protegida (como Archivos de programa), descarga la versión desde GitHub.",
            exe.parent().map(|d| d.display().to_string()).unwrap_or_default(),
            e
        )
    };
    crate::simfile::write_atomic(&new, new_exe).map_err(denied)?;
    if old.exists() {
        std::fs::remove_file(&old).map_err(denied)?;
    }
    std::fs::rename(exe, &old).map_err(denied)?;
    if let Err(e) = std::fs::rename(&new, exe) {
        // Se deja todo como estaba.
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&new);
        return Err(denied(e));
    }
    if let Some(dir) = exe.parent() {
        for (name, data) in docs {
            let path = dir.join(name);
            if path.is_file() {
                let _ = crate::simfile::write_atomic(&path, data);
            }
        }
    }
    Ok(())
}

/// Borra el `.exe` viejo que dejó la última actualización.
pub fn cleanup_old(exe: &Path) {
    let old = with_suffix(exe, ".old");
    if old.exists() {
        let _ = std::fs::remove_file(old);
    }
}

/// El `.exe` es una compilación de desarrollo (`cargo build`): no se reemplaza solo.
pub fn is_dev_build(exe: &Path) -> bool {
    cfg!(debug_assertions) || in_cargo_target(exe)
}

/// El `.exe` está dentro de una carpeta `target` de cargo (`target/release`,
/// `target/otra/release`…).
fn in_cargo_target(exe: &Path) -> bool {
    exe.ancestors().skip(1).take(3).any(|d| d.file_name().map(|n| n == "target").unwrap_or(false))
}

/// Descarga la versión, comprueba su SHA-256 y la instala en lugar de `exe`.
pub fn download_and_install(release: &Release, exe: &Path, progress: &AtomicU64) -> Result<(), String> {
    let asset = release.asset.as_ref().ok_or("esta versión no trae el .zip para Windows")?;
    let expected = asset.sha256.as_deref().ok_or("esta versión no publica su SHA-256: descárgala desde GitHub")?;
    let data = download(&asset.url, progress)?;
    let got = sha256_hex(&data);
    if got != expected {
        return Err(format!("El archivo descargado no coincide con el SHA-256 publicado (se esperaba {}, llegó {}): no se instaló nada", expected, got));
    }
    let (new_exe, docs) = extract(&data)?;
    install(exe, &new_exe, &docs)
}

/// `step-charter --actualizar`: busca e instala la última versión sin abrir la ventana.
pub fn run_cli() -> i32 {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("No se encontró el ejecutable: {}", e);
            return 1;
        }
    };
    let current = current_version();
    println!("Versión instalada: {}", fmt_version(current));
    let release = match fetch_latest() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    println!("Última versión: {} ({})", fmt_version(release.version), release.page);
    if release.version <= current {
        println!("Ya tienes la última versión.");
        return 0;
    }
    if is_dev_build(&exe) {
        println!("Esta es una compilación de desarrollo ({}): no se reemplaza.", exe.display());
        return 0;
    }
    let progress = AtomicU64::new(0);
    match download_and_install(&release, &exe, &progress) {
        Ok(()) => {
            println!("Instalada la versión {} en {} ({} bytes descargados).", fmt_version(release.version), exe.display(), progress.load(Ordering::Relaxed));
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn versiones() {
        assert_eq!(parse_version("v0.4.0"), Some((0, 4, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("v0.10.3-beta"), Some((0, 10, 3)));
        assert_eq!(parse_version("x"), None);
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
        assert_eq!(fmt_version((0, 5, 1)), "0.5.1");
    }

    #[test]
    fn lee_la_respuesta_de_github() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"tag_name":"v0.5.0","html_url":"https://github.com/x/y/releases/tag/v0.5.0","body":"Novedades\r\n- uno",
                "assets":[{"name":"step-charter-v0.5.0-windows-x64.zip","size":123,"digest":"sha256:ABCDEF",
                           "browser_download_url":"https://e/zip"},
                          {"name":"step-charter-v0.5.0-windows-x64.zip.sha256","size":90,"browser_download_url":"https://e/sha"}]}"#,
        )
        .unwrap();
        let r = parse_release(&json).unwrap();
        assert_eq!(r.version, (0, 5, 0));
        assert_eq!(r.notes, "Novedades\n- uno");
        let a = r.asset.unwrap();
        assert_eq!(a.url, "https://e/zip");
        assert_eq!(a.size, 123);
        assert_eq!(a.sha256.as_deref(), Some("abcdef"));
        assert_eq!(a.sha256_url.as_deref(), Some("https://e/sha"));
        let sin_zip: serde_json::Value = serde_json::from_str(r#"{"tag_name":"v1.0.0","assets":[]}"#).unwrap();
        assert!(parse_release(&sin_zip).unwrap().asset.is_none());
    }

    #[test]
    fn sha256_conocido() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    fn zip_with(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn saca_el_exe_y_los_documentos_del_zip() {
        let z = zip_with(&[
            ("step-charter-v0.5.0-windows-x64/step-charter.exe", b"EXE nuevo"),
            ("step-charter-v0.5.0-windows-x64/README.md", b"leeme"),
            ("step-charter-v0.5.0-windows-x64/otro.txt", b"no"),
        ]);
        let (exe, docs) = extract(&z).unwrap();
        assert_eq!(exe, b"EXE nuevo");
        assert_eq!(docs, vec![("README.md", b"leeme".to_vec())]);
        assert!(extract(&zip_with(&[("a/README.md", b"x")])).is_err());
        assert!(extract(b"no es un zip").is_err());
    }

    #[test]
    fn instala_el_exe_nuevo_y_guarda_el_viejo() {
        let dir = std::env::temp_dir().join(format!("step-charter-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("step-charter.exe");
        std::fs::write(&exe, b"viejo").unwrap();
        std::fs::write(dir.join("README.md"), b"leeme viejo").unwrap();
        install(&exe, b"nuevo", &[("README.md", b"leeme nuevo".to_vec()), ("CHANGELOG.md", b"no estaba".to_vec())]).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"nuevo");
        assert_eq!(std::fs::read(dir.join("step-charter.exe.old")).unwrap(), b"viejo");
        assert_eq!(std::fs::read(dir.join("README.md")).unwrap(), b"leeme nuevo");
        assert!(!dir.join("CHANGELOG.md").exists());
        assert!(!dir.join("step-charter.exe.new").exists());
        // Una segunda actualización pisa el .old anterior.
        install(&exe, b"otra", &[]).unwrap();
        assert_eq!(std::fs::read(dir.join("step-charter.exe.old")).unwrap(), b"nuevo");
        cleanup_old(&exe);
        assert!(!dir.join("step-charter.exe.old").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reconoce_las_compilaciones_de_desarrollo() {
        assert!(in_cargo_target(Path::new(r"D:\proyecto\target\release\step-charter.exe")));
        assert!(in_cargo_target(Path::new(r"D:\proyecto\target\fix\release\step-charter.exe")));
        assert!(!in_cargo_target(Path::new(r"C:\Juegos\Step Charter\step-charter.exe")));
    }
}
