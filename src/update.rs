//! Mise à jour : cherche une version plus récente sur GitHub, la télécharge, la vérifie
//! et remplace le programme. Tout se passe hors du fil de l'image, et rien n'est
//! installé sans un clic.
//!
//! La liste des empreintes est signée avec une clé qui n'est pas sur GitHub : un compte
//! piraté ne suffit donc pas à faire installer un faux programme.
use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/CWARPED/PsyWave/releases/latest";
const RELEASES: &str = "https://github.com/CWARPED/PsyWave/releases";
/// Seuls les paquets publiés se remplacent ; une version compilée à la main, jamais.
const PACKAGED: bool = option_env!("PSYWAVE_PAQUET").is_some();
/// Clé qui vérifie les mises à jour. La clé secrète reste chez l'auteur (`construire.sh`).
const PUBLIC_KEY: &str = include_str!("../packaging/psywave.pub");
const UNSIGNED: &str = "Signature invalide";
const SUMS: &str = "SHA256SUMS.txt";
const MAX_SIZE: u64 = 200 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    /// Part téléchargée, 0..1.
    Downloading(f32),
    /// Installée : il ne reste qu'à redémarrer.
    Ready(String),
    /// `true` : réessayer peut suffire (réseau). Sinon, passer par la page web.
    Failed(String, bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Package {
    AppImage,
    TarGz,
    Zip,
}
impl Package {
    fn file(self, v: &str) -> String {
        match self {
            Package::AppImage => format!("PsyWave-{v}-x86_64.AppImage"),
            Package::TarGz => format!("PsyWave-{v}-linux-x86_64.tar.gz"),
            Package::Zip => format!("PsyWave-{v}-windows-x64.zip"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Offer {
    version: String,
    file: String,
    sha256: String,
}

pub struct Updater {
    state: Arc<Mutex<State>>,
    offer: Arc<Mutex<Option<Offer>>>,
    package: Package,
    /// Fichier à remplacer, relevé au démarrage : son nom change une fois remplacé.
    program: Option<PathBuf>,
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

impl Updater {
    pub fn new() -> Self {
        let exe = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
        // La variable APPIMAGE peut venir d'une autre appli : on vérifie qu'on est dedans.
        let inside = std::env::var_os("APPDIR").is_some_and(|d| exe.as_ref().is_some_and(|e| e.starts_with(d)));
        let image = std::env::var_os("APPIMAGE").filter(|_| inside).map(PathBuf::from);
        let package = match (&image, cfg!(windows)) {
            (Some(_), _) => Package::AppImage,
            (_, true) => Package::Zip,
            _ => Package::TarGz,
        };
        let program = image.or(exe);
        if let Some(p) = program.clone().filter(|_| cfg!(windows) && PACKAGED) {
            // Windows garde l'ancien programme verrouillé jusqu'à sa fermeture.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(4));
                let _ = std::fs::remove_file(p.with_extension("ancien"));
            });
        }
        Self { state: Arc::new(Mutex::new(State::Idle)), offer: Arc::default(), package, program }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }
    /// Peut se remplacer tout seul (sinon : page de téléchargement).
    pub fn automatic(&self) -> bool {
        PACKAGED && self.program.is_some()
    }

    /// `quiet` : recherche du démarrage, muette en cas d'échec (pas de réseau...).
    pub fn check(&self, quiet: bool) {
        let (state, offer, package) = (self.state.clone(), self.offer.clone(), self.package);
        *state.lock().unwrap() = State::Checking;
        std::thread::spawn(move || {
            let found = latest(package);
            if let Ok(o) = &found {
                log::info!("dernière version publiée : {}", o.version);
            }
            let next = match found {
                Ok(o) if newer(&o.version, VERSION) => {
                    let v = o.version.clone();
                    *offer.lock().unwrap() = Some(o);
                    State::Available(v)
                }
                Ok(_) => State::UpToDate,
                Err((shown, e)) => {
                    log::warn!("recherche de mise à jour : {shown} ({e})");
                    if quiet { State::Idle } else { State::Failed(shown.into(), true) }
                }
            };
            *state.lock().unwrap() = next;
        });
    }

    pub fn install(&self) {
        let Some(offer) = self.offer.lock().unwrap().clone() else { return };
        let Some(program) = self.program.clone().filter(|_| self.automatic()) else { return };
        let (state, package) = (self.state.clone(), self.package);
        *state.lock().unwrap() = State::Downloading(0.0);
        std::thread::spawn(move || {
            let progress = |p| *state.lock().unwrap() = State::Downloading(p);
            let done = fetch(&offer, progress).map_err(|e| (e, true)).and_then(|b| {
                unpack(package, b).and_then(|new| replace(&program, &new, &offer.version)).map_err(|e| (e, false))
            });
            let next = match done {
                Ok(()) => State::Ready(offer.version),
                Err((e, again)) => {
                    log::warn!("mise à jour : {e}");
                    State::Failed(e, again)
                }
            };
            *state.lock().unwrap() = next;
        });
    }

    /// Lance la nouvelle version avec les mêmes options. À l'appelant de quitter ensuite.
    pub fn restart(&self) -> std::io::Result<()> {
        let program = self.program.as_ref().ok_or(std::io::ErrorKind::NotFound)?;
        Command::new(program).args(std::env::args_os().skip(1)).spawn().map(drop)
    }
}

/// Ouvre la page de téléchargement dans le navigateur.
pub fn open_page() {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(PAGE).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
        Err(e) => log::warn!("navigateur : {e}"),
    }
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut n = v.split('.').map(|x| x.parse().ok());
    let v = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(v)
}
fn newer(v: &str, than: &str) -> bool {
    matches!((numbers(v), numbers(than)), (Some(a), Some(b)) if a > b)
}

fn get(url: &str, secs: u64) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(secs)))
        // Une adresse d'essai locale est la seule exception au chiffrement.
        .https_only(!url.starts_with("http://127.0.0.1:"))
        .user_agent(format!("PsyWave/{VERSION}"))
        .build()
        .into();
    agent.get(url).call().map(|r| r.into_body()).map_err(|e| e.to_string())
}
fn base() -> String {
    // Essais : un faux serveur, sur cette machine seulement.
    std::env::var("PSYWAVE_MAJ").ok().filter(|u| u.starts_with("http://127.0.0.1:")).unwrap_or_else(|| RELEASES.into())
}

fn text(url: &str) -> Result<String, String> {
    get(url, 20)?.with_config().limit(64 << 10).read_to_string().map_err(|e| e.to_string())
}

/// Dernière version publiée. La liste des sommes de contrôle suffit : elle donne la version
/// et l'empreinte. En cas d'échec : le texte à montrer, et la cause pour le journal.
fn latest(package: Package) -> Result<Offer, (&'static str, String)> {
    let failed = |e| ("Recherche impossible", e);
    let sums = text(&format!("{}/latest/download/{SUMS}", base())).map_err(failed)?;
    let offer = find(&sums, package).ok_or(failed("aucun paquet pour ce système".into()))?;
    if newer(&offer.version, VERSION) {
        // Celle de cette version précise : « latest » peut changer entre deux demandes.
        let url = format!("{}/download/v{}/{SUMS}.minisig", base(), offer.version);
        let signature = text(&url).map_err(|e| failed(format!("signature : {e}")))?;
        verify(PUBLIC_KEY, &sums, &signature).map_err(|e| (UNSIGNED, e))?;
    }
    Ok(offer)
}
fn verify(key: &str, sums: &str, signature: &str) -> Result<(), String> {
    let key = PublicKey::decode(key).map_err(|e| e.to_string())?;
    let signature = Signature::decode(signature).map_err(|e| e.to_string())?;
    key.verify(sums.as_bytes(), &signature, false).map_err(|e| e.to_string())
}
fn find(sums: &str, package: Package) -> Option<Offer> {
    sums.lines().find_map(|l| {
        let (sha256, file) = l.split_once(char::is_whitespace)?;
        let file = file.trim_start_matches([' ', '*']).trim_end();
        let version = file.strip_prefix("PsyWave-")?.split('-').next()?;
        // Le nom est reconstruit : rien d'inattendu ne passe dans l'adresse.
        let fine = numbers(version).is_some()
            && file == package.file(version)
            && sha256.len() == 64
            && sha256.bytes().all(|b| b.is_ascii_hexdigit());
        fine.then(|| Offer { version: version.into(), file: file.into(), sha256: sha256.to_ascii_lowercase() })
    })
}

fn fetch(o: &Offer, progress: impl Fn(f32)) -> Result<Vec<u8>, String> {
    let broken = |e: String| {
        log::warn!("{e}");
        "Téléchargement interrompu".to_string()
    };
    let body = get(&format!("{}/download/v{}/{}", base(), o.version, o.file), 900).map_err(broken)?;
    let size = body.content_length().unwrap_or(0);
    let mut from = body.into_with_config().limit(MAX_SIZE).reader();
    let (mut all, mut part) = (vec![], vec![0; 64 << 10]);
    loop {
        match from.read(&mut part) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(&part[..n]),
            Err(e) => return Err(broken(e.to_string())),
        }
        if size > 0 {
            progress((all.len() as f32 / size as f32).min(1.0));
        }
    }
    let got: String = Sha256::digest(&all).iter().map(|b| format!("{b:02x}")).collect();
    if got != o.sha256 {
        return Err("Fichier reçu abîmé".into());
    }
    Ok(all)
}

/// Sort le programme de son paquet.
fn unpack(package: Package, data: Vec<u8>) -> Result<Vec<u8>, String> {
    let bad = |e: String| {
        log::warn!("{e}");
        "Paquet illisible".to_string()
    };
    let mut out = vec![];
    match package {
        Package::AppImage => return Ok(data),
        Package::TarGz => {
            let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(&data[..]));
            for entry in tar.entries().map_err(|e| bad(e.to_string()))? {
                let e = entry.map_err(|e| bad(e.to_string()))?;
                let wanted = e.header().entry_type().is_file()
                    && e.path().is_ok_and(|p| p.file_name() == Some("psywave".as_ref()));
                if wanted {
                    e.take(MAX_SIZE).read_to_end(&mut out).map_err(|e| bad(e.to_string()))?;
                    return Ok(out);
                }
            }
        }
        Package::Zip => {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| bad(e.to_string()))?;
            for i in 0..zip.len() {
                let f = zip.by_index(i).map_err(|e| bad(e.to_string()))?;
                if f.name().is_ok_and(|n| n.ends_with("/PsyWave.exe")) {
                    f.take(MAX_SIZE).read_to_end(&mut out).map_err(|e| bad(e.to_string()))?;
                    return Ok(out);
                }
            }
        }
    }
    Err(bad("programme absent".into()))
}

/// Écrit la nouvelle version à côté, vérifie qu'elle démarre, puis échange les fichiers.
/// En cas d'échec, l'ancienne reste en place.
fn replace(program: &Path, new: &[u8], version: &str) -> Result<(), String> {
    let tmp = program.with_file_name(if cfg!(windows) { "psywave-maj.exe" } else { ".psywave-maj" });
    let done = (|| {
        std::fs::write(&tmp, new).map_err(|e| {
            log::warn!("{} : {e}", tmp.display());
            "Dossier de PsyWave protégé".to_string()
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(program).map_or(0o755, |m| m.permissions().mode());
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode | 0o100)).map_err(|e| e.to_string())?;
        }
        if !starts(&tmp, version) {
            return Err("Ne démarre pas sur ce PC".into());
        }
        swap(program, &tmp).map_err(|e| {
            log::warn!("{e}");
            "Remplacement impossible".to_string()
        })
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}
fn starts(program: &Path, version: &str) -> bool {
    // Plusieurs essais : le fichier tout juste écrit peut être encore occupé.
    (0..5).any(|_| {
        let out = Command::new(program).arg("--version").stdin(Stdio::null()).output();
        match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim() == format!("PsyWave {version}"),
            Err(e) => {
                log::warn!("essai de la nouvelle version : {e}");
                std::thread::sleep(Duration::from_millis(400));
                false
            }
        }
    })
}
fn swap(program: &Path, tmp: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        // Un programme ouvert ne peut pas être écrasé, mais il peut être renommé.
        let old = program.with_extension("ancien");
        std::fs::rename(program, &old)?;
        return std::fs::rename(tmp, program).inspect_err(|_| {
            let _ = std::fs::rename(&old, program);
        });
    }
    std::fs::rename(tmp, program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seule_une_version_plus_recente_compte() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0"));
        assert!(!newer("0.3.0", "0.3.0") && !newer("0.2.9", "0.3.0"));
        assert!(!newer("1.0", "0.3.0") && !newer("../9.0.0", "0.3.0") && !newer("9.0.0.1", "0.3.0"));
    }

    #[test]
    fn le_bon_paquet_est_choisi() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  PsyWave-0.4.0-linux-x86_64.tar.gz\n{h}  PsyWave-0.4.0-windows-x64.zip\n{h} *PsyWave-0.4.0-x86_64.AppImage\r\n"
        );
        for p in [Package::AppImage, Package::TarGz, Package::Zip] {
            let o = find(&sums, p).unwrap();
            assert_eq!((o.version.as_str(), o.file), ("0.4.0", p.file("0.4.0")));
        }
        assert_eq!(find("Not Found", Package::Zip), None);
        assert_eq!(find("abc  PsyWave-0.4.0-windows-x64.zip", Package::Zip), None);
        assert_eq!(find(&format!("{h}  PsyWave-0.4.0/../x-windows-x64.zip"), Package::Zip), None);
    }

    /// Clé et signature faites pour ce test seulement.
    #[test]
    fn seule_une_liste_signee_est_acceptee() {
        let key = "untrusted comment: minisign public key 8BEFB7494DC33D14\n\
             RWQUPcNNSbfvi8KiAaJbn5sSm9U6kUYXrzi3HBTGnmrYUhCec6cVC3or";
        let signature = "untrusted comment: signature from minisign secret key\n\
             RUQUPcNNSbfviyW5opphJhtBvH5538HMdvdKYffX1lzw7g4/oCyOVEUJ2y1ojt+/JoKWwJknsB4LqZ6HOgTigw4PAUkTHDbosAU=\n\
             trusted comment: PsyWave 0.4.0\n\
             +kSKrQmkJ8U9x+h6azLMDeFfZ8gxE+/B+xEZ+ZSkgwC7Vo/SH5rk8NjEM+X8QTVNyVVUTi2zo9aOWfecoHYOCA==";
        let sums = format!("{}  PsyWave-0.4.0-windows-x64.zip\n", "a".repeat(64));
        assert_eq!(verify(key, &sums, signature), Ok(()));
        // Une empreinte changée, une autre clé, une signature retouchée ou absente.
        assert!(verify(key, &sums.replacen('a', "b", 1), signature).is_err());
        assert!(verify(PUBLIC_KEY, &sums, signature).is_err());
        assert!(verify(key, &sums, &signature.replace("0.4.0", "9.0.0")).is_err());
        assert!(verify(key, &sums, "Not Found").is_err());
        assert!(PublicKey::decode(PUBLIC_KEY).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn un_mauvais_fichier_ne_remplace_rien() {
        let dir = std::env::temp_dir().join(format!("psywave-maj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("psywave");
        std::fs::write(&p, "ancien").unwrap();
        assert!(replace(&p, b"#!/bin/sh\necho PsyWave 0.0.1\n", "9.0.0").is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "ancien");
        replace(&p, b"#!/bin/sh\necho PsyWave 9.0.0\n", "9.0.0").unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("9.0.0"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
