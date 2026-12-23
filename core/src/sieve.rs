// SPDX-License-Identifier: GPL-3.0-or-later
//! Client ManageSieve (RFC 5804) : les scripts de tri que le serveur de
//! messagerie exécute lui-même à l'arrivée du courrier (Dovecot, Mailcow).
//!
//! La connexion commence en clair et passe en TLS (`STARTTLS`) avant toute
//! authentification ; un serveur qui ne le propose pas est refusé. Mêmes
//! autorités de certification que le client IMAP.

use std::io::{Read, Write};
use std::sync::Arc;

use crate::imap::{configuration_tls, joindre, Erreur, Resultat, DELAI};

pub const PORT: u16 = 4190;

/// Longueur au-delà de laquelle une ligne ou un script est tenu pour aberrant.
const LIGNE_MAX: usize = 65_536;
const SCRIPT_MAX: usize = 1_048_576;

pub(crate) trait Flux: Read + Write {}
impl<T: Read + Write> Flux for T {}

/// Une ligne du serveur : ses chaînes, et ce qui les entoure.
#[derive(Debug, Default, PartialEq)]
struct Ligne {
    chaines: Vec<String>,
    mots: String,
}

pub struct Client {
    flux: Box<dyn Flux>,
}

impl Client {
    pub fn ouvrir(hote: &str, utilisateur: &str, mot_de_passe: &str) -> Resultat<Client> {
        let nom = rustls::pki_types::ServerName::try_from(hote.to_string())
            .map_err(|_| Erreur::Reseau(format!("nom de serveur invalide : {hote}")))?;
        let mut tcp = joindre(hote, PORT)?;
        tcp.set_read_timeout(Some(DELAI))?;
        tcp.set_write_timeout(Some(DELAI))?;
        demander_tls(&mut tcp)?;
        let connexion = rustls::ClientConnection::new(Arc::new(configuration_tls()?), nom)
            .map_err(|e| Erreur::Reseau(e.to_string()))?;
        let mut client = Client { flux: Box::new(rustls::StreamOwned::new(connexion, tcp)) };
        // Les capacités sont redites une fois la connexion chiffrée.
        reponse(&mut client.flux)?;
        client.authentifier(utilisateur, mot_de_passe)?;
        Ok(client)
    }

    #[cfg(test)]
    pub(crate) fn sur(flux: Box<dyn Flux>) -> Client {
        Client { flux }
    }

    fn authentifier(&mut self, utilisateur: &str, mot_de_passe: &str) -> Resultat<()> {
        let jeton = crate::smtp::base64(format!("\0{utilisateur}\0{mot_de_passe}").as_bytes());
        self.commande(&format!("AUTHENTICATE \"PLAIN\" \"{jeton}\"")).map(|_| ())
    }

    /// Noms des scripts de la boîte, et celui qui est actif.
    pub fn lister(&mut self) -> Resultat<(Vec<String>, Option<String>)> {
        let mut actif = None;
        let mut noms = Vec::new();
        for ligne in self.commande("LISTSCRIPTS")? {
            let Some(nom) = ligne.chaines.into_iter().next() else { continue };
            if ligne.mots.eq_ignore_ascii_case("ACTIVE") {
                actif = Some(nom.clone());
            }
            noms.push(nom);
        }
        Ok((noms, actif))
    }

    pub fn lire(&mut self, nom: &str) -> Resultat<String> {
        let lignes = self.commande(&format!("GETSCRIPT {}", citer(nom)?))?;
        lignes
            .into_iter()
            .find_map(|l| l.chaines.into_iter().next())
            .ok_or_else(|| Erreur::Protocole("script vide ou absent".into()))
    }

    /// Dépose un script, que le serveur vérifie ; il ne l'active pas.
    pub fn deposer(&mut self, nom: &str, script: &str) -> Resultat<()> {
        self.commande(&format!("PUTSCRIPT {} {{{}+}}\r\n{script}", citer(nom)?, script.len())).map(|_| ())
    }

    /// Rend un script actif, à la place du précédent ; aucun si `nom` est vide.
    pub fn activer(&mut self, nom: &str) -> Resultat<()> {
        self.commande(&format!("SETACTIVE {}", citer(nom)?)).map(|_| ())
    }

    #[cfg(test)]
    pub fn supprimer(&mut self, nom: &str) -> Resultat<()> {
        self.commande(&format!("DELETESCRIPT {}", citer(nom)?)).map(|_| ())
    }

    /// Ferme la session ; un `LOGOUT` perdu n'y change rien.
    pub fn fermer(mut self) {
        let _ = self.commande("LOGOUT");
    }

    fn commande(&mut self, ligne: &str) -> Resultat<Vec<Ligne>> {
        ecrire(&mut self.flux, ligne)?;
        reponse(&mut self.flux)
    }
}

fn ecrire<F: Write>(flux: &mut F, ligne: &str) -> Resultat<()> {
    flux.write_all(format!("{ligne}\r\n").as_bytes())?;
    flux.flush()?;
    Ok(())
}

/// Salutation en clair, puis `STARTTLS`. La lecture se fait octet par octet :
/// rien de ce qui suit la réponse n'est pris avant le chiffrement.
fn demander_tls<F: Read + Write>(flux: &mut F) -> Resultat<()> {
    let capacites = reponse(flux)?;
    if !capacites.iter().any(|l| l.chaines.first().is_some_and(|c| c.eq_ignore_ascii_case("STARTTLS"))) {
        return Err(Erreur::Refuse("le serveur ne propose pas de connexion chiffrée".into()));
    }
    ecrire(flux, "STARTTLS")?;
    reponse(flux).map(|_| ())
}

/// Lit jusqu'à la conclusion (`OK`, `NO`, `BYE`). L'erreur porte le texte du
/// serveur, jamais la commande, qui peut contenir les identifiants.
fn reponse<F: Read>(flux: &mut F) -> Resultat<Vec<Ligne>> {
    let mut lignes = Vec::new();
    loop {
        let (ligne, conclusion) = lire_ligne(flux)?;
        if !conclusion {
            if lignes.len() >= 1000 {
                return Err(Erreur::Protocole("réponse trop longue".into()));
            }
            lignes.push(ligne);
            continue;
        }
        let mot = ligne.mots.split([' ', '(']).next().unwrap_or_default().to_ascii_uppercase();
        let texte = ligne.chaines.last().cloned().unwrap_or(ligne.mots);
        return match mot.as_str() {
            "OK" => Ok(lignes),
            "NO" => Err(Erreur::Refuse(texte)),
            "BYE" => Err(Erreur::Reseau(texte)),
            _ => Err(Erreur::Protocole("réponse inattendue".into())),
        };
    }
}

/// Une ligne, littéraux compris, et si c'est une conclusion : elle seule
/// commence par un mot, les données par une chaîne.
fn lire_ligne<F: Read>(flux: &mut F) -> Resultat<(Ligne, bool)> {
    let mut chaines = Vec::new();
    let mut mots = Vec::new();
    let mut conclusion = None;
    loop {
        if mots.len() > LIGNE_MAX || chaines.len() > 1000 {
            return Err(Erreur::Protocole("ligne trop longue".into()));
        }
        let c = octet(flux)?;
        if !matches!(c, b'\r' | b'\n') {
            conclusion.get_or_insert(!matches!(c, b'"' | b'{'));
        }
        match c {
            // Une ligne vide ne dit rien : la suivante.
            b'\n' if conclusion.is_none() => {}
            b'\n' => break,
            b'\r' => {}
            b'"' => chaines.push(entre_guillemets(flux)?),
            b'{' => chaines.push(litteral(flux)?),
            c => mots.push(c),
        }
    }
    let mots = String::from_utf8_lossy(&mots).trim().to_string();
    Ok((Ligne { chaines, mots }, conclusion == Some(true)))
}

fn entre_guillemets<F: Read>(flux: &mut F) -> Resultat<String> {
    let mut chaine = Vec::new();
    loop {
        match octet(flux)? {
            b'"' => return Ok(String::from_utf8_lossy(&chaine).into_owned()),
            b'\\' => chaine.push(octet(flux)?),
            c => chaine.push(c),
        }
        if chaine.len() > LIGNE_MAX {
            return Err(Erreur::Protocole("chaîne trop longue".into()));
        }
    }
}

/// `{taille}`, fin de ligne, puis autant d'octets.
fn litteral<F: Read>(flux: &mut F) -> Resultat<String> {
    let mut taille = 0usize;
    loop {
        match octet(flux)? {
            c @ b'0'..=b'9' => taille = taille * 10 + usize::from(c - b'0'),
            b'+' | b'}' | b'\r' => {}
            b'\n' => break,
            _ => return Err(Erreur::Protocole("taille illisible".into())),
        }
        if taille > SCRIPT_MAX {
            return Err(Erreur::Protocole("script trop volumineux".into()));
        }
    }
    let mut contenu = vec![0; taille];
    flux.read_exact(&mut contenu)?;
    Ok(String::from_utf8_lossy(&contenu).into_owned())
}

fn octet<F: Read>(flux: &mut F) -> Resultat<u8> {
    let mut un = [0];
    flux.read_exact(&mut un)?;
    Ok(un[0])
}

fn citer(nom: &str) -> Resultat<String> {
    if !crate::imap::citable(nom) {
        return Err(Erreur::Protocole("nom de script impossible".into()));
    }
    Ok(format!("\"{}\"", nom.replace('\\', "\\\\").replace('"', "\\\"")))
}

#[cfg(test)]
pub(crate) mod essais {
    use super::*;
    use std::io::Cursor;
    use std::sync::Mutex;

    /// Faux serveur : ses réponses, écrites d'avance, et ce qu'il a reçu.
    pub struct Faux {
        sortie: Cursor<Vec<u8>>,
        recu: Arc<Mutex<Vec<u8>>>,
    }
    impl Read for Faux {
        fn read(&mut self, tampon: &mut [u8]) -> std::io::Result<usize> {
            self.sortie.read(tampon)
        }
    }
    impl Write for Faux {
        fn write(&mut self, octets: &[u8]) -> std::io::Result<usize> {
            self.recu.lock().unwrap().extend_from_slice(octets);
            Ok(octets.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    pub fn faux(reponses: &str) -> (Faux, Arc<Mutex<Vec<u8>>>) {
        let recu = Arc::new(Mutex::new(Vec::new()));
        (Faux { sortie: Cursor::new(reponses.as_bytes().to_vec()), recu: recu.clone() }, recu)
    }

    #[test]
    fn dialogue() {
        let script = "keep;\r\n# é\r\n";
        let (f, recu) = faux(&format!(
            "OK\r\n\"sogo\"\r\n\"mon \\\"tri\\\"\" ACTIVE\r\nOK \"Listscripts completed.\"\r\n\
             {{{}}}\r\n{script}\r\nOK\r\nNO {{7}}\r\nligne 1\r\n",
            script.len()
        ));
        let mut c = Client::sur(Box::new(f));
        c.authentifier("a@exemple.fr", "secret").unwrap();
        assert_eq!(c.lister().unwrap(), (vec!["sogo".into(), "mon \"tri\"".into()], Some("mon \"tri\"".into())));
        assert_eq!(c.lire("sogo").unwrap(), script);
        let refus = c.deposer("x", "é;").unwrap_err();
        assert!(matches!(&refus, Erreur::Refuse(m) if m == "ligne 1"), "{refus}");
        let recu = String::from_utf8(recu.lock().unwrap().clone()).unwrap();
        assert!(recu.contains("PUTSCRIPT \"x\" {3+}\r\né;\r\n"), "{recu}");
    }

    #[test]
    fn jamais_en_clair() {
        let (mut f, recu) = faux("\"SASL\" \"PLAIN\"\r\nOK\r\n");
        assert!(demander_tls(&mut f).is_err());
        assert!(recu.lock().unwrap().is_empty());
        let (mut f, recu) = faux("\"SASL\" \"\"\r\n\"STARTTLS\"\r\nOK \"pret\"\r\nOK\r\nsuite");
        demander_tls(&mut f).unwrap();
        assert_eq!(*recu.lock().unwrap(), b"STARTTLS\r\n");
        let mut suite = String::new();
        f.read_to_string(&mut suite).unwrap();
        assert_eq!(suite, "suite");
    }

    #[test]
    fn reponses_aberrantes() {
        for texte in ["{99999999}\r\n", "{abc}\r\n", "\"coupe", "", "QUOI\r\n", "BYE \"trop de connexions\"\r\n"] {
            assert!(reponse(&mut Cursor::new(texte.as_bytes().to_vec())).is_err(), "{texte}");
        }
        assert!(citer("a\r\nLOGOUT").is_err());
    }
}
