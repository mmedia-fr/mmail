// SPDX-License-Identifier: GPL-3.0-or-later
//! Installation reprise au démarrage (Windows) : un paquet téléchargé, contrôlé
//! et accepté, qu'aucune fermeture n'a pu installer — session fermée, serveur
//! redémarré, processus arrêté de force —, s'installe au démarrage suivant,
//! avant tout travail, et MMail se rouvre à jour (cf. `Installeur::reprendre`,
//! cpp/installeur.h).
//!
//! Le paquet n'est téléchargé que si la personne a accepté la version
//! (« maintenant » ou « à la fermeture ») : sa présence vaut accord. Il n'est
//! repris que s'il est plus récent que la version en cours, et seulement après
//! un nouveau contrôle complet : le fichier des empreintes et sa signature,
//! gardés à côté du paquet au téléchargement, sont vérifiés de nouveau — la
//! signature par la clé de MMEDIA, puis l'empreinte du paquet. Sinon, rien
//! n'est touché et l'avis de version habituel s'applique.
//!
//! Une seule tentative par paquet : une marque `<paquet>.tentative` est posée
//! avant de lancer l'installeur. Si la version n'a pas changé au démarrage
//! suivant, l'installation n'a pas abouti : la marque devient
//! `<paquet>.echec`, et ce paquet n'est plus jamais repris au démarrage.
//!
//! Linux : l'AppImage est remplacée sur place dès la fin du téléchargement ;
//! il n'y a rien à reprendre. Android : rien ne s'installe seul.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{
    empreinte_du_fichier, empreinte_publiee, numeros, plus_recente, signature_valide, version_actuelle,
    version_du_paquet, CLE_EMPREINTES,
};

/// Taille au-delà de laquelle le fichier des empreintes, ou sa signature, ne
/// se lit pas : les bornes du téléchargement (cf. `telecharger_paquet`).
const TAILLE_MAX_SOMMES: u64 = 64 * 1024;
const TAILLE_MAX_SIGNATURE: u64 = 1024;

fn nom_des_sommes(version: &str) -> String {
    format!("SHA256SUMS-{version}.txt")
}

fn nom_de_la_signature(version: &str) -> String {
    format!("SHA256SUMS-{version}.txt.sig")
}

/// Marque d'un paquet : « tentative » ou « echec ».
fn marque(paquet: &Path, genre: &str) -> PathBuf {
    let nom = paquet.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    paquet.with_file_name(format!("{nom}.{genre}"))
}

/// Au téléchargement d'un installeur Windows (cf. `telecharger_paquet`) : le
/// fichier des empreintes et sa signature, déjà vérifiés, sont gardés à côté
/// du paquet, pour que le démarrage les vérifie de nouveau. Un échec d'écriture
/// est sans conséquence : le paquet ne sera simplement pas repris au démarrage.
pub(super) fn conserver_empreintes(genre: &str, destination: &Path, version: &str, sommes: &[u8], signature: &[u8]) {
    if genre != "setup" {
        return;
    }
    let Some(dossier) = destination.parent() else { return };
    if fs::create_dir_all(dossier).is_err() {
        return;
    }
    let _ = fs::write(dossier.join(nom_des_sommes(version)), sommes);
    let _ = fs::write(dossier.join(nom_de_la_signature(version)), signature);
}

/// Fichier tenu à côté des paquets d'installeur : empreintes, signature,
/// marques. Effacé au nettoyage comme les paquets (cf. `a_effacer`).
pub(super) fn annexe(nom: &str) -> bool {
    let version = nom
        .strip_prefix("SHA256SUMS-")
        .and_then(|reste| reste.strip_suffix(".txt.sig").or_else(|| reste.strip_suffix(".txt")))
        .or_else(|| {
            let reste = nom.strip_prefix("MMail-")?;
            let reste = reste.strip_suffix(".tentative").or_else(|| reste.strip_suffix(".echec"))?;
            reste.strip_suffix("-setup.exe")
        });
    version.is_some_and(|v| numeros(v).is_some())
}

/// Vrai si `nom` accompagne le paquet `garder` : ses empreintes, sa signature
/// et ses marques restent avec lui au nettoyage — une marque d'échec effacée
/// rouvrirait une tentative.
pub(super) fn annexe_de(garder: &Path, nom: &str) -> bool {
    let Some(version) = version_du_paquet(garder) else { return false };
    let paquet = garder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    nom == nom_des_sommes(&version)
        || nom == nom_de_la_signature(&version)
        || nom == format!("{paquet}.tentative")
        || nom == format!("{paquet}.echec")
}

/// Contenu d'un fichier de `taille_max` octets au plus ; `None` sinon.
fn lire_borne(chemin: &Path, taille_max: u64) -> Option<Vec<u8>> {
    let fichier = fs::File::open(chemin).ok()?;
    if fichier.metadata().ok()?.len() > taille_max {
        return None;
    }
    let mut contenu = Vec::new();
    fichier.take(taille_max).read_to_end(&mut contenu).ok()?;
    Some(contenu)
}

/// Le contrôle du téléchargement, refait sur place : les empreintes gardées
/// portent la signature de `cle`, et le paquet a l'empreinte qu'elles donnent.
fn paquet_intact(dossier: &Path, version: &str, paquet: &Path, cle: &[u8]) -> bool {
    let Some(nom) = paquet.file_name().and_then(|n| n.to_str()) else { return false };
    let Some(sommes) = lire_borne(&dossier.join(nom_des_sommes(version)), TAILLE_MAX_SOMMES) else { return false };
    let Some(signature) = lire_borne(&dossier.join(nom_de_la_signature(version)), TAILLE_MAX_SIGNATURE) else {
        return false;
    };
    if !signature_valide(&sommes, &signature, cle) {
        return false;
    }
    let Some(attendue) = empreinte_publiee(&String::from_utf8_lossy(&sommes), nom) else { return false };
    empreinte_du_fichier(paquet).as_deref() == Some(attendue.as_str())
}

/// La règle de décision, sur `dossier`, pour la version `actuelle` et la clé
/// `cle` : le paquet à installer, marque de tentative posée, ou `None`.
fn decider(dossier: &Path, actuelle: &str, cle: &[u8]) -> Option<PathBuf> {
    // Le plus récent des paquets plus récents que la version en cours.
    let (version, paquet) = fs::read_dir(dossier)
        .ok()?
        .flatten()
        .map(|entree| entree.path())
        .filter_map(|chemin| version_du_paquet(&chemin).map(|v| (v, chemin)))
        .filter(|(v, chemin)| plus_recente(v, actuelle) && chemin.is_file())
        .max_by_key(|(v, _)| numeros(v))?;
    let tentative = marque(&paquet, "tentative");
    let echec = marque(&paquet, "echec");
    if echec.exists() {
        return None;
    }
    if tentative.exists() {
        // Déjà tenté, et la version n'a pas changé : l'installation n'a pas
        // abouti. Plus de reprise pour ce paquet.
        if fs::rename(&tentative, &echec).is_err() {
            let _ = fs::write(&echec, b"");
        }
        return None;
    }
    if !paquet_intact(dossier, &version, &paquet, cle) {
        return None;
    }
    // Sans marque posée, pas de tentative : c'est elle qui empêche une boucle.
    fs::write(&tentative, format!("installation de {version} reprise au démarrage de {actuelle}\n")).ok()?;
    Some(paquet)
}

/// Paquet à installer maintenant dans `dossier`, chemin complet, ou vide. Pose
/// la marque de tentative du paquet rendu, et la marque d'échec d'un paquet
/// déjà tenté. Appelé par le programme au démarrage (cf. `crate::pont_reprise`).
pub(crate) fn paquet_a_installer(dossier: &str) -> String {
    if dossier.is_empty() {
        return String::new();
    }
    decider(Path::new(dossier), &version_actuelle(), &CLE_EMPREINTES)
        .map(|paquet| paquet.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::{a_effacer, chemin_partiel, telecharger_paquet};
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    /// Dossier d'essai neuf, effacé à la fin.
    struct Dossier(PathBuf);
    impl Dossier {
        fn nouveau(nom: &str) -> Self {
            let chemin = std::env::temp_dir().join(format!("mmail-reprise-{nom}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&chemin);
            fs::create_dir_all(&chemin).unwrap();
            Dossier(chemin)
        }
    }
    impl Drop for Dossier {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn paire() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    /// Un paquet de `version`, ses empreintes signées par `paire`, comme les
    /// laisse le téléchargement.
    fn deposer(dossier: &Path, version: &str, paire: &Ed25519KeyPair) -> PathBuf {
        let nom = format!("MMail-{version}-setup.exe");
        let paquet = dossier.join(&nom);
        fs::write(&paquet, format!("installeur {version}")).unwrap();
        let empreinte = empreinte_du_fichier(&paquet).unwrap();
        let sommes = format!("{empreinte}  {nom}\n0000  MMail-{version}-x86_64.AppImage\n");
        let signature = paire.sign(sommes.as_bytes());
        conserver_empreintes("setup", &paquet, version, sommes.as_bytes(), signature.as_ref());
        paquet
    }

    #[test]
    fn paquet_repris_une_seule_fois() {
        let d = Dossier::nouveau("une-fois");
        let paire = paire();
        let cle = paire.public_key().as_ref().to_vec();
        assert_eq!(decider(&d.0, "0.7.9", &cle), None, "dossier vide");
        let paquet = deposer(&d.0, "0.7.10", &paire);
        // Premier démarrage : repris, marque de tentative posée.
        assert_eq!(decider(&d.0, "0.7.9", &cle), Some(paquet.clone()));
        assert!(marque(&paquet, "tentative").exists());
        // Démarrage suivant, version inchangée : échec marqué, rien de lancé.
        assert_eq!(decider(&d.0, "0.7.9", &cle), None);
        assert!(!marque(&paquet, "tentative").exists());
        assert!(marque(&paquet, "echec").exists());
        // Et plus jamais ensuite : pas de boucle.
        assert_eq!(decider(&d.0, "0.7.9", &cle), None);
        assert!(marque(&paquet, "echec").exists());
        assert!(paquet.exists(), "le paquet reste pour l'avis de version");
    }

    #[test]
    fn installation_aboutie() {
        let d = Dossier::nouveau("aboutie");
        let paire = paire();
        let cle = paire.public_key().as_ref().to_vec();
        let paquet = deposer(&d.0, "0.7.10", &paire);
        assert_eq!(decider(&d.0, "0.7.9", &cle), Some(paquet.clone()));
        // Rouvert à jour : le paquet n'est plus plus récent, rien n'est fait,
        // et la tentative n'est pas changée en échec.
        assert_eq!(decider(&d.0, "0.7.10", &cle), None);
        assert!(marque(&paquet, "tentative").exists());
        assert!(!marque(&paquet, "echec").exists());
    }

    #[test]
    fn paquet_ancien_ou_courant_ignore() {
        let d = Dossier::nouveau("ancien");
        let paire = paire();
        let cle = paire.public_key().as_ref().to_vec();
        let paquet = deposer(&d.0, "0.7.10", &paire);
        assert_eq!(decider(&d.0, "0.7.10", &cle), None);
        assert_eq!(decider(&d.0, "0.8.0", &cle), None);
        assert!(!marque(&paquet, "tentative").exists());
        assert!(!marque(&paquet, "echec").exists());
    }

    #[test]
    fn controle_refait_avant_toute_installation() {
        let paire = paire();
        let cle = paire.public_key().as_ref().to_vec();
        let intact = |d: &Dossier, paquet: &Path| {
            assert_eq!(decider(&d.0, "0.7.9", &cle), None);
            assert!(!marque(paquet, "tentative").exists(), "rien n'est touché");
            assert!(!marque(paquet, "echec").exists(), "rien n'est touché");
        };
        // Paquet altéré après le téléchargement.
        let d = Dossier::nouveau("altere");
        let paquet = deposer(&d.0, "0.7.10", &paire);
        fs::write(&paquet, b"autre chose").unwrap();
        intact(&d, &paquet);
        // Empreintes modifiées : la signature ne tient plus.
        let d = Dossier::nouveau("sommes");
        let paquet = deposer(&d.0, "0.7.10", &paire);
        let sommes = d.0.join("SHA256SUMS-0.7.10.txt");
        let mut contenu = fs::read(&sommes).unwrap();
        contenu.push(b'\n');
        fs::write(&sommes, contenu).unwrap();
        intact(&d, &paquet);
        // Signées par une autre clé que celle attendue.
        let d = Dossier::nouveau("cle");
        let paquet = deposer(&d.0, "0.7.10", &self::paire());
        intact(&d, &paquet);
        // Paquet d'une version d'avant ce changement : ni empreintes ni signature.
        let d = Dossier::nouveau("sans-sommes");
        let paquet = deposer(&d.0, "0.7.10", &paire);
        fs::remove_file(d.0.join("SHA256SUMS-0.7.10.txt")).unwrap();
        intact(&d, &paquet);
        let d = Dossier::nouveau("sans-signature");
        let paquet = deposer(&d.0, "0.7.10", &paire);
        fs::remove_file(d.0.join("SHA256SUMS-0.7.10.txt.sig")).unwrap();
        intact(&d, &paquet);
        // Les empreintes ne donnent pas ce paquet.
        let d = Dossier::nouveau("absent");
        let paquet = d.0.join("MMail-0.7.10-setup.exe");
        fs::write(&paquet, b"x").unwrap();
        let sommes = b"0000000000000000000000000000000000000000000000000000000000000000  MMail-0.7.11-setup.exe\n";
        conserver_empreintes("setup", &paquet, "0.7.10", sommes, paire.sign(sommes).as_ref());
        intact(&d, &paquet);
    }

    #[test]
    fn le_plus_recent_des_paquets() {
        let d = Dossier::nouveau("recent");
        let paire = paire();
        let cle = paire.public_key().as_ref().to_vec();
        deposer(&d.0, "0.7.9", &paire);
        let recent = deposer(&d.0, "0.7.10", &paire);
        // Un téléchargement interrompu n'est jamais pris pour un paquet.
        fs::write(chemin_partiel(&d.0.join("MMail-0.7.11-setup.exe"), "MMail-0.7.11-setup.exe"), b"x").unwrap();
        assert_eq!(decider(&d.0, "0.7.8", &cle), Some(recent));
    }

    #[test]
    fn empreintes_gardees_pour_l_installeur_seulement() {
        let d = Dossier::nouveau("gardees");
        conserver_empreintes("appimage", &d.0.join("MMail-0.7.10-x86_64.AppImage"), "0.7.10", b"s", b"g");
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0, "le dossier d'une AppImage est celui de l'utilisateur");
        let sous = d.0.join("mises-a-jour");
        conserver_empreintes("setup", &sous.join("MMail-0.7.10-setup.exe"), "0.7.10", b"s", b"g");
        assert_eq!(fs::read(sous.join("SHA256SUMS-0.7.10.txt")).unwrap(), b"s");
        assert_eq!(fs::read(sous.join("SHA256SUMS-0.7.10.txt.sig")).unwrap(), b"g");
    }

    #[test]
    fn annexes_au_nettoyage() {
        for nom in [
            "SHA256SUMS-0.7.10.txt",
            "SHA256SUMS-0.7.10.txt.sig",
            "MMail-0.7.10-setup.exe.tentative",
            "MMail-0.7.10-setup.exe.echec",
        ] {
            assert!(annexe(nom), "{nom}");
            assert!(a_effacer("setup", nom), "{nom}");
            // Le dossier d'une AppImage est celui de l'utilisateur.
            assert!(!a_effacer("appimage", nom), "{nom}");
        }
        for nom in ["SHA256SUMS.txt", "SHA256SUMS-x.txt", "notes.txt", "MMail-0.7.10-setup.exe.bak"] {
            assert!(!annexe(nom), "{nom}");
            assert!(!a_effacer("setup", nom), "{nom}");
        }
        // Le paquet gardé garde ses annexes, et seulement les siennes.
        let garder = Path::new("/x/mises-a-jour/MMail-0.7.10-setup.exe");
        assert!(annexe_de(garder, "SHA256SUMS-0.7.10.txt"));
        assert!(annexe_de(garder, "SHA256SUMS-0.7.10.txt.sig"));
        assert!(annexe_de(garder, "MMail-0.7.10-setup.exe.tentative"));
        assert!(annexe_de(garder, "MMail-0.7.10-setup.exe.echec"));
        assert!(!annexe_de(garder, "SHA256SUMS-0.7.9.txt"));
        assert!(!annexe_de(garder, "MMail-0.7.9-setup.exe.echec"));
        assert!(!annexe_de(Path::new(""), "SHA256SUMS-0.7.10.txt"), "rien à garder");
    }

    #[test]
    fn dossier_absent_ou_vide() {
        assert_eq!(paquet_a_installer(""), "");
        let absent = std::env::temp_dir().join(format!("mmail-reprise-absent-{}", std::process::id()));
        assert_eq!(paquet_a_installer(&absent.to_string_lossy()), "");
    }

    /// Le parcours réel : le paquet publié de la 0.5.16 téléchargé comme le fait
    /// MMail, puis repris par un programme qui se croit en 0.5.15, avec la clé
    /// de MMEDIA.
    #[test]
    #[ignore = "télécharge le fichier des empreintes et le paquet Windows de la 0.5.16 sur GitHub"]
    fn paquet_publie_repris() {
        let d = Dossier::nouveau("publie");
        let destination = d.0.join("MMail-0.5.16-setup.exe");
        telecharger_paquet("0.5.16", "setup", &destination, &mut |_| {}).unwrap();
        assert!(d.0.join("SHA256SUMS-0.5.16.txt").exists());
        assert!(d.0.join("SHA256SUMS-0.5.16.txt.sig").exists());
        assert_eq!(decider(&d.0, "0.5.15", &CLE_EMPREINTES), Some(destination.clone()));
        assert_eq!(decider(&d.0, "0.5.15", &CLE_EMPREINTES), None);
        assert!(marque(&destination, "echec").exists());
    }
}
