// SPDX-License-Identifier: GPL-3.0-or-later
// Rédaction d’un message : fenêtre à part sur le bureau, volet plein écran en vue compacte.
//
// Sorti de Main.qml tel quel (0.5.16, découpage) : les noms employés sans
// être déclarés ici (fenetre, boite, reglages…) sont ceux de Main.qml,
// où le Component « composantRedaction » l'instancie.
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Window
import Qt.labs.settings
import fr.mmedia.mmail
import fr.mmedia.mmail.natif

Page {
    id: redac
    // Une fenêtre à part ne reçoit ni la palette ni la police de la
    // fenêtre principale : l'apparence choisie les lui transmet.
    palette: fenetre.palette
    font: fenetre.font
    // Échap ferme la rédaction, comme Outlook (revue du 08/12) : modifié, le
    // message demande d'abord s'il faut l'enregistrer. Une liste d'adresses,
    // un menu ou un dialogue ouverts reçoivent Échap avant elle.
    Keys.onEscapePressed: function(ev) {
        ev.accepted = true
        redac.demanderFermeture()
    }

    property string jeton: ""
    property var conteneur: null
    property int brouillonUid: 0
    property string origineChemin: ""
    property int origineUid: 0
    property string origineMode: ""
    property string enReponseA: ""
    property var references: []
    // Fichiers joints : [{chemin, nom, taille}].
    property var pieces: []
    property bool modifie: false
    property bool occupe: false
    property bool chargement: false
    property bool fermetureConfirmee: false
    // Envoyée, fenêtre fermée en attendant l'issue (0.6.22) : elle se défait
    // une fois le message parti, et revient, intacte, s'il n'a pas pu partir.
    property bool enEnvoi: false
    // Pas parti faute de réseau (0.6.34) : la rédaction reste cachée, dans la
    // boîte d'envoi, et repart seule au retour du réseau (cf. Main.qml,
    // `renvoyerEnAttente`).
    property bool enAttente: false
    property bool fermerApresEnregistrement: false
    property bool afficherCopies: false
    // Barre du haut resserrée — téléphone, ou rédaction étroite : Envoyer,
    // Joindre…, le menu « ⋮ » et Fermer, en icônes. Enregistrer, Coller en
    // pièce jointe et Cc / Cci passent dans le menu. Sept boutons sur une ligne de
    // téléphone se chevauchaient : plus moyen d'envoyer ni de fermer (retour
    // du mainteneur du 03/11, sous Android).
    readonly property bool barreCompacte: fenetre.tactile || width < 680

    // Bouton à icône de la barre resserrée (demande du mainteneur du 03/11 : des
    // icônes plutôt que du texte sous Android) : le dessin seul ; le libellé
    // reste pour l'info-bulle et la synthèse vocale.
    component BoutonIcone: ToolButton {
        id: bi
        property var dessin: null
        property real largeurDessin: 22
        property real hauteurDessin: 22
        display: AbstractButton.IconOnly
        implicitWidth: 44
        implicitHeight: 40
        Accessible.name: bi.text
        ToolTip.visible: bi.hovered
        ToolTip.delay: 500
        ToolTip.text: bi.text
        // Au doigt, l'appui long montre le libellé, comme dans les barres
        // d'Android ; un appui tenu ne déclenche pas le bouton.
        onPressAndHold: ToolTip.show(bi.text, 1500)
        contentItem: Item {
            Canvas {
                anchors.centerIn: parent
                width: bi.largeurDessin
                height: bi.hauteurDessin
                opacity: bi.enabled ? 1 : 0.4
                property color encre: bi.palette.buttonText
                property var dessin: bi.dessin
                onEncreChanged: requestPaint()
                onDessinChanged: requestPaint()
                onPaint: if (bi.dessin) bi.dessin(getContext("2d"), width, height, encre)
            }
        }
    }

    // Avion de papier : « Envoyer ».
    function dessinerEnvoi(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.09)
        ctx.lineJoin = "round"
        ctx.beginPath()
        ctx.moveTo(w * 0.06, h * 0.44)
        ctx.lineTo(w * 0.94, h * 0.08)
        ctx.lineTo(w * 0.62, h * 0.92)
        ctx.lineTo(w * 0.46, h * 0.56)
        ctx.closePath()
        ctx.moveTo(w * 0.46, h * 0.56)
        ctx.lineTo(w * 0.94, h * 0.08)
        ctx.stroke()
    }
    // Horloge : « Programmer » (envoi différé).
    function dessinerHorloge(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.09)
        ctx.lineCap = "round"
        ctx.beginPath()
        ctx.arc(w / 2, h / 2, Math.min(w, h) * 0.42, 0, 2 * Math.PI, false)
        ctx.moveTo(w / 2, h * 0.24)
        ctx.lineTo(w / 2, h / 2)
        ctx.lineTo(w * 0.7, h * 0.62)
        ctx.stroke()
    }
    // Trois points l'un sous l'autre : le menu.
    function dessinerMenu(ctx, w, h, encre) {
        ctx.reset()
        ctx.fillStyle = encre
        var r = Math.max(1.5, w * 0.1)
        for (var i = 0; i < 3; ++i) {
            ctx.beginPath()
            ctx.arc(w / 2, h * (0.18 + i * 0.32), r, 0, 2 * Math.PI, false)
            ctx.fill()
        }
    }
    // Croix : « Fermer ».
    function dessinerFermer(ctx, w, h, encre) {
        ctx.reset()
        ctx.strokeStyle = encre
        ctx.lineWidth = Math.max(1.5, w * 0.1)
        ctx.lineCap = "round"
        ctx.beginPath()
        ctx.moveTo(w * 0.18, h * 0.18)
        ctx.lineTo(w * 0.82, h * 0.82)
        ctx.moveTo(w * 0.82, h * 0.18)
        ctx.lineTo(w * 0.18, h * 0.82)
        ctx.stroke()
    }
    // Tout message se rédige et part mis en forme (HTML, avec sa version en
    // texte brut) : la case « Mise en forme » est retirée en 0.8.7 (le mainteneur,
    // 04/11 : le texte seul date des débits d'autrefois ; décochée puis
    // recochée, elle laissait d'ailleurs le message en texte brut).
    readonly property bool miseEnForme: true
    // Lus par les scénarios d'essai (cf. Scenarios.qml, « majuscule »).
    readonly property alias corps: corpsRedaction
    readonly property alias mefCorps: mef
    readonly property alias paletteCouleurs: paletteCouleurs
    readonly property alias menuTableau: menuTableau
    readonly property alias dialogueTableau: dlgTableau
    readonly property alias correcteurOrtho: correcteurCorps
    readonly property alias animations: animationsRedaction
    readonly property alias boutonSignature: boutonSignature
    property string brouillonChemin: ""
    // Compte qui porte le brouillon (0.6.24) : changer « De » le laisse là,
    // d'où il part à la corbeille une fois le nouveau enregistré ou envoyé.
    property int brouillonCompte: 0
    // Rédaction gardée sur le poste (noyau, garde.rs) : son
    // identifiant et le dernier état écrit ; empreinte du contenu au
    // dernier enregistrement sur le serveur.
    property string idGarde: ""
    property string etatGarde: ""
    property string empreinteEnregistree: ""
    property bool enregistrementAuto: false
    // Un enregistrement du brouillon en cours, et « Envoyer » cliqué pendant
    // celui-ci (#178) : l'envoi part dès la fin de l'enregistrement. Le clic
    // restait sans effet, sans rien dire, tant que le serveur n'avait pas
    // répondu.
    property bool enregistrementEnCours: false
    property bool envoiApresEnregistrement: false
    readonly property bool envoiPossible: !occupe || (enregistrementEnCours && !envoiApresEnregistrement)
    readonly property string libelleEnvoi: envoiApresEnregistrement ? qsTr("Envoi en attente…")
                                         : envoiDiffere > 0 ? qsTr("Programmer") : qsTr("Envoyer")
    // Options d'envoi (menu « Options ») : importance 1 / 0 / -1,
    // accusés, heure d'envoi (secondes Unix, 0 : tout de suite).
    property int importance: 0
    property bool accuseRemise: false
    property bool confirmationLecture: false
    property real envoiDiffere: 0
    // S/MIME (0.8.0) : signer, chiffrer (pour chaque destinataire et pour
    // soi). Proposés quand le compte a un certificat ouvert.
    property bool signer: false
    property bool chiffrer: false
    // « Chiffrer » coché ou décoché à la main, ou imposé (réponse à un
    // message chiffré) : le chiffrement automatique ne s'en mêle plus.
    property bool chiffrerManuel: false
    readonly property string resumeOptions: {
        var t = []
        if (importance > 0) t.push(qsTr("Importance haute"))
        if (importance < 0) t.push(qsTr("Importance basse"))
        if (accuseRemise) t.push(qsTr("Accusé de réception"))
        if (confirmationLecture) t.push(qsTr("Confirmation de lecture"))
        if (envoiDiffere > 0) t.push(qsTr("Envoi %1").arg(fenetre.heureEnvoi(envoiDiffere)))
        if (signer) t.push(qsTr("Signé"))
        if (chiffrer) t.push(qsTr("Chiffré"))
        return t.join("  ·  ")
    }
    property string note: ""
    property bool noteErreur: false
    readonly property string titre: champObjet.text.length > 0 ? champObjet.text : qsTr("Nouveau message")

    /// Le champ « De » sur l'adresse du compte `compte`.
    function choisirCompte(compte) {
        var liste = fenetre.expediteursConnus
        for (var i = 0; i < liste.length; ++i) {
            if (liste[i].compte === compte) {
                choixCompte.currentIndex = i
                return
            }
        }
    }
    /// Le champ « De » sur `adresse`, si c'est l'une de celles du compte
    /// choisi ; sinon il ne bouge pas.
    function choisirExpediteur(adresse) {
        var c = compteChoisi()
        if (!c || !adresse)
            return
        var liste = fenetre.expediteursConnus
        for (var i = 0; i < liste.length; ++i) {
            if (liste[i].compte === c.compte && liste[i].adresse.toLowerCase() === adresse.toLowerCase()) {
                choixCompte.currentIndex = i
                return
            }
        }
    }
    /// L'adresse choisie dans « De » : { compte, adresse, compteAdresse }.
    function compteChoisi() {
        return fenetre.expediteursConnus[choixCompte.currentIndex] || null
    }

    function identiteChoisie() {
        return fenetre.identiteExpediteur(compteChoisi())
    }

    /// S/MIME (0.8.0) : le compte signe-t-il par défaut, avec un certificat
    /// ouvert ?
    function signerParDefaut() {
        var c = compteChoisi()
        return !!c && fenetre.signeParDefaut(c.adresse) && boite.cleSmime(c.compte).length > 0
    }

    /// Le compte chiffre-t-il d'office, avec un certificat ouvert ?
    function chiffrerParDefaut() {
        var c = compteChoisi()
        return !!c && fenetre.chiffreParDefaut(c.adresse) && boite.cleSmime(c.compte).length > 0
    }

    function destinataires() {
        return [champA.text, champCc.text, champCci.text].filter(function(t) { return t.trim().length > 0 }).join("; ")
    }

    /// Chiffrement d'office (choix de Manu du 04/11) : pour un compte qui
    /// chiffre par défaut, « Chiffrer » se coche quand chaque destinataire a
    /// un certificat, et se décoche sinon — le message part alors en clair.
    /// Un choix fait à la main l'emporte.
    function ajusterChiffrement() {
        if (chiffrerManuel || !chiffrerParDefaut())
            return
        var c = compteChoisi()
        var liste = destinataires()
        var manquants = ["?"]
        try { manquants = JSON.parse(boite.sansCertificat(c.compte, liste)) } catch (e) {}
        chiffrer = liste.length > 0 && manquants.length === 0
    }

    /// « Chiffrer » coché : dit tout de suite à qui le message ne pourrait pas
    /// partir chiffré, faute de certificat — plutôt qu'à l'envoi.
    function verifierChiffrement() {
        ajusterChiffrement()
        var c = compteChoisi()
        if (!chiffrer || !c) {
            if (noteErreur && note.indexOf(qsTr("Pas de certificat")) === 0)
                signaler("", false)
            return
        }
        var manquants = []
        try { manquants = JSON.parse(boite.sansCertificat(c.compte, destinataires())) } catch (e) {}
        if (boite.cleSmime(c.compte).length === 0)
            signaler(qsTr("Pas de certificat S/MIME ouvert pour ce compte : « Certificats S/MIME… », dans le menu du compte."), true)
        else if (manquants.length > 0)
            signaler(qsTr("Pas de certificat pour %1 : le message ne peut pas leur partir chiffré. Un message signé de leur part suffit à le recueillir.").arg(manquants.join(", ")), true)
        else if (noteErreur && note.indexOf(qsTr("Pas de certificat")) === 0)
            signaler("", false)
    }

    function pret() {
        chargement = true
        signer = signerParDefaut()
        var s = identiteChoisie().nouvelle
        if (s.html.length > 0) {
            // Signature avec images : elle exige la mise en forme.
            mef.poserTexte("\n\n")
            mef.insererHtml(2, s.html)
        } else {
            mef.poserTexte(s.signature.length > 0 ? "\n\n" + s.signature : "")
        }
        corpsRedaction.cursorPosition = 0
        chargement = false
        occupe = false
        modifie = false
        champA.forceActiveFocus()
    }

    function objetActuel() {
        return champObjet.text
    }

    /// HTML de la rédaction, tel qu'il partirait (scénarios d'essai).
    function htmlActuel() {
        return mef.html()
    }

    /// Insère une signature au curseur : `s` ({signature, html}), sinon celle
    /// de l'adresse choisie — des nouveaux messages, à défaut des réponses.
    function insererSignature(s) {
        if (!s) {
            var i = identiteChoisie()
            s = i.nouveaux ? i.nouvelle : i.reponse
        }
        if (s.html.length > 0) {
            mef.insererHtml(corpsRedaction.cursorPosition, s.html)
            return
        }
        if (s.signature.length === 0) {
            signaler(qsTr("Aucune signature pour ce compte : menu « Réglages », « Nom et signature… »."), true)
            return
        }
        mef.inserer(corpsRedaction.cursorPosition, s.signature)
    }

    /// « Signature » : une seule signature, elle s'insère ; plusieurs (0.6.18),
    /// le menu les propose, celle de l'adresse choisie en tête.
    function proposerSignatures(bouton) {
        var liste = fenetre.signaturesNommees()
        if (liste.length <= 1) {
            insererSignature()
            return
        }
        var i = identiteChoisie()
        var tete = i.nouveaux ? i.sigNouveaux : i.sigReponses
        liste = liste.slice().sort(function(a, b) { return (b.id === tete) - (a.id === tete) })
        menuSignatures.liste = liste
        menuSignatures.popup(bouton, 0, bouton.height)
    }

    /// Ajoute une colonne (à droite, `quoi` « colonne ») ou une ligne
    /// (dessous) au tableau du curseur, et y place le curseur (0.8.7) : la
    /// nouvelle case reprend la mise en forme de sa voisine.
    function ajouterAuTableau(quoi) {
        var p = quoi === "colonne" ? mef.ajouterColonne() : mef.ajouterLigne()
        if (p < 0)
            return false
        corpsRedaction.forceActiveFocus()
        corpsRedaction.cursorPosition = p
        modifie = true
        return true
    }

    // Menu « Tableau » : retirer la ligne, la colonne ou le tableau du
    // curseur (`quoi` : « ligne », « colonne », « tableau »).
    function supprimerDuTableau(quoi) {
        var p = quoi === "ligne" ? mef.supprimerLigne() : quoi === "colonne" ? mef.supprimerColonne() : mef.supprimerTableau()
        if (p < 0)
            return false
        corpsRedaction.forceActiveFocus()
        corpsRedaction.cursorPosition = p
        modifie = true
        return true
    }

    function insererTableau(lignes, colonnes) {
        var p = mef.insererTableau(lignes, colonnes)
        if (p < 0)
            return false
        corpsRedaction.forceActiveFocus()
        corpsRedaction.cursorPosition = p
        modifie = true
        return true
    }

    // Tab dans un tableau, comme dans Outlook : case suivante, ou précédente
    // (Maj+Tab) ; depuis la dernière case, une ligne de plus. Faux hors d'un
    // tableau : Tab y garde son effet.
    function tabulerTableau(arriere) {
        var avant = corpsRedaction.length
        var p = mef.caseVoisine(arriere)
        if (p < 0)
            return false
        corpsRedaction.cursorPosition = p
        if (corpsRedaction.length !== avant)
            modifie = true
        return true
    }

    function attendre(texte) {
        chargement = true
        occupe = true
        signaler(texte, false)
    }

    function signaler(texte, erreur) {
        note = texte
        noteErreur = erreur
    }

    /// Signature d'une rédaction pré-remplie : aucune pour un brouillon repris,
    /// celle des nouveaux messages pour un nouveau message (lien mailto:…),
    /// celle des réponses et transferts sinon.
    function signatureDeRemplissage(mode) {
        var i = identiteChoisie()
        if (mode === "brouillon")
            return { signature: "", html: "" }
        return mode === "nouveau" ? i.nouvelle : i.reponse
    }

    /// Pré-remplit la rédaction (réponse, transfert, brouillon repris).
    function remplir(p) {
        chargement = true
        // L'adresse d'abord : la signature se prend d'elle.
        choisirExpediteur(p.de || "")
        champA.text = p.a || ""
        champCc.text = p.cc || ""
        champCci.text = p.cci || ""
        champObjet.text = p.objet || ""
        if (p.html && p.html.length > 0) {
            mef.poserHtml(p.html)
            // Réponse ou transfert d'un message HTML : la signature entre les
            // deux lignes vides et le texte cité, comme en texte brut.
            var sH = signatureDeRemplissage(p.mode)
            if (sH.html.length > 0)
                mef.insererHtml(2, sH.html + "<p><br></p><p><br></p>")
            else if (sH.signature.length > 0)
                mef.inserer(2, sH.signature + "\n\n")
        } else {
            var s = signatureDeRemplissage(p.mode)
            if (s.html.length > 0) {
                // La signature entre les deux lignes vides et le texte cité.
                mef.poserTexte("\n\n" + (p.texte || ""))
                mef.insererHtml(2, s.html)
            } else {
                var signature = s.signature.length > 0 ? "\n\n" + s.signature : ""
                mef.poserTexte(signature + (p.texte || ""))
            }
        }
        brouillonUid = p.brouillonUid || 0
        brouillonChemin = p.brouillonChemin || ""
        // Rédaction gardée par une version d'avant la 0.6.24 : le compte
        // choisi, celui qui l'avait.
        brouillonCompte = p.brouillonCompte || (brouillonUid > 0 && compteChoisi() ? compteChoisi().compte : 0)
        importance = p.importance || 0
        accuseRemise = p.accuseRemise === true
        confirmationLecture = p.confirmationLecture === true
        envoiDiffere = p.envoiDiffere || 0
        signer = p.signer === true || (p.mode !== "brouillon" && signerParDefaut())
        chiffrer = p.chiffrer === true
        // Réponse à un message chiffré : chiffrée d'office, comme imposée.
        chiffrerManuel = p.chiffrerManuel === true || (p.mode !== "brouillon" && p.chiffrer === true)
        ajusterChiffrement()
        origineChemin = p.origineChemin || ""
        origineUid = p.origineUid || 0
        origineMode = p.origineMode || ""
        enReponseA = p.enReponseA || ""
        references = p.references || []
        var liste = []
        var chemins = p.pieces || []
        for (var i = 0; i < chemins.length; ++i) {
            var d = boite.decrireFichier(chemins[i])
            if (d.length > 0)
                liste.push(JSON.parse(d))
        }
        pieces = liste
        afficherCopies = champCc.text.length > 0 || champCci.text.length > 0
        chargement = false
        occupe = false
        modifie = false
        signaler("", false)
        if (champA.text.length === 0) {
            champA.forceActiveFocus()
        } else {
            corpsRedaction.forceActiveFocus()
            corpsRedaction.cursorPosition = 0
        }
    }

    /// Texte d'un message préparé par un autre logiciel (cf.
    /// Main.redigerExterne) : en tête du corps, au-dessus de la signature que
    /// `remplir` vient de poser.
    function placerTexte(texte) {
        if (!texte || texte.length === 0)
            return
        chargement = true
        mef.inserer(0, texte.replace(/\r\n/g, "\n"))
        chargement = false
        modifie = false
    }

    function contenu() {
        var c = compteChoisi()
        return {
            jeton: jeton, de: c ? c.adresse : "", nom: identiteChoisie().nom,
            a: champA.text, cc: champCc.text, cci: champCci.text,
            objet: champObjet.text, texte: mef.texte(), html: mef.html(),
            pieces: pieces.map(function(f) { return f.chemin }),
            enReponseA: enReponseA, references: references, brouillonUid: brouillonUid,
            brouillonChemin: brouillonChemin, brouillonCompte: brouillonCompte,
            origineChemin: origineChemin, origineUid: origineUid, origineMode: origineMode,
            importance: importance, accuseRemise: accuseRemise,
            confirmationLecture: confirmationLecture, envoiDiffere: Math.round(envoiDiffere),
            signer: signer, chiffrer: chiffrer, chiffrerManuel: chiffrerManuel
        }
    }

    function ajouterFichiers(urls) {
        var liste = pieces.slice()
        for (var i = 0; i < urls.length; ++i) {
            var d = boite.decrireFichier(urls[i].toString())
            if (d.length === 0)
                continue
            var f = JSON.parse(d)
            if (!liste.some(function(x) { return x.chemin === f.chemin }))
                liste.push(f)
        }
        if (liste.length !== pieces.length) {
            pieces = liste
            modifie = true
        }
    }

    /// Images dans le corps — collées, ou glissées sur le corps (demande
    /// du mainteneur, 08/10). Elles exigent la mise en forme ; l'envoi les
    /// intègre au message (`cid:`), copiées parmi les images collées du
    /// profil. Larges, elles s'affichent sur 800 pixels.
    function insererImages(urls) {
        if (urls.length === 0)
            return false
        for (var i = 0; i < urls.length; ++i)
            mef.insererImage(urls[i], 800)
        modifie = true
        return true
    }

    /// Ctrl+V : une image seule du presse-papier (capture d'écran) ou des
    /// images copiées dans l'explorateur entrent dans le corps ; d'autres
    /// fichiers copiés sont joints. Rien de tel : le collage ordinaire.
    /// Fichiers sans chemin (0.8.4) : ceux que le bureau à distance apporte du
    /// poste local dans une session RDS, ou qu'un autre logiciel copie, sont
    /// d'abord écrits sur le disque, puis traités de même.
    function collerImage() {
        var url = pressePapier.enregistrerImage(boite.dossierImagesCollees())
        if (url.length > 0)
            return insererImages([url])
        var fichiers = pressePapier.fichiers()
        if (fichiers.length === 0)
            fichiers = pressePapier.fichiersVirtuels(boite.dossierPiecesCollees())
        if (fichiers.length === 0)
            return false
        var images = [], autres = []
        for (var i = 0; i < fichiers.length; ++i) {
            var copie = boite.importerImage(fichiers[i])
            if (copie.length > 0)
                images.push(copie)
            else
                autres.push(fichiers[i])
        }
        insererImages(images)
        if (autres.length > 0)
            ajouterFichiers(autres)
        return true
    }

    /// « Coller en pièce jointe » (0.8.4) : tout ce que le presse-papier porte
    /// de fichiers, ou son image seule, est joint — rien n'entre dans le corps.
    function collerPieces() {
        var fichiers = pressePapier.fichiers()
        if (fichiers.length === 0)
            fichiers = pressePapier.fichiersVirtuels(boite.dossierPiecesCollees())
        if (fichiers.length === 0) {
            var image = pressePapier.enregistrerImage(boite.dossierPiecesCollees())
            if (image.length > 0)
                fichiers = [image]
        }
        if (fichiers.length === 0)
            return false
        ajouterFichiers(fichiers)
        return true
    }

    /// Majuscule en début de phrase (0.6.12, demande d'une utilisatrice) : la
    /// minuscule frappée au début d'une phrase passe en capitale (cf.
    /// MiseEnForme.debutDePhrase) ; Ctrl+Z aussitôt après la rend minuscule,
    /// comme dans Outlook. Pas sous Android, où le clavier s'en charge. Rend
    /// vrai si la touche est traitée.
    property int positionMajuscule: -1
    function majuscule(ev) {
        if (Qt.platform.os === "android" || !reglages.majusculeAuto)
            return false
        var c = corpsRedaction
        if (ev.matches(StandardKey.Undo)) {
            var p = positionMajuscule
            positionMajuscule = -1
            if (p < 0 || c.cursorPosition !== p + 1 || c.selectionStart !== c.selectionEnd)
                return false
            mef.remplacerCaractere(p, c.getText(p, p + 1).toLowerCase())
            c.cursorPosition = p + 1
            return true
        }
        positionMajuscule = -1
        if (ev.text.length !== 1 || (ev.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier)))
            return false
        var capitale = ev.text.toUpperCase()
        if (capitale === ev.text || capitale.length !== 1 || c.selectionStart !== c.selectionEnd
                || !mef.debutDePhrase(c.cursorPosition))
            return false
        var position = c.cursorPosition
        mef.inserer(position, capitale)
        c.cursorPosition = position + 1
        positionMajuscule = position
        return true
    }

    /// Ouvre une pièce jointe avant l'envoi, pour la vérifier (0.6.9, demande
    /// d'une utilisatrice) : comme à la lecture, avec le logiciel retenu pour son
    /// type, à défaut celui du système. Un programme ou un script ne s'ouvre
    /// pas.
    /// Copie une pièce de la rédaction (0.6.45) : collée (Ctrl+V) dans une
    /// autre rédaction, ou dans l'explorateur.
    function copierPiece(p) {
        if (pressePapier.deposerFichiers([p.chemin]))
            signaler(qsTr("%1 copiée : collez-la (Ctrl+V) dans un autre message.").arg(p.nom), false)
        else
            signaler(qsTr("%1 n'a pas pu être copiée.").arg(p.nom), true)
    }

    function ouvrirPiece(p) {
        if (p.risquee) {
            signaler(qsTr("Programme ou script : %1 ne s'ouvre pas depuis MMail.").arg(p.nom), true)
            return
        }
        var programme = Qt.platform.os === "android" ? "" : fenetre.logicielPour(p.nom)
        if (programme.length > 0 && lanceur.lancer(programme, p.chemin))
            signaler(qsTr("Ouverture de %1 avec %2…").arg(p.nom).arg(lanceur.nom(programme)), false)
        else if (lanceur.ouvrir(p.chemin))
            signaler(qsTr("Ouverture de %1…").arg(p.nom), false)
        else
            signaler(qsTr("Aucun logiciel n'a pu ouvrir %1.").arg(p.nom), true)
    }

    function retirerPiece(i) {
        var liste = pieces.slice()
        liste.splice(i, 1)
        pieces = liste
        modifie = true
    }

    function envoyer(sansObjet) {
        // Occupé à enregistrer le brouillon : l'envoi attendra la fin (#178).
        // Occupé à autre chose (préparation, envoi déjà lancé) : rien.
        if (occupe && (!enregistrementEnCours || envoiApresEnregistrement))
            return
        var c = compteChoisi()
        if (!c) {
            signaler(qsTr("Aucun compte pour envoyer ce message."), true)
            return
        }
        if ((champA.text + champCc.text + champCci.text).trim().length === 0) {
            signaler(qsTr("Indiquez au moins un destinataire."), true)
            champA.forceActiveFocus()
            return
        }
        // Un destinataire tapé puis « Envoyer » aussitôt : le champ n'a pas
        // perdu le focus, le chiffrement d'office se règle ici.
        ajusterChiffrement()
        if (champObjet.text.trim().length === 0 && !sansObjet) {
            dlgSansObjet.open()
            return
        }
        if (occupe) {
            envoiApresEnregistrement = true
            signaler(qsTr("Envoi dès la fin de l'enregistrement du brouillon…"), false)
            return
        }
        if (envoiDiffere > 0 && envoiDiffere * 1000 <= Date.now())
            envoiDiffere = 0
        occupe = true
        signaler(envoiDiffere > 0 ? qsTr("Mise en attente…") : qsTr("Envoi…"), false)
        // La fenêtre se ferme tout de suite (0.6.22, remarque d'un
        // utilisateur) : on peut écrire le message suivant pendant que celui-ci
        // part. Rien ne se perd — la rédaction reste en mémoire, et sur le
        // poste si MMail se ferme avant l'issue — et rien ne repart seul :
        // en échec, la fenêtre revient avec le motif, et c'est l'utilisateur
        // qui renvoie.
        enEnvoi = true
        garder(true)
        conteneur.cacherRedaction()
        fenetre.majEnvois()
        if (!boite.envoyerMessage(c.compte, JSON.stringify(contenu())))
            echouer(boite.erreur.length > 0 ? boite.erreur : qsTr("Envoi impossible."))
    }

    /// Le message n'est pas parti faute de réseau (0.6.34) : il attend, caché,
    /// le retour du réseau ; rien n'est perdu si MMail se ferme d'ici là.
    function mettreEnAttente(message) {
        occupe = false
        enEnvoi = false
        enAttente = true
        fenetre.fermetureApresEnvoi = false
        garder(true)
        fenetre.majEnvois()
        var objet = champObjet.text.trim()
        fenetre.annoncer(objet.length > 0
                         ? qsTr("Hors connexion : « %1 » partira au retour du réseau.").arg(objet)
                         : qsTr("Hors connexion : le message partira au retour du réseau."), false)
        signaler(message, false)
    }

    /// Nouvel essai d'un message en attente du réseau.
    function renvoyer() {
        if (!enAttente || occupe)
            return
        enAttente = false
        envoyer(true)
    }

    /// Sort le message de la boîte d'envoi : sa fenêtre revient, il ne
    /// repart plus seul.
    function sortirDeLAttente() {
        if (!enAttente)
            return
        enAttente = false
        conteneur.montrerRedaction()
        fenetre.majEnvois()
        garder(true)
        signaler(qsTr("Envoi suspendu : le message ne repartira qu'à « Envoyer »."), false)
    }

    /// Relit l'orthographe de tout le corps : un mot ajouté au dictionnaire.
    function rafraichirOrthographe() {
        correcteurCorps.rafraichir()
    }

    /// `auto` : enregistrement périodique, et non demandé.
    function enregistrer(auto) {
        if (occupe)
            return
        var c = compteChoisi()
        if (!c)
            return
        occupe = true
        enregistrementEnCours = true
        enregistrementAuto = auto === true
        empreinteEnregistree = empreinte()
        signaler(qsTr("Enregistrement du brouillon…"), false)
        if (!boite.enregistrerBrouillon(c.compte, JSON.stringify(contenu())))
            echouer(boite.erreur.length > 0 ? boite.erreur : qsTr("Enregistrement impossible."))
    }

    /// Le brouillon laissé sur un autre compte par un changement de « De »
    /// part à la corbeille de ce compte, une fois remplacé sur `compte` par un
    /// brouillon ou un envoi (0.6.24).
    function retirerAncienBrouillon(compte) {
        if (brouillonUid > 0 && brouillonCompte > 0 && brouillonCompte !== compte && brouillonChemin.length > 0)
            boite.supprimerDans(brouillonCompte, brouillonChemin, String(brouillonUid))
    }

    function brouillonEnregistre(uid, compte, chemin) {
        retirerAncienBrouillon(compte)
        brouillonUid = uid
        brouillonCompte = compte
        brouillonChemin = chemin
        occupe = false
        enregistrementEnCours = false
        enregistrementAuto = false
        // Ce qui a été tapé pendant l'enregistrement reste à enregistrer.
        modifie = empreinte() !== empreinteEnregistree
        if (!modifie)
            oublierGarde()
        if (envoiApresEnregistrement) {
            // « Envoyer » cliqué pendant l'enregistrement (#178) : le message
            // part tel qu'il est maintenant, et remplace le brouillon tout juste
            // enregistré.
            envoiApresEnregistrement = false
            fermerApresEnregistrement = false
            envoyer(true)
            return
        }
        signaler(qsTr("Brouillon enregistré à %1.").arg(Qt.formatTime(new Date(), "hh:mm")), false)
        if (fermerApresEnregistrement) {
            // Du texte tapé pendant l'enregistrement serait perdu à la
            // fermeture : il part d'abord, la fenêtre se ferme ensuite.
            if (modifie)
                enregistrer()
            else
                conteneur.fermerRedaction()
        }
    }

    function echouer(message) {
        occupe = false
        chargement = false
        fermerApresEnregistrement = false
        enregistrementEnCours = false
        if (envoiApresEnregistrement && !enEnvoi) {
            // L'enregistrement a échoué, l'envoi demandé pendant celui-ci part
            // quand même (#178) : s'il ne peut pas partir, il le dira lui-même.
            envoiApresEnregistrement = false
            enregistrementAuto = false
            garder()
            envoyer(true)
            return
        }
        envoiApresEnregistrement = false
        if (enEnvoi) {
            // Pas parti : la rédaction revient telle qu'envoyée, et MMail
            // ne se ferme pas sans elle.
            enEnvoi = false
            fenetre.fermetureApresEnvoi = false
            conteneur.montrerRedaction()
            fenetre.majEnvois()
            garder(true)
        }
        if (enregistrementAuto) {
            // Hors ligne, serveur injoignable : la rédaction reste
            // gardée sur le poste, ce n'est pas une erreur à traiter.
            enregistrementAuto = false
            garder()
            signaler(qsTr("Brouillon non enregistré sur le serveur (%1) ; il reste gardé sur ce poste.").arg(message), false)
            return
        }
        signaler(message, true)
    }

    /// Ce qui distingue deux états de la rédaction.
    function empreinte() {
        var c = contenu()
        delete c.jeton
        delete c.brouillonUid
        delete c.brouillonChemin
        delete c.brouillonCompte
        return JSON.stringify(c)
    }

    /// Écrit l'état de la rédaction sur le poste, s'il a changé depuis
    /// la dernière écriture. `toujours` : même sans modification — une
    /// réponse envoyée telle quelle doit survivre à une fermeture en plein
    /// envoi.
    function garder(toujours) {
        if ((!modifie && toujours !== true) || chargement || idGarde.length === 0)
            return
        var c = compteChoisi()
        // `enEnvoi` : MMail fermé avant l'issue, la reprise prévient que le
        // message a pu partir.
        var etat = JSON.stringify({ compte: c ? c.compte : 0, miseEnForme: miseEnForme, enEnvoi: enEnvoi,
                                    enAttente: enAttente, contenu: contenu() })
        if (etat !== etatGarde && boite.garderRedaction(idGarde, etat))
            etatGarde = etat
    }

    /// La rédaction a trouvé une issue : rien à reprendre.
    function oublierGarde() {
        if (idGarde.length > 0)
            boite.oublierRedactionGardee(idGarde)
        etatGarde = ""
    }

    // Sur le poste toutes les 10 s, tant que la rédaction a changé.
    Timer {
        interval: 10000
        repeat: true
        running: true
        onTriggered: redac.garder()
    }
    // Sur le serveur : 30 s après la première frappe, de sorte que le
    // brouillon paraisse dans son dossier pendant la rédaction, puis
    // une minute après chaque reprise de la frappe. La minuterie part
    // avec la modification et s'arrête une fois le brouillon à jour ;
    // un enregistrement manqué (hors ligne) se retente au tour suivant.
    Timer {
        id: minuterieBrouillon
        interval: redac.brouillonUid > 0 ? 60000 : 30000
        repeat: true
        running: redac.modifie && !redac.chargement
        onTriggered: if (!redac.occupe) redac.enregistrer(true)
    }

    // ---- adresses proposées à la saisie
    // Temporisées : chaque frappe interrogeait l'index, sur le fil de
    // l'interface ; on attend que la saisie marque une pause.
    Timer {
        id: minuterieProposer
        interval: 150
        property var champ: null
        onTriggered: if (champ) redac.proposerMaintenant(champ)
    }
    function proposer(champ) {
        minuterieProposer.champ = champ
        minuterieProposer.restart()
    }
    function proposerMaintenant(champ) {
        var avant = champ.text.substring(0, champ.cursorPosition)
        var coupure = Math.max(avant.lastIndexOf(","), avant.lastIndexOf(";"))
        var morceau = avant.substring(coupure + 1).trim()
        if (morceau.length < 2) {
            suggestions.close()
            return
        }
        var liste = JSON.parse(boite.adressesConnues(morceau))
        if (liste.length === 0) {
            suggestions.close()
            return
        }
        suggestions.champ = champ
        suggestions.liste = liste
        vueSuggestions.currentIndex = 0
        if (!suggestions.opened)
            suggestions.open()
    }

    function affichable(s) {
        if (!s.nom || s.nom.toLowerCase() === s.adresse.toLowerCase())
            return s.adresse
        var nom = s.nom.replace(/"/g, "")
        return /[,;<>]/.test(nom) ? "\"" + nom + "\" <" + s.adresse + ">" : nom + " <" + s.adresse + ">"
    }

    function accepterSuggestion(i) {
        var champ = suggestions.champ
        var s = suggestions.liste[i]
        suggestions.close()
        if (!champ || !s)
            return
        var avant = champ.text.substring(0, champ.cursorPosition)
        var apres = champ.text.substring(champ.cursorPosition).replace(/^[^,;]*[,;]?\s*/, "")
        var coupure = Math.max(avant.lastIndexOf(","), avant.lastIndexOf(";"))
        var tete = avant.substring(0, coupure + 1)
        var nouveau = (tete.length > 0 ? tete + " " : "") + affichable(s) + "; "
        champ.text = nouveau + apres
        champ.cursorPosition = nouveau.length
        modifie = true
    }

    /// Flèches, Entrée, Tab et Échap pilotent la liste quand elle est ouverte.
    function toucheAdresse(ev) {
        if (!suggestions.opened)
            return
        if (ev.key === Qt.Key_Down) {
            vueSuggestions.incrementCurrentIndex()
        } else if (ev.key === Qt.Key_Up) {
            vueSuggestions.decrementCurrentIndex()
        } else if (ev.key === Qt.Key_Return || ev.key === Qt.Key_Enter || ev.key === Qt.Key_Tab) {
            accepterSuggestion(vueSuggestions.currentIndex)
        } else if (ev.key === Qt.Key_Escape) {
            suggestions.close()
        } else {
            return
        }
        ev.accepted = true
    }

    function collerEnPiece() {
        if (!collerPieces())
            signaler(qsTr("Rien à joindre dans le presse-papier : copiez d'abord un fichier."), true)
    }

    function demanderFermeture() {
        if (!modifie || fermetureConfirmee) {
            conteneur.fermerRedaction()
            return
        }
        dlgFermer.open()
    }

    header: ToolBar {
        RowLayout {
            objectName: "barreRedaction"
            anchors.fill: parent
            anchors.leftMargin: 6
            anchors.rightMargin: 6
            // Un bouton ne se comprime pas sous sa largeur : c'est le texte de
            // la note qui cède la place.
            // Pendant l'enregistrement du brouillon, « Envoyer » reste
            // cliquable : l'envoi attend la fin, le bouton le dit (#178).
            ToolButton {
                objectName: "boutonEnvoyer"
                visible: !redac.barreCompacte
                text: redac.libelleEnvoi
                font.bold: true
                enabled: redac.envoiPossible
                Layout.minimumWidth: implicitWidth
                onClicked: redac.envoyer(false)
            }
            BoutonIcone {
                objectName: "boutonEnvoyer"
                visible: redac.barreCompacte
                text: redac.libelleEnvoi
                dessin: redac.envoiDiffere > 0 ? redac.dessinerHorloge : redac.dessinerEnvoi
                enabled: redac.envoiPossible
                Layout.minimumWidth: implicitWidth
                onClicked: redac.envoyer(false)
            }
            ToolButton {
                text: qsTr("Enregistrer")
                visible: !redac.barreCompacte
                enabled: !redac.occupe
                Layout.minimumWidth: implicitWidth
                onClicked: redac.enregistrer()
            }
            ToolButton {
                text: qsTr("Joindre…")
                visible: !redac.barreCompacte
                enabled: !redac.occupe
                Layout.minimumWidth: implicitWidth
                onClicked: choixFichiers.open()
            }
            BoutonIcone {
                visible: redac.barreCompacte
                text: qsTr("Joindre…")
                dessin: fenetre.dessinerTrombone
                largeurDessin: 13
                hauteurDessin: 21
                enabled: !redac.occupe
                Layout.minimumWidth: implicitWidth
                onClicked: choixFichiers.open()
            }
            // 0.8.4 : ce qui est copié — fichiers de l'explorateur, du poste
            // local par le bureau à distance, image — devient pièce jointe,
            // sans l'enregistrer d'abord.
            ToolButton {
                objectName: "boutonCollerPiece"
                text: qsTr("Coller en pièce jointe")
                visible: !redac.barreCompacte
                enabled: !redac.occupe
                Layout.minimumWidth: implicitWidth
                onClicked: redac.collerEnPiece()
            }
            ToolButton {
                text: qsTr("Cc / Cci")
                visible: !redac.barreCompacte
                checkable: true
                checked: redac.afficherCopies
                Layout.minimumWidth: implicitWidth
                onToggled: redac.afficherCopies = checked
            }
            ToolButton {
                id: boutonOptions
                objectName: "boutonOptions"
                visible: !redac.barreCompacte
                text: qsTr("Options ▾")
                Layout.minimumWidth: implicitWidth
                onClicked: menuOptions.popup(boutonOptions, 0, boutonOptions.height)
            }
            BoutonIcone {
                id: boutonOptionsIcone
                objectName: "boutonOptions"
                visible: redac.barreCompacte
                text: qsTr("Options")
                dessin: redac.dessinerMenu
                Layout.minimumWidth: implicitWidth
                onClicked: menuOptions.popup(boutonOptionsIcone, 0, boutonOptionsIcone.height)
            }
            // Un enregistrement en cours se voit (#178) : l'indicateur tourne,
            // la note passe en plein.
            BusyIndicator {
                objectName: "indicateurEnregistrement"
                running: redac.enregistrementEnCours
                visible: running
                implicitWidth: 20
                implicitHeight: 20
                Layout.preferredWidth: 20
                Layout.preferredHeight: 20
            }
            Label {
                objectName: "noteRedaction"
                text: redac.note
                color: redac.noteErreur ? fenetre.couleurAlerte : fenetre.palette.windowText
                opacity: redac.noteErreur || redac.enregistrementEnCours ? 1 : 0.75
                elide: Text.ElideRight
                Layout.fillWidth: true
                // Sa largeur est ce qui reste : un message long ne pousse pas
                // les boutons.
                Layout.preferredWidth: 0
                Layout.minimumWidth: 0
                horizontalAlignment: Text.AlignRight
            }
            ToolButton {
                objectName: "boutonFermer"
                visible: !redac.barreCompacte
                text: qsTr("Fermer")
                Layout.minimumWidth: implicitWidth
                onClicked: redac.demanderFermeture()
            }
            BoutonIcone {
                objectName: "boutonFermer"
                visible: redac.barreCompacte
                text: qsTr("Fermer")
                dessin: redac.dessinerFermer
                largeurDessin: 18
                hauteurDessin: 18
                Layout.minimumWidth: implicitWidth
                onClicked: redac.demanderFermeture()
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        GridLayout {
            columns: 2
            columnSpacing: 8
            rowSpacing: 4
            Layout.fillWidth: true
            enabled: !redac.chargement

            Label { text: qsTr("De :") }
            ComboBox {
                id: choixCompte
                model: fenetre.expediteursConnus
                displayText: currentIndex >= 0 && fenetre.expediteursConnus[currentIndex]
                             ? fenetre.expediteursConnus[currentIndex].adresse : ""
                delegate: ItemDelegate {
                    required property var modelData
                    width: ListView.view ? ListView.view.width : implicitWidth
                    text: modelData.adresse
                }
                Layout.fillWidth: true
                onActivated: { redac.modifie = true; redac.ajusterChiffrement() }
            }
            Label { text: qsTr("À :") }
            TextField {
                id: champA
                objectName: "champA"
                MenuSaisie {}
                onTextEdited: {
                    redac.modifie = true
                    redac.proposer(champA)
                }
                Keys.onPressed: function(ev) { redac.toucheAdresse(ev) }
                onActiveFocusChanged: {
                    if (!activeFocus && suggestions.champ === champA)
                        suggestions.close()
                    if (!activeFocus)
                        redac.verifierChiffrement()
                }
                placeholderText: qsTr("nom@exemple.fr ; autre@exemple.fr")
                inputMethodHints: Qt.ImhEmailCharactersOnly | Qt.ImhNoAutoUppercase
                Layout.fillWidth: true
            }
            Label { text: qsTr("Cc :"); visible: redac.afficherCopies }
            TextField {
                id: champCc
                MenuSaisie {}
                onTextEdited: {
                    redac.modifie = true
                    redac.proposer(champCc)
                }
                Keys.onPressed: function(ev) { redac.toucheAdresse(ev) }
                onActiveFocusChanged: {
                    if (!activeFocus && suggestions.champ === champCc)
                        suggestions.close()
                    if (!activeFocus)
                        redac.verifierChiffrement()
                }
                visible: redac.afficherCopies
                inputMethodHints: Qt.ImhEmailCharactersOnly | Qt.ImhNoAutoUppercase
                Layout.fillWidth: true
            }
            Label { text: qsTr("Cci :"); visible: redac.afficherCopies }
            TextField {
                id: champCci
                MenuSaisie {}
                onTextEdited: {
                    redac.modifie = true
                    redac.proposer(champCci)
                }
                Keys.onPressed: function(ev) { redac.toucheAdresse(ev) }
                onActiveFocusChanged: {
                    if (!activeFocus && suggestions.champ === champCci)
                        suggestions.close()
                    if (!activeFocus)
                        redac.verifierChiffrement()
                }
                visible: redac.afficherCopies
                inputMethodHints: Qt.ImhEmailCharactersOnly | Qt.ImhNoAutoUppercase
                Layout.fillWidth: true
            }
            Label { text: qsTr("Objet :") }
            TextField {
                id: champObjet
                objectName: "champObjet"
                MenuSaisie {}
                Layout.fillWidth: true
                onTextEdited: redac.modifie = true
            }
        }

        // Options d'envoi choisies, rappelées en clair.
        Label {
            Layout.fillWidth: true
            visible: redac.resumeOptions.length > 0
            text: redac.resumeOptions
            color: redac.importance > 0 ? fenetre.couleurAlerte : fenetre.palette.windowText
            elide: Text.ElideRight
        }

        // Mise en forme : les boutons ne prennent pas le focus, pour que
        // la sélection du texte reste celle sur laquelle ils agissent.
        RowLayout {
            Layout.fillWidth: true
            spacing: 2
            Flow {
                id: barreMiseEnForme
                objectName: "barreMiseEnForme"
                // Largeur prise sur la place libre, pas sur le contenu : la
                // barre va à la ligne dans une fenêtre étroite (0.8.7).
                Layout.fillWidth: true
                Layout.preferredWidth: 0
                spacing: 2
                // Police et taille (0.8.7) : celles du texte sous le curseur ;
                // rien de posé, le message part en Arial 11.
                ComboBox {
                    id: choixPolice
                    objectName: "choixPolice"
                    visible: !fenetre.tactile
                    focusPolicy: Qt.NoFocus
                    width: 150
                    model: ["Arial", "Calibri", "Cambria", "Courier New", "Georgia", "Segoe UI", "Tahoma",
                            "Times New Roman", "Trebuchet MS", "Verdana"]
                    displayText: mef.police.length > 0 ? mef.police : "Arial"
                    onActivated: function(i) { mef.poserPolice(model[i]); redac.modifie = true; corpsRedaction.forceActiveFocus() }
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Police")
                }
                ComboBox {
                    id: choixTaille
                    objectName: "choixTaille"
                    visible: !fenetre.tactile
                    focusPolicy: Qt.NoFocus
                    width: 64
                    model: [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36]
                    displayText: String(mef.taille > 0 ? Math.round(mef.taille * 10) / 10 : 11)
                    onActivated: function(i) { mef.poserTaille(model[i]); redac.modifie = true; corpsRedaction.forceActiveFocus() }
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Taille, en points")
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("G")
                    font.bold: true
                    checkable: true
                    checked: mef.gras
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.basculerGras()
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Gras (Ctrl+G)")
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("I")
                    font.italic: true
                    checkable: true
                    checked: mef.italique
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.basculerItalique()
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Italique (Ctrl+I)")
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("S")
                    font.underline: true
                    checkable: true
                    checked: mef.souligne
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.basculerSouligne()
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Souligné (Ctrl+U)")
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("• Liste")
                    checkable: true
                    checked: mef.puces
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.basculerListe(false)
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("1. Liste")
                    checkable: true
                    checked: mef.numeros
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.basculerListe(true)
                }
                // Couleur du texte et surlignage (0.8.7) : le trait sous la lettre
                // montre celle du texte sous le curseur.
                ToolButton {
                    id: boutonCouleur
                    objectName: "boutonCouleur"
                    visible: !fenetre.tactile
                    text: "A"
                    font.bold: true
                    focusPolicy: Qt.NoFocus
                    onClicked: paletteCouleurs.ouvrir("texte", boutonCouleur)
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Couleur du texte")
                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 5
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 14
                        height: 3
                        color: mef.couleur.length > 0 ? mef.couleur : corpsRedaction.color
                    }
                }
                ToolButton {
                    id: boutonSurlignage
                    objectName: "boutonSurlignage"
                    visible: !fenetre.tactile
                    text: "ab"
                    focusPolicy: Qt.NoFocus
                    onClicked: paletteCouleurs.ouvrir("surlignage", boutonSurlignage)
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Surlignage")
                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 5
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: 14
                        height: 3
                        color: mef.surlignage.length > 0 ? mef.surlignage : "#ffff00"
                    }
                }
                // Alignement et retrait des paragraphes (0.8.7), en un menu.
                ToolButton {
                    id: boutonParagraphe
                    objectName: "boutonParagraphe"
                    visible: !fenetre.tactile
                    text: qsTr("Paragraphe ▾")
                    focusPolicy: Qt.NoFocus
                    onClicked: menuParagraphe.popup(boutonParagraphe, 0, boutonParagraphe.height)
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("Lien…")
                    focusPolicy: Qt.NoFocus
                    onClicked: dlgAdresseLien.open()
                }
                // Insérer un tableau ; dans un tableau, en retirer une ligne,
                // une colonne, ou le tableau entier.
                ToolButton {
                    id: boutonTableau
                    objectName: "boutonTableau"
                    visible: !fenetre.tactile
                    text: qsTr("Tableau ▾")
                    focusPolicy: Qt.NoFocus
                    onClicked: menuTableau.popup(boutonTableau, 0, boutonTableau.height)
                }
                // Dans un tableau (0.8.7) : qui répond dans un tableau cité écrit
                // à la suite de la ligne, dans une colonne de plus.
                ToolButton {
                    objectName: "boutonColonne"
                    visible: mef.dansTableau && !fenetre.tactile
                    text: qsTr("+ Colonne")
                    focusPolicy: Qt.NoFocus
                    onClicked: redac.ajouterAuTableau("colonne")
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Ajouter une colonne à droite, à la mise en forme de sa voisine")
                }
                ToolButton {
                    objectName: "boutonLigne"
                    visible: mef.dansTableau && !fenetre.tactile
                    text: qsTr("+ Ligne")
                    focusPolicy: Qt.NoFocus
                    onClicked: redac.ajouterAuTableau("ligne")
                    ToolTip.visible: hovered
                    ToolTip.text: qsTr("Ajouter une ligne dessous, à la mise en forme de celle du dessus")
                }
                ToolButton {
                    visible: redac.miseEnForme && !fenetre.tactile
                    text: qsTr("Effacer la mise en forme")
                    focusPolicy: Qt.NoFocus
                    onClicked: mef.effacerMiseEnForme()
                }
            }
            ToolButton {
                id: boutonSignature
                text: qsTr("Signature")
                focusPolicy: Qt.NoFocus
                onClicked: redac.proposerSignatures(boutonSignature)
            }
            Menu {
                id: menuSignatures
                property var liste: []
                Instantiator {
                    model: menuSignatures.liste
                    delegate: MenuItem {
                        required property var modelData
                        text: modelData.nom
                        onTriggered: redac.insererSignature({ signature: modelData.signature || "",
                                                              html: modelData.html || "" })
                    }
                    onObjectAdded: function(i, o) { menuSignatures.insertItem(i, o) }
                    onObjectRemoved: function(i, o) { menuSignatures.removeItem(o) }
                }
            }
        }

        // Fichiers joints, chacun retirable.
        Flow {
            Layout.fillWidth: true
            spacing: 6
            visible: redac.pieces.length > 0
            Repeater {
                model: redac.pieces
                delegate: Rectangle {
                    id: puce
                    required property var modelData
                    required property int index
                    radius: 4
                    color: fenetre.palette.base
                    border.color: fenetre.palette.mid
                    width: lignePiece.implicitWidth + 8
                    height: lignePiece.implicitHeight + 4
                    // Glissée vers une autre rédaction, ou l'explorateur ;
                    // copiée par Ctrl+C ou par son menu (0.6.45).
                    Drag.dragType: Drag.Automatic
                    Drag.supportedActions: Qt.CopyAction
                    Drag.mimeData: ({ "text/uri-list": pressePapier.adresseFichier(puce.modelData.chemin) })
                    Drag.active: glisserPuce.active
                    DragHandler {
                        id: glisserPuce
                        target: null
                        enabled: Qt.platform.os !== "android"
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                    }
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
                        enabled: Qt.platform.os !== "android"
                        onTapped: menuPuce.popup()
                    }
                    Menu {
                        id: menuPuce
                        onAboutToShow: width = fenetre.largeurMenu(menuPuce)
                        EntreeMenu {
                            text: qsTr("Ouvrir")
                            enabled: !puce.modelData.risquee
                            onTriggered: redac.ouvrirPiece(puce.modelData)
                        }
                        EntreeMenu {
                            text: qsTr("Copier")
                            raccourci: qsTr("Ctrl+C")
                            onTriggered: redac.copierPiece(puce.modelData)
                        }
                        EntreeMenu {
                            text: qsTr("Retirer")
                            enabled: !redac.occupe
                            onTriggered: redac.retirerPiece(puce.index)
                        }
                    }
                    RowLayout {
                        id: lignePiece
                        anchors.centerIn: parent
                        spacing: 2
                        // Un clic l'ouvre, pour vérifier la pièce avant l'envoi.
                        ToolButton {
                            text: modelData.nom + "  (" + fenetre.tailleLisible(modelData.taille) + ")"
                            Layout.leftMargin: 2
                            Keys.onPressed: function(ev) {
                                if (ev.matches(StandardKey.Copy)) {
                                    redac.copierPiece(puce.modelData)
                                    ev.accepted = true
                                }
                            }
                            onClicked: redac.ouvrirPiece(modelData)
                            ToolTip.visible: hovered
                            ToolTip.delay: 500
                            ToolTip.text: modelData.risquee
                                          ? qsTr("Programme ou script : il ne s'ouvre pas depuis MMail.")
                                          : qsTr("Ouvrir, pour vérifier la pièce avant l'envoi")
                        }
                        ToolButton {
                            text: "×"
                            enabled: !redac.occupe
                            onClicked: redac.retirerPiece(index)
                        }
                    }
                }
            }
        }

        ScrollView {
            id: defilementCorps
            Layout.fillWidth: true
            Layout.fillHeight: true
            ScrollBar.vertical.policy: ScrollBar.vertical.size < 1 ? ScrollBar.AlwaysOn : ScrollBar.AsNeeded
            rightPadding: ScrollBar.vertical.width
            // Au doigt (retour du mainteneur du 18/10 : « l'affichage bouge, impossible
            // de sélectionner correctement un mot ») : tant qu'un choix de texte
            // est en cours, le corps ne défile plus — tirer les poignées d'Android
            // étend le choix au lieu de faire défiler.
            Binding {
                target: defilementCorps.contentItem
                property: "interactive"
                value: !(fenetre.tactile && corpsRedaction.selectedText.length > 0)
            }
            TextArea {
                id: corpsRedaction
                // « Coller » colle aussi une image ou des fichiers, comme Ctrl+V ;
                // sur un mot souligné, ses suggestions (0.6.36).
                MenuSaisie {
                    correcteur: correcteurCorps
                    coller: function() {
                        if (!redac.collerImage())
                            corpsRedaction.paste()
                    }
                }
                // Correcteur d'orthographe (0.6.36) : les mots inconnus du
                // dictionnaire, soulignés en rouge, sans toucher au texte.
                Correcteur {
                    id: correcteurCorps
                    document: corpsRedaction.textDocument
                    orthographe: dictionnaire
                    actif: reglagesRedaction.orthographe && !redac.chargement
                    curseur: corpsRedaction.cursorPosition
                }
                // Les vagues rouges sous les mots inconnus (0.6.33) : Qt Quick
                // ne dessine pas le soulignement ondulé d'un format, on le
                // trace ici, sous chaque zone du correcteur. Canvas : rendu
                // aussi par le moteur logiciel (serveur RDS sans GPU).
                Repeater {
                    model: correcteurCorps.zones
                    delegate: Canvas {
                        // Relu quand le texte se remet en page (largeur, zoom).
                        readonly property rect debut: {
                            corpsRedaction.width; corpsRedaction.contentHeight; corpsRedaction.font.pointSize
                            return corpsRedaction.positionToRectangle(modelData.debut)
                        }
                        readonly property rect fin: {
                            corpsRedaction.width; corpsRedaction.contentHeight; corpsRedaction.font.pointSize
                            return corpsRedaction.positionToRectangle(modelData.fin)
                        }
                        // Un mot coupé en fin de ligne n'a pas de vague.
                        visible: fin.y === debut.y && fin.x > debut.x
                        x: Math.round(debut.x)
                        y: Math.round(debut.y + debut.height) - 3
                        width: Math.max(1, Math.round(fin.x - debut.x))
                        height: 4
                        onWidthChanged: requestPaint()
                        onPaint: {
                            var ctx = getContext("2d")
                            ctx.reset()
                            ctx.strokeStyle = "#d02020"
                            ctx.lineWidth = 1
                            ctx.beginPath()
                            ctx.moveTo(0, 3)
                            for (var px = 2; px <= width + 2; px += 2)
                                ctx.lineTo(px, (px / 2) % 2 === 0 ? 3 : 1)
                            ctx.stroke()
                        }
                    }
                }
                textFormat: TextEdit.RichText
                wrapMode: TextEdit.Wrap
                // Au doigt, glisser fait défiler : le choix du texte passe par
                // l'appui long et les poignées, pas par un glissé qui disputait
                // le défilement.
                selectByMouse: !fenetre.tactile
                persistentSelection: true
                // Ce qui n'est pas mis en forme s'affiche dans la police et la
                // taille où il partira (0.6.43, cf. Main.policeRedaction), au
                // zoom de la colonne du message ; jusque-là dans celles de
                // l'apparence, et un brouillon repris changeait de police à
                // l'envoi.
                font.family: fenetre.policeRedaction
                font.pointSize: fenetre.tailleRedaction * fenetre.zoomDe("message")
                enabled: !redac.chargement
                placeholderText: qsTr("Votre message")
                // Sous une apparence sombre, la page reste blanche, comme à la
                // lecture : une citation garde les couleurs de son expéditeur
                // (0.6.37).
                color: fenetre.valeurOu("sombre", false) ? "#1f1f1f" : fenetre.palette.text
                background: Rectangle { color: fenetre.valeurOu("sombre", false) ? "#ffffff" : fenetre.palette.base }
                onTextChanged: if (!redac.chargement) redac.modifie = true
                // Le badge animé de la signature s'anime pendant la rédaction (0.6.18).
                ImagesAnimees {
                    id: animationsRedaction
                    zone: corpsRedaction
                    miseEnForme: mef
                    fond: fenetre.valeurOu("sombre", false) ? "#ffffff" : fenetre.palette.base
                }
                // Même blanc que la lecture sur une longue réponse qui cite un
                // message à tableau (cf. cpp/rendu_complet.h).
                RenduComplet { zone: corpsRedaction }
                Keys.onPressed: function(ev) {
                    if (ev.matches(StandardKey.Paste) && redac.collerImage())
                        ev.accepted = true
                    else if ((ev.key === Qt.Key_Tab || ev.key === Qt.Key_Backtab)
                             && !(ev.modifiers & (Qt.ControlModifier | Qt.AltModifier))
                             && redac.tabulerTableau(ev.key === Qt.Key_Backtab || !!(ev.modifiers & Qt.ShiftModifier)))
                        ev.accepted = true
                    else if (redac.majuscule(ev))
                        ev.accepted = true
                }
                // Au doigt, l'appui long choisit le mot touché ; Android pose
                // ensuite ses poignées pour étendre le choix (retour du mainteneur du
                // 18/10 : le texte ne se sélectionnait pas).
                TapHandler {
                    enabled: fenetre.tactile
                    acceptedDevices: PointerDevice.TouchScreen
                    onLongPressed: {
                        if (corpsRedaction.selectedText.length > 0)
                            return
                        corpsRedaction.forceActiveFocus()
                        corpsRedaction.cursorPosition = corpsRedaction.positionAt(point.position.x, point.position.y)
                        corpsRedaction.selectWord()
                    }
                }
            }
            // Zoom au pincement, celui du corps des messages (retour du mainteneur
            // du 18/10) — comme le volet de lecture.
            PinchHandler {
                target: null
                property real depart: 1
                onActiveChanged: if (active) depart = reglages.zoomMessage
                onActiveScaleChanged: if (active) fenetre.poserZoom("message", depart * activeScale)
            }
        }

        // Vue tactile (décision 32, point 6) : la mise en forme au bas de la
        // rédaction — donc juste au-dessus du clavier, qui réduit la fenêtre —,
        // en boutons classiques, lisibles (retour du mainteneur du 18/10, plutôt
        // que des pastilles) ; enfoncés quand l'option est active.
        Flow {
            visible: fenetre.tactile && redac.miseEnForme
            Layout.fillWidth: true
            Layout.topMargin: 4
            Layout.bottomMargin: 4
            spacing: 4
            Button { text: "G"; font.bold: true; font.pointSize: fenetre.tailleBase * 1.15
                     checkable: true; checked: mef.gras; highlighted: checked; focusPolicy: Qt.NoFocus
                     Accessible.name: qsTr("Gras"); onClicked: mef.basculerGras() }
            Button { text: "I"; font.italic: true; font.pointSize: fenetre.tailleBase * 1.15
                     checkable: true; checked: mef.italique; highlighted: checked; focusPolicy: Qt.NoFocus
                     Accessible.name: qsTr("Italique"); onClicked: mef.basculerItalique() }
            Button { text: "S"; font.underline: true; font.pointSize: fenetre.tailleBase * 1.15
                     checkable: true; checked: mef.souligne; highlighted: checked; focusPolicy: Qt.NoFocus
                     Accessible.name: qsTr("Souligné"); onClicked: mef.basculerSouligne() }
            Button { text: qsTr("• Liste"); font.pointSize: fenetre.tailleBase * 1.15
                     checkable: true; checked: mef.puces; highlighted: checked; focusPolicy: Qt.NoFocus
                     Accessible.name: qsTr("Liste à puces"); onClicked: mef.basculerListe(false) }
            Button { id: boutonCouleurTactile; text: "A"; font.bold: true; font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus; Accessible.name: qsTr("Couleur du texte")
                     onClicked: paletteCouleurs.ouvrir("texte", boutonCouleurTactile)
                     Rectangle { anchors.bottom: parent.bottom; anchors.bottomMargin: 3
                                 anchors.horizontalCenter: parent.horizontalCenter; width: 16; height: 3
                                 color: mef.couleur.length > 0 ? mef.couleur : corpsRedaction.color } }
            Button { id: boutonSurlignageTactile; text: "ab"; font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus; Accessible.name: qsTr("Surlignage")
                     onClicked: paletteCouleurs.ouvrir("surlignage", boutonSurlignageTactile)
                     Rectangle { anchors.bottom: parent.bottom; anchors.bottomMargin: 3
                                 anchors.horizontalCenter: parent.horizontalCenter; width: 16; height: 3
                                 color: mef.surlignage.length > 0 ? mef.surlignage : "#ffff00" } }
            Button { id: boutonParagrapheTactile; text: qsTr("Paragraphe"); font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus
                     onClicked: menuParagraphe.popup(boutonParagrapheTactile, 0, -menuParagraphe.implicitHeight) }
            Button { text: qsTr("Lien…"); font.pointSize: fenetre.tailleBase * 1.15; focusPolicy: Qt.NoFocus
                     onClicked: dlgAdresseLien.open() }
            Button { id: boutonTableauTactile; objectName: "boutonTableauTactile"; text: qsTr("Tableau"); font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus
                     onClicked: menuTableau.popup(boutonTableauTactile, 0, -menuTableau.implicitHeight) }
            Button { visible: mef.dansTableau; text: qsTr("+ Colonne"); font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus; onClicked: redac.ajouterAuTableau("colonne") }
            Button { visible: mef.dansTableau; text: qsTr("+ Ligne"); font.pointSize: fenetre.tailleBase * 1.15
                     focusPolicy: Qt.NoFocus; onClicked: redac.ajouterAuTableau("ligne") }
            Button { text: qsTr("Image…"); font.pointSize: fenetre.tailleBase * 1.15; focusPolicy: Qt.NoFocus
                     Accessible.name: qsTr("Insérer une image"); onClicked: choixImages.open() }
        }
    }

    // Menu « Paragraphe » (0.8.7) : alignement et retrait des paragraphes
    // de la sélection. Le retrait passe par la marge de gauche, que le HTML
    // envoyé porte en CSS ordinaire.
    Menu {
        id: menuParagraphe
        Repeater {
            model: [
                { libelle: qsTr("Aligner à gauche"), valeur: Qt.AlignLeft },
                { libelle: qsTr("Centrer"), valeur: Qt.AlignHCenter },
                { libelle: qsTr("Aligner à droite"), valeur: Qt.AlignRight },
                { libelle: qsTr("Justifier"), valeur: Qt.AlignJustify }
            ]
            MenuItem {
                required property var modelData
                text: modelData.libelle
                checkable: true
                checked: mef.alignement === modelData.valeur || (modelData.valeur === Qt.AlignLeft && mef.alignement === 0)
                onTriggered: { mef.poserAlignement(modelData.valeur); redac.modifie = true }
            }
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Augmenter le retrait")
            onTriggered: { mef.changerRetrait(1); redac.modifie = true }
        }
        MenuItem {
            text: qsTr("Diminuer le retrait")
            onTriggered: { mef.changerRetrait(-1); redac.modifie = true }
        }
    }

    // Menu « Tableau » : insérer un tableau ; dans un tableau, ajouter ou
    // retirer une colonne ou une ligne, retirer le tableau. Tab y passe de
    // case en case (cf. tabulerTableau).
    Menu {
        id: menuTableau
        objectName: "menuTableau"
        MenuItem {
            text: qsTr("Insérer un tableau…")
            onTriggered: dlgTableau.open()
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Ajouter une colonne à droite")
            enabled: mef.dansTableau
            onTriggered: redac.ajouterAuTableau("colonne")
        }
        MenuItem {
            text: qsTr("Ajouter une ligne dessous")
            enabled: mef.dansTableau
            onTriggered: redac.ajouterAuTableau("ligne")
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Supprimer la colonne")
            enabled: mef.dansTableau
            onTriggered: redac.supprimerDuTableau("colonne")
        }
        MenuItem {
            text: qsTr("Supprimer la ligne")
            enabled: mef.dansTableau
            onTriggered: redac.supprimerDuTableau("ligne")
        }
        MenuItem {
            text: qsTr("Supprimer le tableau")
            enabled: mef.dansTableau
            onTriggered: redac.supprimerDuTableau("tableau")
        }
    }

    // « Insérer un tableau… » : 3 colonnes et 2 lignes d'office.
    Dialog {
        id: dlgTableau
        objectName: "dlgTableau"
        title: qsTr("Insérer un tableau")
        modal: true
        anchors.centerIn: parent
        standardButtons: Dialog.Ok | Dialog.Cancel
        // Un nombre tapé sans Entrée n'est pas encore la valeur du champ :
        // il se relit au moment d'insérer.
        function lire(champ) {
            var v = champ.valueFromText(champ.contentItem.text, champ.locale)
            return isNaN(v) ? champ.value : Math.max(champ.from, Math.min(champ.to, v))
        }
        onOpened: {
            champColonnes.value = 3
            champLignes.value = 2
            champColonnes.forceActiveFocus()
        }
        onAccepted: redac.insererTableau(lire(champLignes), lire(champColonnes))
        GridLayout {
            columns: 2
            columnSpacing: 12
            Label { text: qsTr("Colonnes :") }
            SpinBox { id: champColonnes; objectName: "champColonnes"; from: 1; to: 20; value: 3; editable: true }
            Label { text: qsTr("Lignes :") }
            SpinBox { id: champLignes; objectName: "champLignes"; from: 1; to: 50; value: 2; editable: true }
        }
    }

    // Palette de la couleur du texte et du surlignage (0.8.7) : les couleurs
    // standard d'Office, que les destinataires retrouvent chez eux. Les
    // boutons ne prennent pas le focus : la sélection reste celle du corps.
    Popup {
        id: paletteCouleurs
        objectName: "paletteCouleurs"
        property string mode: "texte"
        readonly property var couleursTexte: ["#c00000", "#ff0000", "#ffc000", "#ffff00", "#92d050", "#00b050",
                                              "#00b0f0", "#0070c0", "#002060", "#7030a0", "#7f7f7f", "#000000"]
        readonly property var couleursSurlignage: ["#ffff00", "#00ff00", "#00ffff", "#ff00ff", "#ffc000", "#d9d9d9"]
        padding: 8
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
        contentItem: ColumnLayout {
            spacing: 6
            Label {
                text: paletteCouleurs.mode === "texte" ? qsTr("Couleur du texte") : qsTr("Surlignage")
                font.bold: true
            }
            Grid {
                columns: 6
                spacing: 4
                Repeater {
                    model: paletteCouleurs.mode === "texte" ? paletteCouleurs.couleursTexte
                                                            : paletteCouleurs.couleursSurlignage
                    delegate: Rectangle {
                        required property string modelData
                        objectName: "couleur-" + modelData
                        width: fenetre.tactile ? 40 : 24
                        height: width
                        radius: 3
                        color: modelData
                        border.width: (paletteCouleurs.mode === "texte" ? mef.couleur : mef.surlignage) === modelData ? 3 : 1
                        border.color: border.width > 1 ? fenetre.palette.highlight : "#808080"
                        Accessible.role: Accessible.Button
                        Accessible.name: modelData
                        TapHandler { onTapped: paletteCouleurs.choisir(parent.modelData) }
                    }
                }
            }
            Button {
                Layout.fillWidth: true
                flat: true
                focusPolicy: Qt.NoFocus
                text: paletteCouleurs.mode === "texte" ? qsTr("Automatique") : qsTr("Aucun surlignage")
                onClicked: paletteCouleurs.choisir("")
            }
        }
        /// Ouvre la palette sous `bouton` (au-dessus dans la vue tactile, où
        /// la barre est au bas de l'écran, sur le clavier).
        function ouvrir(m, bouton) {
            mode = m
            parent = bouton
            x = 0
            y = fenetre.tactile ? -implicitHeight - 4 : bouton.height
            open()
        }
        function choisir(c) {
            if (mode === "texte")
                mef.poserCouleur(c)
            else
                mef.poserSurlignage(c)
            redac.modifie = true
            close()
        }
    }

    // Images choisies pour le corps (bouton « Image… ») : copiées parmi les
    // images collées du profil, comme une image glissée ou collée.
    FileDialog {
        id: choixImages
        title: qsTr("Insérer une image")
        fileMode: FileDialog.OpenFiles
        nameFilters: [qsTr("Images (*.png *.jpg *.jpeg *.gif *.webp *.bmp)")]
        onAccepted: {
            var images = []
            for (var i = 0; i < selectedFiles.length; ++i) {
                var copie = boite.importerImage(selectedFiles[i].toString())
                if (copie.length > 0)
                    images.push(copie)
            }
            if (images.length > 0)
                redac.insererImages(images)
        }
    }

    // Fichiers glissés depuis l'explorateur : joints — sauf les images
    // déposées sur le corps, qui y entrent à l'endroit du dépôt.
    DropArea {
        id: depotRedaction
        anchors.fill: parent
        onEntered: function(glisse) { glisse.accepted = glisse.hasUrls }
        onDropped: function(depose) {
            if (!depose.hasUrls)
                return
            var p = corpsRedaction.mapFromItem(depotRedaction, depose.x, depose.y)
            var surCorps = corpsRedaction.visible && p.x >= 0 && p.y >= 0
                    && p.x <= corpsRedaction.width && p.y <= corpsRedaction.height
            var images = [], autres = []
            for (var i = 0; i < depose.urls.length; ++i) {
                var copie = surCorps ? boite.importerImage(depose.urls[i].toString()) : ""
                if (copie.length > 0)
                    images.push(copie)
                else
                    autres.push(depose.urls[i])
            }
            if (images.length > 0) {
                corpsRedaction.cursorPosition = corpsRedaction.positionAt(p.x, p.y)
                redac.insererImages(images)
            }
            if (autres.length > 0)
                redac.ajouterFichiers(autres)
            depose.accept(Qt.CopyAction)
        }
    }

    Menu {
        id: menuOptions
        onAboutToShow: width = fenetre.largeurMenu(menuOptions)
        // Barre resserrée : ce qui n'y tient plus.
        MenuItem {
            visible: redac.barreCompacte
            height: visible ? implicitHeight : 0
            text: qsTr("Enregistrer")
            enabled: !redac.occupe
            onTriggered: redac.enregistrer()
        }
        MenuItem {
            visible: redac.barreCompacte
            height: visible ? implicitHeight : 0
            text: qsTr("Coller en pièce jointe")
            enabled: !redac.occupe
            onTriggered: redac.collerEnPiece()
        }
        MenuItem {
            visible: redac.barreCompacte
            height: visible ? implicitHeight : 0
            text: qsTr("Cc / Cci")
            checkable: true
            checked: redac.afficherCopies
            onTriggered: redac.afficherCopies = checked
        }
        MenuSeparator {
            visible: redac.barreCompacte
            height: visible ? implicitHeight : 0
        }
        MenuItem {
            text: qsTr("Importance haute")
            checkable: true
            checked: redac.importance > 0
            onTriggered: { redac.importance = checked ? 1 : 0; redac.modifie = true }
        }
        MenuItem {
            text: qsTr("Importance basse")
            checkable: true
            checked: redac.importance < 0
            onTriggered: { redac.importance = checked ? -1 : 0; redac.modifie = true }
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Demander un accusé de réception")
            checkable: true
            checked: redac.accuseRemise
            onTriggered: { redac.accuseRemise = checked; redac.modifie = true }
        }
        MenuItem {
            text: qsTr("Demander une confirmation de lecture")
            checkable: true
            checked: redac.confirmationLecture
            onTriggered: { redac.confirmationLecture = checked; redac.modifie = true }
        }
        MenuSeparator {}
        // S/MIME (0.8.0) : il faut un certificat, importé par « Certificats
        // S/MIME… » au menu du compte. Le chiffrement exige celui de chaque
        // destinataire, recueilli sur un message signé de sa part ; l'objet et
        // les adresses restent en clair.
        MenuItem {
            text: qsTr("Signer le message")
            checkable: true
            checked: redac.signer
            onTriggered: { redac.signer = checked; redac.modifie = true }
        }
        MenuItem {
            text: qsTr("Chiffrer le message (l'objet reste visible)")
            checkable: true
            checked: redac.chiffrer
            onTriggered: {
                redac.chiffrer = checked
                redac.chiffrerManuel = true
                redac.modifie = true
                redac.verifierChiffrement()
            }
        }
        MenuSeparator {}
        MenuItem {
            text: qsTr("Différer l'envoi…")
            onTriggered: dlgDiffere.open()
        }
        MenuItem {
            visible: redac.envoiDiffere > 0
            height: visible ? implicitHeight : 0
            text: qsTr("Envoyer sans attendre")
            onTriggered: { redac.envoiDiffere = 0; redac.modifie = true }
        }
    }

    // Heure d'envoi : quelques choix courants, ou une date et une heure.
    Dialog {
        id: dlgDiffere
        title: qsTr("Différer l'envoi")
        modal: true
        anchors.centerIn: parent
        width: Math.min(460, redac.width - 24)
        standardButtons: Dialog.Ok | Dialog.Cancel
        function proposer(d) {
            champJourDiffere.text = Qt.formatDate(d, "dd/MM/yyyy")
            champHeureDiffere.text = Qt.formatTime(d, "HH:mm")
            noteDiffere.text = ""
        }
        function lire() {
            var j = champJourDiffere.text.trim().match(/^(\d{1,2})\/(\d{1,2})\/(\d{4})$/)
            var h = champHeureDiffere.text.trim().match(/^(\d{1,2})[:h](\d{2})$/)
            if (!j || !h)
                return 0
            var d = new Date(Number(j[3]), Number(j[2]) - 1, Number(j[1]), Number(h[1]), Number(h[2]))
            return isNaN(d.getTime()) ? 0 : d.getTime() / 1000
        }
        onOpened: {
            var d = redac.envoiDiffere > 0 ? new Date(redac.envoiDiffere * 1000)
                                           : new Date(Date.now() + 3600 * 1000)
            proposer(d)
        }
        onAccepted: {
            var t = lire()
            if (t * 1000 <= Date.now() + 30000) {
                redac.signaler(qsTr("Heure d'envoi invalide ou déjà passée."), true)
                return
            }
            redac.envoiDiffere = t
            redac.modifie = true
        }
        ColumnLayout {
            anchors.fill: parent
            spacing: 6
            Flow {
                Layout.fillWidth: true
                spacing: 6
                Button {
                    text: qsTr("Dans une heure")
                    onClicked: dlgDiffere.proposer(new Date(Date.now() + 3600 * 1000))
                }
                Button {
                    text: qsTr("Demain 8 h")
                    onClicked: {
                        var d = new Date()
                        d.setDate(d.getDate() + 1)
                        d.setHours(8, 0, 0, 0)
                        dlgDiffere.proposer(d)
                    }
                }
                Button {
                    text: qsTr("Lundi 8 h")
                    onClicked: {
                        var d = new Date()
                        d.setDate(d.getDate() + ((8 - d.getDay()) % 7 || 7))
                        d.setHours(8, 0, 0, 0)
                        dlgDiffere.proposer(d)
                    }
                }
            }
            GridLayout {
                columns: 2
                Label { text: qsTr("Jour :") }
                TextField { id: champJourDiffere; placeholderText: "30/09/2026"; Layout.fillWidth: true; MenuSaisie {} }
                Label { text: qsTr("Heure :") }
                TextField { id: champHeureDiffere; placeholderText: "08:00"; Layout.fillWidth: true; MenuSaisie {} }
            }
            Label {
                id: noteDiffere
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.75
                font.pixelSize: 11
                text: ""
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.75
                font.pixelSize: 11
                text: qsTr("Le message attend sur le serveur, dans « Envoi différé ». Il part à l'heure dite si MMail est ouvert à ce moment-là, sur ce poste ou un autre ; sinon, à la prochaine ouverture.")
            }
        }
    }

    MiseEnForme {
        id: mef
        document: corpsRedaction.textDocument
        curseur: corpsRedaction.cursorPosition
        debut: corpsRedaction.selectionStart
        fin: corpsRedaction.selectionEnd
    }

    Popup {
        id: suggestions
        property var champ: null
        property var liste: []
        x: champ ? champ.mapToItem(redac, 0, 0).x : 0
        y: champ ? champ.mapToItem(redac, 0, champ.height).y : 0
        width: champ ? champ.width : 200
        padding: 1
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutsideParent
        contentItem: ListView {
            id: vueSuggestions
            implicitHeight: contentHeight
            clip: true
            model: suggestions.liste
            delegate: ItemDelegate {
                required property var modelData
                required property int index
                width: ListView.view.width
                highlighted: ListView.isCurrentItem
                // Sans focus : le champ garderait sinon la main… et
                // fermerait la liste avant que le clic ne compte.
                focusPolicy: Qt.NoFocus
                text: modelData.nom.length > 0 ? modelData.nom + "  —  " + modelData.adresse : modelData.adresse
                onClicked: redac.accepterSuggestion(index)
            }
        }
    }

    Dialog {
        id: dlgAdresseLien
        title: qsTr("Insérer un lien")
        modal: true
        anchors.centerIn: parent
        width: Math.min(520, redac.width - 24)
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: {
            champAdresseLien.text = "https://"
            champAdresseLien.forceActiveFocus()
            champAdresseLien.cursorPosition = champAdresseLien.text.length
        }
        onAccepted: mef.poserLien(champAdresseLien.text)
        ColumnLayout {
            anchors.fill: parent
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("Adresse du lien, posée sur le texte sélectionné — ou insérée telle quelle s'il n'y en a pas :")
            }
            TextField {
                id: champAdresseLien
                MenuSaisie {}
                Layout.fillWidth: true
                inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
                onAccepted: dlgAdresseLien.accept()
            }
        }
    }

    // Ctrl+G, comme Office en français, que le bouton « G » laisse attendre ;
    // Ctrl+B reste (revue du 08/12).
    Shortcut {
        sequences: [StandardKey.Bold, "Ctrl+G"]
        enabled: redac.miseEnForme
        onActivated: mef.basculerGras()
    }
    Shortcut {
        sequences: [StandardKey.Italic]
        enabled: redac.miseEnForme
        onActivated: mef.basculerItalique()
    }
    Shortcut {
        sequences: [StandardKey.Underline]
        enabled: redac.miseEnForme
        onActivated: mef.basculerSouligne()
    }

    FileDialog {
        id: choixFichiers
        title: qsTr("Joindre des fichiers")
        fileMode: FileDialog.OpenFiles
        onAccepted: redac.ajouterFichiers(selectedFiles)
    }

    Dialog {
        id: dlgSansObjet
        title: qsTr("Envoyer sans objet ?")
        modal: true
        anchors.centerIn: parent
        width: Math.min(420, redac.width - 24)
        standardButtons: Dialog.Yes | Dialog.No
        Label {
            width: dlgSansObjet.availableWidth
            wrapMode: Text.Wrap
            text: qsTr("Ce message n'a pas d'objet.")
        }
        onAccepted: redac.envoyer(true)
    }

    Dialog {
        id: dlgFermer
        title: qsTr("Fermer ce message ?")
        modal: true
        anchors.centerIn: parent
        width: Math.min(520, redac.width - 24)
        Label {
            width: dlgFermer.availableWidth
            wrapMode: Text.Wrap
            text: qsTr("Le message a été modifié depuis son dernier enregistrement.")
        }
        footer: DialogButtonBox {
            Button {
                text: qsTr("Enregistrer le brouillon")
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
            Button {
                text: qsTr("Abandonner")
                DialogButtonBox.buttonRole: DialogButtonBox.DestructiveRole
            }
            Button {
                text: qsTr("Continuer")
                DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
            }
        }
        onAccepted: {
            redac.fermerApresEnregistrement = true
            redac.enregistrer()
        }
        onDiscarded: {
            dlgFermer.close()
            redac.conteneur.fermerRedaction()
        }
    }

    Shortcut {
        sequences: ["Ctrl+Return", "Ctrl+Enter"]
        onActivated: redac.envoyer(false)
    }
    Shortcut {
        sequences: [StandardKey.Save]
        onActivated: redac.enregistrer()
    }
}
