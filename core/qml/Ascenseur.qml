// SPDX-License-Identifier: GPL-3.0-or-later
// Ascenseur de MMail : celui du style Fusion, avec une flèche à chaque bout
// (demande d'un utilisateur, 18/12/2026 : faire défiler une liste sans la
// molette ni tirer la poignée). Un appui sur une flèche avance d'une ligne
// dans une liste, de `pas` pixels ailleurs ; tenu, il se répète. Au doigt
// (vue tactile), pas de flèche : l'ascenseur reste celui d'avant.
//
// Deux emplois :
// - sur une liste ou une zone défilante (ListView, Flickable) :
//     ScrollBar.vertical: Ascenseur {}
// - sur un ScrollView, qui ne place que l'ascenseur de son style :
//     ScrollBar.vertical: Ascenseur { cadre: monScrollView }
import QtQuick
import QtQuick.Controls

ScrollBar {
    id: ascenseur

    /// Le ScrollView qui porte l'ascenseur, s'il y en a un.
    property Item cadre: null
    /// Flèches aux deux bouts : au bureau seulement.
    property bool fleches: !fenetre.tactile
    /// Distance d'un appui sur une flèche, en pixels du contenu, quand la
    /// vue n'est pas une liste.
    property real pas: 40
    /// Côté d'une flèche, et épaisseur de l'ascenseur qui en porte.
    readonly property int cote: 16
    /// Les flèches se montrent avec la poignée : quand il y a de quoi défiler.
    readonly property bool flechesVisibles: fleches && size < 1
                                            && (policy === ScrollBar.AlwaysOn || active)
    /// Place à laisser à l'ascenseur par une vue qu'il recouvrirait : son
    /// épaisseur quand il reste affiché, rien quand il s'efface au repos.
    readonly property real reserve: policy === ScrollBar.AlwaysOn && size < 1
                                    ? (vertical ? width : height) : 0
    /// La vue défilée : le contenu du ScrollView, sinon la vue qui porte
    /// l'ascenseur.
    readonly property Item vue: cadre ? cadre.contentItem : parent

    // Avec des flèches, l'ascenseur reste affiché dès qu'il y a de quoi
    // défiler : des flèches qui n'apparaîtraient qu'au survol ne se trouvent
    // pas.
    policy: fleches && size < 1 ? ScrollBar.AlwaysOn : ScrollBar.AsNeeded

    implicitWidth: fleches && vertical ? cote
                 : Math.max(implicitBackgroundWidth + leftInset + rightInset,
                            implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: fleches && horizontal ? cote
                  : Math.max(implicitBackgroundHeight + topInset + bottomInset,
                             implicitContentHeight + topPadding + bottomPadding)
    // La poignée court entre les deux flèches.
    topPadding: !fleches ? 2 : vertical ? cote + 1 : 4
    bottomPadding: !fleches ? 2 : vertical ? cote + 1 : 4
    leftPadding: !fleches ? 2 : vertical ? 4 : cote + 1
    rightPadding: !fleches ? 2 : vertical ? 4 : cote + 1
    // Une poignée d'au moins 24 pixels, qu'on puisse saisir.
    minimumSize: Math.min(1, (fleches ? 24 : (vertical ? width : height))
                             / Math.max(1, vertical ? availableHeight : availableWidth))

    background: Rectangle {
        visible: ascenseur.flechesVisibles
        color: ascenseur.palette.windowText
        opacity: 0.06
    }

    // Dans un ScrollView, l'ascenseur se place lui-même, comme celui du style,
    // et au-dessus du contenu : créé avant lui, il passerait dessous, et les
    // appuis iraient au contenu.
    Binding { target: ascenseur; property: "parent"; value: ascenseur.cadre; when: ascenseur.cadre !== null }
    Binding { target: ascenseur; property: "z"; value: 1; when: ascenseur.cadre !== null }
    Binding {
        target: ascenseur; property: "x"; when: ascenseur.cadre !== null
        value: !ascenseur.cadre ? 0
             : ascenseur.horizontal ? ascenseur.cadre.leftPadding
             : ascenseur.cadre.mirrored ? 0 : ascenseur.cadre.width - ascenseur.width
    }
    Binding {
        target: ascenseur; property: "y"; when: ascenseur.cadre !== null
        value: !ascenseur.cadre ? 0
             : ascenseur.vertical ? ascenseur.cadre.topPadding
             : ascenseur.cadre.height - ascenseur.height
    }
    Binding {
        target: ascenseur; property: "height"; when: ascenseur.cadre !== null && ascenseur.vertical
        value: ascenseur.cadre ? ascenseur.cadre.availableHeight : 0
    }
    Binding {
        target: ascenseur; property: "width"; when: ascenseur.cadre !== null && ascenseur.horizontal
        value: ascenseur.cadre ? ascenseur.cadre.availableWidth : 0
    }

    /// Distance d'un appui : dans une liste, la hauteur de la première ligne
    /// du haut de la vue (un intitulé de groupe n'en est pas une) ; ailleurs,
    /// `pas`.
    function pasCourant() {
        var v = vue
        if (vertical && v && typeof v.itemAt === "function") {
            // Près du bord gauche, puis au milieu : une ligne peut être
            // plus étroite que la vue, ou commencer en retrait.
            for (var y = v.contentY + 1; y < v.contentY + v.height; y += 8) {
                var ligne = v.itemAt(v.contentX + 4, y) || v.itemAt(v.contentX + v.width / 2, y)
                if (ligne && ligne.height > 8)
                    return ligne.height
            }
        }
        return pas
    }
    /// Avance d'un pas : `sens` vaut -1 vers le début, 1 vers la fin.
    function avancer(sens) {
        var longueur = vertical ? height : width
        if (size >= 1 || size <= 0 || longueur <= 0)
            return
        var cible = position + sens * pasCourant() * size / longueur
        position = Math.max(0, Math.min(1 - size, cible))
    }

    component Fleche: Rectangle {
        id: bouton
        /// -1 : vers le début (haut, gauche) ; 1 : vers la fin (bas, droite).
        property int sens: -1
        /// Au bout de la course, la flèche n'a plus rien à faire défiler.
        readonly property bool utile: sens < 0 ? ascenseur.position > 0.0001
                                               : ascenseur.position + ascenseur.size < 0.9999
        width: ascenseur.vertical ? ascenseur.width : ascenseur.cote
        height: ascenseur.vertical ? ascenseur.cote : ascenseur.height
        visible: ascenseur.flechesVisibles
        color: ascenseur.palette.windowText
               ? Qt.rgba(ascenseur.palette.windowText.r, ascenseur.palette.windowText.g,
                         ascenseur.palette.windowText.b,
                         !utile ? 0 : zone.pressed ? 0.30 : survol.hovered ? 0.16 : 0)
               : "transparent"
        Accessible.role: Accessible.Button
        Accessible.name: ascenseur.vertical
                         ? (sens < 0 ? qsTr("Faire défiler vers le haut") : qsTr("Faire défiler vers le bas"))
                         : (sens < 0 ? qsTr("Faire défiler vers la gauche") : qsTr("Faire défiler vers la droite"))
        Accessible.onPressAction: ascenseur.avancer(sens)

        Canvas {
            id: dessin
            anchors.centerIn: parent
            width: 8
            height: 8
            opacity: bouton.utile ? 0.75 : 0.25
            property color encre: ascenseur.palette.windowText
            property bool debout: ascenseur.vertical
            onEncreChanged: requestPaint()
            onDeboutChanged: requestPaint()
            onPaint: {
                var c = getContext("2d")
                c.reset()
                c.fillStyle = encre
                c.beginPath()
                // Un triangle de 8 sur 5, la pointe dans le sens du défilement.
                if (debout) {
                    var haut = bouton.sens < 0
                    c.moveTo(0, haut ? 6.5 : 1.5)
                    c.lineTo(8, haut ? 6.5 : 1.5)
                    c.lineTo(4, haut ? 1.5 : 6.5)
                } else {
                    var gauche = bouton.sens < 0
                    c.moveTo(gauche ? 6.5 : 1.5, 0)
                    c.lineTo(gauche ? 6.5 : 1.5, 8)
                    c.lineTo(gauche ? 1.5 : 6.5, 4)
                }
                c.closePath()
                c.fill()
            }
        }
        // Le survol passe par un gestionnaire, qui ne le prend pas à
        // l'ascenseur : celui-ci reste « actif » sous le pointeur.
        HoverHandler { id: survol }
        MouseArea {
            id: zone
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton
            preventStealing: true
            onPressed: {
                ascenseur.avancer(bouton.sens)
                repetition.interval = 350
                repetition.restart()
            }
            onReleased: repetition.stop()
            onCanceled: repetition.stop()
            // Tenu : après un temps, un pas toutes les 50 ms.
            Timer {
                id: repetition
                repeat: true
                onTriggered: {
                    interval = 50
                    if (zone.pressed && zone.containsMouse)
                        ascenseur.avancer(bouton.sens)
                }
            }
        }
    }
    Fleche {
        objectName: "flecheDebut"
        sens: -1
        x: 0
        y: 0
    }
    Fleche {
        objectName: "flecheFin"
        sens: 1
        x: ascenseur.vertical ? 0 : ascenseur.width - width
        y: ascenseur.vertical ? ascenseur.height - height : 0
    }
}
