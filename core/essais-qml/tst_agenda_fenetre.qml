// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves de l'agenda dans sa propre fenêtre (FenetreAgenda.qml), avec un
// faux noyau : le bouton « Fenêtre à part » le demande ; la vue passe dans la
// fenêtre et ses fenêtres d'un événement s'y ouvrent, centrées ; « Rattacher »
// est proposé, la vue suit la largeur de sa fenêtre, les messages de
// l'agenda s'y affichent ; à la fermeture, la vue revient à sa place et ses
// fenêtres d'un événement s'ouvrent de nouveau dans la fenêtre d'origine.
import QtQuick
import QtQuick.Controls
import QtTest
import "../qml" as Interface

Item {
    id: racine
    width: 1100
    height: 800

    FenetreEssai { id: fenetre }

    QtObject {
        id: noyau
        signal agendasSynchronises(bool change, string erreurs)
        signal agendasMicrosoftAutorises(string compte, string message)
        signal agendasColleguesAutorises(string compte, string message)
        signal visioPrete(string lien, string message)
        signal evenementEnregistre(bool ok, string message)
        property string erreur: ""
        property bool agendaOccupe: false
        property int synchronisations: 0
        function agendas() {
            return JSON.stringify([{ id: 1, compte: 1, boite: "essai@exemple.fr", nom: "Personnel", couleur: "#3060c0",
                                     affiche: true, ecriture: true, invitations: true, microsoft: false, visio: "" }])
        }
        function agendasMicrosoft() { return "[]" }
        function agendasCollegues() { return "[]" }
        function vueAgenda(genre, jour) {
            var j = []
            for (var i = 0; i < 7; ++i)
                j.push({ date: "2026-11-" + (16 + i), jour: 16 + i, semaine: "", aujourdhui: false, horsMois: false })
            return JSON.stringify({ genre: "semaine", titre: "", jours: j, nombre: 0, bandes: [], lignes: 0,
                                    fiches: [], cases: [] })
        }
        function synchroniserAgendas(forcer) { synchronisations++ }
        function afficherAgenda(agenda, affiche) {}
        function lienVisio(agenda, lieu, organisateur) { return "" }
        function enregistrerEvenement(texte) {}
        function adressesConnues(debut) { return "[]" }
    }

    // Ce que fait la fenêtre principale (Main.qml) : la fenêtre à part tant
    // qu'elle est ouverte, et la vue rendue à sa place à la fermeture.
    property var aPart: null
    property int demandes: 0
    property int rendues: 0

    Item {
        id: place
        anchors.fill: parent
        Interface.Agenda {
            id: vue
            anchors.fill: parent
            boite: noyau
            accent: "#3060c0"
            separee: !!racine.aPart
            compact: racine.aPart ? racine.aPart.compact : false
            onFenetreDemandee: racine.demandes++
        }
    }

    Component {
        id: composantFenetre
        Interface.FenetreAgenda {
            id: f
            onRendue: {
                racine.rendues++
                vue.parent = place
                racine.aPart = null
                Qt.callLater(function() { f.destroy() })
            }
        }
    }

    TestCase {
        name: "AgendaFenetre"
        when: windowShown

        property var saisie: vue.saisieEvenement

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
        function bouton() {
            return chercher("boutonFenetreAgenda", vue)
        }
        function ouvrirSaisie() {
            vue.nouvelEvenement("2026-11-17", 600, false, 60)
            tryVerify(function() { return saisie.opened })
            waitForItemPolished(saisie.contentItem)
            waitForRendering(saisie.contentItem)
        }
        // Centre horizontal de la fenêtre d'un événement, dans sa fenêtre.
        function centreSaisie() {
            return saisie.contentItem.mapToItem(null, saisie.contentItem.width / 2, 0).x
        }
        function initTestCase() {
            waitForRendering(vue)
        }
        function cleanup() {
            saisie.close()
            if (racine.aPart)
                racine.aPart.close()
            tryVerify(function() { return racine.aPart === null })
        }

        function test_1_bouton_demande_la_fenetre() {
            var b = bouton()
            verify(b !== null)
            verify(b.visible)
            compare(b.text, "Fenêtre à part")
            mouseClick(b)
            compare(racine.demandes, 1)
        }

        function test_2_aller_et_retour() {
            var principale = vue.Window.window
            verify(principale !== null)

            var f = composantFenetre.createObject(null, { boite: noyau, vue: vue })
            verify(f !== null)
            racine.aPart = f
            tryVerify(function() { return f.visible && f.width > 0 })
            waitForRendering(f.contentItem)

            // La vue est dans la fenêtre à part, et elle seule.
            compare(vue.Window.window, f)
            verify(vue.visible)
            compare(bouton().text, "Rattacher")

            // Sa fenêtre d'un événement s'ouvre dans la fenêtre à part, centrée.
            ouvrirSaisie()
            compare(saisie.contentItem.Window.window, f)
            verify(Math.abs(centreSaisie() - f.width / 2) <= 2, centreSaisie() + " / " + f.width)
            saisie.close()
            tryVerify(function() { return !saisie.visible })

            // La vue suit la largeur de sa fenêtre.
            f.width = 600
            tryCompare(vue, "compact", true)
            verify(bouton().visible)
            f.width = 1000
            tryCompare(vue, "compact", false)

            // Les messages de l'agenda s'affichent dans sa fenêtre.
            f.annoncer("Essai d'annonce", true)
            compare(f.passager, "Essai d'annonce")
            verify(f.passagerErreur)

            // F5 dans la fenêtre à part : les agendas sont relus.
            var avant = noyau.synchronisations
            f.requestActivate()
            tryVerify(function() { return f.active }, 2000)
            keyClick(Qt.Key_F5)
            tryVerify(function() { return noyau.synchronisations === avant + 1 }, 2000)

            // Fermeture : la vue revient, et ses fenêtres avec elle.
            f.close()
            tryCompare(racine, "rendues", 1)
            compare(vue.Window.window, principale)
            compare(vue.parent, place)
            compare(bouton().text, "Fenêtre à part")
            ouvrirSaisie()
            compare(saisie.contentItem.Window.window, principale)
            verify(Math.abs(centreSaisie() - principale.width / 2) <= 2, centreSaisie() + " / " + principale.width)
        }
    }
}
