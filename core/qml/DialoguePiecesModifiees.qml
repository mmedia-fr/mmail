// SPDX-License-Identifier: GPL-3.0-or-later
// Fichiers modifiés ou enregistrés dans le dossier de travail des pièces
// jointes (0.7.10).
//
// Une pièce jointe s'ouvre depuis une copie que MMail efface à son démarrage.
// La copie est en lecture seule et son dossier refuse les nouveaux fichiers ;
// si un fichier y a malgré tout été modifié ou ajouté, le démarrage le garde et
// ce dialogue demande où l'enregistrer. Rien ne part dans un dossier choisi à
// la place de l'utilisateur.
//
// Les noms employés sans être déclarés ici (fenetre, boite, impression,
// reglagesPieces, messageEtat) sont ceux de Main.qml, où
// « DialoguePiecesModifiees { id: dlgPiecesModifiees } » l'instancie.
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts

Dialog {
    id: dlgPiecesModifiees
    title: qsTr("Pièces jointes modifiées")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(640, fenetre.width - 24)

    /// `{chemin, nom, taille, modifie}` de chaque fichier gardé.
    property var fichiers: []
    property string erreur: ""

    /// Relit les fichiers gardés ; ferme le dialogue quand il n'y en a plus.
    /// Rend leur nombre.
    function relire() {
        var liste = []
        try { liste = JSON.parse(boite.piecesModifiees()) } catch (e) { liste = [] }
        fichiers = liste
        if (liste.length === 0 && visible)
            close()
        return liste.length
    }

    function enregistrer(f) {
        erreur = ""
        choix.fichier = f
        var dernier = reglagesPieces.dernierDossier
        var dossier = dernier.length > 0 && boite.dossierExiste(dernier) ? dernier : impression.dossierDocuments().toString()
        choix.currentFolder = dossier
        choix.selectedFile = dossier + "/" + encodeURIComponent(f.nom)
        choix.open()
    }

    ColumnLayout {
        width: dlgPiecesModifiees.availableWidth
        spacing: 10
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: dlgPiecesModifiees.fichiers.length > 1
                  ? qsTr("Ces fichiers ont été modifiés ou enregistrés dans le dossier où MMail ouvre les pièces jointes, qu'il vide à chaque démarrage. Enregistrez-les dans un dossier de votre choix pour les garder : MMail les propose à chaque démarrage tant qu'ils sont là.")
                  : qsTr("Ce fichier a été modifié ou enregistré dans le dossier où MMail ouvre les pièces jointes, qu'il vide à chaque démarrage. Enregistrez-le dans un dossier de votre choix pour le garder : MMail le propose à chaque démarrage tant qu'il est là.")
        }
        Repeater {
            model: dlgPiecesModifiees.fichiers
            delegate: RowLayout {
                required property var modelData
                Layout.fillWidth: true
                spacing: 8
                Label {
                    Layout.fillWidth: true
                    elide: Text.ElideMiddle
                    text: qsTr("%1 — modifié le %2").arg(modelData.nom).arg(fenetre.dateLongue(modelData.modifie * 1000))
                }
                Button {
                    text: qsTr("Enregistrer sous…")
                    onClicked: dlgPiecesModifiees.enregistrer(modelData)
                }
                Button {
                    text: qsTr("Supprimer")
                    onClicked: {
                        dlgPiecesModifiees.erreur = ""
                        confirmation.fichier = modelData
                        confirmation.open()
                    }
                }
            }
        }
        Label {
            Layout.fillWidth: true
            visible: dlgPiecesModifiees.erreur.length > 0
            wrapMode: Text.Wrap
            font.bold: true
            text: dlgPiecesModifiees.erreur
        }
    }

    footer: DialogButtonBox {
        Button {
            text: qsTr("Plus tard")
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
    }

    FileDialog {
        id: choix
        property var fichier: null
        title: qsTr("Enregistrer le fichier modifié")
        fileMode: FileDialog.SaveFile
        onAccepted: {
            var url = selectedFile.toString()
            var motif = boite.sortirPieceModifiee(fichier.chemin, url)
            if (motif.length > 0) {
                dlgPiecesModifiees.erreur = qsTr("« %1 » n'a pas été enregistré : %2").arg(fichier.nom).arg(motif)
                return
            }
            reglagesPieces.dernierDossier = url.substring(0, url.lastIndexOf("/"))
            messageEtat.texte = qsTr("« %1 » enregistré.").arg(decodeURIComponent(url.substring(url.lastIndexOf("/") + 1)))
            dlgPiecesModifiees.relire()
        }
    }

    Dialog {
        id: confirmation
        property var fichier: null
        title: qsTr("Supprimer le fichier modifié")
        modal: true
        anchors.centerIn: Overlay.overlay
        width: Math.min(480, fenetre.width - 48)
        standardButtons: Dialog.Yes | Dialog.No
        Label {
            width: confirmation.availableWidth
            wrapMode: Text.Wrap
            text: confirmation.fichier
                  ? qsTr("Supprimer définitivement « %1 » ? Ce qui y a été modifié sera perdu.").arg(confirmation.fichier.nom)
                  : ""
        }
        onAccepted: {
            var motif = boite.abandonnerPieceModifiee(fichier.chemin)
            if (motif.length > 0)
                dlgPiecesModifiees.erreur = qsTr("« %1 » n'a pas été supprimé : %2").arg(fichier.nom).arg(motif)
            dlgPiecesModifiees.relire()
        }
    }
}
