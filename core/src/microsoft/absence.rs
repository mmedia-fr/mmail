// SPDX-License-Identifier: GPL-3.0-or-later
//! Réponse automatique d'absence d'une boîte Microsoft 365.
//!
//! C'est Exchange qui répond, MMail ouvert ou fermé : MMail ne fait que lire
//! et écrire le réglage de la boîte (`mailboxSettings/automaticRepliesSetting`
//! de Graph), celui-là même qu'Outlook montre sous « Réponses automatiques ».
//! Il demande la portée des réglages de la boîte (`PORTEE_REGLAGES`).
//!
//! Exchange garde les textes en HTML ; MMail les montre et les écrit en texte
//! brut. Un texte auquel on n'a pas touché n'est pas renvoyé : une mise en
//! forme faite dans Outlook survit à un changement de dates.

use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{appeler, reponse_json, succes, Transport, GRAPH, REPONSE_MAX};
use crate::http::{self, Demande};
use crate::oauth::ErreurOAuth;

/// La réponse automatique d'une boîte, telle que l'interface la montre.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Absence {
    pub active: bool,
    /// Entre `debut` et `fin` seulement ; sinon, jusqu'à ce qu'on l'arrête.
    pub programmee: bool,
    /// Millisecondes depuis 1970, 0 si Exchange n'en donne pas.
    pub debut: i64,
    pub fin: i64,
    /// À qui répondre hors de l'organisation : `none`, `contactsOnly`, `all`.
    pub audience: String,
    pub interne: String,
    pub externe: String,
    /// Autres adresses de la boîte pour lesquelles répondre. Exchange les
    /// connaît ; un serveur Sieve doit les apprendre (`absence_sieve`).
    pub alias: String,
}

/// Ce que l'interface demande d'écrire. Un texte absent reste celui de la
/// boîte.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Reglage {
    pub active: bool,
    pub programmee: bool,
    #[serde(default)]
    pub debut: i64,
    #[serde(default)]
    pub fin: i64,
    pub audience: String,
    #[serde(default)]
    pub interne: Option<String>,
    #[serde(default)]
    pub externe: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
}

pub fn lire(jeton: &str) -> Result<Absence, ErreurOAuth> {
    lire_par(&mut |d: &Demande| http::envoyer(d), jeton)
}

fn lire_par(t: &mut Transport, jeton: &str) -> Result<Absence, ErreurOAuth> {
    let url = format!("{GRAPH}/mailboxSettings/automaticRepliesSetting");
    let r = reponse_json(&appeler(t, jeton, "GET", &url, "", b"", REPONSE_MAX)?)?;
    let texte = |cle: &str| r.get(cle).and_then(Value::as_str).unwrap_or_default();
    let statut = texte("status");
    let audience = match texte("externalAudience") {
        a if a.eq_ignore_ascii_case("all") => "all",
        a if a.eq_ignore_ascii_case("contactsOnly") => "contactsOnly",
        _ => "none",
    };
    Ok(Absence {
        active: statut.eq_ignore_ascii_case("alwaysEnabled") || statut.eq_ignore_ascii_case("scheduled"),
        programmee: statut.eq_ignore_ascii_case("scheduled"),
        debut: instant(r.get("scheduledStartDateTime")),
        fin: instant(r.get("scheduledEndDateTime")),
        audience: audience.into(),
        interne: en_texte(texte("internalReplyMessage")),
        externe: en_texte(texte("externalReplyMessage")),
        alias: String::new(),
    })
}

/// Écrit le réglage, puis le relit : ce qui s'affiche ensuite est ce que la
/// boîte a gardé.
pub fn poser(jeton: &str, reglage: &Reglage) -> Result<Absence, ErreurOAuth> {
    poser_par(&mut |d: &Demande| http::envoyer(d), jeton, reglage)
}

fn poser_par(t: &mut Transport, jeton: &str, reglage: &Reglage) -> Result<Absence, ErreurOAuth> {
    let corps = json!({ "automaticRepliesSetting": corps_de(reglage)? }).to_string();
    let url = format!("{GRAPH}/mailboxSettings");
    succes(&appeler(t, jeton, "PATCH", &url, "application/json", corps.as_bytes(), REPONSE_MAX)?)?;
    lire_par(t, jeton)
}

fn corps_de(r: &Reglage) -> Result<Value, ErreurOAuth> {
    let statut = match (r.active, r.programmee) {
        (false, _) => "disabled",
        (true, false) => "alwaysEnabled",
        (true, true) => "scheduled",
    };
    if !matches!(r.audience.as_str(), "all" | "contactsOnly" | "none") {
        return Err(ErreurOAuth::refus("absence", &format!("destinataires inconnus : {}", r.audience)));
    }
    let mut corps = json!({ "status": statut, "externalAudience": r.audience });
    if statut == "scheduled" {
        if r.fin <= r.debut {
            return Err(ErreurOAuth::refus("absence", "la fin doit suivre le début"));
        }
        corps["scheduledStartDateTime"] = moment(r.debut)?;
        corps["scheduledEndDateTime"] = moment(r.fin)?;
    }
    if let Some(texte) = &r.interne {
        corps["internalReplyMessage"] = en_html(texte).into();
    }
    if let Some(texte) = &r.externe {
        corps["externalReplyMessage"] = en_html(texte).into();
    }
    Ok(corps)
}

/// Texte d'Exchange en texte brut, sans la marque d'encodage (U+FEFF) par
/// laquelle Outlook commence les siens.
fn en_texte(html: &str) -> String {
    crate::index::html_vers_texte(html.trim_start_matches('\u{feff}'))
}

/// Texte brut en HTML : Exchange prend tel quel ce qu'on lui donne, et les
/// retours à la ligne s'y perdraient.
fn en_html(texte: &str) -> String {
    crate::rendu::echapper(texte.trim()).replace("\r\n", "\n").replace('\n', "<br>\n")
}

fn moment(ms: i64) -> Result<Value, ErreurOAuth> {
    let d =
        DateTime::<Utc>::from_timestamp_millis(ms).ok_or_else(|| ErreurOAuth::refus("absence", "date impossible"))?;
    Ok(json!({ "dateTime": d.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" }))
}

/// `dateTimeTimeZone` de Graph en millisecondes ; 0 s'il manque ou ne se lit
/// pas. Exchange répond en UTC, mais le fuseau est dit : on le suit.
fn instant(v: Option<&Value>) -> i64 {
    let texte = |cle: &str| v.and_then(|v| v.get(cle)).and_then(Value::as_str).unwrap_or_default();
    let Ok(naif) = NaiveDateTime::parse_from_str(texte("dateTime").trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S%.f")
    else {
        return 0;
    };
    let fuseau = crate::agenda::fuseau(texte("timeZone"), &[]).unwrap_or(chrono_tz::UTC);
    fuseau.from_local_datetime(&naif).earliest().map(|d| d.timestamp_millis()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGLAGE: &str = "https://graph.microsoft.com/v1.0/me/mailboxSettings/automaticRepliesSetting";
    const BOITE: &str = "https://graph.microsoft.com/v1.0/me/mailboxSettings";
    const LUE: &str = r#"{"status":"scheduled","externalAudience":"all",
        "scheduledStartDateTime":{"dateTime":"2026-12-24T17:00:00.0000000","timeZone":"UTC"},
        "scheduledEndDateTime":{"dateTime":"2027-01-04T08:00:00.0000000","timeZone":"Romance Standard Time"},
        "internalReplyMessage":"<html>\n<body>\n<div>Bonjour,</div>\n<div>Je reviens le 4 &amp; je r&#233;ponds.</div>\n</body>\n</html>\n",
        "externalReplyMessage":""}"#;
    /// 24/12/2026 17 h UTC ; 4/01/2027 8 h à Paris, soit 7 h UTC.
    const DEBUT: i64 = 1_798_131_600_000;
    const FIN: i64 = 1_799_046_000_000;

    /// Un faux Graph : chaque appel est noté (méthode, adresse, corps), et
    /// tous rendent `lue`.
    fn graph<'a>(
        journal: &'a mut Vec<(String, String, Value)>,
        statut: u16,
        lue: &'a str,
    ) -> impl FnMut(&Demande) -> crate::imap::Resultat<http::Reponse> + 'a {
        move |d: &Demande| {
            journal.push((d.methode.into(), d.url.into(), serde_json::from_slice(d.corps).unwrap_or(Value::Null)));
            Ok(http::Reponse {
                statut,
                type_contenu: "application/json".into(),
                redirection: None,
                corps: lue.as_bytes().to_vec(),
                adresse: String::new(),
                entetes: Vec::new(),
            })
        }
    }

    fn reglage() -> Reglage {
        Reglage {
            active: true,
            programmee: true,
            debut: DEBUT,
            fin: FIN,
            audience: "all".into(),
            interne: Some("Bonjour,\nabsent <jusqu'au> 4".into()),
            externe: None,
            alias: None,
        }
    }

    /// Un texte écrit par Outlook : marque d'encodage, styles de Word.
    #[test]
    fn texte_d_outlook() {
        let html = "\u{feff}<html xmlns:o=\"urn:x\"><head><meta charset=unicode><style><!--\n/* Styles */\n\
            p.MsoNormal\n\t{margin:0cm;}\n--></style></head><body lang=FR><div class=WordSection1>\
            <p class=MsoNormal><span>Bonjour,<o:p></o:p></span></p></div></body></html>";
        assert_eq!(en_texte(html).trim(), "Bonjour,");
        assert!(!en_texte(html).contains('\u{feff}'));
    }

    #[test]
    fn lecture_du_reglage() {
        let mut journal = Vec::new();
        let a = lire_par(&mut graph(&mut journal, 200, LUE), "J").unwrap();
        assert!(a.active && a.programmee);
        assert_eq!(a.audience, "all");
        assert_eq!(a.interne, "Bonjour,\nJe reviens le 4 & je réponds.");
        assert_eq!(a.externe, "");
        assert_eq!((a.debut, a.fin), (DEBUT, FIN));
        assert_eq!(journal.len(), 1);
        assert_eq!((journal[0].0.as_str(), journal[0].1.as_str()), ("GET", REGLAGE));
        // Rien de réglé, ou une réponse sans dates : ni panne, ni date fausse.
        let mut journal = Vec::new();
        let a = lire_par(&mut graph(&mut journal, 200, r#"{"status":"disabled"}"#), "J").unwrap();
        assert_eq!(a, Absence { audience: "none".into(), ..Default::default() });
    }

    #[test]
    fn ecriture_puis_relecture() {
        let mut journal = Vec::new();
        let a = poser_par(&mut graph(&mut journal, 200, LUE), "J", &reglage()).unwrap();
        assert!(a.active, "l'état relu sur la boîte");
        assert_eq!(journal.len(), 2);
        assert_eq!((journal[0].0.as_str(), journal[0].1.as_str()), ("PATCH", BOITE));
        // Le texte externe, non touché, n'est pas renvoyé.
        assert_eq!(
            journal[0].2,
            json!({ "automaticRepliesSetting": {
                "status": "scheduled",
                "externalAudience": "all",
                "scheduledStartDateTime": { "dateTime": "2026-12-24T17:00:00", "timeZone": "UTC" },
                "scheduledEndDateTime": { "dateTime": "2027-01-04T07:00:00", "timeZone": "UTC" },
                "internalReplyMessage": "Bonjour,<br>\nabsent &lt;jusqu'au&gt; 4",
            }})
        );
        assert_eq!((journal[1].0.as_str(), journal[1].1.as_str()), ("GET", REGLAGE));
    }

    #[test]
    fn arret_et_absence_sans_dates() {
        let r = Reglage { active: false, interne: None, ..reglage() };
        assert_eq!(corps_de(&r).unwrap(), json!({ "status": "disabled", "externalAudience": "all" }));
        let r = Reglage { programmee: false, interne: None, audience: "none".into(), ..reglage() };
        assert_eq!(corps_de(&r).unwrap(), json!({ "status": "alwaysEnabled", "externalAudience": "none" }));
    }

    #[test]
    fn reglages_refuses() {
        // Rien ne part d'un réglage qui ne tient pas.
        let mut journal = Vec::new();
        let envers = Reglage { fin: DEBUT, ..reglage() };
        assert!(poser_par(&mut graph(&mut journal, 200, LUE), "J", &envers).is_err());
        let inconnue = Reglage { audience: "tous".into(), ..reglage() };
        assert!(poser_par(&mut graph(&mut journal, 200, LUE), "J", &inconnue).is_err());
        assert!(journal.is_empty());
        // Un refus de Graph remonte, sans relecture.
        let refus = r#"{"error":{"code":"ErrorAccessDenied","message":"Access is denied."}}"#;
        assert!(poser_par(&mut graph(&mut journal, 403, refus), "J", &reglage()).is_err());
        assert_eq!(journal.len(), 1);
    }
}
