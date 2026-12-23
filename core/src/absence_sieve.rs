// SPDX-License-Identifier: GPL-3.0-or-later
//! Réponse automatique d'absence d'une boîte IMAP dont le serveur accepte les
//! scripts Sieve (Mailcow, Dovecot) : c'est lui qui répond, MMail ouvert ou
//! fermé.
//!
//! MMail dépose son propre script (`NOM`) et le rend actif. Un serveur n'en
//! exécute qu'un : celui qui l'était — les filtres du webmail — est repris par
//! `include`, et redevient actif à l'arrêt. Le réglage est gardé en tête du
//! script, en commentaire : un autre poste le relit, et l'arrêt ne perd pas
//! le texte.
//!
//! Sieve ne répond de lui-même ni aux listes de diffusion ni aux automates
//! (RFC 5230 § 4.6), et ici une fois par semaine au plus à chaque personne. Un
//! message que le serveur tient pour indésirable reste sans réponse.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::imap::{Erreur, Resultat};
use crate::microsoft::absence::{Absence, Reglage};
use crate::sieve::Client;

const NOM: &str = "mmail-absence";
const MARQUE: &str = "# reglage: ";

/// Ce que le script garde du réglage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Garde {
    programmee: bool,
    debut: i64,
    fin: i64,
    audience: String,
    interne: String,
    externe: String,
    alias: String,
    /// Script actif avant celui-ci, repris tant que dure l'absence.
    precedent: String,
}

impl Default for Garde {
    fn default() -> Garde {
        Garde {
            programmee: false,
            debut: 0,
            fin: 0,
            audience: "all".into(),
            interne: String::new(),
            externe: String::new(),
            alias: String::new(),
            precedent: String::new(),
        }
    }
}

struct Etat {
    garde: Garde,
    /// Le script de MMail est l'actif.
    active: bool,
    /// Script actif, ou à reprendre, autre que celui de MMail.
    precedent: String,
}

pub fn lire(hote: &str, utilisateur: &str, mot_de_passe: &str) -> Resultat<Absence> {
    let mut client = Client::ouvrir(hote, utilisateur, mot_de_passe)?;
    let etat = etat(&mut client);
    client.fermer();
    Ok(montrer(etat?))
}

/// Écrit le réglage, puis le relit : ce qui s'affiche ensuite est ce que le
/// serveur a gardé.
pub fn poser(hote: &str, utilisateur: &str, mot_de_passe: &str, reglage: &Reglage) -> Resultat<Absence> {
    let mut client = Client::ouvrir(hote, utilisateur, mot_de_passe)?;
    let etat = poser_par(&mut client, utilisateur, reglage);
    client.fermer();
    Ok(montrer(etat?))
}

fn etat(client: &mut Client) -> Resultat<Etat> {
    let (noms, actif) = client.lister()?;
    let garde = if noms.iter().any(|n| n == NOM) { relire(&client.lire(NOM)?) } else { Garde::default() };
    let active = actif.as_deref() == Some(NOM);
    let precedent = match actif {
        Some(nom) if nom != NOM => nom,
        // Effacé depuis : il n'y a plus rien à reprendre.
        Some(_) if noms.contains(&garde.precedent) => garde.precedent.clone(),
        _ => String::new(),
    };
    Ok(Etat { garde, active, precedent })
}

fn montrer(e: Etat) -> Absence {
    let g = e.garde;
    Absence {
        active: e.active,
        programmee: g.programmee,
        debut: g.debut,
        fin: g.fin,
        audience: g.audience,
        interne: g.interne,
        externe: g.externe,
        alias: g.alias,
    }
}

fn poser_par(client: &mut Client, utilisateur: &str, r: &Reglage) -> Resultat<Etat> {
    let avant = etat(client)?;
    let garde = Garde {
        programmee: r.programmee,
        debut: r.debut,
        fin: r.fin,
        audience: r.audience.clone(),
        interne: r.interne.clone().unwrap_or(avant.garde.interne),
        externe: r.externe.clone().unwrap_or(avant.garde.externe),
        alias: r.alias.clone().unwrap_or(avant.garde.alias),
        precedent: avant.precedent.clone(),
    };
    if r.active {
        // Deux réponses partiraient pour un même message.
        if !avant.precedent.is_empty() && repond_deja(&client.lire(&avant.precedent)?) {
            return Err(Erreur::Refuse(
                "une réponse automatique est déjà réglée dans le webmail ; arrêtez-la d'abord dans ses préférences"
                    .into(),
            ));
        }
        client.deposer(NOM, &script(&garde, utilisateur)?)?;
        if !avant.active {
            client.activer(NOM)?;
        }
    } else {
        // Arrêter d'abord : un dépôt refusé ne laisse pas la réponse en place.
        if avant.active {
            client.activer(&avant.precedent)?;
        }
        client.deposer(NOM, &entete(&garde)?)?;
    }
    etat(client)
}

/// Vrai si un script du serveur répond lui-même aux messages.
fn repond_deja(script: &str) -> bool {
    script.lines().any(|l| {
        let l = l.trim_start();
        !l.starts_with('#') && !l.starts_with("require") && l.contains("vacation")
    })
}

fn relire(script: &str) -> Garde {
    script
        .lines()
        .find_map(|l| l.strip_prefix(MARQUE))
        .and_then(crate::rendu::base64)
        .and_then(|octets| serde_json::from_slice(&octets).ok())
        .unwrap_or_default()
}

fn entete(g: &Garde) -> Resultat<String> {
    let json = serde_json::to_string(g).map_err(|e| Erreur::Protocole(e.to_string()))?;
    Ok(format!(
        "# Absence reglee par MMail (Reglages > Reponse automatique d'absence).\r\n{MARQUE}{}\r\n",
        crate::smtp::base64(json.as_bytes())
    ))
}

fn script(g: &Garde, utilisateur: &str) -> Resultat<String> {
    let refus = |m: &str| Err(Erreur::Refuse(m.into()));
    let domaine = utilisateur.rsplit_once('@').map(|(_, d)| d).unwrap_or_default();
    if g.interne.trim().is_empty() {
        return refus("le message d'absence est vide");
    }
    if g.audience != "all" && (g.audience != "none" || domaine.is_empty()) {
        return refus("ce serveur ne sait répondre qu'à tout le monde, ou aux seules adresses de votre domaine");
    }
    let alias: Vec<&str> = g.alias.split([',', ';', ' ', '\n']).map(str::trim).filter(|a| !a.is_empty()).collect();
    if let Some(a) = alias.iter().find(|a| !a.split_once('@').is_some_and(|(n, d)| !n.is_empty() && d.contains('.'))) {
        return refus(&format!("adresse illisible : {a}"));
    }
    let mut conditions = vec!["not header :contains \"X-Spam-Flag\" \"YES\"".to_string()];
    if g.programmee {
        if g.fin <= g.debut {
            return refus("la fin doit suivre le début");
        }
        conditions.push(borne(g.debut, "gt", "ge")?);
        conditions.push(borne(g.fin, "lt", "lt")?);
    }
    let adresses = if alias.is_empty() {
        String::new()
    } else {
        format!(" :addresses [{}]", alias.iter().map(|a| chaine(a)).collect::<Vec<_>>().join(", "))
    };
    // Une nouvelle absence, ou un nouveau texte, répond de nouveau à tous.
    let reponse = |texte: &str| {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (texte, g.debut, g.fin).hash(&mut h);
        format!(
            "vacation :days 7 :handle \"mmail-{:x}\" :subject \"Réponse automatique : ${{objet}}\"{adresses} {};",
            h.finish(),
            chaine(&texte.trim().replace("\r\n", "\n").replace('\n', "\r\n"))
        )
    };
    let interieur = format!("address :domain :is \"from\" {}", chaine(domaine));
    let actions = if g.audience == "none" {
        format!("  if {interieur} {{\r\n    {}\r\n  }}\r\n", reponse(&g.interne))
    } else if g.externe.trim().is_empty() || g.externe == g.interne || domaine.is_empty() {
        format!("  {}\r\n", reponse(&g.interne))
    } else {
        format!(
            "  if {interieur} {{\r\n    {}\r\n  }} else {{\r\n    {}\r\n  }}\r\n",
            reponse(&g.interne),
            reponse(&g.externe)
        )
    };
    let suite = if g.precedent.is_empty() {
        String::new()
    } else {
        format!("include :personal :optional {};\r\n", chaine(&g.precedent))
    };
    Ok(format!(
        "{}require [\"vacation\", \"variables\", \"date\", \"relational\", \"include\"];\r\n\
         set \"dollar\" \"$\";\r\n\
         if header :matches \"Subject\" \"*\" {{\r\n  set \"objet\" \"${{1}}\";\r\n}}\r\n\
         if allof(\r\n  {},\r\n  true\r\n) {{\r\n{actions}}}\r\n{suite}",
        entete(g)?,
        conditions.join(",\r\n  ")
    ))
}

/// Avant ou après un instant : le jour seul, ou ce jour-là à l'heure dite.
/// En temps universel : l'heure d'été du serveur n'y change rien.
fn borne(ms: i64, jour: &str, heure: &str) -> Resultat<String> {
    let d = DateTime::<Utc>::from_timestamp_millis(ms).ok_or_else(|| Erreur::Refuse("date impossible".into()))?;
    let (j, h) = (d.format("%Y-%m-%d"), d.format("%H:%M:%S"));
    Ok(format!(
        "anyof(currentdate :zone \"+0000\" :value \"{jour}\" \"date\" \"{j}\", \
         allof(currentdate :zone \"+0000\" :is \"date\" \"{j}\", \
         currentdate :zone \"+0000\" :value \"{heure}\" \"time\" \"{h}\"))"
    ))
}

/// Chaîne Sieve. « ${ » y ouvrirait une variable : le dollar passe par une.
fn chaine(texte: &str) -> String {
    format!("\"{}\"", texte.replace('\\', "\\\\").replace('"', "\\\"").replace("${", "${dollar}{"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sieve::essais::faux;

    // 24/12/2026 17 h et 04/01/2027 7 h 30, temps universel.
    const DEBUT: i64 = 1_798_131_600_000;
    const FIN: i64 = 1_799_047_800_000;

    fn garde() -> Garde {
        Garde {
            programmee: true,
            debut: DEBUT,
            fin: FIN,
            audience: "all".into(),
            interne: "Bonjour,\nabsent \"loin\" ${1}".into(),
            externe: "Fermé".into(),
            alias: "contact@exemple.fr; b@exemple.fr".into(),
            precedent: "sogo".into(),
        }
    }
    fn reglage() -> Reglage {
        Reglage {
            active: true,
            programmee: false,
            debut: 0,
            fin: 0,
            audience: "all".into(),
            interne: Some("Absent".into()),
            externe: None,
            alias: None,
        }
    }

    #[test]
    fn script_complet() {
        let s = script(&garde(), "a@exemple.fr").unwrap();
        assert_eq!(relire(&s), garde());
        for attendu in [
            "absent \\\"loin\\\" ${dollar}{1}",
            "\"gt\" \"date\" \"2026-12-24\"",
            "\"ge\" \"time\" \"17:00:00\"",
            "\"lt\" \"time\" \"07:30:00\"",
            ":addresses [\"contact@exemple.fr\", \"b@exemple.fr\"]",
            "if address :domain :is \"from\" \"exemple.fr\"",
            "include :personal :optional \"sogo\";",
            "X-Spam-Flag",
        ] {
            assert!(s.contains(attendu), "{attendu}\n{s}");
        }
        assert_eq!(s.matches("vacation :days").count(), 2);
        let un = script(&Garde { externe: String::new(), programmee: false, ..garde() }, "a@exemple.fr").unwrap();
        assert_eq!(un.matches("vacation :days").count(), 1);
        assert!(!un.contains("currentdate"));
    }

    #[test]
    fn refus() {
        for g in [
            Garde { interne: " ".into(), ..garde() },
            Garde { fin: DEBUT, ..garde() },
            Garde { audience: "contactsOnly".into(), ..garde() },
            Garde { alias: "contact".into(), ..garde() },
        ] {
            assert!(script(&g, "a@exemple.fr").is_err(), "{g:?}");
        }
    }

    #[test]
    fn pose_a_cote_des_filtres() {
        let voulu = Garde { interne: "Absent".into(), precedent: "sogo".into(), ..Default::default() };
        let depose = script(&voulu, "a@exemple.fr").unwrap();
        let (f, recu) = faux(&format!(
            "\"sogo\" ACTIVE\r\nOK\r\n{{6}}\r\nkeep;\n\r\nOK\r\nOK\r\nOK\r\n\
             \"sogo\"\r\n\"mmail-absence\" ACTIVE\r\nOK\r\n{{{}}}\r\n{depose}\r\nOK\r\n",
            depose.len()
        ));
        let e = poser_par(&mut Client::sur(Box::new(f)), "a@exemple.fr", &reglage()).unwrap();
        assert!(e.active);
        assert_eq!((e.precedent.as_str(), e.garde.interne.as_str()), ("sogo", "Absent"));
        let recu = String::from_utf8(recu.lock().unwrap().clone()).unwrap();
        assert!(recu.contains(&depose) && recu.contains("SETACTIVE \"mmail-absence\"\r\n"), "{recu}");
    }

    #[test]
    fn arret_rend_les_filtres() {
        let s = script(&garde(), "a@exemple.fr").unwrap();
        let liste = "\"sogo\"\r\n\"mmail-absence\" ACTIVE\r\nOK\r\n";
        let lu = format!("{{{}}}\r\n{s}\r\nOK\r\n", s.len());
        let (f, recu) = faux(&format!("{liste}{lu}OK\r\nOK\r\n\"sogo\" ACTIVE\r\n\"mmail-absence\"\r\nOK\r\n{lu}"));
        let arret = Reglage { active: false, interne: None, ..reglage() };
        let e = poser_par(&mut Client::sur(Box::new(f)), "a@exemple.fr", &arret).unwrap();
        assert!(!e.active);
        let recu = String::from_utf8(recu.lock().unwrap().clone()).unwrap();
        let (activation, depot) = (recu.find("SETACTIVE \"sogo\"").unwrap(), recu.find("PUTSCRIPT").unwrap());
        assert!(activation < depot, "{recu}");
        assert_eq!(relire(&recu[depot..]).interne, garde().interne, "le texte reste");
        assert!(!recu.contains("vacation"));
    }

    #[test]
    fn jamais_deux_reponses() {
        let sogo = "require [\"vacation\"];\r\nvacation :days 7 text:\r\nAbsent\r\n.\r\n;\r\n";
        assert!(repond_deja(sogo));
        assert!(!repond_deja("require [\"vacation\"];\r\n# vacation\r\nkeep;"));
        let (f, recu) = faux(&format!("\"sogo\" ACTIVE\r\nOK\r\n{{{}}}\r\n{sogo}\r\nOK\r\n", sogo.len()));
        assert!(poser_par(&mut Client::sur(Box::new(f)), "a@exemple.fr", &reglage()).is_err());
        assert!(!String::from_utf8_lossy(&recu.lock().unwrap()).contains("PUTSCRIPT"));
    }
}
