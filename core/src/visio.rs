// SPDX-License-Identifier: GPL-3.0-or-later
//! Réunions sur le service de visio d'un compte : le nom d'une réunion propre
//! au domaine de la boîte, son lien, et la reconnaissance d'un lien déjà posé
//! dans un événement.
//!
//! Règle commune avec le service qui reçoit les organisateurs :
//!
//! - **préfixe** : le domaine de l'adresse du compte, en minuscules, chaque
//!   point remplacé par un tiret (`exemple.fr` → `exemple-fr`) ;
//! - **nom** : `<préfixe>-<suffixe>`, le suffixe en trois groupes de quatre
//!   signes de [`ALPHABET`] séparés de tirets, tirés d'un aléa
//!   cryptographique ; 64 signes au plus ;
//! - le service n'accepte l'organisateur que si le préfixe du nom est **égal**
//!   au domaine de sa boîte : une réunion d'un autre domaine lui est refusée.
//!
//! Le service lui-même est un réglage du compte (`accounts.visio`) : une
//! adresse HTTPS, vide par défaut. Une seule exception : une boîte hébergée
//! par MMEDIA a d'office le service de MMEDIA ([`SERVICE_MMEDIA`]), même
//! saisie à la main — sans quoi le bouton « Visio » l'inviterait à demander ce
//! qu'elle a déjà. Elle se reconnaît à son serveur : [`HOTE_MMEDIA`], ou un
//! nom qui a une adresse IP en commun avec lui (`mail.<domaine du client>`,
//! déclaré directement ou en alias ; cf. [`meme_serveur`]).

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use std::net::{IpAddr, ToSocketAddrs};

/// Les 32 signes du suffixe : ni `l`, ni `o`, ni `0`, ni `1`, qui se
/// confondent à la lecture.
pub const ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// Longueur maximale d'un nom de réunion.
pub const LONGUEUR_MAX: usize = 64;

/// Serveur des boîtes hébergées par MMEDIA.
pub const HOTE_MMEDIA: &str = "mail.mmedia.fr";

/// Service de visio de MMEDIA, d'office pour ses boîtes.
pub const SERVICE_MMEDIA: &str = "https://visio.mmedia.fr";

/// Service de visio d'un compte : celui qui est réglé, sinon celui de MMEDIA
/// pour une boîte de son serveur — `serveur_mmedia` : son serveur a été
/// reconnu (cf. [`meme_serveur`]) —, sinon aucun (vide).
pub fn service_du_compte<'a>(reglage: &'a str, hote: &str, serveur_mmedia: bool) -> &'a str {
    if !reglage.is_empty() {
        reglage
    } else if serveur_mmedia || hote.trim().eq_ignore_ascii_case(HOTE_MMEDIA) {
        SERVICE_MMEDIA
    } else {
        ""
    }
}

/// Adresses IP d'un nom de serveur ; vide si la recherche échoue.
fn adresses(hote: &str) -> Vec<IpAddr> {
    (hote.trim(), 993).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default()
}

/// `hote` désigne-t-il le même serveur que `reference` ? Oui pour le même nom,
/// sans recherche ; sinon, s'ils ont une adresse IP en commun. `None` si l'une
/// des deux recherches ne donne rien (hors connexion) : à refaire plus tard.
/// La recherche peut durer : jamais depuis l'interface.
pub fn meme_serveur(hote: &str, reference: &str) -> Option<bool> {
    if hote.trim().eq_ignore_ascii_case(reference.trim()) {
        return Some(true);
    }
    let (a, b) = (adresses(hote), adresses(reference));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    Some(a.iter().any(|x| b.contains(x)))
}

/// Préfixe des réunions d'une adresse : son domaine, en minuscules, points en
/// tirets. `None` pour une adresse sans domaine, ou dont le domaine n'est pas
/// fait de lettres ASCII, de chiffres, de points et de tirets (un domaine
/// accentué s'écrit en punycode).
pub fn prefixe(adresse: &str) -> Option<String> {
    let (_, domaine) = adresse.trim().rsplit_once('@')?;
    let domaine = domaine.trim().trim_end_matches('.').to_ascii_lowercase();
    let valide = !domaine.is_empty()
        && domaine.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !domaine.starts_with('.')
        && !domaine.contains("..");
    valide.then(|| domaine.replace('.', "-"))
}

/// Suffixe d'un nom de réunion, `xxxx-xxxx-xxxx`, tiré d'octets aléatoires.
/// 256 étant un multiple de 32, le reste de chaque octet donne un signe sans
/// biais.
fn suffixe_de(octets: &[u8; 12]) -> String {
    let signes: Vec<char> = octets.iter().map(|o| ALPHABET[(o % 32) as usize] as char).collect();
    signes.chunks(4).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// Nom d'une nouvelle réunion organisée par `adresse`. `None` si l'adresse
/// n'a pas de préfixe valable, si le nom dépasserait [`LONGUEUR_MAX`] signes,
/// ou si le système ne fournit pas d'aléa.
pub fn nom_reunion(adresse: &str) -> Option<String> {
    let prefixe = prefixe(adresse)?;
    let mut octets = [0u8; 12];
    SystemRandom::new().fill(&mut octets).ok()?;
    let nom = format!("{prefixe}-{}", suffixe_de(&octets));
    (nom.len() <= LONGUEUR_MAX).then_some(nom)
}

/// Adresse du service telle que le compte la garde : HTTPS, sans espace, ni
/// requête, ni ancre, sans barre finale. `Some("")` pour une adresse vide
/// (pas de service) ; `None` pour une adresse refusée.
pub fn normaliser_service(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return Some(String::new());
    }
    let reste = url.strip_prefix("https://")?;
    let hote = reste.split('/').next().unwrap_or("");
    let valide = !hote.is_empty()
        && !url.chars().any(|c| c.is_whitespace() || c == '?' || c == '#' || c == '"' || c == '<' || c == '>');
    valide.then(|| url.trim_end_matches('/').to_string())
}

/// Nom de la réunion du service `service` dont le lien figure dans `texte`
/// (le lieu d'un événement), s'il y en a un. Le lien de l'organisateur
/// (`<service>/organiser/…`) n'en est pas un.
pub fn reunion_dans(texte: &str, service: &str) -> Option<String> {
    if service.is_empty() {
        return None;
    }
    let debut = format!("{}/", service.to_ascii_lowercase());
    let minuscules = texte.to_ascii_lowercase();
    let mut depuis = 0;
    while let Some(i) = minuscules[depuis..].find(&debut) {
        let position = depuis + i + debut.len();
        let reste = &texte[position..];
        let nom: String = reste.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if !nom.is_empty() && !reste[nom.len()..].starts_with('/') {
            return Some(nom.to_ascii_lowercase());
        }
        depuis = position;
    }
    None
}

/// Service de visio offert pour les événements d'un agenda : celui de son
/// compte, sauf sur un agenda Microsoft 365, dont les réunions passent par
/// Teams. Vide : pas de bouton « Visio ».
pub fn service_de_l_agenda(service_du_compte: &str, microsoft: bool) -> &str {
    if microsoft {
        ""
    } else {
        service_du_compte
    }
}

/// Lien d'une réunion du service.
pub fn lien(service: &str, nom: &str) -> String {
    format!("{service}/{nom}")
}

/// Lien qui ouvre la réunion en organisateur, après connexion avec le compte
/// de messagerie.
pub fn lien_organisateur(service: &str, nom: &str) -> String {
    format!("{service}/organiser/mailcow?salle={nom}")
}

/// Ligne ajoutée en tête de la description d'un événement.
pub fn ligne_description(lien: &str) -> String {
    format!("Rejoindre la visio : {lien}")
}

/// Lieu et description d'un événement une fois la visio posée, pour une
/// réunion organisée par `adresse` sur `service`.
///
/// Un lieu qui porte déjà un lien du service le garde : le lien d'une réunion
/// déjà envoyée ne doit pas changer. Seule la ligne « Rejoindre la visio »
/// s'ajoute, si la description ne porte pas ce lien. Un lieu sans lien garde
/// son texte après le lien. `None` si aucun nom ne peut être tiré (cf.
/// [`nom_reunion`]) ou sans service.
pub fn poser(lieu: &str, description: &str, service: &str, adresse: &str) -> Option<(String, String)> {
    if service.is_empty() {
        return None;
    }
    let (lieu, lien) = match reunion_dans(lieu, service) {
        Some(nom) => (lieu.to_string(), lien(service, &nom)),
        None => {
            let lien = lien(service, &nom_reunion(adresse)?);
            let lieu = lieu.trim();
            let lieu = if lieu.is_empty() { lien.clone() } else { format!("{lien} — {lieu}") };
            (lieu, lien)
        }
    };
    let description = if description.contains(&lien) {
        description.to_string()
    } else if description.trim().is_empty() {
        ligne_description(&lien)
    } else {
        format!("{}\n\n{description}", ligne_description(&lien))
    };
    Some((lieu, description))
}

/// Point d'entrée du service qui rend directement le lien d'organisateur
/// d'une réunion, sur présentation des identifiants de la boîte (mmail#172) :
/// ni page de connexion, ni salle d'attente.
pub fn adresse_organisateur_direct(service: &str) -> String {
    format!("{service}/organiser/mmail")
}

/// Corps de la demande d'un lien d'organisateur.
pub fn demande_organisateur(nom: &str, nom_affiche: &str) -> String {
    serde_json::json!({ "salle": nom, "nom": nom_affiche }).to_string()
}

/// Lien rendu par le service, s'il est bien celui de la réunion `nom` sur
/// `service`, suivi d'un jeton : MMail n'ouvre rien d'autre que ce qu'il a
/// demandé.
pub fn lien_rendu(corps: &[u8], service: &str, nom: &str) -> Option<String> {
    let valeur: serde_json::Value = serde_json::from_slice(corps).ok()?;
    let rendu = valeur.get("lien")?.as_str()?;
    let jeton = rendu.strip_prefix(&format!("{}?jwt=", lien(service, nom)))?;
    let forme = jeton.bytes().all(|o| o.is_ascii_alphanumeric() || matches!(o, b'-' | b'_' | b'.'));
    (!jeton.is_empty() && forme).then(|| rendu.to_string())
}

/// Motif d'un refus du service, pour la barre d'état.
pub fn motif_refus(statut: u16) -> String {
    match statut {
        401 => "le service de visio refuse les identifiants de la boîte".to_string(),
        403 => "la réunion n'appartient pas au domaine de la boîte".to_string(),
        404 => "le service de visio n'ouvre pas encore les réunions depuis MMail".to_string(),
        429 => "trop d'essais récents, réessayez dans un quart d'heure".to_string(),
        502 => "la messagerie n'a pas répondu au service de visio".to_string(),
        s => format!("le service de visio a répondu HTTP {s}"),
    }
}

/// Demande au service le lien d'organisateur de la réunion `nom`, avec les
/// identifiants de la boîte, envoyés en HTTPS à la seule adresse du réglage
/// du compte. Bloquant : hors du fil de l'interface. L'erreur porte le statut
/// HTTP du refus (0 sans réponse lisible) et son motif.
pub fn demander_lien_organisateur(
    service: &str,
    nom: &str,
    utilisateur: &str,
    mot_de_passe: &str,
) -> Result<String, (u16, String)> {
    let url = adresse_organisateur_direct(service);
    let jeton = crate::smtp::base64(format!("{utilisateur}:{mot_de_passe}").as_bytes());
    let entetes = [("Authorization", format!("Basic {jeton}")), ("Content-Type", "application/json".to_string())];
    let corps = demande_organisateur(nom, "");
    let reponse = crate::http::envoyer(&crate::http::Demande {
        methode: "POST",
        url: &url,
        accepte: "application/json",
        entetes: &entetes,
        corps: corps.as_bytes(),
        taille_max: 16 * 1024,
    })
    .map_err(|e| (0, format!("service de visio injoignable ({e})")))?;
    match reponse.statut {
        200 => lien_rendu(&reponse.corps, service, nom)
            .ok_or_else(|| (0, "réponse du service de visio illisible".to_string())),
        statut => Err((statut, motif_refus(statut))),
    }
}

/// Navigateur qui ouvre une page en fenêtre d'application (`--app=`), sans
/// onglets ni barre d'adresse : Edge sous Windows, présent sur tous les postes.
#[cfg(target_os = "windows")]
pub fn navigateur_application() -> Option<std::path::PathBuf> {
    for variable in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(dossier) = std::env::var_os(variable) {
            let candidat = std::path::PathBuf::from(dossier).join(r"Microsoft\Edge\Application\msedge.exe");
            if candidat.is_file() {
                return Some(candidat);
            }
        }
    }
    None
}

/// Sous Linux : Chromium, Chrome ou Edge, s'il est dans le `PATH`.
#[cfg(all(unix, not(target_os = "android")))]
pub fn navigateur_application() -> Option<std::path::PathBuf> {
    let dossiers: Vec<std::path::PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    for nom in ["chromium", "chromium-browser", "google-chrome", "google-chrome-stable", "microsoft-edge"] {
        for dossier in &dossiers {
            let candidat = dossier.join(nom);
            if candidat.is_file() {
                return Some(candidat);
            }
        }
    }
    None
}

/// Ailleurs (Android) : aucun, le lien part au navigateur par défaut.
#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "android")))))]
pub fn navigateur_application() -> Option<std::path::PathBuf> {
    None
}

/// Ouvre `lien` dans une fenêtre d'application du navigateur ; faux s'il n'y
/// en a pas, et le lien s'ouvre alors dans le navigateur par défaut.
///
/// Dans une AppImage, les variables qui désignent ses bibliothèques et
/// greffons Qt (valeurs sous `$APPDIR`) sont retirées : le navigateur
/// chargerait sinon ceux de MMail.
pub fn ouvrir_en_fenetre(lien: &str) -> bool {
    let Some(programme) = navigateur_application() else { return false };
    let mut commande = std::process::Command::new(programme);
    commande
        .arg(format!("--app={lien}"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(appdir) = std::env::var_os("APPDIR").filter(|d| !d.is_empty()) {
        let appdir = appdir.to_string_lossy().into_owned();
        for (cle, valeur) in std::env::vars_os() {
            if valeur.to_string_lossy().contains(&appdir) {
                commande.env_remove(cle);
            }
        }
    }
    match commande.spawn() {
        Ok(mut enfant) => {
            // Attendre la fin du navigateur ailleurs : pas de processus zombie.
            let _ = std::thread::Builder::new().name("mmail-visio-fenetre".into()).spawn(move || {
                let _ = enfant.wait();
            });
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    const SERVICE: &str = "https://visio.exemple.fr";

    #[test]
    fn prefixe_des_vecteurs_d_essai() {
        assert_eq!(prefixe("nom@exemple.fr").as_deref(), Some("exemple-fr"));
        assert_eq!(prefixe("Nom@Sous.Exemple.FR").as_deref(), Some("sous-exemple-fr"));
        assert_eq!(prefixe("a@exemple-fr.com").as_deref(), Some("exemple-fr-com"));
        assert_eq!(prefixe("sans-domaine"), None);
        assert_eq!(prefixe("a@"), None);
        assert_eq!(prefixe("a@exemplé.fr"), None, "domaine accentué : punycode attendu");
        assert_eq!(prefixe("a@.exemple.fr"), None);
        assert_eq!(prefixe("a@exemple..fr"), None);
    }

    #[test]
    fn forme_du_nom() {
        for _ in 0..200 {
            let nom = nom_reunion("nom@exemple.fr").unwrap();
            let suffixe = nom.strip_prefix("exemple-fr-").expect(&nom);
            let groupes: Vec<&str> = suffixe.split('-').collect();
            assert_eq!(groupes.len(), 3, "{nom}");
            for g in groupes {
                assert_eq!(g.len(), 4, "{nom}");
                assert!(g.bytes().all(|o| ALPHABET.contains(&o)), "{nom}");
            }
            assert!(nom.len() <= LONGUEUR_MAX);
        }
        assert_ne!(nom_reunion("a@exemple.fr"), nom_reunion("a@exemple.fr"), "aléa");
    }

    #[test]
    fn alphabet_sans_signes_ambigus() {
        assert_eq!(ALPHABET.len(), 32);
        for o in [b'l', b'o', b'0', b'1'] {
            assert!(!ALPHABET.contains(&o));
        }
        // Chaque reste d'octet tombe sur un signe, chaque signe sur 8 octets.
        let mut comptes = [0u32; 32];
        for o in 0..=255u8 {
            comptes[(o % 32) as usize] += 1;
        }
        assert!(comptes.iter().all(|&n| n == 8));
        assert_eq!(suffixe_de(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 31]), "abcd-efgh-ijk9");
    }

    #[test]
    fn nom_trop_long() {
        let domaine = format!("{}.fr", "a".repeat(47)); // préfixe de 50 signes
        assert_eq!(nom_reunion(&format!("x@{domaine}")), None, "50 + 15 > 64");
        let domaine = format!("{}.fr", "a".repeat(46)); // 49 + 15 = 64
        assert_eq!(nom_reunion(&format!("x@{domaine}")).unwrap().len(), 64);
    }

    #[test]
    fn adresse_du_service() {
        assert_eq!(normaliser_service("").as_deref(), Some(""));
        assert_eq!(normaliser_service("  https://visio.exemple.fr/ ").as_deref(), Some(SERVICE));
        assert_eq!(normaliser_service("https://exemple.fr/visio").as_deref(), Some("https://exemple.fr/visio"));
        assert_eq!(normaliser_service("http://visio.exemple.fr"), None, "HTTPS seulement");
        assert_eq!(normaliser_service("visio.exemple.fr"), None);
        assert_eq!(normaliser_service("https://"), None);
        assert_eq!(normaliser_service("https://visio.exemple.fr/?a=b"), None);
        assert_eq!(normaliser_service("https://visio exemple.fr"), None);
    }

    #[test]
    fn reunion_reconnue_dans_le_lieu() {
        let lieu = "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a";
        assert_eq!(reunion_dans(lieu, SERVICE).as_deref(), Some("exemple-fr-k3mz-8qhw-tp2a"));
        assert_eq!(
            reunion_dans("Salle B — HTTPS://Visio.Exemple.fr/exemple-fr-k3mz-8qhw-tp2a, 2e étage", SERVICE).as_deref(),
            Some("exemple-fr-k3mz-8qhw-tp2a")
        );
        assert_eq!(reunion_dans("Salle B", SERVICE), None);
        assert_eq!(reunion_dans(lieu, ""), None, "sans service");
        assert_eq!(reunion_dans("https://visio.autre.fr/exemple-fr-k3mz-8qhw-tp2a", SERVICE), None);
        assert_eq!(reunion_dans("https://visio.exemple.fr/organiser/mailcow?salle=x", SERVICE), None);
        assert_eq!(reunion_dans("https://visio.exemple.fr/", SERVICE), None);
    }

    #[test]
    fn service_d_office_des_boites_mmedia() {
        assert_eq!(service_du_compte("", "mail.mmedia.fr", false), SERVICE_MMEDIA);
        assert_eq!(service_du_compte("", " Mail.MMEDIA.fr ", false), SERVICE_MMEDIA);
        assert_eq!(service_du_compte("", "mail.client.fr", true), SERVICE_MMEDIA, "serveur reconnu");
        assert_eq!(service_du_compte(SERVICE, "mail.mmedia.fr", true), SERVICE, "le réglage l'emporte");
        assert_eq!(service_du_compte("", "imap.orange.fr", false), "", "autre hébergeur");
        assert_eq!(service_du_compte(SERVICE, "imap.orange.fr", false), SERVICE);
    }

    #[test]
    fn meme_serveur_par_le_nom_ou_l_adresse() {
        assert_eq!(meme_serveur("Mail.Exemple.fr", "mail.exemple.fr"), Some(true), "même nom, sans recherche");
        assert_eq!(meme_serveur("127.0.0.1", "127.0.0.1 "), Some(true));
        assert_eq!(meme_serveur("localhost", "127.0.0.1"), Some(true), "nom et adresse du même serveur");
        assert_eq!(meme_serveur("127.0.0.2", "127.0.0.1"), Some(false));
        assert_eq!(meme_serveur("serveur.invalid", "127.0.0.1"), None, "recherche sans réponse");
    }

    #[test]
    fn pas_de_visio_sur_un_agenda_microsoft() {
        assert_eq!(service_de_l_agenda(SERVICE, false), SERVICE);
        assert_eq!(service_de_l_agenda(SERVICE, true), "", "agenda Microsoft 365");
        assert_eq!(service_de_l_agenda("", false), "", "compte sans service");
    }

    #[test]
    fn liens() {
        assert_eq!(lien(SERVICE, "exemple-fr-k3mz-8qhw-tp2a"), "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a");
        assert_eq!(
            lien_organisateur(SERVICE, "exemple-fr-k3mz-8qhw-tp2a"),
            "https://visio.exemple.fr/organiser/mailcow?salle=exemple-fr-k3mz-8qhw-tp2a"
        );
    }

    #[test]
    fn poser_dans_un_evenement_vide() {
        let (lieu, description) = poser("", "", SERVICE, "nom@exemple.fr").unwrap();
        let nom = reunion_dans(&lieu, SERVICE).unwrap();
        assert!(nom.starts_with("exemple-fr-"));
        assert_eq!(lieu, lien(SERVICE, &nom));
        assert_eq!(description, format!("Rejoindre la visio : {lieu}"));
    }

    #[test]
    fn poser_garde_le_lieu_et_la_description() {
        let (lieu, description) = poser("Salle B", "Ordre du jour", SERVICE, "nom@exemple.fr").unwrap();
        let nom = reunion_dans(&lieu, SERVICE).unwrap();
        let lien = lien(SERVICE, &nom);
        assert_eq!(lieu, format!("{lien} — Salle B"));
        assert_eq!(description, format!("Rejoindre la visio : {lien}\n\nOrdre du jour"));
    }

    #[test]
    fn lien_deja_pose_non_regenere() {
        let lieu = "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a";
        let description = format!("Rejoindre la visio : {lieu}\n\nOrdre du jour");
        let (l, d) = poser(lieu, &description, SERVICE, "nom@exemple.fr").unwrap();
        assert_eq!((l.as_str(), d.as_str()), (lieu, description.as_str()), "rien ne change");
        // Lien dans le lieu, description effacée : la ligne revient, même lien.
        let (l, d) = poser(lieu, "", SERVICE, "nom@exemple.fr").unwrap();
        assert_eq!(l, lieu);
        assert_eq!(d, format!("Rejoindre la visio : {lieu}"));
    }

    #[test]
    fn poser_sans_service_ou_sans_domaine() {
        assert_eq!(poser("", "", "", "nom@exemple.fr"), None);
        assert_eq!(poser("", "", SERVICE, "sans-domaine"), None);
    }

    #[test]
    fn organisateur_direct() {
        assert_eq!(adresse_organisateur_direct(SERVICE), "https://visio.exemple.fr/organiser/mmail");
        let corps: serde_json::Value =
            serde_json::from_str(&demande_organisateur("exemple-fr-k3mz-8qhw-tp2a", "")).unwrap();
        assert_eq!(corps["salle"], "exemple-fr-k3mz-8qhw-tp2a");
        let nom = "exemple-fr-k3mz-8qhw-tp2a";
        let bon = br#"{"lien": "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a?jwt=eyJ0.eXAi-OiJ_KV1Q"}"#;
        assert_eq!(
            lien_rendu(bon, SERVICE, nom).as_deref(),
            Some("https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a?jwt=eyJ0.eXAi-OiJ_KV1Q")
        );
        // Rien d'autre que la réunion demandée, sur le service du compte.
        for refuse in [
            &br#"{"lien": "https://ailleurs.exemple/exemple-fr-k3mz-8qhw-tp2a?jwt=abc"}"#[..],
            br#"{"lien": "https://visio.exemple.fr/exemple-fr-aaaa-bbbb-cccc?jwt=abc"}"#,
            br#"{"lien": "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a?jwt="}"#,
            br#"{"lien": "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a?jwt=abc&x=javascript:1"}"#,
            br#"{"lien": "https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a"}"#,
            br#"{"erreur": "refus"}"#,
            b"pas du json",
        ] {
            assert_eq!(lien_rendu(refuse, SERVICE, nom), None, "{}", String::from_utf8_lossy(refuse));
        }
    }

    #[test]
    fn motifs_de_refus() {
        assert!(motif_refus(401).contains("identifiants"));
        assert!(motif_refus(403).contains("domaine"));
        assert!(motif_refus(404).contains("pas encore"));
        assert!(motif_refus(429).contains("quart d'heure"));
        assert!(motif_refus(500).contains("HTTP 500"));
    }
}
