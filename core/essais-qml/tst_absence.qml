// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves du dialogue « Réponse automatique d'absence » (DialogueAbsence.qml)
// avec un faux noyau : ce qu'il montre du réglage lu, ce qu'il envoie — et ce
// qu'il garde : un texte non touché ne part pas —, ce qu'il refuse, et la
// demande d'autorisation.
import QtQuick
import QtQuick.Controls
import QtTest
import "../qml" as Interface

Item {
    id: racine
    width: 900
    height: 800

    FenetreEssai {
        id: fenetre
        property int width: racine.width
        property int height: racine.height
        property var liste: [{ id: 1, adresse: "imap@exemple.fr", auth: "" },
                             { id: 2, adresse: "a@exemple.fr", auth: "microsoft" },
                             { id: 3, adresse: "b@exemple.fr", auth: "microsoft" },
                             { id: 4, adresse: "g@exemple.fr", auth: "google" }]
        function listeComptes() { return liste }
    }
    QtObject {
        id: boite
        signal absenceRecue(int compte, string json, string message, bool aAutoriser, bool ecrite)
        property string erreur: "hors ligne"
        property bool repond: true
        property var lectures: []
        property var ecritures: []
        property int autorisations: 0
        function lireAbsence(compte) { lectures = lectures.concat([compte]); return repond }
        function poserAbsence(compte, json) {
            ecritures = ecritures.concat([{ compte: compte, r: JSON.parse(json) }])
            return repond
        }
        // Vide : rien ne s'ouvre dans un navigateur pendant l'épreuve.
        function autoriserAbsence(compte) { autorisations += 1; return "" }
    }

    Interface.DialogueAbsence { id: dlg }

    TestCase {
        name: "Absence"
        when: windowShown

        readonly property double debut: new Date(2099, 11, 24, 18, 0).getTime()
        readonly property double fin: new Date(2100, 0, 4, 8, 30).getTime()

        function reglage(change) {
            return JSON.stringify(Object.assign({ active: true, programmee: true, debut: debut, fin: fin, audience: "all",
                                                  interne: "Bonjour,\nabsent", externe: "Bonjour,\nabsent" }, change || {}))
        }
        function chercher(nom, depuis) {
            if (!depuis)
                return null
            if (depuis.objectName === nom)
                return depuis
            var enfants = depuis.children || []
            for (var i = 0; i < enfants.length; ++i) {
                var trouve = chercher(nom, enfants[i])
                if (trouve)
                    return trouve
            }
            return null
        }
        function champ(nom) {
            var c = chercher(nom, dlg.contentItem)
            verify(c, nom)
            return c
        }
        function ouvrirSur(change) {
            dlg.ouvrir(2)
            boite.absenceRecue(2, reglage(change), "", false, false)
        }
        function envoye() {
            compare(boite.ecritures.length, 1)
            return boite.ecritures[0].r
        }

        function init() {
            dlg.close()
            dlg.delai = 60000
            boite.repond = true
            boite.lectures = []
            boite.ecritures = []
            boite.autorisations = 0
        }

        function test_reglage_lu() {
            dlg.ouvrir(3)
            compare(boite.lectures, [3])
            compare(dlg.comptes.length, 3)
            verify(!champ("champAlias").visible)
            verify(dlg.attente)
            verify(!champ("boutonEnregistrer").visible)
            // La réponse d'un autre compte n'entre pas.
            boite.absenceRecue(2, reglage(), "", false, false)
            compare(dlg.lu, null)
            boite.absenceRecue(3, reglage({ audience: "contactsOnly", externe: "Autre" }), "", false, false)
            verify(!dlg.attente)
            verify(champ("caseActive").checked && champ("casePeriode").checked && champ("caseExterne").checked)
            compare(champ("champDebutJour").text, "24/12/2099")
            compare(champ("champDebutHeure").text, "18:00")
            compare(champ("champFinJour").text, "04/01/2100")
            compare(champ("champFinHeure").text, "08:30")
            compare(champ("choixAudience").currentIndex, 1)
            verify(!champ("caseMeme").checked)
            compare(champ("champExterne").text, "Autre")
        }

        // Boîte Mailcow : ni autorisation, ni « mes contacts », et ses autres
        // adresses. Un compte Google n'est pas proposé.
        function test_boite_mailcow() {
            dlg.ouvrir(1)
            compare(boite.lectures, [1])
            boite.absenceRecue(1, reglage({ alias: "contact@exemple.fr" }), "", false, false)
            tryVerify(function() { return dlg.opened })
            verify(champ("champAlias").visible)
            compare(champ("champAlias").text, "contact@exemple.fr")
            compare(champ("choixAudience").count, 1)
            champ("champAlias").text = " b@exemple.fr "
            dlg.enregistrer()
            var r = envoye()
            compare(r.alias, "b@exemple.fr")
            compare(r.audience, "all")
            dlg.ouvrir(4)
            compare(dlg.compte, 1)
        }

        // Une période à venir est proposée.
        function test_premiere_absence() {
            dlg.ouvrir(2)
            compare(boite.lectures, [2])
            boite.absenceRecue(2, reglage({ active: false, programmee: false, debut: 0, fin: 0, audience: "none",
                                            interne: "", externe: "" }), "", false, false)
            verify(!champ("caseActive").checked)
            verify(champ("casePeriode").checked)
            champ("caseActive").checked = true
            dlg.enregistrer()
            verify(dlg.erreur, "sans message, rien ne part")
            compare(boite.ecritures.length, 0)
            champ("champInterne").text = "Absent.\nMerci"
            champ("caseExterne").checked = true
            dlg.enregistrer()
            var r = envoye()
            verify(r.active && r.programmee)
            verify(r.debut > Date.now() && r.fin - r.debut >= 23 * 3600000)
            compare(r.audience, "all")
            compare(r.interne, "Absent.\nMerci")
            compare(r.externe, "Absent.\nMerci")
            verify(dlg.attente)
            boite.absenceRecue(2, reglage(), "", false, true)
            verify(!dlg.erreur && dlg.message.indexOf("24/12/2099 18:00") > 0, dlg.message)
        }

        function test_texte_non_touche_garde() {
            ouvrirSur()
            champ("champFinJour").text = "5/1/2100"
            dlg.enregistrer()
            var r = envoye()
            compare(r.interne, undefined)
            compare(r.alias, undefined)
            compare(r.externe, undefined)
            compare(r.debut, debut)
            compare(r.fin, new Date(2100, 0, 5, 8, 30).getTime())
        }

        function test_arret() {
            ouvrirSur()
            champ("caseActive").checked = false
            // Des dates qui ne se lisent pas n'empêchent pas d'arrêter.
            champ("champFinJour").text = "n'importe"
            dlg.enregistrer()
            verify(!envoye().active)
            boite.absenceRecue(2, reglage({ active: false, programmee: false }), "", false, true)
            verify(dlg.message.indexOf("arrêtée") > 0, dlg.message)
        }

        function test_periodes_refusees_data() {
            return [{ tag: "illisible", jour: "bientôt" }, { tag: "à l'envers", jour: "23/12/2099" },
                    { tag: "passée", jour: "02/01/2020", debut: "01/01/2020" }]
        }
        function test_periodes_refusees(d) {
            ouvrirSur()
            if (d.debut)
                champ("champDebutJour").text = d.debut
            champ("champFinJour").text = d.jour
            dlg.enregistrer()
            verify(dlg.erreur)
            compare(boite.ecritures.length, 0)
        }

        function test_autorisation() {
            dlg.ouvrir(2)
            verify(!champ("boutonAutoriser").visible)
            boite.absenceRecue(2, "", "AADSTS65001", true, false)
            verify(champ("boutonAutoriser").visible)
            verify(!champ("boutonEnregistrer").visible)
            tryVerify(function() { return dlg.opened })
            waitForRendering(racine)
            mouseClick(champ("boutonAutoriser"))
            compare(boite.autorisations, 1)
            boite.absenceRecue(2, reglage(), "", false, false)
            verify(!champ("boutonAutoriser").visible)
            verify(champ("boutonEnregistrer").visible)
        }

        // Un refus d'enregistrer garde la saisie.
        function test_echecs() {
            ouvrirSur()
            champ("champInterne").text = "Nouveau texte"
            dlg.enregistrer()
            boite.absenceRecue(2, "", "Access is denied.", false, true)
            verify(dlg.erreur && dlg.message.indexOf("Access is denied.") > 0)
            compare(champ("champInterne").text, "Nouveau texte")
            verify(champ("boutonEnregistrer").enabled)
            // Compte injoignable : dit tout de suite, ou au bout du délai.
            boite.repond = false
            dlg.charger(2)
            verify(dlg.erreur && !dlg.attente && champ("boutonRelire").visible)
            boite.repond = true
            dlg.delai = 30
            dlg.charger(2)
            verify(dlg.attente)
            tryVerify(function() { return dlg.erreur && !dlg.attente }, 2000)
        }

        function test_sans_compte_reglable() {
            var avant = fenetre.liste
            fenetre.liste = [avant[3]]
            dlg.ouvrir(4)
            compare(boite.lectures.length, 0)
            verify(!champ("boutonEnregistrer").visible)
            fenetre.liste = avant
        }
    }
}
