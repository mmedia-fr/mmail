// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves du tri de la liste des messages (TriMessages.qml) : tris proposés,
// clé de chaque ligne, liste rangée, et changements de l'index appliqués à
// une liste rangée (demande d'un utilisateur du 18/12/2026 : trier la liste
// d'un dossier par expéditeur, et par destinataire dans les envois).
//
// Lancées par la CI (qmltestrunner, plateforme offscreen) :
//   qmltestrunner -input core/essais-qml -import core/essais-qml/modules
//
// Noms d'essai sans accents : l'ordre des lettres accentuées dépend de la
// collation du système, ce que ces épreuves n'ont pas à trancher.
import QtQuick
import QtTest
import "../qml" as Interface

Item {
    id: racine

    ListModel { id: modele }
    Interface.TriMessages {
        id: tri
        modele: modele
    }

    // Une ligne de la liste, telle que la rend le noyau.
    function ligne(uid, h, expediteur, sujet, taille, destinataires) {
        return { uid: uid, h: h, expediteur: expediteur, adresse: expediteur.toLowerCase() + "@exemple.fr",
                 destinataires: destinataires || "", sujet: sujet, taille: taille, lu: false, groupe: "" }
    }
    // Neuf messages d'une boîte de réception.
    function reception() {
        return [
            ligne(1, 1000, "Dupont", "Devis", 5000),
            ligne(2, 2000, "bernard", "RE: Devis", 12000),
            ligne(3, 3000, "Martin", "Facture", 300),
            ligne(4, 4000, "Dupont", "TR : Planning", 800),
            ligne(5, 5000, "Albert", "Fwd: RE: Avoir", 70000),
            ligne(6, 6000, "martin", "Re[2]: Facture", 300),
            ligne(7, 7000, "Zoe", "Bilan", 1),
            ligne(8, 8000, "Dupont", "devis signe", 5000),
            ligne(9, 9000, "Charles", "AW: Planning", 2500)
        ]
    }
    function uids(lignes) { return lignes.map(function(l) { return l.uid }) }
    function uidsDuModele() {
        var r = []
        for (var i = 0; i < modele.count; ++i)
            r.push(modele.get(i).uid)
        return r
    }
    function lignesDuModele() {
        var r = []
        for (var i = 0; i < modele.count; ++i) {
            var l = modele.get(i)
            r.push(ligne(l.uid, l.h, l.expediteur, l.sujet, l.taille, l.destinataires))
        }
        return r
    }
    function poser(lignes) {
        modele.clear()
        modele.append(tri.poser(lignes))
    }
    function changements(retires, modifies, ajoutes) {
        return { retires: retires, modifies: modifies, ajoutes: ajoutes }
    }
    function jamaisMasquee(uid) { return false }
    function groupe(h) { return "g" + Math.floor(h / 10000) }

    TestCase {
        name: "TriMessages"

        function init() {
            tri.choisi = "recents"
            tri.rechercheGlobale = false
            tri.listeMulti = false
            tri.roleCourant = "Inbox"
            modele.clear()
        }

        function libelles() { return tri.tris.map(function(t) { return t.libelle }) }

        function test_tris_proposes() {
            compare(libelles(), ["Plus récents", "Plus anciens", "Expéditeur", "Objet", "Plus gros"])
            // Éléments envoyés et brouillons : « Destinataire ».
            tri.roleCourant = "Sent"
            compare(libelles()[2], "Destinataire")
            tri.roleCourant = "Drafts"
            compare(libelles()[2], "Destinataire")
            // Plusieurs dossiers à la fois : « Expéditeur », et « Dossier » en
            // plus dans une recherche dans toutes les boîtes.
            tri.listeMulti = true
            tri.rechercheGlobale = true
            compare(libelles(), ["Plus récents", "Plus anciens", "Expéditeur", "Objet", "Plus gros", "Dossier"])
        }

        function test_tri_en_vigueur() {
            compare(tri.cle, "recents")
            verify(!tri.autreQueLIndex)
            verify(tri.parDate)
            tri.choisi = "anciens"
            verify(tri.autreQueLIndex)
            verify(tri.parDate)
            tri.choisi = "expediteur"
            compare(tri.cle, "expediteur")
            verify(tri.autreQueLIndex)
            verify(!tri.parDate)
            // « Dossier » n'a cours que dans toutes les boîtes ; une valeur
            // inconnue (profil d'une autre version) non plus.
            tri.choisi = "dossier"
            compare(tri.cle, "recents")
            tri.rechercheGlobale = true
            compare(tri.cle, "dossier")
            tri.choisi = "inconnu"
            compare(tri.cle, "recents")
        }

        function test_ranger_par_date() {
            compare(uids(tri.trier(reception())), [9, 8, 7, 6, 5, 4, 3, 2, 1])
            tri.choisi = "anciens"
            compare(uids(tri.trier(reception())), [1, 2, 3, 4, 5, 6, 7, 8, 9])
        }

        function test_ranger_par_expediteur() {
            tri.choisi = "expediteur"
            // Sans égard à la casse ; à nom égal, les plus récents d'abord.
            compare(uids(tri.trier(reception())), [5, 2, 9, 8, 4, 1, 6, 3, 7])
        }

        function test_ranger_par_objet() {
            tri.choisi = "objet"
            // Sans « RE : », « TR : », « Fwd: », « Re[2]: », « AW: » : une
            // conversation reste groupée.
            compare(uids(tri.trier(reception())), [5, 7, 2, 1, 8, 6, 3, 9, 4])
            compare(tri.cleDe(ligne(1, 1, "X", "Fwd: RE: Avoir", 1)), "avoir")
            compare(tri.cleDe(ligne(1, 1, "X", "Re[2]: Facture", 1)), "facture")
        }

        function test_ranger_par_taille() {
            tri.choisi = "taille"
            compare(uids(tri.trier(reception())), [5, 2, 8, 1, 9, 4, 6, 3, 7])
        }

        function test_destinataires_dans_les_envois() {
            tri.choisi = "expediteur"
            var envoyes = [
                ligne(1, 1000, "Moi", "Devis", 10, "Martin"),
                ligne(2, 2000, "Moi", "Devis", 10, "albert; Zoe"),
                ligne(3, 3000, "Moi", "Facture", 10, ""),
                ligne(4, 4000, "Moi", "Relance", 10, "Charles")
            ]
            // Réception : l'expéditeur ; tous « Moi », la date départage.
            compare(uids(tri.trier(envoyes)), [4, 3, 2, 1])
            // Éléments envoyés et brouillons : les destinataires que montre
            // la ligne ; sans destinataire connu, l'expéditeur.
            tri.roleCourant = "Sent"
            compare(uids(tri.trier(envoyes)), [2, 4, 1, 3])
            tri.roleCourant = "Drafts"
            compare(uids(tri.trier(envoyes)), [2, 4, 1, 3])
            // Plusieurs dossiers : le rôle du dossier de chaque ligne.
            tri.roleCourant = "Inbox"
            tri.listeMulti = true
            envoyes[0].role = "Sent"
            envoyes[1].role = "Inbox"
            compare(tri.cleDe(envoyes[0]), "martin")
            compare(tri.cleDe(envoyes[1]), "moi")
        }

        // Après chaque changement : le modèle reste rangé, sans doublon.
        function verifierRange(attendus, message) {
            var vus = {}
            var lignes = lignesDuModele()
            for (var i = 0; i < lignes.length; ++i) {
                verify(!vus[lignes[i].uid], message + " : UID " + lignes[i].uid + " en double")
                vus[lignes[i].uid] = true
            }
            compare(uidsDuModele(), uids(tri.trier(lignes)), message + " : liste rangée")
            if (attendus)
                compare(uidsDuModele(), attendus, message)
        }

        function test_changements_par_expediteur() {
            tri.choisi = "expediteur"
            poser(reception())
            verifierRange([5, 2, 9, 8, 4, 1, 6, 3, 7], "posée")
            // Deux arrivées : chacune à sa place, la plus récente avant ses
            // homonymes.
            var absents = tri.appliquer(changements([], [], [ligne(10, 9500, "Dupont", "Nouveau", 10),
                                                             ligne(11, 100, "Bob", "Ancien", 10)]),
                                        jamaisMasquee, groupe)
            compare(Object.keys(absents).length, 0)
            verifierRange([5, 2, 11, 9, 10, 8, 4, 1, 6, 3, 7], "arrivées")
            compare(modele.get(4).groupe, "g0", "groupe posé à l'arrivée")
            // Un message lu : sur place.
            var lu = ligne(4, 4000, "Dupont", "TR : Planning", 800)
            lu.lu = true
            tri.appliquer(changements([], [lu], []), jamaisMasquee, groupe)
            verifierRange([5, 2, 11, 9, 10, 8, 4, 1, 6, 3, 7], "lu")
            compare(modele.get(6).lu, true)
            // Retirés : retrouvés par leur UID et leur date seulement, comme
            // les rend le noyau ; un UID absent ne change rien.
            absents = tri.appliquer(changements([{ uid: 8, h: 8000 }, { uid: 3, h: 3000 }, { uid: 99, h: 1 }], [], []),
                                    jamaisMasquee, groupe)
            verifierRange([5, 2, 11, 9, 10, 4, 1, 6, 7], "retraits")
            compare(Object.keys(absents).sort(), ["3", "8", "99"])
            // Une ligne déjà là ne se double pas ; une ligne masquée (en cours
            // de déplacement) ne revient pas.
            tri.appliquer(changements([], [], [ligne(10, 9500, "Dupont", "Nouveau", 10), ligne(12, 50, "Eve", "x", 1)]),
                          function(uid) { return uid === 12 }, groupe)
            verifierRange([5, 2, 11, 9, 10, 4, 1, 6, 7], "doublon et masquée")
            // Ce qui range la ligne a changé : elle change de place.
            tri.appliquer(changements([], [ligne(7, 7000, "Adam", "Bilan", 1)], []), jamaisMasquee, groupe)
            verifierRange([7, 5, 2, 11, 9, 10, 4, 1, 6], "nom changé")
            // Retiré et rendu sous une autre date (le noyau fait ainsi quand la
            // date change) : à sa nouvelle place.
            tri.appliquer(changements([{ uid: 9, h: 9000 }], [], [ligne(9, 50, "Charles", "AW: Planning", 2500)]),
                          jamaisMasquee, groupe)
            verifierRange([7, 5, 2, 11, 9, 10, 4, 1, 6], "date changée")
        }

        function test_changements_par_taille_et_anciens() {
            tri.choisi = "taille"
            poser(reception())
            tri.appliquer(changements([{ uid: 2, h: 2000 }], [], [ligne(20, 20000, "Y", "y", 2500)]),
                          jamaisMasquee, groupe)
            verifierRange([5, 8, 1, 20, 9, 4, 6, 3, 7], "par taille")
            tri.choisi = "anciens"
            poser(reception())
            tri.appliquer(changements([{ uid: 1, h: 1000 }], [], [ligne(21, 1500, "Y", "y", 1)]),
                          jamaisMasquee, groupe)
            verifierRange([21, 2, 3, 4, 5, 6, 7, 8, 9], "plus anciens")
        }

        function test_rang_exact() {
            tri.choisi = "objet"
            poser(reception())
            for (var i = 0; i < modele.count; ++i) {
                var l = lignesDuModele()[i]
                compare(tri.rangExact(l, tri.cleDe(l)), i)
            }
            compare(tri.rangExact(ligne(42, 1, "X", "Devis", 1), "devis"), -1)
            // Par date aussi : la liste de l'index est rangée ainsi.
            tri.choisi = "recents"
            modele.clear()
            modele.append(tri.trier(reception()))
            compare(tri.rangExact(ligne(4, 4000, "Dupont", "", 1), ""), 5)
        }
    }
}
