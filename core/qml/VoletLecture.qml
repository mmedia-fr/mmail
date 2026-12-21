// SPDX-License-Identifier: GPL-3.0-or-later
// Volet du message : barre d'actions, en-tête, invitation, pièces jointes, corps.
//
// Sorti de Main.qml en 0.5.16 (découpage) : les noms employés sans être
// déclarés ici (fenetre, boite, reglages, modeleMessages…) sont ceux de
// Main.qml, où « VoletLecture { id: colonneLecture } » l'instancie dans les volets.
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Window
import Qt.labs.settings
import fr.mmedia.mmail
import fr.mmedia.mmail.natif

// --- message ------------------------------------------------------
ColumnLayout {
    id: colonneLecture
    // Désignés hors de ce volet (Main.qml, fichiers voisins) : colonneLecture.<nom>.
    property alias sujetAffiche: sujetAffiche
    property alias auteurAffiche: auteurAffiche
    property alias cadreCorps: cadreCorps
    property alias vueCorps: vueCorps
    property alias animations: animationsLecture
    property alias mefLecture: mefLecture
    visible: !fenetre.compact || fenetre.vue === 2
    SplitView.fillWidth: true
    spacing: 0

    /// Retire la sélection du message sans bouger la lecture. Placé dans un
    /// ScrollView, le TextArea ramène la vue à son curseur dès que celui-ci
    /// change — deselect() suffit — : sous Android, chaque nouveau glissement
    /// remontait ainsi le message en haut (0.6.10, constaté par le mainteneur).
    function deselectionner() {
        if (vueCorps.selectionStart === vueCorps.selectionEnd)
            return
        var flick = cadreCorps.contentItem
        var x = flick.contentX
        var y = flick.contentY
        vueCorps.deselect()
        flick.contentX = x
        flick.contentY = y
    }

    /// Ligne « À : » ou « Cc : » de l'en-tête (0.6.21). Au-delà de
    /// `premiers` destinataires, la liste se replie sur les premiers et
    /// « et N autres », qui la déplie ; elle se replie au message suivant.
    component LigneDestinataires: RowLayout {
        id: ld
        property string etiquette
        property string liste
        property bool deplie: false
        readonly property int premiers: 3
        readonly property var noms: liste.length > 0 ? liste.split("; ") : []
        readonly property bool repliable: noms.length > premiers + 1
        onListeChanged: deplie = false
        visible: noms.length > 0
        Layout.fillWidth: true
        spacing: 4
        opacity: 0.8
        Label {
            text: ld.etiquette
            font.pointSize: fenetre.tailleBase
            Layout.alignment: Qt.AlignTop
        }
        EnTeteSelectionnable {
            Layout.fillWidth: true
            text: ld.repliable && !ld.deplie ? ld.noms.slice(0, ld.premiers).join("; ") : ld.liste
        }
        Label {
            visible: ld.repliable
            // Replié, il en reste au moins deux (cf. repliable).
            text: ld.deplie ? qsTr("replier") : qsTr("et %1 autres").arg(ld.noms.length - ld.premiers)
            color: fenetre.palette.link
            font.pointSize: fenetre.tailleBase
            font.underline: zoneDeplier.hovered
            Layout.alignment: Qt.AlignTop
            HoverHandler { id: zoneDeplier; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: ld.deplie = !ld.deplie }
        }
    }

    HoverHandler { onHoveredChanged: if (hovered) fenetre.colonneActive = "message" }

    // Le zoom du volet (Ctrl + molette, pincement) grossit le corps du message,
    // et lui seul : la barre d'actions, l'en-tête (objet, expéditeur,
    // destinataires, catégories), les bandeaux des pièces jointes, des images
    // et des invitations restent à la taille de l'apparence (demande du
    // mainteneur du 21/12 ; l'en-tête suivait le zoom depuis la 0.6.29 et, au
    // téléphone, prenait à lui seul la moitié de l'écran).
    ToolBar {
        Layout.fillWidth: true
        visible: fenetre.uidCourant > 0
        font.pointSize: fenetre.tailleBase
        leftPadding: 8
        rightPadding: 8
        // Les actions sur leur ligne, au-dessus de l'objet, comme dans
        // le volet de lecture d'Outlook : à côté, elles tronquaient
        // l'objet et l'expéditeur.
        ColumnLayout {
            width: parent.width
            spacing: 0
            // Barre compacte (choix du mainteneur, 10/11) : cf. BarreMessage.qml.
            BarreMessage {
                Layout.fillWidth: true
                Layout.topMargin: 4
                Layout.bottomMargin: 6
            }
            // L'objet, en titre dans la police des titres sous une
            // apparence de marque. L'objet et l'expéditeur se
            // sélectionnent et se copient (Ctrl+C, clic droit) ; trop
            // longs, ils passent à la ligne au lieu d'être coupés.
            EnTeteSelectionnable {
                id: sujetAffiche
                font.bold: true
                font.family: fenetre.marque ? fenetre.policeTitres : fenetre.font.family
                font.pointSize: fenetre.tailleBase * (fenetre.titresEtroits ? 1.4
                                                      : fenetre.marque ? 1.2 : 1)
                Layout.fillWidth: true
                Layout.topMargin: fenetre.marque ? 2 : 0
            }
            EnTeteSelectionnable {
                id: auteurAffiche
                opacity: 0.8
                Layout.fillWidth: true
            }
            // Destinataires et copie (0.6.21), comme dans la fenêtre du
            // message : ils arrivent avec le corps.
            LigneDestinataires {
                objectName: "destinatairesA"
                etiquette: qsTr("À :")
                liste: fenetre.uidCourant > 0 ? (fenetre.enteteCourant.a || "") : ""
            }
            LigneDestinataires {
                objectName: "destinatairesCc"
                etiquette: qsTr("Cc :")
                liste: fenetre.uidCourant > 0 ? (fenetre.enteteCourant.cc || "") : ""
            }
            Label {
                visible: fenetre.uidCourant > 0 && fenetre.importanceCourante !== 0
                text: fenetre.importanceCourante > 0 ? qsTr("Importance haute") : qsTr("Importance basse")
                color: fenetre.importanceCourante > 0 ? fenetre.couleurAlerte : "#1a4480"
                font.bold: true
                font.pointSize: fenetre.tailleBase
            }
            // Catégories du message (0.6.15), à leur nom : un clic cherche
            // les messages de la même catégorie.
            Flow {
                Layout.fillWidth: true
                Layout.topMargin: 3
                Layout.bottomMargin: 2
                spacing: 6
                visible: fenetre.uidCourant > 0 && fenetre.categoriesAffichees.length > 0
                Repeater {
                    model: fenetre.categoriesAffichees
                    PastilleCategorie {
                        required property var modelData
                        avecNom: true
                        nom: modelData.nom
                        couleur: modelData.couleur
                        taillePolice: fenetre.tailleBase * 0.85
                        onClique: fenetre.chercherCategorie(modelData.nom)
                    }
                }
            }
        }
    }

    // L'expéditeur demande une confirmation de lecture : on la propose,
    // sans l'envoyer d'office — comme Outlook.
    Pane {
        Layout.fillWidth: true
        visible: fenetre.uidCourant > 0 && !fenetre.sourceVisible && fenetre.confirmationDemandee.length > 0
        padding: 4
        background: Rectangle { color: "#fff8e1" }
        RowLayout {
            width: parent.width
            Label {
                text: qsTr("L'expéditeur demande une confirmation de lecture (à %1).").arg(fenetre.confirmationDemandee)
                color: "#1c1f24"
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            Button {
                text: qsTr("Envoyer")
                onClicked: {
                    boite.repondreConfirmation(fenetre.uidCourant, true)
                    fenetre.confirmationDemandee = ""
                    messageEtat.texte = qsTr("Confirmation de lecture envoyée.")
                }
            }
            Button {
                text: qsTr("Ignorer")
                onClicked: {
                    boite.repondreConfirmation(fenetre.uidCourant, false)
                    fenetre.confirmationDemandee = ""
                }
            }
        }
    }

    // Liste de diffusion ou lettre d'information : « Se désabonner… »
    // (0.6.30), après confirmation.
    BandeauDesabonnement {
        Layout.fillWidth: true
        entete: fenetre.uidCourant > 0 && !fenetre.sourceVisible ? fenetre.enteteCourant : ({})
        compte: boite.compteCourant > 0 ? boite.compteCourant
              : (fenetre.comptesConnus.length > 0 ? fenetre.comptesConnus[0].compte : 0)
    }

    // Invitation, réponse ou annulation portée par le message : le
    // bandeau d'Outlook, avec de quoi y donner suite. Le serveur
    // d'agenda (SOGo) envoie lui-même la réponse à l'organisateur.
    Pane {
        id: bandeauInvitation
        readonly property var inv: fenetre.invitation.invitation || ({})
        readonly property string methode: inv.methode || ""
        readonly property var organisateur: inv.organisateur || ({})
        readonly property var repondant: (inv.participants || [])[0] || ({})
        readonly property bool active: fenetre.invitation.planification !== false
        Layout.fillWidth: true
        visible: fenetre.uidCourant > 0 && !fenetre.sourceVisible && methode.length > 0
        font.pointSize: fenetre.tailleBase
        padding: 8
        background: Rectangle {
            color: Qt.tint(fenetre.palette.base, "#263a7bd5")
            border.color: "#3a7bd5"
            border.width: 1
            radius: 3
        }
        ColumnLayout {
            width: parent.width
            spacing: 3
            Label {
                Layout.fillWidth: true
                font.bold: true
                wrapMode: Text.Wrap
                text: bandeauInvitation.methode === "CANCEL" ? qsTr("Réunion annulée : %1").arg(bandeauInvitation.inv.titre || "")
                      : bandeauInvitation.methode === "REPLY"
                        ? qsTr("Réponse de %1 : %2 « %3 »").arg(bandeauInvitation.repondant.nom || bandeauInvitation.repondant.adresse || "")
                              .arg(fenetre.verbeReponse(bandeauInvitation.repondant.statut)).arg(bandeauInvitation.inv.titre || "")
                      : qsTr("Invitation : %1").arg(bandeauInvitation.inv.titre || "")
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: (bandeauInvitation.inv.quand || "") + (bandeauInvitation.inv.repete ? qsTr(" — se répète") : "")
                      + ((bandeauInvitation.inv.lieu || "").length > 0 ? " — " + bandeauInvitation.inv.lieu : "")
            }
            Label {
                Layout.fillWidth: true
                visible: bandeauInvitation.methode !== "REPLY" && (bandeauInvitation.organisateur.adresse || "").length > 0
                wrapMode: Text.Wrap
                opacity: 0.8
                text: qsTr("Organisateur : %1").arg(bandeauInvitation.organisateur.nom
                      ? bandeauInvitation.organisateur.nom + " <" + bandeauInvitation.organisateur.adresse + ">"
                      : bandeauInvitation.organisateur.adresse || "")
                      + ((bandeauInvitation.inv.participants || []).length > 0
                         ? qsTr(" — %1").arg(fenetre.accord(bandeauInvitation.inv.participants.length, qsTr("participant"), qsTr("participants"))) : "")
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.8
                text: fenetre.etatInvitation()
                visible: text.length > 0
            }
            Flow {
                Layout.fillWidth: true
                spacing: 6
                visible: bandeauInvitation.methode === "REQUEST" || (bandeauInvitation.methode === "CANCEL" && fenetre.invitation.dansAgenda)
                Repeater {
                    model: bandeauInvitation.methode === "REQUEST"
                           ? [["ACCEPTED", qsTr("Accepter")], ["TENTATIVE", qsTr("Provisoire")], ["DECLINED", qsTr("Refuser")]]
                           : [["RETIRER", qsTr("Retirer de l'agenda")]]
                    delegate: Button {
                        required property var modelData
                        text: modelData[1]
                        enabled: bandeauInvitation.active && fenetre.reponseInvitation.length === 0
                        highlighted: fenetre.invitation.maReponse === modelData[0]
                        onClicked: fenetre.donnerSuite(modelData[0])
                    }
                }
                BusyIndicator {
                    running: fenetre.reponseInvitation.length > 0
                    visible: running
                    height: 28
                    width: 28
                }
            }
        }
    }

    // Pièces jointes du message affiché, mises en valeur sous l'en-tête :
    // une ligne par pièce — type, nom, taille, « Ouvrir », « Enregistrer
    // sous… » (forme choisie par le mainteneur le 09/10 sur maquettes). Clic droit,
    // ou appui long : ouvrir avec un autre logiciel, joindre à un message.
    // Double-clic sur la ligne : comme « Ouvrir » (0.6.12, demande d'une
    // utilisatrice).
    Pane {
        objectName: "bandeauPieces"
        Layout.fillWidth: true
        visible: fenetre.uidCourant > 0 && !fenetre.sourceVisible && fenetre.pieces.length > 0
        font.pointSize: fenetre.tailleBase
        padding: fenetre.tactile ? 4 : 6
        background: Rectangle { color: fenetre.palette.window }
        ColumnLayout {
            width: parent.width
            spacing: 2
            // Vue tactile (demande du mainteneur du 21/12) : une seule ligne,
            // quel que soit le nombre de pièces — une ligne par pièce prenait
            // au téléphone la place du message. Le trombone et leur nombre,
            // puis une pastille par pièce (type, nom, taille) ; la rangée
            // défile au doigt, et un appui sur une pastille ouvre le menu de
            // la pièce : ouvrir, enregistrer, joindre à un message.
            RowLayout {
                objectName: "piecesEnLigne"
                visible: fenetre.tactile
                Layout.fillWidth: true
                spacing: 6
                Canvas {
                    Layout.preferredWidth: 10
                    Layout.preferredHeight: 16
                    Layout.alignment: Qt.AlignVCenter
                    property color encre: fenetre.palette.windowText
                    onEncreChanged: requestPaint()
                    onPaint: fenetre.dessinerTrombone(getContext("2d"), width, height, encre)
                }
                Label {
                    objectName: "nombrePieces"
                    text: String(fenetre.pieces.length)
                    font.bold: true
                    Layout.alignment: Qt.AlignVCenter
                    Accessible.name: qsTr("Pièces jointes (%1)").arg(fenetre.pieces.length)
                }
                ListView {
                    id: rangeePieces
                    objectName: "rangeePieces"
                    Layout.fillWidth: true
                    implicitHeight: 32
                    orientation: ListView.Horizontal
                    boundsBehavior: Flickable.StopAtBounds
                    spacing: 6
                    clip: true
                    model: fenetre.tactile ? fenetre.pieces : []
                    delegate: Rectangle {
                        id: pastillePiece
                        required property var modelData
                        readonly property var genre: fenetre.genrePiece(modelData.nom)
                        objectName: "pastillePiece"
                        height: rangeePieces.height
                        width: contenuPastille.implicitWidth + 12
                        radius: 4
                        color: appuiPastille.pressed ? fenetre.palette.midlight : "transparent"
                        border.width: 1
                        border.color: fenetre.palette.mid
                        Accessible.role: Accessible.Button
                        Accessible.name: modelData.nom
                        Row {
                            id: contenuPastille
                            anchors.centerIn: parent
                            spacing: 6
                            Rectangle {
                                width: 34
                                height: 18
                                radius: 3
                                anchors.verticalCenter: parent.verticalCenter
                                color: pastillePiece.genre.couleur
                                Label {
                                    anchors.centerIn: parent
                                    text: pastillePiece.genre.libelle
                                    color: "white"
                                    font.bold: true
                                    font.pointSize: fenetre.tailleBase * 0.6
                                }
                            }
                            Label {
                                text: pastillePiece.modelData.nom
                                elide: Text.ElideMiddle
                                width: Math.min(implicitWidth, 150)
                                anchors.verticalCenter: parent.verticalCenter
                            }
                            Label {
                                text: fenetre.tailleLisible(pastillePiece.modelData.taille)
                                opacity: 0.65
                                anchors.verticalCenter: parent.verticalCenter
                            }
                        }
                        TapHandler {
                            id: appuiPastille
                            onTapped: menuPiece.ouvrir(pastillePiece.modelData, pastillePiece)
                            onLongPressed: menuPiece.ouvrir(pastillePiece.modelData, pastillePiece)
                        }
                    }
                }
            }
            Label {
                visible: !fenetre.tactile
                text: qsTr("Pièces jointes (%1)").arg(fenetre.pieces.length)
                font.bold: true
            }
            Repeater {
                model: fenetre.tactile ? [] : fenetre.pieces
                delegate: RowLayout {
                    id: lignePiece
                    required property var modelData
                    readonly property var genre: fenetre.genrePiece(modelData.nom)
                    readonly property string logiciel: Qt.platform.os === "android" ? ""
                                                       : fenetre.logicielPour(modelData.nom)
                    Layout.fillWidth: true
                    spacing: 8
                    // Copier et glisser la pièce vers une rédaction (0.6.45) :
                    // un clic la choisit, Ctrl+C la copie ; tirée à la souris,
                    // elle part dès que le noyau l'a écrite sur le disque.
                    activeFocusOnTab: true
                    Keys.onPressed: function(ev) {
                        if (ev.matches(StandardKey.Copy)) {
                            fenetre.copierPiece(lignePiece.modelData)
                            ev.accepted = true
                        }
                    }
                    readonly property string adressePrete: fenetre.piecesPretes[fenetre.clePiece(modelData)] || ""
                    Drag.dragType: Drag.Automatic
                    Drag.supportedActions: Qt.CopyAction
                    Drag.mimeData: ({ "text/uri-list": lignePiece.adressePrete })
                    Drag.active: glisserPiece.active && lignePiece.adressePrete.length > 0
                    DragHandler {
                        id: glisserPiece
                        target: null
                        enabled: Qt.platform.os !== "android"
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                        onActiveChanged: if (active) fenetre.preparerGlisser(lignePiece.modelData)
                    }
                    // Au doigt, c'est l'appui long ci-dessous : le
                    // toucher ne doit pas passer pour un clic droit.
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                        onTapped: menuPiece.ouvrir(lignePiece.modelData, lignePiece)
                    }
                    TapHandler {
                        acceptedDevices: PointerDevice.TouchScreen
                        onLongPressed: menuPiece.ouvrir(lignePiece.modelData, lignePiece)
                    }
                    // Hors des boutons, qui ont déjà leur clic.
                    TapHandler {
                        acceptedButtons: Qt.LeftButton
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                        onTapped: lignePiece.forceActiveFocus()
                        onDoubleTapped: function(point) {
                            var cible = lignePiece.childAt(point.position.x, point.position.y)
                            if (cible !== boutonOuvrirPiece && cible !== boutonEnregistrerPiece
                                    && !lignePiece.modelData.risquee)
                                fenetre.ouvrirPiece(lignePiece.modelData)
                        }
                    }
                    // Étiquette du type, en couleur : PDF, XLSX, JPG…
                    Rectangle {
                        implicitWidth: 38
                        implicitHeight: 20
                        radius: 3
                        color: lignePiece.genre.couleur
                        Label {
                            anchors.centerIn: parent
                            text: lignePiece.genre.libelle
                            color: "white"
                            font.bold: true
                            font.pointSize: fenetre.tailleBase * 0.6
                        }
                    }
                    Label {
                        text: lignePiece.modelData.nom
                        elide: Text.ElideMiddle
                        Layout.fillWidth: true
                        // Choisie : Ctrl+C la copie.
                        color: lignePiece.activeFocus ? fenetre.palette.highlight : fenetre.palette.windowText
                        font.underline: lignePiece.activeFocus
                    }
                    Label {
                        text: fenetre.tailleLisible(lignePiece.modelData.taille)
                        opacity: 0.65
                    }
                    Button {
                        id: boutonOuvrirPiece
                        text: qsTr("Ouvrir")
                        flat: true
                        enabled: !lignePiece.modelData.risquee
                        onClicked: fenetre.ouvrirPiece(lignePiece.modelData)
                        ToolTip.visible: hovered
                        ToolTip.delay: 500
                        ToolTip.text: lignePiece.logiciel.length > 0
                                      ? qsTr("Avec %1, choisi pour les fichiers .%2 (ou double-clic sur la ligne ; clic droit : ouvrir avec…)")
                                        .arg(lanceur.nom(lignePiece.logiciel)).arg(fenetre.extensionDe(lignePiece.modelData.nom))
                                      : qsTr("Avec le logiciel du système (ou double-clic sur la ligne ; clic droit : ouvrir avec…)")
                    }
                    Button {
                        id: boutonEnregistrerPiece
                        // Sous Android aussi depuis la 0.7.5 : la fenêtre
                        // d'enregistrement y rend l'adresse d'un document
                        // (content://), que le lanceur fait remplir. C'est la
                        // seule façon d'en sortir un programme (un APK).
                        text: Qt.platform.os === "android" ? qsTr("Enregistrer") : qsTr("Enregistrer sous…")
                        flat: true
                        onClicked: fenetre.enregistrerPiece(lignePiece.modelData)
                        ToolTip.visible: hovered && lignePiece.modelData.risquee
                        ToolTip.text: qsTr("Peut lancer un programme ou un script : il s'enregistre, il ne s'ouvre pas depuis MMail.")
                    }
                }
            }
        }
    }

    // Images distantes : rien ne se télécharge sans le demander — une
    // image distante dit à l'expéditeur que le message a été ouvert.
    Pane {
        Layout.fillWidth: true
        visible: fenetre.uidCourant > 0 && !fenetre.sourceVisible && fenetre.corpsHtml
                 && fenetre.imagesBloquees > 0
        font.pointSize: fenetre.tailleBase
        padding: 4
        background: Rectangle { color: "#e8f0fb" }
        // Au téléphone, les boutons passent sous le texte.
        GridLayout {
            width: parent.width
            columns: fenetre.tactile ? 1 : 3
            columnSpacing: 6
            Label {
                text: fenetre.texteImagesBloquees(fenetre.imagesBloquees, fenetre.enteteCourant, fenetre.imagesTentees())
                color: "#1c1f24"
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            Button {
                text: fenetre.imagesTentees() ? qsTr("Réessayer") : qsTr("Télécharger les images")
                onClicked: fenetre.demanderImages()
            }
            // Expéditeur de confiance (0.6.24, demande d'un utilisateur) :
            // ses images se téléchargeront d'office. Absent quand le serveur a
            // noté un échec DMARC.
            Button {
                text: qsTr("Toujours pour cet expéditeur")
                visible: fenetre.confianceProposee(fenetre.enteteCourant)
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Les images de %1 se téléchargeront d'office. Pour revenir en arrière : Réglages › « Expéditeurs de confiance… ».")
                              .arg(fenetre.enteteCourant.expediteur || "")
                onClicked: {
                    fenetre.retenirExpediteurConfiance(fenetre.enteteCourant.expediteur, true)
                    fenetre.demanderImages()
                }
            }
        }
    }

    ScrollView {
        id: cadreCorps
        Layout.fillWidth: true
        Layout.fillHeight: true
        ScrollBar.vertical: Ascenseur {
            cadre: cadreCorps
            policy: size < 1 ? ScrollBar.AlwaysOn : ScrollBar.AsNeeded
        }
        // Réserve fixe : le texte se replie, sa hauteur dépend donc de la
        // largeur, et une réserve qui suivrait le débordement bouclerait.
        rightPadding: ScrollBar.vertical.width
        // La source n'est pas repliée : elle défile aussi en largeur.
        ScrollBar.horizontal: Ascenseur {
            cadre: cadreCorps
            policy: size < 1 ? ScrollBar.AlwaysOn : ScrollBar.AsNeeded
        }
        bottomPadding: fenetre.sourceVisible ? ScrollBar.horizontal.height : 0
        clip: true
        contentWidth: fenetre.sourceVisible ? -1 : availableWidth

        // Android : faire défiler le message retire la sélection, et
        // avec elle la barre d'Android (cf. fenetre.androidSansSelection).
        Connections {
            target: cadreCorps.contentItem
            ignoreUnknownSignals: true
            enabled: Qt.platform.os === "android"
            function onMovementStarted() { colonneLecture.deselectionner() }
        }

        TextArea {
            id: vueCorps
            readOnly: true
            selectByMouse: true
            // Un message HTML en texte riche ; tout le reste — source,
            // texte brut, attente — en texte simple, où une balise
            // reste une balise.
            textFormat: fenetre.corpsHtml && !fenetre.sourceVisible ? TextEdit.RichText : TextEdit.PlainText
            wrapMode: fenetre.sourceVisible ? TextEdit.NoWrap : TextEdit.Wrap
            // Un brouillon (ou un envoi différé) se lit dans la police et la
            // taille où la rédaction le reprendra, pour ce qu'il ne met pas
            // en forme : celles de l'envoi (0.6.43, cf. Main.policeRedaction).
            readonly property bool brouillon: fenetre.dossierDeReprise && !fenetre.sourceVisible && fenetre.uidCourant > 0
            font.pointSize: brouillon ? fenetre.tailleRedaction * fenetre.zoomDe("message") : fenetre.tailleMessage
            font.family: fenetre.sourceVisible ? fenetre.policeMono : brouillon ? fenetre.policeRedaction : fenetre.font.family
            // Un message HTML se lit sur fond blanc, quelle que soit
            // l'apparence : ses couleurs supposent ce fond.
            color: fenetre.corpsHtml && !fenetre.sourceVisible ? "#1f1f1f" : fenetre.palette.text
            background: Rectangle {
                color: fenetre.corpsHtml && !fenetre.sourceVisible ? "#ffffff" : fenetre.palette.base
            }
            // Les marges du style Fusion, plus celle d'« Affichage › Marges
            // du message » (0.6.23), sur le fond du message ; en haut et en
            // bas aussi depuis la 0.6.27. Une lettre d'information se lit à
            // la largeur pour laquelle elle a été composée, centrée.
            readonly property int retrait: fenetre.corpsHtml && !fenetre.sourceVisible
                ? fenetre.retraitConception(fenetre.largeurConception, width - 2 * padding - 4 - 2 * fenetre.margeMessage)
                : 0
            leftPadding: padding + 4 + fenetre.margeMessage + retrait
            rightPadding: padding + fenetre.margeMessage + retrait
            topPadding: padding + fenetre.margeMessage
            bottomPadding: padding + fenetre.margeMessage
            text: qsTr("Aucun message sélectionné.")

            onLinkActivated: function(lien) { fenetre.ouvrirLien(lien) }
            onLinkHovered: function(lien) { fenetre.lienSurvole = lien }

            // Une image plus large que la colonne y est ramenée, et
            // suit la colonne quand elle change de largeur.
            MiseEnForme {
                id: mefLecture
                document: vueCorps.textDocument
                // Liens lisibles sur la page blanche du message (0.6.32).
                couleurLien: fenetre.couleurLienPage
            }
            // Les GIF animés s'animent (0.6.18).
            ImagesAnimees {
                id: animationsLecture
                zone: vueCorps
                miseEnForme: mefLecture
            }
            // Un long message à tableau restait blanc après un défilement
            // aller-retour (0.6.20, cf. cpp/rendu_complet.h).
            RenduComplet { zone: vueCorps }
            onWidthChanged: minuterieImages.restart()
            onLeftPaddingChanged: minuterieImages.restart()
            Timer {
                id: minuterieImages
                interval: 120
                onTriggered: fenetre.bornerImages()
            }
            HoverHandler {
                cursorShape: vueCorps.hoveredLink.length > 0 ? Qt.PointingHandCursor : Qt.IBeamCursor
            }

            onSelectedTextChanged: if (selectedText.length > 0) fenetre.selectionChangee()
            // Un Ctrl+C explicite écrit par la même règle que la copie
            // automatique : sans cela, la règle y verrait un dépôt venu
            // d'ailleurs, et se protégerait contre MMail lui-même.
            Keys.onPressed: function(touche) {
                if (touche.matches(StandardKey.Copy) && selectedText.length > 0) {
                    fenetre.copierTexte(selectedText, fenetre.sourceVisible ? "source" : "message")
                    touche.accepted = true
                    // « Copier » de la barre d'Android passe par ici :
                    // la copie faite, la sélection et la barre s'en vont.
                    if (Qt.platform.os === "android")
                        colonneLecture.deselectionner()
                }
            }
            // Clic droit de la souris seulement : un TapHandler ne trie
            // les boutons que pour la souris, et le simple toucher d'un
            // doigt ouvrait ce menu (constaté le 13/10 sous Android).
            TapHandler {
                acceptedButtons: Qt.RightButton
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                onTapped: menuCorps.popup()
            }
            // Sous Android, l'appui long est à Android : il choisit le mot
            // et ouvre sa barre (Copier, Tout sélectionner). Le menu de
            // MMail, ouvert par-dessus, lui prenait le focus et le
            // rendait au texte, ce qui rouvrait la barre.
            onPressAndHold: if (fenetre.compact && Qt.platform.os !== "android") menuCorps.popup()

            WheelHandler {
                acceptedModifiers: Qt.ControlModifier
                onWheel: function(roue) {
                    fenetre.zoomer("message", roue.angleDelta.y > 0 ? 1.1 : 1 / 1.1)
                }
            }
            PinchHandler {
                target: null
                property real depart: 1
                onActiveChanged: if (active) depart = reglages.zoomMessage
                onActiveScaleChanged: if (active) fenetre.poserZoom("message", depart * activeScale)
            }
        }
    }
}
