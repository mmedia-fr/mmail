// SPDX-License-Identifier: GPL-3.0-or-later
// Fenêtre principale de MMail : arborescence, liste des messages, message ;
// et l'agenda (cf. Agenda.qml), à la place des trois volets.
//
// Trois volets côte à côte, dans l'ordre de lecture d'Outlook, qui sert de
// référence de conception (décision 1) : l'arborescence tient un seul volet à
// gauche, tous comptes confondus (décision 2), la rubrique Favoris au-dessus
// (décision 3). Un message se déplace vers n'importe quel dossier de n'importe
// quelle boîte, par glisser-déposer ou par menu (décisions 5 et 12).
//
// Sur un écran étroit — un téléphone —, un seul volet à la fois, et le retour
// arrière remonte d'un cran.
//
// Écrit pour Qt 6.4, comme MMdedit : ce qui s'y compile passe aussi sur le
// Qt 6.8 de l'intégration continue.
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Window
import Qt.labs.settings
import fr.mmedia.mmail
import fr.mmedia.mmail.natif

ApplicationWindow {
    id: fenetre

    width: 1280
    height: 800
    visible: true
    title: boite.dossierCourant.length > 0
           ? nomLogiciel + " — " + libelleCourant()
           : nomLogiciel

    Socle { id: socle }
    // Envois différés : chaque minute, les messages arrivés à échéance partent.
    Timer {
        interval: 60000
        running: true
        repeat: true
        onTriggered: boite.envoyerDifferes()
    }
    Boite {
        id: boite
        delaiLu: reglages.delaiLu
    }
    // Configuration automatique du serveur, et lien de configuration.
    Configuration {
        id: configuration
        onServeurDecouvert: function(adresse, hote) { fenetre.serveurDecouvert(adresse, hote) }
        onLienLu: function(contenu) { fenetre.appliquerLien(contenu) }
        onLienEchoue: function(message) {
            var lien = fenetre.lienEnCours
            fenetre.lienEnCours = ""
            dlgLien.ouvrir(lien, qsTr("Ce lien n'a pas pu être lu — %1").arg(message))
        }
    }
    // Mise à jour assistée (demande du mainteneur du 10/10) : une version plus
    // récente se propose — l'installer maintenant, à la fermeture de MMail, ou
    // jamais. Le paquet est téléchargé et contrôlé par le noyau, installé par le
    // programme une fois MMail fermé (cf. cpp/installeur.h).
    MiseAJour {
        id: miseAJour
        onDisponible: function(version, page) { fenetre.versionDisponible(version, page) }
        onProgression: function(version, pourcent) {
            fenetre.progressionMiseAJour = pourcent
            if (fenetre.essai && fenetre.essai.scenario.indexOf("mise-a-jour") === 0 && pourcent >= 30
                    && !fenetre.essai.bandeauTelechargement) {
                fenetre.essai.bandeauTelechargement = true
                fenetre.capturerBandeauVersion("telechargement")
            }
        }
        onPrete: function(version, fichier) { fenetre.miseAJourPrete(version, fichier) }
        onEchec: function(version, message) { fenetre.miseAJourEchouee(version, message) }
    }
    Installeur { id: installeur }
    // Choix fait pour une version : « maintenant », « fermeture » ou « jamais ».
    // Une version plus récente se propose de nouveau.
    // Recherche des nouvelles versions (0.8.0) : réglage de l'utilisateur,
    // activé par défaut ; « AvisVersion » à 0 la coupe pour la machine (cf.
    // ConnexionsAutomatiques.qml).
    Settings {
        id: reglagesMiseAJour
        category: "miseAJour"
        property string version: ""
        property string choix: ""
        property bool automatique: true
    }

    // Position et taille des fenêtres, d'une ouverture à l'autre (demande
    // d'un utilisateur, 06/11) : la principale, celles de rédaction et celles
    // de message, chacune en JSON {x, y, l, h, max}.
    Settings {
        id: reglagesFenetres
        category: "fenetres"
        property string principale: ""
        property string redaction: ""
        property string message: ""
        // Fenêtre de l'agenda à part (0.8.1). Toute clé passée à
        // noterGeometrie() doit être déclarée ici : écrire une clé absente
        // lève une erreur, qui interrompait le rattachement de l'agenda
        // (0.8.3).
        property string agenda: ""
    }

    // Sous Android, et dans les scénarios d'essai (tailles imposées), rien
    // n'est gardé — sauf par le scénario « fenetres », qui l'éprouve.
    property bool geometriesGardees: Qt.platform.os !== "android" && !tactile
        && (identifiantsEssai.scenario || "").length === 0 && (identifiantsEssai.hote || "").length === 0

    function geometrieConnue(genre) {
        try {
            return JSON.parse(reglagesFenetres[genre] || "{}")
        } catch (e) {
            return {}
        }
    }

    // La barre de titre d'une fenêtre à cette place serait-elle visible, au
    // moins en partie, sur l'un des écrans ? Un écran débranché depuis ne doit
    // pas emporter la fenêtre hors de vue.
    function placeVisible(g) {
        var ecrans = Qt.application.screens
        for (var i = 0; i < ecrans.length; ++i) {
            var e = ecrans[i]
            var gauche = Math.max(g.x, e.virtualX)
            var droite = Math.min(g.x + g.l, e.virtualX + e.width)
            var haut = Math.max(g.y, e.virtualY)
            var bas = Math.min(g.y + 40, e.virtualY + e.height)
            if (droite - gauche >= 120 && bas - haut >= 20)
                return true
        }
        return false
    }

    // Rend à la fenêtre `fen` la place et la taille gardées pour son genre ;
    // sa taille seule si la place n'est plus visible.
    function poserGeometrie(fen, genre) {
        if (!geometriesGardees)
            return
        var g = geometrieConnue(genre)
        if (!(g.l > 0 && g.h > 0))
            return
        fen.width = Math.max(fen.minimumWidth, g.l)
        fen.height = Math.max(fen.minimumHeight, g.h)
        if (typeof g.x === "number" && typeof g.y === "number" && placeVisible(g)) {
            fen.x = g.x
            fen.y = g.y
        }
        if (g.max)
            fen.visibility = Window.Maximized
    }

    // Garde la place et la taille de `fen` : agrandie, la taille d'avant
    // l'agrandissement reste celle qu'on retrouvera en la rétablissant.
    function noterGeometrie(fen, genre) {
        if (!geometriesGardees)
            return
        var g = geometrieConnue(genre)
        if (fen.visibility === Window.Maximized) {
            g.max = true
        } else if (fen.visibility === Window.Windowed) {
            g = { x: fen.x, y: fen.y, l: fen.width, h: fen.height, max: false }
        } else {
            return
        }
        reglagesFenetres[genre] = JSON.stringify(g)
    }

    // La fenêtre principale se note au fil des changements, un instant après
    // le dernier : elle n'a pas toujours l'occasion de se fermer proprement
    // (arrêt du poste).
    property bool geometriePosee: false
    Timer {
        id: minuteurGeometrie
        interval: 800
        onTriggered: fenetre.noterGeometrie(fenetre, "principale")
    }
    onXChanged: if (geometriePosee) minuteurGeometrie.restart()
    onYChanged: if (geometriePosee) minuteurGeometrie.restart()
    onWidthChanged: if (geometriePosee) minuteurGeometrie.restart()
    onHeightChanged: if (geometriePosee) minuteurGeometrie.restart()
    onVisibilityChanged: if (geometriePosee) minuteurGeometrie.restart()
    // Avis de nouvelle version (une fois par jour) et sauvegarde automatique
    // de la configuration (chaque minute où elle a changé) : les deux
    // connexions que MMail ouvre de lui-même, chacune sous son réglage (menu
    // « Réglages ») et coupable pour la machine (0.8.0, cf.
    // ConnexionsAutomatiques.qml et CONFIDENTIALITE.md).
    ConnexionsAutomatiques { id: connexionsAuto }
    PressePapier { id: pressePapier }
    Lanceur { id: lanceur }
    Pastille { id: pastille }
    // Notification du nouveau courrier (0.6.2 ; Windows et Linux) : un clic
    // ramène la fenêtre au premier plan, sur « Toutes les BàL ».
    // Relève et notifications en arrière-plan sous Android (0.7.0) : la tâche
    // du système est programmée à l'ouverture du profil.
    Releve {
        id: releve
    }
    // Sous Android (0.7.0) : connexion Microsoft et Google par le système
    // (MSAL, services Google), cf. cpp/connexion_android.h. L'issue revient ici
    // en JSON, et le noyau enregistre le compte comme au retour du navigateur.
    ConnexionAndroid {
        id: connexionAndroid
        onTermine: function(issue) {
            var lue = boite.terminerAndroid(issue)
            // Au journal d'Android (essai de la CI) : le genre de l'issue, pas son contenu.
            console.info("connexion Android : issue " + (lue ? "lue par le noyau" : "illisible"))
            if (!lue)
                messageEtat.texte = qsTr("Retour de connexion illisible : recommencez l'ajout du compte.")
        }
    }

    Notifieur {
        id: notifieur
        onActive: {
            if (fenetre.visibility === Window.Minimized || !fenetre.visible)
                fenetre.showNormal()
            fenetre.raise()
            fenetre.requestActivate()
            fenetre.ouvrirBoitesUnifiees()
        }
    }
    // Non-lus des boîtes de réception de tous les comptes : la pastille de
    // l'icône de la barre des tâches, le bouton « Toutes les BàL ».
    property int nonLusReceptions: 0
    onNonLusReceptionsChanged: pastille.poser(fenetre, nonLusReceptions)

    // Logiciel choisi pour ouvrir les pièces jointes, par extension (décision
    // 9) : { "pdf": "C:/…/Acrobat.exe" }, en JSON. Sur ce poste seulement.
    Settings {
        id: reglagesPieces
        category: "pieces"
        property string logiciels: "{}"
        // Dernier dossier où une pièce jointe a été enregistrée (adresse
        // file:///), proposé à l'enregistrement suivant.
        property string dernierDossier: ""
    }
    // « Ouvrir avec… » d'une seule fois : { extension, programme }, repris
    // quand le noyau a écrit la pièce.
    property var ouvertureAvec: null
    ReglePressePapier { id: reglePresse }

    Settings {
        id: reglagesEdition
        category: "edition"
        // Comme dans MMdedit : toute sélection faite dans un message part au
        // presse-papier, sauf ce qu'un autre logiciel vient d'y déposer.
        property bool copieAuto: true
    }

    // Android : Qt montre la barre d'Android (Copier, Tout sélectionner) tant
    // qu'un texte en lecture seule garde le focus et une sélection, et ne la
    // retire sur aucune autre demande (qandroidinputcontext.cpp, Qt 6.8). Un
    // toucher n'importe où dans la fenêtre — le corps du message comme la
    // liste, dont les lignes ne prennent pas le focus — retire donc la
    // sélection, et la barre avec. Gestionnaire passif : il voit le toucher
    // sans le prendre à l'élément touché. L'appui long n'est pas un toucher.
    TapHandler {
        id: androidSansSelection
        parent: fenetre.contentItem
        enabled: Qt.platform.os === "android" && colonneLecture.vueCorps.selectedText.length > 0
        acceptedDevices: PointerDevice.TouchScreen
        gesturePolicy: TapHandler.DragThreshold
        onTapped: colonneLecture.deselectionner()
    }
    readonly property string noyau: socle.noyau
    // Comptes du profil, pour le menu « Comptes » : { compte, adresse, hote,
    // partagees } — ces dernières, les adresses des boîtes partagées que le
    // serveur montre au compte (0.6.8).
    property var comptesConnus: []
    // Adresses proposées dans le champ « De » : celle de chaque compte, puis
    // ses autres adresses d'envoi — { compte, adresse, compteAdresse }.
    readonly property var expediteursConnus: {
        var saisies = reglagesRedaction.adressesEnvoi // relu quand elles changent
        var liste = []
        for (var i = 0; i < comptesConnus.length; ++i) {
            var c = comptesConnus[i]
            liste.push({ compte: c.compte, adresse: c.adresse, compteAdresse: c.adresse })
            var autres = autresAdressesDe(c)
            for (var k = 0; k < autres.length; ++k)
                liste.push({ compte: c.compte, adresse: autres[k], compteAdresse: c.adresse })
        }
        return liste
    }
    // Rédactions gardées sur le poste par une session précédente.
    property var redactionsRetrouvees: []
    // Lien de configuration en cours de lecture, rendu au dialogue s'il échoue.
    property string lienEnCours: ""
    // Rôle SPECIAL-USE du dossier ouvert : « Drafts » change le double clic.
    property string roleCourant: ""
    // Dossier dont les messages se reprennent plutôt qu'on n'y répond :
    // brouillons, envois différés.
    readonly property bool dossierDeReprise: roleCourant === "Drafts" || roleCourant === "Differe"
    // Éléments envoyés et brouillons : l'expéditeur y est partout soi-même, la
    // recherche y regarde les destinataires à sa place (cf. le noyau,
    // `dossiers_d_envoi`).
    readonly property bool dossierDEnvoi: roleCourant === "Sent" || roleCourant === "Drafts"
    // Importance du message affiché, et adresse qui demande une confirmation
    // de lecture (vide si aucune, ou déjà répondu).
    property int importanceCourante: 0
    // Catégories du message affiché (0.6.15), en tête du volet de lecture :
    // [{motCle, nom, couleur}] (cf. majCategoriesAffichees).
    property var categoriesAffichees: []
    property string confirmationDemandee: ""
    // Rédactions ouvertes : jeton → contenu de la fenêtre de rédaction.
    property int compteurRedactions: 0
    property var redactions: ({})

    // Un seul volet à la fois sous cette largeur : 0 arborescence, 1 liste,
    // 2 message.
    readonly property bool compact: width < 760
    // Vue tactile (décision 32) : celle d'Android, qui suit les usages du
    // système — menus au point d'appui, ni raccourcis clavier ni agenda. À
    // distinguer de la vue compacte, qui ne dit que la largeur : une fenêtre
    // étroite sur le bureau reste à la souris et au clavier.
    readonly property bool tactile: Qt.platform.os === "android" || identifiantsEssai.tactile === true
    property int vue: 0
    // « courrier » ou « agenda » : ce qu'occupe la fenêtre sous la barre
    // d'outils.
    property string module: "courrier"

    // Sélection de la liste : uid → vrai. Réaffectée à chaque changement pour
    // que les liaisons qui la lisent soient réévaluées.
    property var selection: ({})
    property int ancre: -1
    property int uidCourant: 0
    /// Adresse de l'expéditeur du message affiché (« Copier l'adresse » de l'en-tête).
    property string adresseAffichee: ""
    // En-tête complet du message affiché (0.6.21) : {de, a, cc, date}, chaque
    // liste « Nom <adresse> ; … » (cf. `index::entete_affichable`). Vide tant
    // que le message n'est pas arrivé ; le volet de lecture en tire À et Cc.
    property var enteteCourant: ({})
    // Invitation, réponse ou annulation portée par le message affiché (cf.
    // `Boite.invitationRecue`) ; et la réponse en cours d'envoi.
    property var invitation: ({})
    property string reponseInvitation: ""
    onUidCourantChanged: {
        invitation = ({})
        piecesPretes = ({})
        majCategoriesAffichees()
    }
    property bool sourceVisible: false
    // Messages retirés de la liste en attendant la fin de leur déplacement :
    // l'interface reflète le tri tout de suite, le serveur suit (décision 16).
    property var enDeplacement: ({})
    // Recherche dans le dossier ouvert : le texte cherché (vide hors recherche),
    // et les UID que le serveur a trouvés dans le texte des messages.
    property string recherche: ""
    property var uidsServeur: []
    // Recherche dans toutes les boîtes : ses résultats remplissent la liste,
    // chacun avec son dossier. Le noyau suit le dossier du résultat choisi —
    // lecture, réponse, déplacement visent le bon —, et la sélection y est
    // simple : deux boîtes peuvent donner le même UID. On revient au dossier
    // d'avant en sortant de la recherche.
    property bool rechercheGlobale: false
    // … et ce que le serveur y trouve, dossier par dossier, dans le texte des
    // messages : « compte\nchemin » → UID, rangés dans l'index par le noyau.
    // `dossiersPartout` : dossiers à interroger, `dossiersFaits` : ceux qui
    // ont répondu. La liste s'arrête à `resultatsMax` lignes, les plus
    // récentes : au-delà, l'affichage ralentirait sans rien apprendre.
    property var trouvesPartout: ({})
    property int dossiersPartout: 0
    property int dossiersFaits: 0
    // … et ceux où le serveur n'a pas fini de chercher (0.6.16) : { nom, motif }.
    property var inachevesPartout: []
    readonly property int resultatsMax: 1000
    property bool resultatsTronques: false
    // « Trier par » (cf. TriMessages.qml) : les tris proposés et celui en
    // vigueur, pour la liste d'un dossier, une recherche ou Toutes les BàL.
    readonly property var trisListe: triMessages.tris
    readonly property string triListe: triMessages.cle
    property string cleChoisie: ""
    property var dossierAvantRecherche: null
    // Recherche en cours dans une seule boîte, tous ses dossiers (0.8.3) : son
    // compte ; 0 pour toutes les boîtes. Non lus seulement (0.8.2).
    property int rechercheCompte: 0
    // … et le dossier d'où l'on part, qui dit quelle boîte du compte : la
    // personnelle, ou la boîte partagée qui le contient (0.6.45).
    property string rechercheChemin: ""
    property bool rechercheNonLus: false
    // « Non lus » coché, champ vide : la liste ne garde que les non-lus de la
    // portée choisie, sans texte à chercher. Cocher la case sans rien taper ne
    // faisait rien.
    property bool rechercheNonLusSeuls: false
    // En recherche : un texte cherché, ou les non-lus seuls.
    readonly property bool enRecherche: recherche.length > 0 || rechercheNonLusSeuls
    // Non-lus déjà montrés par la recherche en cours : lus depuis, ils y
    // restent jusqu'à ce qu'on la quitte ou la relance, comme dans Outlook —
    // la liste ne se dérobe pas sous la lecture.
    property var nonLusMontres: ({})
    // Recherche en cours sur l'objet et l'expéditeur seulement (0.6.38) — sur
    // l'objet et les destinataires dans les éléments envoyés et les
    // brouillons.
    property bool rechercheObjetSeul: false
    // Boîte de réception unifiée (« toutes les BàL », demande du mainteneur du
    // 08/10) : les réceptions de tous les comptes en une liste, sur le même
    // modèle — chaque message avec son compte, le noyau sur le dossier du
    // message choisi, sélection simple. Une recherche lancée depuis elle y
    // ramène quand on la quitte.
    property bool vueUnifiee: false
    property bool unifieeAvantRecherche: false
    readonly property bool listeMulti: rechercheGlobale || vueUnifiee
    /// Vue Courrier affichée : les raccourcis du courrier n'agissent pas dans
    /// l'Agenda (Suppr y aurait mis à la corbeille les messages restés choisis
    /// dans le courrier masqué).
    readonly property bool courrierActif: module !== "agenda"
    // Version plus récente publiée, et sa page ; vide sinon.
    property string versionNouvelle: ""
    property string pageVersion: ""
    // Destinataire de « Envoyer une suggestion… » (menu « ? »).
    readonly property string adresseSuggestions: "suggestions.mmail@mmedia.fr"
    // Destinataire d'une demande de boîte MMEDIA, pour la visio (0.7.0).
    readonly property string adresseDemandeVisio: "contact@mmedia.fr"
    // Bandeau de mise à jour : "" (caché), "proposee", "telechargement",
    // "prete" ou "echec".
    property string etatMiseAJour: ""
    property int progressionMiseAJour: 0
    property string fichierMiseAJour: ""
    property string erreurMiseAJour: ""
    // Paquet que cette copie sait installer seule (« setup », « appimage ») ;
    // vide : la page de la version s'ouvre, comme avant la 0.5.8.
    readonly property string genreMiseAJour: installeur.genre()
    property int deplacementsEnVol: 0
    // Cumul des messages effacés par « Vider les corbeilles » (un compte par
    // signal), remis à zéro à chaque lancement.
    property int messagesVides: 0
    // Pièces jointes du message affiché, telles que le noyau les rend.
    property var pieces: []
    // Le message affiché est du HTML assaini par le noyau, rendu en texte
    // riche ; `htmlAffiche` le garde tel quel, avant la mise à l'échelle des
    // polices par le zoom de la colonne.
    property bool corpsHtml: false
    property string htmlAffiche: ""
    // Images distantes du message affiché laissées de côté.
    property int imagesBloquees: 0
    // Message dont les images distantes sont déjà demandées pour cet
    // affichage (« compte|dossier|uid ») : une seule demande d'office (0.6.24).
    property string imagesAutoPour: ""
    // Message affiché avec ses images distantes déjà demandées : celles qui
    // manquent encore n'ont pas pu venir (cf. texteImagesBloquees).
    property string imagesTenteesPour: ""
    // Lien survolé dans le message : son adresse s'affiche dans la barre
    // d'information, comme dans un navigateur — un lien trompeur s'y voit.
    property string lienSurvole: ""
    // Ce que l'on glisse en ce moment (dossier ou messages) : l'arborescence,
    // où sont toutes les cibles de dépôt, défile quand il approche de son bord.
    property var glisse: null
    // Rang du message affiché dans la liste : le retrouver par son UID
    // parcourait toute la liste à chaque changement de message.
    property int indexCourant: -1
    // Rédaction qui a reçu le focus en dernier : cible de « Joindre au
    // message en cours ».
    property string redactionActive: ""
    // Rédaction qui attend une pièce jointe en cours d'écriture (« nouveau »
    // pour en ouvrir une).
    property string pieceCible: ""
    // Pièces du message affiché déjà écrites sur le disque pour être copiées
    // ou glissées (0.6.45) : clé de `clePiece` → adresse `file:` ; et celle
    // qu'on attend. Vidées d'un message à l'autre.
    property var piecesPretes: ({})
    property string piecePreparee: ""
    // Fond de la rubrique Favoris : un cran plus soutenu que celui des
    // comptes, pour qu'elle s'en détache (retour du mainteneur, 01/10).
    readonly property color fondFavoris: palette.base.hslLightness > 0.5
            ? Qt.tint(Qt.darker(palette.base, 1.07), Qt.rgba(accent.r, accent.g, accent.b, 0.10))
            : Qt.tint(palette.base, Qt.rgba(1, 1, 1, 0.08))

    // Rédaction : identité de chaque compte, en JSON (adresse → {nom,
    // sigNouveaux, sigReponses}, plus sa signature d'avant la 0.6.18 en
    // miroir — signature, html, nouveaux, reponses) ; bibliothèque des
    // signatures nommées (0.6.18), en JSON ([{id, nom, signature, html}]) ;
    // mise en forme par défaut.
    // Autres adresses d'envoi saisies pour chaque compte (0.6.7) — alias,
    // boîtes partagées que le serveur ne montre pas —, en JSON (adresse du
    // compte → [adresses]) ; chacune peut avoir son identité, comme les
    // boîtes partagées reconnues d'office (0.6.8).
    Settings {
        id: reglagesRedaction
        category: "redaction"
        property string identites: "{}"
        property string signatures: "[]"
        property string adressesEnvoi: "{}"
        // Correcteur d'orthographe (0.6.36) : actif, et les mots ajoutés au
        // dictionnaire, un par ligne — ils suivent la sauvegarde.
        property bool orthographe: true
        property string motsAjoutes: ""
    }

    // Correcteur d'orthographe de la rédaction (0.6.36, cf. orthographe.rs et
    // cpp/correcteur.h) : le dictionnaire se lit dès le lancement, dans un fil
    // à part.
    // Identifiant distinct du nom de la propriété « orthographe » du
    // Correcteur : « orthographe: orthographe » s'y lierait à elle-même.
    Orthographe {
        id: dictionnaire
        Component.onCompleted: {
            poserAjoutes(reglagesRedaction.motsAjoutes)
            precharger()
        }
    }

    function suggestionsOrthographe(mot) {
        try {
            return JSON.parse(dictionnaire.suggestions(mot))
        } catch (e) {
            return []
        }
    }

    /// « Ajouter au dictionnaire » : le mot n'est plus souligné, dans aucune
    /// rédaction ouverte.
    function ajouterAuDictionnaire(mot) {
        var liste = reglagesRedaction.motsAjoutes.split("\n").filter(function(m) { return m.length > 0 })
        if (liste.indexOf(mot) < 0)
            liste.push(mot)
        reglagesRedaction.motsAjoutes = liste.join("\n")
        dictionnaire.poserAjoutes(reglagesRedaction.motsAjoutes)
        for (var jeton in redactions)
            if (redactions[jeton])
                redactions[jeton].rafraichirOrthographe()
    }

    // Sauvegarde de la configuration (0.5.10) : elle part chiffrée chez le
    // service de M-Media (cf. le module `sauvegarde` du noyau) ; sur un poste
    // neuf, le premier compte ajouté la retrouve.
    Settings {
        id: reglagesSauvegarde
        category: "sauvegarde"
        // Numéro de ce poste chez le service, tiré à la première sauvegarde.
        property string poste: ""
        // Empreinte et date (ms) de la dernière sauvegarde faite.
        property string empreinte: ""
        property real date: 0
        // Profil parti de zéro : le premier compte connecté cherche une
        // sauvegarde à reprendre, et rien ne se sauvegarde avant.
        property bool aChercher: false
        // Sauvegarde automatique (menu « Réglages », 0.8.0) : activée par
        // défaut ; « SauvegardeAutomatique » à 0 la coupe pour la machine (cf.
        // ConnexionsAutomatiques.qml). L'installation pour un seul
        // utilisateur, case décochée, pose ce réglage à faux.
        property bool automatique: true
    }
    property bool rechercheSauvegarde: false
    property bool rechercheManuelle: false
    property bool sauvegardeDemandee: false
    // Sauvegardes proposées à la restauration : cf. `sauvegardesTrouvees`.
    property var sauvegardesProposees: []

    Settings {
        id: reglages
        category: "interface"
        property bool afficherMasques: false
        // Case « Objet et expéditeur seulement » de la recherche (0.6.38).
        property bool rechercheObjetSeul: false
        property bool memoriser: true
        property real largeurArborescence: 260
        property real largeurListe: 420
        // Zoom propre à chaque colonne, 1 = taille de l'apparence.
        property real zoomArborescence: 1
        property real zoomListe: 1
        property real zoomMessage: 1
        // Dernières recherches, la plus récente d'abord (JSON).
        property string historiqueRecherches: "[]"
        // Notification du nouveau courrier, fenêtre au second plan (0.6.2).
        property bool notifications: true
        // Marquage « lu » d'un message affiché : 0 à l'affichage, N secondes
        // après, -1 jamais (0.6.9, cf. Boite.delaiLu).
        property int delaiLu: 0
        // Majuscule en début de phrase dans la rédaction (0.6.12).
        property bool majusculeAuto: true
        // Double-clic sur un message (0.6.16) : « message », l'ouvrir dans sa
        // fenêtre, comme Outlook ; « reponse », ouvrir une réponse.
        property string doubleClic: "message"
        // Marges du corps d'un message, à gauche et à droite (0.6.23), en
        // haut et en bas aussi (0.6.27, demande du mainteneur du 29/10) :
        // « aucune », au ras du volet comme jusqu'ici, « etroites » ou
        // « larges » (cf. fenetre.margeMessage).
        property string margesMessage: "aucune"
        // Expéditeurs dont les images distantes se téléchargent d'office
        // (0.6.24) : adresses en minuscules, JSON. Suit la sauvegarde.
        property string expediteursConfiance: "[]"
        // Liste des messages regroupée par date de réception, comme Outlook
        // (0.6.29, demande du mainteneur du 30/10 ; cf. fenetre.bornesGroupes).
        property bool groupesDates: true
        // « Trier par » de la liste, pour tous les dossiers et les
        // recherches (cf. fenetre.trisListe) : « recents », « anciens »,
        // « expediteur », « objet », « taille », « dossier ».
        property string triListe: "recents"
        // Boutons de la barre du message et de la barre du haut : le nom à
        // côté du pictogramme (demande du mainteneur du 12/11, « Affichage ›
        // Boutons des barres »). Au bureau seulement : cf. libellesBarres.
        property bool libellesBoutons: false
    }

    // ---------------------------------------------------------- apparences
    //
    // Les apparences de MMdedit, reprises à l'identique : c'est la
    // palette et la police de la fenêtre qui changent, le style des contrôles
    // restant Fusion, seul à honorer une palette partout (cf. cpp/main.cpp).
    // « systeme » ne pose aucune surcharge : la palette reste celle du bureau.
    // Par défaut « mmedia » depuis la 0.6.20 (le mainteneur, 26/10) ; un profil qui a
    // déjà tourné garde la sienne : Qt.labs.settings écrit la valeur par
    // défaut dans le profil dès le premier démarrage.
    // Celle de l'organisation (0.8.6), si elle en fournit une : par défaut
    // pour un profil neuf, sinon MMEDIA ; un choix déjà fait reste.
    property string apparence: personnalisation.apparence ? "organisation" : "mmedia"
    // Apparences retirées à la revue de l'interface du 08/12/2026 : Classique,
    // Moderne (M-Media), Pomme et Outlook. Un poste réglé sur l'une d'elles —
    // profil, sauvegarde restaurée — passe à MMEDIA sans message (le
    // mainteneur, 08/12) ; le profil retient MMEDIA. Une apparence
    // personnelle ou d'organisation bâtie sur l'une d'elles garde ses
    // couleurs, sur la base MMEDIA (cf. fusionnerApparence).
    readonly property var apparencesRetirees: ["classique", "moderne", "pomme", "outlook"]
    function apparenceRetenue(nom) { return apparencesRetirees.indexOf(nom) >= 0 ? "mmedia" : nom }
    onApparenceChanged: if (apparenceRetenue(apparence) !== apparence) apparence = apparenceRetenue(apparence)
    // Personnalisation (0.8.6, cf. cpp/personnalisation.h) : {nom,
    // logiciel, apparence, imposer, logo, icone, dossier, origine}, vide sans
    // dossier de personnalisation. Celle du poste, sinon celle importée dans
    // le profil (Android) ; une importation la remplace.
    property var personnalisation: typeof personnalisationMachine !== "undefined" && personnalisationMachine
                                   ? personnalisationMachine : ({})
    // Le nom du logiciel, en tête du bandeau et au titre de la fenêtre.
    readonly property string nomLogiciel: personnalisation.logiciel ? personnalisation.logiciel : "MMail"
    // Importation d'une personnalisation (Android) : sans dossier
    // d'installation, elle passe par le profil. Une personnalisation du poste
    // l'emporte, et ne se remplace pas.
    readonly property bool personnalisationImportable: tactile && personnalisation.origine !== "poste"
    // Apparence imposée par l'organisation : seule au choix.
    readonly property bool apparenceImposee: personnalisation.imposer === true && jeuxApparence["organisation"] !== undefined
    // Disposition de l'en-tête du bureau (0.6.14) : « barre », une seule
    // ligne, par défaut ; « etages », les onglets et les menus sur le
    // bandeau, les boutons et les interrupteurs sur une bande dessous, comme
    // Outlook. Choix du mainteneur du 22/10 : les deux, au choix de chacun.
    property string disposition: "barre"

    Settings {
        id: reglagesApparence
        category: "apparence"
        property alias theme: fenetre.apparence
        property alias disposition: fenetre.disposition
        // Apparence personnelle (0.6.37, « Créer mon apparence… ») : JSON
        // {base, bandeau, accent, surbrillance, fond}, vide s'il n'y en a pas.
        property string perso: ""
        // Une fois le choix rangé relu : l'apparence imposée par
        // l'organisation l'emporte. Une apparence retirée, ramenée à MMEDIA
        // pendant la lecture même du profil, n'y a pas été réécrite (Settings
        // ne suit les changements qu'après sa lecture ; vu au banc le 08/12) :
        // elle l'est ici.
        Component.onCompleted: {
            if (fenetre.apparenceImposee)
                fenetre.apparence = "organisation"
            var rangee = String(reglagesApparence.value("theme", ""))
            if (fenetre.apparencesRetirees.indexOf(rangee) >= 0)
                reglagesApparence.setValue("theme", fenetre.apparence)
        }
    }
    readonly property bool deuxEtages: !tactile && disposition === "etages"
    // Une seule ligne sur une fenêtre moyenne : libellés courts, Actualiser
    // réduit à son icône ; plus étroite encore, des marges resserrées et le
    // signe sans le nom du logiciel.
    readonly property bool enteteEtroite: !deuxEtages && width < 940
    // Pictogrammes et texte dans les barres (reglages.libellesBoutons) : au
    // bureau seulement, un téléphone n'a pas la place. Sur une seule ligne,
    // la barre du haut ne garde les noms qu'à partir de 1 380 points : 1 180
    // jusqu'à la 0.6.44, mais le bouton « Suggestion » de la 0.6.45 sortait
    // alors de la fenêtre de 1 280 points (vu au banc le 13/11).
    readonly property bool libellesBarres: !tactile && reglages.libellesBoutons
    readonly property bool enteteSerree: !deuxEtages && width < 1380

    readonly property var jeuxApparence: avecApparenceOrganisation(avecApparencePerso(jeuxDeBase, reglagesApparence.perso),
                                                                   personnalisation)
    readonly property var jeuxDeBase: ({
        "systeme": { libelle: qsTr("Système (aspect natif)") },
        // Charte du site mmedia.fr : sélection en cyan pâle, texte nuit dessus.
        // Le texte qui prenait la couleur de sélection (objets non lus, jour
        // courant, lien survolé) prend « texteAccent », le cyan foncé, lisible
        // sur fond blanc (5,5:1) là où le cyan du site n'atteint pas 2,6:1.
        // Au-delà de la palette, les repères de marque (cf. « marque ») :
        // bandeau de l'en-tête, accent cyan des filets et des pastilles,
        // rubriques en bleu pétrole, alerte au rouge du logo, titres en
        // capitales étroites.
        "mmedia": {
            libelle: qsTr("MMEDIA"),
            fond: "#f1f2f2", texte: "#231f20", base: "#ffffff",
            bouton: "#ffffff", surbrillance: "#d6eefa", texteSurbrillance: "#0b0d2e",
            police: ["Segoe UI", "Noto Sans", "DejaVu Sans", "Arial"], taille: 10,
            mono: ["Cascadia Mono", "Consolas", "DejaVu Sans Mono", "Courier New"],
            bandeau: "#0b0d2e", texteBandeau: "#ffffff", accent: "#21abe3",
            texteAccent: "#0e6f9e", rubrique: "#276e8b", alerte: "#e61e29",
            titres: ["Saira Condensed", "Segoe UI", "Noto Sans", "DejaVu Sans", "Arial"]
        },
        // Apparence « Nuit » (0.6.37) : fonds sombres, texte clair, repères de
        // la charte MMEDIA éclaircis pour rester lisibles (4,5:1 au moins sur
        // le fond). Le corps d'un message HTML garde sa page blanche, comme
        // sous les autres apparences (cf. VoletLecture), et la rédaction aussi
        // (« sombre ») : une citation garde les couleurs de son expéditeur.
        "nuit": {
            libelle: qsTr("Nuit"),
            fond: "#1b1d22", texte: "#e4e6eb", base: "#24272e",
            bouton: "#2c3038", surbrillance: "#1f4f6e", texteSurbrillance: "#ffffff",
            police: ["Segoe UI", "Noto Sans", "DejaVu Sans", "Arial"], taille: 10,
            mono: ["Cascadia Mono", "Consolas", "DejaVu Sans Mono", "Courier New"],
            bandeau: "#0b0d14", texteBandeau: "#e4e6eb", accent: "#21abe3",
            texteAccent: "#5cc6f2", rubrique: "#7fb6cf", alerte: "#ff6b6b",
            titres: ["Saira Condensed", "Segoe UI", "Noto Sans", "DejaVu Sans", "Arial"],
            encreAccent: "#0b0d14",
            // Rôles de la palette que les apparences claires laissent au
            // système : sous fond sombre, ils doivent suivre.
            baseAlternee: "#2a2e36", bulle: "#2c3038", texteBulle: "#e4e6eb",
            texteIndication: "#8b919c", lien: "#5cc6f2", clair: "#3a3f49",
            moyen: "#4a505b", sombreRole: "#111317", ombre: "#0a0b0d",
            sombre: true
        }
    })
    readonly property var nomsApparence: apparenceImposee ? ["organisation"]
        : ["systeme", "mmedia", "nuit"]
          .concat(jeuxApparence["organisation"] ? ["organisation"] : [])
          .concat(jeuxApparence["perso"] ? ["perso"] : [])

    // ---- apparence personnelle (0.6.37, « Créer mon apparence… »)

    /// Luminance relative (WCAG) d'une couleur.
    function luminance(c) {
        function lineaire(v) { return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * lineaire(c.r) + 0.7152 * lineaire(c.g) + 0.0722 * lineaire(c.b)
    }

    function contraste(a, b) {
        var la = luminance(Qt.color(a)), lb = luminance(Qt.color(b))
        return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
    }

    /// Encre la plus lisible sur un fond : blanc, ou presque noir.
    function encreSur(fond) {
        return contraste(fond, "#ffffff") >= contraste(fond, "#111111") ? "#ffffff" : "#111111"
    }

    /// `couleur`, assombrie (fond clair) ou éclaircie (fond sombre) jusqu'à
    /// 4,5:1 sur `fond` : du texte qui reste lisible.
    function lisibleSur(couleur, fond) {
        var c = Qt.color(couleur)
        var fondSombre = luminance(Qt.color(fond)) < 0.4
        for (var i = 0; i < 24 && contraste(c, fond) < 4.5; ++i)
            c = fondSombre ? Qt.lighter(c, 1.12) : Qt.darker(c, 1.12)
        return c.toString()
    }

    /// Les apparences, plus « perso » si elle est définie : l'apparence de
    /// base, ses couleurs remplacées par celles choisies, les encres déduites
    /// pour rester lisibles.
    function avecApparencePerso(jeux, json) {
        var p = null
        try { p = json ? JSON.parse(json) : null } catch (e) { p = null }
        return fusionnerApparence(jeux, p, "perso", qsTr("Personnelle"))
    }

    /// L'apparence de l'organisation (0.8.6), de la même forme que
    /// l'apparence personnelle, à son nom.
    function avecApparenceOrganisation(jeux, perso) {
        var p = null
        try { p = perso && perso.apparence ? JSON.parse(perso.apparence) : null } catch (e) { p = null }
        return fusionnerApparence(jeux, p, "organisation", perso && perso.nom ? perso.nom : qsTr("Organisation"))
    }

    /// `jeux`, plus l'apparence `cle` : celle de base `p.base`, ses couleurs
    /// remplacées par celles de `p`. Une base retirée vaut MMEDIA ; sans base
    /// connue, `jeux` tel quel.
    function fusionnerApparence(jeux, p, cle, libelle) {
        var base = p ? apparenceRetenue(p.base) : ""
        if (!p || !jeux[base] || base === "systeme" || base === "perso" || base === "organisation")
            return jeux
        var j = Object.assign({}, jeux[base])
        // Un bandeau suppose les repères de marque : ceux de MMEDIA à défaut.
        if (p.bandeau && !j.bandeau) {
            var m = jeux["mmedia"]
            j.texteAccent = m.texteAccent; j.rubrique = m.rubrique; j.alerte = m.alerte; j.titres = m.titres
            j.accent = m.accent
        }
        if (p.fond) {
            // Un fond sombre entraîne les surfaces, le texte et les rôles
            // sombres de « Nuit » ; un fond clair les retire.
            var sombre = luminance(Qt.color(p.fond)) < 0.2
            var rolesSombres = ["baseAlternee", "bulle", "texteBulle", "texteIndication", "lien", "clair",
                                "moyen", "sombreRole", "ombre", "sombre"]
            j.fond = p.fond
            j.base = sombre ? Qt.tint(Qt.color(p.fond), "#22ffffff").toString() : "#ffffff"
            j.bouton = j.base
            j.texte = sombre ? "#e4e6eb" : "#1d1d1f"
            for (var k = 0; k < rolesSombres.length; ++k) {
                if (sombre)
                    j[rolesSombres[k]] = jeux["nuit"][rolesSombres[k]]
                else
                    delete j[rolesSombres[k]]
            }
        }
        if (p.surbrillance) {
            j.surbrillance = p.surbrillance
            j.texteSurbrillance = encreSur(p.surbrillance)
        }
        if (p.bandeau) {
            j.bandeau = p.bandeau
            j.texteBandeau = encreSur(p.bandeau)
        }
        if (p.accent) {
            j.accent = p.accent
            j.encreAccent = encreSur(p.accent)
        }
        if (j.bandeau) {
            j.texteAccent = lisibleSur(j.accent || j.surbrillance, j.base)
            j.rubrique = j.texteAccent
        }
        // Liens (0.6.32) : la couleur choisie, sur la page blanche des
        // messages (lienPage) et, rendue lisible, sur les surfaces de MMail.
        if (p.lien) {
            j.lienPage = p.lien
            j.lien = lisibleSur(p.lien, j.base || "#ffffff")
        }
        j.libelle = libelle
        var copie = Object.assign({}, jeux)
        copie[cle] = j
        return copie
    }

    // Nul pour « systeme » : c'est ce qui coupe les surcharges ci-dessous.
    readonly property var jeu: apparence === "systeme" || !jeuxApparence[apparence]
                               ? null : jeuxApparence[apparence]

    // Repères de marque : nul hors d'une apparence qui porte un bandeau. Les
    // couleurs qui suivent reprennent alors la couleur de sélection et le
    // rouge d'importance d'avant, si bien que les autres apparences restent
    // telles quelles.
    readonly property var marque: jeu && jeu.bandeau ? jeu : null
    // Filets, cadres, pastilles : ce qui signale sans être du texte.
    readonly property color accent: marque ? marque.accent : palette.highlight
    // Texte mis en valeur : objets non lus, jour courant, lien survolé.
    readonly property color texteAccent: marque ? marque.texteAccent : palette.highlight
    // Liens d'un message, sur sa page blanche (0.6.32) : la couleur choisie
    // dans « Créer mon apparence… », sinon celle de l'apparence si elle est
    // faite pour un fond clair, sinon le bleu des liens d'Outlook et de Word
    // (#0563c1, 6:1 sur blanc) ; ramenée au besoin à 4,5:1 au moins. Avant,
    // Qt prenait celle du système, trop pâle (remarque du mainteneur, 02/11).
    readonly property color couleurLienPage: lisibleSur(
        valeurOu("lienPage", valeurOu("sombre", false) ? "" : valeurOu("lien", "")) || "#0563c1", "#ffffff")
    readonly property color couleurRubrique: marque ? marque.rubrique : palette.highlight
    readonly property color couleurAlerte: marque ? marque.alerte : "#c42b1c"
    readonly property string policeTitres: marque ? premierePolice(marque.titres) : font.family
    // Fond du bandeau ; le détour par une propriété « color » convertit la
    // chaîne de la table.
    readonly property color couleurBandeau: marque ? marque.bandeau : "transparent"
    // Encre posée SUR l'accent : pastille d'un bouton choisi, bouton
    // principal. MMEDIA y met son bleu nuit, lisible sur son cyan. Sous
    // Pomme (retirée le 08/12/2026), #161617 sur #0071e3 ne faisait que
    // 3,85:1, sous le seuil AA : une apparence peut demander une autre encre
    // (« encreAccent »), comme Nuit.
    readonly property color encreSurAccent: marque === null ? palette.highlightedText
                                          : valeurOu("encreAccent", marque.bandeau)
    readonly property color fondBandeau: marque === null ? "transparent" : couleurBandeau
    // Les titres en capitales étroites prennent un cran de plus ; la police de
    // repli, plus large, en reste à la taille des autres apparences.
    readonly property bool titresEtroits: marque !== null && policeTitres === marque.titres[0]

    // Glissement du bouton d'un interrupteur, en millisecondes, comme
    // jusqu'à la 0.6.20 ; les épreuves QML le mettent à 0. Les autres
    // transitions (appui, teinte, filet d'onglet), les survols de ligne et
    // le matériau translucide de Windows 11 n'étaient demandés que par
    // l'apparence Pomme : ils sont partis avec elle (revue du 08/12/2026,
    // cf. docs/apparence-pomme.md).
    readonly property int dureeInterrupteur: 120

    // Bouton de la barre tactile (et « ‹ » de la vue compacte). Sous une
    // apparence de marque, une pastille sur le bandeau, comme les onglets du
    // site : pleine en cyan quand il est choisi, cernée pour les autres
    // boutons à bascule, nue pour le reste ; les non-lus en pastille rouge.
    // Ailleurs, le bouton d'outil du style, intact : son fond et sa couleur
    // ne sont recouverts que le temps de l'apparence.
    component BoutonEntete: ToolButton {
        id: be
        property bool cerne: false
        property int compteur: 0
        readonly property bool actif: be.checked
        readonly property bool avecCompteur: fenetre.marque !== null && be.compteur > 0

        Rectangle {
            visible: fenetre.marque !== null
            z: -1
            anchors.fill: parent
            anchors.topMargin: 3
            anchors.bottomMargin: 3
            radius: height / 2
            // Blanc à 14 %. Passer par survolEntete() changerait la couleur
            // sous MMEDIA, dont le survol sombre n'est pas blanc (cf. la
            // fonction).
            color: be.actif ? fenetre.accent
                 : be.hovered || be.down ? Qt.rgba(1, 1, 1, 0.14)
                 : "transparent"
            border.width: be.cerne && !be.actif ? 1 : 0
            border.color: Qt.rgba(1, 1, 1, 0.35)
        }
        CompteurNonLus {
            id: compteurEntete
            visible: be.avecCompteur
            nombre: be.compteur
            taille: fenetre.tailleBase
            anchors.right: parent.right
            anchors.rightMargin: be.marge - 4
            anchors.verticalCenter: parent.verticalCenter
        }
        SiMarque { target: be.background; property: "visible"; value: false }
        SiMarque {
            target: be.contentItem
            property: "color"
            value: fenetre.marque ? (be.actif ? fenetre.encreSurAccent : fenetre.marque.texteBandeau) : "black"
        }
        // Plus serrées sur un écran étroit, où l'en-tête manque déjà de place.
        readonly property real marge: fenetre.compact ? 8 : 14
        SiMarque { target: be; property: "leftPadding"; value: be.marge }
        SiMarque {
            target: be
            property: "rightPadding"
            value: be.avecCompteur ? compteurEntete.implicitWidth + be.marge + 4 : be.marge
        }
    }

    // En-tête du bureau (0.6.14, demande du mainteneur du 22/10 : onglets,
    // boutons et menus se mélangeaient) : quatre sortes d'éléments, chacune
    // son habit, dans l'ordre — les onglets (où l'on est), les boutons (ce
    // que l'on fait), les interrupteurs (ce que l'on allume), puis les menus,
    // regroupés à droite. « sombre » : posé sur le bandeau d'une apparence de
    // marque, en clair.
    function encreEntete(sombre) {
        return sombre && marque ? marque.texteBandeau : palette.windowText
    }
    function survolEntete(sombre) {
        // L'encre de l'en-tête, à 14 % sur le bandeau, à 8 % ailleurs. Sous une
        // apparence de marque, l'encre est une chaîne (marque.texteBandeau) :
        // sans conversion, Qt.rgba() n'en lisait aucune composante, et le
        // survol du bandeau tirait vers le noir (0.6.21).
        var e = Qt.lighter(encreEntete(sombre), 1.0)
        return Qt.rgba(e.r, e.g, e.b, sombre && marque ? 0.14 : 0.08)
    }

    // Onglet : le texte seul ; la vue affichée en gras, soulignée.
    component OngletEntete: ToolButton {
        id: og
        property bool sombre: fenetre.marque !== null
        checkable: true
        font.bold: og.checked
        leftPadding: fenetre.compact || fenetre.enteteEtroite ? 8 : 14
        rightPadding: og.leftPadding
        // La hauteur de la barre d'avant : les onglets la donnent.
        topPadding: 6
        bottomPadding: 6
        Accessible.role: Accessible.PageTab
        contentItem: Label {
            text: og.text
            font: og.font
            color: fenetre.encreEntete(og.sombre)
            opacity: og.checked || og.hovered ? 1 : 0.72
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
        background: Rectangle {
            color: og.hovered && !og.checked ? fenetre.survolEntete(og.sombre)
                 : og.checked && og.sombre && fenetre.marque ? Qt.rgba(1, 1, 1, 0.08) : "transparent"
            // Le filet de l'onglet choisi.
            Rectangle {
                visible: og.checked
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 3
                color: fenetre.accent
            }
        }
    }

    // Menu : le libellé suivi de ▼ ; la liste s'ouvre dessous.
    component MenuEntete: ToolButton {
        id: me
        property bool sombre: fenetre.marque !== null
        property Menu menu: null
        leftPadding: fenetre.enteteEtroite ? 6 : 10
        rightPadding: me.leftPadding
        topPadding: 3
        bottomPadding: 3
        Accessible.role: Accessible.ButtonMenu
        // Le menu s'ouvre sous l'entrée, aligné sur sa gauche ; s'il passait
        // le bord droit de ce qui se voit — la fenêtre, ou l'écran quand la
        // fenêtre le déborde —, il est décalé vers la gauche juste assez pour
        // tenir (0.8.0 : en 1024 × 768, « Réglages », élargi par les
        // connexions automatiques, sortait de l'écran ; Qt ne le ramène que
        // dans la fenêtre, plus large ici que l'écran). Sa largeur, que son
        // onAboutToShow pose, est d'abord calculée ici pour le placer.
        onClicked: {
            var gauche = me.mapToItem(null, 0, 0).x
            var droite = Math.min(fenetre.width, Screen.virtualX + Screen.width - fenetre.x)
            var bordGauche = Math.max(0, Screen.virtualX - fenetre.x)
            var depasse = droite - 4 - gauche - fenetre.largeurMenu(me.menu)
            me.menu.popup(me, Math.max(bordGauche - gauche, Math.min(0, depasse)), me.height)
        }
        contentItem: RowLayout {
            spacing: 6
            Label {
                text: me.text
                font: me.font
                color: fenetre.encreEntete(me.sombre)
                Layout.alignment: Qt.AlignVCenter
            }
            Canvas {
                Layout.preferredWidth: 8
                Layout.preferredHeight: 5
                Layout.alignment: Qt.AlignVCenter
                property color encre: fenetre.encreEntete(me.sombre)
                onEncreChanged: requestPaint()
                onPaint: {
                    var c = getContext("2d")
                    c.reset()
                    c.fillStyle = encre
                    c.beginPath()
                    c.moveTo(0, 0)
                    c.lineTo(width, 0)
                    c.lineTo(width / 2, height)
                    c.closePath()
                    c.fill()
                }
            }
        }
        background: Rectangle {
            radius: 4
            color: me.hovered || me.down || (me.menu !== null && me.menu.visible) ? fenetre.survolEntete(me.sombre) : "transparent"
        }
    }

    // Surcharges conditionnelles plutôt qu'affectations directes : quand
    // « when » redevient faux, RestoreBindingOrValue rend la valeur d'origine —
    // c'est ce qui permet de revenir à l'apparence du bureau sans redémarrer.
    Instantiator {
        model: [
            { propriete: "palette.window", clef: "fond" },
            { propriete: "palette.base", clef: "base" },
            // Le texte, état par état. Posé sur la palette entière, il valait
            // aussi pour l'état désactivé : une entrée de menu ou un bouton
            // désactivés avaient l'air actifs (revue du 08/12, « Renommer… »
            // sur la boîte de réception). Désactivé : le texte fondu dans le
            // fond, cf. texteGrise.
            { propriete: "palette.active.text", clef: "texte" },
            { propriete: "palette.inactive.text", clef: "texte" },
            { propriete: "palette.disabled.text", clef: "texte", grise: true },
            { propriete: "palette.active.windowText", clef: "texte" },
            { propriete: "palette.inactive.windowText", clef: "texte" },
            { propriete: "palette.disabled.windowText", clef: "texte", grise: true },
            { propriete: "palette.button", clef: "bouton" },
            { propriete: "palette.active.buttonText", clef: "texte" },
            { propriete: "palette.inactive.buttonText", clef: "texte" },
            { propriete: "palette.disabled.buttonText", clef: "texte", grise: true },
            { propriete: "palette.highlight", clef: "surbrillance" },
            { propriete: "palette.highlightedText", clef: "texteSurbrillance" },
            { propriete: "font.family", clef: "police" },
            { propriete: "font.pointSize", clef: "taille" },
            // Rôles facultatifs (0.6.37, apparence « Nuit ») : posés seulement
            // par une apparence qui porte la clé.
            { propriete: "palette.alternateBase", clef: "baseAlternee" },
            { propriete: "palette.toolTipBase", clef: "bulle" },
            { propriete: "palette.toolTipText", clef: "texteBulle" },
            { propriete: "palette.placeholderText", clef: "texteIndication" },
            { propriete: "palette.link", clef: "lien" },
            { propriete: "palette.light", clef: "clair" },
            { propriete: "palette.midlight", clef: "clair" },
            { propriete: "palette.mid", clef: "moyen" },
            { propriete: "palette.dark", clef: "sombreRole" },
            { propriete: "palette.shadow", clef: "ombre" }
        ]
        delegate: Binding {
            required property var modelData
            target: fenetre
            property: modelData.propriete
            value: !fenetre.jeu ? "" : modelData.grise ? fenetre.texteGrise : fenetre.valeurJeu(modelData.clef)
            when: fenetre.jeu !== null && fenetre.jeu[modelData.clef] !== undefined
            restoreMode: Binding.RestoreBindingOrValue
        }
    }

    // Taille de police de l'apparence, en points, avant zoom. Celle du système
    // est relevée au démarrage : la fenêtre la perd dès qu'une apparence
    // impose la sienne.
    readonly property real tailleSysteme: Qt.application.font.pointSize > 0
                                          ? Qt.application.font.pointSize : 10
    readonly property real tailleBase: jeu ? jeu.taille : tailleSysteme
    readonly property real tailleArborescence: tailleBase * reglages.zoomArborescence
    readonly property real tailleListe: tailleBase * reglages.zoomListe
    readonly property real tailleMessage: tailleBase * reglages.zoomMessage
    // Police et taille, avant zoom, du texte qu'un message écrit dans MMail ne
    // met pas en forme : celles où il part (Arial 11, `MiseEnForme::html`).
    // La rédaction l'affiche ainsi, et la lecture d'un brouillon aussi : un
    // brouillon a la même apparence avant et après sa reprise, et à l'envoi
    // (0.6.43 ; jusque-là, la police de l'apparence, en lecture comme en
    // rédaction, et Arial 11 au départ). Sans Arial sur le poste, une police
    // de mêmes dimensions.
    readonly property string policeRedaction: premierePolice(["Arial", "Liberation Sans", "Arimo", font.family])
    readonly property real tailleRedaction: 11
    // Marge ajoutée sur les quatre côtés du corps d'un message, en pixels
    // (0.6.23, à gauche et à droite seulement jusqu'à la 0.6.26 ; demande
    // d'un utilisateur transmise par le mainteneur le 27/10 ; lui le préfère au ras
    // du volet, d'où « aucune » par défaut). En proportion de la taille du
    // texte, pour suivre le zoom de la colonne.
    readonly property real margeMessage: reglages.margesMessage === "larges" ? Math.round(tailleMessage * 4)
                                       : reglages.margesMessage === "etroites" ? Math.round(tailleMessage * 1.5) : 0
    // Largeur pour laquelle l'expéditeur a composé le message affiché au
    // volet de lecture, en pixels (0 : aucune), lue dans le repère que le
    // noyau pose en tête de son HTML (cf. largeurDeConception).
    property int largeurConception: 0

    /// Largeur de conception d'un message HTML affiché : son repère
    /// `<!--mmail-largeur:N-->`, ou 0.
    function largeurDeConception(html) {
        var m = /^<!--mmail-largeur:(\d+)-->/.exec(html || "")
        return m ? parseInt(m[1]) : 0
    }

    /// Retrait de chaque côté du corps d'un message composé pour `largeur`
    /// pixels, dans une zone de `zone` pixels : une lettre d'information se
    /// lit à sa largeur, centrée, comme dans un navigateur ou dans Outlook —
    /// étalée sur un grand écran, son encadré laissait de grands aplats à
    /// droite de ses images (30/10/2026). La largeur suit le zoom, avec 48
    /// pixels de jeu : un tableau de la largeur exacte de conception
    /// débordait des marges du document de Qt, qui le rognait.
    function retraitConception(largeur, zone) {
        return largeur > 0 ? Math.max(0, Math.floor((zone - largeur * reglages.zoomMessage - 48) / 2)) : 0
    }
    readonly property string policeMono: premierePolice(jeu ? jeu.mono
                                                            : ["Consolas", "DejaVu Sans Mono", "Courier New"])

    // Polices installées, relevées une fois : une police demandée qui manque
    // cède la place à la suivante de sa liste, plutôt qu'au choix arbitraire
    // de Qt. « MS Shell Dlg 2 », par exemple, n'est qu'un alias de Windows que
    // la base de polices de Qt 6.8 ne connaît pas.
    readonly property var famillesInstallees: Qt.fontFamilies()

    function premierePolice(liste) {
        if (typeof liste === "string")
            return liste
        for (var i = 0; i < liste.length; ++i)
            if (famillesInstallees.indexOf(liste[i]) >= 0)
                return liste[i]
        return liste.length > 0 ? liste[liste.length - 1] : ""
    }

    // Texte d'un contrôle désactivé : celui de l'apparence, à 45 % sur son
    // fond, ou sa clé « texteGrise » si elle en porte une.
    readonly property color texteJeu: jeu && jeu.texte !== undefined ? jeu.texte : "transparent"
    readonly property color fondJeu: jeu && jeu.fond !== undefined ? jeu.fond : "transparent"
    readonly property color texteGrise: jeu && jeu.texteGrise !== undefined ? jeu.texteGrise
        : Qt.tint(texteJeu, Qt.rgba(fondJeu.r, fondJeu.g, fondJeu.b, 0.55))

    function valeurJeu(clef) {
        var v = jeu[clef]
        return Array.isArray(v) ? premierePolice(v) : v
    }

    // Clé FACULTATIVE de l'apparence : sa valeur si elle y est, le défaut
    // sinon. C'est ce qui permet d'ajouter un comportement sans toucher aux
    // apparences qui ne le demandent pas — elles n'ont pas la clé, elles
    // gardent le défaut, et le défaut est leur comportement d'avant.
    function valeurOu(clef, defaut) {
        return jeu && jeu[clef] !== undefined ? jeu[clef] : defaut
    }

    // --------------------------------------------------------------- zoom
    //
    // Chaque colonne a son zoom : Ctrl + molette sur elle, ou Ctrl + / Ctrl − /
    // Ctrl 0 sur la dernière colonne survolée ; au doigt, le pincement.
    property string colonneActive: "liste"
    readonly property real zoomMinimum: 0.6
    readonly property real zoomMaximum: 3

    function zoomDe(colonne) {
        if (colonne === "arborescence") return reglages.zoomArborescence
        if (colonne === "message") return reglages.zoomMessage
        return reglages.zoomListe
    }

    function poserZoom(colonne, valeur) {
        var z = Math.max(zoomMinimum, Math.min(zoomMaximum, Math.round(valeur * 100) / 100))
        if (colonne === "arborescence") reglages.zoomArborescence = z
        else if (colonne === "message") reglages.zoomMessage = z
        else reglages.zoomListe = z
        messageEtat.texte = qsTr("Zoom : %1 %").arg(Math.round(z * 100))
        return z
    }

    function zoomer(colonne, facteur) {
        return poserZoom(colonne, zoomDe(colonne) * facteur)
    }

    Connections {
        target: boite
        function onRevisionChanged() {
            fenetre.rafraichirArborescence()
            fenetre.nonLusReceptions = boite.nonLusReceptions()
            if (fenetre.vueUnifiee && !fenetre.enRecherche)
                fenetre.poserBoitesUnifiees()
            if (!boite.occupe)
                fenetre.derniereSynchro = new Date()
        }
        function onDossierCourantChanged() {
            fenetre.roleCourant = boite.roleCourant()
            fenetre.majInfoDossier()
        }
    }

    // ------------------------------------------------------------- en-tête
    // L'en-tête occupe la place de la barre de menus de la fenêtre, tout en
    // haut : celle de « header », dessous, revient à la bande des outils de
    // la disposition « etages » (0.6.14).
    menuBar: ToolBar {
        id: entete
        // Deux barres, une seule visible : la hauteur se donne ici — avec deux
        // enfants, la barre ne la tire plus d'elle-même et s'écrasait
        // (constaté par le mainteneur sur le téléphone le 18/10, et vrai sur le bureau).
        // Au doigt, 48 au moins : la hauteur d'une barre d'application d'Android.
        contentHeight: fenetre.tactile ? Math.max(48, barreTactile.implicitHeight)
                                       : barreBureau.implicitHeight
        // Sous une apparence de marque : bandeau nuit, filet cyan dessous qui
        // s'éteint vers la droite, comme l'en-tête du site.
        Rectangle {
            parent: entete
            visible: fenetre.marque !== null
            z: -1
            anchors.fill: parent
            color: fenetre.fondBandeau
            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                // Filet de 3 points, la charte de MMEDIA. Nommé pour que le
                // contrôle de fabrication mesure le rectangle lui-même.
                id: filetEntete
                height: 3
                gradient: Gradient {
                    orientation: Gradient.Horizontal
                    GradientStop { position: 0.0; color: fenetre.accent }
                    GradientStop { position: 0.7; color: fenetre.accent }
                    GradientStop { position: 1.0; color: "transparent" }
                }
            }
        }
        SiMarque { target: entete.background; property: "visible"; value: false }
        SiMarque { target: entete; property: "topPadding"; value: 4 }
        SiMarque { target: entete; property: "bottomPadding"; value: 7 }

        // Vue tactile (décision 32) : la barre d'application d'Android —
        // ☰ ouvre l'arborescence en tiroir (‹ revient du message à la liste),
        // le nom du dossier, la loupe, ⋮ pour le reste.
        RowLayout {
            id: barreTactile
            visible: fenetre.tactile
            anchors.fill: parent
            anchors.leftMargin: 2
            anchors.rightMargin: 2
            spacing: 2
            BoutonEntete {
                text: fenetre.vue === 2 ? "‹" : ""
                font.pixelSize: 22
                Layout.preferredWidth: 48
                Layout.fillHeight: true
                Accessible.name: fenetre.vue === 2 ? qsTr("Retour à la liste") : qsTr("Dossiers")
                onClicked: {
                    if (fenetre.vue === 2)
                        fenetre.vue = 1
                    else
                        tiroir.open()
                }
                Canvas {
                    visible: fenetre.vue !== 2
                    anchors.centerIn: parent
                    width: 22
                    height: 18
                    property color encre: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                    onEncreChanged: requestPaint()
                    onPaint: {
                        var c = getContext("2d")
                        c.reset()
                        c.fillStyle = encre
                        for (var i = 0; i < 3; ++i)
                            c.fillRect(0, i * 7.5, width, 3)
                    }
                }
            }
            Label {
                text: fenetre.vueUnifiee ? qsTr("Toutes les BàL")
                      : boite.dossierCourant.length > 0 ? fenetre.libelleCourant() : fenetre.nomLogiciel
                color: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                elide: Text.ElideRight
                font.bold: true
                font.pointSize: fenetre.tailleBase * 1.15
                Layout.fillWidth: true
                Layout.leftMargin: 4
            }
            // « Toutes les BàL » reste à portée de pouce (retour du mainteneur du
            // 18/10), avec ses non-lus.
            BoutonEntete {
                cerne: true
                compteur: fenetre.nonLusReceptions
                text: qsTr("BàL") + (fenetre.marque === null && fenetre.nonLusReceptions > 0
                                     ? " (" + fenetre.nonLusReceptions + ")" : "")
                font.bold: fenetre.nonLusReceptions > 0
                checkable: true
                checked: fenetre.vueUnifiee
                Layout.fillHeight: true
                Accessible.name: qsTr("Toutes les boîtes de réception")
                onClicked: {
                    checked = Qt.binding(function() { return fenetre.vueUnifiee })
                    fenetre.ouvrirBoitesUnifiees()
                }
            }
            BusyIndicator {
                running: boite.occupe
                visible: running
                Layout.preferredHeight: 26
                Layout.preferredWidth: 26
            }
            BoutonEntete {
                Layout.preferredWidth: 48
                Layout.fillHeight: true
                Accessible.name: qsTr("Rechercher")
                onClicked: {
                    fenetre.vue = 1
                    colonneListe.rechercheOuverte = true
                    colonneListe.champRecherche.forceActiveFocus()
                }
                Canvas {
                    anchors.centerIn: parent
                    width: 20
                    height: 20
                    property color encre: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                    onEncreChanged: requestPaint()
                    onPaint: fenetre.dessinerLoupe(getContext("2d"), width, height, encre)
                }
            }
            BoutonEntete {
                id: boutonPlus
                Canvas {
                    anchors.centerIn: parent
                    width: 6
                    height: 22
                    property color encre: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                    onEncreChanged: requestPaint()
                    onPaint: {
                        var c = getContext("2d")
                        c.reset()
                        c.fillStyle = encre
                        for (var i = 0; i < 3; ++i) {
                            c.beginPath()
                            c.arc(3, 3 + i * 8, 2.6, 0, 2 * Math.PI)
                            c.fill()
                        }
                    }
                }
                Layout.preferredWidth: 48
                Layout.fillHeight: true
                Accessible.name: qsTr("Plus d'options")
                onClicked: menuPlus.popup(boutonPlus, boutonPlus.width - menuPlus.width, boutonPlus.height)
            }
        }

        RowLayout {
            id: barreBureau
            visible: !fenetre.tactile
            anchors.fill: parent
            anchors.leftMargin: 6
            // La place de « Suggestion », quand elle est dans la barre, et
            // l'écart de 10 points qui le séparait de « Aide » dans la rangée.
            anchors.rightMargin: boutonSuggestion.visible ? boutonSuggestion.width + 16 : 6
            spacing: 6

            // Le signe et le nom du logiciel, en tête du bandeau.
            Image {
                objectName: "signeEntete"
                visible: fenetre.marque !== null && !fenetre.compact && status === Image.Ready
                // Le logo de l'organisation (0.8.6), sinon le signe de MMail.
                source: fenetre.personnalisation.logo ? fenetre.personnalisation.logo
                        : Qt.platform.os === "android" ? "" : "qrc:/assets/mmail.png"
                sourceSize.height: 28
                fillMode: Image.PreserveAspectFit
                smooth: true
                Layout.preferredHeight: 28
                Layout.preferredWidth: 28
                Layout.leftMargin: 4
            }
            Label {
                objectName: "nomEntete"
                visible: fenetre.marque !== null && !fenetre.compact && !fenetre.enteteEtroite
                text: fenetre.nomLogiciel
                elide: Text.ElideRight
                Layout.maximumWidth: 260
                color: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                font.family: fenetre.policeTitres
                font.weight: Font.DemiBold
                font.pointSize: fenetre.tailleBase * 1.5
                Layout.rightMargin: 12
            }

            BoutonEntete {
                visible: fenetre.compact && fenetre.vue > 0 && fenetre.module === "courrier"
                text: "‹"
                font.pixelSize: 22
                onClicked: fenetre.vue = fenetre.vue - 1
            }
            // Courrier ou agenda : deux onglets, un seul qui bascule sur un
            // écran étroit.
            OngletEntete {
                visible: fenetre.compact
                checkable: false
                text: fenetre.module === "agenda" ? qsTr("Courrier") : qsTr("Agenda")
                onClicked: {
                    if (fenetre.module === "agenda")
                        fenetre.module = "courrier"
                    else
                        fenetre.montrerAgenda()
                }
                Layout.fillHeight: true
            }
            ButtonGroup { id: groupeModule }
            OngletEntete {
                visible: !fenetre.compact
                text: qsTr("Courrier")
                checked: fenetre.module === "courrier"
                ButtonGroup.group: groupeModule
                onClicked: fenetre.module = "courrier"
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Courrier (Ctrl+1)")
                Layout.fillHeight: true
            }
            OngletEntete {
                visible: !fenetre.compact
                text: qsTr("Agenda")
                // Dans sa propre fenêtre, l'agenda n'est pas un onglet : un
                // appui la ramène au premier plan.
                checkable: !fenetre.fenetreAgenda
                checked: fenetre.module === "agenda"
                ButtonGroup.group: groupeModule
                onClicked: fenetre.montrerAgenda()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Agenda (Ctrl+2)")
                Layout.fillHeight: true
            }
            SeparateurEntete { visible: !fenetre.deuxEtages }
            ActionsEntete { visible: !fenetre.deuxEtages }
            Label {
                text: fenetre.compact && fenetre.vue > 0 && fenetre.module === "courrier" ? fenetre.libelleCourant() : ""
                color: fenetre.marque ? fenetre.marque.texteBandeau : fenetre.palette.windowText
                elide: Text.ElideRight
                font.bold: true
                Layout.fillWidth: true
            }
            BusyIndicator {
                id: indicateurActivite
                running: boite.occupe || boite.agendaOccupe
                visible: running
                Layout.preferredHeight: 26
                Layout.preferredWidth: 26
                // Le style le dessine dans la teinte sombre : blanc sur le bandeau.
                SiMarque {
                    target: indicateurActivite
                    property: "palette.dark"
                    value: fenetre.marque ? fenetre.marque.texteBandeau : "black"
                }
            }
            // Les menus, à droite, dans l'ordre d'Outlook.
            MenuEntete {
                text: qsTr("Comptes")
                visible: !fenetre.compact || fenetre.vue === 0
                menu: menuComptes
            }
            // Signature, filtres, carnet, corbeilles, sauvegarde (0.6.20).
            MenuEntete {
                text: qsTr("Réglages")
                visible: !fenetre.compact || fenetre.vue === 0
                menu: menuReglages
            }
            MenuEntete {
                text: qsTr("Affichage")
                menu: menuAffichage
            }
            MenuEntete {
                text: fenetre.compact ? "?" : qsTr("Aide")
                menu: menuAide
            }
        }
        // « Suggestion » en vue, au bureau (demande du mainteneur du 12/11 :
        // dans « Aide », personne ne la trouvait), si la barre a la place de la
        // montrer entière ; sinon, elle reste dans le menu « Aide ». Un seuil
        // fixe ne suffisait pas : la largeur de la barre dépend de l'apparence
        // et des noms des boutons, et à 1 024 points le bouton sortait de la
        // fenêtre (revue du 08/12). Hors de la rangée, pour que sa présence
        // ne change pas la largeur mesurée.
        BoutonOutil {
            id: boutonSuggestion
            objectName: "boutonSuggestion"
            anchors.right: parent.right
            anchors.rightMargin: 6
            anchors.verticalCenter: parent.verticalCenter
            visible: !fenetre.tactile && !fenetre.compact
                     && barreBureau.implicitWidth + implicitWidth + 22 <= parent.width
            text: qsTr("Suggestion")
            infobulle: qsTr("Envoyer une suggestion à MMEDIA : une idée, un défaut, une remarque")
            onClicked: fenetre.envoyerSuggestion()
        }
    }

    // Disposition « etages » : la bande des boutons et des interrupteurs,
    // claire, sous le bandeau.
    header: Rectangle {
        id: bandeOutils
        visible: fenetre.deuxEtages
        implicitHeight: visible ? rangOutils.implicitHeight + 10 : 0
        color: fenetre.marque ? Qt.tint(fenetre.palette.window, Qt.rgba(fenetre.accent.r, fenetre.accent.g, fenetre.accent.b, 0.10))
                              : Qt.darker(fenetre.palette.window, 1.03)
        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: 1
            color: Qt.rgba(fenetre.palette.windowText.r, fenetre.palette.windowText.g, fenetre.palette.windowText.b, 0.12)
        }
        ActionsEntete {
            id: rangOutils
            sombre: false
            anchors.left: parent.left
            anchors.leftMargin: 10
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    BandeauVersion { id: bandeauVersion }

    // Carte graphique en panne au démarrage (cf. choisirRendu, cpp/main.cpp) :
    // MMail s'affiche avec le moteur logiciel, et dit pourquoi. Le motif vient
    // de « renduSecours » ; « Masquer » vaut jusqu'à la fermeture de MMail.
    Rectangle {
        id: bandeauRendu
        objectName: "bandeauRendu"
        property bool masque: false
        readonly property string motif: renduSecours.motif || ""
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: bandeauVersion.bottom
        visible: motif.length > 0 && !masque
        height: visible ? ligneRendu.implicitHeight + 12 : 0
        color: Qt.tint(fenetre.palette.base, "#33d08a1c")
        RowLayout {
            id: ligneRendu
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 6
            anchors.topMargin: 6
            anchors.bottomMargin: 6
            spacing: 8
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: bandeauRendu.motif === "pilote"
                      ? qsTr("Le pilote de la carte graphique a été mis à jour (version %1), mais l'ancienne version (%2) reste en service jusqu'au redémarrage de l'ordinateur. MMail s'affiche donc sans la carte graphique, plus lentement. Redémarrez l'ordinateur pour retrouver l'affichage normal.").arg(renduSecours.installee).arg(renduSecours.chargee)
                      : bandeauRendu.motif === "redemarrage"
                        ? qsTr("La carte graphique n'a pas pu être utilisée, et une mise à jour du système attend le redémarrage de l'ordinateur. MMail s'affiche donc sans la carte graphique, plus lentement. Redémarrez l'ordinateur pour retrouver l'affichage normal.")
                        : qsTr("La carte graphique n'a pas pu être utilisée. MMail s'affiche donc sans elle, plus lentement. Redémarrez l'ordinateur ; si ce message revient, faites vérifier le pilote de la carte graphique.")
            }
            Button {
                text: qsTr("Masquer")
                Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
                onClicked: bandeauRendu.masque = true
            }
        }
    }

    // Vue tactile : l'arborescence dans un tiroir, tiré du bord gauche ou
    // ouvert par ☰ ; « Toutes les BàL » en tête, comme les applications de
    // messagerie d'Android. Le volet de l'arborescence des volets n'y sert pas.
    Drawer {
        id: tiroir
        edge: Qt.LeftEdge
        interactive: fenetre.tactile
        width: Math.min(fenetre.width * 0.85, 360)
        height: fenetre.height
        ColumnLayout {
            anchors.fill: parent
            spacing: 0
            ItemDelegate {
                Layout.fillWidth: true
                text: qsTr("Toutes les BàL")
                      + (fenetre.nonLusReceptions > 0 ? "  (" + fenetre.nonLusReceptions + ")" : "")
                font.bold: fenetre.nonLusReceptions > 0
                highlighted: fenetre.vueUnifiee
                onClicked: fenetre.ouvrirBoitesUnifiees()
            }
            VoletArborescence {
                id: arborescenceTiroir
                visible: true
                Layout.fillWidth: true
                Layout.fillHeight: true
            }
        }
    }

    // Bandeau du glisser d'une ligne : ce qui vient d'être fait, et « Annuler ».
    Popup {
        id: bandeauGlissement
        property string texte: ""
        x: Math.round((parent.width - width) / 2)
        y: parent.height - height - 90
        width: Math.min(parent.width - 24, 460)
        closePolicy: Popup.NoAutoClose
        padding: 8
        // Sombre sur tout fond, comme le bandeau d'Android : il se voit.
        background: Rectangle {
            color: "#2b2b2b"
            radius: 12
        }
        RowLayout {
            anchors.fill: parent
            spacing: 10
            Label {
                text: bandeauGlissement.texte
                color: "#ffffff"
                wrapMode: Text.Wrap
                font.pointSize: fenetre.tailleBase * 1.15
                Layout.fillWidth: true
                Layout.leftMargin: 8
            }
            // Un gros rond, une flèche de retour : la cible du pouce.
            RoundButton {
                id: boutonAnnuler
                Layout.preferredWidth: 56
                Layout.preferredHeight: 56
                highlighted: true
                Accessible.name: qsTr("Annuler")
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Annuler")
                onClicked: fenetre.annulerGlissement()
                contentItem: Canvas {
                    property color encre: "#ffffff"
                    onPaint: {
                        var c = getContext("2d")
                        c.reset()
                        var w = width, h = height
                        var cx = w * 0.53, cy = h * 0.56, r = w * 0.22
                        c.strokeStyle = encre
                        c.fillStyle = encre
                        c.lineWidth = Math.max(2, w * 0.08)
                        c.lineCap = "round"
                        c.beginPath()
                        c.arc(cx, cy, r, Math.PI, Math.PI * 2.3, false)
                        c.stroke()
                        var ax = cx - r, ay = cy
                        c.beginPath()
                        c.moveTo(ax - w * 0.12, ay - h * 0.03)
                        c.lineTo(ax + w * 0.12, ay - h * 0.03)
                        c.lineTo(ax, ay + h * 0.15)
                        c.closePath()
                        c.fill()
                    }
                }
            }
        }
    }

    // Vue tactile : « Nouveau message » en bouton flottant, en bas à droite de
    // la liste — l'usage d'Android.
    RoundButton {
        visible: fenetre.tactile && fenetre.vue === 1 && fenetre.module === "courrier"
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 16
        z: 10
        width: 58
        height: 58
        text: "+"
        font.pixelSize: 30
        highlighted: true
        Accessible.name: qsTr("Nouveau message")
        onClicked: fenetre.rediger("nouveau")
    }

    // Vue tactile : le menu ⋮ — « Comptes… », « Réglages… » et « Affichage… » ouvrent leurs
    // menus à part (des sous-menus se choisissaient mal au doigt), puis ce que
    // la barre de bureau montre en boutons.
    Menu {
        id: menuPlus
        onAboutToShow: width = fenetre.largeurMenu(menuPlus)
        MenuItem {
            text: qsTr("Nouveau message")
            onTriggered: fenetre.rediger("nouveau")
        }
        MenuItem {
            text: qsTr("Toutes les BàL")
                  + (fenetre.nonLusReceptions > 0 ? "  (" + fenetre.nonLusReceptions + ")" : "")
            onTriggered: fenetre.ouvrirBoitesUnifiees()
        }
        MenuItem {
            text: qsTr("Carnet d'adresses…")
            onTriggered: dlgCarnet.open()
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Comptes…")
            onTriggered: Qt.callLater(function() {
                menuComptes.popup(boutonPlus, boutonPlus.width - Math.max(menuComptes.width, 200), boutonPlus.height)
            })
        }
        MenuItem {
            text: qsTr("Réglages…")
            onTriggered: Qt.callLater(function() {
                menuReglages.popup(boutonPlus, boutonPlus.width - Math.max(menuReglages.width, 200), boutonPlus.height)
            })
        }
        MenuItem {
            text: qsTr("Affichage…")
            onTriggered: Qt.callLater(function() {
                menuAffichage.popup(boutonPlus, boutonPlus.width - Math.max(menuAffichage.width, 200), boutonPlus.height)
            })
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Actualiser")
            onTriggered: boite.actualiser()
        }
        MenuItem {
            text: qsTr("Dossiers masqués")
            checkable: true
            checked: reglages.afficherMasques
            onTriggered: {
                reglages.afficherMasques = checked
                fenetre.rafraichirArborescence()
            }
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Aide")
            onTriggered: dlgAide.open()
        }
        MenuItem {
            text: qsTr("À propos de MMail…")
            onTriggered: dlgAPropos.open()
        }
    }

    // ------------------------------------------------------------- volets
    // La place de l'agenda : la vue la quitte pour sa propre fenêtre
    // (FenetreAgenda.qml) et y revient à sa fermeture, au même rang parmi
    // les volets.
    Item {
        id: placeAgenda
        anchors.fill: parent
        anchors.topMargin: bandeauVersion.height + bandeauRendu.height
        visible: fenetre.module === "agenda" && !fenetre.fenetreAgenda
        Agenda {
            id: vueAgenda
            anchors.fill: parent
            boite: boite
            compact: fenetre.fenetreAgenda ? fenetre.fenetreAgenda.compact : fenetre.compact
            tactile: fenetre.tactile
            accent: fenetre.accent
            texteAccent: fenetre.texteAccent
            separee: !!fenetre.fenetreAgenda
            onAnnoncer: function(texte, erreur) {
                if (fenetre.fenetreAgenda)
                    fenetre.fenetreAgenda.annoncer(texte, erreur)
                else
                    fenetre.annoncer(texte, erreur)
            }
            onDemanderVisio: function(adresse) { fenetre.demanderVisio(adresse) }
            onFenetreDemandee: fenetre.fenetreAgenda ? fenetre.rattacherEtMontrerAgenda() : fenetre.ouvrirFenetreAgenda()
        }
    }

    // Rappels de l'agenda : contrôlés toutes les 30 secondes, quel que soit
    // le module affiché ; la fenêtre clignote dans la barre des tâches.
    Timer {
        interval: 30 * 1000
        repeat: true
        running: true
        triggeredOnStart: true
        onTriggered: fenetre.verifierRappels()
    }

    // Scénario « agenda-ecriture » : demain à 10 h, un événement créé,
    // retrouvé dans la vue, renommé, puis supprimé — chaque étape après la
    // relecture de l'agenda qui suit l'écriture.
    function etapeEcriture() {
        var e = fenetre.essai
        var demain = new Date()
        demain.setDate(demain.getDate() + 1)
        var jour = Qt.formatDate(demain, "yyyy-MM-dd")
        var trouver = function(titre) {
            var v = JSON.parse(boite.vueAgenda("jour", jour))
            return (v.fiches || []).find(function(f) { return f.titre === titre })
        }
        e.etape = e.etape || 0
        if (e.etape === 0) {
            var modifiables = JSON.parse(boite.agendas()).filter(function(a) { return a.ecriture })
            console.log("scenario: agendas modifiables", modifiables.length)
            if (modifiables.length === 0)
                return
            e.etape = 1
            boite.enregistrerEvenement(JSON.stringify({
                agenda: modifiables[0].id, titre: "Essai d'écriture MMail", lieu: "Salle 2",
                journee: false, debut: jour + "T10:00", fin: jour + "T11:00", rappel: 15
            }))
        } else if (e.etape === 1) {
            var f = trouver("Essai d'écriture MMail")
            console.log("scenario: créé", !!f, f ? f.quand + " | " + f.lieu : "")
            if (!f)
                return
            var s = JSON.parse(boite.saisieEvenement(f.objet, f.occurrence, true))
            console.log("scenario: formulaire", s.debut, s.fin, "rappel", s.rappel)
            s.titre = "Essai d'écriture MMail (modifié)"
            s.debut = jour + "T15:00"
            s.fin = jour + "T16:30"
            e.etape = 2
            boite.enregistrerEvenement(JSON.stringify(s))
        } else if (e.etape === 2) {
            var g = trouver("Essai d'écriture MMail (modifié)")
            console.log("scenario: modifié", !!g, g ? g.quand : "")
            if (!g)
                return
            e.etape = 3
            boite.supprimerEvenement(g.objet, g.occurrence, true)
        } else if (e.etape === 3) {
            e.etape = 4
            console.log("scenario: supprimé", !trouver("Essai d'écriture MMail (modifié)"))
        }
    }

    // « accepte », « refuse »… : le verbe d'une réponse à une invitation.
    function verbeReponse(statut) {
        return { "ACCEPTED": qsTr("accepte"), "DECLINED": qsTr("refuse"), "TENTATIVE": qsTr("accepte provisoirement"),
                 "DELEGATED": qsTr("délègue") }[statut] || qsTr("répond à")
    }

    function libelleReponse(statut) {
        return { "ACCEPTED": qsTr("acceptée"), "DECLINED": qsTr("refusée"), "TENTATIVE": qsTr("provisoire"),
                 "NEEDS-ACTION": qsTr("en attente") }[statut] || statut
    }

    // Ce que le bandeau dit de l'invitation au regard de l'agenda.
    function etatInvitation() {
        var i = fenetre.invitation
        var inv = i.invitation || {}
        if (!inv.methode)
            return ""
        if (i.planification === false && inv.methode === "REQUEST")
            return qsTr("Le serveur d'agenda de cette boîte ne transmet pas les réponses : répondez depuis le webmail.")
        if (inv.methode === "REPLY")
            return i.inscrite ? qsTr("Réponse inscrite dans l'agenda.")
                 : i.dansAgenda ? qsTr("Réponse déjà inscrite dans l'agenda.")
                 : qsTr("Cette réunion n'est pas dans l'agenda de cette boîte.")
        if (inv.methode === "CANCEL")
            return i.dansAgenda ? "" : qsTr("Elle n'est pas, ou plus, dans l'agenda.")
        var texte = ""
        if (i.dansAgenda && i.maReponse && i.maReponse !== "NEEDS-ACTION")
            texte = qsTr("Votre réponse : %1.").arg(libelleReponse(i.maReponse))
        else if (i.dansAgenda)
            texte = qsTr("Dans l'agenda, en attente de votre réponse.")
        if (i.sequenceAgenda > inv.sequence)
            texte += (texte.length > 0 ? " " : "") + qsTr("Une version plus récente de cette réunion est déjà dans l'agenda.")
        return texte
    }

    function donnerSuite(action) {
        var i = fenetre.invitation
        fenetre.reponseInvitation = action
        if (action === "RETIRER")
            boite.retirerAnnulee(i.compte, i.ical)
        else
            boite.repondreInvitation(i.compte, i.ical, action)
    }

    function verifierRappels() {
        var liste = JSON.parse(boite.rappelsEchus())
        popupRappels.rappels = liste
        if (liste.length === 0) {
            popupRappels.close()
            return
        }
        if (!popupRappels.opened) {
            popupRappels.open()
            fenetre.alert(0)
        }
    }

    PopupRappels { id: popupRappels }

    // Agendas tenus à jour en arrière-plan, quel que soit le module affiché :
    // un quart d'heure, et peu après la connexion d'un compte.
    Timer {
        id: minuteurAgendas
        interval: 15 * 60 * 1000
        repeat: true
        running: true
        onTriggered: {
            interval = 15 * 60 * 1000
            boite.synchroniserAgendas(false)
        }
    }

    // Modèles des volets, à la racine depuis le découpage de la 0.5.16 : la
    // fenêtre, les scénarios et les réactions au noyau s'en servent.
    ListModel { id: modeleFavoris }
    ListModel { id: modeleArborescence }
    ListModel {
        id: modeleMessages
        // La vue ne connaît que les champs présents à son premier
        // remplissage : ceux des résultats d'une recherche dans
        // toutes les boîtes (dossier de chaque message) sont donc
        // déclarés d'avance, puis la ligne est retirée.
        ListElement {
            uid: 0; h: 0; expediteur: ""; adresse: ""; destinataires: ""; sujet: ""; date: ""; taille: 0
            lu: false; repondu: false; reponduTous: false; transfere: false; pieces: false
            suivi: false; importance: 0; motsCles: ""
            compte: 0; chemin: ""; dossier: ""; role: ""; cheminAffiche: ""
            groupe: ""
        }
        Component.onCompleted: clear()
    }
    TriMessages {
        id: triMessages
        choisi: reglages.triListe
        rechercheGlobale: fenetre.rechercheGlobale
        listeMulti: fenetre.listeMulti
        roleCourant: fenetre.roleCourant
        modele: modeleMessages
    }

    SplitView {
        id: volets
        anchors.fill: parent
        anchors.topMargin: bandeauVersion.height + bandeauRendu.height
        orientation: Qt.Horizontal
        visible: fenetre.module === "courrier"

        VoletArborescence { id: colonneArborescence }

        VoletListe { id: colonneListe }

        VoletLecture { id: colonneLecture }
    }

    // ------------------------------------------------------ barre d'information
    //
    // À gauche, ce qui est ouvert et ce qu'il contient ; au milieu, le dernier
    // message de l'application, qui s'efface de lui-même ; à droite, l'état du
    // presse-papier, des déplacements et de la synchronisation.
    footer: ToolBar {
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 8
            spacing: 14
            Label {
                text: fenetre.lienSurvole.length > 0 ? fenetre.libelleLien(fenetre.lienSurvole) : fenetre.infoDossier
                color: fenetre.lienSurvole.length > 0 ? fenetre.texteAccent : fenetre.palette.windowText
                elide: Text.ElideRight
                maximumLineCount: 1
                Layout.fillWidth: true
                Layout.minimumWidth: 120
            }
            // Coupé, le message se lit en entier au survol, et ne s'efface pas
            // tant que le pointeur est dessus (revue du 08/12).
            Label {
                id: etiquettePassager
                objectName: "messagePassager"
                visible: text.length > 0
                text: fenetre.passager
                color: fenetre.passagerErreur ? fenetre.couleurAlerte : palette.windowText
                elide: Text.ElideRight
                maximumLineCount: 1
                Layout.maximumWidth: fenetre.width * 0.4
                HoverHandler {
                    id: survolPassager
                    onHoveredChanged: {
                        if (hovered)
                            minuteurPassager.stop()
                        else if (fenetre.passager.length > 0)
                            minuteurPassager.restart()
                    }
                }
                ToolTip.visible: survolPassager.hovered && etiquettePassager.truncated
                ToolTip.delay: 400
                ToolTip.text: fenetre.passager
            }
            Label {
                visible: reglePresse.restant > 0
                text: qsTr("presse-papier protégé %1 s").arg(reglePresse.restant)
                opacity: 0.75
            }
            Label {
                visible: boite.enAttente > 0
                text: fenetre.accord(boite.enAttente, qsTr("déplacement en attente"), qsTr("déplacements en attente"))
            }
            Label {
                text: fenetre.etatSynchro()
                opacity: 0.75
                elide: Text.ElideMiddle
                maximumLineCount: 1
                Layout.maximumWidth: fenetre.width * 0.5
                // Messages en attente du réseau : un clic les rouvre (0.6.34).
                font.underline: fenetre.envoisEnAttente > 0
                TapHandler {
                    enabled: fenetre.envoisEnAttente > 0
                    onTapped: fenetre.montrerEnAttente()
                }
                ToolTip.visible: survolAttente.hovered && fenetre.envoisEnAttente > 0
                ToolTip.text: qsTr("Ces messages repartiront seuls au retour du réseau. Cliquez pour les rouvrir.")
                HoverHandler { id: survolAttente }
            }
        }
    }

    // Message passager : il s'efface au bout de quelques secondes — plus
    // longtemps pour une erreur.
    property string passager: ""
    property bool passagerErreur: false
    // Ce que font les comptes (0.6.22) : compte, dossier, avancement, durée
    // restante, relu à la seconde — au lieu d'un « Synchronisation… » muet.
    property string activite: ""
    Timer {
        interval: 1000
        repeat: true
        running: true
        onTriggered: fenetre.activite = boite.activiteEnCours()
    }
    // Rédactions fermées dès « Envoyer » dont l'envoi n'a pas encore
    // abouti (0.6.22), cf. Redaction.envoyer.
    property int envoisEnCours: 0
    // Messages pas partis faute de réseau, qui repartiront seuls (0.6.34).
    property int envoisEnAttente: 0
    // Fenêtre principale fermée pendant un envoi : MMail se ferme dès qu'il
    // a abouti (un second clic ferme tout de suite).
    property bool fermetureApresEnvoi: false
    property string infoDossier: ""
    property var derniereSynchro: null
    // Dernière synchronisation de chaque dossier depuis le lancement
    // (0.6.21, « Propriétés… ») : « compte \u0001 chemin » → Date.
    property var synchrosDossiers: ({})

    Timer {
        id: minuteurPassager
        onTriggered: fenetre.passager = ""
    }

    // ---------------------------------------------------------- mise à jour
    function texteMiseAJour() {
        var v = versionNouvelle
        var autorisation = installeur.pourTousLesUtilisateurs()
                ? " " + qsTr("Windows demandera l'autorisation d'un administrateur.") : ""
        switch (etatMiseAJour) {
        case "proposee":
            if (genreMiseAJour.length === 0)
                return qsTr("Une nouvelle version de MMail est disponible : %1 (vous utilisez la %2).")
                       .arg(v).arg(miseAJour.versionActuelle())
            return qsTr("MMail %1 est disponible — vous utilisez la %2 (<a href=\"%3\">nouveautés</a>). L'installer :")
                   .arg(v).arg(miseAJour.versionActuelle()).arg(pageVersion) + autorisation
        case "telechargement":
            return qsTr("Téléchargement de MMail %1… %2 %").arg(v).arg(progressionMiseAJour)
        case "prete":
            if (genreMiseAJour === "appimage")
                return qsTr("MMail %1 est installé : redémarrez MMail pour l'utiliser.").arg(v)
            return qsTr("MMail %1 est prêt : redémarrez MMail pour l'installer. Les rédactions en cours sont gardées.")
                   .arg(v) + autorisation
        case "echec":
            return qsTr("La mise à jour vers MMail %1 n'a pas abouti — %2").arg(v).arg(erreurMiseAJour)
        }
        return ""
    }

    function versionDisponible(version, page) {
        versionNouvelle = version
        pageVersion = page
        var choix = reglagesMiseAJour.version === version ? reglagesMiseAJour.choix : ""
        if (choix === "jamais") {
            etatMiseAJour = ""
        } else if (genreMiseAJour.length > 0 && (choix === "maintenant" || choix === "fermeture")) {
            // Choix déjà fait : le paquet est repris, ou retrouvé intact.
            if (etatMiseAJour !== "prete")
                telechargerMiseAJour()
        } else {
            etatMiseAJour = "proposee"
        }
        if (essai && essai.scenario.indexOf("mise-a-jour") === 0)
            scenarios.etapeScenarioMiseAJour("proposee")
    }

    function choisirMiseAJour(choix) {
        reglagesMiseAJour.version = versionNouvelle
        reglagesMiseAJour.choix = choix
        if (choix === "jamais") {
            etatMiseAJour = ""
            annoncer(qsTr("La version %1 ne sera plus proposée ; son lien reste dans « À propos de MMail ».")
                     .arg(versionNouvelle), false)
            return
        }
        if (choix === "fermeture")
            annoncer(qsTr("MMail %1 sera installé à la fermeture de MMail.").arg(versionNouvelle), false)
        telechargerMiseAJour()
    }

    function telechargerMiseAJour() {
        erreurMiseAJour = ""
        progressionMiseAJour = 0
        // « À la fermeture » : en silence, sauf échec.
        etatMiseAJour = reglagesMiseAJour.choix === "maintenant" ? "telechargement" : ""
        miseAJour.telecharger(versionNouvelle, genreMiseAJour, installeur.destination(versionNouvelle))
    }

    function miseAJourPrete(version, fichier) {
        if (version !== versionNouvelle)
            return
        fichierMiseAJour = fichier
        // Installé à la fermeture, quoi qu'il arrive ; « Redémarrer » rouvre MMail.
        installeur.programmer(fichier, false)
        etatMiseAJour = reglagesMiseAJour.choix === "maintenant" ? "prete" : ""
        if (essai && essai.scenario.indexOf("mise-a-jour") === 0)
            scenarios.etapeScenarioMiseAJour("prete")
    }

    function miseAJourEchouee(version, message) {
        erreurMiseAJour = message
        etatMiseAJour = "echec"
        if (essai && essai.scenario.indexOf("mise-a-jour") === 0)
            scenarios.etapeScenarioMiseAJour("echec")
    }

    // Les rédactions ouvertes sont gardées sur le poste à la fermeture, et
    // reproposées au démarrage suivant.
    function redemarrerPourMettreAJour() {
        installeur.programmer(fichierMiseAJour, true)
        Qt.quit()
    }

    // Paquets d'une version installée ou abandonnée, téléchargements
    // interrompus : effacés au démarrage.
    function nettoyerMisesAJour() {
        if (genreMiseAJour.length === 0)
            return
        var garder = reglagesMiseAJour.choix !== "jamais" && reglagesMiseAJour.version.length > 0
                ? installeur.destination(reglagesMiseAJour.version) : ""
        miseAJour.nettoyer(genreMiseAJour, installeur.dossier(), garder)
    }

    function annoncer(texte, erreur) {
        if (!texte || texte.length === 0)
            return
        passager = texte
        passagerErreur = erreur
        minuteurPassager.interval = erreur ? 12000 : 6000
        // Sous le pointeur, il attend que celui-ci s'en aille.
        if (survolPassager.hovered)
            minuteurPassager.stop()
        else
            minuteurPassager.restart()
    }

    Connections {
        target: boite
        function onErreurChanged() {
            if (boite.erreur.length > 0)
                fenetre.annoncer(boite.erreur, true)
        }
    }

    /// « 1 message », « 3 messages » : qsTr ne sait accorder qu'avec un
    /// fichier de traduction, que l'application n'a pas (elle est en français).
    function accord(n, singulier, pluriel) {
        return n + " " + (n > 1 ? pluriel : singulier)
    }

    function etatSynchro() {
        if (envoisEnAttente > 0)
            return accord(envoisEnAttente, qsTr("message en attente du réseau"), qsTr("messages en attente du réseau"))
                   + (envoisEnCours > 0 || activite.length > 0 ? "  ·  " + etatActivite() : "")
        return etatActivite()
    }

    function etatActivite() {
        if (envoisEnCours > 0 && activite.length === 0)
            return accord(envoisEnCours, qsTr("message en cours d'envoi"), qsTr("messages en cours d'envoi"))
        if (activite.length > 0)
            return (envoisEnCours > 0 ? accord(envoisEnCours, qsTr("message en cours d'envoi"),
                                               qsTr("messages en cours d'envoi")) + "  ·  " : "") + activite
        if (boite.occupe)
            return qsTr("Synchronisation…")
        if (!derniereSynchro)
            return qsTr("Hors ligne")
        function deux(n) { return (n < 10 ? "0" : "") + n }
        return qsTr("À jour à %1").arg(deux(derniereSynchro.getHours()) + ":" + deux(derniereSynchro.getMinutes()))
    }

    /// Compte et dossier ouverts, leurs compteurs, et la sélection s'il y en a
    /// plusieurs.
    function majInfoDossier() {
        if (vueUnifiee) {
            var nonLusReception = nonLusReceptions
            infoDossier = qsTr("Toutes les boîtes de réception") + "  —  "
                    + accord(modeleMessages.count, qsTr("message"), qsTr("messages"))
                    + (modeleMessages.count >= 1000 ? qsTr(" (les plus récents)") : "")
                    + (nonLusReception > 0 ? ", " + accord(nonLusReception, qsTr("non lu"), qsTr("non lus")) : "")
            return
        }
        if (rechercheGlobale) {
            var boiteCherchee = rechercheCompte > 0 ? compteParId(rechercheCompte) : null
            infoDossier = (boiteCherchee ? qsTr("%1, tous dossiers").arg(boiteCherchee.adresse) : qsTr("Toutes les boîtes"))
                    + (rechercheNonLus ? qsTr(", non lus") : "")
                    + (rechercheObjetSeul ? qsTr(", objet et expéditeur") : "") + "  —  "
                    + (rechercheNonLusSeuls ? accord(modeleMessages.count, qsTr("message"), qsTr("messages"))
                       + (modeleMessages.count >= 500 ? qsTr(" (les plus récents)") : "")
                    : modeleMessages.count >= 500
                    ? qsTr("recherche « %1 » : les 500 plus récents, précisez la recherche").arg(recherche)
                    : qsTr("recherche « %1 » : %2").arg(recherche)
                      .arg(accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats"))))
                    + (boite.rechercheApprochee() ? qsTr(", fautes de frappe tolérées") : "")
            return
        }
        if (boite.dossierCourant.length === 0) {
            var n = listeComptes().length
            infoDossier = n === 0 ? qsTr("Aucun compte")
                                  : accord(n, qsTr("compte"), qsTr("comptes")) + qsTr(", aucun dossier ouvert")
            return
        }
        var ligne = null
        for (var i = 0; i < modeleArborescence.count; ++i) {
            var l = modeleArborescence.get(i)
            if (l.genre === "dossier" && l.compte === boite.compteCourant && l.chemin === boite.dossierCourant) {
                ligne = l
                break
            }
        }
        // Un dossier d'une boîte partagée se dit de cette boîte (0.6.25).
        var texte = ligne ? (ligne.proprietaire || ligne.adresse) + " › " + libelleLigne(ligne) : boite.dossierCourant
        if (rechercheNonLusSeuls) {
            texte += "  —  " + qsTr("non lus seulement : %1")
                    .arg(accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
                    + (modeleMessages.count >= 500 ? qsTr(" (les plus récents)") : "")
        } else if (recherche.length > 0) {
            texte += "  —  " + (modeleMessages.count >= 500
                    ? qsTr("recherche « %1 » : les 500 plus récents, précisez la recherche").arg(recherche)
                    : qsTr("recherche « %1 » : %2").arg(recherche)
                      .arg(accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats"))))
                    + (!rechercheObjetSeul ? ""
                       : dossierDEnvoi ? qsTr(", objet et destinataires seulement")
                       : qsTr(", objet et expéditeur seulement"))
                    // Rien d'exact dans l'index (0.6.22).
                    + (boite.rechercheApprochee() ? qsTr(", fautes de frappe tolérées") : "")
        } else {
            var total = ligne ? ligne.messages : modeleMessages.count
            texte += "  —  " + accord(total, qsTr("message"), qsTr("messages"))
            if (ligne && ligne.nonLus > 0)
                texte += ", " + accord(ligne.nonLus, qsTr("non lu"), qsTr("non lus"))
        }
        var choisis = Object.keys(selection).length
        if (choisis > 1)
            texte += "  —  " + accord(choisis, qsTr("sélectionné"), qsTr("sélectionnés"))
        infoDossier = texte
    }

    onSelectionChanged: majInfoDossier()

    // ------------------------------------------------------- presse-papier
    Timer {
        id: minuteurSelection
        interval: 300
        onTriggered: fenetre.copierSelectionAuto()
    }
    Timer {
        interval: 1000
        repeat: true
        running: reglePresse.restant > 0
        onTriggered: reglePresse.rafraichir(fenetre.maintenant())
    }
    Connections {
        target: pressePapier
        function onChange() {
            reglePresse.depot(pressePapier.texte, fenetre.maintenant())
        }
    }

    // Heure en secondes, telle que l'attend la règle du presse-papier.
    function maintenant() {
        return Date.now() / 1000
    }

    /// Pas de copie automatique sous Android : la barre d'Android a « Copier »,
    /// et chaque dépôt au presse-papier y fait paraître un aperçu (Android 13).
    function selectionChangee() {
        if (reglagesEdition.copieAuto && Qt.platform.os !== "android")
            minuteurSelection.restart()
    }

    /// Copie automatique : la sélection du message part au presse-papier une
    /// fois stabilisée, sauf si un autre logiciel vient d'y déposer quelque
    /// chose — ce contenu-là est protégé une minute.
    function copierSelectionAuto() {
        var texte = colonneLecture.vueCorps.selectedText
        if (!reglagesEdition.copieAuto || texte.length === 0)
            return
        if (!reglePresse.peutEcraser(maintenant())) {
            annoncer(qsTr("Presse-papier protégé : la sélection n'est pas copiée."), false)
            return
        }
        copierTexte(texte, sourceVisible ? "source" : "message")
    }

    /// Copie explicite, qui passe toujours : c'est l'utilisateur qui la demande.
    function copierTexte(texte, origine) {
        if (!texte || texte.length === 0)
            return
        // La règle apprend d'abord que l'écriture vient de nous : sous Linux,
        // le presse-papier signale le dépôt pendant même l'écriture, et la
        // règle y verrait sinon un dépôt étranger — MMail se protégerait
        // alors une minute contre sa propre copie.
        reglePresse.ecriture(texte, origine, maintenant())
        pressePapier.deposer(texte)
        annoncer(qsTr("Copié : %1.").arg(accord(texte.length, qsTr("caractère"), qsTr("caractères"))), false)
    }

    function copierChamp(champ) {
        var uids = uidsChoisis()
        if (uids.length !== 1)
            return
        var i = indexDe(uids[0])
        if (i >= 0)
            copierTexte(modeleMessages.get(i)[champ], "message")
    }

    // Les messages de l'application passent par la barre d'information :
    // « texte » pour une information, « erreur » pour un échec, en rouge et
    // plus longtemps. Chacun est vidé sitôt annoncé, pour qu'un message
    // identique au précédent s'annonce encore ; « dernier » garde le dernier
    // annoncé, pour les épreuves (revue du 08/12 : des erreurs passaient
    // pour des informations, et une erreur répétée ne se voyait plus).
    QtObject {
        id: messageEtat
        property string texte: ""
        property string erreur: ""
        property string dernier: ""
        onTexteChanged: annoncerPuisVider(false)
        onErreurChanged: annoncerPuisVider(true)
        function annoncerPuisVider(enErreur) {
            var t = enErreur ? erreur : texte
            if (t.length === 0)
                return
            dernier = t
            fenetre.annoncer(t, enErreur)
            if (enErreur)
                erreur = ""
            else
                texte = ""
        }
    }

    // ------------------------------------------------------------- rédaction
    Component {
        id: composantFenetreRedaction
        // ApplicationWindow et non Window : c'est elle qui transmet police et
        // palette aux éléments flottants (listes, menus, dialogues) — une
        // simple Window les laisse aux valeurs par défaut du système.
        ApplicationWindow {
            id: fenetreRedaction
            font: fenetre.font
            palette: fenetre.palette
            width: Math.min(900, Screen.desktopAvailableWidth - 40)
            height: Math.min(700, Screen.desktopAvailableHeight - 60)
            minimumWidth: 480
            minimumHeight: 360
            // Fenêtre indépendante, qui peut passer derrière la principale.
            transientParent: null
            visible: true
            color: fenetre.palette.window
            title: redaction ? redaction.titre : ""
            property alias redaction: chargeurFenetre.item
            onActiveChanged: if (active && redaction) fenetre.redactionActive = redaction.jeton
            function fermerRedaction() {
                redaction.fermetureConfirmee = true
                redaction.oublierGarde()
                if (fenetreRedaction.visible) {
                    fenetreRedaction.close()
                    return
                }
                // Cachée pendant l'envoi (0.6.22) : il ne reste qu'à la défaire.
                fenetre.oublierRedaction(redaction ? redaction.jeton : "")
                Qt.callLater(function() { fenetreRedaction.destroy() })
            }
            // Envoyée : cachée jusqu'à l'issue, sans être fermée (0.6.22).
            function cacherRedaction() {
                fenetreRedaction.visible = false
            }
            function montrerRedaction() {
                fenetreRedaction.visible = true
                fenetreRedaction.raise()
                fenetreRedaction.requestActivate()
            }
            Loader {
                id: chargeurFenetre
                anchors.fill: parent
                sourceComponent: composantRedaction
                onLoaded: item.conteneur = fenetreRedaction
            }
            Component.onCompleted: fenetre.poserGeometrie(fenetreRedaction, "redaction")
            onClosing: function(fermeture) {
                fenetre.noterGeometrie(fenetreRedaction, "redaction")
                if (redaction && redaction.modifie && !redaction.fermetureConfirmee) {
                    fermeture.accepted = false
                    // Fermeture demandée par le système (mise à jour, arrêt du
                    // poste) : il n'attendra peut-être pas la réponse.
                    redaction.garder()
                    redaction.demanderFermeture()
                    return
                }
                if (redaction)
                    redaction.oublierGarde()
                fenetre.oublierRedaction(redaction ? redaction.jeton : "")
                Qt.callLater(function() { fenetreRedaction.destroy() })
            }
        }
    }

    // ------------------------------------------------ fenêtre d'un message
    Component {
        id: composantFenetreMessage
        FenetreMessage {}
    }
    // Fenêtres de message ouvertes : gardées ici, sans quoi le ramasse-miettes
    // de JavaScript pourrait les détruire.
    property var fenetresMessage: []

    /// Double-clic sur un message (0.6.16, demande d'une utilisatrice
    /// précisée par le mainteneur le 23/10) : comme dans Outlook, le message s'ouvre
    /// dans sa fenêtre — ou une réponse, au choix (Affichage › Double-clic
    /// sur un message). Un brouillon se reprend.
    function doubleClicMessage(index) {
        if (dossierDeReprise)
            rediger("brouillon")
        else if (reglages.doubleClic === "reponse")
            // Le message passe « lu » comme avec sa fenêtre (demande d'un
            // utilisateur, 19/11) : c'est rediger() qui le marque, comme pour
            // toute réponse (23/11).
            rediger("repondre")
        else
            ouvrirFenetreMessage(index)
    }

    /// Passe « lu » le message de la ligne `index`, s'il ne l'est pas déjà.
    function marquerLigneLue(index) {
        if (index < 0 || index >= modeleMessages.count)
            return
        var l = modeleMessages.get(index)
        if (l.lu)
            return
        boite.marquerLuDans(listeMulti ? l.compte : boite.compteCourant,
                            listeMulti ? l.chemin : boite.dossierCourant, String(l.uid), true)
        modeleMessages.setProperty(index, "lu", true)
    }

    /// Ouvre le message de la ligne `index` dans sa fenêtre ; il passe « lu »
    /// aussitôt, quel que soit le réglage du volet de lecture.
    function ouvrirFenetreMessage(index) {
        if (index < 0 || index >= modeleMessages.count)
            return null
        var l = modeleMessages.get(index)
        var m = {
            compte: listeMulti ? l.compte : boite.compteCourant,
            chemin: listeMulti ? l.chemin : boite.dossierCourant,
            uid: l.uid,
            role: listeMulti ? (l.role || "") : roleCourant,
            sujet: l.sujet,
            expediteur: l.expediteur,
            adresse: l.adresse,
            date: l.date,
            lu: true,
            suivi: l.suivi,
            motsCles: l.motsCles || ""
        }
        var f = composantFenetreMessage.createObject(null, m)
        if (!f)
            return null
        fenetresMessage = fenetresMessage.concat([f])
        marquerLigneLue(index)
        f.raise()
        f.requestActivate()
        return f
    }

    function oublierFenetreMessage(f) {
        fenetresMessage = fenetresMessage.filter(function(x) { return x !== f })
    }

    // ------------------------------------------------------------- agenda à part
    Component {
        id: composantFenetreAgenda
        FenetreAgenda {
            id: fenetreAgendaSeparee
            font: fenetre.font
            palette: fenetre.palette
            Component.onCompleted: fenetre.poserGeometrie(fenetreAgendaSeparee, "agenda")
            onRendue: {
                // La vue revient d'abord : rien de ce qui suit ne doit
                // pouvoir la laisser dans une fenêtre fermée.
                fenetre.rattacherAgenda()
                fenetre.noterGeometrie(fenetreAgendaSeparee, "agenda")
                Qt.callLater(function() { fenetreAgendaSeparee.destroy() })
            }
            onCourrierDemande: {
                fenetre.module = "courrier"
                fenetre.raise()
                fenetre.requestActivate()
            }
        }
    }
    // L'agenda dans sa propre fenêtre (demande d'une utilisatrice, 18/12) :
    // la fenêtre, tant qu'elle est ouverte.
    property var fenetreAgenda: null
    // Fermeture de MMail : l'agenda rouvrira dans sa fenêtre.
    property bool agendaAPartGarde: false

    /// L'agenda dans sa propre fenêtre ; la principale revient au courrier.
    function ouvrirFenetreAgenda() {
        if (fenetreAgenda) {
            fenetreAgenda.raise()
            fenetreAgenda.requestActivate()
            return fenetreAgenda
        }
        if (tactile)
            return null
        var f = composantFenetreAgenda.createObject(null, { boite: boite, vue: vueAgenda })
        if (!f)
            return null
        fenetreAgenda = f
        vueAgenda.reglagesAgenda.fenetreSeparee = true
        if (module === "agenda")
            module = "courrier"
        f.raise()
        f.requestActivate()
        return f
    }

    /// Fenêtre de l'agenda fermée : la vue revient à sa place. Fermée avec
    /// MMail, elle rouvrira au lancement suivant ; fermée seule, non.
    function rattacherAgenda() {
        if (!fenetreAgenda)
            return
        vueAgenda.parent = placeAgenda
        fenetreAgenda = null
        if (!agendaAPartGarde)
            vueAgenda.reglagesAgenda.fenetreSeparee = false
    }

    /// « Rattacher » : la fenêtre de l'agenda se ferme, et l'agenda
    /// s'affiche dans la fenêtre principale, ramenée au premier plan.
    /// Fermée par sa croix, elle laisse la fenêtre principale où elle était.
    function rattacherEtMontrerAgenda() {
        if (fenetreAgenda)
            fenetreAgenda.close()
        if (fenetreAgenda)
            return
        module = "agenda"
        raise()
        requestActivate()
    }

    /// Onglet « Agenda », Ctrl+2 : l'agenda, dans sa fenêtre s'il y est.
    function montrerAgenda() {
        if (fenetreAgenda) {
            fenetreAgenda.raise()
            fenetreAgenda.requestActivate()
        } else {
            module = "agenda"
        }
    }

    /// Rang dans la liste d'un message désigné par son dossier, -1 s'il n'y
    /// est pas.
    function rangDuMessage(m) {
        if (!listeMulti && (m.compte !== boite.compteCourant || m.chemin !== boite.dossierCourant))
            return -1
        for (var i = 0; i < modeleMessages.count; ++i) {
            var l = modeleMessages.get(i)
            if (l.uid === m.uid && (!listeMulti || (l.compte === m.compte && l.chemin === m.chemin)))
                return i
        }
        return -1
    }

    /// Une fenêtre de message a marqué son message : sa ligne suit.
    function apresMarquageFenetre(m, champ, valeur) {
        var i = rangDuMessage(m)
        if (i < 0)
            return
        modeleMessages.setProperty(i, champ, valeur)
        if (uidCourant === m.uid && champ === "motsCles")
            majCategoriesAffichees()
    }

    /// Une fenêtre de message a supprimé ou déplacé son message : sa ligne
    /// quitte la liste, comme pour un déplacement fait d'ici.
    function retirerMessageDeLaListe(m) {
        var i = rangDuMessage(m)
        if (i < 0)
            return
        if (uidCourant === m.uid && boite.compteCourant === m.compte && boite.dossierCourant === m.chemin) {
            retirerDeLaListe([m.uid])
            return
        }
        var retires = enDeplacement
        retires[m.compte + "|" + m.chemin + "|" + m.uid] = true
        enDeplacement = retires
        deplacementsEnVol += 1
        modeleMessages.remove(i)
    }

    /// Répondre, transférer ou reprendre depuis la fenêtre d'un message ;
    /// vrai si la préparation est partie (la fenêtre marque alors son
    /// message « lu », cf. rediger()).
    function redigerDepuis(m, mode) {
        var r = ouvrirRedaction(m.compte)
        r.attendre(mode === "brouillon" ? qsTr("Reprise du brouillon…") : qsTr("Préparation…"))
        if (boite.preparerDans(m.compte, m.chemin, m.uid, mode, r.jeton, JSON.stringify(autresAdresses(m.compte))))
            return true
        r.echouer(boite.erreur.length > 0 ? boite.erreur : qsTr("Préparation impossible."))
        return false
    }

    /// « Créer un filtre… » depuis la fenêtre d'un message : le dialogue des
    /// filtres, dans la fenêtre principale ramenée devant.
    function creerFiltrePour(m, nom, adresse) {
        var compte = ""
        for (var c = 0; c < comptesConnus.length; ++c) {
            if (comptesConnus[c].compte === m.compte)
                compte = comptesConnus[c].adresse
        }
        fenetre.raise()
        fenetre.requestActivate()
        dlgFiltres.ouvrir({ nom: nom || adresse, actif: true, compte: compte, tout: true,
                            conditions: [{ champ: "expediteur", operateur: "est", valeur: adresse }],
                            lu: false, suivi: false, destination: "dossier", dossier: "", arreter: false })
    }

    Component {
        id: composantVoletRedaction
        Popup {
            id: voletRedaction
            parent: Overlay.overlay
            x: 0
            y: 0
            width: parent ? parent.width : 0
            height: parent ? parent.height : 0
            modal: true
            padding: 0
            closePolicy: Popup.NoAutoClose
            property alias redaction: chargeurVolet.item
            function fermerRedaction() {
                redaction.fermetureConfirmee = true
                redaction.oublierGarde()
                if (voletRedaction.opened) {
                    voletRedaction.close()
                    return
                }
                // Caché pendant l'envoi (0.6.22) : il ne reste qu'à le défaire.
                fenetre.oublierRedaction(redaction ? redaction.jeton : "")
                Qt.callLater(function() { voletRedaction.destroy() })
            }
            // Envoyé : caché jusqu'à l'issue, sans être défait (0.6.22).
            function cacherRedaction() {
                voletRedaction.close()
            }
            function montrerRedaction() {
                voletRedaction.open()
            }
            Loader {
                id: chargeurVolet
                anchors.fill: parent
                sourceComponent: composantRedaction
                onLoaded: item.conteneur = voletRedaction
            }
            onClosed: {
                if (redaction && (redaction.enEnvoi || redaction.enAttente))
                    return
                fenetre.oublierRedaction(redaction ? redaction.jeton : "")
                Qt.callLater(function() { voletRedaction.destroy() })
            }
        }
    }

    Component {
        id: composantRedaction
        Redaction {}
    }

    // ------------------------------------------------ ligne d'arborescence
    Component {
        id: ligneArborescence
        LigneArborescence {}
    }

    // ---------------------------------------------------- ligne de message
    Component {
        id: ligneMessage
        LigneMessage {}
    }

    MenuComptes { id: menuComptes }
    MenuReglages { id: menuReglages }

    Menu {
        id: menuAide
        onAboutToShow: width = fenetre.largeurMenu(menuAide)
        MenuItem {
            text: fenetre.tactile ? qsTr("Aide") : qsTr("Aide (F1)")
            onTriggered: dlgAide.open()
        }
        MenuItem {
            text: qsTr("Envoyer une suggestion…")
            onTriggered: fenetre.envoyerSuggestion()
        }
        MenuItem {
            text: qsTr("À propos de MMail…")
            onTriggered: dlgAPropos.open()
        }
    }

    MenuAffichage { id: menuAffichage }

    MenuPiece { id: menuPiece }

    // « Ouvrir avec… » : un logiciel du poste, pour cette fois ou pour toutes
    // les pièces de la même extension (décision 9). `sansLogiciel` : le
    // système n'en connaît aucun pour ce type, le choix est alors retenu
    // d'avance (cf. ouvrirPiece).
    FileDialog {
        id: dlgChoisirLogiciel
        property var piece: null
        property bool sansLogiciel: false
        function choisir(p, sans) {
            piece = p
            sansLogiciel = sans
            open()
        }
        title: qsTr("Ouvrir « %1 » avec…").arg(piece ? piece.nom : "")
        fileMode: FileDialog.OpenFile
        nameFilters: Qt.platform.os === "windows" ? [qsTr("Programmes (*.exe)"), qsTr("Tous les fichiers (*)")] : []
        onAccepted: dlgOuvrirAvec.ouvrir(piece, selectedFile.toString(), sansLogiciel)
    }

    DialogueOuvrirAvec { id: dlgOuvrirAvec }

    DialogueLogiciels { id: dlgLogiciels }

    DialogueExpediteursConfiance { id: dlgExpediteursConfiance }
    DialogueMessagerie { id: dlgMessagerie }

    FileDialog {
        id: dlgEnregistrerPiece
        property var piece: null
        property int uid: 0
        title: qsTr("Enregistrer la pièce jointe")
        fileMode: FileDialog.SaveFile
        onAccepted: {
            var fichier = selectedFile.toString()
            // Android : l'adresse d'un document (content:), que le lanceur
            // fait remplir (0.7.5), et pas un dossier à reproposer.
            if (!fichier.startsWith("content:"))
                reglagesPieces.dernierDossier = fichier.substring(0, fichier.lastIndexOf("/"))
            boite.enregistrerPiece(uid, piece.indice, lanceur.relaisEnregistrement(fichier, piece.nom))
        }
    }

    // Clic droit sur l'objet ou l'expéditeur du message affiché ; dans la
    // fenêtre du message, aussi sur les destinataires.
    Menu {
        id: menuEnTete
        property string texteChoisi: ""
        // Texte entier de la ligne cliquée, et ses correspondants, chacun
        // à ajouter aux contacts ou à voir dans le carnet (0.6.20).
        property string ligne: ""
        property var correspondants: []
        font.pointSize: fenetre.tailleColonne("message")
        onAboutToShow: {
            var liste = fenetre.correspondantsDe(ligne)
            for (var i = 0; i < liste.length; ++i)
                liste[i].fiche = boite.ficheDeAdresse(liste[i].adresse)
            correspondants = liste
            width = fenetre.largeurMenu(menuEnTete)
        }
        onClosed: ligne = ""
        MenuItem {
            text: qsTr("Copier")
            enabled: menuEnTete.texteChoisi.length > 0
            onTriggered: fenetre.copierTexte(menuEnTete.texteChoisi, "message")
        }
        MenuItem {
            text: qsTr("Copier l'adresse de l'expéditeur")
            enabled: fenetre.adresseAffichee.length > 0
            onTriggered: fenetre.copierTexte(fenetre.adresseAffichee, "message")
        }
        MenuItem {
            text: qsTr("Copier l'objet")
            enabled: colonneLecture.sujetAffiche.text.length > 0
            onTriggered: fenetre.copierTexte(colonneLecture.sujetAffiche.text, "message")
        }
        MenuSeparator {
            visible: menuEnTete.correspondants.length > 0
            height: visible ? implicitHeight : 0
        }
        Instantiator {
            model: menuEnTete.correspondants
            delegate: MenuItem {
                required property var modelData
                readonly property string qui: modelData.nom.length > 0 ? modelData.nom : modelData.adresse
                text: modelData.fiche > 0 ? qsTr("Voir %1 dans le carnet d'adresses").arg(qui)
                                          : qsTr("Ajouter %1 aux contacts…").arg(qui)
                onTriggered: {
                    if (modelData.fiche > 0)
                        dlgCarnet.ouvrirSur(modelData.adresse)
                    else
                        dlgFiche.ouvrirNouveau(JSON.parse(boite.ficheCorrespondant(modelData.nom, modelData.adresse)))
                }
            }
            onObjectAdded: function(indice, objet) { menuEnTete.insertItem(menuEnTete.count, objet) }
            onObjectRemoved: function(indice, objet) { menuEnTete.removeItem(objet) }
        }
    }

    Menu {
        id: menuCorps
        font.pointSize: fenetre.tailleColonne("message")
        onAboutToShow: width = fenetre.largeurMenu(menuCorps)
        MenuItem {
            text: qsTr("Copier")
            enabled: colonneLecture.vueCorps.selectedText.length > 0
            onTriggered: fenetre.copierTexte(colonneLecture.vueCorps.selectedText, fenetre.sourceVisible ? "source" : "message")
        }
        MenuItem {
            text: qsTr("Tout sélectionner")
            onTriggered: colonneLecture.vueCorps.selectAll()
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Copier la sélection automatiquement")
            checkable: true
            checked: reglagesEdition.copieAuto
            onTriggered: reglagesEdition.copieAuto = checked
        }
    }

    MenuMessage { id: menuMessage }

    MenuDossier { id: menuDossier }

    MenuCompte { id: menuCompte }

    // Impression du message affiché (0.6.3) : en-tête, puis le message tel
    // que le volet le montre ; ou enregistrement en PDF.
    Impression { id: impression }
    function enteteImpression() {
        var e = function(t) { return String(t).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;") }
        var h = "<p style='font-size:13pt'><b>" + e(sujetCourant()) + "</b></p>"
              + "<p>" + e(colonneLecture.auteurAffiche.text) + "</p>"
        if (pieces.length > 0)
            h += "<p>" + e(qsTr("Pièces jointes : %1").arg(pieces.map(function(p) { return p.nom }).join(", "))) + "</p>"
        return h
    }
    function imprimerMessage() {
        if (uidCourant <= 0)
            return
        if (impression.imprimer(colonneLecture.vueCorps.textDocument, enteteImpression(), sujetCourant()))
            messageEtat.texte = qsTr("Message envoyé à l'imprimante.")
    }
    function nomDeFichier(texte) {
        var nom = String(texte).replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ").replace(/\s+/g, " ").trim()
        return (nom.length > 0 ? nom.substring(0, 80) : qsTr("Message")) + ".pdf"
    }
    FileDialog {
        id: choixPdf
        title: qsTr("Enregistrer le message en PDF")
        fileMode: FileDialog.SaveFile
        nameFilters: [qsTr("Documents PDF (*.pdf)")]
        defaultSuffix: "pdf"
        onAccepted: {
            var ok = impression.enregistrerPdf(colonneLecture.vueCorps.textDocument, fenetre.enteteImpression(),
                                               fenetre.sujetCourant(), selectedFile.toString())
            if (ok)
                messageEtat.texte = qsTr("Message enregistré en PDF.")
            else
                messageEtat.erreur = qsTr("Le PDF n'a pas pu être écrit.")
        }
    }
    function enregistrerPdf() {
        if (uidCourant <= 0)
            return
        choixPdf.currentFolder = impression.dossierDocuments()
        choixPdf.selectedFile = choixPdf.currentFolder + "/" + nomDeFichier(sujetCourant())
        choixPdf.open()
    }
    Shortcut {
        sequences: [StandardKey.Print]
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && fenetre.uidCourant > 0 && impression.disponible
        onActivated: fenetre.imprimerMessage()
    }

    Shortcut {
        sequences: [StandardKey.Delete]
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && Object.keys(fenetre.selection).length > 0
        onActivated: fenetre.supprimerSelection()
    }
    // Maj+Suppr, comme Outlook : effacer définitivement, sans passer par la
    // corbeille, après confirmation (revue du 08/12). Pas dans la liste de
    // toutes les boîtes, dont les messages viennent de plusieurs dossiers.
    Shortcut {
        sequence: "Shift+Del"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && !fenetre.listeMulti
                 && Object.keys(fenetre.selection).length > 0
        onActivated: fenetre.effacerSelection()
    }
    // Ctrl+Z, comme dans Outlook : défait la dernière suppression ou le
    // dernier déplacement (demande d'un utilisateur, 03/11/2026). Le champ de
    // recherche garde le sien.
    Shortcut {
        id: raccourciAnnuler
        sequences: [StandardKey.Undo]
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && boite.annulation.length > 0
                 && !colonneListe.champRecherche.activeFocus
        onActivated: fenetre.annuler()
    }
    // Raccourcis d'Outlook : déplacer, marquer lu, marquer non lu.
    Shortcut {
        sequence: "Ctrl+Shift+V"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && Object.keys(fenetre.selection).length > 0
        onActivated: fenetre.ouvrirDeplacer()
    }
    Shortcut {
        sequence: "Ctrl+Q"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert()
        onActivated: fenetre.marquerSelection(true)
    }
    Shortcut {
        sequence: "Ctrl+U"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert()
        onActivated: fenetre.marquerSelection(false)
    }
    // F5 seul, comme Outlook : le raccourci « Actualiser » du système vaut
    // aussi Ctrl+R sous GNOME (Zorin, Ubuntu), où il rendait Ctrl+R ambigu et
    // « Répondre » muet (revue du 08/12). Dans l'agenda, comme le bouton.
    Shortcut {
        sequence: "F5"
        onActivated: fenetre.module === "agenda" ? boite.synchroniserAgendas(true) : boite.actualiser()
    }
    // Courrier indésirable, comme dans Outlook.
    Shortcut {
        sequence: "Ctrl+Alt+J"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && Object.keys(fenetre.selection).length > 0 && !fenetre.dossierDeReprise
        onActivated: fenetre.signalerIndesirable()
    }
    // Insertion : pose ou retire le drapeau, comme dans Outlook.
    Shortcut {
        sequence: "Ins"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && Object.keys(fenetre.selection).length > 0
        onActivated: {
            var uids = fenetre.uidsChoisis()
            var i = fenetre.indexDe(uids[0])
            fenetre.basculerSuivi(uids, !(i >= 0 && modeleMessages.get(i).suivi))
        }
    }

    // Raccourcis d'Outlook pour la rédaction.
    // Dans l'agenda, un nouvel événement, comme Outlook (revue du 08/12) ;
    // sans agenda modifiable, un nouveau message.
    Shortcut {
        sequences: [StandardKey.New]
        enabled: !fenetre.dialogueOuvert()
        onActivated: {
            if (fenetre.module === "agenda" && vueAgenda.agendasModifiables().length > 0)
                vueAgenda.nouvelEvenement(vueAgenda.iso(vueAgenda.jour), -1, false)
            else
                fenetre.rediger("nouveau")
        }
    }
    Shortcut {
        sequence: "Ctrl+R"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && fenetre.uidCourant > 0
        onActivated: fenetre.rediger(fenetre.dossierDeReprise ? "brouillon" : "repondre")
    }
    Shortcut {
        sequence: "Ctrl+Shift+R"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && fenetre.uidCourant > 0
        onActivated: fenetre.rediger("repondre_tous")
    }
    Shortcut {
        sequence: "Ctrl+F"
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && fenetre.uidCourant > 0
        onActivated: fenetre.rediger("transferer")
    }
    // Rechercher, comme dans Outlook (Ctrl+F y transfère).
    Shortcut {
        sequence: "Ctrl+1"
        onActivated: fenetre.module = "courrier"
    }
    Shortcut {
        sequence: "Ctrl+2"
        onActivated: fenetre.montrerAgenda()
    }
    // Ctrl+E ou F3, comme Outlook.
    Shortcut {
        sequences: ["Ctrl+E", "F3"]
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert()
        onActivated: {
            colonneListe.champRecherche.forceActiveFocus()
            colonneListe.champRecherche.selectAll()
        }
    }
    Shortcut {
        sequences: [StandardKey.HelpContents]
        enabled: !fenetre.dialogueOuvert()
        onActivated: dlgAide.open()
    }
    Shortcut {
        sequences: [StandardKey.ZoomIn, "Ctrl+="]
        onActivated: fenetre.zoomer(fenetre.colonneActive, 1.1)
    }
    Shortcut {
        sequences: [StandardKey.ZoomOut]
        onActivated: fenetre.zoomer(fenetre.colonneActive, 1 / 1.1)
    }
    Shortcut {
        sequence: "Ctrl+0"
        onActivated: fenetre.poserZoom(fenetre.colonneActive, 1)
    }
    Shortcut {
        sequences: [StandardKey.SelectAll]
        enabled: fenetre.courrierActif && !fenetre.dialogueOuvert() && !colonneLecture.vueCorps.activeFocus
        onActivated: fenetre.toutChoisir()
    }

    DialogueCompte { id: dlgCompte }

    DialogueConsentement { id: dlgConsentement }

    DialogueIdentite { id: dlgIdentite }

    DialogueReprise { id: dlgReprise }
    DialoguePiecesModifiees { id: dlgPiecesModifiees }

    DialogueRestauration { id: dlgRestauration }

    DialogueLien { id: dlgLien }

    DialogueDeplacer { id: dlgDeplacer }

    DialogueAide { id: dlgAide }

    DialogueAPropos { id: dlgAPropos }

    DialogueFiltres { id: dlgFiltres }

    DialogueAbsence { id: dlgAbsence }

    // Sous Android : la page de connexion Microsoft intégrée (cf.
    // ConnexionIntegree.qml, absente du module ailleurs), chargée le temps de
    // la connexion seulement. Sa vue web ouvre une fenêtre native que Qt compte
    // parmi celles de l'application : chargée dès le lancement, elle restait
    // seule ouverte quand Retour fermait la fenêtre principale, et MMail ne
    // s'arrêtait plus — page blanche (retour du mainteneur du 21/10).
    Loader { id: chargeurConnexion }
    Connections {
        target: chargeurConnexion.item
        ignoreUnknownSignals: true
        function onClosed() {
            Qt.callLater(function() { chargeurConnexion.source = "" })
        }
        function onRetour(url) {
            if (!boite.terminerMicrosoft(url))
                messageEtat.erreur = qsTr("Retour de connexion inattendu : relancez « Ajouter un compte Microsoft… ».")
        }
        function onAbandon() {
            messageEtat.texte = qsTr("Connexion à Microsoft abandonnée.")
        }
    }

    DialogueCarnet { id: dlgCarnet }
    DialogueFiche { id: dlgFiche }
    DialogueNettoyage { id: dlgNettoyage }

    /// Correspondants nommés dans une ligne d'en-tête (« Nom <adresse>, … »,
    /// ou des adresses nues), sans doublon : `[{nom, adresse}]` (0.6.20).
    function correspondantsDe(texte) {
        texte = texte || ""
        // Une seule adresse entre chevrons (l'expéditeur) : tout ce qui la
        // précède est le nom, virgule comprise (« Dupont, Jean <…> »).
        var chevrons = texte.match(/<[^<>\s@]+@[^<>\s]+>/g) || []
        if (chevrons.length === 1) {
            var nom = texte.substring(0, texte.indexOf(chevrons[0])).trim().replace(/^"(.*)"$/, "$1").trim()
            return [{ nom: nom, adresse: chevrons[0].slice(1, -1) }]
        }
        var liste = [], vues = {}
        var motif = /(?:"([^"]*)"\s*|([^"<>,;]*?)\s*)<([^<>\s@]+@[^<>\s]+)>|([A-Za-z0-9._%+'-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,})/g
        var m
        while ((m = motif.exec(texte)) !== null) {
            var adresse = (m[3] || m[4] || "").trim()
            var cle = adresse.toLowerCase()
            if (adresse.length === 0 || vues[cle])
                continue
            vues[cle] = true
            liste.push({ nom: (m[1] || m[2] || "").trim(), adresse: adresse })
        }
        return liste
    }

    // « Créer un filtre… » sur un message : un filtre sur son expéditeur, pour
    // son compte, à compléter dans le dialogue des filtres.
    function creerFiltre() {
        var uids = uidsChoisis()
        if (uids.length === 0)
            return
        var r = null
        for (var i = 0; i < modeleMessages.count; ++i) {
            var m = modeleMessages.get(i)
            if (m.uid === uids[0] && (!listeMulti || cleResultat(m.compte, m.chemin, m.uid) === cleChoisie)) {
                r = m
                break
            }
        }
        if (!r)
            return
        var compte = listeMulti ? r.compte : boite.compteCourant
        var adresse = ""
        for (var c = 0; c < comptesConnus.length; ++c) {
            if (comptesConnus[c].compte === compte)
                adresse = comptesConnus[c].adresse
        }
        dlgFiltres.ouvrir({ nom: r.expediteur || r.adresse, actif: true, compte: adresse, tout: true,
                            conditions: [{ champ: "expediteur", operateur: "est", valeur: r.adresse }],
                            lu: false, suivi: false, destination: "dossier", dossier: "", arreter: false })
    }

    Dialog {
        id: dlgRetrait
        property int compteId: 0
        property string adresse: ""
        property string hote: ""
        function ouvrir(c, a, h) { compteId = c; adresse = a; hote = h; open() }
        title: qsTr("Retirer le compte")
        modal: true
        anchors.centerIn: Overlay.overlay
        // Largeur fixée ici, et non déduite du texte : sans quoi le texte, qui
        // se replie selon la largeur, et le dialogue se calculent l'un l'autre.
        width: Math.min(460, fenetre.width - 24)
        standardButtons: Dialog.Yes | Dialog.No
        Label {
            width: dlgRetrait.availableWidth
            wrapMode: Text.Wrap
            text: qsTr("Retirer %1 de MMail ? L'index local de ce compte et son mot de passe mémorisé sont effacés de ce poste. Rien n'est supprimé sur le serveur.").arg(dlgRetrait.adresse)
        }
        onAccepted: {
            coffre.effacer(fenetre.cle(adresse, hote))
            boite.retirerCompte(compteId)
            fenetre.viderListe()
        }
    }

    Dialog {
        id: dlgViderCorbeilles
        title: qsTr("Vider les corbeilles et indésirables ?")
        modal: true
        anchors.centerIn: Overlay.overlay
        width: Math.min(480, fenetre.width - 24)
        standardButtons: Dialog.Yes | Dialog.No
        RowLayout {
            width: dlgViderCorbeilles.availableWidth
            spacing: 12
            Avertissement {}
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Vider définitivement la corbeille et les dossiers d'indésirables (spam) de TOUS les comptes ? Les messages qui s'y trouvent sont effacés du serveur, sans repasser par une corbeille : l'action est irréversible.")
            }
        }
        onAccepted: {
            fenetre.messagesVides = 0
            boite.viderCorbeilles()
            messageEtat.texte = qsTr("Vidage des corbeilles et indésirables en cours…")
        }
    }

    DialogueViderDossier { id: dlgViderDossier }
    DialogueViderPartiellement { id: dlgViderPartiellement }
    DialogueEffacer { id: dlgEffacer }
    DialogueProprietesDossier { id: dlgProprietesDossier }

    DialogueNouveauDossier { id: dlgNouveauDossier }

    DialogueRenommerDossier { id: dlgRenommerDossier }

    DialogueSupprimerDossier { id: dlgSupprimerDossier }

    DialogueCategorie { id: dlgCategorie }

    DialogueCategories { id: dlgCategories }

    // « Créer mon apparence… » (0.6.37).
    DialogueApparence { id: dlgApparence }

    // ------------------------------------------------------ coffre et session
    Coffre {
        id: coffre

        onLu: function(cle, secret, trouve, erreur) {
            var compte = fenetre.compteParCle(cle)
            if (!compte)
                return
            // « Modifier le compte… » : nouveau serveur de lecture, le mot de
            // passe vient de l'ancienne clé.
            var nouveauHote = fenetre.changementsServeur[compte.adresse]
            if (nouveauHote !== undefined) {
                delete fenetre.changementsServeur[compte.adresse]
                if (trouve) {
                    // Le secret suit le serveur du compte dès maintenant :
                    // l'ancien l'avait accepté, et une faute dans le nouveau
                    // se corrige alors sans le ressaisir.
                    coffre.ecrire(fenetre.cle(compte.adresse, nouveauHote), secret)
                    fenetre.effacerDiscretement(cle)
                    boite.connecter(nouveauHote, compte.adresse, secret)
                } else {
                    fenetre.demanderCompte({ id: compte.id, adresse: compte.adresse, hote: nouveauHote,
                                             hoteEnvoi: compte.hoteEnvoi },
                                           qsTr("Mot de passe absent du coffre : saisissez-le."), true)
                }
                return
            }
            if (trouve) {
                boite.connecter(compte.hote, compte.adresse, secret)
                return
            }
            // « Se connecter… » : la fenêtre, comme avant. Au démarrage, le
            // compte passe en « erreur », sans fenêtre (0.6.31) : un appui sur
            // la mention l'ouvre.
            if (fenetre.gesteEnCours(compte.adresse)) {
                if (erreur.length > 0)
                    messageEtat.erreur = qsTr("Coffre du système indisponible : %1").arg(erreur)
                fenetre.finGeste(compte.adresse)
                fenetre.demanderCompte(compte, "")
                return
            }
            var motif = erreur.length > 0 ? qsTr("coffre du système indisponible (%1)").arg(erreur)
                      : fenetre.compteOAuth(compte.auth) ? qsTr("connexion absente du coffre du système")
                      : qsTr("mot de passe absent du coffre du système")
            boite.marquerErreur(compte.id, motif)
            fenetre.signalerErreurCompte(compte.adresse, motif)
        }
        onEcrit: function(cle, ok, erreur) {
            if (!ok)
                messageEtat.erreur = qsTr("Le coffre du système a refusé le mot de passe : %1").arg(erreur)
        }
        onEfface: function(cle, ok, erreur) {
            if (fenetre.effacementsDiscrets[cle]) {
                delete fenetre.effacementsDiscrets[cle]
                return
            }
            if (ok)
                messageEtat.texte = qsTr("Mot de passe retiré du coffre du système.")
            else
                messageEtat.erreur = qsTr("Retrait du coffre impossible : %1").arg(erreur)
        }
    }

    // Secrets à confier au coffre une fois la connexion acceptée par le
    // serveur : on n'y range jamais un mot de passe que le serveur a refusé.
    property var secretsAConserver: ({})
    // « Modifier le compte… » : nouveau serveur de lecture par adresse, en
    // attente du mot de passe du coffre.
    property var changementsServeur: ({})
    // Clés du coffre dont le retrait ne s'annonce pas.
    property var effacementsDiscrets: ({})
    // Dernier changement de serveur de lecture, jusqu'à la connexion.
    property var modificationEnCours: null
    // Comptes dont le mot de passe est à demander, l'un après l'autre.
    property var aDemander: []
    property var essai: null

    ReactionsNoyau {}

    // ------------------------------------------------------------- logique
    property var dernierDemande: null

    // Connexions lancées par la personne (ajout ou modification d'un compte,
    // « Se connecter… », reconnexion à Microsoft ou à Google), par adresse :
    // un refus y rouvre la fenêtre du compte. Une connexion automatique
    // (démarrage, réveil, reconnexion après une coupure) ne fait que passer
    // le compte en « erreur » ; un appui sur la mention ouvre sa fenêtre
    // (0.6.31, note du mainteneur du 28/10 : la fenêtre revenait à chaque lancement).
    property var gestesCompte: ({})

    function marquerGeste(adresse) {
        if (adresse)
            gestesCompte[adresse.toLowerCase()] = true
    }

    function gesteEnCours(adresse) {
        return !!adresse && gestesCompte[adresse.toLowerCase()] === true
    }

    function finGeste(adresse) {
        if (adresse)
            delete gestesCompte[adresse.toLowerCase()]
    }

    /// Connexion automatique en échec : le motif dans la barre d'état, et
    /// ce que la personne peut y faire.
    function signalerErreurCompte(adresse, motif) {
        messageEtat.erreur = qsTr("%1 : %2. Cliquez sur « erreur » à côté du compte pour vous reconnecter.")
                .arg(adresse).arg(motif)
        if (essai)
            console.log("scenario: erreur signalée |", adresse, "|", motif)
    }

    /// Appui sur la mention « erreur » d'un compte : sa fenêtre, motif
    /// compris (« Se reconnecter… » pour un compte Microsoft ou Google).
    function ouvrirErreurCompte(id, motif) {
        var c = compteParId(id)
        if (!c)
            return
        // Le noyau note « étape — motif » : l'étape ne dit rien à la personne.
        var note = motif.replace(/^(identifiants|connexion|reseau) — /, "")
        demanderCompte(c, note)
    }

    function cle(adresse, hote) {
        return adresse + "@" + hote
    }

    function listeComptes() {
        return JSON.parse(boite.comptes())
    }

    function compteParCle(c) {
        var comptes = listeComptes()
        for (var i = 0; i < comptes.length; ++i)
            if (cle(comptes[i].adresse, comptes[i].hote) === c)
                return comptes[i]
        return null
    }

    function compteParId(id) {
        var comptes = listeComptes()
        for (var i = 0; i < comptes.length; ++i)
            if (comptes[i].id === id)
                return comptes[i]
        return null
    }

    /// Trombone de la liste des messages, tracé plutôt que pris d'une police :
    /// le caractère 📎 n'existe pas partout, et une icône en couleur ne
    /// suivrait ni l'apparence ni la surbrillance. Dessiné sur une grille de
    /// 10 × 16, mise à l'échelle de la ligne.
    function dessinerTrombone(ctx, w, h, encre) {
        var x = function(v) { return v * w / 10 }
        var y = function(v) { return v * h / 16 }
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.2, w * 0.13)
        ctx.lineCap = "round"
        ctx.lineJoin = "round"
        ctx.beginPath()
        ctx.moveTo(x(7.5), y(5))
        ctx.lineTo(x(7.5), y(11.5))
        ctx.arc(x(5), y(11.5), x(2.5), 0, Math.PI, false)
        ctx.lineTo(x(2.5), y(3.5))
        ctx.arc(x(4.25), y(3.5), x(1.75), Math.PI, 0, false)
        ctx.lineTo(x(6), y(10.5))
        ctx.arc(x(5), y(10.5), x(1), 0, Math.PI, false)
        ctx.lineTo(x(4), y(5.5))
        ctx.stroke()
    }

    /// Loupe du champ de recherche : un cercle et un manche.
    /// « + » du bouton « Nouveau message ».
    function dessinerPlus(ctx, w, h, encre) {
        ctx.reset()
        ctx.fillStyle = encre
        var e = Math.max(2, Math.round(w * 0.16))
        ctx.fillRect(0, Math.round((h - e) / 2), w, e)
        ctx.fillRect(Math.round((w - e) / 2), 0, e, h)
    }

    /// Flèche en cercle du bouton « Actualiser », pointe en haut à gauche.
    // Enveloppe cochée : « Marquer comme lu » (0.8.1).
    function dessinerLu(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.11)
        ctx.lineJoin = "round"
        var g = w * 0.12, d = w * 0.88, haut = h * 0.24, bas = h * 0.76
        ctx.strokeRect(g, haut, d - g, bas - haut)
        ctx.beginPath()
        ctx.moveTo(g, haut)
        ctx.lineTo(w / 2, h * 0.52)
        ctx.lineTo(d, haut)
        ctx.stroke()
    }

    function dessinerActualiser(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.fillStyle = encre
        var r = Math.min(w, h) * 0.36
        var cx = w / 2, cy = h / 2
        ctx.lineWidth = Math.max(1.5, w * 0.13)
        var debut = -Math.PI * 0.25, fin = Math.PI * 1.35
        ctx.beginPath()
        ctx.arc(cx, cy, r, debut, fin, false)
        ctx.stroke()
        // La pointe au bout de l'arc, dans le sens de la rotation.
        var px = cx + r * Math.cos(fin), py = cy + r * Math.sin(fin)
        var dx = -Math.sin(fin), dy = Math.cos(fin)
        var nx = Math.cos(fin), ny = Math.sin(fin)
        var t = r * 0.75
        ctx.beginPath()
        ctx.moveTo(px + dx * t, py + dy * t)
        ctx.lineTo(px + nx * t * 0.8 - dx * t * 0.2, py + ny * t * 0.8 - dy * t * 0.2)
        ctx.lineTo(px - nx * t * 0.8 - dx * t * 0.2, py - ny * t * 0.8 - dy * t * 0.2)
        ctx.closePath()
        ctx.fill()
    }

    function dessinerLoupe(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.14)
        ctx.lineCap = "round"
        ctx.beginPath()
        ctx.arc(w * 0.42, h * 0.42, w * 0.3, 0, 2 * Math.PI, false)
        ctx.moveTo(w * 0.64, h * 0.64)
        ctx.lineTo(w * 0.92, h * 0.92)
        ctx.stroke()
    }

    /// Drapeau de suivi : une hampe et une flamme, pleine ou en creux.
    function dessinerDrapeau(ctx, w, h, encre, plein) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.fillStyle = encre
        ctx.lineWidth = Math.max(1.2, w * 0.12)
        ctx.lineJoin = "round"
        ctx.beginPath()
        ctx.moveTo(w * 0.22, h * 0.08)
        ctx.lineTo(w * 0.22, h * 0.96)
        ctx.stroke()
        ctx.beginPath()
        ctx.moveTo(w * 0.22, h * 0.1)
        ctx.lineTo(w * 0.9, h * 0.3)
        ctx.lineTo(w * 0.22, h * 0.52)
        ctx.closePath()
        if (plein)
            ctx.fill()
        else
            ctx.stroke()
    }

    // ---- pictogrammes des barres d'actions (barre compacte, 10/11)

    /// Prépare un trait arrondi de l'épaisseur des autres pictogrammes.
    function traitPictogramme(ctx, w, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.fillStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.1)
        ctx.lineCap = "round"
        ctx.lineJoin = "round"
    }
    /// « Répondre » : flèche vers la gauche qui repart en courbe.
    function dessinerRepondre(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        ctx.beginPath()
        ctx.moveTo(w * 0.4, h * 0.16)
        ctx.lineTo(w * 0.1, h * 0.42)
        ctx.lineTo(w * 0.4, h * 0.68)
        ctx.moveTo(w * 0.12, h * 0.42)
        ctx.bezierCurveTo(w * 0.62, h * 0.42, w * 0.9, h * 0.52, w * 0.9, h * 0.88)
        ctx.stroke()
    }
    /// « Répondre à tous » : la même, à deux pointes.
    function dessinerRepondreTous(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        ctx.beginPath()
        ctx.moveTo(w * 0.32, h * 0.16)
        ctx.lineTo(w * 0.04, h * 0.42)
        ctx.lineTo(w * 0.32, h * 0.68)
        ctx.moveTo(w * 0.54, h * 0.16)
        ctx.lineTo(w * 0.26, h * 0.42)
        ctx.lineTo(w * 0.54, h * 0.68)
        ctx.moveTo(w * 0.28, h * 0.42)
        ctx.bezierCurveTo(w * 0.7, h * 0.42, w * 0.94, h * 0.52, w * 0.94, h * 0.88)
        ctx.stroke()
    }
    /// « Transférer » : flèche vers la droite.
    function dessinerTransferer(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        ctx.beginPath()
        ctx.moveTo(w * 0.6, h * 0.16)
        ctx.lineTo(w * 0.9, h * 0.42)
        ctx.lineTo(w * 0.6, h * 0.68)
        ctx.moveTo(w * 0.88, h * 0.42)
        ctx.bezierCurveTo(w * 0.38, h * 0.42, w * 0.1, h * 0.52, w * 0.1, h * 0.88)
        ctx.stroke()
    }
    /// « Déplacer… » : un dossier traversé d'une flèche.
    function dessinerDeplacer(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        ctx.beginPath()
        ctx.moveTo(w * 0.06, h * 0.18)
        ctx.lineTo(w * 0.38, h * 0.18)
        ctx.lineTo(w * 0.47, h * 0.3)
        ctx.lineTo(w * 0.94, h * 0.3)
        ctx.lineTo(w * 0.94, h * 0.86)
        ctx.lineTo(w * 0.06, h * 0.86)
        ctx.closePath()
        ctx.moveTo(w * 0.28, h * 0.58)
        ctx.lineTo(w * 0.72, h * 0.58)
        ctx.moveTo(w * 0.58, h * 0.46)
        ctx.lineTo(w * 0.72, h * 0.58)
        ctx.lineTo(w * 0.58, h * 0.7)
        ctx.stroke()
    }
    /// « Indésirable » : un cercle barré.
    function dessinerIndesirable(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        var r = Math.min(w, h) * 0.4
        ctx.beginPath()
        ctx.arc(w / 2, h / 2, r, 0, 2 * Math.PI, false)
        ctx.moveTo(w / 2 - r * 0.7, h / 2 - r * 0.7)
        ctx.lineTo(w / 2 + r * 0.7, h / 2 + r * 0.7)
        ctx.stroke()
    }
    /// « Imprimer… » : la feuille qui entre, le corps de l'imprimante et son
    /// voyant, la feuille imprimée qui sort, deux lignes de texte.
    function dessinerImprimer(ctx, w, h, encre) {
        traitPictogramme(ctx, w, encre)
        ctx.beginPath()
        // Feuille qui entre.
        ctx.moveTo(w * 0.28, h * 0.3)
        ctx.lineTo(w * 0.28, h * 0.08)
        ctx.lineTo(w * 0.72, h * 0.08)
        ctx.lineTo(w * 0.72, h * 0.3)
        // Corps, ouvert en bas là où sort la feuille.
        ctx.moveTo(w * 0.24, h * 0.72)
        ctx.lineTo(w * 0.06, h * 0.72)
        ctx.lineTo(w * 0.06, h * 0.3)
        ctx.lineTo(w * 0.94, h * 0.3)
        ctx.lineTo(w * 0.94, h * 0.72)
        ctx.lineTo(w * 0.76, h * 0.72)
        // Feuille imprimée et ses deux lignes.
        ctx.moveTo(w * 0.28, h * 0.56)
        ctx.lineTo(w * 0.28, h * 0.94)
        ctx.lineTo(w * 0.72, h * 0.94)
        ctx.lineTo(w * 0.72, h * 0.56)
        ctx.closePath()
        ctx.moveTo(w * 0.4, h * 0.7)
        ctx.lineTo(w * 0.6, h * 0.7)
        ctx.moveTo(w * 0.4, h * 0.8)
        ctx.lineTo(w * 0.6, h * 0.8)
        ctx.stroke()
        // Voyant.
        ctx.beginPath()
        ctx.arc(w * 0.8, h * 0.44, w * 0.06, 0, 2 * Math.PI, false)
        ctx.fill()
    }
    /// « Marquer comme non lu » : l'enveloppe et le point des non-lus.
    function dessinerNonLu(ctx, w, h, encre) {
        dessinerLu(ctx, w, h, encre)
        ctx.fillStyle = encre
        ctx.beginPath()
        ctx.arc(w * 0.84, h * 0.2, w * 0.14, 0, 2 * Math.PI, false)
        ctx.fill()
    }
    /// « Autres actions » : trois points.
    function dessinerAutres(ctx, w, h, encre) {
        ctx.reset()
        ctx.fillStyle = encre
        for (var i = 0; i < 3; ++i) {
            ctx.beginPath()
            ctx.arc(w * (0.2 + i * 0.3), h / 2, w * 0.08, 0, 2 * Math.PI, false)
            ctx.fill()
        }
    }
    /// « Suivi » : le drapeau en creux.
    function dessinerSuivi(ctx, w, h, encre) {
        dessinerDrapeau(ctx, w, h, encre, false)
    }

    function dessinerCorbeille(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.2, w * 0.11)
        ctx.lineJoin = "round"
        ctx.lineCap = "round"
        // Couvercle et poignée.
        ctx.beginPath()
        ctx.moveTo(w * 0.08, h * 0.2)
        ctx.lineTo(w * 0.92, h * 0.2)
        ctx.moveTo(w * 0.36, h * 0.2)
        ctx.lineTo(w * 0.4, h * 0.07)
        ctx.lineTo(w * 0.6, h * 0.07)
        ctx.lineTo(w * 0.64, h * 0.2)
        ctx.stroke()
        // Cuve, et ses deux rainures.
        ctx.beginPath()
        ctx.moveTo(w * 0.18, h * 0.3)
        ctx.lineTo(w * 0.26, h * 0.94)
        ctx.lineTo(w * 0.74, h * 0.94)
        ctx.lineTo(w * 0.82, h * 0.3)
        ctx.moveTo(w * 0.42, h * 0.42)
        ctx.lineTo(w * 0.43, h * 0.8)
        ctx.moveTo(w * 0.58, h * 0.42)
        ctx.lineTo(w * 0.57, h * 0.8)
        ctx.stroke()
    }

    /// Bouton corbeille d'une ligne : ce message seul part à la corbeille,
    /// sans être ouvert ; le message affiché et la sélection ne bougent pas.
    /// Si c'est le message affiché, seul choisi, c'est « Supprimer » : le
    /// suivant prend sa place.
    function supprimerLigne(index) {
        if (index < 0 || index >= modeleMessages.count)
            return
        var r = modeleMessages.get(index)
        var compte = listeMulti ? r.compte : boite.compteCourant
        var chemin = listeMulti ? r.chemin : boite.dossierCourant
        var cle = compte + "|" + chemin + "|" + r.uid
        var seulChoisi = listeMulti ? cleChoisie === cle
                                    : selection[r.uid] === true && uidsChoisis().length === 1
        if (seulChoisi && compte === boite.compteCourant && chemin === boite.dossierCourant) {
            supprimerSelection()
            return
        }
        var uid = r.uid
        // Corbeille, indésirables (0.6.24) : plus de corbeille où aller, le
        // message s'efface pour de bon, après confirmation.
        if (boite.effacable(compte, chemin)) {
            dlgEffacer.ouvrir(compte, chemin, [uid], function() { retirerLigne(cle, uid, "") })
            return
        }
        if (!boite.supprimerDans(compte, chemin, String(uid))) {
            messageEtat.erreur = boite.erreur
            return
        }
        retirerLigne(cle, uid, qsTr("Message mis à la corbeille."))
    }

    /// La ligne de clé `cle` quitte la liste, son message parti sans être
    /// ouvert ; `texte` : pour la barre d'état, s'il n'est pas vide.
    function retirerLigne(cle, uid, texte) {
        var retires = {}
        for (var u in enDeplacement)
            retires[u] = true
        retires[cle] = true
        enDeplacement = retires
        deplacementsEnVol += 1
        for (var i = modeleMessages.count - 1; i >= 0; --i) {
            var l = modeleMessages.get(i)
            var lieu = listeMulti ? l.compte + "|" + l.chemin : boite.compteCourant + "|" + boite.dossierCourant
            if (lieu + "|" + l.uid === cle) {
                modeleMessages.remove(i)
                break
            }
        }
        if (!listeMulti && selection[uid] === true) {
            var reste = {}
            for (var k in selection) {
                if (parseInt(k) !== uid)
                    reste[k] = true
            }
            selection = reste
        }
        // Le message affiché, choisi parmi d'autres : il ne reste pas à l'écran.
        if (!listeMulti && uidCourant === uid) {
            uidCourant = 0
            colonneLecture.sujetAffiche.text = ""
            colonneLecture.auteurAffiche.text = ""
            adresseAffichee = ""
            afficherTexte(qsTr("Aucun message sélectionné."))
        }
        if (texte.length > 0)
            messageEtat.texte = texte
    }

    /// Drapeau d'une ligne : dans « Toutes les BàL » et la recherche globale,
    /// la ligne peut venir d'un autre compte ou d'un autre dossier que
    /// l'ouvert — son compte et son dossier partent avec l'UID.
    function basculerSuiviLigne(compte, chemin, uid, rang, suivi) {
        if (!listeMulti) {
            basculerSuivi([uid], suivi)
            return
        }
        if (!boite.marquerSuiviDans(compte, chemin, String(uid), suivi)) {
            messageEtat.erreur = boite.erreur
            return
        }
        if (rang >= 0 && rang < modeleMessages.count && modeleMessages.get(rang).uid === uid)
            modeleMessages.setProperty(rang, "suivi", suivi)
    }

    function basculerSuivi(uids, suivi) {
        if (uids.length === 0)
            return
        boite.marquerSuivi(uids.join(","), suivi)
        for (var i = 0; i < uids.length; ++i) {
            var j = indexDe(uids[i])
            if (j >= 0)
                modeleMessages.setProperty(j, "suivi", suivi)
        }
    }

    // ---- catégories (0.6.15)

    /// Couleurs proposées pour une catégorie créée : celles d'Outlook, assez
    /// sombres pour un texte blanc, sauf le jaune.
    readonly property var paletteCategories: ["#D13438", "#F7630C", "#FFB900", "#107C10", "#00B294", "#038387",
                                              "#0078D4", "#004E8C", "#8764B8", "#5C2E91", "#C239B3", "#E3008C",
                                              "#8E562E", "#7A7574", "#4C4A48", "#0B8043"]
    // Catalogues lus (Boite.categories), par compte et dossier ; oubliés à
    // chaque changement d'un catalogue.
    property var cacheCategories: ({})
    Connections {
        target: boite
        function onRevisionCategoriesChanged() {
            fenetre.cacheCategories = ({})
            fenetre.majCategoriesAffichees()
        }
    }

    function categoriesDe(compte, chemin) {
        var cle = compte + "\u0001" + chemin
        if (!cacheCategories[cle]) {
            var c = {}
            try { c = JSON.parse(boite.categories(compte, chemin)) } catch (e) { c = {} }
            if (!c.liste)
                c.liste = []
            cacheCategories[cle] = c
        }
        return cacheCategories[cle]
    }

    /// Pastilles d'une ligne : les catégories de `motsCles` (séparés par une
    /// espace) dans l'ordre du catalogue de son dossier, puis les mots-clés
    /// qu'il ne connaît pas, en gris sous leur propre nom. `revision` n'est là
    /// que pour que la liaison se refasse quand un catalogue change.
    function pastilles(compte, chemin, motsCles, revision) {
        if (!motsCles)
            return []
        var mots = motsCles.split(" ").filter(function(m) { return m.length > 0 })
        var restants = {}
        mots.forEach(function(m) { restants[m.toLowerCase()] = m })
        var resultat = []
        var liste = categoriesDe(compte, chemin).liste
        for (var i = 0; i < liste.length; ++i) {
            var cle = liste[i].motCle.toLowerCase()
            if (restants[cle] !== undefined) {
                resultat.push({ motCle: liste[i].motCle, nom: liste[i].nom, couleur: liste[i].couleur })
                delete restants[cle]
            }
        }
        for (var r in restants)
            resultat.push({ motCle: restants[r], nom: restants[r], couleur: "#8A8F98" })
        return resultat
    }

    /// Mots-clés d'une ligne, une catégorie posée ou retirée — triés comme le
    /// noyau les rend (protocole::mots_cles).
    function modifierMotsCles(motsCles, motCle, poser) {
        var mots = (motsCles || "").split(" ").filter(function(m) {
            return m.length > 0 && m.toLowerCase() !== motCle.toLowerCase()
        })
        if (poser)
            mots.push(motCle)
        mots.sort(function(a, b) { return a.toLowerCase() < b.toLowerCase() ? -1 : a.toLowerCase() > b.toLowerCase() ? 1 : 0 })
        return mots.join(" ")
    }

    /// Rangs des lignes choisies : la ligne choisie dans « Toutes les BàL »
    /// et la recherche globale, sinon celles de la sélection.
    function rangsChoisis() {
        var rangs = []
        for (var i = 0; i < modeleMessages.count; ++i) {
            var m = modeleMessages.get(i)
            if (listeMulti ? cleResultat(m.compte, m.chemin, m.uid) === cleChoisie : selection[m.uid] === true)
                rangs.push(i)
        }
        return rangs
    }

    /// Compte et dossier des messages choisis.
    function dossierDesChoisis() {
        if (listeMulti) {
            var rangs = rangsChoisis()
            if (rangs.length === 0)
                return { compte: 0, chemin: "" }
            var m = modeleMessages.get(rangs[0])
            return { compte: m.compte, chemin: m.chemin }
        }
        return { compte: boite.compteCourant, chemin: boite.dossierCourant }
    }

    /// Ce que propose le sous-menu « Catégoriser » : les catégories de la
    /// boîte des messages choisis — et les mots-clés qu'ils portent hors
    /// catalogue —, et pour chacune si tous la portent ou certains.
    function etatCategories() {
        var d = dossierDesChoisis()
        var c = {}
        try { c = JSON.parse(boite.categories(d.compte, d.chemin)) } catch (e) { c = {} }
        var liste = (c.liste || []).slice()
        var rangs = rangsChoisis()
        var comptes = {}
        var connus = {}
        liste.forEach(function(x) { connus[x.motCle.toLowerCase()] = true })
        for (var i = 0; i < rangs.length; ++i) {
            var mots = (modeleMessages.get(rangs[i]).motsCles || "").split(" ")
            for (var j = 0; j < mots.length; ++j) {
                if (mots[j].length === 0)
                    continue
                var cle = mots[j].toLowerCase()
                comptes[cle] = (comptes[cle] || 0) + 1
                if (!connus[cle]) {
                    connus[cle] = true
                    liste.push({ motCle: mots[j], nom: mots[j], couleur: "#8A8F98", origine: false })
                }
            }
        }
        var porte = {}
        for (var k in comptes)
            porte[k] = comptes[k] === rangs.length ? "tous" : "certains"
        return { liste: liste, porte: porte, refusees: c.refusees === true || d.compte === 0,
                 aucune: Object.keys(comptes).length === 0 }
    }

    /// Pose (ou retire) une catégorie sur les messages choisis.
    function basculerCategorie(motCle, poser) {
        var rangs = rangsChoisis()
        if (rangs.length === 0)
            return
        if (listeMulti) {
            var m = modeleMessages.get(rangs[0])
            if (!boite.marquerCategorieDans(m.compte, m.chemin, String(m.uid), motCle, poser) && boite.erreur.length > 0)
                messageEtat.erreur = boite.erreur
        } else {
            var uids = rangs.map(function(i) { return modeleMessages.get(i).uid })
            if (!boite.marquerCategorie(uids.join(","), motCle, poser) && boite.erreur.length > 0)
                messageEtat.erreur = boite.erreur
        }
        for (var i = 0; i < rangs.length; ++i)
            modeleMessages.setProperty(rangs[i], "motsCles",
                                       modifierMotsCles(modeleMessages.get(rangs[i]).motsCles, motCle, poser))
        majCategoriesAffichees()
    }

    /// « Effacer toutes les catégories » des messages choisis.
    function effacerCategories() {
        var etat = etatCategories()
        for (var k in etat.porte)
            basculerCategorie(etat.liste.filter(function(x) { return x.motCle.toLowerCase() === k })[0].motCle, false)
    }

    /// Première couleur de la palette qu'aucune catégorie de `liste` ne prend.
    function couleurLibre(liste) {
        var prises = {}
        var dejaLa = liste || []
        dejaLa.forEach(function(x) { prises[(x.couleur || "").toUpperCase()] = true })
        for (var i = 0; i < paletteCategories.length; ++i)
            if (!prises[paletteCategories[i]])
                return paletteCategories[i]
        return paletteCategories[0]
    }

    /// Nouvelle catégorie dans la boîte des messages choisis ; `appliquer` :
    /// posée aussitôt sur eux.
    function nouvelleCategorie(appliquer) {
        var d = dossierDesChoisis()
        dlgCategorie.ouvrir(d.compte, d.chemin, "", "", couleurLibre(categoriesDe(d.compte, d.chemin).liste), appliquer)
    }

    function gererCategories() {
        var d = dossierDesChoisis()
        dlgCategories.ouvrir(d.compte, d.chemin)
    }

    /// Cherche les messages d'une catégorie, comme on taperait
    /// « catégorie:"Devis" » dans la recherche.
    function chercherCategorie(nom) {
        lancerRecherche(qsTr("catégorie") + ":\"" + nom + "\"")
    }

    /// Catégories du message affiché, pour l'en-tête du volet de lecture.
    function majCategoriesAffichees() {
        var i = -1
        if (uidCourant > 0)
            i = indexCourant >= 0 && indexCourant < modeleMessages.count
                    && modeleMessages.get(indexCourant).uid === uidCourant ? indexCourant : indexDe(uidCourant)
        if (i < 0) {
            categoriesAffichees = []
            return
        }
        var l = modeleMessages.get(i)
        categoriesAffichees = listeMulti ? pastilles(l.compte, l.chemin, l.motsCles || "")
                                         : pastilles(boite.compteCourant, boite.dossierCourant, l.motsCles || "")
    }

    /// « mardi 30 septembre à 08:00 » pour une heure d'envoi (secondes Unix).
    function heureEnvoi(secondes) {
        var d = new Date(secondes * 1000)
        return d.toLocaleDateString(Qt.locale("fr_FR"), "dddd d MMMM") + qsTr(" à ")
             + Qt.formatTime(d, "hh:mm")
    }

    /// Taille de police d'une colonne, zoom compris : les menus et dialogues
    /// ouverts depuis une colonne la reprennent.
    function tailleColonne(colonne) {
        return tailleBase * zoomDe(colonne)
    }

    /// Largeur d'un menu : celle de sa plus longue entrée. Le style Fusion la
    /// fixe sinon à 200 pixels, et tronque ce qui dépasse. Appelée avant
    /// l'affichage : les entrées n'y sont pas encore visibles, d'où aucun tri
    /// sur `visible`.
    function largeurMenu(menu) {
        var largeur = 0
        for (var i = 0; i < menu.count; ++i) {
            var entree = menu.itemAt(i)
            if (entree)
                largeur = Math.max(largeur, entree.implicitWidth)
        }
        return Math.max(200, largeur + menu.leftPadding + menu.rightPadding)
    }

    function dialogueOuvert() {
        return dlgCompte.visible || dlgConsentement.visible || dlgDeplacer.visible || dlgRetrait.visible
            || dlgAide.visible || dlgAPropos.visible || dlgLien.visible || dlgIdentite.visible
            || dlgNouveauDossier.visible || dlgCategorie.visible || dlgCategories.visible
            || dlgFiche.visible || dlgNettoyage.visible || dlgAvantGoogle.visible
            // Sur téléphone, la rédaction couvre la fenêtre principale.
            || (compact && Object.keys(redactions).length > 0)
    }

    /// Ouvre le dialogue de compte : `compte` nul pour un nouveau compte ;
    /// `modification` : un compte présent, ses serveurs modifiables.
    function demanderCompte(compte, note, modification) {
        if (dlgCompte.visible) {
            if (compte && !modification)
                aDemander.push({ compte: compte, note: note })
            return
        }
        // Un compte Microsoft ou Google n'a pas de mot de passe à redemander :
        // la fenêtre propose de se reconnecter au service.
        if (compte && compte.id > 0 && compte.auth === undefined) {
            var connu = compteParId(compte.id)
            compte.auth = connu ? connu.auth : ""
        }
        if (compte && compteOAuth(compte.auth))
            modification = true
        dernierDemande = compte
        dlgCompte.compteId = compte && compte.id ? compte.id : 0
        dlgCompte.modification = modification === true && dlgCompte.compteId > 0
        dlgCompte.service = dlgCompte.modification && compteOAuth(compte.auth) ? compte.auth : ""
        dlgCompte.ancienHote = compte ? compte.hote : ""
        dlgCompte.ancienHoteEnvoi = compte && compte.hoteEnvoi ? compte.hoteEnvoi : ""
        dlgCompte.champAdresse.text = compte ? compte.adresse : ""
        dlgCompte.champHote.text = compte ? compte.hote : ""
        dlgCompte.champHoteEnvoi.text = compte && compte.hoteEnvoi ? compte.hoteEnvoi : ""
        dlgCompte.ancienVisio = compte && compte.visio ? compte.visio : ""
        dlgCompte.champVisio.text = dlgCompte.ancienVisio
        dlgCompte.champAdressesEnvoi.text = compte ? adressesEnvoi(compte.adresse).join(" ; ") : ""
        var ligne = compteConnu(dlgCompte.compteId)
        dlgCompte.partagees = ligne ? partageesProposees(ligne) : []
        dlgCompte.champMotDePasse.text = ""
        dlgCompte.caseMemoriser.checked = reglages.memoriser
        dlgCompte.noteCompte.text = note
        dlgCompte.hoteSaisi = dlgCompte.champHote.text.length > 0
        dlgCompte.infoServeur = ""
        dlgCompte.open()
    }

    /// « Modifier le compte… » : le compte tel que l'index le connaît.
    function modifierCompte(id) {
        var present = listeComptes().filter(function(c) { return c.id === id })[0]
        if (present)
            demanderCompte(present, "", true)
    }

    /// Configuration automatique : le serveur se déduit de l'adresse, tant que
    /// la personne ne l'a pas saisi elle-même.
    function chercherServeur() {
        var adresse = dlgCompte.champAdresse.text.trim()
        if (dlgCompte.compteId > 0 || dlgCompte.hoteSaisi || adresse.indexOf("@") < 1)
            return
        dlgCompte.infoServeur = qsTr("Recherche du serveur…")
        configuration.decouvrir(adresse)
    }

    function serveurDecouvert(adresse, hote) {
        // Réponse tardive : l'adresse a changé, ou le serveur a été saisi.
        if (!dlgCompte.visible || dlgCompte.hoteSaisi || dlgCompte.champAdresse.text.trim() !== adresse)
            return
        if (hote.length > 0) {
            dlgCompte.champHote.text = hote
            dlgCompte.infoServeur = qsTr("Serveur trouvé automatiquement.")
        } else {
            dlgCompte.infoServeur = qsTr("Serveur introuvable automatiquement : saisissez-le.")
        }
    }

    function lireLien(lien) {
        if (lien.length === 0)
            return
        lienEnCours = lien
        messageEtat.texte = qsTr("Lecture du lien de configuration…")
        configuration.lireLien(lien)
    }

    /// Document d'un lien de configuration (cf. README) :
    /// `{"mmail": 1, "comptes": [{"adresse", "hote", "motDePasse", "hoteEnvoi"?, "visio"?}]}`.
    function appliquerLien(contenu) {
        var lien = lienEnCours
        lienEnCours = ""
        var document = null
        try {
            document = JSON.parse(contenu)
        } catch (e) {
            document = null
        }
        var comptes = document && document.mmail === 1 && Array.isArray(document.comptes)
                ? document.comptes : []
        var retenus = []
        var ecartes = []
        for (var i = 0; i < comptes.length; ++i) {
            var c = comptes[i]
            var valide = c !== null && typeof c === "object"
                    && typeof c.adresse === "string" && c.adresse.trim().indexOf("@") > 0
                    && typeof c.hote === "string" && c.hote.trim().length > 0
                    && typeof c.motDePasse === "string" && c.motDePasse.length > 0
                    && (c.port === undefined || c.port === 993)
                    && (c.hoteEnvoi === undefined || typeof c.hoteEnvoi === "string")
                    && (c.visio === undefined || typeof c.visio === "string")
            if (!valide) {
                ecartes.push(c && typeof c.adresse === "string" ? c.adresse : "?")
                continue
            }
            retenus.push({ adresse: c.adresse.trim(), hote: c.hote.trim().toLowerCase(),
                           hoteEnvoi: c.hoteEnvoi === undefined ? null : c.hoteEnvoi.trim().toLowerCase(),
                           visio: c.visio === undefined ? null : c.visio.trim(),
                           motDePasse: c.motDePasse })
        }
        if (retenus.length === 0) {
            // Le lien est consommé : le rendre au dialogue ne servirait qu'à
            // montrer ce qui a été reçu.
            dlgLien.ouvrir("", qsTr("Ce lien ne contient aucun compte utilisable par MMail."))
            return
        }
        // Un compte venu d'un lien n'a pas de mot de passe connu de la
        // personne : il ne vit que par le coffre.
        reglages.memoriser = true
        for (var j = 0; j < retenus.length; ++j) {
            var r = retenus[j]
            secretsAConserver[r.adresse] = { cle: cle(r.adresse, r.hote), motDePasse: r.motDePasse }
            // Absent du document : le serveur d'envoi d'un compte déjà connu
            // reste tel qu'il est.
            if (boite.connecter(r.hote, r.adresse, r.motDePasse)) {
                if (r.hoteEnvoi !== null)
                    boite.poserServeurEnvoi(r.adresse, r.hoteEnvoi)
                // Absent : le service de visio d'un compte déjà connu reste.
                if (r.visio !== null && !boite.poserVisio(r.adresse, r.visio))
                    ecartes.push(r.adresse + " (" + qsTr("service de visio refusé") + ")")
            }
        }
        var texte = qsTr("Lien de configuration : connexion de %1.")
                .arg(retenus.map(function(r) { return r.adresse }).join(", "))
        if (ecartes.length > 0)
            texte += " " + qsTr("Écarté : %1.").arg(ecartes.join(", "))
        messageEtat.texte = texte
    }

    function demandeSuivante() {
        if (aDemander.length > 0) {
            var suivante = aDemander.shift()
            demanderCompte(suivante.compte, suivante.note)
        }
    }

    function validerCompte() {
        var adresse = dlgCompte.champAdresse.text.trim()
        var hote = dlgCompte.champHote.text.trim()
        var hoteEnvoi = dlgCompte.champHoteEnvoi.text.trim()
        var nouveau = dlgCompte.compteId === 0
        var motDePasse = dlgCompte.champMotDePasse.text
        dlgCompte.champMotDePasse.text = ""
        var visio = dlgCompte.champVisio.text.trim()
        if (dlgCompte.modification) {
            appliquerAdressesEnvoi(adresse, dlgCompte.champAdressesEnvoi.text)
            if (visio !== dlgCompte.ancienVisio)
                appliquerVisio(adresse, visio)
        }
        if (dlgCompte.oauth) {
            // Rien à appliquer ici : la reconnexion passe par son bouton.
            demandeSuivante()
            return
        }
        reglages.memoriser = dlgCompte.caseMemoriser.checked
        if (dlgCompte.modification) {
            appliquerModification(dlgCompte.compteId, adresse, dlgCompte.ancienHote, hote.toLowerCase(),
                                  dlgCompte.ancienHoteEnvoi, hoteEnvoi.toLowerCase(), motDePasse)
            demandeSuivante()
            return
        }
        dernierDemande = { id: dlgCompte.compteId, adresse: adresse, hote: hote }
        marquerGeste(adresse)
        if (dlgCompte.caseMemoriser.checked)
            secretsAConserver[adresse] = { cle: cle(adresse, hote), motDePasse: motDePasse }
        else
            coffre.effacer(cle(adresse, hote))
        messageEtat.texte = qsTr("Connexion de %1…").arg(adresse)
        // Le compte est enregistré dès l'appel : son serveur d'envoi et son
        // service de visio suivent.
        if (boite.connecter(hote, adresse, motDePasse) && nouveau) {
            boite.poserServeurEnvoi(adresse, hoteEnvoi)
            if (visio.length > 0)
                appliquerVisio(adresse, visio)
        }
        demandeSuivante()
    }

    /// Service de visio d'un compte (0.7.0) : le bouton « Visio » des
    /// événements de ses agendas y crée les réunions.
    function appliquerVisio(adresse, visio) {
        if (!boite.poserVisio(adresse, visio))
            messageEtat.erreur = qsTr("Service de visio refusé : %1").arg(boite.erreur)
        else
            messageEtat.texte = visio.length > 0
                    ? qsTr("Réunions de %1 sur %2.").arg(adresse).arg(visio)
                    : qsTr("%1 n'a plus de service de visio.").arg(adresse)
        // Les agendas portent le service de leur compte : le bouton suit.
        vueAgenda.agendas = JSON.parse(boite.agendas())
    }

    /// Autres adresses d'envoi saisies dans « Modifier le compte… » : MMail ne
    /// fait que les proposer dans « De », c'est le serveur qui accepte ou non
    /// d'envoyer en leur nom.
    function appliquerAdressesEnvoi(adresse, texte) {
        var lues = lireAdressesEnvoi(texte, adresse)
        var avant = adressesEnvoi(adresse)
        if (JSON.stringify(lues.adresses) !== JSON.stringify(avant)) {
            poserAdressesEnvoi(adresse, lues.adresses)
            messageEtat.texte = lues.adresses.length > 0
                    ? qsTr("Adresses d'envoi de %1 : %2.").arg(adresse).arg(lues.adresses.join(", "))
                    : qsTr("%1 n'envoie plus que de sa propre adresse.").arg(adresse)
        }
        if (lues.invalides.length > 0)
            messageEtat.erreur = qsTr("Adresse d'envoi écartée, invalide : %1.").arg(lues.invalides.join(", "))
    }

    /// « Modifier le compte… ». Le compte se reconnaît à son adresse : le
    /// connecter à un autre serveur de lecture met l'index à jour. Le mot de
    /// passe du coffre est rangé sous l'adresse et le serveur — il change donc
    /// de clé avec le serveur, une fois la connexion acceptée.
    function appliquerModification(id, adresse, ancienHote, hote, ancienEnvoi, hoteEnvoi, motDePasse) {
        if (hote.length === 0) {
            demanderCompte({ id: id, adresse: adresse, hote: ancienHote, hoteEnvoi: ancienEnvoi },
                           qsTr("Le serveur de lecture est obligatoire."), true)
            return
        }
        if (hoteEnvoi !== ancienEnvoi) {
            if (!boite.poserServeurEnvoi(adresse, hoteEnvoi)) {
                messageEtat.erreur = qsTr("Serveur d'envoi refusé : %1").arg(boite.erreur)
                return
            }
            messageEtat.texte = hoteEnvoi.length > 0
                    ? qsTr("Envoi de %1 par %2.").arg(adresse).arg(hoteEnvoi)
                    : qsTr("Envoi de %1 par son serveur de lecture.").arg(adresse)
        }
        var ancienne = cle(adresse, ancienHote)
        var nouvelle = cle(adresse, hote)
        // Un serveur injoignable ou mal écrit rouvre cette fenêtre (cf. onEchec).
        modificationEnCours = hote !== ancienHote
                ? { id: id, adresse: adresse, hote: hote, hoteEnvoi: hoteEnvoi } : null
        if (motDePasse.length > 0) {
            if (reglages.memoriser) {
                secretsAConserver[adresse] = { cle: nouvelle, motDePasse: motDePasse,
                                               ancienne: ancienne !== nouvelle ? ancienne : "" }
            } else {
                effacerDiscretement(ancienne)
                if (nouvelle !== ancienne)
                    effacerDiscretement(nouvelle)
            }
            messageEtat.texte = qsTr("Connexion de %1…").arg(adresse)
            marquerGeste(adresse)
            boite.connecter(hote, adresse, motDePasse)
            return
        }
        if (hote === ancienHote) {
            // « Mémoriser » décoché : le mot de passe quitte le coffre.
            if (!reglages.memoriser)
                coffre.effacer(ancienne)
            return
        }
        // Nouveau serveur de lecture sans mot de passe saisi : celui du coffre
        // (cf. Coffre.onLu), à défaut il est demandé.
        if (reglages.memoriser) {
            changementsServeur[adresse] = hote
            messageEtat.texte = qsTr("Connexion de %1 à %2…").arg(adresse).arg(hote)
            marquerGeste(adresse)
            coffre.lire(ancienne)
        } else {
            demanderCompte({ id: id, adresse: adresse, hote: hote, hoteEnvoi: hoteEnvoi },
                           qsTr("Nouveau serveur de lecture : le mot de passe est nécessaire."), true)
        }
    }

    /// Retrait du coffre sans message : celui d'un changement de serveur.
    function effacerDiscretement(c) {
        effacementsDiscrets[c] = true
        coffre.effacer(c)
    }

    // ---- images distantes : expéditeurs de confiance (0.6.24)

    /// Adresses dont les images distantes se téléchargent d'office (réglage
    /// « expediteursConfiance », JSON, en minuscules).
    function expediteursConfiance() {
        try {
            var l = JSON.parse(reglages.expediteursConfiance)
            return Array.isArray(l) ? l.filter(function(a) { return typeof a === "string" && a.length > 0 }) : []
        } catch (e) {
            return []
        }
    }

    function expediteurDeConfiance(adresse) {
        var a = String(adresse || "").trim().toLowerCase()
        return a.length > 0 && expediteursConfiance().indexOf(a) >= 0
    }

    /// Ajoute (`retenu`) ou retire un expéditeur de confiance.
    function retenirExpediteurConfiance(adresse, retenu) {
        var a = String(adresse || "").trim().toLowerCase()
        if (a.length === 0)
            return
        var l = expediteursConfiance().filter(function(x) { return x !== a })
        if (retenu)
            l.push(a)
        l.sort()
        reglages.expediteursConfiance = JSON.stringify(l)
    }

    /// Images distantes d'office : expéditeur de confiance, et aucun échec
    /// DMARC noté par le serveur de réception — une adresse d'expéditeur se
    /// falsifie.
    function imagesDOffice(entete) {
        return !!entete && !entete.dmarcEchec && expediteurDeConfiance(entete.expediteur)
    }

    /// « Toujours pour cet expéditeur » : proposé pour un expéditeur connu
    /// par son adresse, pas encore de confiance, que le serveur n'a pas vu
    /// échouer à DMARC.
    function confianceProposee(entete) {
        return !!entete && String(entete.expediteur || "").length > 0
               && !entete.dmarcEchec && !expediteurDeConfiance(entete.expediteur)
    }

    /// Texte du bandeau des images distantes. `tentees` : elles ont été
    /// demandées pour cet affichage, et `n` d'entre elles ne sont pas venues —
    /// le bandeau ne propose plus de les télécharger, mais de réessayer (le
    /// 30/10, il proposait encore « Télécharger les images » pour un
    /// expéditeur de confiance).
    function texteImagesBloquees(n, entete, tentees) {
        if (tentees)
            return n > 1 ? qsTr("%1 images distantes n'ont pas pu être téléchargées : serveur injoignable, ou image refusée.").arg(n)
                         : qsTr("1 image distante n'a pas pu être téléchargée : serveur injoignable, ou image refusée.")
        var debut = n > 1 ? qsTr("%1 images distantes non téléchargées").arg(n)
                          : qsTr("1 image distante non téléchargée")
        if (entete && entete.dmarcEchec && expediteurDeConfiance(entete.expediteur))
            return debut + qsTr(" : expéditeur de confiance, mais le serveur n'a pas pu l'authentifier (DMARC) ; elles ne se téléchargent pas d'office.")
        return debut + qsTr(" : l'expéditeur saurait que vous avez ouvert le message.")
    }

    /// Vrai si les images distantes du message affiché au volet de lecture
    /// ont déjà été demandées pour cet affichage.
    function imagesTentees() {
        return imagesTenteesPour !== "" && imagesTenteesPour === boite.compteCourant + "|" + boite.dossierCourant + "|" + uidCourant
    }

    /// Images distantes du message affiché au volet de lecture. Une seule
    /// demande d'office par affichage (cf. ReactionsNoyau.onCorpsRecu).
    function demanderImages() {
        imagesAutoPour = boite.compteCourant + "|" + boite.dossierCourant + "|" + uidCourant
        messageEtat.texte = qsTr("Téléchargement des images…")
        boite.afficherImages(uidCourant)
    }

    // ---- sauvegarde de la configuration

    /// Les réglages qui suivent la personne d'un poste à l'autre, par
    /// catégorie. Restent sur le poste : la fenêtre, les logiciels choisis
    /// pour les pièces jointes, la mise à jour et la sauvegarde elle-même.
    function reglagesSauvegardes() {
        return { interface: reglages, redaction: reglagesRedaction, edition: reglagesEdition,
                 apparence: reglagesApparence, agenda: vueAgenda.reglagesAgenda }
    }

    /// Valeurs des réglages, lues propriété par propriété : un réglage ajouté
    /// plus tard part de lui-même.
    function lireReglages() {
        var objets = reglagesSauvegardes()
        var tout = {}
        for (var categorie in objets) {
            var o = objets[categorie]
            var valeurs = {}
            for (var cle in o) {
                if (cle === "objectName" || cle === "category" || cle === "fileName")
                    continue
                var v = o[cle]
                if (typeof v === "boolean" || typeof v === "number" || typeof v === "string")
                    valeurs[cle] = v
            }
            tout[categorie] = valeurs
        }
        return tout
    }

    /// Pose des réglages restaurés, chacun converti au type du réglage : ce
    /// qui n'existe plus est ignoré.
    function poserReglages(tout) {
        var objets = reglagesSauvegardes()
        for (var categorie in tout) {
            var o = objets[categorie]
            var valeurs = tout[categorie]
            if (!o || !valeurs || typeof valeurs !== "object")
                continue
            for (var cle in valeurs) {
                // Numéro d'agenda propre à l'index de l'autre poste.
                if (cle === "objectName" || cle === "category" || cle === "fileName"
                        || cle === "agendaParDefaut" || !(cle in o))
                    continue
                var actuel = o[cle], v = valeurs[cle]
                if (typeof actuel === "boolean")
                    o[cle] = v === true || v === "true"
                else if (typeof actuel === "number" && isFinite(Number(v)))
                    o[cle] = Number(v)
                else if (typeof actuel === "string")
                    o[cle] = String(v)
            }
        }
    }

    /// Sauvegarde la configuration si elle a changé depuis la dernière ;
    /// `demandee` : par le menu — elle part alors même sans changement, et
    /// même si la sauvegarde automatique est coupée.
    function sauvegarderConfiguration(demandee) {
        if (!connexionsAuto.sauvegardePermise(demandee))
            return
        if (reglagesSauvegarde.aChercher && !demandee)
            return
        if (reglagesSauvegarde.poste.length === 0)
            reglagesSauvegarde.poste = boite.nouveauPoste()
        var lance = boite.sauvegarderConfiguration(JSON.stringify(lireReglages()), reglagesSauvegarde.poste,
                                                    demandee ? "" : reglagesSauvegarde.empreinte,
                                                    reglages.memoriser)
        if (demandee) {
            sauvegardeDemandee = lance
            messageEtat.texte = lance ? qsTr("Sauvegarde de la configuration…")
                                      : qsTr("Sauvegarde impossible pour l'instant : aucun compte connecté, ou une sauvegarde en cours.")
        }
    }

    /// Cherche les sauvegardes que la clé du compte courant — à défaut, du
    /// premier compte connecté — ouvre.
    function chercherSauvegardes(demandee) {
        var comptes = JSON.parse(boite.comptes())
        var connectes = comptes.filter(function(c) { return c.etat === "pret" })
        var choisi = connectes.filter(function(c) { return c.id === boite.compteCourant })[0] || connectes[0]
        if (!choisi) {
            messageEtat.erreur = qsTr("Aucun compte connecté : la sauvegarde se retrouve par le mot de passe d'un compte.")
            return
        }
        rechercheSauvegarde = true
        rechercheManuelle = demandee
        messageEtat.texte = qsTr("Recherche des sauvegardes de %1…").arg(choisi.adresse)
        boite.chercherSauvegardes(choisi.id)
    }

    function sauvegardesTrouvees(texte, erreur) {
        rechercheSauvegarde = false
        var manuelle = rechercheManuelle
        rechercheManuelle = false
        if (erreur.length > 0) {
            // Recherche du premier compte : elle se refera à la prochaine
            // connexion.
            messageEtat.erreur = qsTr("Sauvegardes inaccessibles : %1").arg(erreur)
            return
        }
        var liste = []
        try {
            liste = JSON.parse(texte)
        } catch (e) {
            liste = []
        }
        if (!manuelle) {
            reglagesSauvegarde.aChercher = false
            // Ce poste-ci n'a rien à se proposer.
            liste = liste.filter(function(s) { return s.poste !== reglagesSauvegarde.poste })
        }
        if (fenetre.essai && fenetre.essai.scenario === "restauration") {
            console.log("scenario: sauvegardes trouvées :", liste.length)
            if (liste.length > 0)
                restaurerConfiguration(liste[0])
            return
        }
        if (liste.length === 0) {
            if (manuelle)
                messageEtat.texte = qsTr("Aucune sauvegarde de configuration pour ce compte.")
            return
        }
        sauvegardesProposees = liste
        dlgRestauration.choix = 0
        dlgRestauration.open()
    }

    /// Restaure la sauvegarde choisie : comptes et réglages ; les comptes
    /// qui ne sont pas connectés se connectent — avec le mot de passe
    /// sauvegardé, ou en le demandant.
    function restaurerConfiguration(s) {
        var texte = boite.restaurerConfiguration(s.poste)
        if (texte.length === 0) {
            messageEtat.erreur = qsTr("Restauration impossible : %1").arg(boite.erreur)
            return
        }
        var r = JSON.parse(texte)
        poserReglages(r.reglages || {})
        // Le même ordinateur, réinstallé : il reprend sa place chez le
        // service plutôt que d'y paraître deux fois.
        if (s.memeNom)
            reglagesSauvegarde.poste = s.poste
        reglagesSauvegarde.empreinte = ""
        reglagesSauvegarde.aChercher = false
        var presents = JSON.parse(boite.comptes())
        var connectes = 0
        for (var i = 0; i < (r.comptes || []).length; ++i) {
            var c = r.comptes[i]
            var p = presents.filter(function(x) { return x.adresse === c.adresse })[0]
            if (p && (p.etat === "pret" || p.etat === "connexion"))
                continue
            var hote = p ? p.hote : c.hote
            if (c.auth === "microsoft") {
                demanderCompte({ id: p ? p.id : 0, adresse: c.adresse, hote: hote, auth: "microsoft" },
                               qsTr("Compte Microsoft : reconnectez-le à Microsoft."))
            } else if (c.auth === "google") {
                demanderCompte({ id: p ? p.id : 0, adresse: c.adresse, hote: hote, auth: "google" },
                               qsTr("Compte Google : reconnectez-le à Google."))
            } else if (typeof c.motDePasse === "string" && c.motDePasse.length > 0) {
                if (reglages.memoriser)
                    secretsAConserver[c.adresse] = { cle: cle(c.adresse, hote), motDePasse: c.motDePasse }
                boite.connecter(hote, c.adresse, c.motDePasse)
                ++connectes
            } else {
                demanderCompte({ id: p ? p.id : 0, adresse: c.adresse, hote: hote },
                               qsTr("Le mot de passe de ce compte n'était pas sauvegardé."))
            }
        }
        rafraichirArborescence()
        messageEtat.texte = qsTr("Configuration du %1 restaurée.").arg(dateLongue(s.date * 1000))
        if (fenetre.essai && fenetre.essai.scenario === "restauration") {
            console.log("scenario: restaurée,", (r.comptes || []).length, "compte(s),", r.images, "image(s),", connectes, "connexion(s)")
            var bilan = Qt.createQmlObject('import QtQuick; Timer { interval: 3000 }', fenetre)
            bilan.triggered.connect(scenarios.bilanScenarioRestauration)
            bilan.start()
        }
    }

    /// `geste` : « Se connecter… », un refus rouvre la fenêtre du compte ;
    /// sans lui (démarrage), le compte passe en « erreur ».
    function connecterCompte(compte, geste) {
        if (geste)
            marquerGeste(compte.adresse)
        var connu = compte.id > 0 ? compteParId(compte.id) : null
        // Un compte Microsoft ou Google ne vit que par son jeton au coffre.
        if (reglages.memoriser || (connu && compteOAuth(connu.auth)))
            coffre.lire(cle(compte.adresse, compte.hote))
        else
            demanderCompte(compte, "")
    }

    /// Compte à jetons OAuth2 : Microsoft ou Google, pas de mot de passe.
    function compteOAuth(auth) {
        return auth === "microsoft" || auth === "google"
    }

    /// Connexion d'un compte Google (Gmail) : comme `connecterMicrosoft` ;
    /// la suite revient par `googleConnecte` ou `googleRefuse`. La page de
    /// Google ne s'ouvre qu'après `dlgAvantGoogle`.
    function connecterGoogle(indice) {
        if (!boite.googleDisponible()) {
            messageEtat.erreur = qsTr("Comptes Google indisponibles dans cette version de MMail.")
            return
        }
        dlgAvantGoogle.indice = indice
        dlgAvantGoogle.open()
    }

    /// Avant la page de Google : son texte d'autorisation, imposé par Google
    /// pour l'accès IMAP et SMTP à Gmail (`https://mail.google.com/`), annonce
    /// la suppression définitive de tout le courrier ; ce dialogue dit ce que
    /// MMail en fait (retour d'un utilisateur, transmis par le mainteneur le 27/10).
    Dialog {
        id: dlgAvantGoogle
        property string indice: ""
        title: qsTr("Connexion à Google")
        modal: true
        anchors.centerIn: Overlay.overlay
        width: Math.min(520, fenetre.width - 24)
        ColumnLayout {
            width: parent.width
            spacing: 8
            Label {
                id: texteAvantGoogle
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Google va vous demander d'autoriser MMail à lire, rédiger, envoyer et supprimer définitivement tous vos e-mails Gmail. Ce texte est celui de Google : c'est le même pour toute application qui lit Gmail en IMAP, et MMail ne peut pas le changer.")
            }
            Label {
                id: suppressionAvantGoogle
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("MMail ne supprime définitivement que les messages que vous lui demandez d'effacer : « Supprimer » met un message dans la corbeille de Gmail ; il n'est effacé pour de bon que dans la corbeille ou les indésirables, ou par « Vider », toujours après confirmation.")
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.75
                font.pixelSize: 11
                text: qsTr("Sur la page de Google, cochez la case de l'accès à Gmail si elle ne l'est pas : sans elle, MMail ne peut rien lire.")
            }
        }
        footer: DialogButtonBox {
            Button {
                text: qsTr("Continuer chez Google")
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
            Button {
                text: qsTr("Annuler")
                DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
            }
        }
        onAccepted: fenetre.ouvrirGoogle(indice)
    }

    /// La page de Google, dans le navigateur ; sous Android, l'accord des
    /// services Google (0.7.0).
    function ouvrirGoogle(indice) {
        marquerGeste(indice)
        if (connexionAndroid.disponible) {
            connexionAndroid.connecter("google", indice || "")
            messageEtat.texte = qsTr("Connexion à Google…")
            return
        }
        var url = boite.connecterGoogle(indice)
        if (url.length === 0) {
            messageEtat.erreur = qsTr("Connexion à Google impossible : %1").arg(boite.erreur)
            return
        }
        Qt.openUrlExternally(url)
        messageEtat.texte = qsTr("Connexion à Google dans votre navigateur : MMail attend son retour…")
    }

    /// Ajout d'un compte Microsoft : l'adresse d'abord — elle mène à la
    /// connexion de son organisation, ou à celle des comptes personnels pour
    /// Outlook.com, sans passer par un compte déjà connecté dans le navigateur
    /// (retour du mainteneur du 18/10).
    function ajouterMicrosoft(adresse) {
        if (adresse.indexOf("@") > 0) {
            connecterMicrosoft(adresse)
            return
        }
        dlgAdresseMicrosoft.open()
    }
    Dialog {
        id: dlgAdresseMicrosoft
        title: qsTr("Compte Microsoft")
        modal: true
        anchors.centerIn: Overlay.overlay
        width: Math.min(460, fenetre.width - 24)
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: {
            champAdresseMicrosoft.text = ""
            champAdresseMicrosoft.forceActiveFocus()
        }
        onAccepted: {
            if (champAdresseMicrosoft.text.indexOf("@") > 0)
                fenetre.connecterMicrosoft(champAdresseMicrosoft.text.trim())
        }
        ColumnLayout {
            width: parent.width
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Adresse du compte (Office 365 de l'entreprise, ou Outlook.com) :")
            }
            TextField {
                id: champAdresseMicrosoft
                MenuSaisie {}
                Layout.fillWidth: true
                placeholderText: qsTr("prenom.nom@entreprise.fr")
                inputMethodHints: Qt.ImhEmailCharactersOnly | Qt.ImhNoAutoUppercase
                onAccepted: dlgAdresseMicrosoft.accept()
            }
        }
    }

    /// Connexion d'un compte Microsoft : la page de Microsoft s'ouvre dans le
    /// navigateur ; la suite revient par `microsoftConnecte` ou
    /// `microsoftRefuse`. `indice` : l'adresse d'un compte à reconnecter.
    function connecterMicrosoft(indice) {
        if (!boite.microsoftDisponible()) {
            messageEtat.erreur = qsTr("Comptes Microsoft indisponibles dans cette version de MMail.")
            return
        }
        marquerGeste(indice)
        // Sous Android : MSAL, avec le courtier Microsoft Authenticator s'il
        // est là (accès conditionnel, appareil géré) — 0.7.0.
        if (connexionAndroid.disponible) {
            connexionAndroid.connecter("microsoft", indice || "")
            messageEtat.texte = qsTr("Connexion à Microsoft…")
            return
        }
        var url = boite.connecterMicrosoft(indice)
        if (url.length === 0) {
            messageEtat.erreur = qsTr("Connexion à Microsoft impossible : %1").arg(boite.erreur)
            return
        }
        // Sous Android, dans la page intégrée : le navigateur du système
        // laisserait MMail gelé en arrière-plan (retour du mainteneur du 18/10).
        if (Qt.platform.os === "android") {
            chargeurConnexion.source = "ConnexionIntegree.qml"
            chargeurConnexion.item.ouvrir(url)
            messageEtat.texte = qsTr("Connexion à Microsoft…")
            return
        }
        Qt.openUrlExternally(url)
        messageEtat.texte = qsTr("Connexion à Microsoft dans votre navigateur : MMail attend son retour…")
    }

    // ---- arborescence

    /// Toutes les lignes ont la même forme : un ListModel veut des rôles
    /// constants d'une ligne à l'autre.
    function normaliser(l) {
        return {
            genre: l.genre,
            compte: l.compte || 0,
            adresse: l.adresse || "",
            hote: l.hote || "",
            etat: l.etat || "",
            replie: l.replie === true,
            motif: l.motif || "",
            chemin: l.chemin || "",
            nom: l.nom || "",
            profondeur: l.profondeur || 0,
            role: l.role || "",
            selectionnable: l.selectionnable !== false,
            messages: l.messages || 0,
            nonLus: l.nonLus || 0,
            // Non-lus d'un compte entier, ou des sous-dossiers d'un dossier
            // (0.6.21) : montrés sur la ligne repliée.
            nonLusSous: l.nonLusSous || 0,
            masque: l.masque === true,
            favori: l.favori === true,
            enfants: l.enfants === true,
            // Boîte partagée du dossier et rôle lu à son nom (0.6.25) : noms
            // en français, favoris à l'adresse de la boîte.
            proprietaire: l.proprietaire || "",
            rolePartage: l.rolePartage || "",
            // Section de la liste : la rubrique Favoris, puis un groupe par compte.
            groupe: l.genre === "rubrique" || l.genre === "favori" || l.genre === "favori-vide"
                    ? "favoris" : "compte-" + (l.compte || 0)
        }
    }

    function clefLigne(l) {
        return l.genre + "\u0001" + l.compte + "\u0001" + l.chemin
    }

    /// Relit l'arborescence. Même structure : les lignes sont mises à jour en
    /// place, sans que la vue ne revienne en haut.
    function rafraichirArborescence() {
        var brutes = JSON.parse(boite.arborescence(reglages.afficherMasques))
        var lignes = brutes.map(normaliser)
        poserLignes(modeleFavoris, lignes.filter(function(l) { return l.groupe === "favoris" }))
        poserLignes(modeleArborescence, lignes.filter(function(l) { return l.groupe !== "favoris" }))
        // Lues sur les lignes brutes : les boîtes partagées, une liste, ne
        // passent pas dans le modèle de l'arborescence.
        var comptes = brutes.filter(function(l) { return l.genre === "compte" })
                            .map(function(l) {
                                return { compte: l.compte, adresse: l.adresse, hote: l.hote,
                                         partagees: l.partagees || [] }
                            })
        // Réaffecté seulement s'il change : le menu reconstruit ses entrées à
        // chaque affectation, et l'arborescence est relue à chaque veille.
        if (JSON.stringify(comptes) !== JSON.stringify(comptesConnus))
            comptesConnus = comptes
        majInfoDossier()
    }

    /// Même structure : les lignes sont mises à jour en place, sans que la
    /// vue ne revienne en haut.
    function poserLignes(modele, lignes) {
        var memeForme = lignes.length === modele.count
        for (var i = 0; memeForme && i < lignes.length; ++i)
            memeForme = clefLigne(lignes[i]) === clefLigne(modele.get(i))
        if (memeForme) {
            for (var j = 0; j < lignes.length; ++j)
                modele.set(j, lignes[j])
        } else {
            modele.clear()
            modele.append(lignes)
        }
    }

    function libelleLigne(l) {
        if (l.genre === "rubrique")
            return qsTr("Favoris")
        if (l.genre === "favori-vide")
            return qsTr("Glissez un dossier ici")
        if (l.genre === "compte")
            return l.adresse
        var nom = l.nom
        // Rôle annoncé par le serveur ; à défaut, dans une boîte partagée,
        // celui que dit son nom (0.6.25 : « INBOX », « Trash »… restaient en
        // anglais).
        var role = l.role || l.rolePartage || ""
        if (role === "Sent") nom = qsTr("Éléments envoyés")
        else if (role === "Drafts") nom = qsTr("Brouillons")
        else if (role === "Trash") nom = qsTr("Éléments supprimés")
        else if (role === "Junk") nom = qsTr("Courrier indésirable")
        else if (role === "Archive") nom = qsTr("Archives")
        else if (l.chemin === "INBOX" || role === "Inbox") nom = qsTr("Boîte de réception")
        if (l.genre === "favori") {
            // Un favori dit de quelle boîte il est : celle qui est partagée,
            // sinon le compte (capture du 27/10/2026 : trois « INBOX — »
            // suivis de l'adresse du compte). Une boîte partagée montrée
            // sous son propre nom est sa boîte de réception.
            if (l.proprietaire && nom.toLowerCase() === l.proprietaire.toLowerCase())
                nom = qsTr("Boîte de réception")
            return nom + " — " + (l.proprietaire || l.adresse)
        }
        return nom
    }

    function libelleCourant() {
        for (var i = 0; i < modeleArborescence.count; ++i) {
            var l = modeleArborescence.get(i)
            if (l.genre === "dossier" && l.compte === boite.compteCourant
                    && l.chemin === boite.dossierCourant)
                return libelleLigne(l)
        }
        return boite.dossierCourant
    }

    // ---- liste des messages

    function ouvrirDossier(compte, chemin) {
        tiroir.close()
        // Un dossier choisi dans l'arborescence met fin à une recherche dans
        // toutes les boîtes, même s'il est celui du dernier résultat lu.
        var sortieGlobale = rechercheGlobale || vueUnifiee
        var nonLusSeuls = rechercheNonLusSeuls
        if (sortieGlobale) {
            sortirRechercheGlobale()
            vueUnifiee = false
            unifieeAvantRecherche = false
            colonneListe.champRecherche.text = ""
        }
        if (sortieGlobale || compte !== boite.compteCourant || chemin !== boite.dossierCourant) {
            // « Non lus » sans texte ne suit pas d'un dossier à l'autre : le
            // dossier choisi s'ouvre entier, la case décochée.
            if (nonLusSeuls)
                colonneListe.nonLusRecherche.checked = false
            rechercheNonLusSeuls = false
            recherche = ""
            uidsServeur = []
            if (!colonneListe.porteeRecherche.globale)
                colonneListe.champRecherche.text = ""
            viderListe()
            if (boite.ouvrirDossier(compte, chemin)) {
                // L'index s'affiche tout de suite ; la synchronisation suit —
                // sauf hors connexion, que le noyau vient de signaler.
                rafraichirListe(sortieGlobale)
                if (boite.erreur.indexOf("compte hors ligne") !== 0)
                    messageEtat.texte = qsTr("Lecture de %1…").arg(libelleCourant())
            }
        } else {
            boite.ouvrirDossier(compte, chemin)
        }
        if (compact)
            vue = 1
    }

    function viderListe() {
        arreterSuite()
        pieces = []
        modeleMessages.clear()
        selection = ({})
        ancre = -1
        uidCourant = 0
        colonneLecture.sujetAffiche.text = ""
        colonneLecture.auteurAffiche.text = ""
        adresseAffichee = ""
        afficherTexte(qsTr("Aucun message sélectionné."))
    }

    /// Relit la liste depuis l'index. Le noyau ne rend que ce qui a changé
    /// depuis sa lecture précédente — retirés, ajoutés, modifiés —, appliqué
    /// ligne à ligne : relire et reconstruire 40 000 lignes figeait la fenêtre
    /// à chaque message arrivé. La liste entière ne revient qu'à l'ouverture
    /// d'un dossier, après de très nombreux changements, ou si `complet` —
    /// quand des lignes retirées d'avance doivent réapparaître.
    function rafraichirListe(complet) {
        // En recherche, la liste est celle des résultats : on la recherche à
        // nouveau, et l'index tient compte des changements.
        if (enRecherche) {
            poserResultats()
            return
        }
        if (vueUnifiee) {
            poserBoitesUnifiees()
            return
        }
        var enHaut = listeEnHaut()
        var c = JSON.parse(boite.changementsListe(complet === true))
        if (c.complet !== undefined) {
            if (triMessages.autreQueLIndex)
                poserListeTriee(c.complet, c.suite === true)
            else
                poserListe(c.complet, c.suite === true)
            return
        }
        // Rangée autrement que l'index : chaque ligne se place, ou se
        // retrouve, selon le tri.
        if (triMessages.autreQueLIndex) {
            var bornesTri = bornesGroupes()
            var hors = triMessages.appliquer(c, function(uid) { return fenetre.masquee(cleDeplacement(uid)) },
                                             function(h) { return groupeDate(h, bornesTri) })
            if (enHaut)
                colonneListe.vueMessages.positionViewAtBeginning()
            oublierAbsents(hors)
            majInfoDossier()
            majCategoriesAffichees()
            return
        }
        var absents = {}
        for (var i = 0; i < c.retires.length; ++i) {
            var r = c.retires[i]
            var k = rangExact(r.h, r.uid)
            if (k >= 0)
                modeleMessages.remove(k)
            absents[r.uid] = true
        }
        // Drapeau de suivi compris : posé sur le téléphone ou dans le
        // webmail, il arrive ainsi sans changer de dossier.
        for (var j = 0; j < c.modifies.length; ++j) {
            var m = c.modifies[j]
            var km = rangExact(m.h, m.uid)
            if (km >= 0)
                modeleMessages.set(km, m)
        }
        var bornes = bornesGroupes()
        for (var a = 0; a < c.ajoutes.length; ++a) {
            var n = c.ajoutes[a]
            delete absents[n.uid]
            if (fenetre.masquee(cleDeplacement(n.uid)) || rangExact(n.h, n.uid) >= 0)
                continue
            n.groupe = groupeDate(n.h, bornes)
            modeleMessages.insert(rangInsertion(n.h, n.uid), n)
        }
        if (enHaut)
            colonneListe.vueMessages.positionViewAtBeginning()
        oublierAbsents(absents)
        majInfoDossier()
        majCategoriesAffichees()
    }

    /// Vrai si la liste est tout en haut. Des messages qui arrivent au-dessus
    /// doivent alors se voir : la vue garde sinon à l'écran les lignes déjà
    /// affichées, et les nouvelles se glissent au-dessus (constaté le 15/10, à
    /// la première synchronisation d'une boîte Gmail de 1 300 messages).
    function listeEnHaut() {
        return modeleMessages.count === 0 || colonneListe.vueMessages.contentY <= colonneListe.vueMessages.originY + 1
    }

    /// Pose une liste entière, en gardant la position et ce qui est choisi.
    /// `suite` : ce n'est que la première page d'un gros dossier, le reste
    /// arrive par paquets (cf. `chargerSuite`).
    function poserListe(liste, suite) {
        arreterSuite()
        var messages = liste.filter(function(m) {
            return !fenetre.masquee(cleDeplacement(m.uid))
        })
        var enHaut = listeEnHaut()
        var position = colonneListe.vueMessages.contentY
        var rangHaut = Math.max(0, colonneListe.rangModele(colonneListe.vueMessages.indexAt(1, position + 1)))
        modeleMessages.clear()
        modeleMessages.append(grouper(messages))
        var presents = {}
        for (var k = 0; k < messages.length; ++k)
            presents[messages[k].uid] = true
        if (suite === true) {
            minuteurSuite.start()
            // Ce qui était à l'écran et ce qui est choisi doivent y être tout
            // de suite : la suite se lit d'un trait jusqu'à les avoir.
            var attendus = {}
            for (var choisi in selection)
                attendus[choisi] = true
            if (uidCourant > 0)
                attendus[uidCourant] = true
            for (var p in presents)
                delete attendus[p]
            while (minuteurSuite.running
                   && (modeleMessages.count <= rangHaut + 80 || Object.keys(attendus).length > 0)) {
                var page = chargerSuite()
                for (var q = 0; q < page.length; ++q) {
                    presents[page[q].uid] = true
                    delete attendus[page[q].uid]
                }
            }
        }
        if (enHaut)
            colonneListe.vueMessages.positionViewAtBeginning()
        else
            colonneListe.vueMessages.contentY = position
        // La sélection ne garde que les messages encore là — ceux qui manquent
        // alors qu'une suite reste à lire n'y sont plus non plus : elle a été
        // lue jusqu'à les trouver.
        var absents = {}
        for (var uid in selection)
            if (!presents[uid])
                absents[uid] = true
        if (uidCourant > 0 && !presents[uidCourant])
            absents[uidCourant] = true
        oublierAbsents(absents)
        majInfoDossier()
        majCategoriesAffichees()
    }

    // Pagination (0.5.9) : ouvrir un dossier de 40 000 messages figeait la
    // fenêtre 1,5 s — l'essentiel à analyser le JSON de la liste entière. La
    // première page s'affiche aussitôt ; le reste suit par paquets, entre deux
    // images, relus dans l'index au moment où ils arrivent.
    // Un paquet coûte ~20 ms (index, JSON, modèle) : la fenêtre reste fluide.
    readonly property int taillePaquet: 500
    // Scénario « mesure-liste » : nombre et durée des paquets.
    property var mesureSuite: null
    Timer {
        id: minuteurSuite
        interval: 1
        repeat: true
        onTriggered: fenetre.chargerSuite()
    }

    /// Paquet suivant de la liste, ajouté à la fin ; rend ses lignes.
    function chargerSuite() {
        var debut = Date.now()
        var r = JSON.parse(boite.suiteListe(taillePaquet))
        if (!r.suite)
            minuteurSuite.stop()
        var lignes = r.lignes.filter(function(m) {
            return !fenetre.masquee(cleDeplacement(m.uid))
        })
        if (lignes.length > 0)
            modeleMessages.append(grouper(lignes))
        if (mesureSuite) {
            mesureSuite.paquets += 1
            mesureSuite.plusLong = Math.max(mesureSuite.plusLong, Date.now() - debut)
        }
        return lignes
    }

    function arreterSuite() {
        minuteurSuite.stop()
    }

    /// La liste entière, tout de suite : avant ce qui porte sur toutes ses
    /// lignes (tout sélectionner).
    function completerListe() {
        while (minuteurSuite.running)
            chargerSuite()
    }

    /// Liste d'un dossier rangée autrement que l'index, qui la rend du plus
    /// récent au plus ancien, par pages (demande d'un utilisateur du
    /// 18/12/2026) : elle se lit en entier, d'un trait, puis se trie sur le
    /// poste. Le coût vient surtout de l'analyse du JSON et du tri : de l'ordre
    /// d'une seconde pour 40 000 messages, quelques dizaines de millisecondes
    /// pour quelques milliers. Les changements suivants s'appliquent ligne à
    /// ligne (cf. TriMessages.appliquer). `premiere` : la première page ; le
    /// reste se lit tout de suite si `suite`.
    function poserListeTriee(premiere, suite) {
        arreterSuite()
        var lignes = premiere
        while (suite) {
            var r = JSON.parse(boite.suiteListe(5000))
            lignes = lignes.concat(r.lignes)
            suite = r.suite === true
        }
        poserListe(triMessages.poser(lignes))
    }

    /// Retire de la sélection et de l'affichage les messages disparus.
    function oublierAbsents(absents) {
        var reste = {}
        var change = false
        for (var uid in selection) {
            if (absents[uid])
                change = true
            else
                reste[uid] = true
        }
        if (change)
            selection = reste
        if (uidCourant > 0 && absents[uidCourant]) {
            uidCourant = 0
            colonneLecture.sujetAffiche.text = ""
            colonneLecture.auteurAffiche.text = ""
            adresseAffichee = ""
            afficherTexte(qsTr("Aucun message sélectionné."))
        }
    }

    // ---- recherche

    /// Lance la recherche saisie, ou `texteImpose` (une recherche passée, choisie
    /// dans la liste). Dans le dossier ouvert comme dans toutes les boîtes, la
    /// liste ne contient plus que les résultats.
    function lancerRecherche(texteImpose) {
        var texte = (texteImpose !== undefined ? texteImpose : colonneListe.champRecherche.text).trim()
        colonneListe.panneauHistorique.close()
        // Champ vide : les non-lus seuls si « Non lus » est cochée, sinon la
        // liste entière revient.
        var nonLusSeuls = texte.length === 0
        if (nonLusSeuls && !colonneListe.nonLusRecherche.checked) {
            quitterRecherche()
            return
        }
        colonneListe.champRecherche.text = texte
        if (!nonLusSeuls)
            noterRecherche(texte)
        if (vueUnifiee) {
            vueUnifiee = false
            unifieeAvantRecherche = true
            cleChoisie = ""
            viderListe()
        }
        rechercheNonLus = colonneListe.nonLusRecherche.checked
        rechercheObjetSeul = colonneListe.objetSeulRecherche.checked && !nonLusSeuls
        nonLusMontres = ({})
        if (colonneListe.porteeRecherche.globale) {
            if (!rechercheGlobale)
                dossierAvantRecherche = boite.dossierCourant.length > 0
                        ? { compte: boite.compteCourant, chemin: boite.dossierCourant } : null
            // « Cette boîte » : celle du dossier d'où l'on part.
            rechercheCompte = colonneListe.porteeRecherche.boiteSeule
                    ? (dossierAvantRecherche ? dossierAvantRecherche.compte : boite.compteCourant) : 0
            rechercheChemin = dossierAvantRecherche ? dossierAvantRecherche.chemin : boite.dossierCourant
            if (colonneListe.porteeRecherche.boiteSeule && rechercheCompte <= 0) {
                messageEtat.texte = qsTr("Ouvrez d'abord un dossier de la boîte où chercher.")
                return
            }
            rechercheGlobale = true
            rechercheNonLusSeuls = nonLusSeuls
            recherche = texte
            uidsServeur = []
            cleChoisie = ""
            arreterRecherchePartout()
            viderListe()
            poserResultats()
            // L'index répond tout de suite ; le serveur suit, dossier par
            // dossier, dans le texte des messages — ou leur objet et leur
            // expéditeur seulement — et jusque dans les dossiers jamais
            // ouverts sur ce poste. Les non-lus seuls aussi (0.6.45) : ceux
            // de l'index seul laissaient de côté ces dossiers-là.
            dossiersPartout = rechercheCompte > 0
                    ? boite.chercherDansLeCompteSurLeServeur(texte, rechercheCompte, rechercheChemin,
                                                             rechercheObjetSeul, nonLusSeuls)
                    : boite.chercherPartoutSurLeServeur(texte, rechercheObjetSeul, nonLusSeuls)
            messageEtat.texte = (boite.rechercheApprochee() ? qsTr("Rien d'exact sur le poste : fautes de frappe tolérées. ") : "")
                    + etatRecherchePartout()
            return
        }
        // De toutes les boîtes au dossier actif : celui d'où l'on était parti.
        if (rechercheGlobale) {
            var avant = dossierAvantRecherche
            sortirRechercheGlobale()
            if (avant)
                boite.ouvrirDossier(avant.compte, avant.chemin)
            colonneListe.champRecherche.text = texte
        }
        if (boite.dossierCourant.length === 0)
            return
        rechercheNonLusSeuls = nonLusSeuls
        recherche = texte
        uidsServeur = []
        poserResultats()
        // Les non-lus du dossier : l'index tout de suite, puis le serveur
        // (0.6.45), qui connaît aussi ceux que l'index n'a pas encore.
        if (nonLusSeuls) {
            messageEtat.texte = boite.chercherSurLeServeur("", false, true)
                    ? qsTr("Non lus seulement : %1 sur le poste — le serveur cherche aussi…")
                      .arg(accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
                    : qsTr("Non lus seulement : %1 (messages déjà sur le poste, compte hors ligne).")
                      .arg(accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
            return
        }
        // Rien d'exact dans l'index : les résultats tolèrent des fautes de
        // frappe (0.6.22), et la barre le dit.
        var approchee = boite.rechercheApprochee()
        // Ce que le serveur parcourt, pour la barre d'état.
        var ouCherche = !rechercheObjetSeul ? qsTr("dans le texte des messages")
                : dossierDEnvoi ? qsTr("dans l'objet et les destinataires des messages")
                : qsTr("dans l'objet et l'expéditeur des messages")
        if (!boite.chercherSurLeServeur(texte, rechercheObjetSeul, false))
            messageEtat.texte = approchee
                    ? qsTr("Recherche « %1 » : rien d'exact ; %2 en tolérant des fautes de frappe (index seulement, compte hors ligne).")
                      .arg(texte).arg(accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats")))
                    : qsTr("Recherche dans l'index seulement (compte hors ligne).")
        else if (approchee)
            messageEtat.texte = qsTr("Recherche « %1 » : rien d'exact ; %2 sur le poste en tolérant des fautes de frappe — le serveur cherche aussi %3…")
                    .arg(texte).arg(accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats"))).arg(ouCherche)
        else
            messageEtat.texte = qsTr("Recherche « %1 » : %2 sur le poste — le serveur cherche aussi %3…")
                    .arg(texte).arg(accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats"))).arg(ouCherche)
    }

    /// Résultats de l'index et ceux que le serveur a trouvés dans le texte des
    /// messages — du dossier ouvert, ou de chaque dossier de chaque boîte —,
    /// du plus récent au plus ancien.
    function poserResultats() {
        if (rechercheGlobale) {
            var trouves = JSON.parse(boite.chercherSelon(recherche, rechercheCompte > 0 ? 1 : 2, rechercheCompte,
                                                         rechercheChemin, rechercheNonLus))
            var connus = {}
            for (var j = 0; j < trouves.length; ++j)
                connus[trouves[j].compte + "\n" + trouves[j].chemin + "\n" + trouves[j].uid] = true
            for (var cle in trouvesPartout) {
                var absents = trouvesPartout[cle].filter(function(u) { return !connus[cle + "\n" + u] })
                if (absents.length === 0)
                    continue
                var coupure = cle.indexOf("\n")
                trouves = trouves.concat(JSON.parse(boite.trouvesParUid(Number(cle.slice(0, coupure)),
                                                                         cle.slice(coupure + 1),
                                                                         absents.join(","))))
            }
            // Trouvés par le serveur : non lus seulement, comme l'index — ceux
            // déjà montrés restent, lus depuis.
            if (rechercheNonLus) {
                var presents = {}
                trouves.forEach(function(r) { presents[cleResultat(r.compte, r.chemin, r.uid)] = true })
                var parDossier = {}
                for (var montre in nonLusMontres) {
                    if (presents[montre])
                        continue
                    var parties = montre.split("\u0001")
                    var dossier = parties[0] + "\u0001" + parties[1]
                    parDossier[dossier] = (parDossier[dossier] || []).concat([parties[2]])
                }
                for (var d in parDossier) {
                    var cd = d.split("\u0001")
                    trouves = trouves.concat(JSON.parse(boite.trouvesParUid(Number(cd[0]), cd[1], parDossier[d].join(","))))
                }
                trouves = trouves.filter(function(r) { return !r.lu || nonLusMontres[cleResultat(r.compte, r.chemin, r.uid)] })
                trouves.forEach(function(r) { nonLusMontres[cleResultat(r.compte, r.chemin, r.uid)] = true })
            }
            // Les plus récents d'abord pour la coupure, puis le tri choisi.
            trouves.sort(function(a, b) { return b.h - a.h || b.uid - a.uid })
            resultatsTronques = trouves.length > resultatsMax
            poserListe(triMessages.trier(trouves.slice(0, resultatsMax).map(function(r) {
                // Une liste JS deviendrait un sous-modèle dans la ListModel.
                r.cheminAffiche = cheminResultat(r)
                delete r.segments
                return r
            })))
            return
        }
        var lignes = JSON.parse(boite.chercherSelon(recherche, 0, 0, "", rechercheNonLus))
        var vus = {}
        for (var i = 0; i < lignes.length; ++i)
            vus[lignes[i].uid] = true
        var manquants = uidsServeur.filter(function(u) { return !vus[u] })
        // Non lus seulement : ceux déjà montrés restent, lus depuis.
        if (rechercheNonLus)
            for (var montre in nonLusMontres)
                if (!vus[montre] && manquants.indexOf(Number(montre)) < 0)
                    manquants.push(Number(montre))
        if (manquants.length > 0)
            lignes = lignes.concat(JSON.parse(boite.messagesParUid(manquants.join(","))))
        if (rechercheNonLus) {
            lignes = lignes.filter(function(r) { return !r.lu || nonLusMontres[r.uid] })
            lignes.forEach(function(r) { nonLusMontres[r.uid] = true })
        }
        poserListe(triMessages.trier(lignes))
    }

    /// « Trier par » : la liste affichée — dossier, recherche ou toutes les
    /// BàL — se range selon `cle`, et le choix reste pour les suivantes.
    function trierListe(cle) {
        // Maj+clic étend ensuite la sélection depuis le même message, à son
        // nouveau rang : ce qui le range est noté avant que la liste change.
        var a = ancre >= 0 && ancre < modeleMessages.count ? modeleMessages.get(ancre) : null
        var repere = a ? { uid: a.uid, h: a.h, taille: a.taille, expediteur: a.expediteur, adresse: a.adresse,
                           destinataires: a.destinataires, sujet: a.sujet, role: a.role,
                           cheminAffiche: a.cheminAffiche } : null
        reglages.triListe = cle
        if (enRecherche)
            poserResultats()
        else if (vueUnifiee)
            poserBoitesUnifiees()
        else if (boite.dossierCourant.length > 0)
            rafraichirListe(true)
        colonneListe.vueMessages.positionViewAtBeginning()
        ancre = repere ? triMessages.rangExact(repere, triMessages.cleDe(repere)) : -1
    }

    function sortirRechercheGlobale() {
        rechercheCompte = 0
        rechercheChemin = ""
        rechercheGlobale = false
        rechercheNonLusSeuls = false
        cleChoisie = ""
        dossierAvantRecherche = null
        recherche = ""
        uidsServeur = []
        arreterRecherchePartout()
        viderListe()
    }

    /// Arrête la recherche sur le serveur de toutes les boîtes, si elle court
    /// encore : les dossiers qui restaient ne sont pas interrogés.
    function arreterRecherchePartout() {
        if (dossiersFaits < dossiersPartout)
            boite.chercherPartoutSurLeServeur("", false, false)
        trouvesPartout = ({})
        dossiersPartout = 0
        dossiersFaits = 0
        inachevesPartout = []
        resultatsTronques = false
    }

    /// État d'une recherche dans toutes les boîtes, pour la barre d'état.
    function etatRecherchePartout() {
        var nombre = accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats"))
        if (resultatsTronques)
            nombre = qsTr("les %1 plus récents").arg(modeleMessages.count)
        var debut = qsTr("Recherche « %1 » dans toutes les boîtes : %2").arg(recherche).arg(nombre)
        if (rechercheNonLusSeuls)
            debut = qsTr("Non lus, %1 : %2")
                    .arg(rechercheCompte > 0 ? qsTr("tous les dossiers de la boîte") : qsTr("toutes les boîtes"))
                    .arg(accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
        if (dossiersPartout === 0)
            return debut + qsTr(" (messages déjà sur le poste seulement : aucun compte connecté).")
        if (dossiersFaits < dossiersPartout)
            return debut + qsTr(" — recherche sur le serveur, dossier %1 sur %2…").arg(dossiersFaits + 1).arg(dossiersPartout)
        if (inachevesPartout.length === 0)
            return debut + "."
        // Dossiers où le serveur n'a pas fini : les premiers par leur nom.
        var noms = inachevesPartout.slice(0, 3).map(function(d) { return qsTr("« %1 »").arg(d.nom) })
        if (inachevesPartout.length > 3)
            noms.push(qsTr("%1 autres").arg(inachevesPartout.length - 3))
        return debut + qsTr(" — le serveur n'a pas fini de chercher dans %1 (%2) : messages déjà sur le poste seulement.")
                .arg(noms.join(", ")).arg(inachevesPartout[0].motif)
    }

    /// Sort de la recherche : la liste du dossier revient entière — celui d'où
    /// l'on était parti, après une recherche dans toutes les boîtes.
    function quitterRecherche() {
        colonneListe.champRecherche.text = ""
        colonneListe.panneauHistorique.close()
        // Sortir de la recherche, c'est aussi quitter les non-lus seuls.
        colonneListe.nonLusRecherche.checked = false
        if (!enRecherche)
            return
        if (unifieeAvantRecherche) {
            sortirRechercheGlobale()
            ouvrirBoitesUnifiees()
            return
        }
        if (rechercheGlobale) {
            var avant = dossierAvantRecherche
            sortirRechercheGlobale()
            if (avant)
                boite.ouvrirDossier(avant.compte, avant.chemin)
            // Le noyau a suivi les résultats choisis : la liste est relue en
            // entier, jamais par différence.
            rafraichirListe(true)
            return
        }
        recherche = ""
        rechercheNonLusSeuls = false
        uidsServeur = []
        rafraichirListe(true)
    }

    /// Chemin lisible du dossier d'un résultat : compte › dossiers parents ›
    /// dossier, nommés comme dans l'arborescence.
    function cheminResultat(r) {
        var c = compteParId(r.compte)
        var tete = c ? c.adresse : ""
        var noms = (r.segments && r.segments.length > 0 ? r.segments : [r.dossier]).slice()
        // Dans une boîte partagée (0.6.25) : son adresse en tête, au lieu de
        // celle du compte, puis le chemin dans la boîte.
        if (r.proprietaire) {
            var rang = noms.map(function(n) { return n.toLowerCase() }).indexOf(r.proprietaire.toLowerCase())
            if (rang >= 0) {
                tete = r.proprietaire
                noms = noms.slice(rang + 1)
                if (noms.length === 0)
                    noms = [qsTr("Boîte de réception")]
            }
        }
        var dernier = noms.length - 1
        if (dernier > 0 && noms[0].toUpperCase() === "INBOX")
            noms[0] = qsTr("Boîte de réception")
        noms[dernier] = libelleLigne({ genre: "dossier", nom: noms[dernier], role: r.role || "",
                                       rolePartage: r.rolePartage || "", chemin: r.chemin })
        return (tete ? tete + " › " : "") + noms.join(" › ")
    }

    /// Boîte de réception unifiée : les réceptions de tous les comptes.
    /// « Toutes les BàL » éteint (interrupteur de l'en-tête, 0.6.14) : retour
    /// au dossier ouvert dans le noyau — celui du dernier message lu dans la
    /// liste —, à défaut à la boîte de réception du premier compte.
    function quitterBoitesUnifiees() {
        if (boite.dossierCourant.length > 0)
            ouvrirDossier(boite.compteCourant, boite.dossierCourant)
        else if (comptesConnus.length > 0)
            ouvrirDossier(comptesConnus[0].compte, "INBOX")
    }

    function ouvrirBoitesUnifiees() {
        tiroir.close()
        if (rechercheGlobale)
            sortirRechercheGlobale()
        if (rechercheNonLusSeuls)
            colonneListe.nonLusRecherche.checked = false
        rechercheNonLusSeuls = false
        recherche = ""
        uidsServeur = []
        colonneListe.champRecherche.text = ""
        unifieeAvantRecherche = false
        cleChoisie = ""
        vueUnifiee = true
        viderListe()
        poserBoitesUnifiees()
        if (compact)
            vue = 1
    }

    /// Pose ou met à jour la boîte unifiée, ligne à ligne : elle se relit à
    /// chaque changement d'un compte — un message marqué lu au clic suffit —,
    /// et la vider pour la remplir ramenait la liste en haut quand on était
    /// descendu (constaté le 14/10). Les lignes restées en place gardent la
    /// leur, et la vue sa position.
    function poserBoitesUnifiees() {
        arreterSuite()
        // Rangées selon « Trier par », comme un dossier (18/12/2026) : le
        // noyau les rend du plus récent au plus ancien.
        var lignes = triMessages.trier(grouper(JSON.parse(boite.boitesDeReception()).map(function(r) {
            r.cheminAffiche = cheminResultat(r)
            delete r.segments
            return r
        }).filter(function(r) {
            return !fenetre.masquee(r.compte + "|" + r.chemin + "|" + r.uid)
        })))
        var cle = function(m) { return fenetre.cleResultat(m.compte, m.chemin, m.uid) }
        var voulues = {}
        for (var i = 0; i < lignes.length; ++i)
            voulues[cle(lignes[i])] = true
        var enHaut = listeEnHaut()
        if (modeleMessages.count === 0) {
            modeleMessages.append(lignes)
        } else {
            var dansLaListe = {}
            for (var k = modeleMessages.count - 1; k >= 0; --k) {
                var c = cle(modeleMessages.get(k))
                if (voulues[c])
                    dansLaListe[c] = true
                else
                    modeleMessages.remove(k)
            }
            // Les lignes arrivent dans l'ordre de la liste : chacune est
            // à son rang, à mettre à jour, à insérer, ou plus bas — deux
            // messages de même date peuvent changer d'ordre d'une lecture à
            // l'autre.
            for (var j = 0; j < lignes.length; ++j) {
                var l = lignes[j]
                var cl = cle(l)
                if (j < modeleMessages.count && cle(modeleMessages.get(j)) === cl) {
                    modeleMessages.set(j, l)
                } else if (!dansLaListe[cl]) {
                    modeleMessages.insert(j, l)
                } else {
                    for (var a = j + 1; a < modeleMessages.count; ++a) {
                        if (cle(modeleMessages.get(a)) === cl) {
                            modeleMessages.move(a, j, 1)
                            break
                        }
                    }
                    modeleMessages.set(j, l)
                }
            }
        }
        if (enHaut)
            colonneListe.vueMessages.positionViewAtBeginning()
        // Même règle que poserListe : la sélection ne garde que les messages
        // encore là.
        var presents = {}
        for (var p = 0; p < lignes.length; ++p)
            presents[lignes[p].uid] = true
        var absents = {}
        for (var uid in selection)
            if (!presents[uid])
                absents[uid] = true
        if (uidCourant > 0 && !presents[uidCourant])
            absents[uidCourant] = true
        oublierAbsents(absents)
        majInfoDossier()
    }

    function cleResultat(compte, chemin, uid) {
        return compte + "\u0001" + chemin + "\u0001" + uid
    }

    // ---- historique des recherches

    function historiqueRecherches() {
        try {
            var h = JSON.parse(reglages.historiqueRecherches)
            return Array.isArray(h) ? h : []
        } catch (e) {
            return []
        }
    }

    /// La plus récente en tête, sans doublon (casse ignorée), 50 au plus.
    function noterRecherche(texte) {
        var h = historiqueRecherches().filter(function(t) { return t.toLowerCase() !== texte.toLowerCase() })
        h.unshift(texte)
        reglages.historiqueRecherches = JSON.stringify(h.slice(0, 50))
    }

    /// Propose, sous le champ, les recherches passées qui contiennent ce qui
    /// est tapé (toutes si rien ne l'est).
    function proposerHistorique() {
        var filtre = colonneListe.champRecherche.text.trim().toLowerCase()
        var h = historiqueRecherches().filter(function(t) {
            return filtre.length === 0 || t.toLowerCase().indexOf(filtre) >= 0
        })
        colonneListe.panneauHistorique.entrees = h
        // Chaque lettre tapée refait la liste, et une ListView qui change de
        // modèle se place sur sa première ligne : Entrée lançait alors la
        // première recherche passée au lieu du texte tapé (demande d'un
        // utilisateur, 04/11/2026). Rien n'est choisi tant que les flèches
        // n'ont pas servi (0.6.37).
        colonneListe.panneauHistorique.contentItem.currentIndex = -1
        if (h.length > 0 && colonneListe.champRecherche.activeFocus)
            colonneListe.panneauHistorique.open()
        else
            colonneListe.panneauHistorique.close()
    }

    /// Premier rang dont la ligne ne précède pas (h, uid) : la liste est triée
    /// du plus récent au plus ancien, puis par UID décroissant, comme l'index.
    function rangInsertion(h, uid) {
        var bas = 0
        var haut = modeleMessages.count
        while (bas < haut) {
            var milieu = (bas + haut) >> 1
            var l = modeleMessages.get(milieu)
            if (l.h > h || (l.h === h && l.uid > uid))
                bas = milieu + 1
            else
                haut = milieu
        }
        return bas
    }

    /// Rang d'un message de la liste par sa date et son UID, -1 s'il n'y est pas.
    function rangExact(h, uid) {
        var i = rangInsertion(h, uid)
        return i < modeleMessages.count && modeleMessages.get(i).uid === uid ? i : -1
    }

    function indexDe(uid) {
        for (var i = 0; i < modeleMessages.count; ++i)
            if (modeleMessages.get(i).uid === uid)
                return i
        return -1
    }

    /// Clic sur la ligne `index` : seul (et affiché), ajouté ou retiré (Ctrl),
    /// ou étendu depuis l'ancre (Maj).
    function choisir(index, modificateurs) {
        if (index < 0 || index >= modeleMessages.count)
            return
        if (listeMulti) {
            choisirResultat(index)
            return
        }
        var uid = modeleMessages.get(index).uid
        var nouvelle = {}
        if (modificateurs & Qt.ShiftModifier && ancre >= 0) {
            var debut = Math.min(ancre, index), fin = Math.max(ancre, index)
            // Sans les messages des groupes repliés, qui ne se voient pas.
            for (var i = debut; i <= fin; ++i)
                if (!colonneListe.ligneCachee(i))
                    nouvelle[modeleMessages.get(i).uid] = true
        } else if (modificateurs & Qt.ControlModifier) {
            for (var u in selection)
                nouvelle[u] = true
            if (nouvelle[uid])
                delete nouvelle[uid]
            else
                nouvelle[uid] = true
            ancre = index
        } else {
            nouvelle[uid] = true
            ancre = index
        }
        selection = nouvelle
        colonneListe.vueMessages.currentIndex = colonneListe.rangVue(index)
        colonneListe.vueMessages.forceActiveFocus()
        var nombre = Object.keys(nouvelle).length
        if (nombre === 1 && nouvelle[uid])
            afficherMessage(uid, index)
        else if (nombre > 1)
            messageEtat.texte = accord(nombre, qsTr("message sélectionné."), qsTr("messages sélectionnés."))
    }

    /// Recherche dans toutes les boîtes : un seul résultat à la fois ; le noyau
    /// passe au dossier du message, sans que la liste des résultats ne change.
    function choisirResultat(index) {
        var r = modeleMessages.get(index)
        cleChoisie = cleResultat(r.compte, r.chemin, r.uid)
        var s = {}
        s[r.uid] = true
        selection = s
        ancre = index
        colonneListe.vueMessages.currentIndex = colonneListe.rangVue(index)
        colonneListe.vueMessages.forceActiveFocus()
        if (r.compte !== boite.compteCourant || r.chemin !== boite.dossierCourant)
            boite.ouvrirDossier(r.compte, r.chemin)
        afficherMessage(r.uid, index)
    }

    // En rangs de la vue, d'un message montré au suivant : ceux d'un groupe
    // replié sont sautés.
    function deplacerCurseur(pas, etendre) {
        var vue = colonneListe.vueMessages
        var n = vue.count
        var rang = Math.max(0, Math.min(n - 1, vue.currentIndex + pas))
        while (rang >= 0 && rang < n && colonneListe.ligneCachee(colonneListe.rangModele(rang)))
            rang += pas > 0 ? 1 : -1
        if (rang < 0 || rang >= n)
            return
        choisir(colonneListe.rangModele(rang), etendre ? Qt.ShiftModifier : 0)
        vue.positionViewAtIndex(rang, ListView.Contain)
    }

    function toutChoisir() {
        if (listeMulti)
            return
        completerListe()
        var nouvelle = {}
        for (var i = 0; i < modeleMessages.count; ++i)
            nouvelle[modeleMessages.get(i).uid] = true
        selection = nouvelle
    }

    /// « Inverser la sélection » (0.6.14, demande du mainteneur du 22/10) : les
    /// messages de la liste qui n'étaient pas choisis, et eux seuls.
    function inverserSelection() {
        if (listeMulti)
            return
        completerListe()
        var nouvelle = {}
        for (var i = 0; i < modeleMessages.count; ++i) {
            var uid = modeleMessages.get(i).uid
            if (selection[uid] !== true)
                nouvelle[uid] = true
        }
        selection = nouvelle
        var nombre = Object.keys(nouvelle).length
        messageEtat.texte = nombre === 0 ? qsTr("Aucun message sélectionné.")
                : accord(nombre, qsTr("message sélectionné."), qsTr("messages sélectionnés."))
    }

    /// Ce que portent les messages choisis, pour le menu d'un message : au
    /// moins un non lu, au moins un sans drapeau.
    // État de la sélection, tenu à jour pour les boutons « Marquer comme
    // lu / non lu » (0.8.1) : un message non lu parmi les choisis. Liaison :
    // elle se recalcule quand la sélection change, ou la liste (lu, non lu
    // posés à l'affichage), que `versionListe` compte.
    property int versionListe: 0
    Connections {
        target: modeleMessages
        function onDataChanged() { fenetre.versionListe++ }
        function onCountChanged() { fenetre.versionListe++ }
    }
    readonly property var etatChoix: {
        // Dépendances de la liaison.
        var dependances = [selection, cleChoisie, versionListe, listeMulti]
        var e = etatSelection()
        e.nombre = listeMulti ? (cleChoisie.length > 0 ? 1 : 0) : Object.keys(selection).length
        return e
    }

    function etatSelection() {
        var etat = { nonLu: false, sansDrapeau: false }
        for (var i = 0; i < modeleMessages.count; ++i) {
            var m = modeleMessages.get(i)
            var choisi = listeMulti ? cleResultat(m.compte, m.chemin, m.uid) === cleChoisie
                                    : selection[m.uid] === true
            if (!choisi)
                continue
            if (!m.lu)
                etat.nonLu = true
            if (!m.suivi)
                etat.sansDrapeau = true
        }
        return etat
    }

    // ---- rédaction

    /// Nom affiché et signatures d'une adresse : `nouvelle` pour les
    /// nouveaux messages, `reponse` pour les réponses et les transferts —
    /// chacune {signature, html}, vides s'il n'y en a pas ; `nouveaux` et
    /// `reponses` disent s'il y en a une.
    function identite(adresse) {
        var i = lireJson(reglagesRedaction.identites, {})[adresse] || {}
        var sn = null, sr = null
        if (identiteAncienne(i)) {
            // Forme d'avant la 0.6.18 : une signature en propre, et deux cases.
            var propre = { signature: i.signature || "", html: i.html || "" }
            var pleine = propre.signature.length > 0 || propre.html.length > 0
            sn = i.nouveaux !== false && pleine ? propre : null
            sr = i.reponses !== false && pleine ? propre : null
        } else {
            var liste = signaturesNommees()
            sn = signatureDe(liste, i.sigNouveaux)
            sr = signatureDe(liste, i.sigReponses)
        }
        var vide = { signature: "", html: "" }
        var n = sn ? { signature: sn.signature || "", html: sn.html || "" } : vide
        var r = sr ? { signature: sr.signature || "", html: sr.html || "" } : vide
        return { nom: i.nom || "", nouvelle: n, reponse: r, nouveaux: sn !== null, reponses: sr !== null,
                 sigNouveaux: identiteAncienne(i) ? "" : (i.sigNouveaux || ""),
                 sigReponses: identiteAncienne(i) ? "" : (i.sigReponses || ""),
                 signature: (sn || sr || vide).signature || "", html: (sn || sr || vide).html || "" }
    }

    /// Pose l'identité d'une adresse : {nom, sigNouveaux, sigReponses}, ou la
    /// forme d'avant (une signature en propre), que la bibliothèque reprend.
    function poserIdentite(adresse, valeur) {
        var table = lireJson(reglagesRedaction.identites, {})
        table[adresse] = valeur
        reglagesRedaction.identites = JSON.stringify(miroirsSignatures(table, signaturesNommees()))
        if (identiteAncienne(valeur))
            migrerSignatures()
    }

    // ---- signatures nommées (0.6.18) : une bibliothèque, et pour chaque
    // adresse d'envoi celle des nouveaux messages et celle des réponses et
    // transferts, comme dans Outlook.

    function lireJson(texte, defaut) {
        try {
            var v = JSON.parse(texte)
            return v === null || typeof v !== typeof defaut ? defaut : v
        } catch (e) {
            return defaut
        }
    }

    /// Bibliothèque : [{id, nom, signature, html}], dans l'ordre de création.
    function signaturesNommees() {
        var l = lireJson(reglagesRedaction.signatures, [])
        return Array.isArray(l) ? l : []
    }

    function signatureDe(liste, id) {
        if (!id)
            return null
        for (var k = 0; k < liste.length; ++k)
            if (liste[k].id === id)
                return liste[k]
        return null
    }

    /// Une identité d'avant la 0.6.18 : sa signature en propre, sans choix
    /// dans la bibliothèque.
    function identiteAncienne(i) {
        return !!i && i.sigNouveaux === undefined && i.sigReponses === undefined
    }

    /// Identifiant libre dans la bibliothèque.
    function nouvelIdSignature(liste) {
        var n = 0
        for (var k = 0; k < liste.length; ++k)
            n = Math.max(n, parseInt(liste[k].id, 10) || 0)
        return String(n + 1)
    }

    /// Nom libre dans la bibliothèque : `nom`, sinon « nom (2) »…
    function nomLibreSignature(liste, nom) {
        var pris = function(n) { return liste.some(function(s) { return s.nom === n }) }
        var essai = nom, k = 2
        while (pris(essai))
            essai = nom + " (" + (k++) + ")"
        return essai
    }

    /// Chaque identité garde aussi sa signature à l'ancienne — celle des
    /// nouveaux messages, sinon celle des réponses — : une 0.6.17 relancée
    /// sur ce profil signe encore. Une signature disparue de la bibliothèque
    /// n'est plus choisie.
    function miroirsSignatures(table, liste) {
        for (var a in table) {
            var i = table[a]
            if (identiteAncienne(i))
                continue
            var sn = signatureDe(liste, i.sigNouveaux), sr = signatureDe(liste, i.sigReponses)
            i.sigNouveaux = sn ? sn.id : ""
            i.sigReponses = sr ? sr.id : ""
            var s = sn || sr
            i.signature = s ? s.signature || "" : ""
            i.html = s ? s.html || "" : ""
            i.nouveaux = sn !== null
            i.reponses = sr !== null
        }
        return table
    }

    /// Range dans la bibliothèque les signatures d'avant la 0.6.18 : celle de
    /// chaque adresse devient une signature nommée d'après elle — une seule
    /// pour un même contenu —, choisie pour les usages que cochaient ses cases.
    /// Au démarrage, et après une identité posée à l'ancienne (retour à une
    /// 0.6.17 entre-temps, scénarios d'essai).
    function migrerSignatures() {
        var table = lireJson(reglagesRedaction.identites, {})
        var liste = signaturesNommees()
        var change = false
        for (var adresse in table) {
            var i = table[adresse]
            if (!identiteAncienne(i))
                continue
            var texte = i.signature || "", html = i.html || ""
            var id = ""
            if (texte.length > 0 || html.length > 0) {
                for (var k = 0; k < liste.length && id === ""; ++k)
                    if ((liste[k].signature || "") === texte && (liste[k].html || "") === html)
                        id = liste[k].id
                if (id === "") {
                    id = nouvelIdSignature(liste)
                    liste.push({ id: id, nom: nomLibreSignature(liste, adresse), signature: texte, html: html,
                                 origine: adresse })
                }
            }
            i.sigNouveaux = i.nouveaux !== false ? id : ""
            i.sigReponses = i.reponses !== false ? id : ""
            change = true
        }
        if (!change)
            return
        reglagesRedaction.signatures = JSON.stringify(liste)
        reglagesRedaction.identites = JSON.stringify(miroirsSignatures(table, liste))
    }

    /// Pose la bibliothèque et les identités modifiées ensemble (« Nom et
    /// signature… ») : `identites`, adresse → {nom, sigNouveaux, sigReponses}.
    function poserSignatures(liste, identites) {
        var table = lireJson(reglagesRedaction.identites, {})
        for (var a in identites)
            table[a] = identites[a]
        reglagesRedaction.signatures = JSON.stringify(liste)
        reglagesRedaction.identites = JSON.stringify(miroirsSignatures(table, liste))
    }

    /// Vrai si l'adresse a son propre nom et sa propre signature.
    function aUneIdentite(adresse) {
        var table = {}
        try { table = JSON.parse(reglagesRedaction.identites) } catch (e) { table = {} }
        return table[adresse] !== undefined
    }

    /// Identité d'une adresse du champ « De » : la sienne si elle en a une,
    /// sinon celle de son compte — une boîte partagée signe d'abord comme la
    /// personne qui écrit.
    function identiteExpediteur(e) {
        if (!e)
            return identite("")
        return identite(aUneIdentite(e.adresse) ? e.adresse : e.compteAdresse)
    }

    /// Autres adresses d'envoi du compte d'adresse `adresse`.
    function adressesEnvoi(adresse) {
        var table = {}
        try { table = JSON.parse(reglagesRedaction.adressesEnvoi) } catch (e) { table = {} }
        return Array.isArray(table[adresse]) ? table[adresse] : []
    }

    function poserAdressesEnvoi(adresse, liste) {
        var table = {}
        try { table = JSON.parse(reglagesRedaction.adressesEnvoi) } catch (e) { table = {} }
        if (liste.length > 0)
            table[adresse] = liste
        else
            delete table[adresse]
        reglagesRedaction.adressesEnvoi = JSON.stringify(table)
    }

    /// Adresses saisies dans « Modifier le compte… », séparées par « ; », « , »
    /// ou des blancs : sans doublon ni l'adresse du compte, et les invalides à
    /// part.
    function lireAdressesEnvoi(texte, adresseCompte) {
        var adresses = [], invalides = []
        var vues = {}
        vues[adresseCompte.toLowerCase()] = true
        var morceaux = texte.split(/[;,\s]+/)
        for (var i = 0; i < morceaux.length; ++i) {
            var a = morceaux[i].trim()
            if (a.length === 0)
                continue
            if (!/^[^@\s<>"]+@[^@\s<>"]+\.[^@\s<>".]+$/.test(a)) {
                invalides.push(a)
                continue
            }
            if (vues[a.toLowerCase()])
                continue
            vues[a.toLowerCase()] = true
            adresses.push(a)
        }
        return { adresses: adresses, invalides: invalides }
    }

    function adresseDuCompte(compte) {
        for (var i = 0; i < comptesConnus.length; ++i)
            if (comptesConnus[i].compte === compte)
                return comptesConnus[i].adresse
        return ""
    }

    function compteConnu(compte) {
        for (var i = 0; i < comptesConnus.length; ++i)
            if (comptesConnus[i].compte === compte)
                return comptesConnus[i]
        return null
    }

    /// Boîtes partagées du compte `c` (élément de `comptesConnus`) proposées
    /// d'office dans « De » (0.6.8). Une boîte qui est aussi un compte du
    /// profil a déjà sa ligne : elle n'est pas reprise.
    function partageesProposees(c) {
        var exclues = {}
        for (var i = 0; i < comptesConnus.length; ++i)
            exclues[comptesConnus[i].adresse.toLowerCase()] = true
        var liste = []
        var partagees = c.partagees || []
        for (var k = 0; k < partagees.length; ++k) {
            if (exclues[partagees[k].toLowerCase()])
                continue
            exclues[partagees[k].toLowerCase()] = true
            liste.push(partagees[k])
        }
        return liste
    }

    /// Autres adresses d'envoi du compte `c` : ses boîtes partagées, puis les
    /// adresses saisies dans « Modifier le compte… ».
    function autresAdressesDe(c) {
        var liste = partageesProposees(c)
        var vues = {}
        vues[c.adresse.toLowerCase()] = true
        for (var i = 0; i < liste.length; ++i)
            vues[liste[i].toLowerCase()] = true
        var saisies = adressesEnvoi(c.adresse)
        for (var k = 0; k < saisies.length; ++k) {
            if (vues[saisies[k].toLowerCase()])
                continue
            vues[saisies[k].toLowerCase()] = true
            liste.push(saisies[k])
        }
        return liste
    }

    function autresAdresses(compte) {
        var c = compteConnu(compte)
        return c ? autresAdressesDe(c) : []
    }

    /// Ouvre une rédaction : une fenêtre à part sur le bureau, comme Outlook ;
    /// en vue compacte (téléphone), un volet qui couvre la fenêtre principale.
    function ouvrirRedaction(compte) {
        compteurRedactions += 1
        var jeton = "r" + compteurRedactions
        var conteneur = compact ? composantVoletRedaction.createObject(fenetre)
                                : composantFenetreRedaction.createObject(fenetre)
        if (compact)
            conteneur.open()
        var r = conteneur.redaction
        r.jeton = jeton
        r.idGarde = Date.now().toString(36) + "-" + Math.floor(Math.random() * 1e9).toString(36)
        redactionActive = jeton
        r.choisirCompte(compte)
        var table = redactions
        table[jeton] = r
        redactions = table
        return r
    }

    /// Rédactions qu'une session précédente n'a pas menées à leur terme
    /// (MMail fermé avant l'envoi ou l'enregistrement) : proposées à la reprise.
    function proposerReprise() {
        var liste = []
        try { liste = JSON.parse(boite.redactionsGardees()) } catch (e) { liste = [] }
        // Pas partis faute de réseau (0.6.34) : ils reprennent leur place dans
        // la boîte d'envoi, sans rien demander ; on sait qu'ils ne sont pas
        // partis.
        var autres = []
        for (var i = 0; i < liste.length; ++i) {
            if (liste[i].enAttente === true && !liste[i].enEnvoi)
                remettreEnAttente(liste[i])
            else
                autres.push(liste[i])
        }
        if (autres.length === 0)
            return
        redactionsRetrouvees = autres
        dlgReprise.open()
    }

    /// Fichiers modifiés ou enregistrés dans le dossier de travail des pièces
    /// jointes, que le démarrage n'a pas effacés (0.7.10) : MMail demande où
    /// les enregistrer, après la reprise des rédactions si elle est proposée.
    function proposerPiecesModifiees() {
        if (Qt.platform.os === "android" || dlgPiecesModifiees.relire() === 0)
            return
        if (dlgReprise.visible) {
            var suite = function() {
                dlgReprise.closed.disconnect(suite)
                dlgPiecesModifiees.open()
            }
            dlgReprise.closed.connect(suite)
            return
        }
        dlgPiecesModifiees.open()
    }

    /// Un message gardé en attente du réseau par la session précédente : sa
    /// rédaction, cachée, rejoint la boîte d'envoi (0.6.34).
    function remettreEnAttente(g) {
        var r = ouvrirRedaction(g.compte || (comptesConnus.length > 0 ? comptesConnus[0].compte : 0))
        r.idGarde = g.id
        var p = g.contenu || {}
        p.mode = "brouillon"
        r.remplir(p)
        r.modifie = true
        r.enAttente = true
        r.conteneur.cacherRedaction()
        majEnvois()
        r.signaler(qsTr("En attente du réseau depuis le %1.").arg(dateLongue(g.modifie * 1000)), false)
    }

    function rouvrirRedactions() {
        var liste = redactionsRetrouvees
        redactionsRetrouvees = []
        for (var k = 0; k < liste.length; ++k) {
            var g = liste[k]
            var r = ouvrirRedaction(g.compte || (comptesConnus.length > 0 ? comptesConnus[0].compte : 0))
            r.idGarde = g.id
            var p = g.contenu || {}
            p.mode = "brouillon"
            r.remplir(p)
            // Rien de ce qui est repris n'est encore sur le serveur.
            r.modifie = true
            var manquantes = (p.pieces || []).length - r.pieces.length
            if (manquantes > 0)
                r.signaler(qsTr("Rédaction reprise ; %1 introuvable sur le poste.")
                           .arg(accord(manquantes, qsTr("pièce jointe"), qsTr("pièces jointes"))), true)
            else
                r.signaler(qsTr("Rédaction reprise, telle qu'au %1.").arg(dateLongue(g.modifie * 1000)), false)
        }
    }

    function oublierRedaction(jeton) {
        if (jeton && redactions[jeton]) {
            var table = redactions
            delete table[jeton]
            redactions = table
        }
        majEnvois()
    }

    /// Recompte les rédactions envoyées dont l'issue n'est pas venue
    /// (0.6.22) ; la dernière partie, MMail se ferme si on l'a demandé.
    function majEnvois() {
        var n = 0
        var attente = 0
        for (var jeton in redactions) {
            if (redactions[jeton] && redactions[jeton].enEnvoi)
                n += 1
            if (redactions[jeton] && redactions[jeton].enAttente)
                attente += 1
        }
        envoisEnCours = n
        envoisEnAttente = attente
        if (n === 0 && fermetureApresEnvoi)
            Qt.callLater(Qt.quit)
    }

    /// Nouvel essai des messages en attente du réseau (0.6.34) : ceux du
    /// compte `compte`, qui vient de se connecter, ou tous (0).
    function renvoyerEnAttente(compte) {
        for (var jeton in redactions) {
            var r = redactions[jeton]
            var c = r && r.enAttente ? r.compteChoisi() : null
            if (c && (compte === 0 || c.compte === compte))
                r.renvoyer()
        }
    }

    /// Clic sur « en attente du réseau » dans la barre d'état : les messages
    /// reviennent, et ne repartent plus seuls.
    function montrerEnAttente() {
        for (var jeton in redactions)
            if (redactions[jeton] && redactions[jeton].enAttente)
                redactions[jeton].sortirDeLAttente()
    }

    // Toutes les minutes tant qu'un message attend le réseau ; la reconnexion
    // d'un compte relance aussi les siens (cf. ReactionsNoyau, onConnecte).
    Timer {
        id: minuterieEnAttente
        interval: 60 * 1000
        repeat: true
        running: fenetre.envoisEnAttente > 0
        onTriggered: fenetre.renvoyerEnAttente(0)
    }

    /// `mode` : « nouveau », « repondre », « repondre_tous », « transferer »
    /// ou « brouillon » (reprise d'un brouillon du dossier ouvert).
    function rediger(mode) {
        var compte = boite.compteCourant > 0 ? boite.compteCourant
                   : (comptesConnus.length > 0 ? comptesConnus[0].compte : 0)
        if (mode === "nouveau") {
            ouvrirRedaction(compte).pret()
            return
        }
        var uids = uidsChoisis()
        var uid = uids.length === 1 ? uids[0] : uidCourant
        if (!uid) {
            messageEtat.texte = qsTr("Choisissez d'abord un message.")
            return
        }
        var r = ouvrirRedaction(compte)
        r.attendre(mode === "brouillon" ? qsTr("Reprise du brouillon…") : qsTr("Préparation…"))
        if (!boite.preparer(uid, mode, r.jeton, JSON.stringify(autresAdresses(compte))))
            r.echouer(boite.erreur.length > 0 ? boite.erreur : qsTr("Préparation impossible."))
        else if (mode !== "brouillon")
            // Répondre, répondre à tous ou transférer, c'est avoir lu le
            // message : il passe « lu », quel que soit le réglage du volet de
            // lecture (demande d'un utilisateur, 23/11) — boutons, menus,
            // raccourcis et double-clic. Le message est celui que le noyau
            // prépare : uid du dossier qu'il a ouvert, y compris quand la
            // liste mêle plusieurs comptes ou dossiers.
            marquerLigneLue(rangDuMessage({ compte: boite.compteCourant, chemin: boite.dossierCourant, uid: uid }))
    }

    function uidsChoisis() {
        return Object.keys(selection).map(function(u) { return parseInt(u) })
    }

    function afficherMessage(uid, rang) {
        uidCourant = uid
        sourceVisible = false
        pieces = []
        enteteCourant = ({})
        var i = rang !== undefined && rang >= 0 && rang < modeleMessages.count
                && modeleMessages.get(rang).uid === uid ? rang : indexDe(uid)
        indexCourant = i
        if (i >= 0) {
            var ligne = modeleMessages.get(i)
            colonneLecture.sujetAffiche.text = ligne.sujet
            importanceCourante = ligne.importance
            colonneLecture.auteurAffiche.text = ligne.expediteur
                    + (ligne.adresse.length > 0 && ligne.adresse !== ligne.expediteur
                       ? " <" + ligne.adresse + ">" : "")
                    + "  ·  " + dateLongue(ligne.date)
            adresseAffichee = ligne.adresse
        }
        confirmationDemandee = ""
        majCategoriesAffichees()
        afficherTexte(qsTr("Chargement…"))
        // Le contenu après un court délai : en parcourant la liste au clavier,
        // seul le message où l'on s'arrête est chargé (et marqué lu).
        minuterieCorps.restart()
        if (compact)
            vue = 2
    }

    Timer {
        id: minuterieCorps
        interval: 60
        onTriggered: if (fenetre.uidCourant > 0) boite.demanderCorps(fenetre.uidCourant)
    }
    // Marquage « lu » différé (cf. Boite.delaiLu) : le noyau ne marque que si
    // le message est encore celui qu'il attend.
    Timer {
        id: minuterieLu
        property int uid: 0
        onTriggered: boite.marquerLuDiffere(uid)
    }

    /// Rang dans la liste d'un message du dossier ouvert, le message affiché
    /// d'abord.
    function rangDe(uid) {
        if (indexCourant >= 0 && indexCourant < modeleMessages.count
                && modeleMessages.get(indexCourant).uid === uid)
            return indexCourant
        return indexDe(uid)
    }

    function sujetCourant() {
        return colonneLecture.sujetAffiche.text
    }

    /// Texte simple dans le volet du message : attente, absence, erreur.
    function afficherTexte(texte) {
        corpsHtml = false
        htmlAffiche = ""
        imagesBloquees = 0
        lienSurvole = ""
        colonneLecture.vueCorps.text = texte
    }

    /// Le HTML du message, tailles de police mises à l'échelle du zoom de la
    /// colonne : celles que l'expéditeur a écrites ne suivraient pas, sinon,
    /// la taille du texte.
    function htmlAuZoom(html) {
        var z = reglages.zoomMessage
        if (Math.abs(z - 1) < 0.01)
            return html
        return html.replace(/((?:font-size|line-height)\s*:\s*)([0-9]*\.?[0-9]+)(pt|px)/gi,
                            function(tout, avant, valeur, unite) {
                                return avant + (Math.round(parseFloat(valeur) * z * 10) / 10) + unite
                            })
    }

    /// Réapplique le zoom à un message HTML affiché, sans perdre la position.
    function reposerHtml() {
        if (!corpsHtml || sourceVisible)
            return
        var position = colonneLecture.cadreCorps.ScrollBar.vertical.position
        colonneLecture.vueCorps.text = htmlAuZoom(htmlAffiche)
        bornerImages()
        colonneLecture.cadreCorps.ScrollBar.vertical.position = position
    }

    /// Les images du message HTML affiché, bornées à la largeur de la colonne.
    function bornerImages() {
        if (corpsHtml && !sourceVisible)
            colonneLecture.mefLecture.bornerImages(Math.floor(colonneLecture.vueCorps.width - colonneLecture.vueCorps.leftPadding - colonneLecture.vueCorps.rightPadding) - 2)
    }
    // Un cran de molette remettait en page tout le message : les crans
    // rapprochés n'en font qu'une.
    onTailleMessageChanged: minuterieZoomMessage.restart()
    Timer {
        id: minuterieZoomMessage
        interval: 150
        onTriggered: fenetre.reposerHtml()
    }

    /// Lien survolé, tel que la barre d'état le montre (0.6.32) : le numéro
    /// à appeler, l'adresse cherchée sur la carte, sinon le lien lui-même.
    function libelleLien(lien) {
        lien = lienNettoye(lien)
        if (lien.toLowerCase().indexOf("tel:") === 0)
            return qsTr("Appeler le %1").arg(lien.substring(4))
        var carte = "https://www.openstreetmap.org/search?query="
        if (lien.indexOf(carte) === 0) {
            try {
                return qsTr("Voir sur la carte : %1").arg(decodeURIComponent(lien.substring(carte.length)))
            } catch (e) {
            }
        }
        return lien
    }

    /// Un lien tel qu'un navigateur le lit (0.6.33) : sans les tabulations ni
    /// les sauts de ligne qu'il contient, sans les espaces et caractères de
    /// contrôle qui l'entourent (norme URL du WHATWG, « remove all ASCII tab
    /// or newline »). Des expéditeurs coupent leurs longs liens en plusieurs
    /// lignes dans le HTML, jeton d'accès compris ; Qt garde ces sauts de
    /// ligne, et le navigateur recevait « %0A » au milieu du jeton : page vide.
    function lienNettoye(lien) {
        return String(lien).replace(/[\t\n\r]/g, "").replace(/^[\u0000-\u0020]+|[\u0000-\u0020]+$/g, "")
    }

    /// Un lien du message : une adresse de courriel ouvre une rédaction dans
    /// MMail, une adresse web part au navigateur, un numéro de téléphone au
    /// logiciel d'appel du poste (`tel:`), une adresse postale à la carte.
    function ouvrirLien(lien) {
        lien = lienNettoye(lien)
        if (lien.toLowerCase().indexOf("mailto:") !== 0) {
            Qt.openUrlExternally(lien)
            return
        }
        var reste = lien.substring(7)
        var q = reste.indexOf("?")
        var adresse = q >= 0 ? reste.substring(0, q) : reste
        var objet = ""
        try {
            adresse = decodeURIComponent(adresse)
            var m = q >= 0 ? /(?:^|&)subject=([^&]*)/i.exec(reste.substring(q + 1)) : null
            if (m)
                objet = decodeURIComponent(m[1].replace(/\+/g, " "))
        } catch (e) {
        }
        var compte = boite.compteCourant > 0 ? boite.compteCourant
                   : (comptesConnus.length > 0 ? comptesConnus[0].compte : 0)
        ouvrirRedaction(compte).remplir({ a: adresse, objet: objet, mode: "nouveau" })
    }

    /// Message préparé par un autre logiciel, qui a choisi MMail comme
    /// messagerie (MAPI : « Envoyer vers › Destinataire », l'export d'un état
    /// « par courriel »…), reçu en JSON (cf. mapi/mmail_mapi.c et
    /// cpp/main.cpp) : une rédaction remplie, au premier plan, depuis le compte
    /// ouvert. La personne la relit, complète le destinataire et envoie.
    function redigerExterne(json) {
        var m
        try { m = JSON.parse(json) } catch (e) { return false }
        var compte = boite.compteCourant > 0 ? boite.compteCourant
                   : (comptesConnus.length > 0 ? comptesConnus[0].compte : 0)
        var r = ouvrirRedaction(compte)
        r.remplir({ mode: "nouveau", a: (m.a || []).join(", "), cc: (m.cc || []).join(", "),
                    cci: (m.cci || []).join(", "), objet: m.objet || "", pieces: m.pieces || [] })
        r.placerTexte(m.texte || "")
        if (r.conteneur && r.conteneur.montrerRedaction)
            r.conteneur.montrerRedaction()
        return true
    }

    /// « Envoyer une suggestion… » (menu « ? ») : une rédaction depuis le
    /// compte ouvert, l'objet portant la version et le système. Sans compte,
    /// la messagerie du poste prend le relais.
    function envoyerSuggestion() {
        var systemes = { windows: "Windows", linux: "Linux", android: "Android" }
        var objet = qsTr("Suggestion pour MMail %1 (%2)").arg(Qt.application.version)
                                                          .arg(systemes[Qt.platform.os] || Qt.platform.os)
        var compte = boite.compteCourant > 0 ? boite.compteCourant
                   : (comptesConnus.length > 0 ? comptesConnus[0].compte : 0)
        if (compte === 0) {
            Qt.openUrlExternally("mailto:" + adresseSuggestions + "?subject=" + encodeURIComponent(objet))
            return null
        }
        var r = ouvrirRedaction(compte)
        r.remplir({ a: adresseSuggestions, objet: objet, mode: "nouveau" })
        return r
    }

    /// « Visio » d'un compte sans service (0.7.0) : une rédaction depuis ce
    /// compte, adressée à MMEDIA, que la personne relit et envoie elle-même.
    function demanderVisio(adresse) {
        var c = listeComptes().find(function(x) { return x.adresse === adresse })
        var compte = c ? c.id : (boite.compteCourant > 0 ? boite.compteCourant : 0)
        if (compte === 0) {
            Qt.openUrlExternally("mailto:" + adresseDemandeVisio + "?subject="
                                 + encodeURIComponent(qsTr("Demande de messagerie MMEDIA avec visio")))
            return null
        }
        var r = ouvrirRedaction(compte)
        r.remplir({ a: adresseDemandeVisio, objet: qsTr("Demande de messagerie MMEDIA avec visio"), mode: "nouveau" })
        // Le texte avant la signature.
        r.mefCorps.inserer(0, qsTr("Bonjour,") + "\n\n"
                              + qsTr("Je souhaite que ma messagerie %1 soit hébergée par MMEDIA, pour organiser mes réunions en visio depuis MMail.").arg(adresse)
                              + "\n\n" + qsTr("Merci de me recontacter."))
        return r
    }

    /// Signale la sélection comme indésirable — ou, depuis le dossier des
    /// indésirables, comme légitime. Le filtre du serveur l'apprend au
    /// déplacement (Mailcow : Rspamd, par IMAPSieve).
    function signalerIndesirable() {
        var uids = uidsChoisis()
        if (uids.length === 0)
            return
        // Vue tactile (10/11) : comme le glisser d'une ligne, le message quitte
        // la liste et l'action attend 5 s derrière le bandeau « Annuler » — un
        // appui malheureux se rattrape. Quatre messages légitimes étaient partis
        // un à un aux indésirables sous Android ; l'apprentissage du filtre du
        // serveur suit le déplacement, il ne se défait pas d'un geste.
        if (tactile && uids.length === 1) {
            var rang = indexDe(uids[0])
            if (rang >= 0) {
                glisserLigne(rang, "indesirable")
                selection = ({})
                if (compact)
                    vue = 1
                return
            }
        }
        var retour = roleCourant === "Junk"
        if (!boite.signalerIndesirable(uids.join(",")))
            return
        retirerDeLaListe(uids)
        var n = accord(uids.length, qsTr("message"), qsTr("messages"))
        messageEtat.texte = retour
                ? (uids.length > 1 ? qsTr("%1 remis en boîte de réception : le filtre du serveur apprend qu'ils sont légitimes.")
                                   : qsTr("%1 remis en boîte de réception : le filtre du serveur apprend qu'il est légitime.")).arg(n)
                : (uids.length > 1 ? qsTr("%1 classés indésirables : le filtre du serveur l'apprend.")
                                   : qsTr("%1 classé indésirable : le filtre du serveur l'apprend.")).arg(n)
    }

    /// Compte qui suit `compte` dans l'arborescence, ou 0 s'il est le dernier.
    function compteSuivant(compte) {
        var vu = false
        for (var i = 0; i < modeleArborescence.count; ++i) {
            var l = modeleArborescence.get(i)
            if (l.genre !== "compte")
                continue
            if (vu)
                return l.compte
            vu = l.compte === compte
        }
        return 0
    }

    function basculerSource() {
        if (uidCourant <= 0) {
            var uids = uidsChoisis()
            if (uids.length !== 1)
                return
            uidCourant = uids[0]
        }
        sourceVisible = !sourceVisible
        afficherTexte(qsTr("Chargement…"))
        if (sourceVisible)
            boite.demanderSource(uidCourant)
        else
            boite.demanderCorps(uidCourant)
    }

    function marquerSelection(lu) {
        var uids = uidsChoisis()
        if (uids.length > 0 && boite.marquerLu(uids.join(","), lu))
            rafraichirListe()
    }

    function ouvrirDeplacer() {
        if (uidsChoisis().length === 0)
            return
        dlgDeplacer.cibles = JSON.parse(boite.dossiersCibles())
        dlgDeplacer.zoom = zoomDe(colonneActive)
        dlgDeplacer.open()
    }

    /// Déplace la sélection vers un dossier de n'importe quel compte.
    function deplacerVers(compte, chemin) {
        var uids = uidsChoisis()
        if (uids.length === 0)
            return
        if (!boite.deplacer(uids.join(","), compte, chemin))
            return
        retirerDeLaListe(uids)
        messageEtat.texte = qsTr("Déplacement de %1…").arg(accord(uids.length, qsTr("message"), qsTr("messages")))
    }

    function effacerSelection() {
        var uids = uidsChoisis()
        if (uids.length === 0)
            return
        dlgEffacer.ouvrir(boite.compteCourant, boite.dossierCourant, uids, function() { retirerDeLaListe(uids) })
    }

    function supprimerSelection() {
        var uids = uidsChoisis()
        if (uids.length === 0)
            return
        // Corbeille, indésirables (0.6.24) : plus de corbeille où aller, les
        // messages s'effacent pour de bon, après confirmation.
        if (boite.effacable(boite.compteCourant, boite.dossierCourant)) {
            dlgEffacer.ouvrir(boite.compteCourant, boite.dossierCourant, uids, function() { retirerDeLaListe(uids) })
            return
        }
        if (boite.supprimer(uids.join(",")))
            retirerDeLaListe(uids)
    }

    /// Ctrl+Z (ou le menu d'un message) : la dernière suppression ou le
    /// dernier déplacement est défait, les messages reviennent dans leur
    /// dossier ; un nouveau Ctrl+Z défait le précédent. Un effacement définitif
    /// (corbeille, indésirables) ne se défait pas : il est confirmé avant.
    function annuler() {
        if (boite.annulation.length === 0)
            return false
        // Un dossier mis à la corbeille (0.8.5) revient avec ses sous-dossiers.
        var dossier = boite.annulation === qsTr("Annuler la suppression du dossier")
        if (!boite.annuler()) {
            messageEtat.erreur = boite.erreur
            return false
        }
        messageEtat.texte = dossier ? qsTr("Annulation : le dossier revient à sa place…")
                                    : qsTr("Annulation : les messages reviennent dans leur dossier…")
        return true
    }

    /// Clé d'un message en cours de déplacement : un UID ne désigne un message
    /// que dans son dossier, et le même numéro existe ailleurs.
    function cleDeplacement(uid) {
        return boite.compteCourant + "|" + boite.dossierCourant + "|" + uid
    }

    // Ligne retirée de la liste : en cours de déplacement, ou glissée et en
    // attente derrière le bandeau « Annuler ».
    function masquee(cle) {
        return enDeplacement[cle] === true || enAttente[cle] === true
    }

    // Glisser d'une ligne (vue tactile) : la ligne quitte la liste d'emblée,
    // l'action attend 5 s derrière le bandeau « Annuler », puis part comme
    // celle de la corbeille de la ligne. Une seule action attend : la suivante
    // envoie la précédente.
    property var glissement: null
    property var enAttente: ({})
    function glisserLigne(index, genre) {
        if (index < 0 || index >= modeleMessages.count)
            return
        validerGlissement()
        var r = modeleMessages.get(index)
        var compte = listeMulti ? r.compte : boite.compteCourant
        var chemin = listeMulti ? r.chemin : boite.dossierCourant
        var role = listeMulti ? (r.role || "") : roleCourant
        var cle = compte + "|" + chemin + "|" + r.uid
        // Corbeille, indésirables (0.6.24) : un effacement ne se rattrape pas,
        // le bandeau « Annuler » ne suffit pas — confirmation d'abord.
        if (genre === "corbeille" && boite.effacable(compte, chemin)) {
            var uid = r.uid
            dlgEffacer.ouvrir(compte, chemin, [uid], function() { retirerLigne(cle, uid, "") },
                              function() { rafraichirListe(true) })
            return
        }
        glissement = { cle: cle, compte: compte, chemin: chemin, uid: r.uid, genre: genre }
        var attente = {}
        for (var k in enAttente)
            attente[k] = true
        attente[cle] = true
        enAttente = attente
        modeleMessages.remove(index)
        if (!listeMulti && uidCourant === r.uid) {
            uidCourant = 0
            colonneLecture.sujetAffiche.text = ""
            colonneLecture.auteurAffiche.text = ""
            adresseAffichee = ""
            afficherTexte(qsTr("Aucun message sélectionné."))
        }
        bandeauGlissement.texte = genre === "corbeille" ? qsTr("Message mis à la corbeille.")
                                 : role === "Junk" ? qsTr("Message remis en boîte de réception.")
                                 : qsTr("Message classé indésirable.")
        bandeauGlissement.open()
        minuterieGlissement.restart()
    }
    function retirerDeLAttente(cle) {
        var attente = {}
        for (var k in enAttente) {
            if (k !== cle)
                attente[k] = true
        }
        enAttente = attente
    }
    function validerGlissement() {
        if (!glissement)
            return
        minuterieGlissement.stop()
        bandeauGlissement.close()
        var g = glissement
        glissement = null
        var ok = g.genre === "corbeille" ? boite.supprimerDans(g.compte, g.chemin, String(g.uid))
                                         : boite.signalerIndesirableDans(g.compte, g.chemin, String(g.uid))
        retirerDeLAttente(g.cle)
        if (ok) {
            var retires = {}
            for (var u in enDeplacement)
                retires[u] = true
            retires[g.cle] = true
            enDeplacement = retires
            deplacementsEnVol += 1
        } else {
            messageEtat.erreur = boite.erreur
            rafraichirListe(true)
        }
    }
    function annulerGlissement() {
        if (!glissement)
            return
        minuterieGlissement.stop()
        bandeauGlissement.close()
        var g = glissement
        glissement = null
        retirerDeLAttente(g.cle)
        rafraichirListe(true)
    }
    Timer {
        id: minuterieGlissement
        interval: 5000
        onTriggered: fenetre.validerGlissement()
    }

    // Reconnexion automatique : une session perdue (réseau coupé, poste sorti
    // de veille, serveur qui ferme) restait perdue jusqu'à un geste de
    // l'utilisateur, et le courrier n'arrivait plus qu'au redémarrage de
    // MMail (30/10/2026). Une minute après, les comptes sans session se
    // rouvrent ; un nouvel échec reprogramme l'essai.
    Timer {
        id: minuterieReconnexion
        interval: 60 * 1000
        onTriggered: boite.reconnecter()
    }

    function prevoirReconnexion() {
        if (!minuterieReconnexion.running)
            minuterieReconnexion.start()
    }

    function retirerDeLaListe(uids) {
        var retires = {}
        for (var u in enDeplacement)
            retires[u] = true
        for (var i = 0; i < uids.length; ++i)
            retires[cleDeplacement(uids[i])] = true
        enDeplacement = retires
        deplacementsEnVol += 1
        var suivant = -1
        for (var k = modeleMessages.count - 1; k >= 0; --k) {
            if (retires[cleDeplacement(modeleMessages.get(k).uid)]) {
                modeleMessages.remove(k)
                suivant = k
            }
        }
        selection = ({})
        uidCourant = 0
        colonneLecture.sujetAffiche.text = ""
        colonneLecture.auteurAffiche.text = ""
        adresseAffichee = ""
        afficherTexte(qsTr("Aucun message sélectionné."))
        // Comme Outlook : le message suivant prend la place.
        if (suivant >= 0 && modeleMessages.count > 0 && !compact)
            choisir(Math.min(suivant, modeleMessages.count - 1), 0)
        else if (compact)
            vue = 1
    }

    function choisirApparence(nom) {
        apparence = nom
        messageEtat.texte = qsTr("Apparence : %1.").arg(jeuxApparence[nom].libelle)
    }

    // ---- personnalisation importée (0.8.6, Android)

    Personnalisation { id: personnalisationProfil }
    FileDialog {
        id: choixPersonnalisation
        title: qsTr("Importer une personnalisation")
        fileMode: FileDialog.OpenFiles
        // Sous Android, un filtre se traduit en types MIME, et un fichier
        // .json y passe souvent pour un fichier quelconque : aucun filtre.
        nameFilters: Qt.platform.os === "android" ? []
                     : [qsTr("Personnalisation (personnalisation.json logo.png logo.svg)"), qsTr("Tous les fichiers (*)")]
        onAccepted: {
            var adresses = []
            for (var i = 0; i < selectedFiles.length; ++i)
                adresses.push(selectedFiles[i].toString())
            fenetre.importerPersonnalisation(adresses)
        }
    }

    /// Range dans le profil la personnalisation choisie (`adresses` :
    /// personnalisation.json, et le logo s'il y en a un) et l'applique ;
    /// son apparence devient celle en vigueur. Rend vrai si elle a pris.
    function importerPersonnalisation(adresses) {
        var p = personnalisationProfil.importer(adresses, cheminProfil)
        if (p.erreur) {
            annoncer(qsTr("Personnalisation non importée : %1").arg(p.erreur), true)
            return false
        }
        personnalisation = p
        if (jeuxApparence["organisation"])
            apparence = "organisation"
        messageEtat.texte = qsTr("Personnalisation importée : %1.").arg(p.nom || p.logiciel || qsTr("organisation"))
        return true
    }

    /// Retire la personnalisation importée ; MMail reprend ses couleurs.
    function retirerPersonnalisation() {
        if (!personnalisationProfil.retirer(cheminProfil)) {
            annoncer(qsTr("La personnalisation n'a pas pu être retirée du profil."), true)
            return false
        }
        personnalisation = ({})
        if (apparence === "organisation")
            apparence = "mmedia"
        messageEtat.texte = qsTr("Personnalisation retirée.")
        return true
    }

    readonly property var nomsDisposition: ["barre", "etages"]
    readonly property var libellesDisposition: ({
        "barre": qsTr("Une barre"),
        "etages": qsTr("Deux étages")
    })
    function choisirDisposition(nom) {
        disposition = nom
        messageEtat.texte = qsTr("Disposition : %1.").arg(libellesDisposition[nom])
    }

    /// Écrit une pièce jointe du message affiché pour la joindre à une
    /// rédaction : `cible` est son jeton, ou « nouveau ».
    function joindrePiece(piece, cible) {
        if (!piece || uidCourant <= 0)
            return
        pieceCible = cible
        if (!boite.joindrePiece(uidCourant, piece.indice))
            messageEtat.erreur = boite.erreur
    }

    /// Une pièce jointe du message affiché vers une rédaction, sans
    /// l'enregistrer d'abord (0.6.45, demande d'un utilisateur) : copiée
    /// (Ctrl+V la joint, comme un fichier de l'explorateur) ou glissée sur la
    /// rédaction. Le noyau l'écrit comme pour « Joindre à… » ; son adresse
    /// `file:` part ensuite dans le presse-papier, ou dans le glisser (cf.
    /// ReactionsNoyau.onPieceAJoindre).
    function clePiece(piece) {
        return piece ? [boite.compteCourant, boite.dossierCourant, uidCourant, piece.indice].join("\u0001") : ""
    }
    function copierPiece(piece) {
        if (!piece || uidCourant <= 0)
            return
        var prete = piecesPretes[clePiece(piece)]
        if (prete) {
            deposerPiece(prete, piece.nom)
            return
        }
        preparerPiece(piece, "copier")
    }
    /// Au début d'un glisser : la pièce s'écrit pendant que la souris bouge ;
    /// le glisser part dès qu'elle est prête.
    function preparerGlisser(piece) {
        if (piece && uidCourant > 0 && !piecesPretes[clePiece(piece)])
            preparerPiece(piece, "glisser")
    }
    function preparerPiece(piece, usage) {
        pieceCible = usage
        piecePreparee = clePiece(piece)
        messageEtat.texte = qsTr("Préparation de %1…").arg(piece.nom)
        if (!boite.joindrePiece(uidCourant, piece.indice)) {
            pieceCible = ""
            messageEtat.erreur = boite.erreur
        }
    }
    /// Pièce prête : notée, et copiée si c'était demandé.
    function pieceDisponible(url) {
        var pretes = Object.assign({}, piecesPretes)
        pretes[piecePreparee] = url
        piecesPretes = pretes
        var nom = decodeURIComponent(url.toString().split("/").pop())
        if (pieceCible === "copier")
            deposerPiece(url, nom)
        else
            messageEtat.texte = qsTr("%1 prête : glissez-la sur le message en cours de rédaction.").arg(nom)
        pieceCible = ""
        piecePreparee = ""
    }
    function deposerPiece(url, nom) {
        if (pressePapier.deposerFichiers([url.toString()]))
            messageEtat.texte = qsTr("%1 copiée : collez-la (Ctrl+V) dans le message en cours de rédaction.").arg(nom)
        else
            messageEtat.erreur = qsTr("%1 n'a pas pu être copiée.").arg(nom)
    }

    /// Un courriel en pièce jointe (demande d'une utilisatrice, 10/11 : « joindre
    /// un mail en pièce jointe, quel qu'il soit ») : les messages choisis,
    /// entiers, joints en `.eml` (message/rfc822) nommés d'après leur objet,
    /// comme « Transférer en tant que pièce jointe » d'Outlook. `cible` : le
    /// jeton d'une rédaction ouverte, ou « nouveau ». La rédaction s'ouvre
    /// aussitôt ; les fichiers la rejoignent une fois écrits par le fil du
    /// compte (cf. ReactionsNoyau.onMessagesAJoindre). Rend la rédaction.
    function joindreMessages(cible) {
        var uids = uidsChoisis()
        if (uids.length === 0 && uidCourant > 0)
            uids = [uidCourant]
        if (uids.length === 0 || boite.compteCourant <= 0) {
            messageEtat.texte = qsTr("Choisissez d'abord un message.")
            return null
        }
        var r = redactionJoignable(cible)
        if (!r) {
            r = ouvrirRedaction(boite.compteCourant)
            r.pret()
        }
        var n = accord(uids.length, qsTr("message"), qsTr("messages"))
        if (boite.joindreMessages(boite.compteCourant, boite.dossierCourant, uids.join(","), r.jeton))
            r.signaler(qsTr("%1 à joindre : préparation…").arg(n), false)
        else
            r.signaler(boite.erreur.length > 0 ? boite.erreur : qsTr("Impossible de joindre %1.").arg(n), true)
        if (r.conteneur && r.conteneur.raise) {
            r.conteneur.raise()
            r.conteneur.requestActivate()
        }
        return r
    }

    /// Rédaction qui peut recevoir des messages joints : ouverte, ni partie ni
    /// en attente d'envoi.
    function redactionJoignable(jeton) {
        var r = redactions[jeton]
        return r && !r.enEnvoi && !r.enAttente ? r : null
    }

    /// Messages glissés depuis la liste et lâchés sur une fenêtre de
    /// rédaction : ils y sont joints. Le glisser de la liste reste dans la
    /// fenêtre principale — Qt ne l'y montre qu'à l'intérieur —, c'est donc le
    /// point du lâcher, à l'écran, qui désigne la rédaction. Il doit être hors
    /// de la fenêtre principale : saisir un message l'a mise au premier plan,
    /// une rédaction qu'elle recouvre n'est pas visible. Rien sous Wayland, qui
    /// ne dit pas où sont les fenêtres, ni en vue compacte, où la rédaction
    /// occupe la fenêtre. Rend vrai si les messages vont à une rédaction.
    function deposerSurRedaction(p) {
        if (compact || tactile || Qt.platform.pluginName === "wayland")
            return false
        function dans(f) {
            return p.x >= f.x && p.x < f.x + f.width && p.y >= f.y && p.y < f.y + f.height
        }
        if (dans(fenetre))
            return false
        var jetons = Object.keys(redactions)
        // La rédaction active d'abord, si plusieurs se recouvrent au point.
        jetons.sort(function(a, b) { return (b === redactionActive) - (a === redactionActive) })
        for (var i = 0; i < jetons.length; ++i) {
            var r = redactionJoignable(jetons[i])
            var f = r ? r.conteneur : null
            if (!f || f.visible !== true || f.visibility === Window.Minimized || !dans(f))
                continue
            joindreMessages(jetons[i])
            return true
        }
        return false
    }

    /// `programme` : « Ouvrir avec… » pour cette fois ; sinon le logiciel
    /// retenu pour l'extension, à défaut celui du système (cf. onPieceEcrite).
    function ouvrirPiece(piece, programme) {
        if (!piece || piece.risquee)
            return
        // Un type que Windows ne sait pas ouvrir : il demanderait lui-même
        // quel logiciel prendre, et ce choix échappait à MMail (constaté le
        // 14/10). MMail le fait donc choisir, « Toujours… » coché d'avance.
        if (!programme && !essai && Qt.platform.os === "windows"
                && logicielPour(piece.nom).length === 0 && !lanceur.associe(extensionDe(piece.nom))) {
            messageEtat.texte = qsTr("Aucun logiciel n'ouvre les fichiers « %1 » sur ce poste : choisissez-en un.")
                                .arg(piece.nom)
            dlgChoisirLogiciel.choisir(piece, true)
            return
        }
        ouvertureAvec = programme ? { extension: extensionDe(piece.nom), programme: programme } : null
        if (boite.ouvrirPiece(uidCourant, piece.indice))
            messageEtat.texte = qsTr("Préparation de %1…").arg(piece.nom)
    }

    function extensionDe(nom) {
        var i = nom.lastIndexOf(".")
        return i > 0 ? nom.substring(i + 1).toLowerCase() : ""
    }

    /// Étiquette d'une pièce jointe : l'extension, en couleur selon la famille
    /// (rouge PDF, bleu traitement de texte, vert tableur, violet image).
    function genrePiece(nom) {
        var ext = extensionDe(nom)
        var libelle = ext.length > 0 ? ext.toUpperCase().substring(0, 4) : "?"
        if (ext === "pdf")
            return { libelle: libelle, couleur: "#c42b1c" }
        if (["doc", "docx", "odt", "rtf", "txt"].indexOf(ext) >= 0)
            return { libelle: libelle, couleur: "#1a4480" }
        if (["xls", "xlsx", "xlsm", "ods", "csv"].indexOf(ext) >= 0)
            return { libelle: libelle, couleur: "#217346" }
        if (["ppt", "pptx", "odp"].indexOf(ext) >= 0)
            return { libelle: libelle, couleur: "#b7472a" }
        if (["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff"].indexOf(ext) >= 0)
            return { libelle: libelle, couleur: "#6b3fa0" }
        return { libelle: libelle, couleur: "#5f6368" }
    }

    function logicielsPieces() {
        try {
            var m = JSON.parse(reglagesPieces.logiciels)
            return m && typeof m === "object" && !Array.isArray(m) ? m : {}
        } catch (e) {
            return {}
        }
    }

    function logicielPour(nom) {
        var ext = extensionDe(nom)
        return ext.length > 0 ? (logicielsPieces()[ext] || "") : ""
    }

    /// Retient `programme` pour l'extension ; vide : la rend au système.
    function retenirLogiciel(extension, programme) {
        var m = logicielsPieces()
        if (programme.length > 0)
            m[extension] = programme
        else
            delete m[extension]
        reglagesPieces.logiciels = JSON.stringify(m)
    }

    /// Dossier proposé à l'enregistrement d'une pièce jointe.
    function dossierEnregistrement() {
        var dernier = reglagesPieces.dernierDossier
        return dernier.length > 0 && boite.dossierExiste(dernier) ? dernier : dossierTelechargements
    }

    function enregistrerPiece(piece) {
        if (!piece)
            return
        dlgEnregistrerPiece.piece = piece
        dlgEnregistrerPiece.uid = uidCourant
        // Le dernier dossier choisi, s'il existe encore ; sinon les
        // téléchargements de l'utilisateur.
        var dossier = dossierEnregistrement()
        dlgEnregistrerPiece.currentFolder = dossier
        dlgEnregistrerPiece.selectedFile = dossier + "/" + encodeURIComponent(piece.nom)
        dlgEnregistrerPiece.open()
    }

    // 1536 → « 1,5 Ko ».
    function tailleLisible(octets) {
        if (octets < 1024)
            return qsTr("%1 o").arg(octets)
        if (octets < 1024 * 1024)
            return qsTr("%1 Ko").arg((octets / 1024).toLocaleString(Qt.locale("fr_FR"), "f", 1))
        return qsTr("%1 Mo").arg((octets / 1024 / 1024).toLocaleString(Qt.locale("fr_FR"), "f", 1))
    }

    // « 2026-09-16T18:00:00+02:00 » → « 18:00 » aujourd'hui, « 16/09 18:00 »
    // cette année, « 16/09/2025 » avant. Les dates que le serveur n'a pas su
    // rendre en ISO sont affichées telles quelles.
    function dateCourte(date) {
        var d = new Date(date)
        if (isNaN(d.getTime()))
            return date
        function deux(n) { return (n < 10 ? "0" : "") + n }
        var maintenant = new Date()
        var heure = deux(d.getHours()) + ":" + deux(d.getMinutes())
        if (d.toDateString() === maintenant.toDateString())
            return heure
        var jour = deux(d.getDate()) + "/" + deux(d.getMonth() + 1)
        if (d.getFullYear() === maintenant.getFullYear())
            return jour + " " + heure
        return jour + "/" + d.getFullYear()
    }

    // Groupes de la liste par date de réception, comme Outlook (0.6.29,
    // demande du mainteneur du 30/10) : « Aujourd'hui », « Hier », « Avant-hier »,
    // le nom des autres jours de la semaine, qui commence le lundi, puis « La
    // semaine dernière », « Il y a deux semaines », « Il y a trois semaines »,
    // « Plus tôt ce mois-ci », « Le mois dernier » et « Plus ancien ». Une
    // date à venir (horloge de l'expéditeur) compte pour aujourd'hui.
    //
    // Les bornes, en secondes comme `h`, se calculent une fois par lot de
    // lignes : un dossier de 40 000 messages arrive par paquets de 500. Chaque
    // groupe est un intervalle, la liste triée par date les garde d'un seul
    // tenant ; un groupe dont la borne passe au-dessus d'une précédente
    // (« Plus tôt ce mois-ci » en début de mois) reste vide.
    readonly property var nomsJours: [qsTr("Dimanche"), qsTr("Lundi"), qsTr("Mardi"), qsTr("Mercredi"),
                                      qsTr("Jeudi"), qsTr("Vendredi"), qsTr("Samedi")]
    function bornesGroupes(maintenant) {
        var m = maintenant || new Date()
        // Minuit, n jours plus tôt, à l'heure locale (changements d'heure compris).
        var minuit = function(n) {
            return new Date(m.getFullYear(), m.getMonth(), m.getDate() - n).getTime() / 1000
        }
        var bornes = [[minuit(0), qsTr("Aujourd'hui")], [minuit(1), qsTr("Hier")],
                      [minuit(2), qsTr("Avant-hier")]]
        var depuisLundi = (m.getDay() + 6) % 7
        for (var n = 3; n <= depuisLundi; ++n)
            bornes.push([minuit(n), nomsJours[(m.getDay() - n + 7) % 7]])
        bornes.push([minuit(depuisLundi + 7), qsTr("La semaine dernière")],
                    [minuit(depuisLundi + 14), qsTr("Il y a deux semaines")],
                    [minuit(depuisLundi + 21), qsTr("Il y a trois semaines")],
                    [new Date(m.getFullYear(), m.getMonth(), 1).getTime() / 1000, qsTr("Plus tôt ce mois-ci")],
                    [new Date(m.getFullYear(), m.getMonth() - 1, 1).getTime() / 1000, qsTr("Le mois dernier")])
        return bornes
    }
    function groupeDate(h, bornes) {
        for (var i = 0; i < bornes.length; ++i)
            if (h >= bornes[i][0])
                return bornes[i][1]
        return qsTr("Plus ancien")
    }
    /// Pose le groupe de chaque ligne d'un lot, et rend le lot.
    function grouper(lignes) {
        var bornes = bornesGroupes()
        for (var i = 0; i < lignes.length; ++i)
            lignes[i].groupe = groupeDate(lignes[i].h, bornes)
        return lignes
    }
    // Groupes montrés : liste triée par date seulement — une liste rangée
    // par expéditeur, objet, taille ou dossier n'en a pas.
    readonly property bool groupesVisibles: reglages.groupesDates && triMessages.parDate
    // Passé minuit, « Aujourd'hui » devient « Hier » : le jour se relève chaque
    // minute — un minuteur calé sur minuit manquerait le réveil d'un poste
    // mis en veille la veille au soir.
    property string jourDesGroupes: new Date().toDateString()
    Timer {
        interval: 60000
        repeat: true
        running: true
        onTriggered: fenetre.suivreJour()
    }
    function suivreJour() {
        var jour = new Date().toDateString()
        if (jour === jourDesGroupes)
            return
        jourDesGroupes = jour
        var bornes = bornesGroupes()
        for (var i = 0; i < modeleMessages.count; ++i) {
            var l = modeleMessages.get(i)
            var g = groupeDate(l.h, bornes)
            if (l.groupe !== g)
                modeleMessages.setProperty(i, "groupe", g)
        }
        // Les groupes ont bougé : ceux qui sont repliés aussi.
        colonneListe.appliquerReplis(0)
    }

    // « mer. 16/09/2026 14:54 », indépendamment de la langue du système.
    function dateLongue(date) {
        var d = new Date(date)
        if (isNaN(d.getTime()))
            return date
        function deux(n) { return (n < 10 ? "0" : "") + n }
        var jours = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."]
        return jours[d.getDay()] + " " + deux(d.getDate()) + "/" + deux(d.getMonth() + 1) + "/"
                + d.getFullYear() + " " + deux(d.getHours()) + ":" + deux(d.getMinutes())
    }

    // Fermeture de l'application : chaque rédaction ouverte est gardée sur le
    // poste, dans son dernier état.
    Connections {
        target: Qt.application
        function onAboutToQuit() {
            for (var jeton in fenetre.redactions)
                fenetre.redactions[jeton].garder(fenetre.redactions[jeton].enEnvoi || fenetre.redactions[jeton].enAttente)
        }
    }

    onClosing: function(fermeture) {
        noterGeometrie(fenetre, "principale")
        // Retour pendant la connexion Microsoft intégrée : connexion abandonnée.
        if (chargeurConnexion.item && chargeurConnexion.item.opened) {
            fermeture.accepted = false
            chargeurConnexion.item.annuler()
            return
        }
        // Vue tactile : le retour arrière d'Android ferme le tiroir, ramène
        // du message à la liste, puis quitte — la liste est l'écran d'accueil.
        if (tactile) {
            validerGlissement()
            if (tiroir.opened) {
                fermeture.accepted = false
                tiroir.close()
            } else if (vue === 2) {
                fermeture.accepted = false
                vue = 1
            }
            return
        }
        // Sur téléphone, le retour arrière ramène de l'agenda au courrier, puis
        // remonte d'un volet avant de quitter.
        if (compact && module === "agenda") {
            fermeture.accepted = false
            module = "courrier"
        } else if (compact && vue > 0) {
            fermeture.accepted = false
            vue = vue - 1
        } else if (envoisEnCours > 0 && !fermetureApresEnvoi) {
            // Un message part encore (0.6.22) : MMail attend son issue pour
            // se fermer — un envoi coupé en plein vol laisse ignorer s'il est
            // parti. Fermer une seconde fois ferme tout de suite.
            fermeture.accepted = false
            fermetureApresEnvoi = true
            annoncer(qsTr("Un message part encore : MMail se fermera dès qu'il sera parti. Fermez de nouveau pour quitter tout de suite."), false)
        }
        // MMail se ferme : l'agenda à part aussi, et il rouvrira à part.
        if (fermeture.accepted && fenetreAgenda) {
            agendaAPartGarde = true
            fenetreAgenda.close()
        }
    }

    Component.onCompleted: {
        poserGeometrie(fenetre, "principale")
        geometriePosee = true
        if (identifiantsEssai.taille) {
            var taille = identifiantsEssai.taille.split("x")
            width = parseInt(taille[0])
            height = parseInt(taille[1])
        }
        // L'agenda relève, sous Android, de l'application du téléphone ; la
        // liste est l'écran d'accueil, le tiroir s'ouvre tant qu'aucun dossier
        // n'est choisi.
        if (tactile) {
            module = "courrier"
            vue = 1
            Qt.callLater(function() {
                if (boite.dossierCourant.length === 0 && !vueUnifiee)
                    tiroir.open()
            })
        }
        // Signatures d'avant la 0.6.18 rangées dans la bibliothèque.
        migrerSignatures()
        if (typeof modeControle !== "undefined" && modeControle)
            return
        if (!boite.ouvrirProfil(cheminProfil))
            return
        rafraichirArborescence()
        // L'agenda était dans sa propre fenêtre à la fermeture : il y revient.
        if (vueAgenda.reglagesAgenda.fenetreSeparee
                && !(typeof identifiantsEssai !== "undefined" && identifiantsEssai && identifiantsEssai.hote))
            Qt.callLater(ouvrirFenetreAgenda)
        Qt.callLater(proposerReprise)
        Qt.callLater(proposerPiecesModifiees)
        if (releve.disponible && !(typeof identifiantsEssai !== "undefined" && identifiantsEssai && identifiantsEssai.hote))
            releve.programmer(cheminProfil)
        // Session ouverte d'emblée quand l'environnement porte des identifiants
        // (cf. cpp/main.cpp) : sert aux captures et aux essais, jamais en usage
        // courant. Le coffre n'est alors pas touché.
        if (typeof identifiantsEssai !== "undefined" && identifiantsEssai
                && identifiantsEssai.hote) {
            essai = { afficherPremier: !identifiantsEssai.scenario
                                       || identifiantsEssai.scenario === "pieces"
                                       || identifiantsEssai.scenario === "ouvrir-avec"
                                       || identifiantsEssai.scenario === "images"
                                       || identifiantsEssai.scenario === "images-confiance"
                                       || identifiantsEssai.scenario === "invitation"
                                       || identifiantsEssai.scenario.indexOf("signature") === 0,
                      connecter2: null, scenario: identifiantsEssai.scenario || "",
                      etape: 0, sujet: "", examines: 0 }
            // Scénarios « garde », « reprise », « reprise-ouvrir » : une
            // rédaction gardée sur le poste par une session est proposée par la
            // suivante, se rouvre telle quelle, et disparaît à son issue.
            if (essai.scenario === "garde" || essai.scenario === "reprise-ouvrir") {
                var pause = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                pause.triggered.connect(essai.scenario === "garde" ? scenarios.etapeScenarioGarde : scenarios.etapeScenarioReprise)
                pause.start()
                return
            }
            // Scénario « barre-redaction » (retour du mainteneur du 03/11 sous
            // Android) : au banc, MMAIL_TACTILE=1 et MMAIL_TAILLE=392x800.
            if (essai.scenario === "barre-redaction") {
                var attente = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                attente.triggered.connect(scenarios.etapeScenarioBarreRedaction)
                attente.start()
                return
            }
            // Scénario « personnalisation » (0.8.6) : au banc,
            // MMAIL_PERSONNALISATION=<dossier>, MMAIL_DOSSIER « imposer » ou
            // « libre ».
            if (essai.scenario === "personnalisation") {
                var attentePerso = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                attentePerso.triggered.connect(scenarios.etapeScenarioPersonnalisation)
                attentePerso.start()
                return
            }
            // Scénario « connexions » (0.8.0) : les connexions automatiques
            // telles que l'installation et la base de registre les règlent,
            // relevées après la première recherche de version (quinze
            // secondes), sans connecter de compte. Cf. le contrôle Windows de
            // la CI « connexions automatiques décochées à l'installation ».
            if (essai.scenario === "connexions") {
                var attenteConnexions = Qt.createQmlObject('import QtQuick; Timer { interval: 25000 }', fenetre)
                attenteConnexions.triggered.connect(scenarios.etapeScenarioConnexions)
                attenteConnexions.start()
                return
            }
            if (essai.scenario === "reprise")
                return
            // Scénario « lien-saut » (0.6.33) : un lien coupé sur plusieurs
            // lignes dans le HTML part au navigateur d'un seul tenant.
            if (essai.scenario === "lien-saut") {
                var coupe = "https://essai.test/suivi?type=a&jeton=abcdef\nghijkl\r\nmnop\n"
                console.log("scenario: nettoyé |", lienNettoye(coupe), "| barre d'état |", libelleLien(coupe))
                ouvrirLien(coupe)
                var finLien = Qt.createQmlObject('import QtQuick; Timer { interval: 2000 }', fenetre)
                finLien.triggered.connect(Qt.quit)
                finLien.start()
                return
            }
            // Scénario « restauration » : un profil neuf, dont le compte
            // retrouve la sauvegarde du scénario « sauvegarde ».
            if (essai.scenario === "restauration")
                reglagesSauvegarde.aChercher = true
            // Scénario « recherche-etroite » : la ligne de recherche d'une
            // colonne étroite, puis large.
            if (essai.scenario === "recherche-etroite") {
                var attenteRecherche = Qt.createQmlObject('import QtQuick; Timer { interval: 2500 }', fenetre)
                attenteRecherche.triggered.connect(scenarios.etapeScenarioRechercheEtroite)
                attenteRecherche.start()
                return
            }
            if (essai.scenario === "garde-serveur") {
                var delai = Qt.createQmlObject('import QtQuick; Timer { interval: 6000 }', fenetre)
                delai.triggered.connect(scenarios.etapeScenarioGardeServeur)
                delai.start()
            }
            // Scénario « veille-fond » : le second compte n'est jamais ouvert ;
            // ses non-lus en boîte de réception sont relevés chaque demi-
            // seconde — un message qu'on y dépose doit paraître en quelques
            // secondes (IDLE), non à la veille de deux minutes.
            if (essai.scenario === "veille-fond") {
                var suivi = Qt.createQmlObject('import QtQuick; Timer { interval: 500; repeat: true }', fenetre)
                var dernier = -1
                suivi.triggered.connect(function() {
                    var c = comptesConnus.filter(function(x) { return x.adresse === identifiantsEssai.utilisateur2 })[0]
                    for (var i = 0; c && i < modeleArborescence.count; ++i) {
                        var l = modeleArborescence.get(i)
                        if (l.genre === "dossier" && l.compte === c.compte && l.chemin === "INBOX" && l.nonLus !== dernier) {
                            dernier = l.nonLus
                            console.log("scenario: non lus en réception du second compte :", l.nonLus, "à", new Date().toISOString())
                        }
                    }
                })
                suivi.start()
            }
            // Scénario « unifiee » : deux comptes ; la boîte de réception
            // unifiée les réunit, un message du second compte s'y choisit — le
            // noyau passe sur sa réception —, un dossier de l'arborescence en
            // fait sortir.
            // Scénario « unifiee-partagee » (0.6.25 ; banc PARTAGE=1, sans
            // second compte) : la boîte de réception de deux@, partagée avec
            // un@, entre dans « Toutes les BàL » — messages et compteur — ;
            // ses dossiers se disent en français, son favori à son adresse.
            // Scénario « editeur-tableau » (0.8.7) : couleurs, colonne et ligne
            // ajoutées dans un tableau cité.
            // Scénario « editeur-tableau-outils » (0.8.7, suite) : insérer un
            // tableau, Tab de case en case, supprimer ligne, colonne, tableau.
            if (essai.scenario === "editeur-tableau-outils") {
                var attenteOutils = Qt.createQmlObject('import QtQuick; Timer { interval: 2500 }', fenetre)
                attenteOutils.triggered.connect(scenarios.etapeScenarioEditeurTableauOutils)
                attenteOutils.start()
                return
            }
            if (essai.scenario === "editeur-paragraphe") {
                var attenteParagraphe = Qt.createQmlObject('import QtQuick; Timer { interval: 2500 }', fenetre)
                attenteParagraphe.triggered.connect(scenarios.etapeScenarioEditeurParagraphe)
                attenteParagraphe.start()
                return
            }
            if (essai.scenario === "editeur-tableau") {
                var attenteEditeur = Qt.createQmlObject('import QtQuick; Timer { interval: 2500 }', fenetre)
                attenteEditeur.triggered.connect(scenarios.etapeScenarioEditeurTableau)
                attenteEditeur.start()
                return
            }
            if (essai.scenario === "unifiee-partagee") {
                var attentePartagee = Qt.createQmlObject('import QtQuick; Timer { interval: 15000 }', fenetre)
                attentePartagee.triggered.connect(function() {
                    var partagee = null, noms = []
                    for (var i = 0; i < modeleArborescence.count; ++i) {
                        var l = modeleArborescence.get(i)
                        if (l.genre !== "dossier" || !l.proprietaire)
                            continue
                        noms.push(l.nom + " → " + libelleLigne(l))
                        // « Shared/deux@…/INBOX » (Mailcow), ou la boîte
                        // elle-même, sélectionnable (Dovecot du banc).
                        if (l.rolePartage === "Inbox"
                                || (l.selectionnable && l.nom.toLowerCase() === l.proprietaire.toLowerCase()))
                            partagee = { compte: l.compte, chemin: l.chemin, nonLus: l.nonLus }
                    }
                    console.log("scenario: dossiers partagés :", noms.join(" | "))
                    if (!partagee) {
                        console.log("scenario: ECHEC réception partagée absente")
                        Qt.quit()
                        return
                    }
                    console.log("scenario: réception partagée", partagee.chemin, "|", partagee.nonLus, "non lus")
                    boite.epinglerDossier(partagee.compte, partagee.chemin, true)
                    scenarios.plusTard(2000, function() {
                        for (var j = 0; j < modeleFavoris.count; ++j)
                            if (modeleFavoris.get(j).genre === "favori")
                                console.log("scenario: favori", libelleLigne(modeleFavoris.get(j)))
                        ouvrirBoitesUnifiees()
                        var dePartagee = 0, chemin = ""
                        for (var k = 0; k < modeleMessages.count; ++k) {
                            var r = modeleMessages.get(k)
                            if (r.chemin === partagee.chemin) {
                                dePartagee += 1
                                chemin = r.cheminAffiche
                            }
                        }
                        console.log("scenario: unifiée", modeleMessages.count, "messages dont", dePartagee,
                                    "de la boîte partagée («", chemin, "») | compteur", nonLusReceptions)
                        Qt.quit()
                    })
                })
                attentePartagee.start()
            }
            if (essai.scenario === "unifiee") {
                var attenteUnifiee = Qt.createQmlObject('import QtQuick; Timer { interval: 12000 }', fenetre)
                attenteUnifiee.triggered.connect(function() {
                    ouvrirBoitesUnifiees()
                    var comptes = {}, autre = -1
                    var c2 = comptesConnus.filter(function(x) { return x.adresse === identifiantsEssai.utilisateur2 })[0]
                    for (var i = 0; i < modeleMessages.count; ++i) {
                        var r = modeleMessages.get(i)
                        comptes[r.compte] = (comptes[r.compte] || 0) + 1
                        if (autre < 0 && c2 && r.compte === c2.compte)
                            autre = i
                    }
                    console.log("scenario: unifiée", modeleMessages.count, "messages | par compte", JSON.stringify(comptes),
                                "| barre", infoDossier)
                    console.log("scenario: pastille", nonLusReceptions, "| image",
                                identifiantsEssai.sortie.length > 0
                                && pastille.enregistrer(nonLusReceptions, lanceur.chemin(identifiantsEssai.sortie + "/pastille.png")))
                    if (autre >= 0) {
                        choisir(autre, 0)
                        console.log("scenario: choisi", modeleMessages.get(autre).sujet, "| noyau sur compte",
                                    boite.compteCourant, boite.dossierCourant, "| liste", modeleMessages.count, "| unifiée", vueUnifiee)
                    }
                    ouvrirDossier(comptesConnus[0].compte, "INBOX")
                    console.log("scenario: après l'arborescence, unifiée", vueUnifiee, "| liste", modeleMessages.count)
                    Qt.quit()
                })
                attenteUnifiee.start()
            }
            // Scénario « compte-microsoft » : sans serveur. Un compte Microsoft
            // de l'index s'ouvre en modification sans serveur ni mot de passe,
            // avec « Se reconnecter à Microsoft… » — aussi quand son mot de
            // passe serait redemandé ; la connexion prépare l'adresse de
            // Microsoft (MMAIL_MICROSOFT_CLIENT_ID) ; le refus de consentement
            // montre le lien de l'administrateur.
            if (essai.scenario === "compte-microsoft") {
                var attenteMs = Qt.createQmlObject('import QtQuick; Timer { interval: 2000 }', fenetre)
                attenteMs.triggered.connect(function() {
                    var ms = listeComptes().filter(function(c) { return c.auth === "microsoft" })[0]
                    console.log("scenario: compte", ms ? ms.adresse : "aucun", "| auth", ms ? ms.auth : "")
                    modifierCompte(ms.id)
                    console.log("scenario: modification", dlgCompte.visible, dlgCompte.title, "| microsoft", dlgCompte.microsoft,
                                "| serveur", dlgCompte.champHote.visible, "| mot de passe", dlgCompte.champMotDePasse.visible,
                                "| reconnexion", dlgCompte.boutonReconnexion.visible)
                    dlgCompte.close()
                    demanderCompte(compteParId(ms.id), "jeton refusé")
                    console.log("scenario: redemande", dlgCompte.modification, dlgCompte.microsoft, "| note", dlgCompte.noteCompte.text)
                    dlgCompte.close()
                    console.log("scenario: disponible", boite.microsoftDisponible())
                    var url = boite.connecterMicrosoft(ms.adresse)
                    console.log("scenario: adresse", url.indexOf("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?") === 0,
                                "| indice", url.indexOf("login_hint=" + encodeURIComponent(ms.adresse)) > 0,
                                "| redirection", /redirect_uri=http%3A%2F%2Flocalhost%3A[0-9]+&/.test(url))
                    dlgConsentement.ouvrir("AADSTS65001: consentement requis")
                    console.log("scenario: consentement", dlgConsentement.visible, "|", dlgConsentement.champConsentement.text)
                    Qt.quit()
                })
                attenteMs.start()
            }
            // Scénario « compte-google » : sans serveur, comme
            // « compte-microsoft ». Un compte Google de l'index s'ouvre en
            // modification sans serveur ni mot de passe, avec « Se reconnecter
            // à Google… » — aussi quand son jeton serait redemandé ; la
            // connexion prépare l'adresse de Google (MMAIL_GOOGLE_CLIENT_ID et
            // MMAIL_GOOGLE_CLIENT_SECRET), sinon dit pourquoi elle ne peut pas.
            if (essai.scenario === "compte-google") {
                var attenteG = Qt.createQmlObject('import QtQuick; Timer { interval: 2000 }', fenetre)
                attenteG.triggered.connect(function() {
                    var g = listeComptes().filter(function(c) { return c.auth === "google" })[0]
                    console.log("scenario: compte", g ? g.adresse : "aucun", "| auth", g ? g.auth : "")
                    modifierCompte(g.id)
                    console.log("scenario: modification", dlgCompte.visible, dlgCompte.title, "| service", dlgCompte.service,
                                "| serveur", dlgCompte.champHote.visible, "| mot de passe", dlgCompte.champMotDePasse.visible,
                                "| reconnexion", dlgCompte.boutonReconnexion.visible, "«" + dlgCompte.boutonReconnexion.text + "»")
                    dlgCompte.close()
                    demanderCompte(compteParId(g.id), "jeton refusé")
                    console.log("scenario: redemande", dlgCompte.modification, dlgCompte.service, "| note", dlgCompte.noteCompte.text)
                    dlgCompte.close()
                    console.log("scenario: disponible", boite.googleDisponible(), "| ajout ouvert", boite.googleAjoutOuvert())
                    // La page de Google attend « Continuer chez Google » ;
                    // MMAIL_DOSSIER « garder » laisse le dialogue ouvert, pour
                    // une capture.
                    connecterGoogle(g.adresse)
                    console.log("scenario: avant Google", dlgAvantGoogle.visible, "«" + dlgAvantGoogle.title + "»",
                                "| indice", dlgAvantGoogle.indice === g.adresse,
                                "| texte", texteAvantGoogle.text.indexOf("supprimer définitivement") > 0,
                                "| corbeille", suppressionAvantGoogle.text.indexOf("corbeille de Gmail") > 0)
                    if (identifiantsEssai.dossier === "garder")
                        return
                    dlgAvantGoogle.close()
                    var url = boite.connecterGoogle(g.adresse)
                    if (url.length === 0) {
                        console.log("scenario: sans client :", boite.erreur)
                    } else {
                        console.log("scenario: adresse", url.indexOf("https://accounts.google.com/o/oauth2/v2/auth?") === 0,
                                    "| indice", url.indexOf("login_hint=" + encodeURIComponent(g.adresse)) > 0,
                                    "| redirection", /redirect_uri=http%3A%2F%2F127\.0\.0\.1%3A[0-9]+&/.test(url),
                                    "| hors ligne", url.indexOf("access_type=offline") > 0)
                    }
                    Qt.quit()
                })
                attenteG.start()
            }
            // Scénario « modifier-compte » : « Modifier le compte… » pose puis
            // retire un serveur d'envoi, mène le compte à un serveur de lecture
            // injoignable — la fenêtre revient, avec le motif —, puis le ramène.
            if (essai.scenario === "modifier-compte") {
                var tic = Qt.createQmlObject('import QtQuick; Timer { interval: 1000; repeat: true }', fenetre)
                var suivi = { n: 0, id: 0, hote: "" }
                var present = function() {
                    return listeComptes().filter(function(c) { return c.id === suivi.id })[0] || {}
                }
                var valider = function(hote, envoi, mdp) {
                    dlgCompte.champHote.text = hote
                    dlgCompte.champHoteEnvoi.text = envoi
                    dlgCompte.champMotDePasse.text = mdp
                    dlgCompte.accept()
                }
                tic.triggered.connect(function() {
                    suivi.n += 1
                    if (suivi.n === 12) {
                        suivi.id = comptesConnus[0].compte
                        suivi.hote = comptesConnus[0].hote
                        modifierCompte(suivi.id)
                        console.log("scenario: fenêtre", dlgCompte.visible, dlgCompte.title, "| serveur", dlgCompte.champHote.text,
                                    "| adresse modifiable", dlgCompte.champAdresse.enabled, "| serveur modifiable", dlgCompte.champHote.enabled)
                        valider(suivi.hote, "smtp.essai.invalid", "")
                        console.log("scenario: envoi posé", present().hoteEnvoi, "| état", messageEtat.dernier)
                        modifierCompte(suivi.id)
                        valider(suivi.hote, "", "")
                        console.log("scenario: envoi retiré", JSON.stringify(present().hoteEnvoi), "| état", messageEtat.dernier)
                        modifierCompte(suivi.id)
                        valider("hors-ligne.invalid", "", identifiantsEssai.motDePasse)
                        console.log("scenario: lecture vers hors-ligne.invalid | index", present().hote)
                    } else if (suivi.n === 20) {
                        console.log("scenario: fenêtre revenue", dlgCompte.visible, "| modification", dlgCompte.modification,
                                    "| serveur", dlgCompte.champHote.text, "| motif", dlgCompte.noteCompte.text)
                        valider(suivi.hote, "", identifiantsEssai.motDePasse)
                    } else if (suivi.n === 30) {
                        tic.stop()
                        console.log("scenario: retour | index", present().hote, "| état", present().etat,
                                    "| fenêtre", dlgCompte.visible, "|", messageEtat.dernier)
                        Qt.quit()
                    }
                })
                tic.start()
            }
            // Scénario « unifiee-position » : la boîte unifiée descendue en bas,
            // le dernier message choisi — au téléphone, la liste cède la place
            // au message —, marqué lu par le serveur, puis non lu et lu : autant
            // de relectures de la liste. Revenue à l'écran, elle doit être où
            // elle était.
            if (essai.scenario === "unifiee-position") {
                var pas = Qt.createQmlObject('import QtQuick; Timer { interval: 1000; repeat: true }', fenetre)
                var etat = { n: 0, avant: 0, bas: 0, uid: "" }
                pas.triggered.connect(function() {
                    etat.n += 1
                    if (etat.n === 12) {
                        ouvrirBoitesUnifiees()
                    } else if (etat.n === 13) {
                        colonneListe.vueMessages.positionViewAtEnd()
                    } else if (etat.n === 14) {
                        etat.avant = colonneListe.vueMessages.contentY
                        etat.bas = modeleMessages.count - 1
                        etat.uid = String(modeleMessages.get(etat.bas).uid)
                        choisir(etat.bas, 0)
                    } else if (etat.n === 19) {
                        boite.marquerLu(etat.uid, false)
                    } else if (etat.n === 20) {
                        boite.marquerLu(etat.uid, true)
                    } else if (etat.n === 22) {
                        if (compact)
                            vue = 1
                    } else if (etat.n === 23) {
                        pas.stop()
                        console.log("scenario: unifiée", modeleMessages.count, "messages | compacte", compact,
                                    "| position avant", Math.round(etat.avant), "après", Math.round(colonneListe.vueMessages.contentY),
                                    "| ligne choisie", colonneListe.vueMessages.currentIndex, "sur", etat.bas)
                        Qt.quit()
                    }
                })
                pas.start()
            }
            // Scénario « arrivee-en-haut » : boîte de réception ouverte, tout en
            // haut, le premier message choisi ; un message déposé de l'extérieur
            // doit arriver en tête ET se voir (essai du 15/10 sous Gmail : il se
            // glissait au-dessus de la partie visible).
            if (essai.scenario === "arrivee-en-haut") {
                var veille = Qt.createQmlObject('import QtQuick; Timer { interval: 1000; repeat: true }', fenetre)
                // MMAIL_DOSSIER : nombre de messages attendus (une rafale).
                var suiviA = { n: 0, avant: -1, attendus: Math.max(1, parseInt(identifiantsEssai.dossier) || 1) }
                veille.triggered.connect(function() {
                    suiviA.n += 1
                    if (suiviA.n === 10 && boite.dossierCourant === "INBOX") {
                        choisir(0, 0)
                        suiviA.avant = modeleMessages.count
                        console.log("scenario: pret", modeleMessages.count, "messages, haut", colonneListe.vueMessages.contentY, colonneListe.vueMessages.originY)
                    } else if (suiviA.avant >= 0 && modeleMessages.count >= suiviA.avant + suiviA.attendus) {
                        veille.stop()
                        var haut = colonneListe.vueMessages.indexAt(1, colonneListe.vueMessages.contentY + 1)
                        console.log("scenario: arrive", modeleMessages.get(0).sujet, "| premiere ligne visible", haut,
                                    "| contentY", colonneListe.vueMessages.contentY, "originY", colonneListe.vueMessages.originY)
                        console.log(haut === 0 ? "scenario: OK nouveau message visible en tete"
                                               : "scenario: ECHEC nouveau message hors de la vue")
                        Qt.quit()
                    } else if (suiviA.n > 120) {
                        veille.stop()
                        console.log("scenario: ECHEC rien n'est arrive")
                        Qt.quit()
                    }
                })
                veille.start()
            }
            // Scénario « corbeille-unifiee » : la corbeille d'une ligne dans
            // Toutes les BàL — une autre ligne que celle choisie. Le message
            // part, ne revient pas à la relecture de la liste, la ligne choisie
            // reste ; il est ensuite ramené de la corbeille.
            if (essai.scenario === "corbeille-unifiee") {
                var tic = Qt.createQmlObject('import QtQuick; Timer { interval: 1000; repeat: true }', fenetre)
                var suiviU = { n: 0, cle: "", sujet: "" }
                tic.triggered.connect(function() {
                    suiviU.n += 1
                    var a = listeComptes()[0]
                    if (suiviU.n === 12) {
                        ouvrirBoitesUnifiees()
                    } else if (suiviU.n === 14) {
                        choisir(0, 0)
                        suiviU.cle = cleChoisie
                        var r = modeleMessages.get(1)
                        suiviU.sujet = r.sujet
                        var avant = modeleMessages.count
                        supprimerLigne(1)
                        console.log("scenario: unifiée", avant, "->", modeleMessages.count, "| choisie gardée",
                                    cleChoisie === suiviU.cle, "|", suiviU.sujet)
                    } else if (suiviU.n === 20) {
                        var revenu = false
                        for (var i = 0; i < modeleMessages.count; ++i)
                            revenu = revenu || modeleMessages.get(i).sujet === suiviU.sujet
                        console.log(!revenu && deplacementsEnVol === 0 && cleChoisie === suiviU.cle
                                    ? "scenario: OK corbeille dans Toutes les BàL"
                                    : "scenario: ECHEC revenu " + revenu + " en vol " + deplacementsEnVol)
                        ouvrirDossier(a.id, "Trash")
                    } else if (suiviU.n === 24) {
                        for (var j = 0; j < modeleMessages.count; ++j) {
                            if (modeleMessages.get(j).sujet === suiviU.sujet) {
                                choisir(j, 0)
                                deplacerVers(a.id, "INBOX")
                                console.log("scenario: message ramene de la corbeille")
                                break
                            }
                        }
                    } else if (suiviU.n === 28) {
                        tic.stop()
                        Qt.quit()
                    }
                })
                tic.start()
            }
            // Scénario « correctifs-064 » : réponse à un message HTML (la
            // signature entre les lignes vides et le texte cité), raccourcis
            // du courrier inactifs dans l'Agenda, drapeau d'une ligne de
            // « Toutes les BàL » posé sur son message.
            if (essai.scenario === "correctifs-064") {
                var tic064 = Qt.createQmlObject('import QtQuick; Timer { interval: 1000; repeat: true }', fenetre)
                var suivi064 = { n: 0 }
                tic064.triggered.connect(function() {
                    suivi064.n += 1
                    var c = comptesConnus[0]
                    if (suivi064.n === 8) {
                        poserIdentite(c.adresse, { nom: "Essai", signature: "Sig texte", html: "<p>Signature <b>HTML</b></p>",
                                                   nouveaux: false, reponses: true })
                        var r = ouvrirRedaction(c.compte)
                        r.remplir({ mode: "repondre", a: "x@exemple.fr", objet: "RE : essai",
                                    texte: "\n\n____\nDe : X",
                                    html: "<p><br></p><p><br></p><p>________________________________<br><b>De :</b> X</p>"
                                          + "<div><table border=\"1\"><tr><td>Lot</td><td>Prix</td></tr></table></div>" })
                        var h = r.htmlActuel()
                        var iSig = h.indexOf("Signature"), iTrait = h.indexOf("________________________________")
                        console.log((h.indexOf("<table") >= 0 && iSig >= 0 && iSig < iTrait && r.miseEnForme)
                                    ? "scenario: OK réponse HTML, signature avant le texte cité"
                                    : "scenario: ECHEC réponse HTML " + iSig + " " + iTrait + " " + h.length)
                        r.conteneur.fermerRedaction()
                        fenetre.module = "agenda"
                        console.log(fenetre.courrierActif ? "scenario: ECHEC raccourcis actifs dans l'Agenda"
                                                          : "scenario: OK raccourcis du courrier inactifs dans l'Agenda")
                        fenetre.module = "courrier"
                    } else if (suivi064.n === 10) {
                        ouvrirBoitesUnifiees()
                    } else if (suivi064.n === 14) {
                        // Une ligne d'un autre compte ou d'un autre dossier que
                        // l'ouvert : celle que la 0.6.3 marquait à tort.
                        var k = -1
                        for (var q = 0; q < modeleMessages.count && k < 0; ++q) {
                            var m = modeleMessages.get(q)
                            if (m.compte !== boite.compteCourant || m.chemin !== boite.dossierCourant)
                                k = q
                        }
                        if (k < 0) {
                            console.log("scenario: ECHEC aucune ligne hors du dossier ouvert", boite.compteCourant, boite.dossierCourant)
                            suivi064.n = 29
                            return
                        }
                        var l = modeleMessages.get(k)
                        suivi064.ligne = { compte: l.compte, chemin: l.chemin, uid: l.uid, suivi: l.suivi === true }
                        basculerSuiviLigne(l.compte, l.chemin, l.uid, k, !suivi064.ligne.suivi)
                        console.log("scenario: drapeau posé sur", l.compte, l.chemin, l.uid, "(ouvert :", boite.compteCourant,
                                    boite.dossierCourant + ") ->", modeleMessages.get(k).suivi)
                    } else if (suivi064.n === 20) {
                        ouvrirDossier(suivi064.ligne.compte, suivi064.ligne.chemin)
                    } else if (suivi064.n === 26) {
                        var j = indexDe(suivi064.ligne.uid)
                        var pose = j >= 0 && modeleMessages.get(j).suivi === !suivi064.ligne.suivi
                        console.log(pose ? "scenario: OK drapeau de Toutes les BàL sur son message"
                                         : "scenario: ECHEC drapeau " + j)
                        if (j >= 0)
                            basculerSuivi([suivi064.ligne.uid], suivi064.ligne.suivi)
                    } else if (suivi064.n === 30) {
                        tic064.stop()
                        Qt.quit()
                    }
                })
                tic064.start()
            }
            // Scénario « non-lu » (0.6.7) : « Marquer comme non lu » tient, même
            // juste après l'affichage ou pendant le chargement du message.
            if (essai.scenario === "non-lu")
                scenarios.lancerScenarioNonLu()
            // Scénario « veille-reception » : la boîte de réception d'un compte
            // que l'on ne regarde pas, par la veille, « Actualiser » et la
            // reconnexion automatique (banc LIVRAISON=1, SANS_IDLE=1).
            if (essai.scenario === "veille-reception")
                scenarios.lancerScenarioVeilleReception()
            // Scénario « groupes-dates » (0.6.29) : la liste regroupée par date
            // de réception (banc DATES=1).
            if (essai.scenario === "groupes-dates")
                scenarios.lancerScenarioGroupesDates()
            // Scénarios « annuler » (Ctrl+Z), « molette » (banc NOMBRE=60) et
            // « groupes-replier » (banc DATES=1 NOMBRE=40) : demandes d'un
            // utilisateur du 03/11/2026.
            if (essai.scenario === "annuler")
                scenarios.lancerScenarioAnnuler()
            if (essai.scenario === "molette")
                scenarios.lancerScenarioMolette()
            // « ascenseurs » : flèches des ascenseurs, demande du 18/12/2026.
            if (essai.scenario === "ascenseurs")
                scenarios.lancerScenarioAscenseurs()
            if (essai.scenario === "groupes-replier")
                scenarios.lancerScenarioGroupesReplier()
            // « groupes-minuit » (banc DATES=1) : signalement du 04/11/2026.
            if (essai.scenario === "groupes-minuit")
                scenarios.lancerScenarioGroupesMinuit()
            // Scénario « lu-differe » (0.6.9) : marquage « lu » après un délai,
            // ou jamais.
            if (essai.scenario === "lu-differe")
                scenarios.lancerScenarioLuDiffere()
            // Scénario « defilement-lecture » (0.6.10) : retirer la sélection
            // garde la position de lecture.
            if (essai.scenario === "defilement-lecture")
                scenarios.lancerScenarioDefilementLecture()
            // « selection-tableau » (0.7.3, banc EML=) : une référence choisie
            // à la souris dans un tableau bordé.
            if (essai.scenario === "selection-tableau")
                scenarios.lancerScenarioSelectionTableau()
            if (essai.scenario === "recherche-effacee")
                scenarios.lancerScenarioRechercheEffacee()
            if (essai.scenario === "majuscule")
                scenarios.lancerScenarioMajuscule()
            // « tri-liste », puis « tri-liste-relance » sur le même profil :
            // « Trier par » hors recherche, demande d'un utilisateur du
            // 18/12/2026.
            if (essai.scenario === "tri-liste" || essai.scenario === "tri-liste-relance")
                scenarios.lancerScenarioTriListe(essai.scenario === "tri-liste-relance")
            // Scénarios de la 0.6.14 : disposition de l'en-tête, inversion de
            // la sélection, menu du clic droit d'un champ ; menus ouverts pour
            // une capture.
            if (essai.scenario === "disposition")
                scenarios.lancerScenarioDisposition()
            if (essai.scenario === "inverser-selection")
                scenarios.lancerScenarioInverserSelection()
            if (essai.scenario === "menu-champ")
                scenarios.lancerScenarioMenuChamp()
            if (essai.scenario === "fenetres")
                scenarios.lancerScenarioFenetres()
            if (essai.scenario === "menu-affichage" || essai.scenario === "menu-message"
                    || essai.scenario === "menu-saisie" || essai.scenario === "menu-comptes"
                    || essai.scenario === "menu-reglages")
                scenarios.lancerScenarioMenuOuvert()
            // Scénarios de la 0.6.15 : catégories de couleur ; liste, menu et
            // dialogue pour une capture.
            if (essai.scenario === "categories")
                scenarios.lancerScenarioCategories()
            // Scénarios de la 0.6.17 : badge animé de la signature ; fenêtre de
            // composition et rédaction pour une capture.
            if (essai.scenario === "badge" || essai.scenario === "badge-composition"
                    || essai.scenario === "badge-redaction")
                scenarios.lancerScenarioBadge()
            // Scénarios de la 0.6.18 : GIF animés, signatures nommées (pas « signature… » :
            // ce préfixe lance le scénario de la signature importée).
            if (essai.scenario === "gif-anime" || essai.scenario === "gif-anime-capture")
                scenarios.lancerScenarioGifAnime()
            if (essai.scenario === "bibliotheque-signatures" || essai.scenario === "bibliotheque-vue"
                    || essai.scenario === "bibliotheque-menu")
                scenarios.lancerScenarioSignatures()
            // Scénario de la 0.6.20 : le carnet d'adresses modifiable.
            if (essai.scenario === "carnet" || essai.scenario === "carnet-fiche" || essai.scenario === "carnet-nettoyage")
                scenarios.lancerScenarioCarnet()
            // Scénario de la 0.6.35 : import d'un carnet exporté par Outlook.
            if (essai.scenario === "import-csv")
                scenarios.lancerScenarioImportCsv()
            // Le corps d'un long message à tableau, défilé aller-retour (0.6.20).
            if (essai.scenario === "corps-long")
                scenarios.lancerScenarioCorpsLong()
            // Scénario « desabonnement » (0.6.30, banc DESABO=1).
            if (essai.scenario === "desabonnement")
                scenarios.lancerScenarioDesabonnement()
            // Scénario « marquer-lu » (0.8.1).
            if (essai.scenario === "marquer-lu")
                scenarios.lancerScenarioMarquerLu()
            // Scénario « visio » (0.7.0, banc AGENDA=1).
            if (essai.scenario === "visio")
                scenarios.lancerScenarioVisio()
            // Scénario « agenda-deplacer » (mmail#175) : glisser et retailler
            // un événement à la souris.
            if (essai.scenario === "agenda-deplacer")
                scenarios.lancerScenarioAgendaDeplacer()
            // Scénario « visio-reel » : une vraie boîte hébergée par MMEDIA.
            if (essai.scenario === "visio-reel")
                scenarios.lancerScenarioVisioReel()
            // Scénario « zoom-lecture » (0.6.29) : le zoom du volet de lecture
            // laisse les boutons à leur taille (banc PIECE=1).
            if (essai.scenario === "zoom-lecture")
                scenarios.lancerScenarioZoomLecture()
            // Scénario « reponse-tableau » (0.8.7 ; banc EML=…) : répondre dans
            // un tableau cité collé d'Excel.
            if (essai.scenario === "reponse-tableau")
                scenarios.lancerScenarioReponseTableau()
            // Scénario « recherche-portee » (0.8.2, 0.8.3 ; banc LOT1=1).
            if (essai.scenario === "recherche-portee")
                scenarios.lancerScenarioRecherchePortee()
            // « recherche-boite » (0.6.45 ; banc PARTAGE=1 LOT1=1).
            if (essai.scenario === "recherche-boite")
                scenarios.lancerScenarioRechercheBoite()
            // « non-lus-seuls » : demande d'une utilisatrice du 06/11/2026.
            if (essai.scenario === "non-lus-seuls")
                scenarios.lancerScenarioNonLusSeuls()
            // « recherche-entree » : demande d'un utilisateur du 04/11/2026.
            if (essai.scenario === "recherche-entree")
                scenarios.lancerScenarioRechercheEntree()
            // « copier-piece » (0.6.45 ; banc PIECE=1).
            if (essai.scenario === "copier-piece")
                scenarios.lancerScenarioCopierPiece()
            // « recherche-objet » (0.6.38 ; banc MARGES=1) : demande d'un
            // utilisateur du 04/11/2026.
            if (essai.scenario === "recherche-objet")
                scenarios.lancerScenarioRechercheObjet()
            // « Affichage › Marges du message » (0.6.23).
            if (essai.scenario === "marges")
                scenarios.lancerScenarioMarges()
            // Lot 1 de la 0.6.21 : en-tête, liens, recherche, non-lus cumulés,
            // propriétés d'un dossier (banc LOT1=1).
            if (essai.scenario === "lot-1")
                scenarios.lancerScenarioLot1()
            // Lot 2 de la 0.6.22 : barre d'état, interrupteur, envoi fermé
            // aussitôt, recherche tolérante (banc LOT2=1).
            if (essai.scenario === "lot-2")
                scenarios.lancerScenarioLot2()
            if (essai.scenario === "liste-categories" || essai.scenario === "menu-categories"
                    || essai.scenario === "gerer-categories")
                scenarios.lancerScenarioCapturesCategories()
            // Scénario « partagees » (0.6.8) : une boîte partagée par le
            // serveur, proposée dans « De ».
            if (essai.scenario === "partagees")
                scenarios.lancerScenarioPartagees()
            // Scénario « adresses-envoi » (0.6.7) : le compte connecté, ses
            // autres adresses d'envoi dans « De », sans autre échange.
            if (essai.scenario === "adresses-envoi") {
                var attenteAdresses = Qt.createQmlObject('import QtQuick; Timer { interval: 4000 }', fenetre)
                attenteAdresses.triggered.connect(scenarios.etapeScenarioAdressesEnvoi)
                attenteAdresses.start()
            }
            if (essai.scenario.indexOf("mise-a-jour") === 0) {
                reglagesMiseAJour.version = ""
                reglagesMiseAJour.choix = ""
            }
            // Scénario « envoi-fond » : un message à soi-même, la pièce jointe
            // MMAIL_DOSSIER (un gros fichier) ; pendant l'envoi SMTP, un autre
            // dossier s'ouvre — sans attendre la fin de l'envoi depuis la 0.5.9.
            if (essai.scenario === "envoi-fond") {
                var attenteEnvoi = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteEnvoi.triggered.connect(function() {
                    var c = comptesConnus[0]
                    // MMAIL_HOTE_ENVOI : l'envoi passe par ce serveur-là.
                    if (identifiantsEssai.hoteEnvoi && identifiantsEssai.hoteEnvoi.length > 0)
                        console.log("scenario: serveur d'envoi", identifiantsEssai.hoteEnvoi,
                                    boite.poserServeurEnvoi(c.adresse, identifiantsEssai.hoteEnvoi),
                                    "|", JSON.stringify(JSON.parse(boite.comptes()).map(function(x) { return x.hoteEnvoi })))
                    var n = ouvrirRedaction(c.compte)
                    n.pret()
                    essai.sujet = "Essai envoi en fond " + Date.now()
                    n.remplir({ a: identifiantsEssai.utilisateur, objet: essai.sujet, mode: "nouveau",
                                texte: "Envoyé par le fil SMTP.", pieces: [identifiantsEssai.dossier] })
                    essai.depart = Date.now()
                    n.envoyer(false)
                    console.log("scenario: envoi lancé, pièce", n.pieces.length > 0 ? n.pieces[0].taille : "absente")
                    ouvrirDossier(c.compte, "Archive")
                })
                attenteEnvoi.start()
            }
            if (essai.scenario === "impression") {
                var attenteImpression = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteImpression.triggered.connect(function() { choisir(0, 0) })
                attenteImpression.start()
            }
            if (essai.scenario === "notification") {
                var attenteNotif = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteNotif.triggered.connect(scenarios.lancerScenarioNotification)
                attenteNotif.start()
            }
            // Scénario « supprimer-dossier » (0.8.5).
            if (essai.scenario === "supprimer-dossier")
                scenarios.lancerScenarioSupprimerDossier()
            // « collage-signature » : demande d'un utilisateur du 03/11/2026.
            if (essai.scenario === "collage-signature")
                scenarios.lancerScenarioSignatureCollee()
            if (essai.scenario === "coller-image") {
                var attenteImage = Qt.createQmlObject('import QtQuick; Timer { interval: 6000 }', fenetre)
                attenteImage.triggered.connect(scenarios.etapeScenarioCollerImage)
                attenteImage.start()
            }
            // Scénario « coller-piece » (0.8.4) : « Coller en pièce jointe ».
            if (essai.scenario === "coller-piece") {
                var attentePiece = Qt.createQmlObject('import QtQuick; Timer { interval: 6000 }', fenetre)
                attentePiece.triggered.connect(scenarios.etapeScenarioCollerPiece)
                attentePiece.start()
            }
            // Scénario « joindre-message » : un courriel en pièce jointe.
            if (essai.scenario === "joindre-message") {
                var attenteJoint = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteJoint.triggered.connect(scenarios.etapeScenarioJoindreMessage)
                attenteJoint.start()
            }
            if (essai.scenario === "brouillon-compte") {
                var attenteCompte = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteCompte.triggered.connect(function() { scenarios.etapeScenarioBrouillonCompte(null, 0, 0, "") })
                attenteCompte.start()
            }
            if (essai.scenario === "hors-connexion") {
                var attenteHors = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteHors.triggered.connect(function() { scenarios.etapeScenarioHorsConnexion(0) })
                attenteHors.start()
            }
            // Scénario « captures-barres » : la barre compacte, en images.
            if (essai.scenario === "captures-barres") {
                var attenteCaptures = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteCaptures.triggered.connect(scenarios.etapeScenarioCapturesBarres)
                attenteCaptures.start()
            }
            // Scénario « indesirable-differe » : « Courrier indésirable » au doigt.
            if (essai.scenario === "indesirable-differe") {
                var attenteIndesirable = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteIndesirable.triggered.connect(scenarios.etapeScenarioIndesirableDiffere)
                attenteIndesirable.start()
            }
            if (essai.scenario === "filtre-autre-boite") {
                var attenteFiltre = Qt.createQmlObject('import QtQuick; Timer { interval: 12000 }', fenetre)
                attenteFiltre.triggered.connect(function() { scenarios.etapeScenarioFiltreAutreBoite(0) })
                attenteFiltre.start()
            }
            if (essai.scenario === "orthographe") {
                var attenteOrtho = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteOrtho.triggered.connect(function() { scenarios.etapeScenarioOrthographe(0) })
                attenteOrtho.start()
            }
            if (essai.scenario === "brouillon-auto") {
                var attente = Qt.createQmlObject('import QtQuick; Timer { interval: 6000 }', fenetre)
                attente.triggered.connect(function() { scenarios.etapeScenarioBrouillonAuto(null, 0) })
                attente.start()
            }
            if (essai.scenario === "compte-erreur") {
                var attenteErreur = Qt.createQmlObject('import QtQuick; Timer { interval: 8000 }', fenetre)
                attenteErreur.triggered.connect(function() { scenarios.etapeScenarioCompteErreur(0) })
                attenteErreur.start()
            }
            // Scénario « horsligne » : aucune connexion ; le profil d'une
            // session précédente doit suffire à lire la boîte de réception.
            // Scénario « mesure-liste » : aucune connexion ; chronomètre
            // l'ouverture d'INBOX depuis l'index et ses rafraîchissements.
            if (essai.scenario === "mesure-recherche") {
                var mesureRecherche = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                mesureRecherche.triggered.connect(scenarios.etapeScenarioMesureRecherche)
                mesureRecherche.start()
                return
            }
            if (essai.scenario === "mesure-liste") {
                var mesure = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                mesure.triggered.connect(scenarios.etapeScenarioMesure)
                mesure.start()
                return
            }
            if (essai.scenario === "horsligne") {
                var attente = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                attente.triggered.connect(scenarios.etapeScenarioHorsLigne)
                attente.start()
                return
            }
            // Scénario « envoyes » : aucune connexion ; la liste des envoyés
            // nomme les destinataires.
            if (essai.scenario === "envoyes") {
                var attenteEnvoyes = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                attenteEnvoyes.triggered.connect(scenarios.etapeScenarioEnvoyes)
                attenteEnvoyes.start()
                return
            }
            // Scénario « suggestion » : aucune connexion ; l'entrée du menu « ? »
            // ouvre la rédaction.
            if (essai.scenario === "suggestion") {
                var attenteSuggestion = Qt.createQmlObject('import QtQuick; Timer { interval: 1500 }', fenetre)
                attenteSuggestion.triggered.connect(scenarios.etapeScenarioSuggestion)
                attenteSuggestion.start()
                return
            }
            // Scénario « m365-reel » (0.9.0) : une vraie boîte Microsoft 365 ;
            // les comptes du profil se reconnectent par le coffre, comme
            // d'ordinaire, sans les comptes d'essai de l'environnement.
            // Scénario « connexion-muette » (13/11/2026) : le compte d'essai
            // se connecte à un serveur qui ne salue jamais.
            if (essai.scenario === "connexion-muette")
                scenarios.lancerScenarioConnexionMuette()
            if (essai.scenario === "m365-reel") {
                scenarios.lancerScenarioM365Reel()
                var connus = listeComptes()
                for (var cm = 0; cm < connus.length; ++cm)
                    connecterCompte(connus[cm])
                return
            }
            if (identifiantsEssai.utilisateur2)
                essai.connecter2 = { hote: identifiantsEssai.hote,
                                     adresse: identifiantsEssai.utilisateur2,
                                     motDePasse: identifiantsEssai.motDePasse2 }
            boite.connecter(identifiantsEssai.hote, identifiantsEssai.utilisateur,
                            identifiantsEssai.motDePasse)
            return
        }
        // Comptes connus : l'index local s'affiche tout de suite, chaque
        // connexion suit dès que le coffre a répondu.
        var comptes = listeComptes()
        if (comptes.length === 0) {
            reglagesSauvegarde.aChercher = true
            demanderCompte(null, "")
            return
        }
        for (var i = 0; i < comptes.length; ++i)
            connecterCompte(comptes[i])
    }

    Scenarios { id: scenarios }

    function capturerBandeauVersion(nom) {
        if (!identifiantsEssai.sortie)
            return
        var chemin = lanceur.chemin(identifiantsEssai.sortie + "/bandeau-" + nom + ".png")
        bandeauVersion.grabToImage(function(r) { r.saveToFile(chemin) })
    }

    // Sonde du scénario « glisser » : un objet de glisser-déposer Qt Quick,
    // déposé par programme sur une ligne de l'arborescence. Les zones de dépôt
    // le reçoivent exactement comme ce qu'on glisse à la souris.
    Item {
        id: sonde
        property int compte: 0
        property string chemin: ""
        width: 4; height: 4
        Drag.hotSpot.x: 2
        Drag.hotSpot.y: 2
    }

    /// Dépose la sonde sur la ligne `index` de l'arborescence.
    function deposerSonde(cible, clef, compte, chemin) {
        if (!cible)
            return false
        cible.vue.positionViewAtIndex(cible.index, ListView.Contain)
        var ligne = cible.vue.itemAtIndex(cible.index)
        if (!ligne)
            return false
        var point = ligne.mapToItem(fenetre.contentItem, 20, ligne.height / 2)
        sonde.parent = fenetre.contentItem
        sonde.compte = compte
        sonde.chemin = chemin
        sonde.Drag.keys = [clef]
        sonde.x = point.x - 2
        sonde.y = point.y - 2
        sonde.Drag.active = true
        var action = sonde.Drag.drop()
        sonde.Drag.active = false
        return action !== Qt.IgnoreAction
    }

    /// Ligne de l'arborescence : sa liste (Favoris ou comptes) et son rang.
    function indexLigne(genre, compte, chemin) {
        var favoris = genre === "rubrique" || genre === "favori" || genre === "favori-vide"
        var modele = favoris ? modeleFavoris : modeleArborescence
        for (var i = 0; i < modele.count; ++i) {
            var l = modele.get(i)
            if (l.genre === genre && (compte === 0 || l.compte === compte) && (chemin === "" || l.chemin === chemin))
                return { vue: favoris ? colonneArborescence.vueFavoris : colonneArborescence.vueArborescence, index: i }
        }
        return null
    }

    function favorisActuels() {
        return JSON.parse(boite.arborescence(false))
                .filter(function(l) { return l.genre === "favori" })
                .map(function(l) { return l.adresse + ":" + l.chemin })
    }

    /// Contrôle de fabrication : l'index local s'ouvre, s'écrit et se relit,
    /// sans toucher au réseau ; le coffre répond. Appelé par --smoke.
    function controleIndex() {
        if (!boite.ouvrirProfil(cheminProfil))
            return "profil : " + boite.erreur
        var arborescence = JSON.parse(boite.arborescence(true))
        if (!Array.isArray(arborescence))
            return "arborescence illisible"
        rafraichirArborescence()
        if (JSON.parse(boite.messages()).length !== 0)
            return "aucun dossier ouvert, donc aucun message"
        if (!Array.isArray(JSON.parse(boite.dossiersCibles())))
            return "cibles illisibles"
        if (coffre.service !== "MMail")
            return "coffre absent"
        // Un appel sans session ne doit ni bloquer ni réussir.
        if (boite.ouvrirDossier(0, "INBOX"))
            return "une commande a été acceptée sans compte"
        if (boite.deplacer("1", 0, "INBOX"))
            return "un déplacement a été accepté sans dossier ouvert"
        if (boite.ouvrirPiece(1, 0))
            return "une pièce jointe a été demandée sans dossier ouvert"
        // Presse-papier : la copie explicite écrit, et la règle y reconnaît la
        // sienne — pas de protection contre MMail lui-même.
        copierTexte("essai de copie", "message")
        if (reglePresse.libelle !== "message")
            return "règle du presse-papier : origine « " + reglePresse.libelle + " »"
        if (!reglePresse.peutEcraser(maintenant()))
            return "règle du presse-papier : protection contre sa propre copie"
        if (premierePolice(["police-inexistante", "autre-inexistante"]) !== "autre-inexistante")
            return "repli de police"
        // La rédaction et la lecture d'un brouillon montrent le texte sans
        // police dans celle de l'envoi (0.6.43) : Arial, présente sous Windows.
        if (Qt.platform.os === "windows" && policeRedaction !== "Arial")
            return "police de rédaction : " + policeRedaction
        // Associations des types de fichiers : un texte s'ouvre, une
        // extension inventée non (MMail fait alors choisir le logiciel).
        if (!lanceur.associe("txt"))
            return "aucun logiciel associé aux fichiers .txt"
        if (Qt.platform.os === "windows" && lanceur.associe("mmailessai"))
            return "un logiciel associé à une extension inexistante"
        // La rubrique Favoris est toujours là, même vide.
        if (arborescence.length === 0 || arborescence[0].genre !== "rubrique")
            return "rubrique Favoris absente"
        // Apparences : la palette suit le choix, et « systeme » la rend.
        var fondSysteme = palette.window.toString()
        var apparenceAvant = apparence
        choisirApparence("mmedia")
        if (palette.window.toString() !== "#f1f2f2" || palette.highlight.toString() !== "#d6eefa")
            return "apparence MMEDIA non appliquée : " + palette.window
        // Les repères de marque sont lus : bandeau à la place du fond du
        // style, texte mis en valeur en cyan foncé…
        if (marque === null || entete.background.visible || texteAccent.toString() !== "#0e6f9e")
            return "repères de l'apparence MMEDIA non appliqués"
        // Les clés facultatives sont absentes de MMEDIA : ses valeurs d'avant
        // doivent sortir des mêmes fonctions. C'est le contrôle qui compte —
        // le reste n'ajoute qu'une apparence, celui-ci garde les autres.
        // La COULEUR entière, pas sa seule opacité : le survol sombre de
        // MMEDIA n'est pas blanc, et une assertion sur l'alpha laissait
        // passer un changement de teinte (trouvé par Codex, 26/10).
        // Le cas CLAIR se dérive de palette.windowText, qui est une vraie
        // couleur : l'attendu est exact et le reste.
        var encreClaire = encreEntete(false)
        var attenduClair = Qt.rgba(encreClaire.r, encreClaire.g, encreClaire.b, 0.08)
        if (survolEntete(false).toString() !== attenduClair.toString())
            return "survol clair MMEDIA modifié : " + survolEntete(false)
        // Le cas SOMBRE ne peut pas se dériver de la même façon : son encre
        // est marque.texteBandeau, une chaîne, et c'est justement ce que la
        // 0.6.21 corrige (Qt.lighter(encreEntete(sombre), 1.0)). Un attendu
        // écrit « noir à 14 % » tomberait sur la correction, et un attendu
        // « blanc à 14 % » tombe sur la 0.6.20. Ce qu'un patch d'apparence
        // ne doit JAMAIS changer, lui, vaut avant comme après : le survol
        // reste l'encre du bandeau, donc une teinte NEUTRE, à 14 %.
        var sv = survolEntete(true)
        if (sv.a.toFixed(2) !== "0.14" || sv.r !== sv.g || sv.g !== sv.b)
            return "survol sombre MMEDIA modifié : " + sv
        if (filetEntete.height !== 3)
            return "filet MMEDIA modifié : " + filetEntete.height
        if (fondBandeau.a !== 1.0)
            return "bandeau MMEDIA rendu translucide : " + fondBandeau.a
        choisirApparence("nuit")
        if (palette.window.toString() !== "#1b1d22" || palette.highlight.toString() !== "#1f4f6e")
            return "apparence Nuit non appliquée : " + palette.window
        if (marque === null || texteAccent.toString() !== "#5cc6f2"
                || encreSurAccent.toString() !== "#0b0d14")
            return "repères de l'apparence Nuit non appliqués"
        // Apparences retirées le 08/12/2026 (Classique, Moderne, Pomme,
        // Outlook) : le réglage revient à MMEDIA ; une apparence personnelle
        // bâtie sur l'une d'elles garde ses couleurs, sur la base MMEDIA.
        apparence = "pomme"
        if (apparence !== "mmedia")
            return "apparence retirée non ramenée à MMEDIA : " + apparence
        var essaiPerso = avecApparencePerso(jeuxDeBase, JSON.stringify({ base: "outlook", accent: "#aa0000" }))
        if (!essaiPerso["perso"] || essaiPerso["perso"].fond !== jeuxDeBase["mmedia"].fond
                || Qt.color(essaiPerso["perso"].accent).toString() !== "#aa0000")
            return "apparence personnelle sur une base retirée non reprise sur MMEDIA"
        if (nomsApparence.indexOf("pomme") >= 0 || nomsApparence.indexOf("systeme") < 0)
            return "apparences proposées : " + nomsApparence.join(", ")
        // … et rendus en la quittant : fond du style, couleur de sélection.
        choisirApparence("systeme")
        if (marque !== null || !entete.background.visible
                || accent.toString() !== palette.highlight.toString())
            return "repères de marque non rendus sous « Système »"
        if (palette.window.toString() !== fondSysteme && apparenceAvant === "systeme")
            return "apparence système non rendue"
        choisirApparence(apparenceAvant)
        // Zoom borné, et propre à chaque colonne.
        var zoomAvant = [reglages.zoomArborescence, reglages.zoomListe, reglages.zoomMessage]
        if (poserZoom("liste", 10) !== zoomMaximum || poserZoom("liste", 0.01) !== zoomMinimum)
            return "zoom non borné"
        poserZoom("message", 2)
        if (reglages.zoomListe !== zoomMinimum || tailleMessage !== tailleBase * 2)
            return "zooms mêlés entre colonnes"
        reglages.zoomArborescence = zoomAvant[0]
        reglages.zoomListe = zoomAvant[1]
        reglages.zoomMessage = zoomAvant[2]
        return "ok"
    }
}
