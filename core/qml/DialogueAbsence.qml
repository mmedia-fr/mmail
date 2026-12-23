// SPDX-License-Identifier: GPL-3.0-or-later
// Dialogue « Réponse automatique d'absence » d'un compte. C'est le serveur qui
// répond, MMail ouvert ou fermé : Exchange pour un compte Microsoft 365 — le
// réglage est celui qu'Outlook montre aussi (cf. core/src/microsoft/absence.rs)
// —, un script Sieve pour une boîte Mailcow (cf. core/src/absence_sieve.rs).
//
// Lire et enregistrer passent par le fil du compte ; la suite revient par le
// signal `absenceRecue`. L'autorisation de Microsoft se demande ici, la
// première fois, comme pour les agendas.
//
// Les noms employés sans être déclarés ici (fenetre, boite) sont ceux de
// Main.qml, où « DialogueAbsence { id: dlgAbsence } » l'instancie.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Dialog {
    id: dlgAbsence
    title: qsTr("Réponse automatique d'absence")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(620, fenetre.width - 16)
    height: Math.min(640, fenetre.height - 24)
    padding: 10

    // Comptes du profil dont l'absence se règle ici — tous, sauf Google —, et
    // celui dont on voit le réglage.
    property var comptes: []
    property int compte: 0
    readonly property bool microsoft: comptes.some(function(c) { return c.id === compte && c.auth === "microsoft" })
    // Réglage lu sur la boîte (cf. Boite.poserAbsence) ; nul tant qu'il n'est
    // pas arrivé : rien ne se règle à l'aveugle.
    property var lu: null
    property bool attente: false
    property bool aAutoriser: false
    property string message: ""
    property bool erreur: false
    // Délai au-delà duquel une réponse n'est plus attendue.
    property int delai: 60000

    function ouvrir(voulu) {
        comptes = fenetre.listeComptes().filter(function(c) { return c.auth === "microsoft" || !c.auth })
        var rang = 0
        for (var i = 0; i < comptes.length; ++i)
            if (comptes[i].id === voulu)
                rang = i
        choixCompte.currentIndex = comptes.length > 0 ? rang : -1
        open()
        charger(comptes.length > 0 ? comptes[rang].id : 0)
    }
    function dire(texte, enErreur) {
        message = texte
        erreur = enErreur
    }
    function charger(id) {
        compte = id
        lu = null
        aAutoriser = false
        dire("", false)
        attente = false
        if (id > 0)
            demander(boite.lireAbsence(id), qsTr("Lecture du réglage de la boîte…"))
    }
    function demander(partie, texte) {
        attente = partie
        if (partie)
            minuteur.restart()
        dire(partie ? texte : qsTr("Impossible : %1").arg(boite.erreur), !partie)
    }

    function recevoir(json, texte, autoriser, ecrite) {
        attente = false
        minuteur.stop()
        if (json.length === 0) {
            aAutoriser = autoriser
            if (autoriser)
                dire(Qt.platform.os === "android"
                     ? qsTr("Autorisez d'abord ce réglage depuis MMail sur un ordinateur : il servira ensuite ici aussi.")
                     : qsTr("Microsoft doit d'abord vous autoriser à régler votre réponse automatique depuis MMail."), false)
            else
                dire(ecrite ? qsTr("Réglage non enregistré : %1").arg(texte)
                            : qsTr("Réglage illisible : %1").arg(texte), true)
            // Le motif de Microsoft, pour qui dépanne.
            if (texte.length > 0)
                console.log("absence : " + texte)
            return
        }
        aAutoriser = false
        montrer(JSON.parse(json))
        if (!ecrite)
            dire("", false)
        else if (!lu.active)
            dire(qsTr("Enregistré : la réponse automatique est arrêtée."), false)
        else if (lu.programmee)
            dire(qsTr("Enregistré : votre boîte répondra du %1 au %2.").arg(moment(lu.debut)).arg(moment(lu.fin)), false)
        else
            dire(qsTr("Enregistré : votre boîte répond dès maintenant, jusqu'à ce que vous l'arrêtiez."), false)
    }
    function montrer(a) {
        lu = a
        caseActive.checked = a.active
        casePeriode.checked = a.programmee || !a.active
        // Une période passée, ou jamais réglée, n'a rien à proposer : de
        // l'heure qui vient au lendemain.
        var debut = a.debut, fin = a.fin
        if (!(fin > Date.now()) || !(debut > 0)) {
            var d = new Date()
            debut = new Date(d.getFullYear(), d.getMonth(), d.getDate(), d.getHours() + 1).getTime()
            fin = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, d.getHours() + 1).getTime()
        }
        poserMoment(champDebutJour, champDebutHeure, debut)
        poserMoment(champFinJour, champFinHeure, fin)
        champInterne.text = a.interne
        champExterne.text = a.externe
        champAlias.text = a.alias || ""
        caseExterne.checked = a.audience !== "none"
        choixAudience.currentIndex = a.audience === "contactsOnly" ? 1 : 0
        caseMeme.checked = a.externe === a.interne || a.externe.length === 0
    }
    function poserMoment(jour, heure, ms) {
        var d = new Date(ms)
        jour.text = jour.texteDe(d)
        heure.text = heure.deuxChiffres(d.getHours()) + ":" + heure.deuxChiffres(d.getMinutes())
    }
    /// Jour et heure des champs, en millisecondes ; 0 s'ils ne se lisent pas.
    function lireMoment(jour, heure) {
        var j = jour.lire(jour.text), h = heure.lire(heure.text)
        if (j.length === 0 || h.length === 0)
            return 0
        return new Date(Number(j.substr(6, 4)), Number(j.substr(3, 2)) - 1, Number(j.substr(0, 2)),
                        Number(h.substr(0, 2)), Number(h.substr(3, 2))).getTime()
    }
    function moment(ms) {
        var d = new Date(ms)
        return champDebutJour.texteDe(d) + " " + champDebutHeure.deuxChiffres(d.getHours()) + ":"
                + champDebutHeure.deuxChiffres(d.getMinutes())
    }

    function enregistrer() {
        if (!lu || attente)
            return
        var r = { active: caseActive.checked, programmee: casePeriode.checked, debut: 0, fin: 0,
                  audience: !caseExterne.checked ? "none" : choixAudience.currentIndex === 1 ? "contactsOnly" : "all" }
        var interne = champInterne.text.trim()
        var externe = caseMeme.checked ? interne : champExterne.text.trim()
        if (r.active) {
            if (r.programmee) {
                r.debut = lireMoment(champDebutJour, champDebutHeure)
                r.fin = lireMoment(champFinJour, champFinHeure)
                if (r.debut === 0 || r.fin === 0)
                    return dire(qsTr("Une date ou une heure ne se lit pas."), true)
                if (r.fin <= r.debut)
                    return dire(qsTr("La fin doit suivre le début."), true)
                if (r.fin <= Date.now())
                    return dire(qsTr("Cette période est déjà passée."), true)
            }
            if (interne.length === 0)
                return dire(qsTr("Écrivez le message à envoyer."), true)
            if (caseExterne.checked && externe.length === 0)
                return dire(qsTr("Écrivez le message pour les personnes extérieures."), true)
        }
        // Un texte non touché n'est pas renvoyé : sa mise en forme, faite dans
        // Outlook, reste.
        if (interne !== lu.interne)
            r.interne = interne
        if (caseExterne.checked && externe !== lu.externe)
            r.externe = externe
        if (!microsoft)
            r.alias = champAlias.text.trim()
        demander(boite.poserAbsence(compte, JSON.stringify(r)), qsTr("Enregistrement…"))
    }

    // L'autorisation se donne dans le navigateur ; au retour, le réglage est
    // lu de lui-même.
    function autoriser() {
        var url = boite.autoriserAbsence(compte)
        if (url.length === 0) {
            dire(qsTr("Autorisation impossible : %1").arg(boite.erreur), true)
            return
        }
        Qt.openUrlExternally(url)
        dire(qsTr("Autorisation dans votre navigateur : MMail attend son retour…"), false)
    }

    Connections {
        target: boite
        function onAbsenceRecue(compte, json, message, aAutoriser, ecrite) {
            // Une réponse pour un compte qu'on ne regarde plus ne dit rien ici.
            if (dlgAbsence.visible && compte === dlgAbsence.compte)
                dlgAbsence.recevoir(json, message, aAutoriser, ecrite)
        }
    }
    Timer {
        id: minuteur
        interval: dlgAbsence.delai
        onTriggered: {
            dlgAbsence.attente = false
            dlgAbsence.dire(qsTr("Le compte ne répond pas : vérifiez qu'il est connecté, puis réessayez."), true)
        }
    }

    // Petit calendrier des deux dates.
    Popup {
        id: popupCalendrier
        property var cible: null
        property date mois: new Date()
        padding: 8
        focus: true
        function ouvrirPour(champ) {
            cible = champ
            var ms = dlgAbsence.lireMoment(champ, champDebutHeure)
            mois = ms > 0 ? new Date(ms) : new Date()
            var point = champ.mapToItem(dlgAbsence.contentItem, 0, champ.height)
            x = Math.max(0, Math.min(dlgAbsence.availableWidth - 260, point.x))
            y = Math.max(0, Math.min(dlgAbsence.availableHeight - 260, point.y))
            open()
        }
        contentItem: ColumnLayout {
            RowLayout {
                Layout.fillWidth: true
                ToolButton {
                    text: "‹"
                    Accessible.name: qsTr("Mois précédent")
                    onClicked: popupCalendrier.mois = new Date(popupCalendrier.mois.getFullYear(), popupCalendrier.mois.getMonth() - 1, 1)
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    font.bold: true
                    text: Qt.locale("fr_FR").standaloneMonthName(popupCalendrier.mois.getMonth(), Locale.LongFormat)
                          + " " + popupCalendrier.mois.getFullYear()
                }
                ToolButton {
                    text: "›"
                    Accessible.name: qsTr("Mois suivant")
                    onClicked: popupCalendrier.mois = new Date(popupCalendrier.mois.getFullYear(), popupCalendrier.mois.getMonth() + 1, 1)
                }
            }
            MonthGrid {
                id: grille
                Layout.preferredWidth: 240
                month: popupCalendrier.mois.getMonth()
                year: popupCalendrier.mois.getFullYear()
                locale: Qt.locale("fr_FR")
                delegate: Label {
                    required property var model
                    text: model.day
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    opacity: model.month === grille.month ? 1 : 0.4
                    font.bold: model.today
                    MouseArea {
                        anchors.fill: parent
                        onClicked: {
                            var m = parent.model
                            popupCalendrier.cible.text = popupCalendrier.cible.texteDe(new Date(m.year, m.month, m.day))
                            popupCalendrier.close()
                        }
                    }
                }
            }
        }
    }

    component ZoneTexte: TextArea {
        id: zone
        Layout.fillWidth: true
        Layout.preferredHeight: Math.max(110, implicitHeight)
        wrapMode: TextArea.Wrap
        textFormat: TextEdit.PlainText
        selectByMouse: true
        // Certains styles n'en dessinent pas le cadre : sans lui, la zone ne
        // se voit pas.
        background: Rectangle {
            color: zone.palette.base
            border.width: 1
            border.color: zone.activeFocus ? zone.palette.highlight : zone.palette.mid
            radius: 2
        }
    }

    contentItem: ColumnLayout {
        spacing: 8

        Label {
            Layout.fillWidth: true
            visible: dlgAbsence.comptes.length === 0
            wrapMode: Text.Wrap
            text: qsTr("MMail règle la réponse automatique des comptes Microsoft 365 et des boîtes Mailcow, et ce profil n'en a pas.")
        }
        RowLayout {
            visible: dlgAbsence.comptes.length > 0
            Label { text: qsTr("Compte") }
            ComboBox {
                id: choixCompte
                objectName: "choixCompte"
                Layout.fillWidth: true
                enabled: !dlgAbsence.attente
                model: dlgAbsence.comptes.map(function(c) { return c.adresse })
                onActivated: dlgAbsence.charger(dlgAbsence.comptes[currentIndex].id)
            }
        }

        ScrollView {
            id: defilement
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: dlgAbsence.lu !== null
            enabled: !dlgAbsence.attente
            clip: true
            contentWidth: availableWidth

            ColumnLayout {
                width: defilement.availableWidth
                spacing: 8

                CheckBox {
                    id: caseActive
                    objectName: "caseActive"
                    text: qsTr("Répondre automatiquement aux messages reçus")
                }
                CheckBox {
                    id: casePeriode
                    objectName: "casePeriode"
                    enabled: caseActive.checked
                    text: qsTr("Seulement pendant cette période :")
                }
                GridLayout {
                    Layout.leftMargin: 24
                    columns: 3
                    enabled: caseActive.checked && casePeriode.checked
                    Label { text: qsTr("Du") }
                    ChampDate {
                        id: champDebutJour
                        objectName: "champDebutJour"
                        MenuSaisie {}
                        tactile: fenetre.tactile
                        Layout.preferredWidth: 140
                        onCalendrierDemande: popupCalendrier.ouvrirPour(champDebutJour)
                    }
                    ChampHeure {
                        id: champDebutHeure
                        objectName: "champDebutHeure"
                        MenuSaisie {}
                        tactile: fenetre.tactile
                        Layout.preferredWidth: fenetre.tactile ? 110 : 96
                    }
                    Label { text: qsTr("Au") }
                    ChampDate {
                        id: champFinJour
                        objectName: "champFinJour"
                        MenuSaisie {}
                        tactile: fenetre.tactile
                        Layout.preferredWidth: 140
                        onCalendrierDemande: popupCalendrier.ouvrirPour(champFinJour)
                    }
                    ChampHeure {
                        id: champFinHeure
                        objectName: "champFinHeure"
                        MenuSaisie {}
                        tactile: fenetre.tactile
                        Layout.preferredWidth: fenetre.tactile ? 110 : 96
                    }
                }
                Label {
                    text: qsTr("Message aux personnes de votre organisation")
                    font.bold: true
                }
                ZoneTexte {
                    id: champInterne
                    objectName: "champInterne"
                    MenuSaisie {}
                    enabled: caseActive.checked
                }
                RowLayout {
                    enabled: caseActive.checked
                    CheckBox {
                        id: caseExterne
                        objectName: "caseExterne"
                        text: qsTr("Répondre aussi à l'extérieur :")
                    }
                    ComboBox {
                        id: choixAudience
                        objectName: "choixAudience"
                        Layout.fillWidth: true
                        enabled: caseExterne.checked
                        // Exchange seul connaît les contacts.
                        model: dlgAbsence.microsoft ? [qsTr("à tout le monde"), qsTr("à mes contacts seulement")]
                                                    : [qsTr("à tout le monde")]
                    }
                }
                CheckBox {
                    id: caseMeme
                    objectName: "caseMeme"
                    Layout.leftMargin: 24
                    visible: caseExterne.checked
                    enabled: caseActive.checked
                    text: qsTr("Avec le même message")
                }
                ZoneTexte {
                    id: champExterne
                    objectName: "champExterne"
                    MenuSaisie {}
                    visible: caseExterne.checked && !caseMeme.checked
                    enabled: caseActive.checked
                }
                Label {
                    visible: !dlgAbsence.microsoft
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: qsTr("Répondre aussi aux messages adressés à ces autres adresses (facultatif, séparées par une virgule) :")
                }
                TextField {
                    id: champAlias
                    objectName: "champAlias"
                    MenuSaisie {}
                    Layout.fillWidth: true
                    visible: !dlgAbsence.microsoft
                    enabled: caseActive.checked
                    selectByMouse: true
                    placeholderText: qsTr("contact@exemple.fr")
                }
            }
        }
        // Garde les boutons en bas tant que le réglage n'est pas affiché.
        Item {
            Layout.fillHeight: true
            visible: !defilement.visible
        }

        Label {
            objectName: "etat"
            Layout.fillWidth: true
            visible: text.length > 0
            wrapMode: Text.Wrap
            text: dlgAbsence.message
            color: dlgAbsence.erreur ? fenetre.couleurAlerte : palette.windowText
        }
        Label {
            Layout.fillWidth: true
            visible: dlgAbsence.comptes.length > 0
            wrapMode: Text.Wrap
            font.pointSize: dlgAbsence.font.pointSize * 0.9
            opacity: 0.7
            text: dlgAbsence.microsoft
                  ? qsTr("C'est votre messagerie Microsoft qui répond, même quand MMail est fermé.")
                  : qsTr("C'est votre serveur de messagerie qui répond, même quand MMail est fermé, et une fois par semaine au plus à chaque personne.")
        }
        Flow {
            Layout.fillWidth: true
            spacing: 4
            Button {
                objectName: "boutonAutoriser"
                visible: dlgAbsence.aAutoriser && Qt.platform.os !== "android"
                text: qsTr("Autoriser…")
                highlighted: true
                onClicked: dlgAbsence.autoriser()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Microsoft vous demandera, dans votre navigateur, d'autoriser MMail à lire et modifier les réglages de votre boîte : la réponse automatique, ses règles, et la liste des catégories d'Outlook, qui est alors reliée à celle de MMail. Votre organisation peut réserver cet accord à son administrateur.")
            }
            Button {
                objectName: "boutonRelire"
                visible: dlgAbsence.compte > 0 && dlgAbsence.lu === null && !dlgAbsence.attente
                text: qsTr("Réessayer")
                onClicked: dlgAbsence.charger(dlgAbsence.compte)
            }
            Button {
                objectName: "boutonEnregistrer"
                visible: dlgAbsence.lu !== null
                enabled: !dlgAbsence.attente
                text: qsTr("Enregistrer")
                highlighted: true
                onClicked: dlgAbsence.enregistrer()
            }
            Button {
                text: qsTr("Fermer")
                onClicked: dlgAbsence.close()
            }
        }
    }
}
