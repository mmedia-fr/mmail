// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves des connexions que MMail ouvre de lui-même (ConnexionsAutomatiques.qml,
// 0.8.0) : la sauvegarde automatique de la configuration chez M-Media et la
// recherche des nouvelles versions auprès de GitHub. Activées, elles partent ;
// coupées par leur réglage, pour la machine ou en contrôle de fabrication,
// rien ne part : ni sauvegarde, ni recherche d'une sauvegarde au premier
// compte d'un profil neuf, ni demande de version. La sauvegarde demandée par
// le menu reste permise.
//
// Le noyau est remplacé par des objets qui notent ce qu'on leur demande :
// `miseAJour.verifier()` est la demande à GitHub, `boite.chercherSauvegardes`
// la demande au service de sauvegarde, et `fenetre.sauvegarderConfiguration`
// le seul chemin vers son dépôt (Main.qml le garde encore par
// `sauvegardePermise`). Délais ramenés à 30 ms.
import QtQuick
import QtTest
import "../qml" as Interface

Item {
    id: racine

    // Propriétés du contexte que pose cpp/main.cpp.
    property bool avisVersion: true
    property bool sauvegardeAutomatiquePoste: true
    property bool modeControle: false

    QtObject {
        id: fenetre
        property var essai: null
        property bool rechercheSauvegarde: false
        property var appels: []
        function nettoyerMisesAJour() { appels = appels.concat(["nettoyer"]) }
        function sauvegarderConfiguration(demandee) { appels = appels.concat(["sauvegarder:" + demandee]) }
    }
    QtObject {
        id: boite
        property var appels: []
        property string listeComptes: '[{"id": 3, "etat": "erreur"}, {"id": 7, "etat": "pret"}]'
        function comptes() { return listeComptes }
        function chercherSauvegardes(compte) { appels = appels.concat(["chercher:" + compte]) }
    }
    QtObject {
        id: miseAJour
        property int demandes: 0
        function verifier() { demandes += 1 }
    }
    // Réglages de l'utilisateur (Settings de Main.qml), à leur valeur par
    // défaut : activés.
    QtObject {
        id: reglagesSauvegarde
        property bool automatique: true
        property bool aChercher: false
    }
    QtObject {
        id: reglagesMiseAJour
        property bool automatique: true
    }

    Interface.ConnexionsAutomatiques {
        id: connexionsEssai
        premiereRecherche: 30
        intervalleRecherche: 30
        intervalleSauvegarde: 30
    }

    TestCase {
        name: "ConnexionsAutomatiques"

        function init() {
            racine.avisVersion = true
            racine.sauvegardeAutomatiquePoste = true
            racine.modeControle = false
            reglagesSauvegarde.automatique = true
            reglagesSauvegarde.aChercher = false
            reglagesMiseAJour.automatique = true
            fenetre.essai = null
            fenetre.rechercheSauvegarde = false
            remettreACompter()
        }
        function remettreACompter() {
            fenetre.appels = []
            boite.appels = []
            miseAJour.demandes = 0
        }
        function sauvegardesAutomatiques() {
            return fenetre.appels.filter(function(a) { return a === "sauvegarder:false" }).length
        }

        function test_activees_par_defaut() {
            verify(connexionsEssai.sauvegardeAutomatique)
            verify(connexionsEssai.rechercheVersions)
            tryVerify(function() { return miseAJour.demandes >= 2 }, 3000, "la recherche de version part, puis revient")
            tryVerify(function() { return sauvegardesAutomatiques() >= 2 }, 3000, "la sauvegarde automatique part")
            verify(connexionsEssai.sauvegardePermise(false))
            reglagesSauvegarde.aChercher = true
            verify(connexionsEssai.chercherAuDemarrage(7), "profil neuf : la recherche d'une sauvegarde part")
            compare(boite.appels, ["chercher:7"])
            verify(fenetre.rechercheSauvegarde)
            verify(!connexionsEssai.chercherAuDemarrage(7), "une seule recherche à la fois")
            compare(boite.appels.length, 1)
        }

        function test_sauvegarde_coupee_par_son_reglage() {
            reglagesSauvegarde.automatique = false
            remettreACompter()
            verify(!connexionsEssai.sauvegardeAutomatique)
            verify(!connexionsEssai.sauvegardeCoupeePoste, "le réglage de l'utilisateur, pas la machine")
            wait(400)
            compare(sauvegardesAutomatiques(), 0, "aucune sauvegarde ne part d'elle-même")
            verify(!connexionsEssai.sauvegardePermise(false), "Main.qml refuse aussi l'envoi automatique")
            verify(connexionsEssai.sauvegardePermise(true), "la sauvegarde demandée par le menu reste permise")
            reglagesSauvegarde.aChercher = true
            verify(!connexionsEssai.chercherAuDemarrage(7))
            compare(boite.appels.length, 0, "profil neuf : aucune recherche de sauvegarde")
            verify(miseAJour.demandes > 0, "la recherche de version suit son propre réglage")
        }

        function test_recherche_coupee_par_son_reglage() {
            reglagesMiseAJour.automatique = false
            remettreACompter()
            verify(!connexionsEssai.rechercheVersions)
            wait(400)
            compare(miseAJour.demandes, 0, "aucune demande à GitHub")
            verify(sauvegardesAutomatiques() > 0, "la sauvegarde suit son propre réglage")
        }

        function test_coupees_pour_la_machine() {
            racine.sauvegardeAutomatiquePoste = false
            racine.avisVersion = false
            remettreACompter()
            verify(connexionsEssai.sauvegardeCoupeePoste)
            verify(connexionsEssai.versionsCoupeesPoste)
            verify(!connexionsEssai.sauvegardeAutomatique, "le réglage de l'utilisateur, activé, n'y peut rien")
            verify(!connexionsEssai.rechercheVersions)
            wait(400)
            compare(sauvegardesAutomatiques(), 0)
            compare(miseAJour.demandes, 0)
            reglagesSauvegarde.aChercher = true
            connexionsEssai.poserSauvegarde(true)
            verify(!connexionsEssai.chercherAuDemarrage(7))
            compare(boite.appels.length, 0)
            verify(connexionsEssai.sauvegardePermise(true), "le menu reste permis")
        }

        function test_mode_controle() {
            racine.modeControle = true
            remettreACompter()
            wait(400)
            compare(sauvegardesAutomatiques(), 0)
            compare(miseAJour.demandes, 0)
            reglagesSauvegarde.aChercher = true
            verify(!connexionsEssai.chercherAuDemarrage(7))
            compare(boite.appels.length, 0)
        }

        // Rallumée par le menu sur un profil neuf qui n'a pas encore cherché :
        // la recherche part avec le premier compte connecté.
        function test_rallumee_sur_un_profil_neuf() {
            reglagesSauvegarde.automatique = false
            reglagesSauvegarde.aChercher = true
            remettreACompter()
            connexionsEssai.poserSauvegarde(true)
            verify(reglagesSauvegarde.automatique)
            compare(boite.appels, ["chercher:7"])
            connexionsEssai.poserSauvegarde(false)
            verify(!reglagesSauvegarde.automatique)
            connexionsEssai.poserRechercheVersions(false)
            verify(!reglagesMiseAJour.automatique)
            verify(!connexionsEssai.rechercheVersions)
        }

        // Pendant une épreuve, la sauvegarde automatique ne part que dans la
        // sienne (scénario « sauvegarde » de Scenarios.qml).
        function test_epreuves() {
            fenetre.essai = { scenario: "aller-retour" }
            remettreACompter()
            wait(300)
            compare(sauvegardesAutomatiques(), 0)
            fenetre.essai = { scenario: "sauvegarde" }
            tryVerify(function() { return sauvegardesAutomatiques() > 0 }, 3000)
        }
    }
}
