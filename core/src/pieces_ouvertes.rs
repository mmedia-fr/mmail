// SPDX-License-Identifier: GPL-3.0-or-later
//! Pièces jointes ouvertes depuis MMail : la copie de travail qu'ouvre un
//! logiciel, et ce qu'en fait le ménage du démarrage (0.7.10).
//!
//! Une pièce jointe s'ouvre depuis une copie écrite dans le dossier de travail
//! du profil (`pieces-jointes/<compte>-<uid>-<indice>/`), que MMail vide à son
//! démarrage. « Enregistrer » dans le tableur ou le traitement de texte qui
//! l'avait ouverte écrivait dans cette copie : le travail disparaissait au
//! démarrage suivant, sans passer par la corbeille (capture du 15/12).
//!
//! Désormais :
//! - la copie est en lecture seule, et son dossier refuse tout nouveau fichier,
//!   comme la racine du dossier de travail : « Enregistrer » fait passer par
//!   « Enregistrer sous », et l'emplacement proposé refuse l'enregistrement.
//!   Le fichier va donc dans un dossier que l'utilisateur choisit et retrouve ;
//! - le ménage n'efface plus que ce que MMail a écrit et que rien n'a touché
//!   depuis. Un fichier modifié ou ajouté reste en place, et l'interface
//!   demande où l'enregistrer (`modifiees`, `sortir`, `abandonner`).
//!
//! MMail reconnaît ses copies par un registre (`pieces-ouvertes.json`, à côté
//! du dossier de travail, qui refuse les nouveaux fichiers) : chemin, taille et
//! date de modification de chaque copie écrite pour être ouverte.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

/// Fichier du registre, à côté du dossier de travail : ce dossier refuse les
/// nouveaux fichiers, MMail compris, qui travaille sous le même compte.
const NOM_REGISTRE: &str = "pieces-ouvertes.json";

/// Les fils de MMail écrivent des pièces en parallèle (un fil par compte, plus
/// celui des messages gardés sur le poste) : le registre se lit et s'écrit
/// sous ce verrou.
static REGISTRE: Mutex<()> = Mutex::new(());

/// Écart toléré entre la création du dossier d'une copie écrite par une
/// version d'avant le registre et la date de modification de la copie :
/// MMail crée le dossier et y écrit la pièce d'un trait.
const ECART_COPIE: Duration = Duration::from_secs(2);

/// Ce que MMail garde d'une copie qu'il a écrite.
type Registre = BTreeMap<String, (u64, u128)>;

fn chemin_registre(racine: &Path) -> PathBuf {
    racine.parent().map(|p| p.join(NOM_REGISTRE)).unwrap_or_else(|| PathBuf::from(NOM_REGISTRE))
}

fn lire_registre(racine: &Path) -> Registre {
    std::fs::read(chemin_registre(racine))
        .ok()
        .and_then(|octets| serde_json::from_slice::<BTreeMap<String, (u64, u128)>>(&octets).ok())
        .unwrap_or_default()
}

fn ecrire_registre(racine: &Path, registre: &Registre) {
    if let Ok(texte) = serde_json::to_string(registre) {
        let _ = std::fs::write(chemin_registre(racine), texte);
    }
}

/// Chemin d'un fichier relatif à la racine, séparé par « / » sur tout système.
fn relatif(racine: &Path, fichier: &Path) -> Option<String> {
    let reste = fichier.strip_prefix(racine).ok()?;
    let mut parties = Vec::new();
    for c in reste.components() {
        match c {
            Component::Normal(p) => parties.push(p.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    (!parties.is_empty()).then(|| parties.join("/"))
}

/// Taille et date de modification (nanosecondes Unix) d'un fichier.
fn empreinte(fichier: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(fichier).ok()?;
    let modifie = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), modifie))
}

/// Dossier d'une copie à ouvrir : `base` s'il n'existe pas encore, sinon
/// `base-2`, `base-3`… Une copie déjà écrite n'est jamais réécrite : elle a pu
/// être modifiée, et le ménage du démarrage en décidera. Restée intacte, elle
/// sert de nouveau (`copie_intacte`).
pub fn dossier_libre(base: &Path) -> PathBuf {
    if !base.exists() {
        return base.to_path_buf();
    }
    let nom = base.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (2u32..)
        .map(|n| base.with_file_name(format!("{nom}-{n}")))
        .find(|candidat| !candidat.exists())
        .expect("un nom libre")
}

/// Copie déjà écrite d'une pièce qu'on rouvre, sous `base`, `base-2`,
/// `base-3`…, si elle est restée telle que MMail l'a écrite : inscrite au
/// registre, inchangée depuis, du même nom et du même contenu. La rouvrir
/// telle quelle ramène au premier plan le logiciel qui l'affiche déjà ; une
/// seconde copie du même nom, Excel refuse de l'ouvrir à côté de la première.
pub fn copie_intacte(base: &Path, nom: &str, contenu: &[u8]) -> Option<PathBuf> {
    let racine = base.parent()?;
    let prefixe = base.file_name()?.to_string_lossy().into_owned();
    let registre = {
        let _verrou = REGISTRE.lock().unwrap_or_else(|e| e.into_inner());
        lire_registre(racine)
    };
    registre.iter().find_map(|(cle, marque)| {
        let (dossier, fichier) = cle.split_once('/')?;
        let suffixe = dossier.strip_prefix(prefixe.as_str())?;
        let meme_piece = suffixe.is_empty()
            || suffixe.strip_prefix('-').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !meme_piece || fichier != nom || marque.0 != contenu.len() as u64 {
            return None;
        }
        let chemin = racine.join(dossier).join(fichier);
        let intacte = empreinte(&chemin) == Some(*marque) && std::fs::read(&chemin).ok().as_deref() == Some(contenu);
        intacte.then_some(chemin)
    })
}

/// Après l'écriture d'une copie à ouvrir, sous `racine` : l'inscrit au
/// registre, la met en lecture seule et fait refuser à son dossier tout
/// nouveau fichier. Rend la première étape qui a échoué ; l'ouverture se fait
/// quand même.
pub fn proteger(racine: &Path, fichier: &Path) -> Result<(), String> {
    let cle = relatif(racine, fichier).ok_or_else(|| format!("{} : hors du dossier de travail", fichier.display()))?;
    let mut permissions = std::fs::metadata(fichier).map_err(|e| format!("{} : {e}", fichier.display()))?.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(fichier, permissions).map_err(|e| format!("{} : {e}", fichier.display()))?;
    // L'empreinte après la mise en lecture seule : sous Windows, changer un
    // attribut ne touche pas la date de modification, mais autant relever
    // l'état final.
    let marque = empreinte(fichier).ok_or_else(|| format!("{} : illisible", fichier.display()))?;
    {
        let _verrou = REGISTRE.lock().unwrap_or_else(|e| e.into_inner());
        let mut registre = lire_registre(racine);
        registre.insert(cle, marque);
        ecrire_registre(racine, &registre);
    }
    match fichier.parent() {
        Some(dossier) => fermer_dossier(dossier, true),
        None => Ok(()),
    }
}

/// À l'ouverture du profil, après le ménage : la racine du dossier de travail
/// refuse les nouveaux fichiers, pour qu'« Enregistrer sous » ne s'y arrête
/// pas un dossier plus haut. Elle accepte toujours les sous-dossiers, où MMail
/// écrit ses copies. Sans effet hors de Windows : les droits d'un dossier
/// Unix ne distinguent pas fichiers et sous-dossiers.
pub fn fermer_racine(racine: &Path) -> Result<(), String> {
    // Une racine déjà là, écrite par une version d'avant, reçoit aussi son
    // refus ; posé de nouveau, il se fond dans le premier (SetEntriesInAclW).
    std::fs::create_dir_all(racine).map_err(|e| format!("{} : {e}", racine.display()))?;
    if cfg!(windows) {
        fermer_dossier(racine, false)
    } else {
        Ok(())
    }
}

/// Fait refuser à `dossier` la création de fichiers par l'utilisateur — et,
/// avec `sous_dossiers`, celle de sous-dossiers.
#[cfg(windows)]
fn fermer_dossier(dossier: &Path, sous_dossiers: bool) -> Result<(), String> {
    windows::refuser_ajouts(dossier, sous_dossiers)
}

/// Unix : le dossier passe en lecture et parcours seuls (0555) ; il se rouvre
/// avant d'être vidé (`rouvrir`).
#[cfg(all(unix, not(target_os = "android")))]
fn fermer_dossier(dossier: &Path, sous_dossiers: bool) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if !sous_dossiers {
        return Ok(());
    }
    std::fs::set_permissions(dossier, std::fs::Permissions::from_mode(0o555))
        .map_err(|e| format!("{} : {e}", dossier.display()))
}

/// Android : les pièces s'ouvrent par un fournisseur de contenu, en lecture ;
/// rien à fermer.
#[cfg(not(any(windows, all(unix, not(target_os = "android")))))]
fn fermer_dossier(_dossier: &Path, _sous_dossiers: bool) -> Result<(), String> {
    Ok(())
}

/// Rend un arbre effaçable : sous Unix, ses dossiers se rouvrent en écriture
/// (un dossier 0555 ne laisse pas retirer ses fichiers) ; partout, ses
/// fichiers perdent la lecture seule (Windows refuse d'effacer un fichier en
/// lecture seule). Le refus d'ajout posé sous Windows n'empêche pas
/// d'effacer : il reste, et part avec le dossier.
fn rouvrir(chemin: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(chemin) else {
        return;
    };
    if meta.is_dir() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(chemin, std::fs::Permissions::from_mode(0o755));
        }
        if let Ok(entrees) = std::fs::read_dir(chemin) {
            for entree in entrees.flatten() {
                rouvrir(&entree.path());
            }
        }
    } else if meta.is_file() && meta.permissions().readonly() {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(chemin, permissions);
    }
}

fn effacer_arbre(dossier: &Path) {
    rouvrir(dossier);
    let _ = std::fs::remove_dir_all(dossier);
}

fn effacer_fichier(fichier: &Path) {
    // Sous Unix, retirer un fichier demande d'écrire dans son dossier, fermé
    // (0555) s'il s'agit du dossier d'une copie.
    #[cfg(unix)]
    if let Some(dossier) = fichier.parent() {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(dossier).is_ok_and(|m| m.permissions().readonly()) {
            let _ = std::fs::set_permissions(dossier, std::fs::Permissions::from_mode(0o755));
        }
    }
    rouvrir(fichier);
    let _ = std::fs::remove_file(fichier);
}

/// Dossier qu'écrit MMail et que nul logiciel n'ouvre : pièces jointes à une
/// rédaction, messages joints, pièces d'un message transféré, fichiers collés.
/// Il part entier au démarrage, comme avant.
fn dossier_interne(nom: &str) -> bool {
    nom == "collees" || ["joindre-", "message-", "redaction-"].iter().any(|p| nom.starts_with(p))
}

/// Dossier d'une copie ouverte : `<compte>-<uid>-<indice>`, suivi de `-<n>`
/// pour une pièce rouverte (`dossier_libre`).
fn dossier_ouverture(nom: &str) -> bool {
    let parties: Vec<&str> = nom.split('-').collect();
    (3..=4).contains(&parties.len()) && parties.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Fichier propriétaire qu'Office pose à côté d'un document ouvert (`~$…`) :
/// jamais un travail de l'utilisateur.
fn fichier_office(nom: &str) -> bool {
    nom.starts_with("~$")
}

fn fichiers_de(dossier: &Path, liste: &mut Vec<PathBuf>) {
    let Ok(entrees) = std::fs::read_dir(dossier) else {
        return;
    };
    for entree in entrees.flatten() {
        let chemin = entree.path();
        match entree.file_type() {
            Ok(t) if t.is_dir() => fichiers_de(&chemin, liste),
            Ok(t) if t.is_file() => liste.push(chemin),
            _ => {}
        }
    }
}

/// Copie écrite par une version d'avant le registre, que rien n'a touchée :
/// datée de la création de son dossier, que MMail crée juste avant de l'y
/// écrire. La date de création du fichier ne dit rien : un tableur qui
/// enregistre en remplaçant le fichier (fichier temporaire renommé) lui en
/// donne une neuve, égale à sa date de modification — constaté au banc.
fn copie_ancienne_intacte(dossier: &Path, fichier: &Path) -> bool {
    match (
        std::fs::metadata(dossier).and_then(|m| m.created()),
        std::fs::metadata(fichier).and_then(|m| m.modified()),
    ) {
        (Ok(cree), Ok(modifie)) => {
            let ecart = modifie.duration_since(cree).or_else(|e| Ok::<_, ()>(e.duration())).unwrap_or_default();
            ecart <= ECART_COPIE
        }
        // Date de création inconnue (certains systèmes de fichiers) : dans le
        // doute, le fichier reste.
        _ => false,
    }
}

/// Partage du dossier de travail : ce que le ménage peut effacer, et les
/// fichiers à garder — modifiés ou ajoutés par l'utilisateur.
struct Tri {
    effacer: Vec<PathBuf>,
    garder: Vec<PathBuf>,
}

fn trier(racine: &Path, registre: &Registre) -> Tri {
    let mut tri = Tri { effacer: Vec::new(), garder: Vec::new() };
    let Ok(entrees) = std::fs::read_dir(racine) else {
        return tri;
    };
    for entree in entrees.flatten() {
        let chemin = entree.path();
        let nom = entree.file_name().to_string_lossy().into_owned();
        let Ok(genre) = entree.file_type() else { continue };
        if genre.is_file() {
            // MMail n'écrit jamais à la racine.
            if fichier_office(&nom) {
                tri.effacer.push(chemin);
            } else {
                tri.garder.push(chemin);
            }
            continue;
        }
        if !genre.is_dir() {
            continue;
        }
        if dossier_interne(&nom) {
            tri.effacer.push(chemin);
            continue;
        }
        let mut fichiers = Vec::new();
        fichiers_de(&chemin, &mut fichiers);
        if !dossier_ouverture(&nom) {
            // Dossier créé par quelqu'un d'autre — « Nouveau dossier » d'une
            // fenêtre d'enregistrement : tout ce qu'il contient reste.
            for f in fichiers {
                if fichier_office(&f.file_name().unwrap_or_default().to_string_lossy()) {
                    tri.effacer.push(f);
                } else {
                    tri.garder.push(f);
                }
            }
            continue;
        }
        let inscrits: Vec<&PathBuf> =
            fichiers.iter().filter(|f| relatif(racine, f).is_some_and(|c| registre.contains_key(&c))).collect();
        // Dossier écrit avant le registre : la copie de MMail est le fichier
        // daté le plus tôt ; tout autre fichier y a été ajouté depuis.
        let premier = if inscrits.is_empty() {
            fichiers
                .iter()
                .filter(|f| !fichier_office(&f.file_name().unwrap_or_default().to_string_lossy()))
                .min_by_key(|f| std::fs::metadata(f).and_then(|m| m.modified()).unwrap_or(SystemTime::now()))
                .cloned()
        } else {
            None
        };
        for f in fichiers {
            let nom_fichier = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let intacte = if fichier_office(&nom_fichier) {
                true
            } else if let Some(attendu) = relatif(racine, &f).and_then(|c| registre.get(&c)) {
                empreinte(&f).as_ref() == Some(attendu)
            } else {
                premier.as_ref() == Some(&f) && copie_ancienne_intacte(&chemin, &f)
            };
            if intacte {
                tri.effacer.push(f);
            } else {
                tri.garder.push(f);
            }
        }
    }
    tri.garder.sort();
    tri
}

/// Retire les dossiers vides sous `dossier` (lui excepté).
fn retirer_dossiers_vides(dossier: &Path) {
    let Ok(entrees) = std::fs::read_dir(dossier) else {
        return;
    };
    for entree in entrees.flatten() {
        let chemin = entree.path();
        if entree.file_type().is_ok_and(|t| t.is_dir()) {
            retirer_dossiers_vides(&chemin);
            if std::fs::read_dir(&chemin).is_ok_and(|mut e| e.next().is_none()) {
                rouvrir(&chemin);
                let _ = std::fs::remove_dir(&chemin);
            }
        }
    }
}

/// Ménage du démarrage : efface ce que MMail a écrit et que rien n'a touché,
/// garde le reste, et rend les fichiers gardés. Le registre repart vide.
pub fn menage(racine: &Path) -> Vec<PathBuf> {
    let _verrou = REGISTRE.lock().unwrap_or_else(|e| e.into_inner());
    let registre = lire_registre(racine);
    let tri = trier(racine, &registre);
    for chemin in &tri.effacer {
        if chemin.is_dir() {
            effacer_arbre(chemin);
        } else {
            effacer_fichier(chemin);
        }
    }
    retirer_dossiers_vides(racine);
    if tri.garder.is_empty() && std::fs::read_dir(racine).is_ok_and(|mut e| e.next().is_none()) {
        rouvrir(racine);
        let _ = std::fs::remove_dir(racine);
    }
    let _ = std::fs::remove_file(chemin_registre(racine));
    tri.garder
}

/// Fichiers gardés en ce moment sous la racine, en JSON pour l'interface :
/// `chemin`, `nom`, `taille` (octets), `modifie` (secondes Unix).
pub fn modifiees(racine: &Path) -> Value {
    let garder = {
        let _verrou = REGISTRE.lock().unwrap_or_else(|e| e.into_inner());
        trier(racine, &lire_registre(racine)).garder
    };
    Value::Array(
        garder
            .iter()
            .map(|f| {
                let meta = std::fs::metadata(f).ok();
                json!({
                    "chemin": f.to_string_lossy(),
                    "nom": f.file_name().unwrap_or_default().to_string_lossy(),
                    "taille": meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    "modifie": meta
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0),
                })
            })
            .collect(),
    )
}

/// Vérifie que `fichier` est un fichier gardé de la racine — et pas un chemin
/// quelconque que l'interface ferait effacer.
fn fichier_garde(racine: &Path, fichier: &Path) -> Result<PathBuf, String> {
    let racine_reelle = std::fs::canonicalize(racine).map_err(|e| format!("{} : {e}", racine.display()))?;
    let reel = std::fs::canonicalize(fichier).map_err(|e| format!("{} : {e}", fichier.display()))?;
    if !reel.starts_with(&racine_reelle) || !reel.is_file() {
        return Err(format!("{} : pas une pièce jointe modifiée", fichier.display()));
    }
    let _verrou = REGISTRE.lock().unwrap_or_else(|e| e.into_inner());
    let garder = trier(racine, &lire_registre(racine)).garder;
    let connu = garder.iter().any(|g| std::fs::canonicalize(g).is_ok_and(|g| g == reel));
    if !connu {
        return Err(format!("{} : pas une pièce jointe modifiée", fichier.display()));
    }
    Ok(fichier.to_path_buf())
}

/// Enregistre un fichier gardé à l'emplacement choisi par l'utilisateur, puis
/// le retire du dossier de travail. La copie déposée n'est pas en lecture
/// seule.
pub fn sortir(racine: &Path, fichier: &Path, destination: &Path) -> Result<(), String> {
    let fichier = fichier_garde(racine, fichier)?;
    if destination.starts_with(racine)
        || std::fs::canonicalize(destination.parent().unwrap_or(Path::new("")))
            .ok()
            .zip(std::fs::canonicalize(racine).ok())
            .is_some_and(|(d, r)| d.starts_with(r))
    {
        return Err("choisissez un autre emplacement que le dossier de travail de MMail".into());
    }
    if destination.exists() {
        rouvrir(destination);
    }
    std::fs::copy(&fichier, destination).map_err(|e| format!("{} : {e}", destination.display()))?;
    rouvrir(destination);
    effacer_fichier(&fichier);
    Ok(())
}

/// Efface un fichier gardé, à la demande de l'utilisateur.
pub fn abandonner(racine: &Path, fichier: &Path) -> Result<(), String> {
    let fichier = fichier_garde(racine, fichier)?;
    effacer_fichier(&fichier);
    if std::fs::metadata(&fichier).is_ok() {
        return Err(format!("{} : non effacé", fichier.display()));
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    //! Refus d'ajout dans un dossier, pour l'utilisateur du processus.
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{LocalFree, ERROR_SUCCESS};
    use windows_sys::Win32::Security::Authorization::{
        GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, DENY_ACCESS, EXPLICIT_ACCESS_W,
        NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, TRUSTEE_IS_NAME, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{ACL, DACL_SECURITY_INFORMATION, NO_INHERITANCE, PSECURITY_DESCRIPTOR};
    use windows_sys::Win32::Storage::FileSystem::{FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY};

    fn large(texte: &std::ffi::OsStr) -> Vec<u16> {
        texte.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Ajoute au dossier une entrée qui refuse à l'utilisateur courant de
    /// créer des fichiers (et des sous-dossiers avec `sous_dossiers`), sans
    /// héritage : le dossier se lit, ses fichiers s'ouvrent et s'effacent
    /// comme avant. Le refus ne porte que ces droits-là — pas Synchronize,
    /// qui bloquerait aussi la lecture.
    pub fn refuser_ajouts(dossier: &Path, sous_dossiers: bool) -> Result<(), String> {
        let nom = large(dossier.as_os_str());
        let mut utilisateur = large(std::ffi::OsStr::new("CURRENT_USER"));
        let droits = FILE_ADD_FILE | if sous_dossiers { FILE_ADD_SUBDIRECTORY } else { 0 };
        unsafe {
            let mut ancienne: *mut ACL = std::ptr::null_mut();
            let mut descripteur: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            let code = GetNamedSecurityInfoW(
                nom.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ancienne,
                std::ptr::null_mut(),
                &mut descripteur,
            );
            if code != ERROR_SUCCESS {
                return Err(format!("{} : droits illisibles (code {code})", dossier.display()));
            }
            let entree = EXPLICIT_ACCESS_W {
                grfAccessPermissions: droits,
                grfAccessMode: DENY_ACCESS,
                grfInheritance: NO_INHERITANCE,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: std::ptr::null_mut(),
                    MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                    TrusteeForm: TRUSTEE_IS_NAME,
                    TrusteeType: TRUSTEE_IS_USER,
                    ptstrName: utilisateur.as_mut_ptr(),
                },
            };
            let mut nouvelle: *mut ACL = std::ptr::null_mut();
            let code = SetEntriesInAclW(1, &entree, ancienne, &mut nouvelle);
            if code != ERROR_SUCCESS {
                LocalFree(descripteur as _);
                return Err(format!("{} : refus non préparé (code {code})", dossier.display()));
            }
            let code = SetNamedSecurityInfoW(
                nom.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                nouvelle,
                std::ptr::null(),
            );
            LocalFree(nouvelle as _);
            LocalFree(descripteur as _);
            if code != ERROR_SUCCESS {
                return Err(format!("{} : refus non posé (code {code})", dossier.display()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn racine_d_essai(nom: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("mmail-pieces-ouvertes-{nom}-{}", std::process::id()));
        if base.exists() {
            effacer_arbre(&base);
        }
        let racine = base.join("pieces-jointes");
        std::fs::create_dir_all(&racine).unwrap();
        racine
    }

    fn nettoyer(racine: &Path) {
        effacer_arbre(racine.parent().unwrap());
    }

    /// Copie écrite par MMail pour être ouverte, comme `ecrire_piece_de`.
    fn copie(racine: &Path, dossier: &str, nom: &str, contenu: &[u8]) -> PathBuf {
        let dossier = dossier_libre(&racine.join(dossier));
        std::fs::create_dir_all(&dossier).unwrap();
        let fichier = dossier.join(nom);
        std::fs::write(&fichier, contenu).unwrap();
        proteger(racine, &fichier).unwrap();
        fichier
    }

    /// Ce que ferait un tableur qui passerait outre la lecture seule : la
    /// copie réécrite, datée plus tard.
    fn modifier(fichier: &Path, contenu: &[u8]) {
        rouvrir(fichier);
        std::fs::write(fichier, contenu).unwrap();
        let plus_tard = SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(fichier).unwrap().set_modified(plus_tard).unwrap();
    }

    #[test]
    fn noms_des_dossiers() {
        assert!(dossier_ouverture("1-4521-2"));
        assert!(dossier_ouverture("12-7-0-3"));
        assert!(!dossier_ouverture("joindre-1-7-0"));
        assert!(!dossier_ouverture("1-7"));
        assert!(!dossier_ouverture("1--7"));
        assert!(!dossier_ouverture("Nouveau dossier"));
        assert!(dossier_interne("collees"));
        assert!(dossier_interne("redaction-1-17903-1797253799"));
        assert!(dossier_interne("message-1-3-12"));
        assert!(!dossier_interne("1-4521-2"));
    }

    #[test]
    fn piece_rouverte_reprend_sa_copie_intacte() {
        let racine = racine_d_essai("reprise");
        let base = racine.join("1-7-2");
        assert_eq!(copie_intacte(&base, "releve.xlsx", b"vierge"), None);
        let a = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        // La pièce voisine 1-7-20 porte le même nom et le même contenu.
        let voisine = copie(&racine, "1-7-20", "releve.xlsx", b"vierge");
        assert_eq!(copie_intacte(&base, "releve.xlsx", b"vierge"), Some(a.clone()));
        assert_eq!(copie_intacte(&racine.join("1-7-20"), "releve.xlsx", b"vierge"), Some(voisine));
        assert_eq!(copie_intacte(&base, "releve.xlsx", b"autre!"), None);
        assert_eq!(copie_intacte(&base, "autre.xlsx", b"vierge"), None);
        // Modifiée, elle ne sert plus : la pièce prend un dossier neuf, qui
        // sert à son tour.
        modifier(&a, b"saisie");
        assert_eq!(copie_intacte(&base, "releve.xlsx", b"vierge"), None);
        let b = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        assert_eq!(b.parent().unwrap().file_name().unwrap(), "1-7-2-2");
        assert_eq!(copie_intacte(&base, "releve.xlsx", b"vierge"), Some(b));
        nettoyer(&racine);
    }

    #[test]
    fn piece_rouverte_dans_un_autre_dossier() {
        let racine = racine_d_essai("rouverte");
        let a = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        let b = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        assert_ne!(a, b);
        assert_eq!(b.parent().unwrap().file_name().unwrap(), "1-7-2-2");
        assert_eq!(std::fs::read(&a).unwrap(), b"vierge");
        nettoyer(&racine);
    }

    #[test]
    fn copie_en_lecture_seule_dans_un_dossier_ferme() {
        let racine = racine_d_essai("fermee");
        let fichier = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        assert!(std::fs::metadata(&fichier).unwrap().permissions().readonly());
        // « Enregistrer » sur la copie : refusé.
        assert!(std::fs::write(&fichier, b"saisie").is_err());
        let dossier = fichier.parent().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dossier).unwrap().permissions().mode() & 0o777, 0o555);
        }
        // « Enregistrer sous » dans le même dossier : refusé (un compte
        // administrateur Unix passe outre les droits ; Windows applique le
        // refus à tous).
        #[cfg(windows)]
        assert!(std::fs::write(dossier.join("releve (copie).xlsx"), b"saisie").is_err());
        // La copie reste lisible.
        assert_eq!(std::fs::read(&fichier).unwrap(), b"vierge");
        nettoyer(&racine);
    }

    #[test]
    #[cfg(windows)]
    fn racine_fermee_aux_fichiers_seulement() {
        let racine = racine_d_essai("racine");
        fermer_racine(&racine).unwrap();
        assert!(std::fs::write(racine.join("releve.xlsx"), b"saisie").is_err());
        // MMail y crée toujours ses dossiers.
        let fichier = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        assert!(fichier.exists());
        assert!(menage(&racine).is_empty());
        nettoyer(&racine);
    }

    /// Chaque démarrage referme la racine : le refus ne s'empile pas.
    #[test]
    #[cfg(windows)]
    fn racine_refermee_sans_empiler_les_refus() {
        let racine = racine_d_essai("refus");
        fermer_racine(&racine).unwrap();
        fermer_racine(&racine).unwrap();
        fermer_racine(&racine).unwrap();
        let sortie = std::process::Command::new("icacls").arg(&racine).output().unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        let refus = texte.lines().filter(|l| l.contains("(DENY)")).count();
        assert_eq!(refus, 1, "{texte}");
        nettoyer(&racine);
    }

    #[test]
    fn menage_efface_les_copies_intactes_et_garde_le_reste() {
        let racine = racine_d_essai("menage");
        let intacte = copie(&racine, "1-7-1", "tarifs.xlsx", b"vierge");
        let modifiee = copie(&racine, "1-7-2", "planning.xlsx", b"vierge");
        modifier(&modifiee, b"saisie de trois heures");
        // Pièces jointes à une rédaction, fichiers collés : effacés comme avant.
        std::fs::create_dir_all(racine.join("joindre-1-7-0")).unwrap();
        std::fs::write(racine.join("joindre-1-7-0/devis.pdf"), b"%PDF").unwrap();
        std::fs::create_dir_all(racine.join("collees")).unwrap();
        std::fs::write(racine.join("collees/image.png"), b"png").unwrap();
        // Un fichier enregistré à la racine, un autre dans un dossier créé par
        // une fenêtre d'enregistrement.
        std::fs::write(racine.join("tableau.xlsx"), b"a moi").unwrap();
        std::fs::create_dir_all(racine.join("Nouveau dossier")).unwrap();
        std::fs::write(racine.join("Nouveau dossier/note.docx"), b"a moi").unwrap();
        let liste = modifiees(&racine);
        assert_eq!(liste.as_array().unwrap().len(), 3, "{liste}");
        let gardees = menage(&racine);
        let noms: Vec<String> = gardees.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(noms.len(), 3, "{noms:?}");
        assert!(noms.contains(&"planning.xlsx".to_string()));
        assert!(noms.contains(&"tableau.xlsx".to_string()));
        assert!(noms.contains(&"note.docx".to_string()));
        assert!(!intacte.exists());
        assert!(!intacte.parent().unwrap().exists());
        assert!(!racine.join("joindre-1-7-0").exists());
        assert!(!racine.join("collees").exists());
        assert_eq!(std::fs::read(&modifiee).unwrap(), b"saisie de trois heures");
        assert!(!chemin_registre(&racine).exists());
        // Au démarrage suivant, sans registre : toujours gardés.
        assert_eq!(menage(&racine).len(), 3);
        nettoyer(&racine);
    }

    #[test]
    fn menage_des_dossiers_d_avant_le_registre() {
        let racine = racine_d_essai("ancien");
        // Copie jamais touchée.
        std::fs::create_dir_all(racine.join("1-5-0")).unwrap();
        std::fs::write(racine.join("1-5-0/bon.pdf"), b"%PDF").unwrap();
        std::fs::write(racine.join("1-5-0/~$bon.pdf"), b"office").unwrap();
        // Copie enregistrée par le tableur, une heure après.
        std::fs::create_dir_all(racine.join("1-5-1")).unwrap();
        std::fs::write(racine.join("1-5-1/releve.xlsx"), b"vierge").unwrap();
        modifier(&racine.join("1-5-1/releve.xlsx"), b"saisie");
        // « Enregistrer sous » un autre nom, dans le dossier de la copie.
        std::fs::create_dir_all(racine.join("1-5-2")).unwrap();
        std::fs::write(racine.join("1-5-2/devis.xlsx"), b"vierge").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        std::fs::write(racine.join("1-5-2/devis rempli.xlsx"), b"saisie").unwrap();
        // Copie remplacée par le tableur à l'enregistrement : fichier neuf,
        // dont la date de création suit la date de modification.
        std::fs::create_dir_all(racine.join("1-5-3")).unwrap();
        std::fs::write(racine.join("1-5-3/tableau.xlsx"), b"vierge").unwrap();
        std::fs::remove_file(racine.join("1-5-3/tableau.xlsx")).unwrap();
        modifier(&racine.join("1-5-3/tableau.xlsx"), b"saisie");
        let gardees = menage(&racine);
        let mut noms: Vec<String> =
            gardees.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        noms.sort();
        // Où la date de création manque, tout reste : on ne juge que si on sait.
        if std::fs::metadata(racine.join("1-5-2")).is_ok_and(|m| m.created().is_ok()) {
            assert_eq!(
                noms,
                vec!["devis rempli.xlsx".to_string(), "releve.xlsx".to_string(), "tableau.xlsx".to_string()]
            );
            assert!(!racine.join("1-5-0").exists());
            assert!(!racine.join("1-5-2/devis.xlsx").exists());
        } else {
            assert!(noms.contains(&"releve.xlsx".to_string()));
            assert!(noms.contains(&"devis rempli.xlsx".to_string()));
            assert!(noms.contains(&"tableau.xlsx".to_string()));
        }
        nettoyer(&racine);
    }

    #[test]
    fn sortir_et_abandonner() {
        let racine = racine_d_essai("sortir");
        let modifiee = copie(&racine, "1-7-2", "releve.xlsx", b"vierge");
        modifier(&modifiee, b"saisie");
        let autre = racine.join("tableau.xlsx");
        std::fs::write(&autre, b"a moi").unwrap();
        let documents = racine.parent().unwrap().join("Documents");
        std::fs::create_dir_all(&documents).unwrap();
        // Ni hors du dossier de travail, ni un fichier que MMail efface seul.
        let ailleurs = documents.join("perso.txt");
        std::fs::write(&ailleurs, b"perso").unwrap();
        assert!(abandonner(&racine, &ailleurs).is_err());
        assert!(ailleurs.exists());
        // Pas de retour dans le dossier de travail.
        assert!(sortir(&racine, &modifiee, &racine.join("releve.xlsx")).is_err());
        let destination = documents.join("releve.xlsx");
        sortir(&racine, &modifiee, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"saisie");
        assert!(!std::fs::metadata(&destination).unwrap().permissions().readonly());
        assert!(!modifiee.exists());
        abandonner(&racine, &autre).unwrap();
        assert!(!autre.exists());
        assert_eq!(modifiees(&racine).as_array().unwrap().len(), 0);
        nettoyer(&racine);
    }
}
