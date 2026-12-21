// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves de l'ascenseur à flèches (Ascenseur.qml, 18/12/2026) : une flèche
// à chaque bout au bureau, un appui avance d'une ligne de la liste, un appui
// tenu se répète, la flèche du bout atteint ne fait rien ; pas de flèche au
// doigt ni quand tout tient dans la vue ; un seul ascenseur dans un
// ScrollView, placé à son bord ; la place réservée suit ce qui s'affiche.
import QtQuick
import QtQuick.Controls
import QtTest
import "../qml" as Interface

Item {
    id: racine
    width: 640
    height: 300

    FenetreEssai { id: fenetre }

    // Une liste dans un ScrollView, comme les colonnes de la fenêtre.
    ScrollView {
        id: cadre
        x: 0
        width: 200
        height: 200
        clip: true
        ScrollBar.vertical: Interface.Ascenseur { id: barreCadre; cadre: cadre }
        ListView {
            id: liste
            model: 100
            boundsBehavior: Flickable.StopAtBounds
            delegate: Text { text: "ligne " + index; height: 20 }
        }
    }
    // Une liste qui porte elle-même son ascenseur, comme celles des dialogues.
    ListView {
        id: listeSeule
        x: 220
        width: 200
        height: 200
        clip: true
        model: 50
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: Interface.Ascenseur { id: barreSeule }
        delegate: Text { text: "ligne " + index; height: 25 }
    }
    // Une liste courte : rien à faire défiler.
    ListView {
        id: listeCourte
        x: 440
        width: 180
        height: 200
        model: 3
        ScrollBar.vertical: Interface.Ascenseur { id: barreCourte }
        delegate: Text { text: "ligne " + index; height: 20 }
    }
    // Un texte large : l'ascenseur couché.
    Flickable {
        id: large
        x: 0
        y: 220
        width: 200
        height: 60
        contentWidth: 1000
        contentHeight: 40
        clip: true
        ScrollBar.horizontal: Interface.Ascenseur { id: barreCouchee }
        Rectangle { width: 1000; height: 40; color: "#eeeeee" }
    }

    TestCase {
        name: "Ascenseur"
        when: windowShown

        function fleche(barre, nom) {
            for (var i = 0; i < barre.children.length; ++i)
                if (barre.children[i].objectName === nom)
                    return barre.children[i]
            return null
        }
        function init() {
            fenetre.tactile = false
            liste.contentY = 0
            listeSeule.contentY = 0
            large.contentX = 0
            wait(0)
        }

        // Le ScrollView ne garde que l'ascenseur qu'on lui donne, à son bord
        // droit et sur toute sa hauteur.
        function test_un_seul_ascenseur_dans_le_cadre() {
            var debout = 0
            for (var i = 0; i < cadre.children.length; ++i) {
                var e = cadre.children[i]
                if (e.hasOwnProperty("policy") && e.orientation === Qt.Vertical)
                    debout++
            }
            compare(debout, 1)
            compare(barreCadre.parent, cadre)
            compare(barreCadre.width, 16)
            compare(barreCadre.x, cadre.width - 16)
            compare(barreCadre.height, cadre.availableHeight)
            compare(barreCadre.policy, ScrollBar.AlwaysOn)
            compare(barreCadre.reserve, 16)
        }
        function test_fleches_visibles_au_bureau() {
            var haut = fleche(barreCadre, "flecheDebut")
            var bas = fleche(barreCadre, "flecheFin")
            verify(haut && bas)
            verify(haut.visible)
            verify(bas.visible)
            compare(haut.y, 0)
            compare(bas.y, barreCadre.height - 16)
            // La poignée court entre les deux flèches.
            verify(barreCadre.contentItem.y >= 16)
            liste.contentY = liste.contentHeight - liste.height
            verify(barreCadre.contentItem.y + barreCadre.contentItem.height <= barreCadre.height - 16)
        }
        // Un appui : une ligne. En haut, la flèche du haut ne fait rien.
        function test_un_appui_une_ligne() {
            var haut = fleche(barreCadre, "flecheDebut")
            var bas = fleche(barreCadre, "flecheFin")
            verify(!haut.utile)
            mouseClick(haut)
            compare(liste.contentY, 0)
            mouseClick(bas)
            fuzzyCompare(liste.contentY, 20, 0.5)
            verify(haut.utile)
            mouseClick(bas)
            fuzzyCompare(liste.contentY, 40, 0.5)
            mouseClick(haut)
            fuzzyCompare(liste.contentY, 20, 0.5)
            mouseClick(haut)
            mouseClick(haut)
            compare(liste.contentY, 0)
        }
        // En bas, la flèche du bas s'arrête au bout.
        function test_arret_au_bout() {
            var bas = fleche(barreCadre, "flecheFin")
            var fin = liste.contentHeight - liste.height
            liste.contentY = fin - 5
            mouseClick(bas)
            fuzzyCompare(liste.contentY, fin, 0.5)
            verify(!bas.utile)
            mouseClick(bas)
            fuzzyCompare(liste.contentY, fin, 0.5)
        }
        // Tenu, l'appui se répète.
        function test_appui_tenu() {
            var bas = fleche(barreCadre, "flecheFin")
            mousePress(bas)
            fuzzyCompare(liste.contentY, 20, 0.5)
            tryVerify(function() { return liste.contentY >= 100 }, 3000)
            mouseRelease(bas)
            var arret = liste.contentY
            wait(200)
            compare(liste.contentY, arret)
        }
        // La liste qui porte son ascenseur : mêmes flèches, sa hauteur de ligne.
        function test_liste_sans_cadre() {
            compare(barreSeule.width, 16)
            compare(barreSeule.reserve, 16)
            var bas = fleche(barreSeule, "flecheFin")
            verify(bas.visible)
            mouseClick(bas)
            fuzzyCompare(listeSeule.contentY, 25, 0.5)
        }
        // Rien à faire défiler : ni flèche ni place réservée.
        function test_liste_courte() {
            verify(!fleche(barreCourte, "flecheDebut").visible)
            verify(!fleche(barreCourte, "flecheFin").visible)
            compare(barreCourte.reserve, 0)
        }
        // Couché : flèches à gauche et à droite, un pas de 40 pixels.
        function test_ascenseur_couche() {
            compare(barreCouchee.height, 16)
            var gauche = fleche(barreCouchee, "flecheDebut")
            var droite = fleche(barreCouchee, "flecheFin")
            verify(gauche.visible && droite.visible)
            compare(gauche.x, 0)
            compare(droite.x, barreCouchee.width - 16)
            mouseClick(droite)
            fuzzyCompare(large.contentX, 40, 0.5)
            mouseClick(gauche)
            fuzzyCompare(large.contentX, 0, 0.5)
        }
        // Au doigt : l'ascenseur d'avant, sans flèche, qui s'efface au repos.
        function test_sans_fleche_au_doigt() {
            fenetre.tactile = true
            verify(!fleche(barreCadre, "flecheDebut").visible)
            verify(!fleche(barreCadre, "flecheFin").visible)
            compare(barreCadre.width, 10)
            compare(barreCadre.policy, ScrollBar.AsNeeded)
            compare(barreCadre.reserve, 0)
            compare(barreCadre.x, cadre.width - 10)
        }
    }
}
