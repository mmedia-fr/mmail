// SPDX-License-Identifier: GPL-3.0-or-later
// Agenda : les agendas CalDAV des boîtes, en lecture.
//
// Vues jour, semaine et mois, à la manière d'Outlook : à gauche le mois et
// les agendas à cocher, à droite la vue. Le noyau rend les données toutes
// prêtes (`Boite.vueAgenda`) — occurrences calculées, chevauchements répartis
// en colonnes, textes en français — ; il ne reste ici qu'à les placer. Tout se
// lit dans l'index local : l'agenda reste consultable hors connexion, et une
// synchronisation en arrière-plan le tient à jour.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Qt.labs.settings

Pane {
    id: agenda
    padding: 0

    required property var boite
    property bool compact: false
    // Au doigt (Android) : glisser fait défiler, sans créer d'événement.
    property bool tactile: false
    // Pour la sauvegarde de la configuration (cf. Main.qml).
    property alias reglagesAgenda: reglagesAgenda
    // « jour », « semaine » ou « mois » ; la date autour de laquelle la vue
    // est construite.
    property string genre: compact ? "jour" : "semaine"
    property date jour: new Date()
    property var donnees: ({})
    property var agendas: []
    // Pour les scénarios d'essai : la saisie et la fiche d'un événement, et
    // l'invitation à demander la visio.
    property alias saisieEvenement: popupSaisie
    property alias ficheEvenement: popupFiche
    property alias demandeVisio: popupDemandeVisio
    property alias confirmationDeplacement: popupDeplacement
    // Comptes Microsoft 365 dont la lecture des agendas reste à autoriser
    // (0.9.0).
    property var agendasMicrosoft: []
    // Agendas des collègues : comptes Microsoft 365 qui peuvent en ajouter
    // (agendas autorisés), et ceux dont la lecture reste à autoriser.
    property var comptesCollegues: []
    property var agendasCollegues: []
    property string erreurs: ""
    // Mois montré par le petit calendrier : il se feuillette sans déplacer la
    // vue.
    property date moisMini: new Date()
    readonly property real hauteurHeure: 46
    // Minutes écoulées depuis minuit : la ligne de l'heure courante.
    property int minutesMaintenant: 0

    // Écriture en cours : « saisie » (formulaire ouvert) ou « suppression ».
    property string ecritureEnCours: ""

    // Message passager, montré par la fenêtre principale.
    signal annoncer(string texte, bool erreur)
    // « Faire la demande à MMEDIA » (visio) : Main prépare le message, depuis
    // le compte de cette adresse.
    signal demanderVisio(string adresse)
    // L'agenda dans sa propre fenêtre (FenetreAgenda.qml) : `separee` vrai
    // quand il y est ; `fenetreDemandee` : l'y mettre, ou l'en retirer.
    property bool separee: false
    signal fenetreDemandee()

    // Mise en valeur, donnée par la fenêtre (cf. « accent » et « texteAccent »
    // dans Main.qml) : la couleur de sélection, hors apparence de marque.
    property color accent: palette.highlight
    property color texteAccent: palette.highlight

    readonly property color trait: Qt.rgba(palette.windowText.r, palette.windowText.g, palette.windowText.b, 0.13)
    readonly property color traitLeger: Qt.rgba(palette.windowText.r, palette.windowText.g, palette.windowText.b, 0.06)

    Settings {
        id: reglagesAgenda
        category: "agenda"
        property string genre: ""
        // Dernier agenda choisi pour un nouvel événement.
        property int agendaParDefaut: 0
        // Dans sa propre fenêtre à la fermeture de MMail : il y revient au
        // lancement suivant.
        property bool fenetreSeparee: false
    }

    function iso(d) {
        return Qt.formatDate(d, "yyyy-MM-dd")
    }

    function dateDe(texte) {
        var p = texte.split("-")
        return new Date(Number(p[0]), Number(p[1]) - 1, Number(p[2]))
    }

    function relire() {
        agendas = JSON.parse(boite.agendas())
        relireMicrosoft()
        donnees = JSON.parse(boite.vueAgenda(genre, iso(jour)))
    }

    function relireMicrosoft() {
        var etats = JSON.parse(boite.agendasMicrosoft())
        agendasMicrosoft = etats.filter(function(c) { return c.etat === "a_autoriser" })
        comptesCollegues = etats.filter(function(c) { return c.etat === "autorise" })
        agendasCollegues = JSON.parse(boite.agendasCollegues()).filter(function(c) { return c.etat === "a_autoriser" })
    }

    // Agendas des collègues : leur lecture s'autorise à part, comme celle des
    // agendas de la boîte.
    function autoriserCollegues(compte) {
        var url = boite.autoriserAgendasCollegues(compte)
        if (url.length === 0) {
            annoncer(qsTr("Agendas des collègues : %1").arg(boite.erreur), true)
            return
        }
        Qt.openUrlExternally(url)
        annoncer(qsTr("Autorisation dans votre navigateur : MMail attend son retour…"), false)
    }

    function ajouterCollegue(compte, adresse) {
        var motif = boite.ajouterAgendaCollegue(compte, adresse)
        if (motif.length > 0) {
            annoncer(qsTr("Agenda de %1 : %2").arg(adresse).arg(motif), true)
            return false
        }
        relire()
        annoncer(qsTr("Agenda de %1 ajouté : lecture en cours…").arg(adresse), false)
        return true
    }

    function retirerCollegue(id, nom) {
        if (boite.retirerAgendaCollegue(id)) {
            relire()
            annoncer(qsTr("Agenda de %1 retiré de MMail.").arg(nom), false)
        }
    }

    // Agendas Microsoft 365 (0.9.0) : l'autorisation se donne dans le
    // navigateur ; la suite revient par `agendasMicrosoftAutorises`.
    function autoriserMicrosoft(compte) {
        var url = boite.autoriserAgendasMicrosoft(compte)
        if (url.length === 0) {
            annoncer(qsTr("Agendas Microsoft 365 : %1").arg(boite.erreur), true)
            return
        }
        Qt.openUrlExternally(url)
        annoncer(qsTr("Autorisation dans votre navigateur : MMail attend son retour…"), false)
    }

    function decaler(sens) {
        var d = new Date(jour.getFullYear(), jour.getMonth(), jour.getDate())
        if (genre === "jour")
            d.setDate(d.getDate() + sens)
        else if (genre === "semaine")
            d.setDate(d.getDate() + 7 * sens)
        else {
            d.setDate(1)
            d.setMonth(d.getMonth() + sens)
        }
        jour = d
    }

    function allerAuJour(texte) {
        jour = dateDe(texte)
        genre = "jour"
    }

    function montrerFiche(indice) {
        if (!donnees.fiches || indice < 0 || indice >= donnees.fiches.length)
            return
        popupFiche.f = donnees.fiches[indice]
        popupFiche.open()
    }

    function deuxChiffres(n) {
        return (n < 10 ? "0" : "") + n
    }

    function isoJour(d) {
        return d.getFullYear() + "-" + deuxChiffres(d.getMonth() + 1) + "-" + deuxChiffres(d.getDate())
    }

    function isoHeure(d) {
        return isoJour(d) + "T" + deuxChiffres(d.getHours()) + ":" + deuxChiffres(d.getMinutes())
    }

    // « 2026-10-07… » → « 07/10/2026 ».
    function jjmmaaaa(texte) {
        if (!texte || texte.length < 10)
            return ""
        return texte.substr(8, 2) + "/" + texte.substr(5, 2) + "/" + texte.substr(0, 4)
    }

    // « 07/10/2026 » et « 09:30 » → Date, ou null si l'un ne se lit pas.
    function lireDate(jour, heure) {
        var j = /^\s*(\d{1,2})\/(\d{1,2})\/(\d{4})\s*$/.exec(jour)
        var h = /^\s*(\d{1,2}):(\d{2})\s*$/.exec(heure)
        if (!j || !h || Number(h[1]) > 23 || Number(h[2]) > 59)
            return null
        var d = new Date(Number(j[3]), Number(j[2]) - 1, Number(j[1]), Number(h[1]), Number(h[2]))
        return d.getDate() === Number(j[1]) && d.getMonth() === Number(j[2]) - 1 ? d : null
    }

    function agendasModifiables() {
        return agendas.filter(function(a) { return a.ecriture })
    }

    // Minutes depuis minuit → « hh:mm » ; minuit du soir s'écrit 00:00.
    function heureMinutes(m) {
        return deuxChiffres(Math.floor(m / 60) % 24) + ":" + deuxChiffres(m % 60)
    }

    // « 2026-11-17 » → « mardi 17/11/2026 ».
    function jourLong(texte) {
        return texte ? dateDe(texte).toLocaleDateString(Qt.locale("fr_FR"), "dddd dd/MM/yyyy") : ""
    }

    // Déplacer ou retailler un événement depuis la grille (mmail#175) : sa
    // saisie relue, l'horaire seul changé — le jour `date` (aaaa-mm-jj), de
    // `debut` à `fin` minutes depuis minuit —, enregistrée comme depuis la
    // fenêtre d'événement. Dans une série, l'occurrence seule. Une réunion
    // avec participants demande d'abord confirmation : ils recevront la
    // nouvelle heure.
    function deplacer(f, date, debut, fin, confirme) {
        if (!confirme && f.participants && f.participants.length > 0) {
            popupDeplacement.demander(f, date, debut, fin)
            return
        }
        var texte = boite.saisieEvenement(f.objet, f.occurrence, !f.repete)
        if (texte.length === 0) {
            annoncer(qsTr("Cet événement ne se lit pas."), true)
            return
        }
        var s = JSON.parse(texte)
        var jour = dateDe(date)
        s.journee = false
        s.debut = isoHeure(new Date(jour.getFullYear(), jour.getMonth(), jour.getDate(), 0, debut))
        s.fin = isoHeure(new Date(jour.getFullYear(), jour.getMonth(), jour.getDate(), 0, fin))
        // Comme la fenêtre d'événement : les participants ne s'écrivent que là
        // où elle les propose.
        if ((s.occurrence || "").length > 0 || !invitationsPossibles(s.agenda))
            s.participants = null
        ecritureEnCours = "deplacement"
        annoncer(qsTr("Déplacement de « %1 »…").arg(f.titre), false)
        boite.enregistrerEvenement(JSON.stringify(s))
    }

    // Heure d'une demi-heure de la journée (0 à 48), comme la colonne des
    // heures : 19 → « 09:30 ».
    function heureDemi(n) {
        var h = Math.floor(n / 2)
        return (h < 10 ? "0" : "") + h + ":" + (n % 2 ? "30" : "00")
    }

    // Nouvel événement le jour `texte` (aaaa-mm-jj), à `minutes` depuis
    // minuit — -1 : l'heure pleine qui vient aujourd'hui, 9 h un autre jour —,
    // pour `duree` minutes (une heure sans elle).
    function nouvelEvenement(texte, minutes, journee, duree) {
        var modifiables = agendasModifiables()
        if (modifiables.length === 0) {
            annoncer(qsTr("Aucun agenda n'accepte l'écriture."), true)
            return
        }
        var debut = dateDe(texte)
        if (minutes < 0) {
            var maintenant = new Date()
            minutes = isoJour(debut) === isoJour(maintenant) ? Math.min(23 * 60, (maintenant.getHours() + 1) * 60) : 9 * 60
        }
        debut.setHours(Math.floor(minutes / 60), minutes % 60)
        var fin = new Date(debut.getTime() + (duree > 0 ? duree : 60) * 60 * 1000)
        var defaut = modifiables.find(function(a) { return a.id === reglagesAgenda.agendaParDefaut }) || modifiables[0]
        popupSaisie.ouvrir({
            agenda: defaut.id, objet: 0, occurrence: "", titre: "", lieu: "", description: "",
            journee: journee, debut: journee ? isoJour(debut) : isoHeure(debut),
            fin: journee ? isoJour(debut) : isoHeure(fin), repetition: "", jusquAu: "", rappel: 15
        })
    }

    // Modifier ou supprimer : une série demande d'abord laquelle des deux.
    function demander(action, f) {
        popupFiche.close()
        if (action === "modifier" && !f.repete) {
            modifier(f, true)
            return
        }
        popupPortee.action = action
        popupPortee.f = f
        popupPortee.open()
    }

    function modifier(f, serie) {
        var texte = boite.saisieEvenement(f.objet, f.occurrence, serie)
        if (texte.length === 0) {
            annoncer(qsTr("Cet événement ne se lit pas."), true)
            return
        }
        popupSaisie.ouvrir(JSON.parse(texte))
    }

    function supprimer(f, serie) {
        ecritureEnCours = "suppression"
        boite.supprimerEvenement(f.objet, f.occurrence, serie)
    }

    // Réponse de la boîte à une réunion où elle est invitée ; le serveur en
    // avertit l'organisateur.
    function repondre(f, reponse) {
        popupFiche.close()
        ecritureEnCours = "reponse"
        boite.repondreEvenement(f.objet, reponse)
    }

    function libelleReponse(statut) {
        return { "ACCEPTED": qsTr("acceptée"), "DECLINED": qsTr("refusée"), "TENTATIVE": qsTr("provisoire"),
                 "NEEDS-ACTION": qsTr("en attente") }[statut] || statut
    }

    // Service de visio du compte de cet agenda — d'office celui de MMEDIA pour
    // une boîte MMEDIA —, vide sans service ou sur un agenda Microsoft 365 (cf.
    // Boite::agendas) : « Visio » invite alors à en faire la demande.
    function serviceVisio(idAgenda) {
        var a = agendas.find(function(x) { return x.id === idAgenda })
        return a && a.visio ? a.visio : ""
    }

    // La boîte de l'agenda organise-t-elle cet événement ? Sans participants,
    // c'est le sien ; sinon, elle en est l'organisatrice déclarée.
    function organiseParLaBoite(f) {
        if (!f.participants || f.participants.length === 0)
            return true
        var a = agendas.find(function(x) { return x.id === f.agenda })
        var o = f.organisateur || {}
        return !!a && (o.adresse || "").toLowerCase() === (a.boite || "").toLowerCase()
    }

    // Lien à ouvrir pour la visio d'un événement : en organisateur, après
    // connexion avec le compte de messagerie, ou en invité ; vide sans lien du
    // service dans le lieu.
    // Adresse de la boîte d'un agenda.
    function boiteDe(idAgenda) {
        var a = agendas.find(function(x) { return x.id === idAgenda })
        return a ? a.boite || "" : ""
    }

    function lienVisio(f) {
        if (!f || !f.agenda)
            return ""
        return boite.lienVisio(f.agenda, f.lieu || "", organiseParLaBoite(f))
    }

    // Ouvre la réunion d'un événement (mmail#172) : en hôte quand la boîte
    // l'organise, sans page de connexion ; le lien arrive par `visioPrete`.
    function ouvrirVisio(idAgenda, lieu, organisateur) {
        annoncer(qsTr("Ouverture de la visio…"), false)
        boite.ouvrirVisio(idAgenda, lieu || "", organisateur)
    }

    // Le serveur d'agenda de la boîte de cet agenda distribue-t-il les
    // invitations ?
    function invitationsPossibles(idAgenda) {
        var a = agendas.find(function(x) { return x.id === idAgenda })
        return a ? a.invitations === true : false
    }

    // Texte lisible sur une couleur : noir sur une couleur claire, blanc sinon.
    function encre(c) {
        return 0.299 * c.r + 0.587 * c.g + 0.114 * c.b > 0.6 ? "#000000" : "#ffffff"
    }

    function heureCourante() {
        var d = new Date()
        minutesMaintenant = d.getHours() * 60 + d.getMinutes()
    }

    onGenreChanged: {
        reglagesAgenda.genre = genre
        relire()
    }
    onJourChanged: {
        moisMini = jour
        relire()
    }
    onVisibleChanged: {
        if (visible) {
            relire()
            boite.synchroniserAgendas(false)
        }
    }
    Component.onCompleted: {
        if (reglagesAgenda.genre.length > 0)
            genre = reglagesAgenda.genre
        heureCourante()
        relire()
    }

    Timer {
        interval: 60 * 1000
        running: agenda.visible
        repeat: true
        onTriggered: agenda.heureCourante()
    }

    Connections {
        target: agenda.boite
        function onAgendasSynchronises(change, erreurs) {
            agenda.erreurs = erreurs
            if (change)
                agenda.relire()
            else
                agenda.relireMicrosoft()
        }
        function onAgendasMicrosoftAutorises(compte, message) {
            agenda.relire()
        }
        function onAgendasColleguesAutorises(compte, message) {
            if (message.length > 0)
                agenda.annoncer(qsTr("Agendas des collègues : %1").arg(message), true)
            agenda.relire()
        }
        function onVisioPrete(lien, message) {
            if (lien.length > 0 && !agenda.boite.ouvrirFenetreVisio(lien))
                Qt.openUrlExternally(lien)
            if (message.length > 0)
                agenda.annoncer(lien.length > 0 ? qsTr("Visio ouverte sans accès direct d'hôte : %1.").arg(message)
                                                : qsTr("Visio impossible : %1.").arg(message), true)
            else
                agenda.annoncer(qsTr("Visio ouverte."), false)
        }
        function onEvenementEnregistre(ok, message) {
            var enCours = agenda.ecritureEnCours
            agenda.ecritureEnCours = ""
            if (enCours === "saisie" && popupSaisie.opened) {
                popupSaisie.enCours = false
                var rejoindre = popupSaisie.rejoindreApres
                popupSaisie.rejoindreApres = false
                if (ok) {
                    var idAgenda = popupSaisie.agendaChoisi
                    var lieu = popupSaisie.lieuEnregistre
                    var hote = popupSaisie.organiseeParLaBoite
                    popupSaisie.close()
                    agenda.annoncer(qsTr("Événement enregistré."), false)
                    if (rejoindre)
                        agenda.ouvrirVisio(idAgenda, lieu, hote)
                } else {
                    popupSaisie.erreur = message
                }
            } else if (enCours === "deplacement") {
                agenda.annoncer(ok ? qsTr("Événement déplacé.") : qsTr("Déplacement impossible : %1").arg(message), !ok)
                agenda.relire()
            } else if (enCours === "suppression") {
                agenda.annoncer(ok ? qsTr("Événement supprimé.") : qsTr("Suppression impossible : %1").arg(message), !ok)
            } else if (enCours === "reponse") {
                agenda.annoncer(ok ? qsTr("Réponse envoyée à l'organisateur.") : qsTr("Réponse impossible : %1").arg(message), !ok)
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // --- volet gauche : le mois, les agendas ---------------------------
        ColumnLayout {
            visible: !agenda.compact
            Layout.preferredWidth: 236
            Layout.maximumWidth: 236
            Layout.fillHeight: true
            Layout.margins: 8
            spacing: 4

            RowLayout {
                Layout.fillWidth: true
                ToolButton {
                    text: "‹"
                    onClicked: agenda.moisMini = new Date(agenda.moisMini.getFullYear(), agenda.moisMini.getMonth() - 1, 1)
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    font.bold: true
                    text: {
                        var t = Qt.locale("fr_FR").standaloneMonthName(agenda.moisMini.getMonth(), Locale.LongFormat)
                        return t.charAt(0).toUpperCase() + t.slice(1) + " " + agenda.moisMini.getFullYear()
                    }
                }
                ToolButton {
                    text: "›"
                    onClicked: agenda.moisMini = new Date(agenda.moisMini.getFullYear(), agenda.moisMini.getMonth() + 1, 1)
                }
            }
            DayOfWeekRow {
                Layout.fillWidth: true
                locale: Qt.locale("fr_FR")
                delegate: Label {
                    required property string shortName
                    text: shortName.charAt(0).toUpperCase()
                    horizontalAlignment: Text.AlignHCenter
                    opacity: 0.6
                    font.pixelSize: 11
                }
            }
            MonthGrid {
                id: miniMois
                Layout.fillWidth: true
                month: agenda.moisMini.getMonth()
                year: agenda.moisMini.getFullYear()
                locale: Qt.locale("fr_FR")
                delegate: Label {
                    required property var model
                    readonly property bool choisi: model.year === agenda.jour.getFullYear()
                                                   && model.month === agenda.jour.getMonth()
                                                   && model.day === agenda.jour.getDate()
                    text: model.day
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    font.pixelSize: 12
                    font.bold: model.today
                    opacity: model.month === miniMois.month ? 1 : 0.4
                    color: model.today ? agenda.texteAccent : agenda.palette.windowText
                    background: Rectangle {
                        radius: height / 2
                        color: parent.choisi ? Qt.rgba(agenda.accent.r, agenda.accent.g,
                                                       agenda.accent.b, 0.22) : "transparent"
                    }
                }
                onClicked: function(date) { agenda.jour = date }
            }

            MenuSeparator { Layout.fillWidth: true }

            Loader {
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: listeAgendas
            }

            Label {
                Layout.fillWidth: true
                visible: agenda.erreurs.length > 0
                text: agenda.erreurs
                wrapMode: Text.Wrap
                color: fenetre.couleurAlerte
                font.pixelSize: 11
            }
        }

        Rectangle {
            visible: !agenda.compact
            Layout.fillHeight: true
            Layout.preferredWidth: 1
            color: agenda.trait
        }

        // --- vue -----------------------------------------------------------
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            // Sur un écran étroit, le choix de la vue passe sur une seconde
            // ligne : le titre de la période garde la place de se lire.
            RowLayout {
                Layout.fillWidth: true
                Layout.margins: 6
                Layout.bottomMargin: agenda.compact ? 0 : 6
                spacing: 4
                Button {
                    visible: agenda.agendasModifiables().length > 0
                    text: agenda.compact ? "+" : qsTr("Nouvel événement")
                    font.bold: true
                    onClicked: agenda.nouvelEvenement(agenda.iso(agenda.jour), -1, false)
                    ToolTip.visible: hovered && agenda.compact
                    ToolTip.text: qsTr("Nouvel événement")
                }
                Button {
                    text: qsTr("Aujourd'hui")
                    onClicked: agenda.jour = new Date()
                }
                ToolButton {
                    text: "‹"
                    font.pixelSize: 18
                    onClicked: agenda.decaler(-1)
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Précédent")
                }
                ToolButton {
                    text: "›"
                    font.pixelSize: 18
                    onClicked: agenda.decaler(1)
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Suivant")
                }
                Label {
                    Layout.fillWidth: true
                    text: agenda.donnees.titre || ""
                    font.bold: true
                    font.pixelSize: 16
                    elide: Text.ElideRight
                }
                Loader {
                    active: !agenda.compact
                    visible: active
                    sourceComponent: choixGenre
                }
                ToolButton {
                    objectName: "boutonFenetreAgenda"
                    visible: !agenda.tactile && (agenda.separee || !agenda.compact)
                    text: agenda.separee ? qsTr("Rattacher") : qsTr("Fenêtre à part")
                    onClicked: agenda.fenetreDemandee()
                    ToolTip.visible: hovered
                    ToolTip.delay: 500
                    ToolTip.text: agenda.separee ? qsTr("Remettre l'agenda dans la fenêtre principale")
                                                 : qsTr("Ouvrir l'agenda dans sa propre fenêtre, à côté du courrier")
                }
            }
            RowLayout {
                visible: agenda.compact
                Layout.fillWidth: true
                Layout.leftMargin: 6
                Layout.rightMargin: 6
                spacing: 4
                ToolButton {
                    text: qsTr("Agendas")
                    onClicked: popupAgendas.open()
                }
                Item { Layout.fillWidth: true }
                Loader {
                    active: agenda.compact
                    visible: active
                    sourceComponent: choixGenre
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 1
                color: agenda.trait
            }

            Loader {
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: agenda.genre === "mois" ? vueMois : vueGrille
            }

            Label {
                Layout.fillWidth: true
                Layout.margins: 6
                visible: agenda.agendas.length === 0
                wrapMode: Text.Wrap
                opacity: 0.75
                text: agenda.boite.agendaOccupe
                      ? qsTr("Recherche des agendas des boîtes…")
                      : qsTr("Aucun agenda pour l'instant. Ceux des boîtes connectées — Mailcow (SOGo) ou tout serveur CalDAV — apparaissent ici après leur synchronisation ; « Actualiser » la relance.")
            }
        }
    }

    Component {
        id: choixGenre
        RowLayout {
            spacing: 0
            ButtonGroup { id: groupeGenre }
            Repeater {
                model: [["jour", qsTr("Jour")], ["semaine", qsTr("Semaine")], ["mois", qsTr("Mois")]]
                delegate: ToolButton {
                    required property var modelData
                    text: modelData[1]
                    checkable: true
                    checked: agenda.genre === modelData[0]
                    ButtonGroup.group: groupeGenre
                    onClicked: agenda.genre = modelData[0]
                }
            }
        }
    }

    // --- agendas à cocher, groupés par boîte ---------------------------------
    Component {
        id: listeAgendas
        ListView {
            id: vueAgendas
            clip: true
            model: agenda.agendas
            spacing: 0
            boundsBehavior: Flickable.StopAtBounds
            // Comptes Microsoft 365 dont les agendas restent à autoriser.
            footer: Column {
                width: vueAgendas.width
                topPadding: agenda.agendasMicrosoft.length > 0 ? 8 : 0
                spacing: 4
                Repeater {
                    model: agenda.agendasMicrosoft
                    delegate: Button {
                        id: boutonMicrosoft
                        required property var modelData
                        width: vueAgendas.width
                        text: qsTr("Agendas Microsoft 365 de %1…").arg(modelData.adresse)
                        contentItem: Label {
                            text: boutonMicrosoft.text
                            elide: Text.ElideMiddle
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        ToolTip.visible: hovered
                        ToolTip.text: qsTr("Autoriser MMail à lire les agendas de cette boîte Microsoft 365")
                        onClicked: agenda.autoriserMicrosoft(modelData.compte)
                    }
                }
                // Agendas des collègues suivis dont la lecture reste à autoriser.
                Repeater {
                    model: agenda.agendasCollegues
                    delegate: Button {
                        id: boutonCollegues
                        required property var modelData
                        width: vueAgendas.width
                        text: qsTr("Agendas des collègues de %1…").arg(modelData.adresse)
                        contentItem: Label {
                            text: boutonCollegues.text
                            elide: Text.ElideMiddle
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        ToolTip.visible: hovered
                        ToolTip.text: qsTr("Autoriser MMail à lire les agendas que vos collègues ont partagés avec vous")
                        onClicked: agenda.autoriserCollegues(modelData.compte)
                    }
                }
                Button {
                    objectName: "boutonAgendaCollegue"
                    visible: agenda.comptesCollegues.length > 0
                    width: vueAgendas.width
                    flat: true
                    text: qsTr("Agenda d'un collègue…")
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Ajouter l'agenda d'une autre boîte Microsoft 365 qui vous en a donné la lecture")
                    onClicked: popupCollegue.ouvrir()
                }
            }
            // Le nom de la boîte au-dessus de son premier agenda.
            delegate: Column {
                id: ligneAgenda
                required property var modelData
                required property int index
                width: ListView.view.width
                Label {
                    visible: ligneAgenda.index === 0 || agenda.agendas[ligneAgenda.index - 1].boite !== ligneAgenda.modelData.boite
                    width: parent.width
                    text: ligneAgenda.modelData.boite
                    font.bold: true
                    font.pixelSize: 12
                    topPadding: 8
                    bottomPadding: 2
                    elide: Text.ElideRight
                }
                // Les agendas des collègues, après ceux de la boîte.
                Label {
                    visible: ligneAgenda.modelData.collegue === true
                             && (ligneAgenda.index === 0
                                 || agenda.agendas[ligneAgenda.index - 1].boite !== ligneAgenda.modelData.boite
                                 || agenda.agendas[ligneAgenda.index - 1].collegue !== true)
                    width: parent.width
                    text: qsTr("Collègues")
                    font.pixelSize: 11
                    opacity: 0.7
                    leftPadding: 4
                    topPadding: 4
                }
                CheckDelegate {
                    width: parent.width
                    padding: 4
                    checked: ligneAgenda.modelData.affiche
                    onToggled: {
                        agenda.boite.afficherAgenda(ligneAgenda.modelData.id, checked)
                        agenda.relire()
                    }
                    contentItem: RowLayout {
                        spacing: 8
                        Rectangle {
                            Layout.preferredWidth: 12
                            Layout.preferredHeight: 12
                            radius: 3
                            color: ligneAgenda.modelData.couleur
                        }
                        Label {
                            Layout.fillWidth: true
                            text: ligneAgenda.modelData.nom
                            elide: Text.ElideRight
                        }
                        ToolButton {
                            visible: ligneAgenda.modelData.collegue === true
                            text: "✕"
                            padding: 2
                            implicitHeight: 22
                            implicitWidth: 22
                            ToolTip.visible: hovered
                            ToolTip.text: qsTr("Retirer cet agenda de MMail")
                            onClicked: agenda.retirerCollegue(ligneAgenda.modelData.id, ligneAgenda.modelData.nom)
                        }
                    }
                }
            }
        }
    }

    Popup {
        id: popupAgendas
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 360)
        height: Math.min(agenda.height - 64, 420)
        modal: true
        padding: 12
        contentItem: ColumnLayout {
            Loader {
                Layout.fillWidth: true
                Layout.fillHeight: true
                sourceComponent: listeAgendas
            }
            Label {
                Layout.fillWidth: true
                visible: agenda.erreurs.length > 0
                text: agenda.erreurs
                wrapMode: Text.Wrap
                color: fenetre.couleurAlerte
            }
            Button {
                Layout.alignment: Qt.AlignRight
                text: qsTr("Fermer")
                onClicked: popupAgendas.close()
            }
        }
    }

    // --- vue mois --------------------------------------------------------------
    Component {
        id: vueMois
        ColumnLayout {
            spacing: 0
            RowLayout {
                Layout.fillWidth: true
                spacing: 0
                Repeater {
                    model: 7
                    delegate: Label {
                        required property int index
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        horizontalAlignment: Text.AlignHCenter
                        padding: 4
                        opacity: 0.7
                        text: agenda.donnees.jours && agenda.donnees.jours.length > index ? agenda.donnees.jours[index].semaine : ""
                    }
                }
            }
            GridLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                columns: 7
                columnSpacing: 0
                rowSpacing: 0
                Repeater {
                    model: agenda.donnees.jours ? agenda.donnees.jours.length : 0
                    delegate: Rectangle {
                        id: caseMois
                        required property int index
                        readonly property var info: agenda.donnees.jours[index]
                        readonly property var entrees: agenda.donnees.entrees ? agenda.donnees.entrees[index] : []
                        // Lignes qui tiennent sous le numéro du jour.
                        readonly property int place: Math.max(1, Math.floor((height - 24) / 18))
                        readonly property int montrees: entrees.length > place ? place - 1 : entrees.length
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.preferredWidth: 1
                        Layout.preferredHeight: 1
                        color: info.horsMois ? Qt.darker(agenda.palette.base, 1.04) : agenda.palette.base
                        border.width: 1
                        border.color: agenda.traitLeger

                        MouseArea {
                            anchors.fill: parent
                            onDoubleClicked: agenda.nouvelEvenement(caseMois.info.date, 9 * 60, false)
                        }
                        Rectangle {
                            x: parent.width - width - 4
                            y: 3
                            width: Math.max(20, numero.implicitWidth + 8)
                            height: 20
                            radius: 10
                            color: caseMois.info.aujourdhui ? agenda.accent : "transparent"
                            Label {
                                id: numero
                                anchors.centerIn: parent
                                text: caseMois.info.jour
                                font.bold: caseMois.info.aujourdhui
                                opacity: caseMois.info.horsMois ? 0.45 : 1
                                color: caseMois.info.aujourdhui ? agenda.palette.highlightedText : agenda.palette.windowText
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: agenda.allerAuJour(caseMois.info.date)
                            }
                        }
                        Column {
                            x: 3
                            y: 25
                            width: parent.width - 6
                            spacing: 1
                            Repeater {
                                model: caseMois.montrees
                                delegate: Rectangle {
                                    id: entree
                                    required property int index
                                    readonly property var e: caseMois.entrees[index]
                                    readonly property var f: agenda.donnees.fiches[e.fiche]
                                    readonly property color teinte: f.couleur
                                    width: parent.width
                                    height: 17
                                    radius: 3
                                    color: e.heure.length === 0 ? teinte : "transparent"
                                    Row {
                                        anchors.verticalCenter: parent.verticalCenter
                                        x: 3
                                        width: parent.width - 6
                                        spacing: 4
                                        Rectangle {
                                            visible: entree.e.heure.length > 0
                                            anchors.verticalCenter: parent.verticalCenter
                                            width: 7
                                            height: 7
                                            radius: 4
                                            color: entree.teinte
                                        }
                                        Label {
                                            width: parent.width - (entree.e.heure.length > 0 ? 11 : 0)
                                            // Sur un écran étroit, le titre seul : l'heure
                                            // prendrait toute la case.
                                            text: (entree.e.heure.length > 0 && !agenda.compact ? entree.e.heure + " " : "") + entree.f.titre
                                            font.pixelSize: 11
                                            font.strikeout: entree.f.annule
                                            elide: Text.ElideRight
                                            color: entree.e.heure.length === 0 ? agenda.encre(entree.teinte) : agenda.palette.windowText
                                        }
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: agenda.montrerFiche(entree.e.fiche)
                                    }
                                }
                            }
                            Label {
                                visible: caseMois.entrees.length > caseMois.montrees
                                readonly property int reste: caseMois.entrees.length - caseMois.montrees
                                text: reste > 1 ? qsTr("+ %1 autres").arg(reste) : qsTr("+ 1 autre")
                                font.pixelSize: 11
                                color: agenda.texteAccent
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: agenda.allerAuJour(caseMois.info.date)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // --- vues jour et semaine ----------------------------------------------------
    Component {
        id: vueGrille
        ColumnLayout {
            id: grille
            spacing: 0
            readonly property int nbJours: agenda.donnees.jours ? agenda.donnees.jours.length : 0
            // Colonne des heures, à gauche.
            readonly property real marge: 50
            readonly property real largeurJour: nbJours > 0 ? (width - marge - 12) / nbJours : 0
            readonly property real hh: agenda.hauteurHeure

            // En-têtes des jours.
            Item {
                Layout.fillWidth: true
                Layout.preferredHeight: 28
                Repeater {
                    model: grille.nbJours
                    delegate: Label {
                        required property int index
                        readonly property var info: agenda.donnees.jours[index]
                        x: grille.marge + index * grille.largeurJour
                        width: grille.largeurJour
                        height: parent.height
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        text: info.semaine + " " + info.jour
                        font.bold: info.aujourdhui
                        color: info.aujourdhui ? agenda.texteAccent : agenda.palette.windowText
                        MouseArea {
                            anchors.fill: parent
                            enabled: grille.nbJours > 1
                            cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                            onClicked: agenda.allerAuJour(parent.info.date)
                        }
                    }
                }
            }

            // Bandeau des journées entières et des événements de plus d'un jour.
            Item {
                Layout.fillWidth: true
                Layout.preferredHeight: (agenda.donnees.lignes || 0) * 22 + ((agenda.donnees.lignes || 0) > 0 ? 4 : 0)
                visible: (agenda.donnees.lignes || 0) > 0
                Repeater {
                    model: agenda.donnees.bandes || []
                    delegate: Rectangle {
                        id: bande
                        required property var modelData
                        readonly property var f: agenda.donnees.fiches[modelData.fiche]
                        readonly property color teinte: f.couleur
                        x: grille.marge + modelData.de * grille.largeurJour + 1
                        y: 2 + modelData.ligne * 22
                        width: (modelData.a - modelData.de) * grille.largeurJour - 2
                        height: 20
                        radius: 3
                        color: teinte
                        Label {
                            anchors.fill: parent
                            anchors.leftMargin: 6
                            anchors.rightMargin: 4
                            verticalAlignment: Text.AlignVCenter
                            text: bande.f.titre
                            font.pixelSize: 12
                            font.strikeout: bande.f.annule
                            elide: Text.ElideRight
                            color: agenda.encre(bande.teinte)
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: agenda.montrerFiche(bande.modelData.fiche)
                        }
                    }
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 1
                color: agenda.trait
            }

            Flickable {
                id: defilement
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: width
                contentHeight: 24 * grille.hh
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: Ascenseur { policy: ScrollBar.AsNeeded }
                // Au départ, la journée de travail : de 7 h 30, ou d'une
                // demi-heure avant le premier événement s'il commence plus tôt.
                // Période pour laquelle le défilement a été placé : une
                // synchronisation qui relit la même période ne le déplace pas.
                property string periodePlacee: ""
                function placer() {
                    var periode = agenda.genre + agenda.iso(agenda.jour)
                    if (periode === periodePlacee)
                        return
                    periodePlacee = periode
                    var depart = 7.5
                    var cases = agenda.donnees.cases || []
                    for (var i = 0; i < cases.length; ++i)
                        depart = Math.min(depart, cases[i].debut / 60 - 0.5)
                    contentY = Math.max(0, Math.min(contentHeight - height, depart * grille.hh))
                }
                Component.onCompleted: placer()
                Connections {
                    target: agenda
                    function onDonneesChanged() {
                        defilement.placer()
                        // Les cases sont refaites : un geste en cours n'a plus
                        // de case.
                        geste.annuler()
                    }
                }

                // Heures et demi-heures.
                Repeater {
                    model: 24
                    delegate: Item {
                        required property int index
                        y: index * grille.hh
                        width: defilement.width
                        height: grille.hh
                        Label {
                            visible: index > 0
                            x: 4
                            y: -height / 2
                            width: grille.marge - 10
                            horizontalAlignment: Text.AlignRight
                            text: (index < 10 ? "0" : "") + index + ":00"
                            font.pixelSize: 11
                            opacity: 0.65
                        }
                        Rectangle {
                            x: grille.marge
                            width: parent.width - grille.marge
                            height: 1
                            color: agenda.trait
                        }
                        Rectangle {
                            x: grille.marge
                            y: grille.hh / 2
                            width: parent.width - grille.marge
                            height: 1
                            color: agenda.traitLeger
                        }
                    }
                }
                // Séparations des jours, et le jour courant teinté.
                Repeater {
                    model: grille.nbJours
                    delegate: Rectangle {
                        required property int index
                        x: grille.marge + index * grille.largeurJour
                        width: grille.largeurJour
                        height: defilement.contentHeight
                        color: agenda.donnees.jours[index].aujourdhui
                               ? Qt.rgba(agenda.accent.r, agenda.accent.g, agenda.accent.b, 0.05)
                               : "transparent"
                        Rectangle {
                            width: 1
                            height: parent.height
                            color: agenda.trait
                        }
                    }
                }
                // Double clic sur un créneau libre : un nouvel événement à la
                // demi-heure. Cliquer-glisser, à la souris : un événement sur
                // les demi-heures balayées, comme dans Outlook (0.6.9, demande
                // d'une utilisatrice). Au doigt, glisser fait défiler la grille.
                MouseArea {
                    id: zoneCreneaux
                    width: defilement.contentWidth
                    height: defilement.contentHeight
                    preventStealing: !agenda.tactile
                    // Colonne du jour balayé (-1 : aucun) ; demi-heures de
                    // l'appui et sous le pointeur.
                    property int jour: -1
                    property int depart: 0
                    property int arrivee: 0
                    property real yAppui: 0
                    property bool balaye: false
                    function demiHeure(y) { return Math.max(0, Math.min(47, Math.floor(y / grille.hh * 2))) }
                    onPressed: function(souris) {
                        var j = Math.floor((souris.x - grille.marge) / grille.largeurJour)
                        jour = !agenda.tactile && j >= 0 && j < grille.nbJours ? j : -1
                        depart = arrivee = demiHeure(souris.y)
                        yAppui = souris.y
                        balaye = false
                    }
                    onPositionChanged: function(souris) {
                        if (jour < 0)
                            return
                        balaye = balaye || Math.abs(souris.y - yAppui) >= Qt.styleHints.startDragDistance
                        arrivee = demiHeure(souris.y)
                    }
                    onReleased: {
                        if (jour >= 0 && balaye) {
                            var debut = Math.min(depart, arrivee)
                            agenda.nouvelEvenement(agenda.donnees.jours[jour].date, debut * 30, false,
                                                   (Math.abs(arrivee - depart) + 1) * 30)
                        }
                        jour = -1
                    }
                    onCanceled: jour = -1
                    onDoubleClicked: function(souris) {
                        var j = Math.floor((souris.x - grille.marge) / grille.largeurJour)
                        if (j < 0 || j >= grille.nbJours)
                            return
                        agenda.nouvelEvenement(agenda.donnees.jours[j].date, Math.floor(souris.y / grille.hh * 2) * 30, false)
                    }
                }
                // Créneau balayé, par-dessus les événements.
                Rectangle {
                    z: 2
                    visible: zoneCreneaux.jour >= 0 && zoneCreneaux.balaye
                    x: grille.marge + zoneCreneaux.jour * grille.largeurJour + 2
                    y: Math.min(zoneCreneaux.depart, zoneCreneaux.arrivee) * grille.hh / 2 + 1
                    width: grille.largeurJour - 4
                    height: (Math.abs(zoneCreneaux.arrivee - zoneCreneaux.depart) + 1) * grille.hh / 2 - 2
                    radius: 4
                    color: Qt.rgba(agenda.accent.r, agenda.accent.g, agenda.accent.b, 0.25)
                    border.width: 1
                    border.color: agenda.accent
                    Label {
                        x: 6
                        y: 2
                        font.pixelSize: 12
                        text: agenda.heureDemi(Math.min(zoneCreneaux.depart, zoneCreneaux.arrivee)) + " – "
                              + agenda.heureDemi(Math.max(zoneCreneaux.depart, zoneCreneaux.arrivee) + 1)
                    }
                }
                // Déplacer ou retailler un événement (mmail#175). À la souris :
                // glisser la case, ou sa poignée du bas ; au doigt : un appui
                // long d'abord, un glissement simple faisant toujours défiler
                // la grille. Par quart d'heure ; la case fantôme montre les
                // nouvelles heures, l'enregistrement part au lâcher.
                QtObject {
                    id: geste
                    // Fiche saisie (-1 : aucun geste), et sa case de départ.
                    property int fiche: -1
                    property bool retailler: false
                    property int jourDepart: 0
                    property int debutDepart: 0
                    property int finDepart: 0
                    property real yAppui: 0
                    // Visée : colonne du jour, minutes de début et de fin.
                    property int jour: 0
                    property int debut: 0
                    property int fin: 0
                    // Pointeur dans la vue, pour le défilement automatique ;
                    // -1 : aucun.
                    property real xVue: -1
                    property real yVue: -1
                    readonly property bool actif: fiche >= 0

                    // Le geste peut-il partir de cette case ? Sinon, la barre
                    // d'état dit pourquoi.
                    function permis(c) {
                        var f = agenda.donnees.fiches[c.fiche]
                        if (agenda.ecritureEnCours.length > 0)
                            return false
                        if (!f.modifiable) {
                            agenda.annoncer(qsTr("Non modifiable ici : %1.").arg(f.motif || qsTr("agenda en lecture seule")), true)
                            return false
                        }
                        if ((agenda.donnees.cases || []).filter(function(x) { return x.fiche === c.fiche }).length > 1) {
                            agenda.annoncer(qsTr("Un événement sur plusieurs jours se modifie dans sa fiche."), true)
                            return false
                        }
                        return true
                    }
                    // `p` : position dans le contenu de la grille.
                    function commencer(c, retaille, p) {
                        if (!permis(c))
                            return
                        retailler = retaille
                        jourDepart = jour = c.jour
                        debutDepart = debut = c.debut
                        finDepart = fin = c.fin
                        yAppui = p.y
                        fiche = c.fiche
                    }
                    // Le quart d'heure le plus proche ; sans pas franchi,
                    // l'heure d'origine, même hors du quart d'heure rond.
                    function caler(depart, minutes) {
                        return Math.round(minutes / 15) === 0 ? depart : Math.round((depart + minutes) / 15) * 15
                    }
                    function suivre(p) {
                        if (!actif)
                            return
                        var minutes = (p.y - yAppui) / grille.hh * 60
                        if (retailler) {
                            fin = Math.max(debutDepart + 15, Math.min(24 * 60, caler(finDepart, minutes)))
                            return
                        }
                        var duree = finDepart - debutDepart
                        debut = Math.max(0, Math.min(24 * 60 - duree, caler(debutDepart, minutes)))
                        fin = debut + duree
                        jour = Math.max(0, Math.min(grille.nbJours - 1, Math.floor((p.x - grille.marge) / grille.largeurJour)))
                    }
                    function annuler() {
                        fiche = -1
                        xVue = yVue = -1
                    }
                    function finir() {
                        if (!actif)
                            return
                        var f = agenda.donnees.fiches[fiche]
                        var change = jour !== jourDepart || debut !== debutDepart || fin !== finDepart
                        var date = agenda.donnees.jours[jour].date
                        var de = debut
                        var a = fin
                        annuler()
                        if (change)
                            agenda.deplacer(f, date, de, a, false)
                    }

                    // Gestes d'une zone de la case (MouseArea portant `glisse` et
                    // `appui`) ; `c` : la case, `retaille` : sa poignée du bas.
                    function vue(zone, souris) {
                        return zone.mapToItem(defilement, souris.x, souris.y)
                    }
                    function presse(zone, souris) {
                        zone.glisse = false
                        zone.appui = vue(zone, souris)
                    }
                    function bouge(zone, souris, c, retaille) {
                        var v = vue(zone, souris)
                        if (!actif && !zone.glisse && !agenda.tactile
                                && Math.max(Math.abs(v.x - zone.appui.x), Math.abs(v.y - zone.appui.y)) >= Qt.styleHints.startDragDistance) {
                            zone.glisse = true
                            commencer(c, retaille, Qt.point(zone.appui.x, zone.appui.y + defilement.contentY))
                        }
                        xVue = v.x
                        yVue = v.y
                        suivre(Qt.point(v.x, v.y + defilement.contentY))
                    }
                    function appuiLong(zone, souris, c, retaille) {
                        if (!agenda.tactile || actif)
                            return
                        zone.glisse = true
                        var v = vue(zone, souris)
                        xVue = v.x
                        yVue = v.y
                        commencer(c, retaille, Qt.point(v.x, v.y + defilement.contentY))
                    }
                }
                // Pointeur au bord haut ou bas de la vue pendant un geste : la
                // grille défile, la visée suit.
                Timer {
                    interval: 40
                    repeat: true
                    running: geste.actif && geste.yVue >= 0
                             && (geste.yVue < 28 || geste.yVue > defilement.height - 28)
                    onTriggered: {
                        var pas = geste.yVue < 28 ? -12 : 12
                        defilement.contentY = Math.max(0, Math.min(defilement.contentHeight - defilement.height,
                                                                   defilement.contentY + pas))
                        geste.suivre(Qt.point(geste.xVue, geste.yVue + defilement.contentY))
                    }
                }
                // Case fantôme : où l'événement ira.
                Rectangle {
                    z: 3
                    visible: geste.actif
                    x: grille.marge + geste.jour * grille.largeurJour + 2
                    y: geste.debut / 60 * grille.hh + 1
                    width: grille.largeurJour - 4
                    height: Math.max(16, (geste.fin - geste.debut) / 60 * grille.hh - 2)
                    radius: 4
                    color: Qt.rgba(agenda.accent.r, agenda.accent.g, agenda.accent.b, 0.25)
                    border.width: 2
                    border.color: agenda.accent
                    Label {
                        x: 6
                        y: 2
                        width: parent.width - 8
                        font.pixelSize: 12
                        font.bold: true
                        elide: Text.ElideRight
                        text: agenda.heureMinutes(geste.debut) + " – " + agenda.heureMinutes(geste.fin)
                    }
                }
                // Événements.
                Repeater {
                    model: agenda.donnees.cases || []
                    delegate: Rectangle {
                        id: caseHeure
                        required property var modelData
                        objectName: "caseHeure-" + modelData.fiche
                        readonly property var f: agenda.donnees.fiches[modelData.fiche]
                        readonly property color teinte: f.couleur
                        readonly property real largeurColonne: (grille.largeurJour - 4) / modelData.colonnes
                        x: grille.marge + modelData.jour * grille.largeurJour + 2 + modelData.colonne * largeurColonne
                        y: modelData.debut / 60 * grille.hh + 1
                        width: largeurColonne - 2
                        height: Math.max(16, (modelData.fin - modelData.debut) / 60 * grille.hh - 2)
                        radius: 4
                        clip: true
                        color: Qt.tint(agenda.palette.base, Qt.rgba(teinte.r, teinte.g, teinte.b, 0.28))
                        border.width: 1
                        border.color: Qt.rgba(teinte.r, teinte.g, teinte.b, 0.7)
                        Rectangle {
                            width: 4
                            height: parent.height
                            radius: 2
                            color: caseHeure.teinte
                        }
                        Column {
                            x: 8
                            y: 2
                            width: parent.width - 10
                            Label {
                                width: parent.width
                                text: caseHeure.f.titre
                                font.bold: true
                                font.pixelSize: 12
                                font.strikeout: caseHeure.f.annule
                                elide: Text.ElideRight
                                maximumLineCount: caseHeure.height > 50 ? 2 : 1
                                wrapMode: Text.Wrap
                            }
                            Label {
                                width: parent.width
                                visible: caseHeure.height > 34 && caseHeure.modelData.heures.length > 0
                                text: caseHeure.modelData.heures
                                font.pixelSize: 11
                                opacity: 0.8
                                elide: Text.ElideRight
                            }
                            Label {
                                width: parent.width
                                visible: caseHeure.height > 52 && caseHeure.f.lieu.length > 0
                                text: caseHeure.f.lieu
                                font.pixelSize: 11
                                opacity: 0.8
                                elide: Text.ElideRight
                            }
                        }
                        opacity: geste.fiche === modelData.fiche ? 0.35 : 1
                        // Clic : la fiche. Glisser (au doigt, après un appui
                        // long) : déplacer l'événement (mmail#175).
                        MouseArea {
                            id: zoneCase
                            anchors.fill: parent
                            cursorShape: geste.actif ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                            preventStealing: !agenda.tactile || geste.actif
                            property bool glisse: false
                            property point appui
                            onPressed: function(souris) { geste.presse(zoneCase, souris) }
                            onPositionChanged: function(souris) { geste.bouge(zoneCase, souris, caseHeure.modelData, false) }
                            onPressAndHold: function(souris) { geste.appuiLong(zoneCase, souris, caseHeure.modelData, false) }
                            onReleased: geste.finir()
                            onCanceled: geste.annuler()
                            onClicked: if (!glisse) agenda.montrerFiche(caseHeure.modelData.fiche)
                        }
                        // Poignée du bas : retailler, l'heure de fin seule.
                        MouseArea {
                            id: poignee
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            height: agenda.tactile ? 14 : 6
                            visible: caseHeure.f.modifiable && caseHeure.height >= 24
                            cursorShape: Qt.SizeVerCursor
                            preventStealing: !agenda.tactile || geste.actif
                            property bool glisse: false
                            property point appui
                            onPressed: function(souris) { geste.presse(poignee, souris) }
                            onPositionChanged: function(souris) { geste.bouge(poignee, souris, caseHeure.modelData, true) }
                            onPressAndHold: function(souris) { geste.appuiLong(poignee, souris, caseHeure.modelData, true) }
                            onReleased: geste.finir()
                            onCanceled: geste.annuler()
                            onClicked: if (!glisse) agenda.montrerFiche(caseHeure.modelData.fiche)
                        }
                    }
                }
                // L'heure courante, sur la colonne du jour.
                Repeater {
                    model: grille.nbJours
                    delegate: Rectangle {
                        required property int index
                        visible: agenda.donnees.jours[index].aujourdhui
                        x: grille.marge + index * grille.largeurJour
                        y: agenda.minutesMaintenant / 60 * grille.hh
                        width: grille.largeurJour
                        height: 2
                        color: "#d9534f"
                        Rectangle {
                            x: -4
                            y: -3
                            width: 8
                            height: 8
                            radius: 4
                            color: "#d9534f"
                        }
                    }
                }
            }
        }
    }

    // --- fiche d'un événement ------------------------------------------------------
    Popup {
        id: popupFiche
        property var f: ({})
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 480)
        modal: true
        focus: true
        padding: 16
        contentItem: ColumnLayout {
            spacing: 8
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Rectangle {
                    Layout.preferredWidth: 12
                    Layout.preferredHeight: 12
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 5
                    radius: 3
                    color: popupFiche.f.couleur || "transparent"
                }
                Label {
                    Layout.fillWidth: true
                    text: popupFiche.f.titre || ""
                    font.bold: true
                    font.pixelSize: 17
                    font.strikeout: popupFiche.f.annule || false
                    wrapMode: Text.Wrap
                }
            }
            Label {
                visible: popupFiche.f.annule || false
                text: qsTr("Annulé par l'organisateur")
                color: fenetre.couleurAlerte
            }
            Label {
                Layout.fillWidth: true
                text: popupFiche.f.quand || ""
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                visible: (popupFiche.f.lieu || "").length > 0
                text: qsTr("Lieu : %1").arg(popupFiche.f.lieu || "")
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: qsTr("Agenda : %1").arg(popupFiche.f.nomAgenda || "")
                opacity: 0.75
                wrapMode: Text.Wrap
            }
            ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(texteFiche.implicitHeight, 260)
                visible: (popupFiche.f.description || "").length > 0
                TextArea {
                    id: texteFiche
                    MenuSaisie {}
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextArea.Wrap
                    text: popupFiche.f.description || ""
                    background: null
                }
            }
            Label {
                Layout.fillWidth: true
                visible: (popupFiche.f.participants || []).length > 0
                wrapMode: Text.Wrap
                font.pixelSize: 12
                text: {
                    var f = popupFiche.f
                    if (!f.participants || f.participants.length === 0)
                        return ""
                    var o = f.organisateur || {}
                    var lignes = [qsTr("Organisateur : %1").arg(o.nom || o.adresse || "")]
                    var liste = f.participants.slice(0, 12).map(function(p) {
                        return (p.nom || p.adresse) + " (" + agenda.libelleReponse(p.statut) + ")"
                    })
                    lignes.push(qsTr("Participants : %1").arg(liste.join(", "))
                                + (f.participants.length > 12 ? qsTr(", et %1 autres").arg(f.participants.length - 12) : ""))
                    return lignes.join("\n")
                }
            }
            RowLayout {
                Layout.fillWidth: true
                visible: (popupFiche.f.maReponse || "").length > 0
                spacing: 6
                Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: qsTr("Votre réponse : %1").arg(agenda.libelleReponse(popupFiche.f.maReponse || ""))
                }
                Repeater {
                    model: [["ACCEPTED", qsTr("Accepter")], ["TENTATIVE", qsTr("Provisoire")], ["DECLINED", qsTr("Refuser")]]
                    delegate: Button {
                        required property var modelData
                        text: modelData[1]
                        highlighted: popupFiche.f.maReponse === modelData[0]
                        enabled: agenda.invitationsPossibles(popupFiche.f.agenda)
                        onClicked: agenda.repondre(popupFiche.f, modelData[0])
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                visible: !popupFiche.f.modifiable && (popupFiche.f.motif || "").length > 0
                text: qsTr("Non modifiable ici : %1.").arg(popupFiche.f.motif || "")
                wrapMode: Text.Wrap
                opacity: 0.75
                font.pixelSize: 12
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                // La réunion de visio du lieu (0.7.0) : en organisateur pour
                // la boîte qui l'organise, en invité sinon.
                Button {
                    id: boutonOuvrirVisio
                    objectName: "boutonOuvrirVisio"
                    readonly property string lien: agenda.lienVisio(popupFiche.f)
                    visible: lien.length > 0
                    text: qsTr("Ouvrir la visio")
                    onClicked: {
                        agenda.ouvrirVisio(popupFiche.f.agenda, popupFiche.f.lieu, agenda.organiseParLaBoite(popupFiche.f))
                        popupFiche.close()
                    }
                }
                Button {
                    visible: popupFiche.f.modifiable || false
                    text: qsTr("Modifier")
                    onClicked: agenda.demander("modifier", popupFiche.f)
                }
                Button {
                    visible: popupFiche.f.modifiable || false
                    text: qsTr("Supprimer")
                    onClicked: agenda.demander("supprimer", popupFiche.f)
                }
                Button {
                    text: qsTr("Fermer")
                    onClicked: popupFiche.close()
                }
            }
        }
    }

    // --- déplacer une réunion depuis la grille : confirmation (mmail#175) ----------
    // --- agenda d'un collègue ------------------------------------------------------
    Popup {
        id: popupCollegue
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 460)
        modal: true
        focus: true
        padding: 16
        function ouvrir() {
            champCollegue.text = ""
            choixCompteCollegue.currentIndex = 0
            open()
            champCollegue.forceActiveFocus()
        }
        function valider() {
            var c = agenda.comptesCollegues[Math.max(0, choixCompteCollegue.currentIndex)]
            if (!c || champCollegue.text.trim().length === 0)
                return
            if (agenda.ajouterCollegue(c.compte, champCollegue.text.trim()))
                close()
        }
        contentItem: ColumnLayout {
            spacing: 12
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.bold: true
                text: qsTr("Ajouter l'agenda d'un collègue")
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("L'adresse de sa boîte Microsoft 365. Son agenda se lit s'il vous en a donné la lecture dans Outlook ; il reste en lecture seule dans MMail.")
            }
            ComboBox {
                id: choixCompteCollegue
                Layout.fillWidth: true
                visible: agenda.comptesCollegues.length > 1
                model: agenda.comptesCollegues.map(function(c) { return c.adresse })
            }
            TextField {
                id: champCollegue
                objectName: "champAgendaCollegue"
                Layout.fillWidth: true
                placeholderText: qsTr("prenom@entreprise.fr")
                inputMethodHints: Qt.ImhEmailCharactersOnly | Qt.ImhNoAutoUppercase
                onAccepted: popupCollegue.valider()
            }
            Flow {
                Layout.fillWidth: true
                layoutDirection: Qt.RightToLeft
                spacing: 6
                Button {
                    text: qsTr("Annuler")
                    flat: true
                    onClicked: popupCollegue.close()
                }
                Button {
                    objectName: "boutonAjouterCollegue"
                    text: qsTr("Ajouter")
                    highlighted: true
                    enabled: champCollegue.text.trim().indexOf("@") > 0
                    onClicked: popupCollegue.valider()
                }
            }
        }
    }

    Popup {
        id: popupDeplacement
        property var f: ({})
        property string date: ""
        property int debut: 0
        property int fin: 0
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 460)
        modal: true
        focus: true
        padding: 16
        function demander(fiche, jour, de, a) {
            f = fiche
            date = jour
            debut = de
            fin = a
            open()
        }
        contentItem: ColumnLayout {
            spacing: 12
            Label {
                objectName: "texteDeplacement"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.bold: true
                text: qsTr("Déplacer « %1 » au %2, %3 – %4 ?").arg(popupDeplacement.f.titre || "")
                      .arg(agenda.jourLong(popupDeplacement.date))
                      .arg(agenda.heureMinutes(popupDeplacement.debut)).arg(agenda.heureMinutes(popupDeplacement.fin))
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Les participants recevront la nouvelle heure.")
            }
            Flow {
                Layout.fillWidth: true
                layoutDirection: Qt.RightToLeft
                spacing: 6
                Button {
                    text: qsTr("Annuler")
                    flat: true
                    onClicked: popupDeplacement.close()
                }
                Button {
                    objectName: "boutonDeplacer"
                    text: qsTr("Déplacer")
                    highlighted: true
                    onClicked: {
                        popupDeplacement.close()
                        agenda.deplacer(popupDeplacement.f, popupDeplacement.date, popupDeplacement.debut, popupDeplacement.fin, true)
                    }
                }
            }
        }
    }

    // --- portée d'une modification ou d'une suppression ----------------------------
    Popup {
        id: popupPortee
        property string action: ""
        property var f: ({})
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 460)
        modal: true
        focus: true
        padding: 16
        function choisir(serie) {
            close()
            if (action === "modifier")
                agenda.modifier(f, serie)
            else
                agenda.supprimer(f, serie)
        }
        contentItem: ColumnLayout {
            spacing: 12
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.bold: true
                text: popupPortee.action === "supprimer"
                      ? (popupPortee.f.repete ? qsTr("Supprimer « %1 » : cette occurrence, ou toute la série ?")
                                              : qsTr("Supprimer « %1 » ?")).arg(popupPortee.f.titre || "")
                      : qsTr("Modifier « %1 » : cette occurrence, ou toute la série ?").arg(popupPortee.f.titre || "")
            }
            Flow {
                Layout.fillWidth: true
                layoutDirection: Qt.RightToLeft
                spacing: 6
                Button {
                    text: qsTr("Annuler")
                    flat: true
                    onClicked: popupPortee.close()
                }
                Button {
                    visible: popupPortee.f.repete || false
                    text: qsTr("Toute la série")
                    onClicked: popupPortee.choisir(true)
                }
                Button {
                    visible: popupPortee.f.repete || false
                    text: qsTr("Cette occurrence")
                    onClicked: popupPortee.choisir(false)
                }
                Button {
                    visible: !(popupPortee.f.repete || false)
                    text: qsTr("Supprimer")
                    onClicked: popupPortee.choisir(true)
                }
            }
        }
    }

    // --- visio sans service : en faire la demande ------------------------------------
    // La boîte n'est pas hébergée par MMEDIA (ou c'est un agenda Microsoft
    // 365) : la visio n'y est pas comprise. « Faire la demande à MMEDIA »
    // prépare un message, que la personne relit et envoie elle-même.
    Popup {
        id: popupDemandeVisio
        property string adresse: ""
        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 32, 460)
        modal: true
        focus: true
        padding: 16
        contentItem: ColumnLayout {
            spacing: 12
            Label {
                Layout.fillWidth: true
                font.bold: true
                font.pixelSize: 15
                text: qsTr("Visio")
            }
            Label {
                objectName: "texteDemandeVisio"
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("La visio est comprise dans les boîtes de messagerie hébergées par MMEDIA. Le compte %1 n'en fait pas partie.")
                          .arg(popupDemandeVisio.adresse)
                      + "\n\n"
                      + qsTr("Pour en bénéficier, demandez-nous une boîte MMEDIA : MMail prépare le message, vous le relisez avant de l'envoyer.")
            }
            Flow {
                Layout.fillWidth: true
                layoutDirection: Qt.RightToLeft
                spacing: 6
                Button {
                    text: qsTr("Fermer")
                    flat: true
                    onClicked: popupDemandeVisio.close()
                }
                Button {
                    objectName: "boutonDemanderVisio"
                    text: qsTr("Faire la demande à MMEDIA")
                    highlighted: true
                    onClicked: {
                        popupDemandeVisio.close()
                        agenda.demanderVisio(popupDemandeVisio.adresse)
                    }
                }
            }
        }
    }

    // --- saisie d'un événement -----------------------------------------------------
    Popup {
        id: popupSaisie
        property var s: ({})
        property bool enCours: false
        property string erreur: ""
        // Début à l'ouverture ou au dernier changement : un nouveau début
        // décale la fin d'autant, comme dans Outlook.
        property var debutPrecedent: null
        readonly property var repetitions: [
            ["", qsTr("Ne se répète pas")], ["DAILY", qsTr("Chaque jour")],
            ["WEEKDAYS", qsTr("Chaque jour ouvré (lundi à vendredi)")], ["WEEKLY", qsTr("Chaque semaine")],
            ["MONTHLY", qsTr("Chaque mois")], ["YEARLY", qsTr("Chaque année")]
        ]
        readonly property var rappels: [
            [-1, qsTr("Aucun rappel")], [0, qsTr("À l'heure du début")], [5, qsTr("5 minutes avant")],
            [10, qsTr("10 minutes avant")], [15, qsTr("15 minutes avant")], [30, qsTr("30 minutes avant")],
            [60, qsTr("1 heure avant")], [120, qsTr("2 heures avant")], [1440, qsTr("1 jour avant")],
            [10080, qsTr("1 semaine avant")]
        ]
        property var choixRepetitions: repetitions
        property var choixRappels: rappels
        readonly property bool nouveau: !(s.objet > 0)
        readonly property bool occurrence: (s.occurrence || "").length > 0

        anchors.centerIn: Overlay.overlay
        width: Math.min(agenda.width - 24, 580)
        height: Math.min(agenda.height - 24, implicitHeight)
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape
        padding: 16

        // L'agenda où l'événement s'écrit : celui choisi pour un nouvel
        // événement, le sien sinon.
        readonly property int agendaChoisi: nouveau ? ((agenda.agendasModifiables()[choixAgenda.currentIndex] || {}).id || 0)
                                                    : (s.agenda || 0)
        // Participants proposés : le serveur de la boîte de l'agenda doit
        // distribuer les invitations, et une occurrence seule n'en change pas.
        readonly property bool reunionPossible: !occurrence && agenda.invitationsPossibles(agendaChoisi)
        // « Rejoindre maintenant » : enregistrer, puis ouvrir la réunion
        // (mmail#172).
        property bool rejoindreApres: false
        property string lieuEnregistre: ""
        // Une nouvelle réunion, ou celle que la boîte organise : la boîte en
        // est l'hôte.
        readonly property bool organiseeParLaBoite: nouveau || !s.organisateur
                                                    || s.organisateur.toLowerCase() === agenda.boiteDe(agendaChoisi).toLowerCase()
        // Lien de réunion du service dans « Lieu ».
        readonly property bool reunionDansLieu: serviceVisio.length > 0
                                                && agenda.boite.lienVisio(agendaChoisi, champLieu.text, false).length > 0
        // Rappel des participants après « Visio », tant que le champ est vide.
        property bool conseilParticipants: false
        // Visio posée pendant cette saisie (événement nouveau, ou lien ajouté),
        // sans participant : MMail avertit une fois avant d'enregistrer, le
        // curseur dans « Participants » ; enregistrer de nouveau confirme
        // (mmail#175, un oubli du 16/11).
        readonly property bool visioSansParticipant: reunionPossible && reunionDansLieu && organiseeParLaBoite
                                                     && champParticipants.text.trim().length === 0
                                                     && (nouveau || agenda.boite.lienVisio(agendaChoisi, s.lieu || "", false).length === 0)
        property bool sansParticipantSignale: false
        // Le serveur n'envoie pas d'invitation pour un événement passé (SOGo).
        readonly property bool passeAvecParticipants: {
            if (!reunionPossible || champParticipants.text.trim().length === 0)
                return false
            var fin = lireFin()
            return fin !== null && fin.getTime() < Date.now()
        }
        // Service de visio du compte de l'agenda ; sans lui, « Visio » invite
        // à en faire la demande.
        readonly property string serviceVisio: agenda.serviceVisio(agendaChoisi)

        // « Visio » : le lien d'une réunion dans « Lieu », et « Rejoindre la
        // visio » en tête de la description. Un lien du service déjà posé
        // reste : celui d'une réunion envoyée ne doit pas changer.
        function poserVisio() {
            if (serviceVisio.length === 0) {
                popupDemandeVisio.adresse = agenda.boiteDe(agendaChoisi)
                popupDemandeVisio.open()
                return
            }
            var r = agenda.boite.visioEvenement(agendaChoisi, champLieu.text, champDescription.text)
            if (r.length === 0) {
                erreur = qsTr("Lien de visio impossible : l'adresse du compte n'a pas de domaine utilisable.")
                return
            }
            var o = JSON.parse(r)
            champLieu.text = o.lieu
            champDescription.text = o.description
            erreur = ""
            if (reunionPossible && champParticipants.text.trim().length === 0) {
                conseilParticipants = true
                champParticipants.forceActiveFocus()
            }
        }

        // Enregistre l'événement, puis ouvre sa réunion (cf.
        // `onEvenementEnregistre`).
        function rejoindreMaintenant() {
            lieuEnregistre = champLieu.text
            rejoindreApres = true
            enregistrer()
            if (!enCours)
                rejoindreApres = false
        }

        function ouvrir(saisie) {
            s = saisie
            rejoindreApres = false
            conseilParticipants = false
            sansParticipantSignale = false
            champParticipants.text = (s.participants || []).join(", ")
            erreur = ""
            enCours = false
            champTitre.text = s.titre || ""
            champLieu.text = s.lieu || ""
            caseJournee.checked = s.journee
            champDebutJour.text = agenda.jjmmaaaa(s.debut)
            champFinJour.text = agenda.jjmmaaaa(s.fin)
            champDebutHeure.text = s.journee ? "09:00" : s.debut.substr(11, 5)
            champFinHeure.text = s.journee ? "10:00" : s.fin.substr(11, 5)
            var r = repetitions.slice()
            if (s.repetition === "AUTRE")
                r.push(["AUTRE", qsTr("Répétition personnalisée (conservée)")])
            choixRepetitions = r
            choixRepetition.currentIndex = Math.max(0, r.findIndex(function(x) { return x[0] === (s.repetition || "") }))
            champJusquAu.text = s.jusquAu ? agenda.jjmmaaaa(s.jusquAu) : ""
            var rp = rappels.slice()
            if (!rp.some(function(x) { return x[0] === s.rappel }))
                rp.push([s.rappel, qsTr("%1 minutes avant").arg(s.rappel)])
            choixRappels = rp
            choixRappel.currentIndex = Math.max(0, rp.findIndex(function(x) { return x[0] === s.rappel }))
            champDescription.text = s.description || ""
            var modifiables = agenda.agendasModifiables()
            choixAgenda.model = modifiables.map(function(a) { return a.nom + " — " + a.boite })
            choixAgenda.currentIndex = Math.max(0, modifiables.findIndex(function(a) { return a.id === s.agenda }))
            debutPrecedent = lireDebut()
            open()
            champTitre.forceActiveFocus()
        }

        // Texte d'un champ de date ou d'heure, remis en forme s'il se lit
        // (« 1711 », « 13h56 »…, cf. ChampDate et ChampHeure) : la touche
        // Entrée du titre enregistre sans quitter le champ.
        function texteDe(champ) {
            return champ.lire(champ.text) || champ.text
        }

        function lireDebut() {
            return agenda.lireDate(texteDe(champDebutJour), caseJournee.checked ? "00:00" : texteDe(champDebutHeure))
        }

        function lireFin() {
            return agenda.lireDate(texteDe(champFinJour), caseJournee.checked ? "00:00" : texteDe(champFinHeure))
        }

        // Le début a changé : la fin suit, durée gardée.
        function debutChange() {
            var debut = lireDebut()
            var fin = lireFin()
            if (debut && fin && debutPrecedent) {
                var nouvelle = new Date(fin.getTime() + (debut.getTime() - debutPrecedent.getTime()))
                champFinJour.text = agenda.jjmmaaaa(agenda.isoJour(nouvelle))
                if (!caseJournee.checked)
                    champFinHeure.text = agenda.isoHeure(nouvelle).substr(11, 5)
            }
            if (debut)
                debutPrecedent = debut
        }

        function enregistrer() {
            var debut = lireDebut()
            var fin = lireFin()
            if (!debut || !fin) {
                erreur = qsTr("Date ou heure illisible : jj/mm/aaaa et hh:mm.")
                return
            }
            var jusqua = null
            if (champJusquAu.visible && champJusquAu.text.trim().length > 0) {
                jusqua = agenda.lireDate(texteDe(champJusquAu), "00:00")
                if (!jusqua) {
                    erreur = qsTr("Dernier jour de la répétition illisible : jj/mm/aaaa.")
                    return
                }
            }
            if (visioSansParticipant && !sansParticipantSignale) {
                sansParticipantSignale = true
                conseilParticipants = true
                erreur = qsTr("Aucun participant : personne ne recevra l'invitation. Ajoutez-les, ou enregistrez de nouveau pour confirmer.")
                champParticipants.forceActiveFocus()
                return
            }
            var modifiables = agenda.agendasModifiables()
            var participants = null
            if (reunionPossible)
                participants = champParticipants.text.split(/[,;\n]/).map(function(t) { return t.trim() })
                                                     .filter(function(t) { return t.length > 0 })
            var saisie = {
                participants: participants,
                organisateur: s.organisateur || "",
                nomOrganisateur: s.nomOrganisateur || "",
                agenda: nouveau ? (modifiables.length > 0 ? modifiables[choixAgenda.currentIndex].id : 0) : s.agenda,
                objet: s.objet || 0,
                occurrence: s.occurrence || "",
                titre: champTitre.text,
                lieu: champLieu.text,
                description: champDescription.text,
                journee: caseJournee.checked,
                debut: caseJournee.checked ? agenda.isoJour(debut) : agenda.isoHeure(debut),
                fin: caseJournee.checked ? agenda.isoJour(fin) : agenda.isoHeure(fin),
                repetition: occurrence ? "" : choixRepetitions[choixRepetition.currentIndex][0],
                jusquAu: jusqua ? agenda.isoJour(jusqua) : "",
                rappel: choixRappels[choixRappel.currentIndex][0]
            }
            if (nouveau)
                reglagesAgenda.agendaParDefaut = saisie.agenda
            erreur = ""
            enCours = true
            agenda.ecritureEnCours = "saisie"
            agenda.boite.enregistrerEvenement(JSON.stringify(saisie))
        }

        contentItem: ColumnLayout {
            spacing: 10
            Label {
                Layout.fillWidth: true
                font.bold: true
                font.pixelSize: 17
                text: popupSaisie.nouveau ? qsTr("Nouvel événement")
                      : popupSaisie.occurrence ? qsTr("Modifier cette occurrence")
                      : (popupSaisie.s.repetition || "").length > 0 ? qsTr("Modifier la série") : qsTr("Modifier l'événement")
            }
            ScrollView {
                id: defileSaisie
                Layout.fillWidth: true
                Layout.fillHeight: true
                implicitHeight: grilleSaisie.implicitHeight
                contentWidth: availableWidth
                clip: true
                GridLayout {
                    id: grilleSaisie
                    width: defileSaisie.availableWidth
                    columns: agenda.compact ? 1 : 2
                    columnSpacing: 12
                    rowSpacing: 6

                    Label { text: qsTr("Titre") }
                    TextField {
                        id: champTitre
                        objectName: "champTitre"
                        MenuSaisie {}
                        Layout.fillWidth: true
                        placeholderText: qsTr("Objet de l'événement")
                        onAccepted: popupSaisie.enregistrer()
                    }
                    Label { text: qsTr("Lieu") }
                    RowLayout {
                        spacing: 6
                        Layout.fillWidth: true
                        TextField {
                            id: champLieu
                            objectName: "champLieu"
                            MenuSaisie {}
                            Layout.fillWidth: true
                        }
                        // Réunion sur le service de visio du compte (0.7.0) ;
                        // sans service, l'invitation à le demander à MMEDIA
                        // (choix du mainteneur, 12/11).
                        Button {
                            objectName: "boutonVisio"
                            visible: popupSaisie.agendaChoisi > 0
                            text: qsTr("Visio")
                            ToolTip.visible: hovered
                            ToolTip.delay: 500
                            ToolTip.text: popupSaisie.serviceVisio.length > 0
                                          ? qsTr("Ajouter un lien de réunion sur %1").arg(popupSaisie.serviceVisio)
                                          : qsTr("Visio : comprise avec les boîtes de messagerie MMEDIA")
                            onClicked: popupSaisie.poserVisio()
                        }
                        Button {
                            objectName: "boutonRejoindre"
                            visible: popupSaisie.reunionDansLieu
                            enabled: !popupSaisie.enCours
                            text: qsTr("Rejoindre maintenant")
                            ToolTip.visible: hovered
                            ToolTip.delay: 500
                            ToolTip.text: popupSaisie.organiseeParLaBoite
                                          ? qsTr("Enregistrer l'événement, puis ouvrir la réunion en hôte")
                                          : qsTr("Enregistrer l'événement, puis ouvrir la réunion")
                            onClicked: popupSaisie.rejoindreMaintenant()
                        }
                    }
                    Item {
                        visible: !agenda.compact
                        implicitWidth: 1
                        implicitHeight: 1
                    }
                    CheckBox {
                        id: caseJournee
                        text: qsTr("Journée entière")
                    }
                    // Dates et heures : saisie souple, molette, flèches, liste
                    // des heures et calendrier (mmail#175).
                    Label { text: qsTr("Début") }
                    RowLayout {
                        spacing: 6
                        ChampDate {
                            id: champDebutJour
                            objectName: "champDebutJour"
                            MenuSaisie {}
                            tactile: agenda.tactile
                            Layout.preferredWidth: 140
                            onValeurChangee: popupSaisie.debutChange()
                            onCalendrierDemande: popupCalendrier.ouvrirPour(champDebutJour)
                        }
                        ChampHeure {
                            id: champDebutHeure
                            objectName: "champDebutHeure"
                            MenuSaisie {}
                            tactile: agenda.tactile
                            visible: !caseJournee.checked
                            Layout.preferredWidth: agenda.tactile ? 110 : 96
                            onValeurChangee: popupSaisie.debutChange()
                        }
                    }
                    Label { text: caseJournee.checked ? qsTr("Dernier jour") : qsTr("Fin") }
                    RowLayout {
                        spacing: 6
                        ChampDate {
                            id: champFinJour
                            objectName: "champFinJour"
                            MenuSaisie {}
                            tactile: agenda.tactile
                            Layout.preferredWidth: 140
                            onCalendrierDemande: popupCalendrier.ouvrirPour(champFinJour)
                        }
                        ChampHeure {
                            id: champFinHeure
                            objectName: "champFinHeure"
                            MenuSaisie {}
                            tactile: agenda.tactile
                            visible: !caseJournee.checked
                            Layout.preferredWidth: agenda.tactile ? 110 : 96
                        }
                    }
                    Label {
                        visible: popupSaisie.nouveau
                        text: qsTr("Agenda")
                    }
                    ComboBox {
                        id: choixAgenda
                        visible: popupSaisie.nouveau
                        Layout.fillWidth: true
                    }
                    Label {
                        visible: !popupSaisie.occurrence
                        text: qsTr("Répétition")
                    }
                    ComboBox {
                        id: choixRepetition
                        visible: !popupSaisie.occurrence
                        Layout.fillWidth: true
                        model: popupSaisie.choixRepetitions.map(function(x) { return x[1] })
                    }
                    Label {
                        visible: champJusquAu.parent.visible
                        text: qsTr("Jusqu'au")
                    }
                    RowLayout {
                        visible: !popupSaisie.occurrence && choixRepetition.currentIndex > 0
                                 && popupSaisie.choixRepetitions[choixRepetition.currentIndex][0] !== "AUTRE"
                        spacing: 6
                        ChampDate {
                            id: champJusquAu
                            MenuSaisie {}
                            tactile: agenda.tactile
                            Layout.preferredWidth: 140
                            placeholderText: qsTr("sans fin")
                            onCalendrierDemande: popupCalendrier.ouvrirPour(champJusquAu)
                        }
                    }
                    Label {
                        visible: popupSaisie.reunionPossible
                        text: qsTr("Participants")
                    }
                    ColumnLayout {
                        visible: popupSaisie.reunionPossible
                        Layout.fillWidth: true
                        spacing: 0
                        TextField {
                            id: champParticipants
                            objectName: "champParticipants"
                            MenuSaisie {}
                            Layout.fillWidth: true
                            placeholderText: qsTr("adresses, séparées par des virgules")
                            // Propositions pour l'adresse en cours de saisie : la
                            // dernière de la liste.
                            property var propositions: []
                            onTextEdited: {
                                var dernier = text.split(/[,;]/).pop().trim()
                                propositions = dernier.length >= 2 ? JSON.parse(agenda.boite.adressesConnues(dernier)).slice(0, 6) : []
                                // Avertissement de la visio sans participant : levé
                                // dès qu'une adresse s'écrit.
                                if (popupSaisie.sansParticipantSignale && text.trim().length > 0)
                                    popupSaisie.erreur = ""
                            }
                            onActiveFocusChanged: if (!activeFocus) propositions = []
                        }
                        Repeater {
                            model: champParticipants.propositions
                            delegate: ItemDelegate {
                                required property var modelData
                                Layout.fillWidth: true
                                padding: 4
                                text: modelData.nom ? modelData.nom + " <" + modelData.adresse + ">" : modelData.adresse
                                onClicked: {
                                    var morceaux = champParticipants.text.split(/[,;]/)
                                    morceaux.pop()
                                    morceaux.push(" " + text)
                                    champParticipants.text = morceaux.map(function(m) { return m.trim() })
                                                                     .filter(function(m) { return m.length > 0 }).join(", ") + ", "
                                    champParticipants.propositions = []
                                    champParticipants.forceActiveFocus()
                                }
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            visible: champParticipants.text.trim().length > 0 && !popupSaisie.passeAvecParticipants
                            wrapMode: Text.Wrap
                            font.pixelSize: 11
                            opacity: 0.7
                            text: qsTr("Le serveur envoie les invitations, et leurs mises à jour, à l'enregistrement.")
                        }
                        Label {
                            objectName: "avertissementPasse"
                            Layout.fillWidth: true
                            visible: popupSaisie.passeAvecParticipants
                            wrapMode: Text.Wrap
                            font.pixelSize: 11
                            color: "#c62828"
                            text: qsTr("Événement passé : le serveur n'enverra pas d'invitation.")
                        }
                        Label {
                            objectName: "conseilParticipants"
                            Layout.fillWidth: true
                            visible: popupSaisie.conseilParticipants && champParticipants.text.trim().length === 0
                            wrapMode: Text.Wrap
                            font.pixelSize: 11
                            text: qsTr("Ajoutez les participants : ils recevront l'invitation avec le lien.")
                        }
                    }
                    Label { text: qsTr("Rappel") }
                    ComboBox {
                        id: choixRappel
                        Layout.fillWidth: true
                        model: popupSaisie.choixRappels.map(function(x) { return x[1] })
                    }
                    Label {
                        Layout.alignment: Qt.AlignTop
                        text: qsTr("Description")
                    }
                    TextArea {
                        id: champDescription
                        objectName: "champDescription"
                        MenuSaisie {}
                        Layout.fillWidth: true
                        Layout.preferredHeight: 110
                        wrapMode: TextArea.Wrap
                        selectByMouse: true
                        // Certains styles n'en dessinent pas le cadre : sans lui,
                        // la zone ne se voit pas.
                        background: Rectangle {
                            color: agenda.palette.base
                            border.width: 1
                            border.color: champDescription.activeFocus ? agenda.accent : agenda.palette.mid
                            radius: 2
                        }
                    }
                }
            }
            Label {
                Layout.fillWidth: true
                visible: popupSaisie.erreur.length > 0
                text: popupSaisie.erreur
                color: fenetre.couleurAlerte
                wrapMode: Text.Wrap
            }
            RowLayout {
                Layout.fillWidth: true
                BusyIndicator {
                    running: popupSaisie.enCours
                    visible: running
                    Layout.preferredHeight: 28
                    Layout.preferredWidth: 28
                }
                Item { Layout.fillWidth: true }
                Button {
                    text: qsTr("Annuler")
                    flat: true
                    onClicked: popupSaisie.close()
                }
                Button {
                    objectName: "boutonEnregistrerEvenement"
                    text: qsTr("Enregistrer")
                    enabled: !popupSaisie.enCours
                    highlighted: true
                    onClicked: popupSaisie.enregistrer()
                }
            }
        }
    }

    // Petit calendrier pour choisir une date dans le formulaire.
    Popup {
        id: popupCalendrier
        property var cible: null
        property date mois: new Date()
        padding: 8
        focus: true
        function ouvrirPour(champ) {
            cible = champ
            mois = agenda.lireDate(champ.lire ? champ.lire(champ.text) || champ.text : champ.text, "00:00") || new Date()
            var point = champ.mapToItem(agenda, 0, champ.height)
            x = Math.max(0, Math.min(agenda.width - 260, point.x))
            y = Math.max(0, Math.min(agenda.height - 260, point.y))
            open()
        }
        function choisir(annee, moisChoisi, jourChoisi) {
            cible.text = agenda.deuxChiffres(jourChoisi) + "/" + agenda.deuxChiffres(moisChoisi + 1) + "/" + annee
            if (cible === champDebutJour)
                popupSaisie.debutChange()
            close()
        }
        contentItem: ColumnLayout {
            RowLayout {
                Layout.fillWidth: true
                ToolButton {
                    text: "‹"
                    onClicked: popupCalendrier.mois = new Date(popupCalendrier.mois.getFullYear(), popupCalendrier.mois.getMonth() - 1, 1)
                }
                Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    font.bold: true
                    text: {
                        var t = Qt.locale("fr_FR").standaloneMonthName(popupCalendrier.mois.getMonth(), Locale.LongFormat)
                        return t.charAt(0).toUpperCase() + t.slice(1) + " " + popupCalendrier.mois.getFullYear()
                    }
                }
                ToolButton {
                    text: "›"
                    onClicked: popupCalendrier.mois = new Date(popupCalendrier.mois.getFullYear(), popupCalendrier.mois.getMonth() + 1, 1)
                }
            }
            DayOfWeekRow {
                Layout.fillWidth: true
                locale: Qt.locale("fr_FR")
                delegate: Label {
                    required property string shortName
                    text: shortName.charAt(0).toUpperCase()
                    horizontalAlignment: Text.AlignHCenter
                    opacity: 0.6
                    font.pixelSize: 11
                }
            }
            MonthGrid {
                id: grilleCalendrier
                Layout.preferredWidth: 240
                month: popupCalendrier.mois.getMonth()
                year: popupCalendrier.mois.getFullYear()
                locale: Qt.locale("fr_FR")
                delegate: Label {
                    required property var model
                    text: model.day
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    opacity: model.month === grilleCalendrier.month ? 1 : 0.4
                    font.bold: model.today
                    MouseArea {
                        anchors.fill: parent
                        onClicked: popupCalendrier.choisir(parent.model.year, parent.model.month, parent.model.day)
                    }
                }
            }
        }
    }
}
