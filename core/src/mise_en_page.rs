// SPDX-License-Identifier: GPL-3.0-or-later
//! Mise en page d'un message HTML pour le moteur de texte riche de Qt.
//!
//! Les lettres d'information et les avis automatiques (factures, forges
//! logicielles) se composent en tableaux imbriqués sur quatre ou cinq niveaux,
//! une seule colonne à chaque niveau, avec des largeurs fixes de 600 pixels
//! pour les logiciels qui ignorent `max-width`. Le moteur de Qt calcule mal la
//! largeur de tels empilements : le texte finit dans une colonne de quelques
//! mots, quelle que soit la largeur de la fenêtre.
//!
//! Un tableau dont aucune ligne n'a plus d'une cellule ne range rien en
//! colonnes : il ne sert qu'à la mise en page. Il devient ici une suite de
//! blocs, qui prennent la largeur disponible ; son fond, son alignement et
//! ses classes demeurent, ses largeurs et hauteurs tombent. Un tableau à
//! plusieurs colonnes reste un tableau, et une largeur fixe d'au moins
//! `LARGEUR_PLEINE` pixels y devient la pleine largeur.
//!
//! Le moteur de Qt peint le fond d'un bloc sur la hauteur naturelle de ses
//! lignes : l'interligne qu'impose `line-height` reste hors du fond, et chaque
//! bloc d'un encadré sombre finissait souligné d'une bande blanche (avis de
//! Steam du 27/10/2026). Sous un fond autre que le blanc de la page,
//! `line-height` est donc retiré. Un tableau gardé est un cadre à part, que le
//! fond des blocs qui l'entourent ne couvre pas : il le reçoit en `bgcolor`.
//! Une cellule vide de quelques pixels (filet, espaceur) disparaît, faute de
//! pouvoir être plus basse qu'une ligne de texte.
//!
//! Dans un tableau gardé, une cellule fusionnée sur plusieurs colonnes perd sa
//! largeur : le moteur de Qt la reporte sur les colonnes qu'elle couvre, et les
//! largeurs des lignes suivantes n'y comptent plus — le titre d'une lettre
//! d'information du 29/10/2026 tenait dans une colonne de quelques lettres.
//! Une cellule gardée qui peint son propre fond en est un pour son contenu :
//! `line-height` y tombe aussi, le libellé blanc d'un bouton noir débordant
//! sinon de la cellule. Le moteur de Qt ignore la police nulle : un texte qui
//! n'est qu'en police nulle, invisible ailleurs, est retiré.
//!
//! Dans un tableau gardé à pleine largeur, sous un fond autre que le blanc,
//! une ligne dont toutes les cellules ont une largeur fixe rend la leur à ses
//! cellules vides, qui prennent la place qui reste : le moteur de Qt s'en
//! tenait à la somme des largeurs, et laissait de part et d'autre du tableau
//! deux pans que le fond de l'encadré ne couvre pas. Les colonnes de contenu
//! gardent leur largeur ; sur le blanc de la page, rien ne change. Une colonne
//! vide de largeur nulle (« expander » des gabarits Foundation) ne fait pas
//! d'un tableau un tableau à colonnes. L'astuce `dir="rtl"` des colonnes
//! inversées sur téléphone est retirée : Qt la portait sur le texte.
//!
//! Un tableau de données collé d'Excel ou de Word (0.6.37) porte une bordure
//! sur chaque cellule, en style (`border:solid windowtext 1.0pt`), avec une
//! largeur fixe en pixels et `nowrap`. Qt Quick ne dessine pas la bordure
//! d'une cellule, seulement celle du tableau, qu'il répète autour de chaque
//! cellule ; et il ne tient pas `nowrap` : une colonne de 80 pixels, composée
//! pour une police étroite que le poste n'a pas, coupait les mots en deux
//! (« Transporte » puis « ur »). Un tel tableau — la moitié de ses cellules au
//! moins bordées — reçoit donc une bordure de tableau d'un pixel, de la
//! couleur de celles des cellules, et perd sa largeur ; ses cellules perdent
//! leurs bordures, leurs largeurs et `nowrap`. Qt règle alors les colonnes sur
//! leur texte, et ne coupe plus un mot tant que la place suffit. Leurs
//! retraits intérieurs passent en pixels (0.7.3) : c'est la seule unité où Qt
//! les lise, et sans eux le texte d'une case en touchait les bords. Sous un
//! fond de case ou de ligne, que Qt Quick ne peint que sous le texte, ils
//! restent tels quels, donc ignorés : ils y feraient un cadre blanc.
//!
//! Le HTML traité est celui qui sort d'`ammonia` : bien formé, chaque élément
//! non vide fermé, attributs entre guillemets, aucun « < » ni « > » dans un
//! attribut. Faute de pouvoir le relire, il est rendu tel quel.

/// Largeur fixe, en pixels, à partir de laquelle un tableau est réputé
/// remplir la fenêtre de lecture de l'expéditeur.
const LARGEUR_PLEINE: u32 = 400;

/// Éléments sans contenu ni balise fermante.
const VIDES: &[&str] = &["br", "hr", "img", "col", "wbr"];

/// Imbrication au-delà de laquelle le HTML est rendu tel quel. `transformer`,
/// `ecrire` et la libération de l'arbre sont récursifs : un message hostile ou
/// mal généré (des milliers de `<div>` imbriqués, qu'`ammonia` laisse passer)
/// dépasserait la pile et arrêterait tout le programme.
const PROFONDEUR_MAX: usize = 256;

/// Attributs repris par le bloc qui remplace une cellule ou un tableau.
const ATTRIBUTS_REPRIS: &[&str] = &["class", "dir", "lang"];

/// Hauteur, en pixels, en deçà de laquelle une cellule vide est un filet ou un
/// espaceur.
const ESPACEUR_MAX: u32 = 4;

#[derive(Debug, Clone, PartialEq)]
enum Noeud {
    Texte(String),
    Element { nom: String, attributs: Vec<(String, String)>, enfants: Vec<Noeud> },
}

/// Le HTML, tableaux de mise en page aplatis en blocs.
pub fn aplatir(html: &str) -> String {
    let Some(noeuds) = analyser(html) else {
        return html.to_string();
    };
    let mut sortie = String::with_capacity(html.len());
    for noeud in noeuds.into_iter().flat_map(|noeud| transformer(noeud, None)) {
        ecrire(&noeud, &mut sortie);
    }
    sortie
}

/// Largeur de conception au-delà de laquelle une valeur n'en est plus une.
const LARGEUR_CONCEPTION_MAX: u32 = 1600;

/// Largeur, en pixels, pour laquelle l'expéditeur a composé le message (à lire
/// avant l'aplatissement, qui retire les largeurs) : celle, fixe et d'au moins
/// `LARGEUR_PLEINE` pixels, de conteneurs — tableau, cellule, bloc à
/// `max-width` — qui portent à eux tous les quatre cinquièmes du texte au
/// moins. Une lettre d'information se compose sur 600 pixels, d'autres sur
/// 775 : étalée sur toute la largeur du volet, elle laissait de grands aplats
/// de son fond à droite de ses images (30/10/2026). `None` pour un message
/// ordinaire, dont un tableau de signature ne fait pas la largeur.
pub fn largeur_de_conception(html: &str) -> Option<u32> {
    let noeuds = analyser(html)?;
    let total = texte_visible(&noeuds);
    let mut sommes = std::collections::HashMap::new();
    let mut ouvertes = Vec::new();
    for noeud in &noeuds {
        mesurer(noeud, &mut ouvertes, &mut sommes);
    }
    sommes
        .into_iter()
        .filter(|&(_, texte)| total > 0 && texte * 5 >= total * 4)
        .max_by_key(|&(largeur, texte)| (texte, largeur))
        .map(|(largeur, _)| largeur)
}

/// Ajoute à `sommes` le texte de chaque conteneur de largeur fixe, par
/// largeur ; un conteneur dans un autre de même largeur ne compte pas deux
/// fois.
fn mesurer(noeud: &Noeud, ouvertes: &mut Vec<u32>, sommes: &mut std::collections::HashMap<u32, usize>) {
    let Noeud::Element { nom, attributs, enfants } = noeud else {
        return;
    };
    let largeur = largeur_de_conteneur(nom, attributs)
        .filter(|largeur| (LARGEUR_PLEINE..=LARGEUR_CONCEPTION_MAX).contains(largeur));
    if let Some(largeur) = largeur {
        if !ouvertes.contains(&largeur) {
            *sommes.entry(largeur).or_insert(0) += texte_visible(enfants);
        }
        ouvertes.push(largeur);
    }
    for enfant in enfants {
        mesurer(enfant, ouvertes, sommes);
    }
    if largeur.is_some() {
        ouvertes.pop();
    }
}

/// Largeur fixe d'un conteneur, en pixels : `width` ou `max-width` de son
/// style, sinon son attribut `width`.
fn largeur_de_conteneur(nom: &str, attributs: &[(String, String)]) -> Option<u32> {
    if !matches!(nom, "table" | "td" | "th" | "div" | "center") {
        return None;
    }
    let valeur = |cle: &str| attributs.iter().find(|(a, _)| a == cle).map(|(_, v)| v.as_str());
    declarations(valeur("style").unwrap_or(""))
        .filter(|(propriete, _)| propriete == "width" || propriete == "max-width")
        .find_map(|(_, v)| pixels(v))
        .or_else(|| valeur("width").and_then(pixels))
}

/// Nombre de caractères visibles d'un arbre, hors blancs et feuilles de style.
fn texte_visible(noeuds: &[Noeud]) -> usize {
    noeuds
        .iter()
        .map(|noeud| match noeud {
            Noeud::Texte(texte) => texte.chars().filter(|c| !c.is_whitespace()).count(),
            Noeud::Element { nom, .. } if nom == "style" => 0,
            Noeud::Element { enfants, .. } => texte_visible(enfants),
        })
        .sum()
}

/// Élément en cours de lecture : nom, attributs, enfants déjà lus.
type ElementOuvert = (String, Vec<(String, String)>, Vec<Noeud>);

/// Arbre du HTML, ou `None` s'il n'est pas bien formé.
fn analyser(html: &str) -> Option<Vec<Noeud>> {
    let mut pile: Vec<ElementOuvert> = vec![(String::new(), Vec::new(), Vec::new())];
    let mut reste = html;
    while let Some(debut) = reste.find('<') {
        if debut > 0 {
            pile.last_mut()?.2.push(Noeud::Texte(reste[..debut].to_string()));
        }
        let apres = &reste[debut + 1..];
        let fin = apres.find('>')?;
        let balise = &apres[..fin];
        reste = &apres[fin + 1..];
        if let Some(nom) = balise.strip_prefix('/') {
            let (ouvert, attributs, enfants) = pile.pop()?;
            if ouvert != nom.trim() || pile.is_empty() {
                return None;
            }
            pile.last_mut()?.2.push(Noeud::Element { nom: ouvert, attributs, enfants });
        } else {
            let (nom, attributs) = lire_balise(balise)?;
            if VIDES.contains(&nom.as_str()) {
                pile.last_mut()?.2.push(Noeud::Element { nom, attributs, enfants: Vec::new() });
            } else if pile.len() > PROFONDEUR_MAX {
                return None;
            } else {
                pile.push((nom, attributs, Vec::new()));
            }
        }
    }
    if !reste.is_empty() {
        pile.last_mut()?.2.push(Noeud::Texte(reste.to_string()));
    }
    (pile.len() == 1).then(|| pile.pop().map(|(_, _, enfants)| enfants)).flatten()
}

/// Nom et attributs d'une balise ouvrante (sans ses chevrons). Les valeurs
/// restent échappées, telles qu'`ammonia` les a écrites.
fn lire_balise(balise: &str) -> Option<(String, Vec<(String, String)>)> {
    let balise = balise.trim_end_matches('/').trim();
    let fin_nom = balise.find(char::is_whitespace).unwrap_or(balise.len());
    let nom = &balise[..fin_nom];
    if nom.is_empty() || !nom.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let mut attributs = Vec::new();
    let mut reste = balise[fin_nom..].trim_start();
    while !reste.is_empty() {
        let fin = reste.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(reste.len());
        let attribut = reste[..fin].to_string();
        reste = reste[fin..].trim_start();
        let valeur = if let Some(suite) = reste.strip_prefix('=') {
            let suite = suite.trim_start().strip_prefix('"')?;
            let fin = suite.find('"')?;
            reste = suite[fin + 1..].trim_start();
            suite[..fin].to_string()
        } else {
            String::new()
        };
        attributs.push((attribut, valeur));
    }
    Some((nom.to_ascii_lowercase(), attributs))
}

fn ecrire(noeud: &Noeud, sortie: &mut String) {
    match noeud {
        Noeud::Texte(texte) => sortie.push_str(texte),
        Noeud::Element { nom, attributs, enfants } => {
            sortie.push('<');
            sortie.push_str(nom);
            for (attribut, valeur) in attributs {
                sortie.push_str(&format!(" {attribut}=\"{valeur}\""));
            }
            sortie.push('>');
            if VIDES.contains(&nom.as_str()) {
                return;
            }
            for enfant in enfants {
                ecrire(enfant, sortie);
            }
            sortie.push_str(&format!("</{nom}>"));
        }
    }
}

/// Un nœud après transformation : les tableaux intérieurs d'abord, puis le
/// nœud lui-même. `fond` : couleur de fond du bloc qui l'entoure, quand elle
/// n'est pas le blanc de la page.
fn transformer(noeud: Noeud, fond: Option<&str>) -> Vec<Noeud> {
    let Noeud::Element { nom, attributs, enfants } = noeud else {
        return vec![noeud];
    };
    let propre = fond_de(&attributs);
    let fond = match propre.as_deref() {
        Some(couleur) => (!blanc(couleur)).then_some(couleur),
        None => fond,
    };
    if nom == "table"
        && lignes(&enfants).iter().any(|ligne| cellules(ligne).into_iter().filter(|c| !expansion(c)).count() > 1)
    {
        let couleur_grille = grille(&enfants);
        let mut attributs = match couleur_grille.as_deref() {
            Some(couleur) => en_grille(attributs, couleur),
            None => pleine_largeur(attributs),
        };
        if colonnes_inversees(&attributs, &enfants) {
            attributs = sans_direction(attributs);
        }
        if propre.is_none() {
            if let Some(couleur) = fond {
                attributs.push(("bgcolor".to_string(), couleur.to_string()));
            }
        }
        // Sur le blanc de la page, la place que Qt laisse de part et d'autre ne
        // se voit pas, et des colonnes de données, ramenées à leurs parts, y
        // passaient à la ligne : seul un tableau sous un fond est réparti.
        let a_repartir = fond.is_some() && toute_la_largeur(&attributs) && couleur_grille.is_none();
        let enfants = enfants
            .into_iter()
            .flat_map(garder)
            .map(|enfant| if a_repartir { repartir(enfant) } else { enfant })
            .map(|enfant| if couleur_grille.is_some() { cellules_de_grille(enfant, false) } else { enfant })
            .collect();
        return vec![Noeud::Element { nom, attributs, enfants }];
    }
    let attributs = sans_interligne(attributs, fond.is_some());
    let enfants: Vec<Noeud> = if muet(&attributs, &enfants) {
        Vec::new()
    } else {
        enfants.into_iter().flat_map(|enfant| transformer(enfant, fond)).collect()
    };
    if nom != "table" {
        return vec![Noeud::Element { nom, attributs, enfants }];
    }
    let blocs: Vec<Noeud> = enfants.into_iter().flat_map(en_blocs).collect();
    // Plus rien à montrer : le tableau ne portait qu'un filet ou un espaceur.
    if blocs.is_empty() {
        return Vec::new();
    }
    // L'alignement d'un tableau le centre dans la page, il n'aligne pas son
    // texte : un bloc occupant toute la largeur, il est sans objet.
    let attributs: Vec<(String, String)> = attributs.into_iter().filter(|(a, _)| a != "align").collect();
    vec![bloc(&attributs, blocs)]
}

/// Ce que devient un enfant d'un tableau gardé : ses lignes et ses cellules
/// demeurent ; le contenu d'une cellule repart sous le fond de la cellule, ou
/// sans fond hérité si elle n'en a pas, la cellule peignant celui du tableau
/// sur toute sa hauteur. Une cellule muette garde sa place, vidée.
fn garder(noeud: Noeud) -> Vec<Noeud> {
    match noeud {
        Noeud::Element { nom, attributs, enfants } if matches!(nom.as_str(), "tbody" | "thead" | "tfoot" | "tr") => {
            vec![Noeud::Element { nom, attributs, enfants: enfants.into_iter().flat_map(garder).collect() }]
        }
        Noeud::Element { nom, attributs, enfants } if matches!(nom.as_str(), "td" | "th" | "caption") => {
            let fond = fond_de(&attributs).filter(|couleur| !blanc(couleur));
            let mut attributs = sans_interligne(attributs, fond.is_some());
            if fusionnee(&attributs) {
                attributs = sans_largeur(attributs);
            }
            let enfants = if muet(&attributs, &enfants) {
                Vec::new()
            } else {
                enfants.into_iter().flat_map(|enfant| transformer(enfant, fond.as_deref())).collect()
            };
            vec![Noeud::Element { nom, attributs, enfants }]
        }
        autre => transformer(autre, None),
    }
}

/// Tableau qui prend toute la largeur : `100%` en attribut ou en style.
fn toute_la_largeur(attributs: &[(String, String)]) -> bool {
    let valeur = |nom: &str| attributs.iter().find(|(a, _)| a == nom).map(|(_, v)| v.trim());
    valeur("width") == Some("100%")
        || declarations(valeur("style").unwrap_or("")).any(|(propriete, v)| propriete == "width" && v == "100%")
}

/// Largeur fixe d'une cellule, en pixels : celle de son style, sinon celle de
/// son attribut.
fn largeur_fixe(attributs: &[(String, String)]) -> Option<u32> {
    let valeur = |nom: &str| attributs.iter().find(|(a, _)| a == nom).map(|(_, v)| v.as_str());
    match declarations(valeur("style").unwrap_or("")).filter(|(propriete, _)| propriete == "width").last() {
        Some((_, v)) => pixels(v),
        None => valeur("width").and_then(pixels),
    }
}

/// Couleur des bordures d'un tableau de données (0.6.37) : celle que portent,
/// en style, la moitié de ses cellules au moins — noir pour la couleur système
/// `windowtext` d'Excel, ou faute de couleur dite. `None` pour un tableau dont
/// les cellules ne sont pas bordées : une lettre d'information, une signature.
fn grille(enfants: &[Noeud]) -> Option<String> {
    let cellules: Vec<&Noeud> = lignes(enfants).into_iter().flat_map(cellules).collect();
    let bordures: Vec<String> = cellules
        .iter()
        .filter_map(|cellule| match cellule {
            Noeud::Element { attributs, .. } => bordure_de(attributs),
            Noeud::Texte(_) => None,
        })
        .collect();
    if cellules.len() < 2 || bordures.len() * 2 < cellules.len() {
        return None;
    }
    bordures.into_iter().next()
}

/// Styles de trait d'une bordure CSS qui dessinent quelque chose.
const STYLES_DE_TRAIT: &[&str] = &["solid", "dotted", "dashed", "double", "groove", "ridge", "inset", "outset"];

/// Couleur des bordures d'une cellule de grille : une cellule bordée à la fois
/// d'un trait vertical et d'un trait horizontal, d'après les déclarations
/// `border`, `border-top`… de son style, dans l'ordre (Excel écrit `border`
/// puis `border-left:none` pour ne pas doubler le trait de sa voisine). Noir si
/// le style ne dit pas de couleur. `None` sans bordure visible — sans style
/// de trait nommé, ou d'épaisseur nulle — ou avec des filets d'un seul sens : les lignes
/// d'une liste soulignées d'un `border-bottom` ne font pas une grille.
fn bordure_de(attributs: &[(String, String)]) -> Option<String> {
    let style = attributs.iter().find(|(a, _)| a == "style").map(|(_, v)| v.as_str())?;
    // Un trait n'existe que si son style est nommé : sans lui, CSS le tient
    // pour `none` (`border:revert` du bandeau « externe » d'Outlook n'en est
    // pas un).
    let visible = |valeur: &str| {
        let mots: Vec<String> = valeur.split_whitespace().map(str::to_ascii_lowercase).collect();
        mots.iter().any(|m| STYLES_DE_TRAIT.contains(&m.as_str())) && !mots.iter().any(|m| nul(m))
    };
    // Haut, droite, bas, gauche.
    let mut cotes = [false; 4];
    let mut couleur = None;
    for (propriete, valeur) in declarations(style) {
        let rangs: &[usize] = match propriete.as_str() {
            "border" => &[0, 1, 2, 3],
            "border-top" => &[0],
            "border-right" => &[1],
            "border-bottom" => &[2],
            "border-left" => &[3],
            _ => continue,
        };
        let vu = visible(valeur);
        for &rang in rangs {
            cotes[rang] = vu;
        }
        if vu {
            couleur = valeur.split_whitespace().find_map(crate::rendu::couleur).or(couleur);
        }
    }
    let [haut, droite, bas, gauche] = cotes;
    ((haut || bas) && (gauche || droite)).then(|| couleur.unwrap_or_else(|| "#000000".to_string()))
}

/// Attributs d'un tableau de données (0.6.37) : une bordure d'un pixel de la
/// couleur de ses cellules, que le moteur de Qt trace autour du tableau et de
/// chaque cellule ; ni largeur, ni espacement entre cellules, ni bordure de
/// style, qui feraient double emploi.
fn en_grille(attributs: Vec<(String, String)>, couleur: &str) -> Vec<(String, String)> {
    let mut style = String::new();
    let mut gardes: Vec<(String, String)> = Vec::new();
    for (attribut, valeur) in attributs {
        match attribut.as_str() {
            "width" | "border" | "cellspacing" | "bordercolor" => {}
            "style" => {
                style = sans_bordures(&sans_proprietes(
                    &valeur,
                    &["width", "min-width", "max-width", "border-spacing", "border-collapse"],
                ))
            }
            _ => gardes.push((attribut, valeur)),
        }
    }
    ajouter(&mut style, &format!("border-collapse:collapse;border-style:solid;border-color:{couleur}"));
    gardes.push(("border".to_string(), "1".to_string()));
    gardes.push(("cellspacing".to_string(), "0".to_string()));
    gardes.push(("style".to_string(), style));
    gardes
}

/// Ce que deviennent les lignes et les cellules d'un tableau de données
/// (0.6.37) : les cellules perdent leurs bordures de style, que la bordure du
/// tableau remplace, leurs largeurs et `nowrap`, pour que Qt règle chaque
/// colonne sur son texte. Leurs retraits intérieurs passent en pixels
/// (`retraits_en_pixels`), sauf sous un fond de cellule ou de ligne : Qt Quick
/// ne peint ce fond que sous le texte, et le retrait y ferait un cadre blanc
/// (celui d'un tableau couvre les retraits). `sous_fond` : la ligne, ou le
/// groupe de lignes, porte un fond autre que le blanc.
fn cellules_de_grille(noeud: Noeud, sous_fond: bool) -> Noeud {
    let Noeud::Element { nom, attributs, enfants } = noeud else {
        return noeud;
    };
    let fond = sous_fond || fond_de(&attributs).is_some_and(|couleur| !blanc(&couleur));
    match nom.as_str() {
        "tbody" | "thead" | "tfoot" | "tr" => Noeud::Element {
            nom,
            attributs,
            enfants: enfants.into_iter().map(|enfant| cellules_de_grille(enfant, fond)).collect(),
        },
        "td" | "th" => {
            let attributs = sans_largeur(attributs)
                .into_iter()
                .filter(|(attribut, _)| attribut != "nowrap")
                .filter_map(|(attribut, valeur)| {
                    if attribut != "style" {
                        return Some((attribut, valeur));
                    }
                    let style = sans_bordures(&sans_proprietes(&valeur, &["white-space"]));
                    let style = if fond { style } else { retraits_en_pixels(&style) };
                    (!style.is_empty()).then_some((attribut, style))
                })
                .collect();
            Noeud::Element { nom, attributs, enfants }
        }
        _ => Noeud::Element { nom, attributs, enfants },
    }
}

/// Un style dont les retraits (`padding`, `padding-…`) sont écrits en pixels
/// (0.7.3). Qt ne lit les retraits d'une cellule qu'en pixels : les
/// « 0cm 5.4pt » de Word, d'Excel et d'Outlook lui valent zéro, et le texte
/// touchait les bords de sa case. Une sélection à la souris qui dépassait le
/// texte d'un pixel passait alors dans la case voisine, et Qt prenait les
/// cases entières, collées sans séparateur à la copie (« 3200REF0002 » au
/// lieu de la référence seule, retour d'une utilisatrice du 18/11/2026). Une
/// déclaration dont une valeur n'est pas une longueur absolue reste telle
/// quelle.
fn retraits_en_pixels(style: &str) -> String {
    style
        .split(';')
        .map(|declaration| {
            let Some((propriete, valeur)) = declaration.split_once(':') else {
                return declaration.to_string();
            };
            let nom = propriete.trim().to_ascii_lowercase();
            if nom != "padding" && !nom.starts_with("padding-") {
                return declaration.to_string();
            }
            let valeur = valeur.trim();
            let (valeur, important) = match valeur.strip_suffix("!important") {
                Some(v) => (v.trim(), " !important"),
                None => (valeur, ""),
            };
            let longueurs: Option<Vec<String>> = valeur.split_whitespace().map(en_pixels).collect();
            match longueurs {
                Some(l) if !l.is_empty() => format!("{}:{}{important}", propriete.trim(), l.join(" ")),
                _ => declaration.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Une longueur absolue en pixels CSS (96 au pouce), arrondie : « 5.4pt » →
/// « 7px », « 0cm » → « 0px ». `None` pour une longueur relative (`em`,
/// `%`…) ou ce qui n'en est pas une.
fn en_pixels(valeur: &str) -> Option<String> {
    let valeur = valeur.trim().to_ascii_lowercase();
    let unite = valeur.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == '+');
    let nombre: f64 = valeur[..valeur.len() - unite.len()].parse().ok()?;
    let par_unite = match unite {
        "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "" if nombre == 0.0 => 1.0,
        _ => return None,
    };
    Some(format!("{}px", (nombre * par_unite).round() as i64))
}

/// Un style sans ses bordures : `border`, `border-…` (sauf `border-collapse`)
/// et les `mso-border-…` de Word.
fn sans_bordures(style: &str) -> String {
    style
        .split(';')
        .filter(|declaration| {
            let propriete = declaration.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
            !declaration.trim().is_empty()
                && propriete != "border"
                && (!propriete.starts_with("border-") || propriete == "border-collapse")
                && !propriete.starts_with("mso-border")
        })
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(";")
}

/// Ce que devient une ligne d'un tableau gardé à pleine largeur dont toutes les
/// cellules ont une largeur fixe : ses cellules vides (espaces entre deux
/// colonnes) perdent la leur, et prennent la place qui reste. Le moteur de Qt
/// s'en tenait à la somme des largeurs, et le tableau, plus étroit que son
/// encadré, y laissait deux pans blancs (ligne du prix d'une lettre
/// d'information du 29/10/2026). Les colonnes qui portent un contenu gardent
/// leur largeur : réparties en pourcentages, elles s'écrasaient dans un volet
/// étroit, où Qt les calcule mal.
fn repartir(noeud: Noeud) -> Noeud {
    let Noeud::Element { nom, attributs, enfants } = noeud else {
        return noeud;
    };
    match nom.as_str() {
        "tbody" | "thead" | "tfoot" => {
            Noeud::Element { nom, attributs, enfants: enfants.into_iter().map(repartir).collect() }
        }
        "tr" => {
            let cellules: Vec<&Noeud> = enfants.iter().filter(|enfant| est_cellule(enfant)).collect();
            let toutes_fixes = cellules.len() > 1
                && cellules.iter().all(|cellule| match cellule {
                    Noeud::Element { attributs, .. } => largeur_fixe(attributs).is_some_and(|l| l > 0),
                    Noeud::Texte(_) => false,
                });
            if !toutes_fixes {
                return Noeud::Element { nom, attributs, enfants };
            }
            let enfants = enfants
                .into_iter()
                .map(|enfant| match enfant {
                    Noeud::Element { nom, attributs, enfants } if est_cellule_nom(&nom) && sans_contenu(&enfants) => {
                        Noeud::Element { nom, attributs: sans_largeur(attributs), enfants }
                    }
                    autre => autre,
                })
                .collect();
            Noeud::Element { nom, attributs, enfants }
        }
        _ => Noeud::Element { nom, attributs, enfants },
    }
}

fn est_cellule(noeud: &Noeud) -> bool {
    matches!(noeud, Noeud::Element { nom, .. } if est_cellule_nom(nom))
}

fn est_cellule_nom(nom: &str) -> bool {
    nom == "td" || nom == "th"
}

/// Rien à montrer : aucun élément, du texte blanc ou des espaces insécables.
fn sans_contenu(enfants: &[Noeud]) -> bool {
    enfants.iter().all(|enfant| match enfant {
        Noeud::Texte(texte) => texte.replace("&nbsp;", " ").replace("&#160;", " ").trim().is_empty(),
        Noeud::Element { .. } => false,
    })
}

/// Cellule vide de largeur nulle : la colonne « expander » des gabarits
/// Foundation (avis de Microsoft), qui pousse le contenu à gauche dans un
/// navigateur. Elle ne fait pas une seconde colonne : gardé pour elle, le
/// tableau décalait son contenu de quelque 190 pixels et l'étranglait.
fn expansion(noeud: &Noeud) -> bool {
    match noeud {
        Noeud::Element { nom, attributs, enfants } => {
            est_cellule_nom(nom) && sans_contenu(enfants) && largeur_fixe(attributs) == Some(0)
        }
        Noeud::Texte(_) => false,
    }
}

/// Tableau en `dir="rtl"` dont les cellules se déclarent `direction:ltr` :
/// l'astuce des lettres d'information qui inverse l'ordre des colonnes sur un
/// téléphone. Le moteur de Qt applique la direction au texte des cellules
/// (« -67% » devenait « 67%- ») sans inverser les colonnes.
fn colonnes_inversees(attributs: &[(String, String)], enfants: &[Noeud]) -> bool {
    fn direction(attributs: &[(String, String)], sens: &str) -> bool {
        attributs.iter().any(|(a, v)| a == "dir" && v.trim().eq_ignore_ascii_case(sens))
            || attributs.iter().filter(|(a, _)| a == "style").any(|(_, style)| {
                declarations(style).any(|(propriete, v)| propriete == "direction" && v.eq_ignore_ascii_case(sens))
            })
    }
    direction(attributs, "rtl")
        && lignes(enfants).iter().flat_map(|ligne| cellules(ligne)).any(|cellule| match cellule {
            Noeud::Element { attributs, .. } => direction(attributs, "ltr"),
            Noeud::Texte(_) => false,
        })
}

/// Attributs sans direction : ni `dir`, ni `direction` dans le style.
fn sans_direction(attributs: Vec<(String, String)>) -> Vec<(String, String)> {
    attributs
        .into_iter()
        .filter(|(attribut, _)| attribut != "dir")
        .filter_map(|(attribut, valeur)| {
            if attribut != "style" {
                return Some((attribut, valeur));
            }
            let style = sans_proprietes(&valeur, &["direction"]);
            (!style.is_empty()).then_some((attribut, style))
        })
        .collect()
}

/// Cellule fusionnée sur plusieurs colonnes.
fn fusionnee(attributs: &[(String, String)]) -> bool {
    attributs.iter().any(|(a, v)| a == "colspan" && v.trim().parse::<u32>().is_ok_and(|n| n > 1))
}

/// Attributs sans largeur : ni attribut `width`, ni `width` ou ses bornes dans
/// le style.
fn sans_largeur(attributs: Vec<(String, String)>) -> Vec<(String, String)> {
    attributs
        .into_iter()
        .filter(|(attribut, _)| attribut != "width")
        .filter_map(|(attribut, valeur)| {
            if attribut != "style" {
                return Some((attribut, valeur));
            }
            let style = sans_proprietes(&valeur, &["width", "min-width", "max-width"]);
            (!style.is_empty()).then_some((attribut, style))
        })
        .collect()
}

/// Couleur de fond d'un élément : son attribut `bgcolor` (déjà validé par
/// `ammonia`), sinon la dernière déclaration `background-color` ou
/// `background` de son style qui en nomme une. `transparent` n'en est pas une.
fn fond_de(attributs: &[(String, String)]) -> Option<String> {
    let valeur = |nom: &str| attributs.iter().find(|(a, _)| a == nom).map(|(_, v)| v.as_str());
    let couleur = valeur("bgcolor").map(str::to_string).or_else(|| {
        declarations(valeur("style").unwrap_or(""))
            .filter(|(propriete, _)| propriete == "background-color" || propriete == "background")
            .filter_map(|(_, v)| v.split_whitespace().find_map(crate::rendu::couleur))
            .last()
    })?;
    (!couleur.eq_ignore_ascii_case("transparent")).then_some(couleur)
}

/// Vrai pour le blanc : sur la page blanche du volet de lecture, un fond blanc
/// ne laisse voir aucun interligne.
fn blanc(couleur: &str) -> bool {
    matches!(couleur.to_ascii_lowercase().as_str(), "#fff" | "#ffffff" | "white")
}

/// Attributs dont le style perd ses `line-height` : tous sous un fond, les nuls
/// partout (`line-height:0`, qui ne sert qu'aux espaceurs pour Outlook). Un
/// style dont rien n'est retiré reste tel qu'écrit.
fn sans_interligne(attributs: Vec<(String, String)>, sous_fond: bool) -> Vec<(String, String)> {
    attributs
        .into_iter()
        .filter_map(|(attribut, valeur)| {
            if attribut != "style" {
                return Some((attribut, valeur));
            }
            let retire = |declaration: &str| {
                let (propriete, v) = declaration.split_once(':').unwrap_or((declaration, ""));
                propriete.trim().eq_ignore_ascii_case("line-height") && (sous_fond || nul(v))
            };
            if !valeur.split(';').any(retire) {
                return Some((attribut, valeur));
            }
            let style = valeur
                .split(';')
                .filter(|declaration| !declaration.trim().is_empty() && !retire(declaration))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(";");
            (!style.is_empty()).then_some((attribut, style))
        })
        .collect()
}

/// Déclarations d'un style : propriété en minuscules, valeur sans
/// `!important`.
fn declarations(style: &str) -> impl Iterator<Item = (String, &str)> {
    style.split(';').filter_map(|declaration| {
        let (propriete, valeur) = declaration.split_once(':')?;
        let valeur = valeur.trim();
        Some((propriete.trim().to_ascii_lowercase(), valeur.strip_suffix("!important").unwrap_or(valeur).trim()))
    })
}

/// Longueur nulle : « 0 », « 0pt », « 0px », « 0% ».
fn nul(valeur: &str) -> bool {
    let valeur = valeur.trim();
    let valeur = valeur.strip_suffix("!important").unwrap_or(valeur).trim();
    valeur.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').parse::<f32>().is_ok_and(|v| v == 0.0)
}

/// Cellule sans autre contenu que des blancs, d'au plus `ESPACEUR_MAX` pixels
/// de haut ou en police nulle : un filet, un espaceur. Le moteur de Qt ne fait
/// pas de bloc plus bas qu'une ligne de texte — le filet de 1 pixel d'un avis
/// de Steam devenait une bande grise de toute la largeur.
fn espaceur(attributs: &[(String, String)], enfants: &[Noeud]) -> bool {
    let vide = enfants.iter().all(|enfant| match enfant {
        Noeud::Texte(texte) => texte.replace("&nbsp;", " ").replace("&#160;", " ").trim().is_empty(),
        Noeud::Element { .. } => false,
    });
    let valeur = |nom: &str| attributs.iter().find(|(a, _)| a == nom).map(|(_, v)| v.as_str());
    let basse = valeur("height")
        .into_iter()
        .chain(
            declarations(valeur("style").unwrap_or("")).filter(|(propriete, _)| propriete == "height").map(|(_, v)| v),
        )
        .any(|hauteur| pixels(hauteur).is_some_and(|h| h <= ESPACEUR_MAX));
    vide && (basse || police_nulle(attributs))
}

/// Police nulle : `font-size` à 0 dans le style.
fn police_nulle(attributs: &[(String, String)]) -> bool {
    let style = attributs.iter().find(|(a, _)| a == "style").map_or("", |(_, v)| v.as_str());
    declarations(style).any(|(propriete, v)| propriete == "font-size" && nul(v))
}

/// Élément en police nulle sans autre contenu que du texte : rien ne s'en voit
/// ailleurs, mais le moteur de Qt ignore la police nulle — le point qui garde
/// ouverte, pour Outlook, la cellule d'un espaceur s'y affichait.
fn muet(attributs: &[(String, String)], enfants: &[Noeud]) -> bool {
    police_nulle(attributs) && enfants.iter().all(|enfant| matches!(enfant, Noeud::Texte(_)))
}

/// Lignes d'un tableau : directement sous lui, ou sous `tbody`, `thead`,
/// `tfoot`.
fn lignes(enfants: &[Noeud]) -> Vec<&Noeud> {
    let mut lignes = Vec::new();
    for enfant in enfants {
        if let Noeud::Element { nom, enfants: sous, .. } = enfant {
            match nom.as_str() {
                "tr" => lignes.push(enfant),
                "tbody" | "thead" | "tfoot" => {
                    lignes.extend(sous.iter().filter(|n| matches!(n, Noeud::Element { nom, .. } if nom == "tr")))
                }
                _ => {}
            }
        }
    }
    lignes
}

fn cellules(ligne: &Noeud) -> Vec<&Noeud> {
    match ligne {
        Noeud::Element { enfants, .. } => {
            enfants.iter().filter(|n| matches!(n, Noeud::Element { nom, .. } if nom == "td" || nom == "th")).collect()
        }
        Noeud::Texte(_) => Vec::new(),
    }
}

/// Ce que devient un enfant d'un tableau aplati.
fn en_blocs(noeud: Noeud) -> Vec<Noeud> {
    let Noeud::Element { nom, attributs, enfants } = noeud else {
        // Blancs entre les lignes : le texte d'un tableau a déjà été sorti
        // devant lui par l'analyseur HTML5.
        return Vec::new();
    };
    match nom.as_str() {
        "tbody" | "thead" | "tfoot" => enfants.into_iter().flat_map(en_blocs).collect(),
        "tr" => {
            let contenu: Vec<Noeud> = enfants.into_iter().flat_map(en_blocs).collect();
            // Une ligne ne porte un bloc que si elle a un style à transmettre,
            // et un contenu : vide, son fond ferait une ligne de texte.
            if !contenu.is_empty() && attributs.iter().any(|(a, _)| a == "style" || a == "bgcolor") {
                vec![bloc(&attributs, contenu)]
            } else {
                contenu
            }
        }
        "td" | "th" | "caption" if espaceur(&attributs, &enfants) => Vec::new(),
        "td" | "th" if largeur_fixe(&attributs) == Some(0) && sans_contenu(&enfants) => Vec::new(),
        "td" | "th" | "caption" => vec![bloc(&attributs, enfants)],
        // `colgroup`, `col` : des largeurs de colonnes, sans objet.
        _ => Vec::new(),
    }
}

/// Bloc qui remplace un tableau, une ligne ou une cellule : son style moins
/// les dimensions, plus le fond et l'alignement que portaient ses attributs.
fn bloc(attributs: &[(String, String)], enfants: Vec<Noeud>) -> Noeud {
    let valeur = |nom: &str| attributs.iter().find(|(a, _)| a == nom).map(|(_, v)| v.as_str());
    let mut style = sans_dimensions(valeur("style").unwrap_or(""));
    if let Some(fond) = valeur("bgcolor") {
        ajouter(&mut style, &format!("background-color:{fond}"));
    }
    if let Some(alignement) = valeur("align") {
        ajouter(&mut style, &format!("text-align:{alignement}"));
    }
    let mut repris: Vec<(String, String)> =
        attributs.iter().filter(|(a, _)| ATTRIBUTS_REPRIS.contains(&a.as_str())).cloned().collect();
    if !style.is_empty() {
        repris.insert(0, ("style".to_string(), style));
    }
    Noeud::Element { nom: "div".to_string(), attributs: repris, enfants }
}

fn ajouter(style: &mut String, declaration: &str) {
    if !style.is_empty() && !style.ends_with(';') {
        style.push(';');
    }
    style.push_str(declaration);
}

/// Un style sans `width`, `height` ni leurs bornes.
fn sans_dimensions(style: &str) -> String {
    sans_proprietes(style, &["width", "min-width", "max-width", "height", "min-height", "max-height"])
}

/// Un style sans les propriétés nommées.
fn sans_proprietes(style: &str, proprietes: &[&str]) -> String {
    style
        .split(';')
        .filter(|declaration| {
            let propriete = declaration.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
            !declaration.trim().is_empty() && !proprietes.contains(&propriete.as_str())
        })
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(";")
}

/// Attributs d'un tableau gardé, une largeur fixe d'au moins
/// `LARGEUR_PLEINE` pixels devenue la pleine largeur.
fn pleine_largeur(attributs: Vec<(String, String)>) -> Vec<(String, String)> {
    attributs
        .into_iter()
        .map(|(attribut, valeur)| match attribut.as_str() {
            "width" if pixels(&valeur).is_some_and(|l| l >= LARGEUR_PLEINE) => (attribut, "100%".to_string()),
            "style" => {
                let style = valeur
                    .split(';')
                    .map(|declaration| match declaration.split_once(':') {
                        Some((propriete, v))
                            if propriete.trim().eq_ignore_ascii_case("width")
                                && pixels(v.trim().trim_end_matches("!important").trim())
                                    .is_some_and(|l| l >= LARGEUR_PLEINE) =>
                        {
                            "width:100%".to_string()
                        }
                        _ => declaration.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                (attribut, style)
            }
            _ => (attribut, valeur),
        })
        .collect()
}

/// Largeur en pixels : « 600 », « 600px ».
fn pixels(valeur: &str) -> Option<u32> {
    let valeur = valeur.trim();
    valeur.strip_suffix("px").unwrap_or(valeur).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largeur_de_conception_d_une_lettre() {
        // Encadré de 775 px qui porte tout le texte, cellule de même largeur
        // comprise.
        let lettre = "<table width=\"100%\"><tr><td><table width=\"775\"><tr><td style=\"width:775px\">\
                      Bonjour, voici la lettre du mois.</td></tr></table></td></tr></table>";
        assert_eq!(largeur_de_conception(lettre), Some(775));
        // Sections successives à `max-width:600px`.
        let sections = "<div style=\"margin:0 auto;max-width:600px\">Première section</div>\
                        <div style=\"max-width:600px\">Seconde section</div><p>x</p>";
        assert_eq!(largeur_de_conception(sections), Some(600));
        // Un message ordinaire et sa signature en tableau de 450 px : rien.
        let ordinaire = "<p>Bonjour, je vous écris au sujet de la facture de septembre, que je n'ai pas reçue.</p>\
                         <table width=\"450\"><tr><td>Jean Martin</td><td>Exemple SARL</td></tr></table>";
        assert_eq!(largeur_de_conception(ordinaire), None);
        // Une feuille de style n'est pas du texte ; une largeur démesurée
        // n'en est pas une.
        let style = "<style>p { color: red; margin: 0 }</style><table width=\"600\"><tr><td>Court</td></tr></table>";
        assert_eq!(largeur_de_conception(style), Some(600));
        assert_eq!(largeur_de_conception("<table width=\"5000\"><tr><td>x</td></tr></table>"), None);
    }

    #[test]
    fn tableaux_d_une_colonne_aplatis() {
        let html = "<table align=\"center\" style=\"width:100%;background:black\"><tbody><tr>\
                    <td style=\"padding:20px;width:600px\" align=\"center\">\
                    <table width=\"100%\"><tbody><tr><td class=\"t\">Bonjour</td></tr></tbody></table>\
                    </td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<div style=\"background:black\"><div style=\"padding:20px;text-align:center\">\
             <div><div class=\"t\">Bonjour</div></div></div></div>"
        );
    }

    #[test]
    fn tableau_a_plusieurs_colonnes_garde() {
        let html = "<table width=\"600\" style=\"width: 600px; border:0\"><tbody>\
                    <tr><td>Statut</td><td>Tâche</td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<table width=\"100%\" style=\"width:100%; border:0\"><tbody>\
             <tr><td>Statut</td><td>Tâche</td></tr></tbody></table>"
        );
        // Une petite largeur fixe reste : une vignette, une colonne étroite.
        let petite = "<table width=\"105\"><tbody><tr><td>a</td><td>b</td></tr></tbody></table>";
        assert_eq!(aplatir(petite), petite);
    }

    #[test]
    fn tableau_imbrique_dans_un_tableau_a_colonnes() {
        // L'intérieur s'aplatit, l'extérieur reste.
        let html = "<table><tbody><tr><td><table><tbody><tr><td>x</td></tr></tbody></table></td>\
                    <td>y</td></tr></tbody></table>";
        assert_eq!(aplatir(html), "<table><tbody><tr><td><div><div>x</div></div></td><td>y</td></tr></tbody></table>");
    }

    #[test]
    fn fond_de_ligne_et_attributs_repris() {
        let html = "<table><tbody><tr bgcolor=\"#eee\"><td dir=\"rtl\" lang=\"ar\" valign=\"top\" \
                    height=\"16\">x</td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<div><div style=\"background-color:#eee\"><div dir=\"rtl\" lang=\"ar\">x</div></div></div>"
        );
    }

    #[test]
    fn interligne_retire_sous_un_fond() {
        // Avis de Steam du 27/10/2026 : l'interligne restait hors du fond, une
        // bande blanche sous chaque bloc.
        let html = "<table bgcolor=\"#212429\"><tbody><tr><td style=\"font-size:18px; line-height:25px; \
                    color:#f1f1f1\">x <span style=\"line-height:1.3\">y</span></td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<div style=\"background-color:#212429\"><div style=\"font-size:18px;color:#f1f1f1\">\
             x <span>y</span></div></div>"
        );
        // Sur du blanc, il ne se voit pas : l'interligne demeure, son style
        // tel qu'écrit.
        let blanc = "<table bgcolor=\"#ffffff\"><tbody><tr><td><p style=\"line-height: 25px\">x</p>\
                     </td></tr></tbody></table>";
        assert_eq!(
            aplatir(blanc),
            "<div style=\"background-color:#ffffff\"><div><p style=\"line-height: 25px\">x</p></div></div>"
        );
        // Fond d'un style, et interligne nul retiré partout (le texte en police
        // nulle aussi, invisible ailleurs).
        let style = "<div style=\"background: none #333 \"><p style=\"line-height:20px\">x</p></div>\
                     <div style=\"font-size:0pt; line-height:0pt\">y</div>";
        assert_eq!(
            aplatir(style),
            "<div style=\"background: none #333 \"><p>x</p></div><div style=\"font-size:0pt\"></div>"
        );
    }

    #[test]
    fn filet_et_espaceur_ecartes() {
        // Le filet de Steam : 210 px de large, 1 px de haut, une espace insécable.
        let html = "<table width=\"210\" bgcolor=\"#727483\"><tbody><tr><td height=\"1\" \
                    style=\"font-size:0pt; line-height:0pt\">&nbsp;</td></tr></tbody></table><p>y</p>";
        assert_eq!(aplatir(html), "<p>y</p>");
        let police_nulle = "<table><tbody><tr style=\"background:#ccc\"><td style=\"font-size:0\"> </td></tr>\
                            </tbody></table>";
        assert_eq!(aplatir(police_nulle), "");
        // Un espace de 20 px, ou une cellule de 1 px qui porte un texte, reste.
        let espace = "<table><tbody><tr><td height=\"20\">&nbsp;</td></tr></tbody></table>";
        assert_eq!(aplatir(espace), "<div><div>&nbsp;</div></div>");
        let texte = "<table><tbody><tr><td height=\"1\">x</td></tr></tbody></table>";
        assert_eq!(aplatir(texte), "<div><div>x</div></div>");
        // Le point d'un espaceur en police nulle : la cellule aplatie disparaît,
        // celle d'un tableau gardé reste, vidée.
        let point = "<table><tbody><tr><td style=\"font-size:0\" height=\"20\">.</td></tr></tbody></table><p>y</p>";
        assert_eq!(aplatir(point), "<p>y</p>");
        let garde = "<table><tbody><tr><td>a</td><td style=\"font-size: 0; width: 12px\" width=\"12\">.</td>\
                     <td style=\"font-size: 0\"><div style=\"height:1px;font-size:0\"> . </div></td>\
                     </tr></tbody></table>";
        assert_eq!(
            aplatir(garde),
            "<table><tbody><tr><td>a</td><td style=\"font-size: 0; width: 12px\" width=\"12\"></td>\
             <td style=\"font-size: 0\"><div style=\"height:1px;font-size:0\"></div></td>\
             </tr></tbody></table>"
        );
    }

    #[test]
    fn cellule_fusionnee_sans_largeur() {
        // Lettre d'information du 29/10/2026 : la ligne d'espace, fusionnée sur
        // les colonnes, fixait 600 px que Qt reportait sur elles ; le titre de
        // la colonne de 310 px tenait en quelques lettres par ligne. Dans la
        // ligne suivante, à colonnes fixes sous le fond du tableau, la cellule
        // vide rend sa largeur.
        let html = "<table width=\"100%\" bgcolor=\"#fff3f0\"><tbody><tr><td width=\"600\" height=\"32\" \
                    colspan=\"3\" style=\"width: 600px; height: 32px;\"></td></tr><tr><td width=\"135\">a</td>\
                    <td width=\"35\" style=\"width: 35px;\"></td><td width=\"310\">b</td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<table width=\"100%\" bgcolor=\"#fff3f0\"><tbody><tr><td height=\"32\" colspan=\"3\" \
             style=\"height: 32px\"></td></tr><tr><td width=\"135\">a</td><td></td>\
             <td width=\"310\">b</td></tr></tbody></table>"
        );
    }

    #[test]
    fn espaces_d_une_ligne_a_colonnes_fixes() {
        // Ligne du prix d'une lettre d'information du 29/10/2026 : 220 + 25 + 365 px
        // dans un tableau à pleine largeur, que Qt dessinait à 610 px entre
        // deux pans blancs, dans un encadré sombre. L'espace vide prend la
        // place qui reste ; le prix et l'offre gardent leur largeur.
        let ligne = "<table width=\"100%\"><tbody><tr><th width=\"220\">a</th><th width=\"25\"></th>\
                     <th width=\"365\" style=\"width:365px; color:#3999ec\">b</th></tr></tbody></table>";
        let html = format!("<table bgcolor=\"#212429\"><tbody><tr><td>{ligne}</td></tr></tbody></table>");
        assert_eq!(
            aplatir(&html),
            "<div style=\"background-color:#212429\"><div><table width=\"100%\" bgcolor=\"#212429\"><tbody><tr>\
             <th width=\"220\">a</th><th></th><th width=\"365\" style=\"width:365px; color:#3999ec\">b</th>\
             </tr></tbody></table></div></div>"
        );
        // Sur le blanc de la page, une ligne sans cellule vide, une colonne
        // sans largeur, un tableau qui n'est pas à pleine largeur : rien ne
        // change.
        let sans_vide = "<table width=\"100%\" bgcolor=\"#212429\"><tbody><tr><td width=\"220\">a</td>\
                         <td width=\"365\">b</td></tr></tbody></table>";
        for html in [
            ligne,
            sans_vide,
            "<table width=\"100%\"><tbody><tr><td width=\"3\" bgcolor=\"#3a9aed\"></td><td>a</td></tr></tbody></table>",
            "<table width=\"210\"><tbody><tr><td width=\"100\">a</td><td width=\"110\">b</td></tr></tbody></table>",
        ] {
            assert_eq!(aplatir(html), html);
        }
    }

    #[test]
    fn colonne_expander_sans_effet() {
        // Avis du 30/10/2026 (gabarit Foundation) : le contenu et une colonne
        // vide de largeur nulle ; le tableau est aplati comme s'il n'avait
        // qu'une colonne.
        let html = "<table><tbody><tr><th><h1>Titre</h1></th><th class=\"expander\" style=\"width: 0;padding: 0\">\
                    </th></tr></tbody></table>";
        assert_eq!(aplatir(html), "<div><div><h1>Titre</h1></div></div>");
        // Deux colonnes de contenu : le tableau reste.
        let deux = "<table><tbody><tr><td>a</td><td>b</td><td style=\"width:0\"></td></tr></tbody></table>";
        assert_eq!(aplatir(deux), deux);
    }

    #[test]
    fn colonnes_inversees_remises_dans_le_sens_du_texte() {
        // Même avis : `dir="rtl"` inversait les colonnes sur téléphone ; Qt
        // l'appliquait au texte, « -67% » devenait « 67%- ».
        let html = "<table width=\"100%\" dir=\"rtl\" style=\"direction:rtl;\"><tbody><tr>\
                    <th style=\"direction:ltr\">-67%</th><th style=\"direction:ltr\">b</th></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<table width=\"100%\"><tbody><tr>\
             <th style=\"direction:ltr\">-67%</th><th style=\"direction:ltr\">b</th></tr></tbody></table>"
        );
        // Un texte qui s'écrit vraiment de droite à gauche garde sa direction.
        let arabe = "<table dir=\"rtl\"><tbody><tr><td>أ</td><td>ب</td></tr></tbody></table>";
        assert_eq!(aplatir(arabe), arabe);
    }

    #[test]
    fn interligne_des_cellules_gardees() {
        // Même lettre : des vignettes en interligne nul, dont l'image recouvrait
        // le texte suivant, et un bouton noir dont le libellé débordait.
        let html = "<table><tbody><tr><td style=\"line-height: 0; padding-top: 12px;\">a</td>\
                    <td bgcolor=\"#000000\"><table><tbody><tr><td style=\"font-size: 28px; line-height: 42px\">\
                    Voir plus</td></tr></tbody></table></td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<table><tbody><tr><td style=\"padding-top: 12px\">a</td><td bgcolor=\"#000000\">\
             <div><div style=\"font-size: 28px\">Voir plus</div></div></td></tr></tbody></table>"
        );
    }

    #[test]
    fn fond_transmis_au_tableau_garde() {
        // La signature de Steam : barre bleue, espace, texte clair, dans un
        // encadré sombre aplati. Sans le fond, le texte clair restait sur blanc.
        let html = "<table bgcolor=\"#212429\"><tbody><tr><td><table width=\"100%\"><tbody><tr>\
                    <td width=\"3\" bgcolor=\"#3a9aed\"></td><td style=\"line-height:22px\">Cordialement</td>\
                    </tr></tbody></table></td></tr></tbody></table>";
        assert_eq!(
            aplatir(html),
            "<div style=\"background-color:#212429\"><div><table width=\"100%\" bgcolor=\"#212429\"><tbody><tr>\
             <td width=\"3\" bgcolor=\"#3a9aed\"></td><td style=\"line-height:22px\">Cordialement</td>\
             </tr></tbody></table></div></div>"
        );
        // Un tableau qui a son fond le garde ; sur la page, aucun n'est ajouté.
        let propre = "<div style=\"background-color:#000\"><table bgcolor=\"#fff\"><tbody><tr><td>a</td>\
                      <td>b</td></tr></tbody></table></div>";
        assert_eq!(aplatir(propre), propre);
        let page = "<table><tbody><tr><td>a</td><td>b</td></tr></tbody></table>";
        assert_eq!(aplatir(page), page);
    }

    /// Tableau de données collé d'Excel (0.6.37) : bordure de tableau à la
    /// couleur de celles des cellules ; cellules sans bordures, largeurs ni
    /// `nowrap` ; tableau sans largeur.
    #[test]
    fn tableau_de_donnees_a_bordures() {
        let cellule = |texte: &str, gauche: bool| {
            format!(
                "<td width=\"80\" nowrap=\"\" valign=\"bottom\" style=\"width:60.0pt; border:solid windowtext 1.0pt; {}\
                 padding:0cm 3.5pt 0cm 3.5pt; height:15.0pt\"><p class=\"MsoNormal\"><b>{texte}</b></p></td>",
                if gauche { "" } else { "border-left:none; " }
            )
        };
        let html = format!(
            "<table class=\"MsoNormalTable\" border=\"0\" cellspacing=\"0\" cellpadding=\"0\" width=\"1188\" \
             style=\"width:891.0pt; border-collapse:collapse\"><tbody><tr>{}{}</tr><tr>{}{}</tr></tbody></table>",
            cellule("Transporteur", true),
            cellule("Date de ramasse", false),
            cellule("TRANSPORTS", true),
            cellule("04.11", false)
        );
        let sortie = aplatir(&html);
        assert!(
            sortie.starts_with(
                "<table class=\"MsoNormalTable\" cellpadding=\"0\" border=\"1\" cellspacing=\"0\" \
                 style=\"border-collapse:collapse;border-style:solid;border-color:#000000\"><tbody><tr>\
                 <td valign=\"bottom\" style=\"padding:0px 5px 0px 5px;height:15.0pt\">\
                 <p class=\"MsoNormal\"><b>Transporteur</b></p></td>"
            ),
            "{sortie}"
        );
        for absent in ["width", "nowrap", "windowtext", "border-left", "1.0pt"] {
            assert!(!sortie.contains(absent), "{absent} : {sortie}");
        }
        assert_eq!(sortie.matches("<td valign=\"bottom\" style=\"padding:0px 5px 0px 5px;height:15.0pt\">").count(), 4);

        // Une couleur dite est reprise ; une bordure nulle ou absente ne fait
        // pas une grille.
        let bleu = "<table><tbody><tr><td style=\"border:1px solid #4472C4\">a</td>\
                    <td style=\"border-top:1px solid #4472C4\">b</td></tr></tbody></table>";
        assert!(aplatir(bleu).contains(
            "border=\"1\" cellspacing=\"0\" style=\"border-collapse:collapse;border-style:solid;border-color:#4472C4\""
        ));
        // Une liste dont les lignes sont soulignées d'un filet (avis de
        // Microsoft) non plus : il y faut des traits dans les deux sens.
        for sans in [
            "border:none",
            "border:0",
            "border:0px solid #000",
            "border-bottom:hidden",
            "border-bottom: solid 1px #dedede",
            "border:solid 1px #000; border-left:none; border-right:none",
            "border:revert!important",
            "border:1px #000",
        ] {
            let html = format!(
                "<table><tbody><tr><td width=\"80\" style=\"{sans}\">a</td><td width=\"80\" style=\"{sans}\">b</td>\
                 </tr></tbody></table>"
            );
            assert_eq!(aplatir(&html), html, "{sans}");
        }
        // Une cellule bordée sur quatre : la bordure d'un bouton, pas une grille.
        let bouton = "<table><tbody><tr><td width=\"200\">texte</td><td width=\"120\" style=\"border:1px solid #000\">\
                      bouton</td></tr><tr><td>a</td><td>b</td></tr></tbody></table>";
        assert_eq!(aplatir(bouton), bouton);
    }

    /// Retraits d'une cellule de tableau de données en pixels (0.7.3) : Qt ne
    /// lit que ceux-là, et le texte collé aux bords de sa case rendait la
    /// sélection à la souris d'une référence presque impossible.
    #[test]
    fn retraits_des_cellules_en_pixels() {
        assert_eq!(
            retraits_en_pixels("padding:0cm 5.4pt 0cm 5.4pt;height:1.0cm"),
            "padding:0px 7px 0px 7px;height:1.0cm"
        );
        assert_eq!(
            retraits_en_pixels("padding-left: 3.5pt;padding-right:0.1in"),
            "padding-left:5px;padding-right:10px"
        );
        assert_eq!(retraits_en_pixels("padding:0 2mm"), "padding:0px 8px");
        assert_eq!(retraits_en_pixels("PADDING:1pc !important"), "PADDING:16px !important");
        assert_eq!(retraits_en_pixels("padding:4px 8px"), "padding:4px 8px");
        // Une longueur relative, ou ce qui n'est pas une longueur : intact.
        for intact in ["padding:1em 5.4pt", "padding:5%", "padding:auto", "padding:", "padding:5", "color:#333"] {
            assert_eq!(retraits_en_pixels(intact), intact);
        }
        // Le tableau d'un bon de commande d'Outlook : la référence garde ses
        // retraits ; une cellule hors d'un tableau de données, les siens.
        let cellule = |texte: &str| {
            format!(
                "<td width=\"132\" style=\"width:99.2pt;border-top:none;border-left:none;border-bottom:solid windowtext 1.0pt;\
                 border-right:solid windowtext 1.0pt;padding:0cm 5.4pt 0cm 5.4pt;height:1.0cm\">\
                 <p class=\"MsoNormal\" align=\"center\">{texte}</p></td>"
            )
        };
        let html = format!(
            "<table class=\"MsoTableGrid\" border=\"1\" cellspacing=\"0\" cellpadding=\"0\"><tbody><tr>{}{}</tr><tr>{}{}</tr></tbody></table>",
            cellule("Poids"),
            cellule("Référence"),
            cellule("1200"),
            cellule("REF0001")
        );
        let sortie = aplatir(&html);
        assert_eq!(sortie.matches("<td style=\"padding:0px 7px 0px 7px;height:1.0cm\">").count(), 4, "{sortie}");
        // Sous le fond d'une case ou d'une ligne, que Qt Quick ne peint que
        // sous le texte, les retraits restent ceux d'avant : ignorés.
        for (ligne, case) in [("<tr>", " bgcolor=\"#F79646\""), ("<tr style=\"background:#F79646\">", "")] {
            let html = format!(
                "<table border=\"1\" cellspacing=\"0\" cellpadding=\"0\"><tbody>{ligne}\
                 <td{case} style=\"border:solid windowtext 1.0pt;padding:0cm 5.4pt\">Poids</td>\
                 <td{case} style=\"border:solid windowtext 1.0pt;padding:0cm 5.4pt\">Référence</td></tr>\
                 <tr><td style=\"border:solid windowtext 1.0pt;padding:0cm 5.4pt\">1200</td>\
                 <td style=\"border:solid windowtext 1.0pt;padding:0cm 5.4pt\">REF0001</td></tr></tbody></table>"
            );
            let sortie = aplatir(&html);
            assert_eq!(sortie.matches("style=\"padding:0cm 5.4pt\"").count(), 2, "{sortie}");
            assert_eq!(sortie.matches("style=\"padding:0px 7px\"").count(), 2, "{sortie}");
        }
        let sans_grille = "<table><tbody><tr><td style=\"padding:0cm 5.4pt\">a</td><td>b</td></tr></tbody></table>";
        assert_eq!(aplatir(sans_grille), sans_grille);
    }

    #[test]
    fn elements_vides_et_texte_conserves() {
        let html = "<style>a > b { color: red }</style><p>Un<br>deux <img src=\"x\" width=\"32\"> &lt;trois&gt;</p>";
        assert_eq!(aplatir(html), html);
    }

    #[test]
    fn html_mal_forme_rendu_tel_quel() {
        for html in ["<div><p>x</div>", "<div>x", "x</div>", "<table><tr><td>x</td>"] {
            assert_eq!(aplatir(html), html);
        }
    }

    #[test]
    fn imbrication_hostile_rendue_telle_quelle() {
        // Cent mille niveaux, bien formés : sans borne, la récursion de
        // `transformer` arrêtait le programme.
        let html = format!("{}x{}", "<div>".repeat(100_000), "</div>".repeat(100_000));
        assert_eq!(aplatir(&html), html);
        // Une imbrication ordinaire est toujours traitée.
        let html = format!("{}<table><tr><td>x</td></tr></table>{}", "<div>".repeat(50), "</div>".repeat(50));
        assert!(!aplatir(&html).contains("<table"));
    }
}
