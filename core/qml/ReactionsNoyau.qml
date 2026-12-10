// SPDX-License-Identifier: GPL-3.0-or-later
// Réactions de l'interface aux signaux du noyau (Boite) : session ouverte,
// dossier lu, corps reçu, envoi, brouillon, agenda, déplacement, échec…
//
// Sorti de Main.qml tel quel (0.5.16, découpage) : les noms employés sans
// être déclarés ici (fenetre, boite, modeleMessages…) sont ceux de
// Main.qml, où « ReactionsNoyau {} » l'instancie. Aucune propriété de la
// fenêtre n'y est écrite sans être nommée (vérifié au découpage).
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import QtQuick.Window
import Qt.labs.settings
import fr.mmedia.mmail
import fr.mmedia.mmail.natif

Connections {
    target: boite

    function onMicrosoftConnecte(adresse, hote, jeton) {
        // Un compte Microsoft ne vit que par le coffre : sans son jeton,
        // il faudrait se reconnecter à chaque lancement. Écrit une fois la
        // connexion acceptée (cf. onConnecte).
        fenetre.secretsAConserver[adresse] = { cle: fenetre.cle(adresse, hote), motDePasse: jeton }
        fenetre.dernierDemande = null
        messageEtat.texte = qsTr("Connexion de %1…").arg(adresse)
    }

    function onMicrosoftRefuse(message, consentement) {
        if (consentement)
            dlgConsentement.ouvrir(message)
        else
            messageEtat.erreur = qsTr("Connexion à Microsoft : %1").arg(message)
    }

    // Autorisation des réglages de la boîte (catégories reliées à Outlook,
    // DialogueCategories.qml).
    // Règles d'Outlook accordées aux filtres (DialogueFiltres.qml).
    function onReglesOutlook(compte, message, aAutoriser) {
        if (message.length > 0)
            messageEtat.texte = qsTr("Filtres : %1").arg(message)
        if (dlgFiltres.visible)
            dlgFiltres.reglesRecues(compte, message, aAutoriser)
    }

    function onCouleursOutlook(compte, message) {
        if (message.length > 0)
            messageEtat.erreur = qsTr("Catégories d'Outlook : %1").arg(message)
        else
            messageEtat.texte = qsTr("Autorisation reçue : MMail reprend les couleurs d'Outlook, et la liste d'Outlook suivra vos changements.")
    }

    // Agendas Microsoft 365 (0.9.0) : la lecture suit d'elle-même.
    function onAgendasMicrosoftAutorises(compte, message) {
        if (message.length > 0)
            messageEtat.erreur = qsTr("Agendas Microsoft 365 : %1").arg(message)
        else
            messageEtat.texte = qsTr("Autorisation reçue : MMail lit les agendas Microsoft 365 de ce compte.")
    }

    // Contacts Microsoft 365 (0.9.0) : la lecture suit d'elle-même.
    function onContactsMicrosoftAutorises(compte, message) {
        if (message.length > 0)
            messageEtat.erreur = qsTr("Contacts Microsoft 365 : %1").arg(message)
        else
            messageEtat.texte = qsTr("Autorisation reçue : MMail lit les contacts Microsoft 365 de ce compte.")
    }

    function onGoogleConnecte(adresse, hote, jeton) {
        // Comme un compte Microsoft : le jeton va au coffre une fois la
        // connexion acceptée.
        fenetre.secretsAConserver[adresse] = { cle: fenetre.cle(adresse, hote), motDePasse: jeton }
        fenetre.dernierDemande = null
        messageEtat.texte = qsTr("Connexion de %1…").arg(adresse)
    }

    function onGoogleRefuse(message) {
        messageEtat.erreur = qsTr("Connexion à Google : %1").arg(message)
    }

    function onJetonRenouvele(adresse, hote, jeton) {
        coffre.ecrire(fenetre.cle(adresse, hote), jeton)
    }

    function onConfigurationSauvegardee(empreinte, copies) {
        reglagesSauvegarde.empreinte = empreinte
        reglagesSauvegarde.date = Date.now()
        if (fenetre.sauvegardeDemandee)
            messageEtat.texte = qsTr("Configuration sauvegardée.")
        fenetre.sauvegardeDemandee = false
        if (fenetre.essai && fenetre.essai.scenario === "sauvegarde")
            console.log("scenario: sauvegardée,", copies, "copie(s)")
    }

    function onSauvegardeEchouee(message) {
        // Une sauvegarde automatique qui échoue se refera à la suivante :
        // elle ne se signale que si elle a été demandée.
        console.log("sauvegarde : " + message)
        if (fenetre.sauvegardeDemandee)
            messageEtat.erreur = qsTr("Sauvegarde de la configuration impossible : %1").arg(message)
        fenetre.sauvegardeDemandee = false
    }

    function onSauvegardesTrouvees(compte, sauvegardes, erreur) {
        fenetre.sauvegardesTrouvees(sauvegardes, erreur)
    }

    function onConnecte(compte, adresse) {
        if (fenetre.modificationEnCours && fenetre.modificationEnCours.id === compte)
            fenetre.modificationEnCours = null
        fenetre.finGeste(adresse)
        // Le réseau est revenu pour ce compte : ses messages en attente
        // repartent (0.6.34).
        fenetre.renvoyerEnAttente(compte)
        if (reglagesSauvegarde.aChercher && !fenetre.rechercheSauvegarde) {
            fenetre.rechercheSauvegarde = true
            boite.chercherSauvegardes(compte)
        }
        if (fenetre.essai && fenetre.essai.scenario === "sauvegarde" && fenetre.essai.etape === 0) {
            fenetre.essai.etape = 1
            var pauseSauvegarde = Qt.createQmlObject('import QtQuick; Timer { interval: 4000 }', fenetre)
            pauseSauvegarde.triggered.connect(function() { scenarios.etapeScenarioSauvegarde(compte, adresse) })
            pauseSauvegarde.start()
        }
        // Les agendas suivent, une fois les connexions du démarrage faites.
        minuteurAgendas.interval = 5000
        minuteurAgendas.restart()
        // Scénario « agenda » : MMAIL_DOSSIER donne la vue (jour, semaine,
        // mois) ou « saisie » pour le formulaire d'un nouvel événement.
        if (fenetre.essai && (fenetre.essai.scenario === "agenda" || fenetre.essai.scenario === "agenda-ecriture")) {
            if (identifiantsEssai.dossier && identifiantsEssai.dossier !== "saisie" && identifiantsEssai.dossier.indexOf("fiche:") !== 0)
                vueAgenda.genre = identifiantsEssai.dossier
            fenetre.module = "agenda"
        }
        var secret = fenetre.secretsAConserver[adresse]
        if (secret) {
            coffre.ecrire(secret.cle, secret.motDePasse)
            // Serveur de lecture changé : l'ancienne clé ne sert plus.
            if (secret.ancienne)
                fenetre.effacerDiscretement(secret.ancienne)
            delete fenetre.secretsAConserver[adresse]
        }
        messageEtat.texte = qsTr("%1 connecté.").arg(adresse)
        if (fenetre.essai && fenetre.essai.connecter2) {
            var e2 = fenetre.essai.connecter2
            fenetre.essai.connecter2 = null
            boite.connecter(e2.hote, e2.adresse, e2.motDePasse)
        }
        // Premier compte prêt : sa boîte de réception est le point de
        // départ naturel.
        if (boite.dossierCourant.length === 0)
            fenetre.ouvrirDossier(compte, "INBOX")
        else if (fenetre.essai && fenetre.essai.scenario) {
            scenarios.etapeScenario()
            if (fenetre.essai.scenario === "glisser")
                scenarios.etapeScenarioGlisser()
            if (fenetre.essai.scenario === "corbeille-ligne")
                scenarios.etapeScenarioCorbeille()
            if (fenetre.essai.scenario === "vider-dossier")
                scenarios.etapeScenarioViderDossier()
            if (fenetre.essai.scenario === "vider-partiellement")
                scenarios.etapeScenarioViderPartiellement()
            if (fenetre.essai.scenario === "glisser-ligne")
                scenarios.etapeScenarioGlisserLigne()
            if (fenetre.essai.scenario === "filtres")
                scenarios.etapeScenarioFiltres()
        }
    }

    function onDossierOuvert(compte, chemin, veille) {
        fenetre.derniereSynchro = new Date()
        fenetre.synchrosDossiers[compte + "\u0001" + chemin] = fenetre.derniereSynchro
        if (compte !== boite.compteCourant || chemin !== boite.dossierCourant)
            return
        if (fenetre.essai && fenetre.essai.scenario === "envoi-fond" && fenetre.essai.depart && chemin !== "INBOX")
            console.log("scenario: « " + chemin + " » ouvert", Date.now() - fenetre.essai.depart, "ms après l'envoi")
        // Scénario « recherche » : le texte de MMAIL_DOSSIER est cherché dans
        // INBOX, une fois le dossier synchronisé.
        if (fenetre.essai && fenetre.essai.scenario === "recherche" && !fenetre.essai.cherche) {
            fenetre.essai.cherche = true
            colonneListe.champRecherche.text = identifiantsEssai.dossier
            fenetre.lancerRecherche()
            console.log("scenario: l'index trouve", modeleMessages.count, "message(s)")
            return
        }
        // Scénario « double-clic » (0.6.16) : le premier message de INBOX,
        // non lu, ouvert d'un double-clic avec le marquage « Jamais » — sa
        // fenêtre s'ouvre et il passe lu (suite dans etapeScenarioDoubleClic) ;
        // puis un brouillon, qui se reprend.
        if (fenetre.essai && fenetre.essai.scenario === "double-clic" && !fenetre.essai.ouvert && chemin === "INBOX") {
            fenetre.essai.ouvert = true
            Qt.callLater(function() {
                reglages.delaiLu = -1
                fenetre.choisir(0, 0)
                var avant = modeleMessages.get(0).lu
                fenetre.doubleClicMessage(0)
                console.log("scenario: double-clic sur « " + modeleMessages.get(0).sujet + " » | marquage", reglages.delaiLu,
                            "| lu avant", avant, "| après", modeleMessages.get(0).lu,
                            "| fenêtres", fenetre.fenetresMessage.length)
            })
        }
        if (fenetre.essai && fenetre.essai.scenario === "double-clic" && fenetre.essai.etape === "brouillons"
                && chemin === "Drafts" && !fenetre.essai.repris) {
            // La liste du dossier se pose après ce signal ; vide, c'est
            // l'index avant la lecture du serveur : on attend la suivante.
            scenarios.plusTard(1500, function() {
                if (fenetre.essai.repris || modeleMessages.count === 0)
                    return
                fenetre.essai.repris = true
                var avant = Object.keys(fenetre.redactions).length
                fenetre.choisir(0, 0)
                fenetre.doubleClicMessage(0)
                console.log("scenario: brouillon « " + (modeleMessages.count > 0 ? modeleMessages.get(0).sujet : "—")
                            + " » : rédactions", avant, "→", Object.keys(fenetre.redactions).length,
                            "| fenêtres de message", fenetre.fenetresMessage.length)
                scenarios.plusTard(3000, Qt.quit)
            })
        }
        // Scénario « recherche-lente » (0.6.16) : le texte de MMAIL_DOSSIER
        // cherché dans INBOX, où le banc fait durer la recherche (LENTEUR),
        // puis dans toutes les boîtes ; le compte doit rester connecté (suite
        // dans onResultatsServeur, onRechercheInachevee, onResultatsPartout).
        if (fenetre.essai && fenetre.essai.scenario === "recherche-lente" && !fenetre.essai.cherche) {
            fenetre.essai.cherche = true
            fenetre.essai.depart = Date.now()
            colonneListe.champRecherche.text = identifiantsEssai.dossier || "essai"
            fenetre.lancerRecherche()
            console.log("scenario: dossier actif, l'index trouve", modeleMessages.count, "message(s) | compte",
                        fenetre.compteParId(compte).etat, "|", messageEtat.dernier)
            return
        }
        // Scénario « recherche-serveur » : INBOX seule passée par l'index,
        // le texte de MMAIL_DOSSIER est cherché dans toutes les boîtes ; le
        // serveur le trouve aussi dans le corps des messages et dans les
        // dossiers jamais ouverts (suite dans onResultatsPartout).
        if (fenetre.essai && fenetre.essai.scenario === "recherche-serveur" && !fenetre.essai.cherche) {
            fenetre.essai.cherche = true
            colonneListe.porteeRecherche.currentIndex = 2
            colonneListe.champRecherche.text = identifiantsEssai.dossier
            fenetre.lancerRecherche()
            console.log("scenario: l'index trouve", modeleMessages.count, "message(s) | dossiers à interroger",
                        fenetre.dossiersPartout)
            return
        }
        // Scénario « sous-dossier » : le sous-dossier MMAIL_DOSSIER de la
        // boîte de réception, créé par le dialogue du clic droit. Un nom
        // déjà pris ou interdit est refusé dans le dialogue même.
        if (fenetre.essai && fenetre.essai.scenario === "sous-dossier" && !fenetre.essai.cree) {
            fenetre.essai.cree = true
            dlgNouveauDossier.ouvrir(compte, "INBOX", qsTr("Boîte de réception"))
            dlgNouveauDossier.champNouveauDossier.text = "a/b"
            dlgNouveauDossier.creer()
            console.log("scenario: refus de « a/b » :", dlgNouveauDossier.motif, "| dialogue ouvert :", dlgNouveauDossier.visible)
            dlgNouveauDossier.champNouveauDossier.text = identifiantsEssai.dossier
            dlgNouveauDossier.creer()
            console.log("scenario: demande partie :", dlgNouveauDossier.motif === "", "| dialogue ouvert :", dlgNouveauDossier.visible)
            return
        }
        // Scénario « renommer-dossier » : le sous-dossier MMAIL_DOSSIER de la
        // boîte de réception, créé ici, renommé en « MMAIL_DOSSIER bis » avec
        // son propre sous-dossier (suite dans onDossierCree).
        if (fenetre.essai && fenetre.essai.scenario === "renommer-dossier" && !fenetre.essai.cree) {
            fenetre.essai.cree = true
            dlgNouveauDossier.ouvrir(compte, "INBOX", qsTr("Boîte de réception"))
            dlgNouveauDossier.champNouveauDossier.text = identifiantsEssai.dossier
            dlgNouveauDossier.creer()
            return
        }
        // Scénario « vidage » : « Vider les corbeilles et indésirables… »,
        // confirmé dans son dialogue, comme au clic. MMAIL_DOSSIER donne
        // l'attente en secondes après l'ouverture de la boîte de réception
        // (10 par défaut) : la session est alors en veille, comme chez
        // l'utilisateur.
        if (fenetre.essai && fenetre.essai.scenario === "vidage" && !fenetre.essai.vide) {
            fenetre.essai.vide = true
            var attenteVidage = Qt.createQmlObject('import QtQuick; Timer {}', fenetre)
            attenteVidage.interval = (parseInt(identifiantsEssai.dossier) || 10) * 1000
            attenteVidage.triggered.connect(function() {
                dlgViderCorbeilles.open()
                dlgViderCorbeilles.accept()
                console.log("scenario: vidage demandé |", messageEtat.dernier)
            })
            attenteVidage.start()
            return
        }
        // Scénario « historique » : douze recherches passées, proposées
        // sous le champ (dix visibles, un ascenseur).
        if (fenetre.essai && fenetre.essai.scenario === "historique" && !fenetre.essai.cherche) {
            fenetre.essai.cherche = true
            for (var h = 12; h >= 1; --h)
                fenetre.noterRecherche(qsTr("recherche passée %1").arg(h))
            colonneListe.champRecherche.forceActiveFocus()
            fenetre.proposerHistorique()
            if (!colonneListe.panneauHistorique.opened) {
                colonneListe.panneauHistorique.entrees = fenetre.historiqueRecherches()
                colonneListe.panneauHistorique.open()
            }
            console.log("scenario: historique proposé", colonneListe.panneauHistorique.entrees.length, "| ouvert", colonneListe.panneauHistorique.opened)
        }
        if (fenetre.essai && fenetre.essai.scenario === "recherche-partout" && fenetre.essai.etape < 3) {
            scenarios.etapeScenarioRecherchePartout(compte, chemin)
            return
        }
        fenetre.rafraichirListe()
        // En recherche dans toutes les boîtes, la liste est celle des
        // résultats : ne pas l'annoncer comme le contenu du dossier.
        if (!veille && !fenetre.listeMulti)
            messageEtat.texte = qsTr("%1 : %2.").arg(fenetre.libelleCourant())
                    .arg(fenetre.accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
        if (fenetre.essai && fenetre.essai.afficherPremier && modeleMessages.count > 0) {
            fenetre.essai.afficherPremier = false
            fenetre.choisir(0, 0)
        }
        if (fenetre.essai && fenetre.essai.scenario)
            scenarios.etapeScenario()
        if (fenetre.essai && fenetre.essai.scenario === "brouillon-police")
            scenarios.etapeScenarioBrouillonPolice()
        if (fenetre.essai && fenetre.essai.scenario === "glisser")
            scenarios.etapeScenarioGlisser()
        if (fenetre.essai && fenetre.essai.scenario === "corbeille-ligne")
            scenarios.etapeScenarioCorbeille()
        if (fenetre.essai && fenetre.essai.scenario === "vider-dossier")
            scenarios.etapeScenarioViderDossier()
        if (fenetre.essai && fenetre.essai.scenario === "vider-partiellement")
            scenarios.etapeScenarioViderPartiellement()
        if (fenetre.essai && fenetre.essai.scenario === "glisser-ligne")
            scenarios.etapeScenarioGlisserLigne()
        if (fenetre.essai && fenetre.essai.scenario === "filtres")
            scenarios.etapeScenarioFiltres()
        if (fenetre.essai && fenetre.essai.scenario === "en-tete")
            scenarios.etapeScenarioEnTete()
        if (fenetre.essai && fenetre.essai.scenario === "dialogues")
            scenarios.etapeScenarioDialogues()
        if (fenetre.essai && fenetre.essai.scenario === "image-filtres")
            scenarios.etapeScenarioImageFiltres()
        if (fenetre.essai && fenetre.essai.scenario === "tactile")
            scenarios.etapeScenarioTactile()
        if (fenetre.essai && fenetre.essai.scenario === "accessibilite")
            scenarios.etapeScenarioAccessibilite()
        if (fenetre.essai && fenetre.essai.scenario === "chevron")
            scenarios.etapeScenarioChevron()
        if (fenetre.essai && (fenetre.essai.scenario === "defilement" || fenetre.essai.scenario === "favoris-fixes"))
            scenarios.etapeScenarioDefilement()
        if (fenetre.essai && fenetre.essai.scenario === "joindre" && !fenetre.essai.choisi) {
            for (var k = 0; k < modeleMessages.count; ++k) {
                if (modeleMessages.get(k).pieces) {
                    fenetre.essai.choisi = true
                    fenetre.choisir(k, 0)
                    break
                }
            }
        }
        if (fenetre.essai && fenetre.essai.scenario.indexOf("signature") === 0)
            scenarios.etapeScenarioSignature()
    }

    function onDrapeauxModifies() {
        fenetre.rafraichirListe()
    }

    // Désabonnement en un clic (0.6.30) : la réponse du serveur de la liste.
    function onDesabonnementFait(ok, hote, message) {
        if (ok)
            messageEtat.texte = qsTr("Demande de désabonnement acceptée par %1.").arg(hote)
        else
            messageEtat.erreur = qsTr("Désabonnement impossible auprès de %1 : %2").arg(hote).arg(message)
        if (fenetre.essai && fenetre.essai.scenario === "desabonnement")
            fenetre.essai.desabonnement = { ok: ok, hote: hote, message: message }
    }

    function onInvitationRecue(uid, invitation) {
        if (uid === fenetre.uidCourant)
            fenetre.invitation = invitation.length > 0 ? JSON.parse(invitation) : ({})
        // Scénario « invitation » : l'invitation affichée est acceptée par
        // le bandeau.
        if (fenetre.essai && fenetre.essai.scenario === "invitation" && invitation.length > 0) {
            var i = fenetre.invitation
            console.log("scenario: bandeau", i.invitation.methode, "|", i.invitation.titre, "|", i.invitation.quand,
                        "| dans l'agenda", i.dansAgenda, "| ma réponse", i.maReponse, "| planification", i.planification)
            if (i.invitation.methode === "REQUEST" && !fenetre.essai.repondu) {
                fenetre.essai.repondu = true
                fenetre.donnerSuite("ACCEPTED")
            }
        }
    }

    // Signature et chiffrement S/MIME du message affiché (0.8.0).
    function onSecuriteRecue(uid, securite) {
        // Émis juste après le corps du même message (cf. `onCorpsRecu`) : un
        // corps destiné à une fenêtre de message n'est pas attendu ici.
        if (!fenetre.securiteAttendue || uid !== fenetre.uidCourant)
            return
        fenetre.securiteAttendue = false
        try { fenetre.securite = securite.length > 0 ? JSON.parse(securite) : ({}) } catch (e) { fenetre.securite = ({}) }
        if (fenetre.essai && fenetre.essai.scenario === "smime" && securite.length > 0)
            console.log("scenario: securite", securite)
    }

    function onCorpsRecu(uid, texte, brut, html, bloquees, pieces, confirmation, entete, compte, chemin) {
        // Un UID ne désigne un message que dans son dossier : celui d'une
        // fenêtre de message (0.6.16) peut porter le même numéro.
        if (uid !== fenetre.uidCourant || brut !== fenetre.sourceVisible
                || compte !== boite.compteCourant || chemin !== boite.dossierCourant)
            return
        fenetre.securiteAttendue = !brut
        if (brut)
            fenetre.securite = ({})
        // Le format d'abord : le texte s'interprète selon lui.
        fenetre.lienSurvole = ""
        fenetre.corpsHtml = html
        fenetre.htmlAffiche = html ? texte : ""
        // Avant le texte : les images se bornent à la colonne qu'elle fait.
        fenetre.largeurConception = html && !brut ? fenetre.largeurDeConception(texte) : 0
        fenetre.imagesBloquees = bloquees
        colonneLecture.vueCorps.text = html ? fenetre.htmlAuZoom(texte) : texte
        fenetre.bornerImages()
        colonneLecture.vueCorps.cursorPosition = 0
        if (!brut) {
            fenetre.confirmationDemandee = confirmation
            try { fenetre.enteteCourant = JSON.parse(entete) } catch (e) { fenetre.enteteCourant = ({}) }
            fenetre.pieces = JSON.parse(pieces)
            // Le message entier dit s'il porte des pièces : la ligne suit.
            var i = fenetre.rangDe(uid)
            if (i >= 0 && modeleMessages.get(i).pieces !== (fenetre.pieces.length > 0))
                modeleMessages.setProperty(i, "pieces", fenetre.pieces.length > 0)
        }
        // Expéditeur de confiance (0.6.24) : ses images distantes se
        // téléchargent d'office, une fois par affichage du message — la source
        // affichée, ou un autre message, rouvre la question.
        var cle = compte + "|" + chemin + "|" + uid
        if (brut || fenetre.imagesAutoPour !== cle)
            fenetre.imagesAutoPour = ""
        // Ce corps répond à la demande de ses images : celles qui manquent
        // n'ont pas pu venir (le bandeau propose alors de réessayer).
        fenetre.imagesTenteesPour = fenetre.imagesAutoPour
        if (!brut && html && bloquees > 0 && fenetre.imagesAutoPour === ""
                && fenetre.imagesDOffice(fenetre.enteteCourant))
            fenetre.demanderImages()
        if (fenetre.essai && fenetre.essai.scenario === "images-confiance" && !brut)
            scenarios.etapeScenarioImagesConfiance(uid, html, bloquees, cle)
        if (fenetre.essai && fenetre.essai.scenario === "pieces")
            scenarios.etapeScenarioPieces()
        if (fenetre.essai && fenetre.essai.scenario === "impression" && !brut)
            Qt.callLater(scenarios.etapeScenarioImpression)
        if (fenetre.essai && fenetre.essai.scenario === "ouvrir-avec")
            scenarios.etapeScenarioOuvrirAvec()
        // Scénario « joindre » : la première pièce du message affiché,
        // jointe à un nouveau message.
        if (fenetre.essai && fenetre.essai.scenario === "joindre" && !brut
                && fenetre.pieces.length > 0 && !fenetre.essai.joint) {
            fenetre.essai.joint = true
            console.log("scenario: message", fenetre.sujetCourant(), "pièce", fenetre.pieces[0].nom)
            fenetre.joindrePiece(fenetre.pieces[0], "nouveau")
        }
        // Scénario « images » : le bouton « Télécharger les images »,
        // pressé une fois.
        if (fenetre.essai && fenetre.essai.scenario === "images" && html && bloquees > 0
                && !fenetre.essai.imagesDemandees) {
            fenetre.essai.imagesDemandees = true
            boite.afficherImages(uid)
        }
    }

    function onPreparation(jeton, contenu) {
        var r = fenetre.redactions[jeton]
        if (r)
            r.remplir(JSON.parse(contenu))
    }

    function onEnvoye(jeton, avertissement) {
        if (fenetre.essai && fenetre.essai.scenario)
            console.log("scenario: envoyé", avertissement)
        if (fenetre.essai && fenetre.essai.scenario === "envoi-fond") {
            console.log("scenario: envoyé", Date.now() - fenetre.essai.depart, "ms après l'envoi | objet",
                        fenetre.essai.sujet)
            Qt.callLater(Qt.quit)
        }
        var r = fenetre.redactions[jeton]
        if (r) {
            if (r.compteChoisi())
                r.retirerAncienBrouillon(r.compteChoisi().compte)
            r.conteneur.fermerRedaction()
        }
        messageEtat.texte = avertissement.length > 0
                ? qsTr("Message envoyé — %1").arg(avertissement)
                : qsTr("Message envoyé.")
        fenetre.rafraichirListe()
    }

    function onProgramme(jeton, echeance) {
        var r = fenetre.redactions[jeton]
        if (r) {
            if (r.compteChoisi())
                r.retirerAncienBrouillon(r.compteChoisi().compte)
            r.conteneur.fermerRedaction()
        }
        messageEtat.texte = qsTr("Message programmé pour %1, dans « Envoi différé ». Il partira si MMail est ouvert à ce moment-là.")
                            .arg(fenetre.heureEnvoi(Number(echeance)))
    }

    function onDifferesEnvoyes(nombre, erreurs) {
        var texte = nombre > 0 ? qsTr("Envoi différé : %1.").arg(fenetre.accord(nombre, qsTr("message parti"), qsTr("messages partis"))) : ""
        if (erreurs.length > 0)
            texte += (texte.length > 0 ? " " : "") + qsTr("Échec : %1").arg(erreurs)
        if (erreurs.length > 0)
            messageEtat.erreur = texte
        else if (texte.length > 0)
            messageEtat.texte = texte
        fenetre.rafraichirListe()
    }

    function onBrouillonEnregistre(jeton, uid, compte, chemin) {
        var r = fenetre.redactions[jeton]
        if (!r)
            return
        r.brouillonEnregistre(uid, compte, chemin)
        if (fenetre.essai && fenetre.essai.scenario === "brouillon-compte")
            scenarios.etapeScenarioBrouillonCompte(r, uid, compte, chemin)
        if (fenetre.essai && fenetre.essai.scenario === "garde-serveur")
            console.log("scenario: brouillon enregistré", uid, "| modifiée", r.modifie,
                        "| gardées après", JSON.parse(boite.redactionsGardees()).length, "| note", r.note)
        if (fenetre.essai && fenetre.essai.scenario === "brouillon-auto")
            scenarios.etapeScenarioBrouillonAuto(r, uid)
        if (fenetre.essai && fenetre.essai.scenario === "coller-image") {
            console.log("scenario: brouillon enregistré", uid, "| note", r.note)
            Qt.quit()
        }
    }

    function onAgendasSynchronises(change, erreurs) {
        if (erreurs.length > 0 && fenetre.module === "agenda")
            fenetre.annoncer(qsTr("Agenda : %1").arg(erreurs.split("\n")[0]), true)
        if (fenetre.essai && fenetre.essai.scenario === "agenda-ecriture")
            fenetre.etapeEcriture()
        // « fiche:aaaa-mm-jj » : la fiche du premier événement de ce jour.
        if (fenetre.essai && fenetre.essai.scenario === "agenda" && identifiantsEssai.dossier.indexOf("fiche:") === 0
                && !fenetre.essai.fiche) {
            fenetre.essai.fiche = true
            vueAgenda.allerAuJour(identifiantsEssai.dossier.substring(6))
            Qt.callLater(function() {
                var fiches = vueAgenda.donnees.fiches || []
                var i = fiches.findIndex(function(f) { return (f.participants || []).length > 0 })
                vueAgenda.montrerFiche(Math.max(0, i))
            })
        }
        if (fenetre.essai && fenetre.essai.scenario === "agenda" && identifiantsEssai.dossier === "saisie"
                && !fenetre.essai.saisie) {
            fenetre.essai.saisie = true
            vueAgenda.nouvelEvenement(Qt.formatDate(new Date(), "yyyy-MM-dd"), 14 * 60, false)
        }
        if (fenetre.essai && fenetre.essai.scenario === "agenda") {
            var v = JSON.parse(boite.vueAgenda("semaine", Qt.formatDate(new Date(), "yyyy-MM-dd")))
            console.log("scenario: agendas synchronisés | changement", change, "| erreurs", JSON.stringify(erreurs),
                        "| agendas", JSON.parse(boite.agendas()).length, "| cette semaine", v.nombre,
                        "| titre", v.titre)
        }
    }

    function onEvenementEnregistre(ok, message) {
        if (fenetre.essai && fenetre.essai.scenario === "invitation")
            console.log("scenario: écriture", ok, JSON.stringify(message), "| réponse", fenetre.reponseInvitation)
        if (fenetre.reponseInvitation.length > 0) {
            var action = fenetre.reponseInvitation
            fenetre.reponseInvitation = ""
            if (ok) {
                var i = Object.assign({}, fenetre.invitation)
                if (action === "RETIRER") {
                    i.dansAgenda = false
                    fenetre.annoncer(qsTr("Réunion retirée de l'agenda."), false)
                } else {
                    i.maReponse = action
                    i.dansAgenda = action !== "DECLINED"
                    fenetre.annoncer(action === "DECLINED" ? qsTr("Invitation refusée : l'organisateur en est averti.")
                                                           : qsTr("Réponse envoyée à l'organisateur ; la réunion est dans l'agenda."), false)
                }
                fenetre.invitation = i
            } else {
                fenetre.annoncer(qsTr("Réponse impossible : %1").arg(message), true)
            }
        }
        if (fenetre.essai && fenetre.essai.scenario === "agenda-ecriture")
            console.log("scenario: écriture", fenetre.essai.etape || 0, ok, JSON.stringify(message))
    }

    // Pas parti faute de réseau (0.6.34) : la rédaction attend, cachée.
    function onEnvoiEnAttente(jeton, message) {
        if (fenetre.essai && fenetre.essai.scenario)
            console.log("scenario: envoi en attente :", message)
        var r = fenetre.redactions[jeton]
        if (r)
            r.mettreEnAttente(message)
        else
            messageEtat.texte = message
    }

    function onEchecRedaction(jeton, message) {
        if (fenetre.essai && fenetre.essai.scenario)
            console.log("scenario: échec de la rédaction :", message)
        var r = fenetre.redactions[jeton]
        if (r)
            r.echouer(message)
        else
            messageEtat.erreur = message
    }

    // Seules les lignes marquées changent : la liste n'est pas relue.
    function onLusModifies(uids, lu) {
        var liste = uids.split(",")
        for (var k = 0; k < liste.length; ++k) {
            var i = fenetre.rangDe(parseInt(liste[k]))
            if (i >= 0 && modeleMessages.get(i).lu !== lu)
                modeleMessages.setProperty(i, "lu", lu)
        }
        fenetre.majInfoDossier()
    }

    function onMarquageLuDiffere(uid, secondes) {
        minuterieLu.uid = uid
        minuterieLu.interval = secondes * 1000
        minuterieLu.restart()
    }

    function onPieceAJoindre(url) {
        // Copiée ou glissée (0.6.45) : rien à ouvrir.
        if (fenetre.pieceCible === "copier" || fenetre.pieceCible === "glisser") {
            fenetre.pieceDisponible(url)
            if (fenetre.essai && fenetre.essai.scenario === "copier-piece")
                console.log("scenario: piece prete", url)
            return
        }
        var r = fenetre.redactions[fenetre.pieceCible]
        if (!r) {
            r = fenetre.ouvrirRedaction(boite.compteCourant > 0 ? boite.compteCourant
                                                                : fenetre.comptesConnus[0].compte)
            r.pret()
        }
        fenetre.pieceCible = ""
        r.ajouterFichiers([url])
        if (fenetre.essai && fenetre.essai.scenario === "joindre") {
            console.log("scenario: pièces de la rédaction :", JSON.stringify(r.pieces.map(function(p) { return p.nom })))
            // Puis ouverte depuis la rédaction, pour la vérifier (0.6.9).
            r.ouvrirPiece(r.pieces[0])
            console.log("scenario: ouverture depuis la rédaction | risquée", r.pieces[0].risquee, "|", r.note)
        }
        if (r.conteneur && r.conteneur.raise) {
            r.conteneur.raise()
            r.conteneur.requestActivate()
        }
        messageEtat.texte = qsTr("Pièce jointe ajoutée au message « %1 ».").arg(r.objetActuel())
    }

    // Courriels joints en .eml (cf. Main.joindreMessages) : la rédaction est
    // déjà ouverte ; fermée entre-temps, rien ne se fait.
    function onMessagesAJoindre(jeton, urls, erreurs) {
        var r = fenetre.redactions[jeton]
        if (!r)
            return
        var liste = []
        try { liste = JSON.parse(urls) } catch (e) { liste = [] }
        if (liste.length > 0)
            r.ajouterFichiers(liste)
        if (erreurs.length > 0)
            r.signaler(liste.length > 0 ? qsTr("Certains messages n'ont pas pu être joints : %1").arg(erreurs)
                                        : qsTr("Message non joint : %1").arg(erreurs), true)
        else
            r.signaler(liste.length > 1 ? qsTr("%1 messages joints.").arg(liste.length) : qsTr("Message joint."), false)
        if (fenetre.essai && fenetre.essai.scenario === "joindre-message")
            console.log("scenario: messages joints :", JSON.stringify(r.pieces.map(function(p) { return p.nom })),
                        "| erreurs :", erreurs)
    }

    function onPieceEcrite(url, chemin, ouvrir) {
        if (ouvrir) {
            // Le logiciel d'« Ouvrir avec… », ou celui retenu pour
            // l'extension ; à défaut, ou s'il a disparu, celui du système.
            var nom = chemin.replace(/\\/g, "/").split("/").pop()
            var choisi = fenetre.ouvertureAvec
            fenetre.ouvertureAvec = null
            var programme = choisi && choisi.extension === fenetre.extensionDe(nom) ? choisi.programme
                          : Qt.platform.os === "android" ? "" : fenetre.logicielPour(nom)
            if (programme.length > 0 && lanceur.lancer(programme, chemin)) {
                messageEtat.texte = qsTr("Ouverture de %1 avec %2…").arg(chemin).arg(lanceur.nom(programme))
            } else if (!lanceur.ouvrir(chemin)) {
                messageEtat.erreur = qsTr("Aucun logiciel n'a pu ouvrir %1.").arg(chemin)
            } else {
                messageEtat.texte = programme.length > 0
                        ? qsTr("%1 n'a pas pu être lancé : ouverture de %2 avec le logiciel du système…")
                          .arg(lanceur.nom(programme)).arg(chemin)
                        : qsTr("Ouverture de %1…").arg(chemin)
            }
        } else {
            // Sous Android, la pièce attend dans un fichier de travail d'être
            // recopiée dans le document choisi (0.7.5).
            var relais = lanceur.terminerEnregistrement(chemin)
            if (!relais.relaye)
                messageEtat.texte = qsTr("Pièce jointe enregistrée : %1").arg(chemin)
            else if (relais.erreur.length === 0)
                messageEtat.texte = qsTr("Pièce jointe enregistrée : %1").arg(relais.nom)
            else
                fenetre.annoncer(qsTr("Pièce jointe non enregistrée : %1").arg(relais.erreur), true)
        }
        if (fenetre.essai && fenetre.essai.scenario === "pieces")
            console.log("scenario: piece ecrite", chemin, ouvrir)
    }

    // Recherche dans toutes les boîtes : un dossier de plus a répondu. La
    // liste n'est reposée que s'il a trouvé quelque chose, ou à la fin ;
    // elle garde sa position si l'on s'y est déplacé.
    function onResultatsPartout(compte, chemin, texte, uids, restants) {
        if (!fenetre.rechercheGlobale || texte !== fenetre.recherche)
            return
        fenetre.dossiersFaits += 1
        if (uids.length > 0) {
            var trouves = fenetre.trouvesPartout
            trouves[compte + "\n" + chemin] = uids.split(",").map(Number)
            fenetre.trouvesPartout = trouves
        }
        var fini = fenetre.dossiersFaits >= fenetre.dossiersPartout
        if (uids.length > 0 || fini)
            fenetre.poserResultats()
        messageEtat.texte = fenetre.etatRecherchePartout()
        if (fini && fenetre.essai && fenetre.essai.scenario === "recherche-lente") {
            console.log("scenario: toutes les boîtes, fin après", scenarios.secondesDepuis(fenetre.essai.depart),
                        "s | résultats", modeleMessages.count, "| inachevés", fenetre.inachevesPartout.length,
                        "| compte", fenetre.compteParId(compte).etat, "|", messageEtat.dernier)
            scenarios.plusTard(8000, Qt.quit)
        }
        if (fenetre.essai && fenetre.essai.scenario === "recherche-serveur") {
            console.log("scenario: serveur,", chemin, ":", uids.length > 0 ? uids.split(",").length : 0,
                        "| restants", restants, "| liste", modeleMessages.count)
            if (fini) {
                var dossiers = {}
                for (var i = 0; i < modeleMessages.count; ++i)
                    dossiers[modeleMessages.get(i).chemin] = true
                console.log("scenario: fin |", messageEtat.dernier, "| dossiers", Object.keys(dossiers).join(", "),
                            "| premier :", modeleMessages.count > 0 ? modeleMessages.get(0).sujet : "—")
                Qt.quit()
            }
        }
    }

    // Ce que le serveur a trouvé dans le texte des messages, ajouté aux
    // résultats de l'index si la recherche n'a pas changé entre-temps.
    function onResultatsServeur(compte, chemin, texte, uids) {
        if (fenetre.essai && fenetre.essai.scenario === "recherche")
            console.log("scenario: le serveur trouve", uids.length > 0 ? uids.split(",").length : 0,
                        "message(s) pour", texte)
        if (texte !== fenetre.recherche || compte !== boite.compteCourant || chemin !== boite.dossierCourant)
            return
        fenetre.uidsServeur = uids.length > 0 ? uids.split(",").map(Number) : []
        fenetre.poserResultats()
        if (fenetre.rechercheNonLusSeuls)
            messageEtat.texte = qsTr("Non lus seulement : %1.")
                    .arg(fenetre.accord(modeleMessages.count, qsTr("message"), qsTr("messages")))
        else
            messageEtat.texte = qsTr("Recherche « %1 » : %2%3.").arg(texte)
                    .arg(fenetre.accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats")))
                    .arg(boite.rechercheApprochee() ? qsTr(", fautes de frappe tolérées sur le poste") : "")
        if (fenetre.essai && fenetre.essai.scenario === "recherche-lente" && !fenetre.essai.partout) {
            // `rechercheInachevee`, s'il vient, suit ce signal : le bilan
            // attend qu'il soit passé.
            fenetre.essai.partout = true
            Qt.callLater(function() {
                console.log("scenario: dossier actif, le serveur rend", uids.length > 0 ? uids.split(",").length : 0,
                            "UID après", scenarios.secondesDepuis(fenetre.essai.depart), "s | compte",
                            fenetre.compteParId(compte).etat, "|", messageEtat.dernier)
                // Huit secondes pour une capture de la barre d'état, puis
                // toutes les boîtes.
                scenarios.plusTard(8000, function() {
                    fenetre.essai.depart = Date.now()
                    colonneListe.porteeRecherche.currentIndex = 2
                    fenetre.lancerRecherche()
                    console.log("scenario: toutes les boîtes, dossiers à interroger", fenetre.dossiersPartout,
                                "|", messageEtat.dernier)
                })
            })
        }
        if (fenetre.essai && fenetre.essai.scenario === "recherche") {
            console.log("scenario: liste après le serveur :", modeleMessages.count, "| premier :",
                        modeleMessages.count > 0 ? modeleMessages.get(0).sujet : "—")
            // Chaque tri, ses trois premières lignes.
            for (var t = 0; t < fenetre.trisRecherche.length; ++t) {
                var cle = fenetre.trisRecherche[t].cle
                fenetre.trierRecherche(cle)
                var tete = []
                for (var r = 0; r < Math.min(3, modeleMessages.count); ++r) {
                    var m = modeleMessages.get(r)
                    tete.push(new Date(m.h * 1000).toISOString().slice(0, 10) + " " + m.taille + " o "
                              + (m.expediteur || m.adresse) + " — " + m.sujet)
                }
                console.log("scenario: tri", cle, "(" + modeleMessages.count + ") :", tete.join(" | "))
            }
            fenetre.trierRecherche("recents")
            Qt.quit()
        }
    }

    // Du nouveau courrier (0.6.2) : une notification si la fenêtre n'est pas
    // au premier plan. Pas sous Android, où MMail ne relève pas le courrier
    // en arrière-plan.
    function onNouveauCourrier(compte, nombre, expediteur, sujet) {
        var titre = nombre > 1 ? qsTr("%1 nouveaux messages").arg(nombre)
                               : qsTr("Nouveau message de %1").arg(expediteur)
        var texte = nombre > 1 ? qsTr("Dernier : %1 — %2").arg(expediteur).arg(sujet) : sujet
        var montrer = reglages.notifications && !fenetre.active && Qt.platform.os !== "android"
        var faite = montrer ? notifieur.notifier(titre, texte) : false
        if (fenetre.essai && fenetre.essai.scenario === "notification")
            scenarios.etapeScenarioNotification(nombre, expediteur, sujet, montrer, faite)
    }

    // Des filtres ont agi : leurs déplacements, lancés par le noyau, rendront
    // chacun « deplacementTermine », comme ceux de l'interface.
    function onFiltresAppliques(compte, touches, deplacements) {
        fenetre.deplacementsEnVol += deplacements
        if (touches > 0)
            messageEtat.texte = qsTr("Filtres : %1.").arg(fenetre.accord(touches, qsTr("message trié"), qsTr("messages triés")))
        if (fenetre.essai && fenetre.essai.scenario === "filtres")
            console.log("scenario: filtres appliqués", compte, touches, deplacements)
    }

    function onDeplacementTermine(nombre, erreurs, annulable) {
        fenetre.deplacementsEnVol = Math.max(0, fenetre.deplacementsEnVol - 1)
        if (fenetre.deplacementsEnVol === 0)
            fenetre.enDeplacement = ({})
        // En échec, les lignes retirées d'avance doivent revenir : le noyau
        // ne les a jamais vues partir, il faut la liste entière.
        fenetre.rafraichirListe(erreurs.length > 0)
        if (erreurs.length === 0)
            messageEtat.texte = fenetre.accord(nombre, qsTr("message déplacé."), qsTr("messages déplacés."))
                    + (annulable && !fenetre.tactile ? " " + qsTr("Ctrl+Z pour annuler.") : "")
        if (fenetre.essai && fenetre.essai.scenario === "annuler")
            scenarios.etapeScenarioAnnuler("deplacement", nombre, erreurs, annulable)
        if (fenetre.essai && fenetre.essai.scenario) {
            console.log("scenario: deplacement termine", nombre, erreurs)
            scenarios.etapeScenario()
            if (fenetre.essai.scenario === "glisser")
                scenarios.etapeScenarioGlisser()
            if (fenetre.essai.scenario === "corbeille-ligne")
                scenarios.etapeScenarioCorbeille()
            if (fenetre.essai.scenario === "vider-dossier")
                scenarios.etapeScenarioViderDossier()
            if (fenetre.essai.scenario === "vider-partiellement")
                scenarios.etapeScenarioViderPartiellement()
            if (fenetre.essai.scenario === "glisser-ligne")
                scenarios.etapeScenarioGlisserLigne()
            if (fenetre.essai.scenario === "filtres")
                scenarios.etapeScenarioFiltres()
        }
    }

    // Ctrl+Z fait : les messages sont revenus dans leur dossier — dont la
    // liste est relue s'il est ouvert —, sinon pourquoi.
    function onAnnulationTerminee(nombre, absents, erreurs) {
        fenetre.rafraichirListe()
        if (erreurs.length > 0)
            messageEtat.erreur = erreurs
        else if (nombre === 0)
            messageEtat.erreur = qsTr("Rien n'est rétabli : les messages ne sont plus là où ils avaient été mis.")
        else
            messageEtat.texte = fenetre.accord(nombre, qsTr("message rétabli."), qsTr("messages rétablis."))
                    + (absents > 0 ? " " + fenetre.accord(absents, qsTr("introuvable, déplacé ou effacé depuis."),
                                                          qsTr("introuvables, déplacés ou effacés depuis.")) : "")
        if (fenetre.essai && fenetre.essai.scenario === "annuler")
            scenarios.etapeScenarioAnnuler("annulation", nombre, erreurs, absents)
    }

    function onDossierCree(compte, chemin, nom) {
        messageEtat.texte = qsTr("Dossier « %1 » créé.").arg(nom)
        if (fenetre.essai && fenetre.essai.scenario === "sous-dossier") {
            // Laisser le temps à l'arborescence de se redessiner.
            Qt.callLater(function() {
                var ligne = null
                for (var i = 0; i < modeleArborescence.count; ++i) {
                    var l = modeleArborescence.get(i)
                    if (l.genre === "dossier" && l.compte === compte && l.chemin === chemin)
                        ligne = l
                }
                console.log("scenario: créé", chemin, "| dans l'arborescence :", ligne !== null,
                            ligne ? "| nom : " + ligne.nom + " | profondeur : " + ligne.profondeur : "")
                dlgNouveauDossier.ouvrir(compte, "INBOX", qsTr("Boîte de réception"))
                dlgNouveauDossier.champNouveauDossier.text = nom
                dlgNouveauDossier.creer()
                console.log("scenario: second essai du même nom :", dlgNouveauDossier.motif)
                Qt.quit()
            })
        }
        // Scénario « renommer-dossier » : le dossier d'essai reçoit un
        // sous-dossier, devient favori et s'ouvre, puis les refus sont
        // éprouvés avant le renommage lui-même (suite dans onDossierRenomme).
        if (fenetre.essai && fenetre.essai.scenario === "renommer-dossier") {
            Qt.callLater(function() {
                if (!fenetre.essai.enfant) {
                    fenetre.essai.enfant = true
                    fenetre.essai.parent = chemin
                    dlgNouveauDossier.ouvrir(compte, chemin, nom)
                    dlgNouveauDossier.champNouveauDossier.text = "Sous-dossier"
                    dlgNouveauDossier.creer()
                    return
                }
                boite.epinglerDossier(compte, fenetre.essai.parent, true)
                fenetre.ouvrirDossier(compte, chemin)
                console.log("scenario: refus pour INBOX :", boite.motifRenommage(compte, "INBOX"))
                console.log("scenario: motif pour le dossier d'essai :", JSON.stringify(boite.motifRenommage(compte, fenetre.essai.parent)))
                dlgRenommerDossier.ouvrir(compte, fenetre.essai.parent, identifiantsEssai.dossier)
                dlgRenommerDossier.champNom.text = "a/b"
                dlgRenommerDossier.renommer()
                console.log("scenario: refus de « a/b » :", dlgRenommerDossier.motif)
                dlgRenommerDossier.champNom.text = identifiantsEssai.dossier
                dlgRenommerDossier.renommer()
                console.log("scenario: refus du même nom :", dlgRenommerDossier.motif)
                dlgRenommerDossier.champNom.text = identifiantsEssai.dossier + " bis"
                dlgRenommerDossier.renommer()
                console.log("scenario: demande partie :", dlgRenommerDossier.motif === "", "| dialogue ouvert :", dlgRenommerDossier.visible)
            })
        }
    }

    function onDossierRenomme(compte, ancien, nouveau, nom) {
        messageEtat.texte = qsTr("Dossier renommé en « %1 ».").arg(nom)
        if (fenetre.essai && fenetre.essai.scenario === "renommer-dossier") {
            Qt.callLater(function() {
                var lignes = []
                for (var i = 0; i < modeleArborescence.count; ++i) {
                    var l = modeleArborescence.get(i)
                    if (l.genre === "dossier" && l.compte === compte
                            && (l.chemin === nouveau || l.chemin.indexOf(nouveau) === 0 || l.chemin.indexOf(ancien) === 0))
                        lignes.push(l.chemin + " (" + l.nom + ", favori : " + l.favori + ")")
                }
                console.log("scenario: renommé", ancien, "→", nouveau, "| arborescence :", lignes.join(" ; "))
                console.log("scenario: dossier ouvert :", boite.dossierCourant)
                Qt.quit()
            })
        }
    }

    // Messages effacés pour de bon (0.6.24), de la corbeille ou des
    // indésirables : comme un déplacement, les lignes retirées d'avance
    // reviennent en cas d'échec.
    function onMessagesEffaces(compte, chemin, nombre, erreur) {
        fenetre.deplacementsEnVol = Math.max(0, fenetre.deplacementsEnVol - 1)
        if (fenetre.deplacementsEnVol === 0)
            fenetre.enDeplacement = ({})
        fenetre.rafraichirListe(erreur.length > 0)
        if (erreur.length === 0)
            messageEtat.texte = fenetre.accord(nombre, qsTr("message effacé définitivement."),
                                               qsTr("messages effacés définitivement."))
        if (fenetre.essai && fenetre.essai.scenario === "vider-partiellement")
            scenarios.effacementScenarioViderPartiellement(nombre, erreur)
    }

    function onPurgePreparee(compte, chemin, nombre, erreur) {
        dlgViderPartiellement.decompte(compte, chemin, nombre, erreur)
    }

    function onCorbeillesVidees(nombre) {
        fenetre.messagesVides += nombre
        fenetre.rafraichirListe()
        messageEtat.texte = fenetre.accord(fenetre.messagesVides,
            qsTr("message effacé des corbeilles et indésirables."),
            qsTr("messages effacés des corbeilles et indésirables."))
        if (fenetre.essai && fenetre.essai.scenario === "vidage")
            scenarios.bilanScenarioVidage("vidées, " + nombre + " message(s) | " + messageEtat.dernier)
        if (fenetre.essai && fenetre.essai.scenario === "vider-dossier")
            scenarios.bilanScenarioViderDossier(nombre)
    }

    // Le serveur n'a pas fini de chercher dans un dossier (0.6.16) : ses
    // résultats sont ceux de l'index, et la barre d'état le dit. Le compte
    // reste connecté.
    function onRechercheInachevee(compte, chemin, dossier, texte, motif) {
        if (texte !== fenetre.recherche)
            return
        var c = fenetre.compteParId(compte)
        var nom = (c ? c.adresse + " › " : "") + dossier
        if (fenetre.rechercheGlobale) {
            // Le bilan vient avec `resultatsPartout`, qui suit.
            fenetre.inachevesPartout = fenetre.inachevesPartout.concat([{ nom: nom, motif: motif }])
            return
        }
        if (compte !== boite.compteCourant || chemin !== boite.dossierCourant)
            return
        messageEtat.texte = qsTr("Recherche « %1 » : %2 — le serveur n'a pas fini de chercher dans « %3 » (%4) : résultats des messages déjà sur le poste.")
                .arg(texte).arg(fenetre.accord(modeleMessages.count, qsTr("résultat"), qsTr("résultats")))
                .arg(nom).arg(motif)
    }

    function onEchec(compte, etape, message) {
        if (fenetre.essai && fenetre.essai.scenario === "vidage")
            scenarios.bilanScenarioVidage("échec du compte " + compte + " | étape " + etape + " | " + message)
        // Session perdue, ou serveur injoignable pour un compte déjà là : on
        // retentera dans une minute. Pas pendant la modification d'un compte,
        // ni pour un compte nouveau (sa fenêtre revient), ni pour un mot de
        // passe refusé.
        if ((etape === "reseau" || etape === "connexion") && fenetre.compteParId(compte)
                && !fenetre.modificationEnCours)
            fenetre.prevoirReconnexion()
        if (etape === "tri") {
            // Le compte des déplacements en cours n'est pas touché ici : un
            // déplacement rend toujours « deplacementTermine », réussi ou
            // non ; un « tri » échoué peut aussi être un marquage.
            fenetre.rafraichirListe()
        } else if (etape === "identifiants") {
            // Mot de passe ou jeton refusé, sans effacer d'office celui du
            // coffre — il a pu changer côté serveur. Après un geste de la
            // personne (compte nouveau, modification, « Se connecter… »,
            // reconnexion), la fenêtre du compte revient ; après une connexion
            // automatique, le compte reste en « erreur » et la barre d'état dit
            // quoi faire (0.6.31).
            var c = fenetre.compteParId(compte)
            var modifie = fenetre.modificationEnCours && fenetre.modificationEnCours.id === compte
            var geste = !c || modifie || fenetre.gesteEnCours(c.adresse)
            if (modifie)
                fenetre.modificationEnCours = null
            if (c)
                fenetre.finGeste(c.adresse)
            if (geste)
                fenetre.demanderCompte(c ? c : fenetre.dernierDemande, message)
            else
                // Le noyau commence le motif par l'adresse : une seule fois.
                fenetre.signalerErreurCompte(c.adresse, message.replace(c.adresse + " : ", ""))
        } else if (etape === "connexion" && fenetre.modificationEnCours
                   && fenetre.modificationEnCours.id === compte) {
            // Nouveau serveur de lecture injoignable : la fenêtre de
            // modification revient, avec le motif.
            var m = fenetre.modificationEnCours
            fenetre.modificationEnCours = null
            fenetre.demanderCompte({ id: m.id, adresse: m.adresse, hote: m.hote, hoteEnvoi: m.hoteEnvoi },
                                   message, true)
        } else if (etape === "connexion" && fenetre.dernierDemande
                   && !fenetre.compteParId(compte)) {
            // Premier essai d'un compte nouveau : il n'a pas été conservé,
            // on rouvre le dialogue tel qu'il était.
            fenetre.demanderCompte(fenetre.dernierDemande, message)
        } else if (etape === "connexion" && !fenetre.compteParId(compte)) {
            // Premier essai d'un compte sans fenêtre à rouvrir (Microsoft
            // 365, Google) : il n'a pas été conservé. Rien ne le disait, et
            // « Connexion de … » restait affiché (13/11/2026, Exchange Online
            // muet pendant une panne).
            messageEtat.erreur = qsTr("Compte non ajouté : %1. Réessayez plus tard par le menu « Comptes ».").arg(message)
            if (fenetre.essai && fenetre.essai.scenario)
                console.log("scenario: compte non ajouté |", messageEtat.dernier)
        } else if (etape === "message") {
            fenetre.afficherTexte("")
        }
    }
}
