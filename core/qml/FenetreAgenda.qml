// SPDX-License-Identifier: GPL-3.0-or-later
// L'agenda dans sa propre fenêtre (demande d'une utilisatrice, 18/12) : le
// courrier dans la fenêtre principale, l'agenda à côté — l'autre moitié de
// l'écran, ou un second écran.
//
// C'est la vue de la fenêtre principale qui vient ici, et non une seconde :
// une seule vue, donc une seule réaction à chaque signal du noyau (une visio
// prête ne s'ouvre qu'une fois), et le jour, la vue et les fenêtres d'un
// événement en cours restent tels quels. La fermeture la rend à la fenêtre
// principale (`rendue`), qui la remet à sa place.
//
// Pas de nom pris à Main.qml : celle-ci l'instancie (« composantFenetreAgenda »)
// en lui donnant la vue, le noyau, la police et la palette.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Window

// ApplicationWindow et non Window : c'est elle qui transmet police et
// palette aux éléments flottants (menus, fenêtres d'un événement).
ApplicationWindow {
    id: fenetreAgenda
    width: Math.min(1000, Screen.desktopAvailableWidth - 40)
    height: Math.min(760, Screen.desktopAvailableHeight - 60)
    minimumWidth: 480
    minimumHeight: 360
    // Fenêtre indépendante, qui peut passer derrière la principale.
    transientParent: null
    visible: true
    color: palette.window
    title: qsTr("Agenda — MMail")

    // La vue Agenda de la fenêtre principale, et le noyau.
    property Item vue: null
    property var boite: null
    // Même seuil que la fenêtre principale.
    readonly property bool compact: width < 760
    // Message passager de l'agenda, comme dans la barre de la fenêtre
    // principale.
    property string passager: ""
    property bool passagerErreur: false

    // Fermeture : la vue est à rendre.
    signal rendue()
    // Ctrl+1 : retour au courrier.
    signal courrierDemande()

    function annoncer(texte, erreur) {
        if (!texte || texte.length === 0)
            return
        passager = texte
        passagerErreur = erreur
        minuteurPassager.interval = erreur ? 12000 : 6000
        minuteurPassager.restart()
    }

    Item {
        id: place
        anchors.fill: parent
    }

    onVueChanged: if (vue) vue.parent = place

    footer: Rectangle {
        visible: fenetreAgenda.passager.length > 0
        implicitHeight: visible ? textePassager.implicitHeight + 12 : 0
        color: fenetreAgenda.passagerErreur ? "#fbe9e7" : fenetreAgenda.palette.alternateBase
        Label {
            id: textePassager
            objectName: "passagerAgenda"
            anchors.fill: parent
            anchors.margins: 6
            text: fenetreAgenda.passager
            wrapMode: Text.Wrap
            color: fenetreAgenda.passagerErreur ? "#b71c1c" : fenetreAgenda.palette.windowText
        }
        MouseArea {
            anchors.fill: parent
            onClicked: fenetreAgenda.passager = ""
        }
    }

    Timer {
        id: minuteurPassager
        onTriggered: fenetreAgenda.passager = ""
    }

    // Les raccourcis de l'agenda de la fenêtre principale, qui n'agissent
    // que dans celle-ci.
    Shortcut {
        sequence: "F5"
        onActivated: if (fenetreAgenda.boite) fenetreAgenda.boite.synchroniserAgendas(true)
    }
    Shortcut {
        sequences: [StandardKey.New]
        onActivated: {
            var v = fenetreAgenda.vue
            if (v && v.agendasModifiables().length > 0)
                v.nouvelEvenement(v.iso(v.jour), -1, false)
        }
    }
    Shortcut {
        sequence: "Ctrl+1"
        onActivated: fenetreAgenda.courrierDemande()
    }

    onClosing: fenetreAgenda.rendue()
}
