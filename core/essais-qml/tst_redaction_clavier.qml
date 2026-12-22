// SPDX-License-Identifier: GPL-3.0-or-later
// Épreuves du clavier de la fenêtre de rédaction (Redaction.qml), avec les
// doublures de tst_redaction_envoi.qml : Échap ferme la rédaction, comme
// Outlook, sans perdre un message modifié (revue de l'interface du 08/12).
import QtQuick
import QtQuick.Controls
import QtTest
import "../qml" as Interface

Item {
    id: racine
    width: 1200
    height: 700

    // Ce que la fenêtre de rédaction lit de la fenêtre principale.
    QtObject {
        id: fenetre
        property bool tactile: false
        property real tailleBase: 10
        property real tailleRedaction: 11
        property string policeRedaction: "Sans"
        property font font: Qt.font({ family: "Sans", pointSize: 10 })
        property var palette: ({ window: "#ffffff", base: "#ffffff", windowText: "#000000", buttonText: "#000000",
                                 button: "#f0f0f0", highlight: "#3060c0", highlightedText: "#ffffff", text: "#000000" })
        property color couleurAlerte: "#c0392b"
        property bool fermetureApresEnvoi: false
        property var expediteursConnus: [{ compte: 1, adresse: "essai@exemple.fr", compteAdresse: "essai@exemple.fr" }]
        property int majs: 0
        function identiteExpediteur(c) {
            return { nom: "Essai", nouvelle: { signature: "", html: "" }, reponse: { signature: "", html: "" } }
        }
        function majEnvois() { majs += 1 }
        function annoncer(texte, erreur) {}
        function valeurOu(cle, defaut) { return defaut }
        function largeurMenu(menu) { return 200 }
        function zoomDe(zone) { return 1 }
        function tailleLisible(octets) { return octets + " o" }
        function signaturesNommees() { return [] }
        function heureEnvoi(t) { return "" }
        function logicielPour(nom) { return "" }
        function suggestionsOrthographe(mot) { return [] }
        function ajouterAuDictionnaire(mot) {}
        function poserZoom(zone, valeur) {}
        function dessinerTrombone(ctx, w, h, encre) {}
        function signeParDefaut(adresse) { return false }
        function chiffreParDefaut(adresse) { return false }
    }

    // Le faux noyau : il note ce qu'on lui demande, et l'issue vient de
    // l'épreuve (`brouillonEnregistre`, `echouer`).
    QtObject {
        id: boite
        property string erreur: ""
        property var enregistrements: []
        property var envois: []
        function enregistrerBrouillon(compte, texte) {
            enregistrements = enregistrements.concat([JSON.parse(texte)])
            return true
        }
        function envoyerMessage(compte, texte) {
            envois = envois.concat([JSON.parse(texte)])
            return true
        }
        function garderRedaction(id, etat) { return true }
        function oublierRedactionGardee(id) {}
        function supprimerDans(compte, chemin, uids) {}
        function decrireFichier(chemin) { return "" }
        function adressesConnues(debut) { return "[]" }
        function cleSmime(compte) { return "" }
        function sansCertificat(compte, liste) { return "[]" }
    }

    QtObject {
        id: conteneurEssai
        property int cachee: 0
        function cacherRedaction() { cachee += 1 }
        function montrerRedaction() {}
        property int fermee: 0
        function fermerRedaction() { fermee += 1 }
    }

    Interface.Redaction {
        id: redac
        anchors.fill: parent
        jeton: "r1"
        conteneur: conteneurEssai
    }

    TestCase {
        name: "RedactionClavier"
        when: windowShown

        function chercher(nom, depuis) {
            if (!depuis)
                return null
            if (depuis.objectName === nom && depuis.visible)
                return depuis
            var enfants = depuis.children || []
            for (var i = 0; i < enfants.length; ++i) {
                var trouve = chercher(nom, enfants[i])
                if (trouve)
                    return trouve
            }
            return null
        }

        function init() {
            redac.remplir({ mode: "nouveau", de: "essai@exemple.fr", a: "destinataire@exemple.fr",
                            objet: "Essai", texte: "Bonjour" })
            redac.modifie = false
            redac.fermetureConfirmee = false
            conteneurEssai.fermee = 0
        }

        // Depuis le champ de l'objet : Échap remonte jusqu'à la rédaction.
        function test_echap_ferme_un_message_inchange() {
            var objet = chercher("champObjet", redac)
            verify(objet !== null, "champ de l'objet")
            objet.forceActiveFocus()
            verify(objet.activeFocus)
            keyClick(Qt.Key_Escape)
            compare(conteneurEssai.fermee, 1, "Échap ferme la rédaction")
        }

        // Modifié, le message n'est pas fermé d'office : la rédaction demande
        // s'il faut l'enregistrer.
        function test_echap_garde_un_message_modifie() {
            var objet = chercher("champObjet", redac)
            objet.forceActiveFocus()
            redac.modifie = true
            keyClick(Qt.Key_Escape)
            compare(conteneurEssai.fermee, 0, "un message modifié reste ouvert")
            keyClick(Qt.Key_Escape)
        }

        // Poser le texte cité mène le curseur à sa fin, et la vue le suit :
        // la rédaction se montre pourtant depuis le haut, avec un destinataire
        // (réponse) comme sans (transfert, signalement du 22/12/2026).
        function test_ouverte_en_haut_data() {
            return [ { tag: "réponse", mode: "repondre", a: "destinataire@exemple.fr" },
                     { tag: "transfert", mode: "transferer", a: "" } ]
        }
        function test_ouverte_en_haut(d) {
            var corps = redac.corps
            var cadre = corps.parent
            while (cadre && typeof cadre.contentY !== "number")
                cadre = cadre.parent
            var lignes = ""
            for (var i = 1; i <= 200; ++i)
                lignes += "<p>Paragraphe " + i + "</p>"
            corps.text = lignes
            corps.cursorPosition = corps.length
            tryVerify(function() { return cadre.contentY > 100 }, 2000, "la vue a suivi le curseur en bas")
            redac.remplir({ mode: d.mode, de: "essai@exemple.fr", a: d.a, objet: "Essai", texte: "cité" })
            compare(corps.cursorPosition, 0, "curseur en tête")
            tryVerify(function() { return cadre.contentY < 1 }, 2000, "vue en haut")
            compare(corps.activeFocus, d.a.length > 0, "corps prêt à la frappe s'il y a un destinataire")
            corps.text = ""
            redac.modifie = false
        }
    }
}
