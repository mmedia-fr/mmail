// SPDX-License-Identifier: GPL-3.0-or-later
// Tri de la liste des messages (« Trier par ») : les tris proposés, la clé
// qui range chaque ligne, la liste rangée, et les changements de l'index
// appliqués à une liste rangée.
//
// D'abord celui des résultats d'une recherche (demande du mainteneur, 11/10),
// le tri vaut aussi pour la liste d'un dossier et pour « Toutes les BàL »
// (demande d'un utilisateur du 18/12/2026). Il se fait sur le poste, jamais
// sur le serveur : un tri IMAP sur un gros dossier continue de tourner après
// qu'on l'a abandonné (constaté le 05/10).
//
// Un seul choix, gardé d'une session à l'autre (réglage « triListe » de
// Main.qml) : il vaut pour tous les dossiers, et « Expéditeur » y range selon
// le nom que montre la ligne — les destinataires dans les éléments envoyés et
// les brouillons, où l'expéditeur est partout soi-même. Trier la réception
// par expéditeur et les envois par destinataire est donc un seul réglage.
//
// Main.qml l'instancie (« TriMessages { id: triMessages } ») ; sans fenêtre
// ni noyau, il est éprouvé seul (core/essais-qml/tst_tri_messages.qml).
import QtQuick

QtObject {
    // Tri choisi, tel que gardé dans les réglages.
    property string choisi: "recents"
    // Recherche dans toutes les boîtes, ou dans tous les dossiers d'une boîte :
    // « Dossier » s'ajoute aux tris.
    property bool rechercheGlobale: false
    // Liste de plusieurs dossiers (recherche dans toutes les boîtes, Toutes
    // les BàL) : chaque ligne porte le rôle de son dossier ; sinon, c'est
    // celui du dossier ouvert.
    property bool listeMulti: false
    property string roleCourant: ""
    // Modèle de la liste (ListModel), pour placer et retrouver les lignes.
    property var modele: null

    // Liste d'un seul dossier d'envoi : « Destinataire » au lieu
    // d'« Expéditeur ».
    readonly property bool listeDEnvoi: !listeMulti && (roleCourant === "Sent" || roleCourant === "Drafts")
    readonly property var tris: [
        { cle: "recents", libelle: qsTr("Plus récents") },
        { cle: "anciens", libelle: qsTr("Plus anciens") },
        { cle: "expediteur", libelle: listeDEnvoi ? qsTr("Destinataire") : qsTr("Expéditeur") },
        { cle: "objet", libelle: qsTr("Objet") },
        { cle: "taille", libelle: qsTr("Plus gros") }
    ].concat(rechercheGlobale ? [{ cle: "dossier", libelle: qsTr("Dossier") }] : [])
    // Tri en vigueur : le choisi s'il a cours ici — « Dossier » n'a cours que
    // dans toutes les boîtes —, sinon les plus récents.
    readonly property string cle: tris.some(function(t) { return t.cle === choisi }) ? choisi : "recents"
    // Rangée autrement que l'index, du plus récent au plus ancien : la liste
    // d'un dossier se lit alors en entier pour être triée (cf. Main.qml,
    // poserListeTriee).
    readonly property bool autreQueLIndex: cle !== "recents"
    // Groupes par date : seulement dans un tri par date.
    readonly property bool parDate: cle === "recents" || cle === "anciens"

    // Clé de tri de chaque message posé d'un dossier, par UID : le noyau ne
    // rend d'un message retiré que son UID et sa date, de quoi le retrouver
    // avec elle (cf. appliquer). { uid: { cle, taille } }.
    property var cles: ({})

    /// Vrai si la ligne vient d'un dossier d'envoi : la liste y nomme les
    /// destinataires (cf. LigneMessage).
    function ligneDEnvoi(m) {
        var role = listeMulti ? (m.role || "") : roleCourant
        return role === "Sent" || role === "Drafts"
    }

    /// Texte qui range une ligne, en minuscules ; vide pour un tri par date ou
    /// par taille. L'objet se compare sans ses « RE : », « TR : » : une
    /// conversation reste groupée.
    function cleDe(m) {
        if (cle === "expediteur")
            return ((ligneDEnvoi(m) && m.destinataires) || m.expediteur || m.adresse || "").toLowerCase()
        if (cle === "objet")
            return (m.sujet || "").replace(/^\s*((re|tr|fw|fwd|aw|wg)\s*(\[\d+\])?\s*:\s*)+/i, "").toLowerCase()
        if (cle === "dossier")
            return (m.cheminAffiche || "").toLowerCase()
        return ""
    }

    /// Ordre de deux lignes `a` et `b`, de clés `ca` et `cb` (cf. cleDe),
    /// dans le tri `tri` ; à égalité, les plus récentes d'abord.
    function comparerSelon(tri, a, b, ca, cb) {
        if (tri === "anciens")
            return a.h - b.h || a.uid - b.uid
        var ecart = tri === "taille" ? b.taille - a.taille
                  : ca.length > 0 || cb.length > 0 ? ca.localeCompare(cb) : 0
        return ecart || b.h - a.h || b.uid - a.uid
    }
    function comparer(a, b, ca, cb) {
        return comparerSelon(cle, a, b, ca, cb)
    }

    /// Les lignes rangées, chacune avec sa clé : `[{l, c}]`. Chaque clé se
    /// calcule une fois.
    function rangerAvecCles(lignes) {
        var tri = cle
        var avecCles = lignes.map(function(l) { return { l: l, c: cleDe(l) } })
        avecCles.sort(function(x, y) { return comparerSelon(tri, x.l, y.l, x.c, y.c) })
        return avecCles
    }

    /// Les lignes, rangées.
    function trier(lignes) {
        return rangerAvecCles(lignes).map(function(x) { return x.l })
    }

    /// Les lignes d'un dossier, rangées ; leurs clés sont notées pour
    /// retrouver plus tard celles que le noyau retire.
    function poser(lignes) {
        var notees = {}
        var rangees = rangerAvecCles(lignes).map(function(x) {
            notees[x.l.uid] = { cle: x.c, taille: x.l.taille }
            return x.l
        })
        cles = notees
        return rangees
    }

    /// Premier rang du modèle dont la ligne vient après `m`, de clé `c` —
    /// par dichotomie : `ListModel.get` coûte trop pour parcourir 40 000
    /// lignes à chaque message lu.
    function rang(m, c) {
        var bas = 0
        var haut = modele.count
        while (bas < haut) {
            var milieu = (bas + haut) >> 1
            var l = modele.get(milieu)
            if (comparer(l, m, cleDe(l), c) <= 0)
                bas = milieu + 1
            else
                haut = milieu
        }
        return bas
    }

    /// Rang de `m` (de clé `c`) dans le modèle rangé, -1 s'il n'y est pas.
    function rangExact(m, c) {
        var i = rang(m, c) - 1
        return i >= 0 && modele.get(i).uid === m.uid ? i : -1
    }

    /// Changements de l'index (`{retires, modifies, ajoutes}`, cf.
    /// `changementsListe` du noyau) appliqués au modèle rangé d'un dossier :
    /// chaque ligne se place, ou se retrouve, selon le tri. `masquee(uid)` :
    /// ligne retirée d'avance (déplacement en cours), à ne pas remettre ;
    /// `groupe(h)` : groupe de dates d'une ligne. Rend les UID qui ne sont
    /// plus dans le dossier.
    function appliquer(changements, masquee, groupe) {
        var absents = {}
        var aPlacer = []
        // Retirés : retrouvés par la clé notée quand ils ont été posés.
        for (var i = 0; i < changements.retires.length; ++i) {
            var r = changements.retires[i]
            var connue = cles[r.uid]
            if (connue) {
                var k = rangExact({ uid: r.uid, h: r.h, taille: connue.taille }, connue.cle)
                if (k >= 0)
                    modele.remove(k)
                delete cles[r.uid]
            }
            absents[r.uid] = true
        }
        // Modifiés (lu, drapeaux, catégories…) : mis à jour sur place. Si ce
        // qui les range a changé — destinataires relus, par exemple —, ils
        // changent de place.
        for (var j = 0; j < changements.modifies.length; ++j) {
            var m = changements.modifies[j]
            var km = rangExact(m, cleDe(m))
            if (km >= 0) {
                modele.set(km, m)
                continue
            }
            var avant = cles[m.uid]
            var ka = avant ? rangExact({ uid: m.uid, h: m.h, taille: avant.taille }, avant.cle) : -1
            if (ka >= 0) {
                modele.remove(ka)
                aPlacer.push(m)
            }
        }
        for (var a = 0; a < changements.ajoutes.length; ++a) {
            var n = changements.ajoutes[a]
            delete absents[n.uid]
            if (!masquee(n.uid))
                aPlacer.push(n)
        }
        for (var p = 0; p < aPlacer.length; ++p) {
            var l = aPlacer[p]
            var c = cleDe(l)
            if (rangExact(l, c) >= 0)
                continue
            l.groupe = groupe(l.h)
            cles[l.uid] = { cle: c, taille: l.taille }
            modele.insert(rang(l, c), l)
        }
        return absents
    }
}
