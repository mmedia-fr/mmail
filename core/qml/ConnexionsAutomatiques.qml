// SPDX-License-Identifier: GPL-3.0-or-later
// Connexions que MMail ouvre de lui-même, sans geste de l'utilisateur (0.8.0,
// cf. CONFIDENTIALITE.md à la racine du dépôt) : la sauvegarde automatique de
// la configuration chez le service de M-Media, et la recherche des nouvelles
// versions auprès de GitHub. Tout le reste part d'un geste de l'utilisateur
// (un compte ajouté, un message ouvert, un menu) vers un serveur qu'il a
// choisi.
//
// Chacune a son réglage dans le menu « Réglages », activé par défaut : un
// poste déjà installé, qui n'a pas la valeur, garde le comportement d'avant.
// Chacune peut aussi être coupée pour toute la machine (`SauvegardeAutomatique`
// et `AvisVersion` à 0, cf. cpp/main.cpp), ce que fait l'installation pour
// tous les utilisateurs dont la case a été décochée. Coupée, aucune demande
// ne part d'elle-même vers le service : la sauvegarde et la restauration
// demandées par le menu restent possibles.
//
// Les noms employés sans être déclarés ici (fenetre, boite, miseAJour,
// reglagesSauvegarde, reglagesMiseAJour, et les propriétés du contexte
// modeControle, avisVersion et sauvegardeAutomatiquePoste) sont ceux de
// Main.qml et de cpp/main.cpp, où « ConnexionsAutomatiques { id:
// connexionsAuto } » l'instancie ; core/essais-qml/tst_connexions_automatiques.qml
// les remplace pour l'éprouver seul.
import QtQuick

Item {
    id: connexions

    // Coupées pour la machine par son administrateur, ou à l'installation.
    readonly property bool sauvegardeCoupeePoste: typeof sauvegardeAutomatiquePoste !== "undefined"
                                                 && !sauvegardeAutomatiquePoste
    readonly property bool versionsCoupeesPoste: typeof avisVersion !== "undefined" && !avisVersion
    // En contrôle de fabrication, rien ne part de lui-même.
    readonly property bool controle: typeof modeControle !== "undefined" && modeControle
    // Ce qui vaut sur ce poste : le réglage de l'utilisateur, sauf coupure
    // pour la machine.
    readonly property bool sauvegardeAutomatique: reglagesSauvegarde.automatique && !sauvegardeCoupeePoste
    readonly property bool rechercheVersions: reglagesMiseAJour.automatique && !versionsCoupeesPoste

    // Délais, raccourcis par les épreuves.
    property int premiereRecherche: 15000
    property int intervalleRecherche: 24 * 3600 * 1000
    property int intervalleSauvegarde: 60000

    // Avis de nouvelle version : un quart de minute après le démarrage, puis
    // une fois par jour. La première fois, les paquets d'une version déjà
    // installée ou abandonnée sont d'abord effacés du poste.
    Timer {
        id: minuteurVersions
        property bool premiere: true
        interval: connexions.premiereRecherche
        running: connexions.rechercheVersions && !connexions.controle
        repeat: true
        onTriggered: {
            if (premiere)
                fenetre.nettoyerMisesAJour()
            premiere = false
            interval = connexions.intervalleRecherche
            miseAJour.verifier()
        }
    }

    // Sauvegarde automatique : chaque minute, ce qui a changé part ; rien ne
    // part si rien n'a changé. Pas pendant une épreuve, sauf la sienne.
    Timer {
        id: minuteurSauvegarde
        interval: connexions.intervalleSauvegarde
        repeat: true
        running: connexions.sauvegardeAutomatique && !connexions.controle
                 && (!fenetre.essai || fenetre.essai.scenario === "sauvegarde")
        onTriggered: fenetre.sauvegarderConfiguration(false)
    }

    /// Une sauvegarde peut-elle partir ? Toujours quand elle est demandée par
    /// le menu ; d'elle-même, seulement si le réglage le permet. Main.qml s'en
    /// assure encore au moment d'envoyer (cf. sauvegarderConfiguration).
    function sauvegardePermise(demandee) {
        return demandee || (sauvegardeAutomatique && !controle)
    }

    /// Profil parti de zéro : le premier compte connecté cherche une
    /// sauvegarde à reprendre (cf. ReactionsNoyau.onConnecte). C'est une
    /// demande au service : elle suit le même réglage. Vrai si elle part.
    function chercherAuDemarrage(compte) {
        if (!reglagesSauvegarde.aChercher || fenetre.rechercheSauvegarde || !sauvegardePermise(false))
            return false
        fenetre.rechercheSauvegarde = true
        boite.chercherSauvegardes(compte)
        return true
    }

    /// Réglage changé par le menu. Rallumée sur un profil neuf qui n'a pas
    /// encore cherché de sauvegarde, la recherche part aussitôt avec le
    /// premier compte connecté, sinon à la prochaine connexion — d'ici là,
    /// rien ne se sauvegarde, comme au premier démarrage.
    function poserSauvegarde(oui) {
        reglagesSauvegarde.automatique = oui
        if (!oui || !reglagesSauvegarde.aChercher)
            return
        var comptes = []
        try {
            comptes = JSON.parse(boite.comptes())
        } catch (e) {
            comptes = []
        }
        var pret = comptes.filter(function(c) { return c.etat === "pret" })[0]
        if (pret)
            chercherAuDemarrage(pret.id)
    }

    function poserRechercheVersions(oui) {
        reglagesMiseAJour.automatique = oui
    }
}
