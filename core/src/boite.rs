// SPDX-License-Identifier: GPL-3.0-or-later
//! L'objet que l'interface pilote : les comptes du profil, leur arborescence
//! commune, le dossier ouvert et ses messages, le tri entre dossiers et entre
//! boîtes.
//!
//! **Le réseau ne passe jamais par le fil de l'interface.** Chaque compte
//! connecté a son propre fil de travail, qui possède sa connexion IMAP et sa
//! propre connexion à l'index local. L'interface lui adresse des commandes et
//! reçoit les résultats par signaux, remis sur le fil Qt par
//! `CxxQtThread::queue`. Un serveur lent, un dossier volumineux ou une coupure
//! ne figent donc pas la fenêtre, et un compte injoignable ne retient pas les
//! autres.
//!
//! Trois règles tiennent l'interface à jour sans lui faire subir le passé :
//!
//! - **une commande devenue caduque avant d'être traitée est abandonnée** : si
//!   l'on clique trois dossiers pendant qu'un premier se charge, seul le dernier
//!   est lu ; un message demandé puis délaissé n'est pas téléchargé. Un
//!   déplacement ou un marquage, eux, ne sont jamais abandonnés ;
//! - **chaque session porte un numéro de génération** : les résultats d'une
//!   session fermée ou remplacée peuvent encore arriver, ils sont ignorés ;
//! - **un fil sans commande veille** : toutes les deux minutes, il relit les
//!   compteurs de ses dossiers, resynchronise la boîte de réception si son
//!   `SELECT` montre du neuf, puis le dossier ouvert. « Actualiser » fait passer
//!   cette veille sur-le-champ ; une session perdue se rouvre d'elle-même une
//!   minute après (cf. `ReactionsNoyau.onEchec`).
//!
//! Les lectures de l'index (`arborescence`, `messages`) restent synchrones :
//! elles sont locales, et l'index est en WAL, qui laisse lire pendant que les
//! fils de travail écrivent.

// Le pont cxx-qt (`qobject`) reprend tels quels les signaux et méthodes vus
// de QML : `corpsRecu` porte onze valeurs. L'avertissement vise aussi le code
// que le pont génère : il se règle donc pour tout le module.
#![allow(clippy::too_many_arguments)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::cache::Cache;
use crate::categories::{self, Catalogue, Categorie, Changement};
use crate::deplacement::{self, Rapport};
use crate::imap::{Attente, Champs, Client, Erreur};
use crate::magasin::{DossierLocal, Magasin, MessageLocal};
use crate::synchro::{self, assurer_selection, Echec};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        /// Vrai tant qu'une opération demandée par l'utilisateur est en cours.
        #[qproperty(bool, occupe)]
        /// Dernier message d'erreur, vide s'il n'y en a pas eu.
        #[qproperty(QString, erreur)]
        /// Augmente à chaque changement de l'arborescence ou des compteurs :
        /// l'interface relit alors `arborescence()`.
        #[qproperty(i32, revision)]
        /// Compte et chemin du dossier ouvert (0 et vide s'il n'y en a pas).
        #[qproperty(i32, compte_courant, cxx_name = "compteCourant")]
        #[qproperty(QString, dossier_courant, cxx_name = "dossierCourant")]
        /// Déplacements entre boîtes inscrits et pas encore soldés.
        #[qproperty(i32, en_attente, cxx_name = "enAttente")]
        /// Vrai pendant une synchronisation des agendas.
        #[qproperty(bool, agenda_occupe, cxx_name = "agendaOccupe")]
        /// Vrai pendant une écriture dans les carnets d'adresses (0.6.20).
        #[qproperty(bool, contacts_occupe, cxx_name = "contactsOccupe")]
        /// Marquage « lu » d'un message affiché : 0 à l'affichage, N secondes
        /// après (`marquageLuDiffere`), -1 jamais — à la main seulement
        /// (0.6.9, demande d'une utilisatrice).
        #[qproperty(i32, delai_lu, cxx_name = "delaiLu")]
        /// Augmente à chaque changement d'un catalogue de catégories (0.6.15) :
        /// l'interface relit alors `categories()`.
        #[qproperty(i32, revision_categories, cxx_name = "revisionCategories")]
        /// Ce que Ctrl+Z défait, comme dans Outlook : « Annuler la
        /// suppression », « Annuler le déplacement » — vide s'il n'y a rien.
        #[qproperty(QString, annulation)]
        type Boite = super::BoiteRust;

        /// Ouvre l'index local du profil. Local et immédiat ; à appeler avant
        /// tout le reste.
        #[qinvokable]
        #[cxx_name = "ouvrirProfil"]
        fn ouvrir_profil(self: Pin<&mut Boite>, chemin: &QString) -> bool;

        /// Comptes du profil, en JSON : `[{id, adresse, hote, hoteEnvoi, auth,
        /// etat}]` — `hoteEnvoi` vide : l'envoi passe par le serveur de
        /// lecture ; `auth` : `microsoft` pour un compte Microsoft, `google`
        /// pour un compte Google, vide pour un mot de passe.
        #[qinvokable]
        #[cxx_name = "comptes"]
        fn comptes(&self) -> QString;

        /// Connecte un compte — nouveau ou déjà connu — en arrière-plan.
        /// Issue : `connecte`, ou `echec` avec l'étape « connexion » ou
        /// « identifiants ». Un compte nouveau dont la première connexion
        /// échoue n'est pas conservé.
        #[qinvokable]
        #[cxx_name = "connecter"]
        fn connecter(self: Pin<&mut Boite>, hote: &QString, adresse: &QString, mot_de_passe: &QString) -> bool;

        /// Pose le serveur d'envoi (SMTP, port 465) d'un compte déjà
        /// enregistré ; vide, c'est le serveur de lecture. Pris en compte dès
        /// le prochain envoi, sans reconnexion.
        #[qinvokable]
        #[cxx_name = "poserServeurEnvoi"]
        fn poser_serveur_envoi(self: Pin<&mut Boite>, adresse: &QString, hote: &QString) -> bool;

        /// Pose le service de visio d'un compte déjà enregistré : une adresse
        /// HTTPS (`https://visio.exemple.fr`), vide pour aucun service. Faux,
        /// avec `erreur`, pour une adresse refusée ou un compte inconnu.
        #[qinvokable]
        #[cxx_name = "poserVisio"]
        fn poser_visio(self: Pin<&mut Boite>, adresse: &QString, service: &QString) -> bool;

        /// Service de visio d'office du compte `compte` (0 pour un nouveau)
        /// sur le serveur `hote` : celui de MMEDIA pour ses boîtes, vide
        /// sinon ; l'indication du champ « Service de visio » laissé vide.
        #[qinvokable]
        #[cxx_name = "visioDOffice"]
        fn visio_d_office(&self, compte: i32, hote: &QString) -> QString;

        /// Lieu et description d'un événement de l'agenda `agenda` une fois
        /// la visio posée : `{"lieu", "description"}` en JSON, vide si son
        /// compte n'a pas de service ou qu'aucun nom de réunion ne peut être
        /// tiré. Un lien déjà posé n'est pas régénéré (cf. `visio::poser`).
        #[qinvokable]
        #[cxx_name = "visioEvenement"]
        fn visio_evenement(&self, agenda: i32, lieu: &QString, description: &QString) -> QString;

        /// Lien à ouvrir pour la réunion dont le lien figure dans `lieu`, un
        /// événement de l'agenda `agenda` : celui de l'organisateur si
        /// `organisateur`, sinon celui de la réunion ; vide s'il n'y a pas de
        /// lien du service du compte.
        #[qinvokable]
        #[cxx_name = "lienVisio"]
        fn lien_visio(&self, agenda: i32, lieu: &QString, organisateur: bool) -> QString;

        /// Ouvre la réunion dont le lien figure dans `lieu`, un événement de
        /// l'agenda `agenda` (mmail#172). En organisateur, pour une boîte à
        /// mot de passe, le service rend le lien d'hôte sur présentation de
        /// ses identifiants : ni page de connexion, ni salle d'attente. Le
        /// lien arrive par `visio_prete`.
        #[qinvokable]
        #[cxx_name = "ouvrirVisio"]
        fn ouvrir_visio(self: Pin<&mut Boite>, agenda: i32, lieu: &QString, organisateur: bool);

        /// Ouvre `lien` (HTTPS) dans une fenêtre d'application du navigateur ;
        /// faux s'il n'y en a pas, et l'interface l'ouvre alors normalement.
        #[qinvokable]
        #[cxx_name = "ouvrirFenetreVisio"]
        fn ouvrir_fenetre_visio(&self, lien: &QString) -> bool;

        /// Vrai si MMail a un identifiant d'application Microsoft : sans lui,
        /// pas de compte Microsoft.
        #[qinvokable]
        #[cxx_name = "microsoftDisponible"]
        fn microsoft_disponible(&self) -> bool;

        /// Lien que l'administrateur d'une organisation ouvre une fois pour
        /// autoriser MMail à tous ses utilisateurs.
        #[qinvokable]
        #[cxx_name = "consentementMicrosoft"]
        fn consentement_microsoft(&self) -> QString;

        /// Connexion d'un compte Microsoft (Office 365, Outlook.com) : rend
        /// l'adresse de la page de connexion de Microsoft, à ouvrir dans le
        /// navigateur, et attend son retour en arrière-plan ; vide si rien n'a
        /// pu se préparer (cf. `erreur`). `indice` : l'adresse d'un compte à
        /// reconnecter, vide pour un nouveau. Issue : `microsoftConnecte`, ou
        /// `microsoftRefuse`.
        #[qinvokable]
        #[cxx_name = "connecterMicrosoft"]
        fn connecter_microsoft(self: Pin<&mut Boite>, indice: &QString) -> QString;

        /// Couleurs des catégories d'Outlook (0.9.0) : l'adresse de la page de
        /// Microsoft qui demande d'autoriser MMail à lire les réglages de la
        /// boîte du compte Microsoft 365 `compte`, à ouvrir dans le navigateur ;
        /// vide si rien n'a pu se préparer (cf. `erreur`). Issue :
        /// `couleursOutlook`. Pas encore sous Android.
        #[qinvokable]
        #[cxx_name = "autoriserCouleursOutlook"]
        fn autoriser_couleurs_outlook(self: Pin<&mut Boite>, compte: i32) -> QString;

        /// Demande au serveur la réponse automatique d'absence de la
        /// boîte du compte. Issue : `absenceRecue`. Rend faux, `erreur` posée,
        /// si le compte n'est pas connecté.
        #[qinvokable]
        #[cxx_name = "lireAbsence"]
        fn lire_absence(self: Pin<&mut Boite>, compte: i32) -> bool;

        /// Règle la réponse automatique d'absence : JSON `{active, programmee,
        /// debut, fin, audience, interne, externe, alias}`, dates en millisecondes,
        /// un texte non touché absent ou nul. Issue : `absenceRecue`.
        #[qinvokable]
        #[cxx_name = "poserAbsence"]
        fn poser_absence(self: Pin<&mut Boite>, compte: i32, json: &QString) -> bool;

        /// Comme `autoriserAgendasMicrosoft`, pour les réglages de la boîte,
        /// dont la réponse automatique. Issue : `absenceRecue`.
        #[qinvokable]
        #[cxx_name = "autoriserAbsence"]
        fn autoriser_absence(self: Pin<&mut Boite>, compte: i32) -> QString;

        /// Sous Android : l'adresse de retour que la page de connexion intégrée
        /// a interceptée après la connexion Microsoft. Rend faux si elle n'est
        /// pas celle attendue. Issue : `microsoftConnecte`, ou `microsoftRefuse`.
        #[qinvokable]
        #[cxx_name = "terminerMicrosoft"]
        fn terminer_microsoft(self: Pin<&mut Boite>, url: &QString) -> bool;

        /// Sous Android (0.7.0) : l'issue d'une connexion Microsoft ou Google
        /// menée par le système (MSAL, services Google), en JSON
        /// (`crate::android::lire_connexion`). Rend faux si elle est
        /// illisible. Issue : `microsoftConnecte` ou `microsoftRefuse`,
        /// `googleConnecte` ou `googleRefuse`.
        #[qinvokable]
        #[cxx_name = "terminerAndroid"]
        fn terminer_android(self: Pin<&mut Boite>, issue: &QString) -> bool;

        /// Vrai si MMail a un client Google : sans lui, pas de compte Google.
        #[qinvokable]
        #[cxx_name = "googleDisponible"]
        fn google_disponible(&self) -> bool;

        /// Vrai si `url` (`file:///…`) désigne un dossier présent : le
        /// dernier dossier d'enregistrement n'est proposé que s'il existe.
        #[qinvokable]
        #[cxx_name = "dossierExiste"]
        fn dossier_existe(&self, url: &QString) -> bool;

        /// Vrai si l'ajout d'un compte Google s'affiche : l'application Google
        /// de MMail est publiée, ou `MMAIL_GOOGLE_ESSAI` est posée.
        #[qinvokable]
        #[cxx_name = "googleAjoutOuvert"]
        fn google_ajout_ouvert(&self) -> bool;

        /// Connexion d'un compte Google (Gmail) : comme `connecterMicrosoft`.
        /// Issue : `googleConnecte`, ou `googleRefuse`.
        #[qinvokable]
        #[cxx_name = "connecterGoogle"]
        fn connecter_google(self: Pin<&mut Boite>, indice: &QString) -> QString;

        /// Ferme la session d'un compte ; son index reste consultable.
        #[qinvokable]
        #[cxx_name = "deconnecter"]
        fn deconnecter(self: Pin<&mut Boite>, compte: i32);

        /// Retire un compte du profil, avec son index local. Rien n'est touché
        /// sur le serveur.
        #[qinvokable]
        #[cxx_name = "retirerCompte"]
        fn retirer_compte(self: Pin<&mut Boite>, compte: i32);

        /// Arborescence commune, en JSON : la rubrique Favoris, puis chaque
        /// compte suivi de ses dossiers. Les dossiers masqués n'y figurent que
        /// si `masques` est vrai.
        #[qinvokable]
        #[cxx_name = "arborescence"]
        fn arborescence(&self, masques: bool) -> QString;

        /// Ce que l'index sait d'un dossier (0.6.21, « Propriétés… »), en
        /// JSON : `{"messages":…,"nonLus":…,"taille":…}` ; `{}` s'il n'y est
        /// pas.
        #[qinvokable]
        #[cxx_name = "proprietesDossier"]
        fn proprietes_dossier(&self, compte: i32, chemin: &QString) -> QString;

        /// Dossiers pouvant recevoir un message, tous comptes connectés
        /// confondus, en JSON : la liste du dialogue « Déplacer vers… ».
        #[qinvokable]
        #[cxx_name = "dossiersCibles"]
        fn dossiers_cibles(&self) -> QString;

        #[qinvokable]
        #[cxx_name = "replierCompte"]
        fn replier_compte(self: Pin<&mut Boite>, compte: i32, replie: bool);

        /// Place un compte juste avant un autre dans l'arborescence, ou à la
        /// fin si `avant` vaut 0. L'ordre est local au poste.
        #[qinvokable]
        #[cxx_name = "placerCompte"]
        fn placer_compte(self: Pin<&mut Boite>, compte: i32, avant: i32);

        /// Monte (`sens` négatif) ou descend un compte d'une place.
        #[qinvokable]
        #[cxx_name = "decalerCompte"]
        fn decaler_compte(self: Pin<&mut Boite>, compte: i32, sens: i32);

        /// Masque un dossier dans l'arborescence, ou le réaffiche (décision 4).
        #[qinvokable]
        #[cxx_name = "masquerDossier"]
        fn masquer_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString, masque: bool);

        /// Replie ou déplie les sous-dossiers d'un dossier ; réglage local.
        #[qinvokable]
        #[cxx_name = "replierDossier"]
        fn replier_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString, replie: bool);

        /// Épingle un dossier dans la rubrique Favoris, ou l'en retire
        /// (décision 3).
        #[qinvokable]
        #[cxx_name = "epinglerDossier"]
        fn epingler_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString, favori: bool);

        /// Place un dossier dans la rubrique Favoris, avant le favori désigné
        /// par `compte_avant` et `chemin_avant`, ou à la fin si `chemin_avant`
        /// est vide. C'est ce que fait le glisser-déposer d'un dossier.
        #[qinvokable]
        #[cxx_name = "placerFavori"]
        fn placer_favori(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            compte_avant: i32,
            chemin_avant: &QString,
        );

        /// Ouvre un dossier : l'index s'affiche tout de suite, la
        /// synchronisation suit. Issue : `dossierOuvert`.
        #[qinvokable]
        #[cxx_name = "ouvrirDossier"]
        fn ouvrir_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString) -> bool;

        /// Messages du dossier ouvert, en JSON, du plus récent au plus ancien.
        #[qinvokable]
        #[cxx_name = "messages"]
        fn messages(&self) -> QString;

        /// Ce qui a changé dans la liste du dossier ouvert depuis le dernier
        /// appel : `{"retires":[{uid,h}…],"ajoutes":[…],"modifies":[…]}`, dans
        /// la partie déjà envoyée. Rend `{"complet":[…],"suite":…}`, la liste
        /// entière, à la première lecture d'un dossier, si `complet`, ou s'il y
        /// a trop de changements — sa première page seulement, `suite` vrai
        /// s'il en reste.
        #[qinvokable]
        #[cxx_name = "changementsListe"]
        fn changements_liste(self: Pin<&mut Boite>, complet: bool) -> QString;

        /// Page suivante de la liste envoyée : `{"lignes":[…],"suite":…}`,
        /// `nombre` messages au plus, relus dans l'index.
        #[qinvokable]
        #[cxx_name = "suiteListe"]
        fn suite_liste(self: Pin<&mut Boite>, nombre: i32) -> QString;

        /// Messages dont chaque mot de `texte` figure dans l'objet, le nom ou
        /// l'adresse de l'expéditeur, d'après l'index : du dossier ouvert, ou
        /// de tous les comptes si `partout` — chaque ligne porte alors son
        /// compte, son chemin et le nom de son dossier. JSON, du plus récent au
        /// plus ancien, 500 au plus.
        #[qinvokable]
        #[cxx_name = "chercher"]
        fn chercher(&self, texte: &QString, partout: bool) -> QString;

        /// Comme `chercher`, dans une portée (0.8.3) : 0 le dossier ouvert,
        /// 1 tous les dossiers de la boîte du dossier `chemin` du compte
        /// `compte` — sa boîte personnelle, ou la boîte partagée qui le
        /// contient (0.6.45) —, 2 tous les comptes ; les non-lus seulement si
        /// `non_lus` (0.8.2). Les portées 1 et 2 rendent des lignes à compte,
        /// chemin et dossier, comme `chercher(texte, true)`.
        #[qinvokable]
        #[cxx_name = "chercherSelon"]
        fn chercher_selon(&self, texte: &QString, portee: i32, compte: i32, chemin: &QString, non_lus: bool)
            -> QString;

        /// Cherche aussi dans le texte entier des messages du dossier ouvert,
        /// sur le serveur, par une connexion à part (0.6.16) ; dans leur objet
        /// et leur expéditeur seulement si `objet_seul` (0.6.38) — leur objet
        /// et leurs destinataires dans les éléments envoyés et les brouillons
        /// (cf. `dossiers_d_envoi`). Issue :
        /// `resultatsServeur`, précédé de `rechercheInachevee` si le serveur
        /// n'a pas fini. `non_lus_seuls`, le texte vide : les messages non lus
        /// (0.6.45).
        #[qinvokable]
        #[cxx_name = "chercherSurLeServeur"]
        fn chercher_sur_le_serveur(
            self: Pin<&mut Boite>,
            texte: &QString,
            objet_seul: bool,
            non_lus_seuls: bool,
        ) -> bool;

        /// Cherche aussi sur le serveur, dans chaque dossier de chaque compte
        /// connecté, par une connexion à part pour chaque compte (0.6.16) : un
        /// dossier lent passe après les autres. Rend le nombre de dossiers à
        /// interroger ; un texte vide arrête la recherche en cours. Issue :
        /// `resultatsPartout`, par dossier, après `rechercheInachevee` si le
        /// serveur n'a pas fini d'y chercher. `objet_seul`, `non_lus_seuls` :
        /// comme `chercherSurLeServeur` ; un texte vide sans `non_lus_seuls`
        /// arrête la recherche en cours.
        #[qinvokable]
        #[cxx_name = "chercherPartoutSurLeServeur"]
        fn chercher_partout_sur_le_serveur(
            self: Pin<&mut Boite>,
            texte: &QString,
            objet_seul: bool,
            non_lus_seuls: bool,
        ) -> i32;

        /// Comme `chercherPartoutSurLeServeur`, dans les seuls dossiers de la
        /// boîte du dossier `chemin` du compte `compte` (0.8.3, « cette boîte,
        /// tous dossiers ») : sa boîte personnelle, sans les boîtes partagées
        /// que le compte voit, ou la boîte partagée qui le contient (0.6.45).
        #[qinvokable]
        #[cxx_name = "chercherDansLeCompteSurLeServeur"]
        fn chercher_dans_le_compte_sur_le_serveur(
            self: Pin<&mut Boite>,
            texte: &QString,
            compte: i32,
            chemin: &QString,
            objet_seul: bool,
            non_lus_seuls: bool,
        ) -> i32;

        /// Lignes d'un dossier quelconque pour des UID (« 3,5,7 »), comme
        /// `chercher(texte, true)` : compte, chemin et dossier compris.
        #[qinvokable]
        #[cxx_name = "trouvesParUid"]
        fn trouves_par_uid(&self, compte: i32, chemin: &QString, uids: &QString) -> QString;

        /// Lignes du dossier ouvert pour des UID (« 3,5,7 »), en JSON.
        #[qinvokable]
        #[cxx_name = "messagesParUid"]
        fn messages_par_uid(&self, uids: &QString) -> QString;

        /// Demande le corps affichable d'un message du dossier ouvert, et le
        /// marque comme lu. Issue : `corpsRecu`.
        #[qinvokable]
        #[cxx_name = "demanderCorps"]
        fn demander_corps(self: Pin<&mut Boite>, uid: i32) -> bool;

        /// Réaffiche un message HTML avec ses images distantes, téléchargées
        /// à cette demande seulement. Issue : `corpsRecu`.
        #[qinvokable]
        #[cxx_name = "afficherImages"]
        fn afficher_images(self: Pin<&mut Boite>, uid: i32) -> bool;

        /// Demande le message brut, tel que le serveur le conserve (décision 6).
        /// Issue : `corpsRecu` avec `brut` à vrai.
        #[qinvokable]
        #[cxx_name = "demanderSource"]
        fn demander_source(self: Pin<&mut Boite>, uid: i32) -> bool;

        /// Fenêtre d'un message (0.6.16) : son corps (`brut` : sa source), lu
        /// dans son dossier quel que soit le dossier ouvert, sans toucher au
        /// volet de lecture ni au marquage « lu ». Issue : `corpsRecu`.
        #[qinvokable]
        #[cxx_name = "demanderDans"]
        fn demander_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uid: i32, brut: bool) -> bool;

        /// Fenêtre d'un message (0.6.24) : son corps avec ses images
        /// distantes, téléchargées à cette demande — bouton du bandeau, ou
        /// expéditeur de confiance. Issue : `corpsRecu`.
        #[qinvokable]
        #[cxx_name = "afficherImagesDans"]
        fn afficher_images_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uid: i32) -> bool;

        /// Comme `ouvrirPiece` et `enregistrerPiece`, pour un message de
        /// n'importe quel dossier (fenêtre d'un message, 0.6.16).
        #[qinvokable]
        #[cxx_name = "ouvrirPieceDans"]
        fn ouvrir_piece_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uid: i32, indice: i32) -> bool;

        #[qinvokable]
        #[cxx_name = "enregistrerPieceDans"]
        fn enregistrer_piece_dans(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uid: i32,
            indice: i32,
            url: &QString,
        ) -> bool;

        /// Comme `marquerLu`, pour des messages de n'importe quel dossier.
        #[qinvokable]
        #[cxx_name = "marquerLuDans"]
        fn marquer_lu_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uids: &QString, lu: bool) -> bool;

        /// Comme `deplacer`, depuis n'importe quel dossier.
        #[qinvokable]
        #[cxx_name = "deplacerDans"]
        fn deplacer_dans(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uids: &QString,
            compte_cible: i32,
            chemin_cible: &QString,
        ) -> bool;

        /// Comme `preparer`, pour un message de n'importe quel dossier.
        #[qinvokable]
        #[cxx_name = "preparerDans"]
        fn preparer_dans(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uid: i32,
            mode: &QString,
            jeton: &QString,
            adresses: &QString,
        ) -> bool;

        /// Ouvre une pièce jointe d'un message du dossier ouvert avec le
        /// logiciel du système : elle est d'abord écrite dans un dossier de
        /// travail du profil. Refusé pour un type exécutable. Issue :
        /// `pieceEcrite` avec `ouvrir` à vrai.
        #[qinvokable]
        #[cxx_name = "ouvrirPiece"]
        fn ouvrir_piece(self: Pin<&mut Boite>, uid: i32, indice: i32) -> bool;

        /// Enregistre une pièce jointe à l'emplacement choisi (URL rendue par
        /// le dialogue d'enregistrement). Issue : `pieceEcrite`.
        #[qinvokable]
        #[cxx_name = "enregistrerPiece"]
        fn enregistrer_piece(self: Pin<&mut Boite>, uid: i32, indice: i32, url: &QString) -> bool;

        /// Écrit une pièce jointe pour la joindre à une rédaction — un
        /// programme aussi, puisqu'il ne s'ouvre pas. Issue : `pieceAJoindre`.
        #[qinvokable]
        #[cxx_name = "joindrePiece"]
        fn joindre_piece(self: Pin<&mut Boite>, uid: i32, indice: i32) -> bool;

        /// Écrit des messages entiers en `.eml`, nommés d'après leur objet,
        /// pour les joindre à la rédaction `jeton` (message/rfc822) — « Joindre
        /// à un nouveau message », ou des messages déposés sur une fenêtre de
        /// rédaction. `uids` : UID du dossier `chemin` du compte, séparés par
        /// des virgules. Issue : `messagesAJoindre`.
        #[qinvokable]
        #[cxx_name = "joindreMessages"]
        fn joindre_messages(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uids: &QString,
            jeton: &QString,
        ) -> bool;

        /// Marque des messages du dossier ouvert — UID séparés par des
        /// virgules — comme lus ou non lus.
        #[qinvokable]
        #[cxx_name = "marquerLu"]
        fn marquer_lu(self: Pin<&mut Boite>, uids: &QString, lu: bool) -> bool;

        /// Fin du délai annoncé par `marquageLuDiffere` : marque « lu » le
        /// message `uid` s'il est encore celui de l'affichage en attente, et si
        /// l'utilisateur ne l'a pas marqué lui-même entre-temps.
        #[qinvokable]
        #[cxx_name = "marquerLuDiffere"]
        fn marquer_lu_differe(self: Pin<&mut Boite>, uid: i32) -> bool;

        /// Pose ou retire le drapeau de suivi sur des messages du dossier
        /// ouvert — UID séparés par des virgules.
        #[qinvokable]
        #[cxx_name = "marquerSuivi"]
        fn marquer_suivi(self: Pin<&mut Boite>, uids: &QString, suivi: bool) -> bool;

        /// Comme `marquerSuivi`, pour des messages d'un dossier donné de
        /// n'importe quel compte (« Toutes les BàL », recherche globale).
        #[qinvokable]
        #[cxx_name = "marquerSuiviDans"]
        fn marquer_suivi_dans(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uids: &QString,
            suivi: bool,
        ) -> bool;

        /// Catégories proposées pour un dossier (0.6.15) — `compte` 0 : le
        /// dossier ouvert —, en JSON : `{compte, boite, serveur, refusees,
        /// creees, max, liste: [{motCle, nom, couleur, origine}]}`. `boite` :
        /// la boîte de réception dont le catalogue vaut pour ce dossier ;
        /// `serveur` : catalogue gardé sur le serveur, sinon sur ce poste ;
        /// `refusees` : le serveur refuse les catégories dans ce dossier.
        #[qinvokable]
        #[cxx_name = "categories"]
        fn categories(&self, compte: i32, chemin: &QString) -> QString;

        /// Pose ou retire une catégorie (mot-clé) sur des messages du dossier
        /// ouvert — UID séparés par des virgules.
        #[qinvokable]
        #[cxx_name = "marquerCategorie"]
        fn marquer_categorie(self: Pin<&mut Boite>, uids: &QString, mot_cle: &QString, present: bool) -> bool;

        /// Comme `marquerCategorie`, pour un dossier donné de n'importe quel
        /// compte (« Toutes les BàL », recherche globale).
        #[qinvokable]
        #[cxx_name = "marquerCategorieDans"]
        fn marquer_categorie_dans(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            uids: &QString,
            mot_cle: &QString,
            present: bool,
        ) -> bool;

        /// Crée (`mot_cle` vide) ou modifie une catégorie du catalogue qui vaut
        /// pour ce dossier. Rend son mot-clé ; vide en cas de refus, motif dans
        /// `erreur`.
        #[qinvokable]
        #[cxx_name = "poserCategorie"]
        fn poser_categorie(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            mot_cle: &QString,
            nom: &QString,
            couleur: &QString,
        ) -> QString;

        /// Retire une catégorie du catalogue qui vaut pour ce dossier ; une
        /// catégorie d'origine reprend son nom et sa couleur. Les messages
        /// gardent leur mot-clé.
        #[qinvokable]
        #[cxx_name = "retirerCategorie"]
        fn retirer_categorie(self: Pin<&mut Boite>, compte: i32, chemin: &QString, mot_cle: &QString) -> bool;

        /// Répond à une demande de confirmation de lecture : l'envoie, ou
        /// l'ignore ; dans les deux cas, la demande ne sera plus posée.
        #[qinvokable]
        #[cxx_name = "repondreConfirmation"]
        fn repondre_confirmation(self: Pin<&mut Boite>, uid: i32, envoyer: bool) -> bool;

        /// Désabonnement en un clic (RFC 8058, 0.6.30) : la demande part vers
        /// `url` (https), sur un fil à part. Rend faux si l'adresse est
        /// refusée. Issue : `desabonnementFait`.
        #[qinvokable]
        #[cxx_name = "desabonner"]
        fn desabonner(self: Pin<&mut Boite>, url: &QString) -> bool;

        /// Envoie, sur chaque compte connecté, les messages différés arrivés à
        /// échéance. Issue : `differesEnvoyes`, s'il y en avait.
        #[qinvokable]
        #[cxx_name = "envoyerDifferes"]
        fn envoyer_differes(self: Pin<&mut Boite>);

        /// Déplace des messages du dossier ouvert vers un dossier de n'importe
        /// quel compte connecté. Issue : `deplacementTermine`.
        #[qinvokable]
        #[cxx_name = "deplacer"]
        fn deplacer(self: Pin<&mut Boite>, uids: &QString, compte_cible: i32, chemin_cible: &QString) -> bool;

        /// Envoie des messages du dossier ouvert à la corbeille de leur compte.
        #[qinvokable]
        #[cxx_name = "supprimer"]
        fn supprimer(self: Pin<&mut Boite>, uids: &QString) -> bool;

        /// Envoie des messages d'un dossier donné à la corbeille de son
        /// compte, sans en faire le dossier ouvert : le bouton corbeille d'une
        /// ligne, dans un dossier comme dans « Toutes les BàL ». Issue :
        /// `deplacementTermine`.
        #[qinvokable]
        #[cxx_name = "supprimerDans"]
        fn supprimer_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uids: &QString) -> bool;

        /// Défait la dernière suppression ou le dernier déplacement demandé
        /// par l'utilisateur et encore là (`annulation`) : les messages
        /// reviennent dans leur dossier d'origine. Issue :
        /// `annulationTerminee`.
        #[qinvokable]
        fn annuler(self: Pin<&mut Boite>) -> bool;

        /// Vrai si le dossier est la corbeille ou les indésirables du compte
        /// (0.6.24) : un message n'a plus de corbeille où aller, « Supprimer »
        /// l'y efface pour de bon après confirmation, et le dossier se vide en
        /// partie (`preparerPurge`).
        #[qinvokable]
        fn effacable(&self, compte: i32, chemin: &QString) -> bool;

        /// Efface pour de bon des messages de la corbeille ou des indésirables
        /// d'un compte (0.6.24), que l'interface a fait confirmer ; refusé
        /// dans tout autre dossier. Issue : `messagesEffaces`.
        #[qinvokable]
        #[cxx_name = "effacerDans"]
        fn effacer_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uids: &QString) -> bool;

        /// Signale des messages du dossier ouvert comme indésirables : ils vont
        /// dans le dossier d'indésirables de leur compte, et le filtre du
        /// serveur l'apprend (Mailcow : Rspamd, par IMAPSieve). Depuis ce
        /// dossier, l'inverse : retour en boîte de réception, appris comme
        /// légitime.
        #[qinvokable]
        #[cxx_name = "signalerIndesirable"]
        fn signaler_indesirable(self: Pin<&mut Boite>, uids: &QString) -> bool;

        /// Comme `signalerIndesirable`, pour des messages d'un dossier donné de
        /// n'importe quel compte (le glisser d'une ligne, « Toutes les BàL »
        /// comprise) : vers les indésirables de leur compte, ou, depuis ce
        /// dossier, vers la boîte de réception. Issue : `deplacementTermine`.
        #[qinvokable]
        #[cxx_name = "signalerIndesirableDans"]
        fn signaler_indesirable_dans(self: Pin<&mut Boite>, compte: i32, chemin: &QString, uids: &QString) -> bool;

        /// Filtres du courrier (0.6.0, cf. `filtres`), en JSON : une liste
        /// d'objets `{nom, actif, compte, tout, conditions, lu, suivi,
        /// destination, dossier, arreter}`.
        #[qinvokable]
        fn filtres(&self) -> QString;

        /// Contacts des carnets d'adresses (0.6.1, cf. `carddav`) dont le nom,
        /// l'organisation ou une adresse contient `filtre`, en JSON :
        /// `[{id, nom, organisation, courriels, telephones, carnet, compte,
        /// modifiable, motif}]` — `motif` dit pourquoi la fiche ne se modifie
        /// pas (0.6.20).
        #[qinvokable]
        fn carnet(&self, filtre: &QString) -> QString;

        /// Carnets où créer un contact (0.6.20) : ceux d'une boîte connectée
        /// dont le serveur accepte l'écriture, en JSON `[{id, nom, boite,
        /// defaut}]` — `defaut` : le carnet personnel de la boîte ouverte.
        #[qinvokable]
        #[cxx_name = "carnetsModifiables"]
        fn carnets_modifiables(&self) -> QString;

        /// Formulaire d'un contact de l'index (0.6.20, cf. `fiche::Fiche`),
        /// en JSON ; `{"relire": true}` si son texte n'est pas encore lu,
        /// vide s'il n'existe plus.
        #[qinvokable]
        #[cxx_name = "ficheContact"]
        fn fiche_contact(&self, id: i32) -> QString;

        /// Formulaire prérempli d'un correspondant à ajouter aux contacts
        /// (0.6.20), en JSON.
        #[qinvokable]
        #[cxx_name = "ficheCorrespondant"]
        fn fiche_correspondant(&self, nom: &QString, adresse: &QString) -> QString;

        /// Fiche de contact qui porte cette adresse de courriel, ou 0.
        #[qinvokable]
        #[cxx_name = "ficheDeAdresse"]
        fn fiche_de_adresse(&self, adresse: &QString) -> i32;

        /// Importe un carnet d'adresses exporté par Outlook en CSV (0.6.35,
        /// cf. `carnet_csv`) dans le carnet `carnet` de l'index. Rend aussitôt
        /// le bilan de la lecture en JSON `{lus, doublons, vides, retenus,
        /// erreur}` ; l'écriture des fiches retenues sur le serveur suit, son
        /// issue par `contactsEcrits`. Un contact dont une adresse de courriel
        /// est déjà dans un carnet est écarté.
        #[qinvokable]
        #[cxx_name = "importerContacts"]
        fn importer_contacts(self: Pin<&mut Boite>, carnet: i32, url: &QString) -> QString;

        /// Enregistre un contact sur le serveur (0.6.20) : `saisie`, le
        /// formulaire rempli, et `origine`, tel qu'il a été montré (JSON) ;
        /// seul ce qui les distingue est écrit. Issue : `contactsEcrits`.
        #[qinvokable]
        #[cxx_name = "enregistrerContact"]
        fn enregistrer_contact(self: Pin<&mut Boite>, saisie: &QString, origine: &QString);

        /// Après un conflit : la fiche du serveur, plus ce que la saisie avait
        /// changé, en JSON `{fiche, origine, conflits, disparue}` ; `conflits`
        /// nomme les rubriques changées des deux côtés.
        #[qinvokable]
        #[cxx_name = "reprendreContact"]
        fn reprendre_contact(&self, saisie: &QString, origine: &QString) -> QString;

        /// Supprime des fiches (liste d'identifiants en JSON), une copie
        /// gardée sur le poste. Issue : `contactsEcrits`.
        #[qinvokable]
        #[cxx_name = "supprimerContacts"]
        fn supprimer_contacts(self: Pin<&mut Boite>, ids: &QString);

        /// Fiches vides et doublons des carnets (0.6.20), en JSON : par
        /// carnet, `{carnet, nom, boite, modifiable, fiches, vides,
        /// sansCoordonnee, doublons}`.
        #[qinvokable]
        #[cxx_name = "nettoyageCarnets"]
        fn nettoyage_carnets(&self) -> QString;

        /// Retire et fusionne selon `plan` (JSON `{retirer: [id], fusions:
        /// [[garde, autre…]]}`), une copie des fiches d'avant gardée sur le
        /// poste. Issue : `contactsEcrits`.
        #[qinvokable]
        #[cxx_name = "nettoyerCarnets"]
        fn nettoyer_carnets(self: Pin<&mut Boite>, plan: &QString);

        /// Enregistre la liste des filtres. Rend faux, `erreur` posée, si un
        /// filtre est incomplet : rien n'est alors changé. Les comptes
        /// Microsoft 365 connectés accordent ensuite les règles d'Outlook aux
        /// filtres « aussi dans Outlook » (issue : `reglesOutlook`).
        #[qinvokable]
        #[cxx_name = "poserFiltres"]
        fn poser_filtres(self: Pin<&mut Boite>, json: &QString) -> bool;

        /// Ce qui empêche un filtre (JSON d'un seul filtre) de partir dans les
        /// règles d'Outlook (0.9.0) ; vide s'il le peut.
        #[qinvokable]
        #[cxx_name = "regleOutlook"]
        fn regle_outlook(self: &Boite, json: &QString) -> QString;

        /// Passe aux filtres toute la boîte de réception du compte, et non
        /// les seules arrivées. Rend le nombre de messages touchés ; issue :
        /// `filtresAppliques`, puis `deplacementTermine` par déplacement.
        #[qinvokable]
        #[cxx_name = "appliquerFiltres"]
        fn appliquer_filtres(self: Pin<&mut Boite>, compte: i32) -> i32;

        /// Vide, sur TOUS les comptes connectés, la corbeille et les dossiers
        /// d'indésirables (rôles SPECIAL-USE `Trash` et `Junk`, ou dont le nom
        /// évoque le pourriel). Purge définitive côté serveur. Issue par compte :
        /// `corbeillesVidees` avec le nombre de messages effacés.
        #[qinvokable]
        #[cxx_name = "viderCorbeilles"]
        fn vider_corbeilles(self: Pin<&mut Boite>);

        /// Vide entièrement un dossier précis d'un compte (clic droit « Vider »).
        /// Purge définitive côté serveur. Issue : `corbeillesVidees`.
        #[qinvokable]
        #[cxx_name = "viderDossier"]
        fn vider_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString);

        /// Vidage partiel de la corbeille ou des indésirables (0.6.24), premier
        /// temps : le serveur compte les messages qui répondent aux critères
        /// (JSON, cf. `purge::Criteres`) ; rien n'est effacé. Rend le motif
        /// d'un refus immédiat, vide si la demande est partie. Issue :
        /// `purgePreparee`.
        #[qinvokable]
        #[cxx_name = "preparerPurge"]
        fn preparer_purge(self: Pin<&mut Boite>, compte: i32, chemin: &QString, criteres: &QString) -> QString;

        /// Second temps, sur confirmation : efface les messages du dernier
        /// décompte de ce dossier, ceux-là seuls. Issue : `messagesEffaces`.
        #[qinvokable]
        #[cxx_name = "executerPurge"]
        fn executer_purge(self: Pin<&mut Boite>, compte: i32, chemin: &QString) -> bool;

        /// Crée, sur le serveur, le sous-dossier `nom` du dossier `parent`
        /// (clic droit « Nouveau sous-dossier… »). Rend le motif d'un refus
        /// immédiat — nom vide ou interdit, dossier existant, compte hors
        /// ligne —, vide si la demande est partie. Issue : `dossierCree`, ou
        /// `echec`.
        #[qinvokable]
        #[cxx_name = "creerSousDossier"]
        fn creer_sous_dossier(self: Pin<&mut Boite>, compte: i32, parent: &QString, nom: &QString) -> QString;

        /// Pourquoi le dossier `chemin` ne se renomme pas — boîte de
        /// réception, dossier du système, de Gmail, partagé… —, vide s'il se
        /// renomme : le menu du clic droit grise « Renommer… » d'après lui.
        #[qinvokable]
        #[cxx_name = "motifRenommage"]
        fn motif_renommage(self: &Boite, compte: i32, chemin: &QString) -> QString;

        /// Renomme, sur le serveur, le dossier `chemin` en `nom` — ses
        /// sous-dossiers le suivent (clic droit « Renommer… »). Rend le motif
        /// d'un refus immédiat — dossier qui ne se renomme pas, nom vide ou
        /// interdit, déjà pris, déplacement en cours, compte hors ligne —, vide
        /// si la demande est partie. Issue : `dossierRenomme`, ou `echec`.
        #[qinvokable]
        #[cxx_name = "renommerDossier"]
        fn renommer_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString, nom: &QString) -> QString;

        /// « Supprimer le dossier » (0.8.5), comme Outlook : le dossier et ses
        /// sous-dossiers vont dans la corbeille du compte, et Ctrl+Z les remet
        /// à leur place. Vide si c'est lancé, sinon le motif du refus. Issue :
        /// `dossierRenomme`.
        #[qinvokable]
        #[cxx_name = "supprimerDossier"]
        fn supprimer_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString) -> QString;

        /// Vrai si le dossier est dans la corbeille du compte (sous elle) :
        /// le supprimer l'efface alors pour de bon (`effacerDossier`).
        #[qinvokable]
        #[cxx_name = "dansLaCorbeille"]
        fn dans_la_corbeille(&self, compte: i32, chemin: &QString) -> bool;

        /// Efface pour de bon un dossier de la corbeille, ses sous-dossiers et
        /// leurs messages (0.8.5), après confirmation dans l'interface : cela ne
        /// se défait pas. Vide si c'est lancé, sinon le motif du refus.
        #[qinvokable]
        #[cxx_name = "effacerDossier"]
        fn effacer_dossier(self: Pin<&mut Boite>, compte: i32, chemin: &QString) -> QString;

        /// Fait passer la veille de chaque compte — compteurs, boîte de
        /// réception si elle a changé, dossier ouvert ; reconnecte les comptes
        /// dont la session est tombée.
        #[qinvokable]
        #[cxx_name = "actualiser"]
        fn actualiser(self: Pin<&mut Boite>);

        /// Rouvre la session des comptes qui l'ont perdue, et d'eux seuls :
        /// la reconnexion automatique, qui ne doit pas charger les autres.
        #[qinvokable]
        #[cxx_name = "reconnecter"]
        fn reconnecter(self: Pin<&mut Boite>);

        /// Passe un compte sans session en « erreur », avec son motif, sans
        /// tenter de connexion : secret absent du coffre au démarrage. La
        /// fenêtre du compte ne s'ouvre qu'à l'appui sur « erreur » (0.6.31).
        #[qinvokable]
        #[cxx_name = "marquerErreur"]
        fn marquer_erreur(self: Pin<&mut Boite>, compte: i32, motif: &QString);

        /// Prépare une rédaction à partir d'un message du dossier ouvert.
        /// `mode` : « repondre », « repondre_tous », « transferer » ou
        /// « brouillon » ; `adresses` : les autres adresses d'envoi du compte
        /// (JSON, liste), reconnues comme siennes. Issue : `preparation`, ou
        /// `echecRedaction`.
        #[qinvokable]
        #[cxx_name = "preparer"]
        fn preparer(self: Pin<&mut Boite>, uid: i32, mode: &QString, jeton: &QString, adresses: &QString) -> bool;

        /// Envoie un message rédigé (JSON, cf. `redaction::Redaction`) depuis
        /// le compte `compte`. Issue : `envoye`, ou `echecRedaction`.
        #[qinvokable]
        #[cxx_name = "envoyerMessage"]
        fn envoyer_message(self: Pin<&mut Boite>, compte: i32, redaction: &QString) -> bool;

        /// Enregistre un brouillon dans le dossier des brouillons du compte.
        /// Issue : `brouillonEnregistre`, ou `echecRedaction`.
        #[qinvokable]
        #[cxx_name = "enregistrerBrouillon"]
        fn enregistrer_brouillon(self: Pin<&mut Boite>, compte: i32, redaction: &QString) -> bool;

        /// Importe une signature HTML — celle d'Outlook, fichier `.htm` — pour
        /// le compte `adresse` : HTML assaini, images copiées dans le profil,
        /// images distantes téléchargées (0.6.42). Rend le HTML, ou une chaîne
        /// vide (motif dans `erreur`).
        #[qinvokable]
        #[cxx_name = "importerSignature"]
        fn importer_signature(self: Pin<&mut Boite>, adresse: &QString, url: &QString) -> QString;

        /// Copie une image dans le dossier des signatures du compte `adresse`,
        /// et rend l'adresse `file:` de la copie (vide en cas d'échec).
        #[qinvokable]
        #[cxx_name = "imageSignature"]
        fn image_signature(self: Pin<&mut Boite>, adresse: &QString, url: &QString) -> QString;

        /// Télécharge dans le dossier des signatures du compte `adresse` les
        /// images distantes (`https:`) d'une signature éditée — collée depuis
        /// un message ou une page (0.6.42) —, et rend son HTML, ces images
        /// désignées par leur fichier ; celles qui ne viennent pas restent.
        #[qinvokable]
        #[cxx_name = "rapatrierImagesSignature"]
        fn rapatrier_images_signature(&self, adresse: &QString, html: &QString) -> QString;

        /// Garde sur le poste l'état d'une rédaction en cours (JSON), sous
        /// l'identifiant `id` ; faux en cas d'échec (motif dans `erreur`).
        #[qinvokable]
        #[cxx_name = "garderRedaction"]
        fn garder_redaction(self: Pin<&mut Boite>, id: &QString, etat: &QString) -> bool;

        /// Retire une rédaction gardée : elle a trouvé une issue.
        #[qinvokable]
        #[cxx_name = "oublierRedactionGardee"]
        fn oublier_redaction_gardee(&self, id: &QString);

        /// Rédactions gardées par une session précédente, en JSON : tableau
        /// d'états, chacun avec son `id` et `modifie` (secondes Unix).
        #[qinvokable]
        #[cxx_name = "redactionsGardees"]
        fn redactions_gardees(&self) -> QString;

        /// Fichiers modifiés ou ajoutés dans le dossier de travail des pièces
        /// jointes ouvertes, que le ménage du démarrage a gardés (0.7.10), en
        /// JSON : tableau de `{chemin, nom, taille, modifie}` (secondes Unix).
        #[qinvokable]
        #[cxx_name = "piecesModifiees"]
        fn pieces_modifiees(&self) -> QString;

        /// Enregistre un fichier de `piecesModifiees` à l'emplacement choisi
        /// (URL rendue par le dialogue d'enregistrement), puis le retire du
        /// dossier de travail. Rend le motif d'un échec, vide sinon.
        #[qinvokable]
        #[cxx_name = "sortirPieceModifiee"]
        fn sortir_piece_modifiee(&self, chemin: &QString, url: &QString) -> QString;

        /// Efface un fichier de `piecesModifiees`, à la demande de
        /// l'utilisateur. Rend le motif d'un échec, vide sinon.
        #[qinvokable]
        #[cxx_name = "abandonnerPieceModifiee"]
        fn abandonner_piece_modifiee(&self, chemin: &QString) -> QString;

        /// Ce que font les comptes en ce moment (0.6.22), en une phrase pour la
        /// barre d'état — compte, dossier, avancement, durée restante —, ou
        /// une chaîne vide.
        #[qinvokable]
        #[cxx_name = "activiteEnCours"]
        fn activite_en_cours(&self) -> QString;

        /// Vrai si les résultats du dernier `chercher` viennent de la
        /// recherche tolérante aux fautes de frappe (0.6.22).
        #[qinvokable]
        #[cxx_name = "rechercheApprochee"]
        fn recherche_approchee(&self) -> bool;

        /// Fichier à joindre, désigné par son URL (`file:…`) ou son chemin :
        /// `{chemin, nom, taille, risquee}` en JSON, ou une chaîne vide s'il
        /// n'existe pas.
        #[qinvokable]
        #[cxx_name = "decrireFichier"]
        fn decrire_fichier(&self, url: &QString) -> QString;

        /// Boîte de réception unifiée : les messages des boîtes de réception
        /// de tous les comptes, les plus récents d'abord, en JSON — chacun avec
        /// son compte et son dossier, comme une recherche dans toutes les boîtes.
        #[qinvokable]
        #[cxx_name = "boitesDeReception"]
        fn boites_de_reception(&self) -> QString;

        /// Messages non lus des boîtes de réception de tous les comptes.
        #[qinvokable]
        #[cxx_name = "nonLusReceptions"]
        fn non_lus_receptions(&self) -> i32;

        /// Dossier où ranger une image collée dans le corps d'un message.
        #[qinvokable]
        #[cxx_name = "dossierImagesCollees"]
        fn dossier_images_collees(&self) -> QString;

        /// Dossier où écrire les fichiers collés dans une rédaction sans
        /// chemin sur le disque (0.8.4 : bureau à distance, pièce jointe
        /// d'un autre logiciel) : créé au besoin.
        #[qinvokable]
        #[cxx_name = "dossierPiecesCollees"]
        fn dossier_pieces_collees(&self) -> QString;

        /// Copie une image du poste, glissée ou collée dans le corps d'un
        /// message, parmi les images collées ; rend son adresse `file:`, vide
        /// si ce n'est pas une image de 10 Mo au plus.
        #[qinvokable]
        #[cxx_name = "importerImage"]
        fn importer_image(&self, url: &QString) -> QString;

        /// Adresses proposées à la saisie d'un destinataire, en JSON
        /// `[{nom, adresse}]` : celles à qui l'on a écrit, puis les expéditeurs.
        #[qinvokable]
        #[cxx_name = "adressesConnues"]
        fn adresses_connues(&self, filtre: &QString) -> QString;

        /// Rôle SPECIAL-USE du dossier ouvert (« Drafts », « Sent »…), vide
        /// s'il n'en a pas.
        #[qinvokable]
        #[cxx_name = "roleCourant"]
        fn role_courant(&self) -> QString;

        /// Agendas de tous les comptes, en JSON : `[{id, compte, boite, nom,
        /// couleur, affiche}]`.
        #[qinvokable]
        #[cxx_name = "agendas"]
        fn agendas(&self) -> QString;

        /// Coche ou décoche un agenda : ses événements paraissent ou non.
        #[qinvokable]
        #[cxx_name = "afficherAgenda"]
        fn afficher_agenda(&self, agenda: i32, affiche: bool);

        /// Vue de l'agenda — `jour`, `semaine` ou `mois` — autour de la date
        /// `aaaa-mm-jj`, en JSON (cf. `agenda::vue`). Locale et immédiate.
        #[qinvokable]
        #[cxx_name = "vueAgenda"]
        fn vue_agenda(&self, genre: &QString, date: &QString) -> QString;

        /// Synchronise dans un fil à part les agendas des comptes connectés.
        /// `insister` : à la demande de l'utilisateur, une boîte sans agenda
        /// connu est réinterrogée sans attendre. Sans effet pendant une
        /// synchronisation. Issue : `agendasSynchronises`.
        #[qinvokable]
        #[cxx_name = "synchroniserAgendas"]
        fn synchroniser_agendas(self: Pin<&mut Boite>, insister: bool);

        /// Comptes Microsoft 365 connectés, pour l'agenda (0.9.0), en JSON :
        /// `[{compte, adresse, etat}]`, `etat` valant `autorise`,
        /// `a_autoriser` (la lecture des agendas n'est pas autorisée) ou
        /// `inconnu` (pas encore essayée).
        #[qinvokable]
        #[cxx_name = "agendasMicrosoft"]
        fn agendas_microsoft(&self) -> QString;

        /// Agendas Microsoft 365 (0.9.0) : l'adresse de la page de Microsoft
        /// qui demande d'autoriser MMail à lire les agendas du compte
        /// `compte`, à ouvrir dans le navigateur ; vide si rien n'a pu se
        /// préparer (cf. `erreur`). Issue : `agendasMicrosoftAutorises`. Pas
        /// encore sous Android.
        #[qinvokable]
        #[cxx_name = "autoriserAgendasMicrosoft"]
        fn autoriser_agendas_microsoft(self: Pin<&mut Boite>, compte: i32) -> QString;

        /// Comptes Microsoft 365 connectés, pour les agendas des collègues, en
        /// JSON : `[{compte, adresse, etat}]`, comme `agendasMicrosoft` ;
        /// `a_autoriser` : un agenda de collègue est suivi, sa lecture n'est
        /// pas autorisée.
        #[qinvokable]
        #[cxx_name = "agendasCollegues"]
        fn agendas_collegues(&self) -> QString;

        /// Agendas des collègues : comme `autoriserAgendasMicrosoft`, pour
        /// leur autorisation à part. Issue : `agendasColleguesAutorises`.
        #[qinvokable]
        #[cxx_name = "autoriserAgendasCollegues"]
        fn autoriser_agendas_collegues(self: Pin<&mut Boite>, compte: i32) -> QString;

        /// Ajoute aux agendas du compte Microsoft 365 `compte` celui de la
        /// boîte `adresse` d'un collègue, qui en a donné la lecture, puis
        /// relance la synchronisation. Rend ce qui l'empêche, vide sinon.
        #[qinvokable]
        #[cxx_name = "ajouterAgendaCollegue"]
        fn ajouter_agenda_collegue(self: Pin<&mut Boite>, compte: i32, adresse: &QString) -> QString;

        /// Retire l'agenda d'un collègue de MMail (rien n'est touché chez
        /// Microsoft). Faux si `agenda` n'est pas l'agenda d'un collègue.
        #[qinvokable]
        #[cxx_name = "retirerAgendaCollegue"]
        fn retirer_agenda_collegue(self: Pin<&mut Boite>, agenda: i32) -> bool;

        /// Comptes Microsoft 365 connectés, pour le carnet d'adresses (0.9.0),
        /// en JSON : `[{compte, adresse, etat}]`, comme `agendasMicrosoft`.
        #[qinvokable]
        #[cxx_name = "contactsMicrosoft"]
        fn contacts_microsoft(&self) -> QString;

        /// Contacts Microsoft 365 (0.9.0) : comme `autoriserAgendasMicrosoft`.
        /// Issue : `contactsMicrosoftAutorises`.
        #[qinvokable]
        #[cxx_name = "autoriserContactsMicrosoft"]
        fn autoriser_contacts_microsoft(self: Pin<&mut Boite>, compte: i32) -> QString;

        /// Formulaire prérempli d'un événement de l'index (cf.
        /// `saisie::Saisie`, en JSON) : toute la série si `serie`, sinon
        /// l'occurrence dont `occurrence` est le début d'origine. Vide si
        /// l'événement ne se lit pas.
        #[qinvokable]
        #[cxx_name = "saisieEvenement"]
        fn saisie_evenement(&self, objet: i32, occurrence: &QString, serie: bool) -> QString;

        /// Enregistre une saisie (JSON) sur le serveur : nouvel événement, ou
        /// modification de la série ou d'une occurrence. Issue :
        /// `evenementEnregistre`, puis l'agenda relu.
        #[qinvokable]
        #[cxx_name = "enregistrerEvenement"]
        fn enregistrer_evenement(self: Pin<&mut Boite>, saisie: &QString);

        /// Supprime un événement — toute la série si `serie`, sinon
        /// l'occurrence désignée. Issue : `evenementEnregistre`.
        #[qinvokable]
        #[cxx_name = "supprimerEvenement"]
        fn supprimer_evenement(self: Pin<&mut Boite>, objet: i32, occurrence: &QString, serie: bool);

        /// Rappels échus à montrer, en JSON (cf. `agenda::Rappel`).
        #[qinvokable]
        #[cxx_name = "rappelsEchus"]
        fn rappels_echus(&self) -> QString;

        /// Un rappel vu ne revient pas.
        #[qinvokable]
        #[cxx_name = "rappelVu"]
        fn rappel_vu(&self, cle: &QString);

        /// Un rappel repoussé revient dans `minutes` minutes.
        #[qinvokable]
        #[cxx_name = "repousserRappel"]
        fn repousser_rappel(&self, cle: &QString, minutes: i32);

        /// Répond à l'invitation reçue dans la boîte `compte` (`ical` : sa
        /// partie calendrier) : `ACCEPTED`, `TENTATIVE` ou `DECLINED`. La
        /// réunion est écrite dans l'agenda de la boîte — retirée après un
        /// refus —, et le serveur en envoie la réponse à l'organisateur.
        /// Issue : `evenementEnregistre`.
        #[qinvokable]
        #[cxx_name = "repondreInvitation"]
        fn repondre_invitation(self: Pin<&mut Boite>, compte: i32, ical: &QString, reponse: &QString);

        /// Retire de l'agenda de la boîte `compte` la réunion — ou l'occurrence
        /// — qu'annule ce courriel. Issue : `evenementEnregistre`.
        #[qinvokable]
        #[cxx_name = "retirerAnnulee"]
        fn retirer_annulee(self: Pin<&mut Boite>, compte: i32, ical: &QString);

        /// Répond, depuis l'agenda, à une réunion où la boîte est invitée.
        #[qinvokable]
        #[cxx_name = "repondreEvenement"]
        fn repondre_evenement(self: Pin<&mut Boite>, objet: i32, reponse: &QString);
    }

    impl cxx_qt::Threading for Boite {}

    unsafe extern "RustQt" {
        /// La session d'un compte est ouverte et son arborescence est dans
        /// l'index.
        #[qsignal]
        #[cxx_name = "connecte"]
        fn connecte(self: Pin<&mut Boite>, compte: i32, adresse: &QString);

        /// Un dossier est synchronisé ; `veille` est vrai si c'est la veille
        /// périodique qui l'a relu, et non l'utilisateur qui l'a ouvert.
        #[qsignal]
        #[cxx_name = "dossierOuvert"]
        fn dossier_ouvert(self: Pin<&mut Boite>, compte: i32, chemin: &QString, veille: bool);

        /// Corps d'un message : affichable, ou brut si `brut` est vrai.
        /// `html` : `texte` est du HTML assaini, à afficher en texte riche ;
        /// `bloquees` : nombre d'images distantes non téléchargées.
        /// `pieces` : ses pièces jointes, en JSON (`[{indice, nom, type,
        /// taille, risquee}]`). `entete` : De, À, Cc et date (JSON, cf.
        /// `index::entete_affichable`) ; `compte` et `chemin` : son dossier —
        /// un UID ne désigne un message que dans son dossier (0.6.16).
        #[qsignal]
        #[cxx_name = "corpsRecu"]
        fn corps_recu(
            self: Pin<&mut Boite>,
            uid: i32,
            texte: &QString,
            brut: bool,
            html: bool,
            bloquees: i32,
            pieces: &QString,
            confirmation: &QString,
            entete: &QString,
            compte: i32,
            chemin: &QString,
        );

        /// Une pièce jointe est écrite sur le disque : `url` la désigne pour
        /// l'ouvrir, `chemin` pour l'afficher.
        #[qsignal]
        #[cxx_name = "pieceEcrite"]
        fn piece_ecrite(self: Pin<&mut Boite>, url: &QString, chemin: &QString, ouvrir: bool);

        /// Une pièce jointe est écrite pour être jointe à une rédaction.
        #[qsignal]
        #[cxx_name = "pieceAJoindre"]
        fn piece_a_joindre(self: Pin<&mut Boite>, url: &QString);

        /// Messages écrits pour être joints à la rédaction `jeton` : `urls`,
        /// liste JSON des fichiers `.eml` ; `erreurs`, ce qui n'a pu l'être
        /// (vide si tout est là).
        #[qsignal]
        #[cxx_name = "messagesAJoindre"]
        fn messages_a_joindre(self: Pin<&mut Boite>, jeton: &QString, urls: &QString, erreurs: &QString);

        /// Messages du dossier ouvert marqués lus ou non lus : l'interface met
        /// à jour leurs seules lignes, sans relire la liste. `uids` : « 3,5,7 ».
        #[qsignal]
        #[cxx_name = "lusModifies"]
        fn lus_modifies(self: Pin<&mut Boite>, uids: &QString, lu: bool);

        /// Le message `uid` vient de s'afficher non lu, et `delaiLu` en
        /// diffère le marquage : l'interface rappelle `marquerLuDiffere` après
        /// `secondes`.
        #[qsignal]
        #[cxx_name = "marquageLuDiffere"]
        fn marquage_lu_differe(self: Pin<&mut Boite>, uid: i32, secondes: i32);

        /// Des drapeaux ont changé dans le dossier ouvert.
        #[qsignal]
        #[cxx_name = "drapeauxModifies"]
        fn drapeaux_modifies(self: Pin<&mut Boite>);

        /// Un déplacement est terminé : `nombre` messages déplacés, `erreurs`
        /// vide si tout s'est bien passé ; `annulable` : Ctrl+Z le défait.
        #[qsignal]
        #[cxx_name = "deplacementTermine"]
        fn deplacement_termine(self: Pin<&mut Boite>, nombre: i32, erreurs: &QString, annulable: bool);

        /// Une annulation (Ctrl+Z) est terminée : `nombre` messages revenus
        /// dans leur dossier, `absents` introuvables là où le déplacement les
        /// avait mis (déplacés ou effacés depuis), `erreurs` vide si tout
        /// s'est bien passé.
        #[qsignal]
        #[cxx_name = "annulationTerminee"]
        fn annulation_terminee(self: Pin<&mut Boite>, nombre: i32, absents: i32, erreurs: &QString);

        /// Des filtres ont agi sur la boîte de réception d'un compte :
        /// `touches` messages, `deplacements` déplacements lancés — chacun
        /// rendra `deplacementTermine`.
        #[qsignal]
        #[cxx_name = "filtresAppliques"]
        fn filtres_appliques(self: Pin<&mut Boite>, compte: i32, touches: i32, deplacements: i32);

        /// Du nouveau courrier dans la boîte de réception d'un compte (0.6.2) :
        /// `nombre` messages non lus, que les filtres n'ont ni marqués lus ni
        /// rangés ; l'expéditeur et l'objet du dernier.
        #[qsignal]
        #[cxx_name = "nouveauCourrier"]
        fn nouveau_courrier(self: Pin<&mut Boite>, compte: i32, nombre: i32, expediteur: &QString, sujet: &QString);

        /// Corbeille et indésirables d'un compte vidés : `nombre` messages
        /// effacés définitivement. Émis une fois par compte concerné.
        #[qsignal]
        #[cxx_name = "corbeillesVidees"]
        fn corbeilles_videes(self: Pin<&mut Boite>, nombre: i32);

        /// Messages effacés pour de bon (0.6.24) : `nombre`, ou aucun et
        /// pourquoi (`erreur`). Émis une fois par `effacerDans` ou
        /// `executerPurge` parti.
        #[qsignal]
        #[cxx_name = "messagesEffaces"]
        fn messages_effaces(self: Pin<&mut Boite>, compte: i32, chemin: &QString, nombre: i32, erreur: &QString);

        /// Décompte d'un vidage partiel (0.6.24) : `nombre` messages répondent
        /// aux critères, ou -1 et pourquoi (`erreur`).
        #[qsignal]
        #[cxx_name = "purgePreparee"]
        fn purge_preparee(self: Pin<&mut Boite>, compte: i32, chemin: &QString, nombre: i32, erreur: &QString);

        /// Sous-dossier créé : il figure dans l'arborescence, son parent
        /// déplié.
        #[qsignal]
        #[cxx_name = "dossierCree"]
        fn dossier_cree(self: Pin<&mut Boite>, compte: i32, chemin: &QString, nom: &QString);

        /// Dossier renommé, sous-dossiers compris : l'arborescence porte le
        /// nouveau nom, et le dossier ouvert, s'il en était, a suivi.
        #[qsignal]
        #[cxx_name = "dossierRenomme"]
        fn dossier_renomme(self: Pin<&mut Boite>, compte: i32, ancien: &QString, nouveau: &QString, nom: &QString);

        /// Une opération a échoué. `etape` : « connexion », « identifiants »,
        /// « dossier », « message », « tri » ou « reseau » (la session du
        /// compte est alors perdue).
        #[qsignal]
        #[cxx_name = "echec"]
        fn echec(self: Pin<&mut Boite>, compte: i32, etape: &QString, message: &QString);

        /// Compte Microsoft autorisé, enregistré et en cours de connexion.
        /// `jeton` — le jeton de rafraîchissement — va au coffre sous la clé
        /// du compte, une fois la connexion acceptée.
        #[qsignal]
        #[cxx_name = "microsoftConnecte"]
        fn microsoft_connecte(self: Pin<&mut Boite>, adresse: &QString, hote: &QString, jeton: &QString);

        /// Connexion Microsoft non aboutie. `consentement` : l'organisation
        /// veut que son administrateur autorise MMail (`consentementMicrosoft`).
        #[qsignal]
        #[cxx_name = "microsoftRefuse"]
        fn microsoft_refuse(self: Pin<&mut Boite>, message: &QString, consentement: bool);

        /// Issue de `autoriserCouleursOutlook` : `message` vide, l'autorisation
        /// est donnée et les couleurs sont en cours de reprise ; sinon, ce qui
        /// l'a empêchée.
        #[qsignal]
        #[cxx_name = "couleursOutlook"]
        fn couleurs_outlook(self: Pin<&mut Boite>, compte: i32, message: &QString);

        /// Règles d'Outlook accordées aux filtres (0.9.0) : `message` vide,
        /// rien à dire ; `aAutoriser` : un filtre attend que MMail soit
        /// autorisé à modifier les réglages de la boîte.
        #[qsignal]
        #[cxx_name = "reglesOutlook"]
        fn regles_outlook(self: Pin<&mut Boite>, compte: i32, message: &QString, a_autoriser: bool);

        /// Compte Google autorisé, enregistré et en cours de connexion : comme
        /// `microsoftConnecte`.
        #[qsignal]
        #[cxx_name = "googleConnecte"]
        fn google_connecte(self: Pin<&mut Boite>, adresse: &QString, hote: &QString, jeton: &QString);

        /// Connexion Google non aboutie : le motif, à montrer tel quel.
        #[qsignal]
        #[cxx_name = "googleRefuse"]
        fn google_refuse(self: Pin<&mut Boite>, message: &QString);

        /// Microsoft a renouvelé le jeton de rafraîchissement d'un compte : il
        /// remplace l'ancien au coffre.
        #[qsignal]
        #[cxx_name = "jetonRenouvele"]
        fn jeton_renouvele(self: Pin<&mut Boite>, adresse: &QString, hote: &QString, jeton: &QString);

        /// Rédaction préparée (JSON, cf. `redaction::Preparation`) pour la
        /// fenêtre désignée par `jeton`.
        #[qsignal]
        #[cxx_name = "preparation"]
        fn preparation(self: Pin<&mut Boite>, jeton: &QString, contenu: &QString);

        /// Message envoyé ; `avertissement` non vide si une suite a échoué
        /// (copie dans « Éléments envoyés », marquage de l'original).
        #[qsignal]
        #[cxx_name = "envoye"]
        fn envoye(self: Pin<&mut Boite>, jeton: &QString, avertissement: &QString);

        /// Brouillon enregistré sous l'UID `uid` du dossier des brouillons
        /// `chemin` du compte `compte`.
        #[qsignal]
        #[cxx_name = "brouillonEnregistre"]
        fn brouillon_enregistre(self: Pin<&mut Boite>, jeton: &QString, uid: i32, compte: i32, chemin: &QString);

        /// Message rangé dans « Envoi différé », pour partir à `echeance`
        /// (secondes Unix, en texte : QML n'a pas d'entier sur 64 bits).
        #[qsignal]
        #[cxx_name = "programme"]
        fn programme(self: Pin<&mut Boite>, jeton: &QString, echeance: &QString);

        /// UID des messages du dossier `chemin` dont le texte contient chacun
        /// des mots de `texte`, d'après le serveur (« 3,5,7 »).
        #[qsignal]
        #[cxx_name = "resultatsServeur"]
        fn resultats_serveur(self: Pin<&mut Boite>, compte: i32, chemin: &QString, texte: &QString, uids: &QString);

        /// Recherche sur toutes les boîtes : UID trouvés par le serveur dans
        /// un dossier (« 3,5,7 », déjà rangés dans l'index), et nombre de
        /// dossiers qui restent à interroger pour ce compte.
        #[qsignal]
        #[cxx_name = "resultatsPartout"]
        fn resultats_partout(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            texte: &QString,
            uids: &QString,
            restants: i32,
        );

        /// Recherche sur le serveur (0.6.16) : le serveur n'a pas fini de
        /// chercher dans le dossier `chemin` — `dossier` : son nom lisible,
        /// `motif` : pourquoi. Ce dossier ne rend que les résultats de l'index ;
        /// `resultatsServeur` suit ce signal, `resultatsPartout` le précède.
        /// Le compte, lui, n'est pas touché.
        #[qsignal]
        #[cxx_name = "rechercheInachevee"]
        fn recherche_inachevee(
            self: Pin<&mut Boite>,
            compte: i32,
            chemin: &QString,
            dossier: &QString,
            texte: &QString,
            motif: &QString,
        );

        /// Messages différés partis ; `erreurs` non vide si certains ont échoué.
        #[qsignal]
        #[cxx_name = "differesEnvoyes"]
        fn differes_envoyes(self: Pin<&mut Boite>, nombre: i32, erreurs: &QString);

        /// Préparation, envoi ou enregistrement impossible.
        #[qsignal]
        #[cxx_name = "echecRedaction"]
        fn echec_redaction(self: Pin<&mut Boite>, jeton: &QString, message: &QString);

        /// Envoi impossible faute de réseau, avant que le texte du message
        /// ne parte (0.6.34) : il n'est pas parti, la rédaction attend le
        /// retour du réseau pour repartir.
        #[qsignal]
        #[cxx_name = "envoiEnAttente"]
        fn envoi_en_attente(self: Pin<&mut Boite>, jeton: &QString, message: &QString);

        /// Synchronisation des agendas terminée : `change` si la vue est à
        /// relire ; `erreurs` : une ligne par boîte en échec.
        #[qsignal]
        #[cxx_name = "agendasSynchronises"]
        fn agendas_synchronises(self: Pin<&mut Boite>, change: bool, erreurs: &QString);

        /// Issue de `autoriserAgendasMicrosoft` : `message` vide, l'autorisation
        /// est donnée et les agendas du compte sont en cours de lecture ;
        /// sinon, ce qui l'a empêchée.
        #[qsignal]
        #[cxx_name = "agendasMicrosoftAutorises"]
        fn agendas_microsoft_autorises(self: Pin<&mut Boite>, compte: i32, message: &QString);

        /// Issue de `autoriserContactsMicrosoft`, comme pour les agendas.
        #[qsignal]
        #[cxx_name = "contactsMicrosoftAutorises"]
        fn contacts_microsoft_autorises(self: Pin<&mut Boite>, compte: i32, message: &QString);

        /// Issue de `autoriserAgendasCollegues`, comme pour les agendas.
        #[qsignal]
        #[cxx_name = "agendasColleguesAutorises"]
        fn agendas_collegues_autorises(self: Pin<&mut Boite>, compte: i32, message: &QString);

        /// Réponse automatique d'absence du compte, lue (`lireAbsence`) ou
        /// enregistrée puis relue (`poserAbsence`, `ecrite`) : `json` a la
        /// forme de `poserAbsence`. En échec, `json` est vide et `message` dit
        /// pourquoi ; `aAutoriser` : Microsoft attend l'autorisation des
        /// réglages de la boîte (`autoriserAbsence`).
        #[qsignal]
        #[cxx_name = "absenceRecue"]
        fn absence_recue(
            self: Pin<&mut Boite>,
            compte: i32,
            json: &QString,
            message: &QString,
            a_autoriser: bool,
            ecrite: bool,
        );

        /// Écriture dans l'agenda terminée : `message` dit pourquoi elle a
        /// échoué.
        #[qsignal]
        #[cxx_name = "evenementEnregistre"]
        fn evenement_enregistre(self: Pin<&mut Boite>, ok: bool, message: &QString);

        /// Lien de la réunion à ouvrir (cf. `ouvrir_visio`), vide s'il n'y en
        /// a pas ; `message` dit pourquoi ce n'est pas le lien direct d'hôte.
        #[qsignal]
        #[cxx_name = "visioPrete"]
        fn visio_prete(self: Pin<&mut Boite>, lien: &QString, message: &QString);

        /// Écriture dans les carnets d'adresses terminée, index relu (0.6.20) :
        /// `message` en rend compte ; `conflit` : une fiche avait changé
        /// ailleurs, rien n'a été écrasé.
        #[qsignal]
        #[cxx_name = "contactsEcrits"]
        fn contacts_ecrits(self: Pin<&mut Boite>, ok: bool, message: &QString, conflit: bool);

        /// Le message affiché porte une invitation, une réponse ou une
        /// annulation : de quoi en montrer le bandeau, en JSON (cf.
        /// `decrire_invitation`) ; vide sinon.
        #[qsignal]
        #[cxx_name = "invitationRecue"]
        fn invitation_recue(self: Pin<&mut Boite>, uid: i32, invitation: &QString);

        /// Demande de désabonnement en un clic terminée : `hote` est le
        /// serveur qui l'a reçue ; `message` dit pourquoi elle a échoué.
        #[qsignal]
        #[cxx_name = "desabonnementFait"]
        fn desabonnement_fait(self: Pin<&mut Boite>, ok: bool, hote: &QString, message: &QString);

        /// Sauvegarde la configuration du profil chez le service de M-Media
        /// (cf. `sauvegarde`) : une copie par compte connecté, chiffrée par
        /// sa clé, rangée sous le numéro `poste`. `reglages` : les réglages
        /// de l'interface, en JSON ; `empreinte` : celle de la dernière
        /// sauvegarde faite — si rien n'a changé depuis, rien ne part ;
        /// `mots_de_passe` : faux si l'utilisateur ne garde pas les siens.
        /// Rend faux si rien n'est lancé. Issue : `configurationSauvegardee`
        /// ou `sauvegardeEchouee`.
        #[qinvokable]
        #[cxx_name = "sauvegarderConfiguration"]
        fn sauvegarder_configuration(
            self: Pin<&mut Boite>,
            reglages: &QString,
            poste: &QString,
            empreinte: &QString,
            mots_de_passe: bool,
        ) -> bool;

        /// Cherche les sauvegardes que la clé d'un compte connecté ouvre.
        /// Issue : `sauvegardesTrouvees`.
        #[qinvokable]
        #[cxx_name = "chercherSauvegardes"]
        fn chercher_sauvegardes(self: Pin<&mut Boite>, compte: i32);

        /// Restaure la sauvegarde d'un poste, trouvée par
        /// `chercherSauvegardes` : comptes, état local des dossiers et des
        /// agendas, images des signatures. Rend en JSON ce qui revient à
        /// l'interface — `{"reglages": {…}, "comptes": [{adresse, hote,
        /// motDePasse?}], "images": n}` —, vide en cas d'échec (`erreur`).
        #[qinvokable]
        #[cxx_name = "restaurerConfiguration"]
        fn restaurer_configuration(self: Pin<&mut Boite>, poste: &QString) -> QString;

        /// Numéro neuf pour un poste qui n'a pas encore sauvegardé.
        #[qinvokable]
        #[cxx_name = "nouveauPoste"]
        fn nouveau_poste(self: &Boite) -> QString;

        /// Sauvegarde déposée : `copies` comptes la portent.
        #[qsignal]
        #[cxx_name = "configurationSauvegardee"]
        fn configuration_sauvegardee(self: Pin<&mut Boite>, empreinte: &QString, copies: i32);

        /// Sauvegarde impossible : une ligne par compte en échec.
        #[qsignal]
        #[cxx_name = "sauvegardeEchouee"]
        fn sauvegarde_echouee(self: Pin<&mut Boite>, message: &QString);

        /// Sauvegardes trouvées pour un compte, en JSON : `[{poste, nom,
        /// memeNom, date, programme, comptes: [adresse]}]`, la plus récente
        /// d'abord. `erreur` : le service n'a pas pu répondre.
        #[qsignal]
        #[cxx_name = "sauvegardesTrouvees"]
        fn sauvegardes_trouvees(self: Pin<&mut Boite>, compte: i32, sauvegardes: &QString, erreur: &QString);
    }
}

use core::pin::Pin;
use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};

use crate::redaction::{self, Fichier, Preparation, Redaction};
use crate::smtp;

/// Délai sans commande au bout duquel un fil de travail relit ses compteurs.
const VEILLE: Duration = Duration::from_secs(120);

/// Port IMAPS : le seul que vise le client (TLS implicite).
const PORT_IMAPS: u16 = 993;

/// Dossier des messages qui attendent leur heure d'envoi, créé au premier
/// envoi différé. Il vit sur le serveur : tout MMail ouvert sur le compte les
/// envoie à l'échéance.
const DOSSIER_DIFFERE: &str = "Envoi différé";

/// De quoi ouvrir une session sur un compte. Ne vit qu'en mémoire : le mot de
/// passe est au coffre du système, jamais dans l'index.
#[derive(Clone)]
struct Identifiants {
    hote: String,
    /// Serveur de soumission, s'il n'est pas celui de la lecture ; vide sinon.
    hote_envoi: String,
    utilisateur: String,
    /// Vide pour un compte à jetons (Microsoft, Google).
    mot_de_passe: String,
    /// Compte à jetons : ses jetons OAuth2, partagés par toutes ses
    /// sessions ; `None` pour un mot de passe.
    oauth: Option<crate::oauth::Partage>,
}

impl Identifiants {
    /// Serveur auquel remettre les messages.
    fn serveur_envoi(&self) -> &str {
        if self.hote_envoi.is_empty() {
            &self.hote
        } else {
            &self.hote_envoi
        }
    }
}

/// Ouvre une session IMAP authentifiée sur un compte.
fn ouvrir_imap(p: &Identifiants) -> Result<Client, Erreur> {
    let mut client = Client::connecter(&p.hote, PORT_IMAPS)?;
    authentifier(&mut client, p)?;
    Ok(client)
}

/// Authentifie une session : mot de passe, ou jeton OAuth2 d'un compte
/// Microsoft ou Google — redemandé une fois si le serveur le refuse (révoqué,
/// ou périmé avant l'heure annoncée).
fn authentifier(client: &mut Client, p: &Identifiants) -> Result<(), Erreur> {
    let Some(jetons) = &p.oauth else {
        return client.ouvrir_session(&p.utilisateur, &p.mot_de_passe);
    };
    let service = crate::oauth::fournisseur(jetons);
    let portee = service.portee_imap();
    let jeton = crate::oauth::jeton_acces(jetons, portee).map_err(|e| e.vers_erreur(service.nom()))?;
    match client.ouvrir_session_jeton(&p.utilisateur, &jeton) {
        Err(Erreur::Refuse(_)) => {
            crate::oauth::oublier(jetons, portee);
            let jeton = crate::oauth::jeton_acces(jetons, portee).map_err(|e| e.vers_erreur(service.nom()))?;
            client.ouvrir_session_jeton(&p.utilisateur, &jeton)
        }
        autre => autre,
    }
}

/// Remet un message : par SMTP, par Graph pour un compte Microsoft (le SMTP
/// authentifié y est coupé par défaut), par SMTP avec un jeton pour un compte
/// Google.
fn remettre_message(
    id: &Identifiants,
    de: &str,
    destinataires: &[String],
    octets: &[u8],
    accuse: bool,
) -> Result<(), Erreur> {
    use crate::microsoft::{self as ms, ErreurOAuth};
    use crate::oauth::Fournisseur;
    let Some(jetons) = &id.oauth else {
        return smtp::envoyer(id.serveur_envoi(), &id.utilisateur, &id.mot_de_passe, de, destinataires, octets, accuse);
    };
    if crate::oauth::fournisseur(jetons) == Fournisseur::Google {
        use crate::google::{HOTE_SMTP, PORTEE_MAIL};
        let jeton = crate::oauth::jeton_acces(jetons, PORTEE_MAIL).map_err(|e| e.vers_erreur("Google"))?;
        return match smtp::envoyer_jeton(HOTE_SMTP, &id.utilisateur, &jeton, de, destinataires, octets, accuse) {
            Err(Erreur::Refuse(m)) if m.starts_with("authentification") => {
                crate::oauth::oublier(jetons, PORTEE_MAIL);
                let jeton = crate::oauth::jeton_acces(jetons, PORTEE_MAIL).map_err(|e| e.vers_erreur("Google"))?;
                smtp::envoyer_jeton(HOTE_SMTP, &id.utilisateur, &jeton, de, destinataires, octets, accuse)
            }
            autre => autre,
        };
    }
    let jeton = ms::jeton_acces(jetons, ms::PORTEE_ENVOI)?;
    match ms::envoyer(&jeton, octets, destinataires) {
        Err(ErreurOAuth::Refus { code, .. }) if code == "InvalidAuthenticationToken" => {
            ms::oublier(jetons, ms::PORTEE_ENVOI);
            let jeton = ms::jeton_acces(jetons, ms::PORTEE_ENVOI)?;
            ms::envoyer(&jeton, octets, destinataires).map_err(Erreur::from)
        }
        autre => autre.map_err(Erreur::from),
    }
}

/// Ce que rend une connexion OAuth2 aboutie (Microsoft, Google) : l'adresse
/// du compte, ses jetons.
struct ConnexionOAuth {
    adresse: String,
    /// Application de la connexion (Microsoft), qui seule acceptera ce jeton
    /// de rafraîchissement ; vide pour Google.
    client: String,
    rafraichissement: String,
    acces: String,
    duree: u64,
}

/// Ce que le service doit rendre à l'échange du code : l'adresse du compte
/// (`id_token`) et un jeton de rafraîchissement.
/// `client` : l'application qui a mené la connexion (Microsoft ; vide pour
/// Google).
fn connexion_aboutie(
    r: crate::oauth::ReponseJeton,
    nom: &str,
    client: &str,
) -> Result<ConnexionOAuth, crate::oauth::ErreurOAuth> {
    use crate::oauth::ErreurOAuth;
    let refus = |code: &str, description: String| ErreurOAuth::Refus { code: code.into(), description };
    let adresse = r
        .id_token
        .as_deref()
        .and_then(crate::oauth::adresse_id_token)
        .ok_or_else(|| refus("adresse", format!("{nom} n'a pas donné l'adresse du compte")))?;
    let rafraichissement = r
        .rafraichissement
        .clone()
        .ok_or_else(|| refus("offline_access", format!("{nom} n'a pas rendu de jeton de rafraîchissement")))?;
    Ok(ConnexionOAuth { adresse, client: client.to_string(), rafraichissement, acces: r.acces, duree: r.duree })
}

/// Dossier cible d'un déplacement.
#[derive(Clone)]
struct Cible {
    compte: i64,
    chemin: String,
    /// Identifiants de la boîte cible quand elle n'est pas la boîte source.
    identifiants: Option<Identifiants>,
}

/// De quoi défaire un déplacement demandé par l'utilisateur — une suppression
/// est un déplacement vers la corbeille —, comme Ctrl+Z dans Outlook : où le
/// déplacement a mis les messages, comment les y retrouver, d'où ils venaient.
#[derive(Clone)]
struct Annulation {
    compte: i64,
    chemin: String,
    /// Validité de `chemin` pour les UID ci-dessous ; 0 : aucun UID connu.
    validite: u32,
    /// Par message : son UID dans `chemin`, que le serveur a donné au
    /// déplacement (`COPYUID` ; 0 s'il ne l'a pas dit), et son `Message-ID`
    /// (vide s'il n'en a pas), qui le retrouve à défaut.
    reperes: Vec<(u32, String)>,
    origine_compte: i64,
    origine: String,
}

/// Un geste que Ctrl+Z défait : un déplacement de messages (une suppression
/// en est un), ou un dossier mis à la corbeille (0.8.5), que le serveur a
/// renommé avec ses sous-dossiers.
#[derive(Clone)]
enum Geste {
    Messages(Annulation),
    Dossier { compte: i64, dans_corbeille: String, origine: String, separateur: String },
}

/// Annulations gardées : les plus anciennes sortent.
const ANNULATIONS_GARDEES: usize = 20;

impl Annulation {
    /// L'annulation d'un déplacement fait : `message_ids`, un par UID de
    /// `uids`, lus dans l'index avant le déplacement.
    fn apres(
        compte: i64,
        source: &str,
        cible: &Cible,
        uids: &[u32],
        message_ids: Vec<String>,
        rapport: &Rapport,
    ) -> Annulation {
        let (validite, paires) = rapport.correspondances.clone().unwrap_or_default();
        let donnes: HashMap<u32, u32> = paires.into_iter().collect();
        let reperes = uids
            .iter()
            .zip(message_ids.into_iter().chain(std::iter::repeat(String::new())))
            .map(|(uid, message_id)| (donnes.get(uid).copied().unwrap_or(0), message_id))
            .collect();
        Annulation {
            compte: cible.compte,
            chemin: cible.chemin.clone(),
            validite,
            reperes,
            origine_compte: compte,
            origine: source.to_string(),
        }
    }
}

/// `Message-ID` de messages d'un dossier, d'après l'index : un par UID, vide
/// pour un message que l'index ne connaît pas ou qui n'en a pas.
fn message_ids_de(magasin: &Magasin, compte: i64, chemin: &str, uids: &[u32]) -> Vec<String> {
    let id = magasin.dossier_id(compte, chemin).ok();
    uids.iter()
        .map(|&uid| id.and_then(|id| magasin.message(id, uid).ok().flatten()).map(|m| m.message_id).unwrap_or_default())
        .collect()
}

/// Les messages d'une annulation, dans le dossier où le déplacement les a mis,
/// qui est alors sélectionné : par l'UID que le serveur a donné, si la
/// validité du dossier n'a pas changé et qu'il y est encore ; sinon par le
/// `Message-ID` — le plus récent s'il y en a plusieurs. Rend leurs UID et le
/// nombre de messages introuvables (déplacés ou effacés depuis, ou sans
/// `Message-ID` cherchable : vide, ou porteur d'un retour à la ligne, qui ne
/// part pas au serveur — cf. `imap::citable`).
fn retrouver(client: &mut Client, a: &Annulation) -> Result<(Vec<u32>, usize), Echec> {
    let selection = client.selectionner(&a.chemin, None)?;
    let presents: HashSet<u32> = if a.validite != 0 && selection.etat.uid_validity == a.validite {
        let donnes: Vec<u32> = a.reperes.iter().map(|r| r.0).filter(|&u| u > 0).collect();
        client.presents(&donnes)?.into_iter().collect()
    } else {
        HashSet::new()
    };
    let mut trouves: Vec<u32> = Vec::new();
    let mut a_chercher: Vec<&str> = Vec::new();
    for (uid, message_id) in &a.reperes {
        if *uid > 0 && presents.contains(uid) {
            trouves.push(*uid);
        } else {
            a_chercher.push(message_id);
        }
    }
    let mut absents = 0;
    for message_id in a_chercher {
        if message_id.is_empty() || !crate::imap::citable(message_id) {
            absents += 1;
            continue;
        }
        let candidat = client.chercher_message_id(message_id)?.into_iter().filter(|u| !trouves.contains(u)).max();
        match candidat {
            Some(uid) => trouves.push(uid),
            None => absents += 1,
        }
    }
    Ok((trouves, absents))
}

/// Déplacement d'un filtre vers une autre boîte, qui n'était pas connectée
/// quand le filtre a joué (0.6.33) : au démarrage, l'ordre des connexions
/// n'est pas fixé. Il part dès que source et cible sont connectées.
struct DeplacementDiffere {
    compte: i64,
    source: String,
    uids: Vec<u32>,
    cible_compte: i64,
    chemin: String,
}

/// Ce que l'interface demande au fil de travail d'un compte.
#[derive(Clone)]
enum Commande {
    /// Relire l'arborescence et les compteurs.
    Arborescence,
    OuvrirDossier(String),
    /// Lire un message : sa source si `brut`, sinon de quoi l'afficher, avec
    /// ses images distantes si `distantes`.
    Corps {
        chemin: String,
        uid: u32,
        brut: bool,
        distantes: bool,
        numero: u64,
    },
    /// Écrire une pièce jointe : dans `destination` si elle est donnée, sinon
    /// dans le dossier de travail, pour l'ouvrir.
    Piece {
        chemin: String,
        uid: u32,
        indice: usize,
        destination: Option<PathBuf>,
        joindre: bool,
    },
    /// Écrire des messages entiers en `.eml` pour les joindre à la rédaction
    /// `jeton`.
    JoindreMessages {
        chemin: String,
        uids: Vec<u32>,
        jeton: String,
    },
    /// `discret` : marquage d'un message qu'on affiche ; l'interface a déjà
    /// mis sa ligne à jour et ne relit pas la liste.
    MarquerLu {
        chemin: String,
        uids: Vec<u32>,
        lu: bool,
        discret: bool,
    },
    MarquerSuivi {
        chemin: String,
        uids: Vec<u32>,
        suivi: bool,
    },
    /// Poser ou retirer une catégorie (0.6.15).
    MarquerCategorie {
        chemin: String,
        uids: Vec<u32>,
        mot_cle: String,
        present: bool,
    },
    /// Changer le catalogue des catégories d'une boîte (chemin de sa boîte de
    /// réception), relu sur le serveur juste avant.
    Catalogue {
        boite: String,
        changement: Changement,
        avant: Option<Categorie>,
    },
    /// Reprendre les couleurs des catégories d'Outlook (Microsoft 365, 0.9.0),
    /// toutes, après l'autorisation de lire les réglages de la boîte.
    CouleursOutlook,
    /// Accorder les règles de la boîte de réception d'Outlook aux filtres
    /// « aussi dans Outlook » (Microsoft 365, 0.9.0).
    Regles,
    /// Lire la réponse automatique d'absence de la boîte, ou
    /// l'enregistrer puis la relire.
    Absence(Option<crate::microsoft::absence::Reglage>),
    /// Envoyer une confirmation de lecture (identifiants présents) ou
    /// l'ignorer (absents) ; le message reçoit `$MDNSent` dans les deux cas.
    Confirmer {
        chemin: String,
        uid: u32,
        identifiants: Option<Identifiants>,
    },
    /// Envoyer les messages différés arrivés à échéance.
    EnvoyerDifferes {
        identifiants: Identifiants,
    },
    /// `annulable` : déplacement demandé par l'utilisateur, que Ctrl+Z
    /// défait (pas celui d'un filtre).
    Deplacer {
        source: String,
        uids: Vec<u32>,
        cible: Cible,
        annulable: bool,
    },
    /// Défaire un déplacement (Ctrl+Z) : les messages de `annulation`, là où
    /// il les a mis — dans cette boîte —, reviennent dans `cible`, leur
    /// dossier d'origine.
    Rapatrier {
        annulation: Annulation,
        cible: Cible,
    },
    /// Vider entièrement les dossiers désignés (corbeille, indésirables) de ce
    /// compte : purge définitive côté serveur.
    ViderDossiers {
        chemins: Vec<String>,
    },
    /// Effacer pour de bon ces messages d'un dossier (0.6.24), si sa validité
    /// est encore `validite` (0 : non vérifiée).
    Effacer {
        chemin: String,
        validite: u32,
        uids: Vec<u32>,
    },
    /// Compter, sans rien effacer, les messages d'un dossier qui répondent à
    /// des critères de vidage partiel (0.6.24) ; `numero` : celui de la
    /// demande (cf. `purge_numero`).
    PreparerPurge {
        chemin: String,
        criteres: crate::purge::Criteres,
        numero: u64,
    },
    /// Créer un dossier — le sous-dossier `nom` de `parent` —, et s'y abonner.
    CreerDossier {
        parent: String,
        chemin: String,
        nom: String,
    },
    /// Renommer le dossier `ancien` en `nouveau` — `nom`, tel que tapé —,
    /// ses sous-dossiers avec lui.
    RenommerDossier {
        ancien: String,
        nouveau: String,
        nom: String,
        separateur: String,
    },
    /// Effacer des dossiers de la corbeille, avec leurs messages, les plus
    /// profonds d'abord (0.8.5).
    EffacerDossiers {
        chemins: Vec<String>,
    },
    /// Reprendre les déplacements interrompus dont ce compte est la source.
    Reprendre(HashMap<i64, Identifiants>),
    /// Préparer une réponse, un transfert ou la reprise d'un brouillon.
    /// `autres` : les autres adresses d'envoi du compte (0.6.7).
    Preparer {
        chemin: String,
        uid: u32,
        mode: String,
        jeton: String,
        autres: Vec<String>,
    },
    /// Envoyer : il faut le mot de passe, que le fil a oublié une fois la
    /// session IMAP ouverte — il revient avec la commande.
    Envoyer {
        redaction: Redaction,
        identifiants: Identifiants,
    },
    /// Le message est parti — par son propre fil, le SMTP ne bloquant plus
    /// le compte (0.5.9) : sa copie dans « Éléments envoyés », le brouillon
    /// repris effacé, le message d'origine marqué.
    ApresEnvoi {
        redaction: Redaction,
        copie: Vec<u8>,
    },
    Brouillon {
        redaction: Redaction,
    },
    /// Veille périodique, émise par le fil lui-même.
    Veille,
    /// Le serveur a signalé, pendant `IDLE`, un changement du dossier ouvert :
    /// il est resynchronisé. Émise par le fil lui-même.
    Signale,
    /// Garder sur le poste les messages récents d'un dossier (décision 17),
    /// par petits lots, après tout ce que l'utilisateur demande.
    Precharger {
        chemin: String,
    },
    /// Relire les boîtes de réception des boîtes partagées que ce compte
    /// apporte à « Toutes les BàL » (0.6.25), sans les ouvrir : à la
    /// connexion, puis après chaque veille. Émise par le fil lui-même.
    RelevePartagees,
}

impl Commande {
    /// Vrai si `self`, arrivée après `anterieure`, la rend caduque.
    fn remplace(&self, anterieure: &Commande) -> bool {
        use Commande::*;
        if let (Precharger { chemin: a }, Precharger { chemin: b }) = (self, anterieure) {
            return a == b;
        }
        // Lecture pour la fenêtre d'un message (numéro 0, 0.6.16) : ni
        // remplacée par l'affichage d'un autre message, ni ne le remplace.
        if matches!(anterieure, Corps { numero: 0, .. })
            || (matches!(self, Corps { numero: 0, .. }) && matches!(anterieure, Corps { .. }))
        {
            return false;
        }
        matches!(
            (self, anterieure),
            (OuvrirDossier(_), OuvrirDossier(_))
                | (OuvrirDossier(_), Corps { .. })
                | (Corps { .. }, Corps { .. })
                | (Arborescence, Arborescence)
                | (EnvoyerDifferes { .. }, EnvoyerDifferes { .. })
                | (Signale, Signale)
                | (RelevePartagees, RelevePartagees)
                | (Regles, Regles)
                | (Absence(None), Absence(None))
        ) || (matches!(anterieure, Veille) && (self.comptee() || matches!(self, Veille)))
    }

    /// Ordre de passage dans la file : ce que l'utilisateur demande, puis le
    /// préchargement et la relève des boîtes partagées. La recherche sur le
    /// serveur a sa propre connexion (0.6.16, cf. `Recherche`).
    fn rang(&self) -> u8 {
        match self {
            Commande::Precharger { .. } | Commande::RelevePartagees => 1,
            _ => 0,
        }
    }

    /// Vrai si la commande vient de l'interface et compte dans `occupe`.
    fn comptee(&self) -> bool {
        // Les tâches de fond ne font pas tourner l'indicateur d'activité.
        !matches!(
            self,
            Commande::Veille
                | Commande::Signale
                | Commande::EnvoyerDifferes { .. }
                | Commande::Precharger { .. }
                | Commande::RelevePartagees
        )
    }
}

/// Retire de la file les commandes qu'une commande postérieure rend caduques,
/// en gardant l'ordre des autres.
fn regrouper(file: Vec<Commande>) -> (Vec<Commande>, usize) {
    let garder: Vec<bool> =
        (0..file.len()).map(|i| !file[i + 1..].iter().any(|suivante| suivante.remplace(&file[i]))).collect();
    let mut abandonnees = 0;
    let gardees = file
        .into_iter()
        .zip(garder)
        .filter_map(|(commande, garde)| {
            if !garde && commande.comptee() {
                abandonnees += 1;
            }
            garde.then_some(commande)
        })
        .collect();
    (gardees, abandonnees)
}

/// Ce que le fil de travail rend à l'interface.
// Une valeur à la fois passe d'un fil à l'autre : la taille de la plus grosse
// variante (`Parti`, qui porte la rédaction) ne coûte rien qui vaille un `Box`.
#[allow(clippy::large_enum_variant)]
enum Issue {
    Connecte,
    Arborescence,
    Dossier {
        chemin: String,
        veille: bool,
    },
    /// `non_lu` : le message l'était à sa lecture, l'interface le marque
    /// « lu » (cf. `marquer_lu_a_l_affichage`).
    Corps {
        chemin: String,
        uid: u32,
        lu: Lu,
        non_lu: bool,
        numero: u64,
    },
    /// Un lot du préchargement est fait ; `reste` s'il en faut un autre. Reste
    /// dans le fil : l'interface n'en sait rien.
    Precharge {
        chemin: String,
        reste: bool,
    },
    Piece {
        fichier: PathBuf,
        ouvrir: bool,
        joindre: bool,
    },
    /// Messages écrits en `.eml` pour la rédaction `jeton` ; `erreurs` : ceux
    /// qui manquent, et pourquoi.
    MessagesAJoindre {
        jeton: String,
        fichiers: Vec<PathBuf>,
        erreurs: Vec<String>,
    },
    Marque {
        discret: bool,
    },
    /// `annulation` : de quoi le défaire, s'il était annulable.
    Deplace {
        cible: i64,
        chemin_cible: String,
        rapport: Rapport,
        annulation: Option<Annulation>,
    },
    /// Une annulation (Ctrl+Z) est faite : les messages sont revenus dans
    /// `chemin_cible` de `cible`, ou `rapport` dit ce qui a manqué.
    Rapatrie {
        cible: i64,
        chemin_cible: String,
        rapport: Rapport,
    },
    /// Un déplacement n'aura pas lieu (échec, ou commande abandonnée avec la
    /// session) : l'interface remet les lignes qu'elle avait retirées.
    DeplacementEchoue {
        message: String,
    },
    /// UID trouvés par le serveur pour une recherche ; `inacheve` : le
    /// serveur n'a pas fini, et pourquoi (0.6.16).
    Recherche {
        chemin: String,
        texte: String,
        uids: Vec<u32>,
        inacheve: Option<String>,
    },
    /// UID trouvés par le serveur dans un dossier, pour une recherche sur
    /// toutes les boîtes ; `restants` : dossiers encore à interroger.
    RecherchePartout {
        chemin: String,
        texte: String,
        uids: Vec<u32>,
        restants: usize,
        inacheve: Option<String>,
    },
    /// Un marquage n'a pas atteint le serveur : l'index du dossier a peut-être
    /// pris de l'avance, il sera réconcilié à la prochaine ouverture.
    MarquageAbandonne {
        chemin: String,
    },
    /// Corbeille et indésirables de ce compte vidés : `nombre` messages effacés.
    Vide {
        nombre: u32,
    },
    /// Messages effacés pour de bon (0.6.24) ; `erreur` non vide : aucun.
    Efface {
        chemin: String,
        nombre: u32,
        erreur: String,
    },
    /// Décompte d'un vidage partiel (0.6.24) ; `erreur` non vide : pas de
    /// décompte.
    PurgePreparee {
        chemin: String,
        numero: u64,
        validite: u32,
        uids: Vec<u32>,
        erreur: String,
    },
    DossierCree {
        parent: String,
        chemin: String,
        nom: String,
    },
    DossierRenomme {
        ancien: String,
        nouveau: String,
        nom: String,
        separateur: String,
    },
    /// Des déplacements interrompus ont été repris : ni demandés à l'instant,
    /// ni attendus par l'interface, qui n'a qu'à relire ses compteurs.
    Repris {
        rapport: Rapport,
    },
    Echec {
        etape: &'static str,
        message: String,
        session_perdue: bool,
    },
    Prepare {
        jeton: String,
        contenu: String,
    },
    Envoye {
        jeton: String,
        avertissement: String,
    },
    /// Le fil d'envoi a fini : parti, ou `erreur`. Remise même si la session
    /// du compte a changé entre-temps — un message parti doit avoir sa suite.
    /// `hors_connexion` : l'erreur est une coupure du réseau d'avant la
    /// remise du texte — le message n'est pas parti (0.6.34).
    Parti {
        redaction: Redaction,
        copie: Vec<u8>,
        erreur: Option<String>,
        hors_connexion: bool,
    },
    BrouillonEnregistre {
        jeton: String,
        uid: u32,
        compte: i64,
        chemin: String,
    },
    Programme {
        jeton: String,
        echeance: i64,
    },
    DifferesEnvoyes {
        nombre: usize,
        erreurs: String,
    },
    EchecRedaction {
        jeton: String,
        message: String,
    },
    /// Envoi impossible faute de réseau, le message n'est pas parti (0.6.34).
    EnvoiEnAttente {
        jeton: String,
        message: String,
    },
    /// Règles d'Outlook accordées (`Commande::Regles`) : filtres partis,
    /// écritures faites, filtres qu'Outlook ne sait pas faire (nom, raison).
    Regles {
        envoyes: usize,
        ecritures: usize,
        refus: Vec<(String, String)>,
        erreur: Option<String>,
        a_autoriser: bool,
    },
    /// Réponse automatique d'absence (`Commande::Absence`) ; en échec, le
    /// motif, et si l'autorisation des réglages de la boîte manque.
    Absence {
        ecrite: bool,
        lue: Result<crate::microsoft::absence::Absence, (String, bool)>,
    },
}

/// Session d'un compte, vue de l'interface.
struct Session {
    envoi: Sender<Commande>,
    /// Commandes de l'interface en cours ou en attente, connexion comprise.
    attente: Arc<AtomicUsize>,
    generation: u64,
}

/// État de connexion d'un compte, tel que l'arborescence l'affiche.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Etat {
    HorsLigne,
    Connexion,
    Pret,
    Erreur,
}

impl Etat {
    fn code(self) -> &'static str {
        match self {
            Etat::HorsLigne => "horsligne",
            Etat::Connexion => "connexion",
            Etat::Pret => "pret",
            Etat::Erreur => "erreur",
        }
    }
}

pub struct BoiteRust {
    occupe: bool,
    erreur: QString,
    /// Connexion Microsoft lancée sous Android, en attente de l'adresse de
    /// retour : (client, state, vérificateur PKCE, adresse).
    attente_microsoft: Option<(String, String, String, String)>,
    revision: i32,
    compte_courant: i32,
    dossier_courant: QString,
    en_attente: i32,
    profil: String,
    magasin: Option<Magasin>,
    sessions: HashMap<i64, Session>,
    identites: HashMap<i64, Identifiants>,
    etats: HashMap<i64, Etat>,
    /// Motif de la dernière perte de session de chaque compte : l'interface
    /// le montre au survol de « erreur », quand le message passager s'est
    /// effacé.
    motifs: HashMap<i64, String>,
    /// Comptes créés par une connexion pas encore aboutie.
    nouveaux: HashSet<i64>,
    generation: u64,
    /// Dossier ouvert : compte, chemin, identifiant dans l'index.
    courant: Option<(i64, String, i64)>,
    /// Liste envoyée en dernier à l'interface (cf. `ListeEnvoyee`).
    liste: Option<ListeEnvoyee>,
    /// Marquages lu / non lu demandés par l'utilisateur : par message (dossier,
    /// UID), le numéro d'affichage (`AFFICHAGE`) du moment. Un affichage
    /// demandé avant ne marque plus le message « lu » (0.6.7).
    marquages: HashMap<(i64, u32), u64>,
    agenda_occupe: bool,
    /// Lecture des agendas Microsoft 365 (0.9.0), par compte : autorisée, ou
    /// refusée — elle n'est alors redemandée qu'à la demande de l'utilisateur.
    agendas_microsoft: HashMap<i64, bool>,
    /// De même pour la lecture des contacts Microsoft 365 (0.9.0).
    contacts_microsoft: HashMap<i64, bool>,
    /// Par compte Microsoft 365 : la lecture des agendas des collègues est-elle
    /// autorisée (dernière demande de jeton) ?
    agendas_collegues: HashMap<i64, bool>,
    /// Comptes dont le serveur est (ou n'est pas) celui de MMEDIA, vérifié
    /// une fois par lancement avec la synchronisation des agendas (cf.
    /// `visio::meme_serveur`) : service de visio d'office.
    serveurs_mmedia: HashMap<i64, bool>,
    /// Une synchronisation des agendas demandée pendant qu'une autre tournait
    /// (après une autorisation) : relancée à la fin de celle-ci.
    agendas_a_relire: bool,
    contacts_occupe: bool,
    delai_lu: i32,
    revision_categories: i32,
    /// Empreinte des catalogues rangés à la dernière relecture : un
    /// changement fait augmenter `revision_categories`.
    empreinte_catalogues: u64,
    /// Message affiché non lu dont `delai_lu` diffère le marquage ; oublié dès
    /// qu'un autre message est demandé.
    lu_differe: Option<LuDiffere>,
    /// Comptes dont le serveur a accepté le mot de passe pendant cette
    /// session : seule leur clé sert à la sauvegarde.
    authentifies: HashSet<i64>,
    sauvegarde_en_cours: bool,
    /// Sauvegardes lues par `chercher_sauvegardes`, par numéro de poste.
    sauvegardes_lues: HashMap<String, crate::sauvegarde::Document>,
    /// Numéro de la recherche sur le serveur en cours : une nouvelle, ou
    /// l'arrêt, l'augmente, et les fils de la précédente s'arrêtent (0.6.16).
    recherche: Arc<AtomicU64>,
    /// Le dernier `chercher` n'a trouvé qu'en tolérant des fautes (0.6.22).
    recherche_approchee: AtomicBool,
    /// Dernier décompte d'un vidage partiel, montré à l'utilisateur (0.6.24).
    purge: Option<PurgePrete>,
    /// Numéro de la dernière demande de décompte : la réponse d'une demande
    /// antérieure — critères changés, nouveau « Compter » — est ignorée, le
    /// décompte gardé est toujours celui que l'interface montre.
    purge_numero: u64,
    /// Déplacements des filtres en attente de la connexion de leur boîte
    /// cible (0.6.33).
    filtres_differes: Vec<DeplacementDiffere>,
    annulation: QString,
    /// Suppressions et déplacements demandés par l'utilisateur, le dernier à
    /// la fin : ce que Ctrl+Z défait, l'un après l'autre.
    annulations: Vec<Geste>,
    /// Dossiers en route vers la corbeille (0.8.5) : (compte, chemin dans la
    /// corbeille, chemin d'origine, séparateur). Le geste n'est retenu qu'une
    /// fois le renommage fait.
    suppressions_dossiers: Vec<(i64, String, String, String)>,
}

/// Décompte d'un vidage partiel (0.6.24) : à la confirmation, ces messages-là
/// partent, et seulement eux — jamais une nouvelle recherche sur les critères.
struct PurgePrete {
    compte: i64,
    chemin: String,
    validite: u32,
    uids: Vec<u32>,
}

/// Liste envoyée à l'interface : dossier, et pour chaque message son UID, sa
/// date et l'empreinte de ses champs — de quoi ne lui renvoyer que ce qui a
/// changé. Un gros dossier part par pages (0.5.9) : `fin` est la clé (date,
/// UID) du dernier message envoyé tant qu'il en reste ; les changements ne
/// portent que jusque-là, la suite arrive avec les pages. `version` : celle du
/// dossier dans l'index au moment de l'envoi — tant qu'elle n'a pas bougé,
/// rien n'est à relire (0.6.6).
struct ListeEnvoyee {
    dossier: i64,
    empreintes: Vec<(u32, i64, u64)>,
    fin: Option<(i64, u32)>,
    version: i64,
}

impl ListeEnvoyee {
    /// L'interface ne montre plus, pour ces messages, ce que dit la liste
    /// envoyée : leur empreinte ne correspond plus à rien, la prochaine
    /// différence les renvoie, et la version oubliée la fait calculer.
    fn oublier(&mut self, uids: &[u32]) {
        for e in self.empreintes.iter_mut().filter(|e| uids.contains(&e.0)) {
            e.2 = 0;
        }
        self.version = -1;
    }
}

/// Message affiché non lu, en attente de son marquage « lu » (cf. `delai_lu`).
struct LuDiffere {
    compte: i64,
    chemin: String,
    dossier: i64,
    uid: u32,
    numero: u64,
}

/// Vrai si l'utilisateur a marqué ce message (lu ou non lu) après la demande
/// d'affichage `numero` : le marquage automatique de cet affichage n'a plus
/// cours.
fn marque_depuis(marquages: &HashMap<(i64, u32), u64>, dossier: i64, uid: u32, numero: u64) -> bool {
    marquages.get(&(dossier, uid)).is_some_and(|&n| n >= numero)
}

/// Messages de la première page d'une liste : de quoi remplir l'écran le plus
/// grand, aussitôt.
const PREMIERE_PAGE: usize = 200;

impl Default for BoiteRust {
    fn default() -> Self {
        Self {
            occupe: false,
            erreur: QString::from(""),
            attente_microsoft: None,
            revision: 0,
            compte_courant: 0,
            dossier_courant: QString::from(""),
            en_attente: 0,
            profil: String::new(),
            magasin: None,
            sessions: HashMap::new(),
            identites: HashMap::new(),
            etats: HashMap::new(),
            motifs: HashMap::new(),
            nouveaux: HashSet::new(),
            generation: 0,
            courant: None,
            liste: None,
            marquages: HashMap::new(),
            agenda_occupe: false,
            agendas_microsoft: HashMap::new(),
            contacts_microsoft: HashMap::new(),
            agendas_collegues: HashMap::new(),
            serveurs_mmedia: HashMap::new(),
            agendas_a_relire: false,
            contacts_occupe: false,
            delai_lu: 0,
            revision_categories: 0,
            empreinte_catalogues: 0,
            lu_differe: None,
            authentifies: HashSet::new(),
            sauvegarde_en_cours: false,
            sauvegardes_lues: HashMap::new(),
            recherche: Arc::new(AtomicU64::new(0)),
            recherche_approchee: AtomicBool::new(false),
            purge: None,
            filtres_differes: Vec::new(),
            purge_numero: 0,
            annulation: QString::from(""),
            annulations: Vec::new(),
            suppressions_dossiers: Vec::new(),
        }
    }
}

impl qobject::Boite {
    pub fn ouvrir_profil(mut self: Pin<&mut Self>, chemin: &QString) -> bool {
        let chemin = chemin.to_string();
        if self.magasin.is_some() && self.profil == chemin {
            return true;
        }
        match Magasin::ouvrir(&chemin) {
            Ok(magasin) => {
                // Les pièces jointes ouvertes lors d'une session précédente
                // n'ont plus à traîner sur le disque — sauf un fichier modifié
                // ou ajouté dans leur dossier, que l'interface proposera
                // d'enregistrer ailleurs (`piecesModifiees`, 0.7.10).
                let pieces = dossier_pieces(&chemin);
                let _ = crate::pieces_ouvertes::menage(&pieces);
                let _ = crate::pieces_ouvertes::fermer_racine(&pieces);
                let _ = std::fs::remove_dir_all(dossier_affichage(&chemin));
                // Messages gardés sur le poste : ce qui est sorti de la fenêtre
                // d'un mois, puis ce que l'index ne connaît plus. Dans un fil à
                // part, par sa propre connexion à l'index : parcourir des
                // dizaines de milliers de fichiers retardait l'apparition de la
                // fenêtre.
                let profil = chemin.clone();
                let _ = thread::Builder::new().name("mmail-menage".into()).spawn(move || {
                    let Ok(magasin) = Magasin::ouvrir(&profil) else { return };
                    let cache = Cache::du_profil(&profil);
                    for id in magasin.gardes_perimes(crate::cache::limite(maintenant())).unwrap_or_default() {
                        cache.retirer(id);
                        let _ = magasin.poser_etat_corps(id, "headers");
                    }
                    if let Ok(gardes) = magasin.gardes() {
                        cache.ranger(&gardes);
                    }
                });
                let attente = magasin.nombre_operations().unwrap_or(0) as i32;
                {
                    let mut noyau = self.as_mut().rust_mut();
                    noyau.magasin = Some(magasin);
                    noyau.profil = chemin;
                }
                self.as_mut().set_en_attente(attente);
                self.as_mut().set_erreur(QString::from(""));
                self.as_mut().reviser();
                true
            }
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("index local : {e}")));
                false
            }
        }
    }

    pub fn agendas(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let comptes = magasin.comptes().unwrap_or_default();
        let liste: Vec<serde_json::Value> = magasin
            .agendas()
            .unwrap_or_default()
            .iter()
            .map(|a| {
                serde_json::json!({
                    "id": a.id,
                    "compte": a.compte,
                    "boite": comptes.iter().find(|c| c.id == a.compte).map(|c| c.adresse.as_str()).unwrap_or(""),
                    "nom": a.nom,
                    "couleur": crate::agenda::couleur(a),
                    "affiche": a.affiche,
                    "ecriture": a.ecriture,
                    // Exchange envoie lui-même les invitations.
                    "invitations": crate::microsoft::agenda::est_graph(&a.adresse)
                        || magasin.planification(a.compte).ok().flatten().unwrap_or(false),
                    "microsoft": crate::microsoft::agenda::est_graph(&a.adresse),
                    // L'agenda d'un collègue (lecture seule, retiré à la main).
                    "collegue": crate::microsoft::agenda::collegue(&a.adresse).is_some(),
                    // Le service de visio du compte ; jamais pour un agenda
                    // Microsoft 365, dont les réunions passent par Teams.
                    "visio": comptes.iter().find(|c| c.id == a.compte).map(|c| crate::visio::service_de_l_agenda(
                        crate::visio::service_du_compte(&c.visio, &c.hote, self.serveurs_mmedia.get(&c.id) == Some(&true)),
                        crate::microsoft::agenda::est_graph(&a.adresse))).unwrap_or(""),
                })
            })
            .collect();
        QString::from(&serde_json::Value::from(liste).to_string())
    }

    pub fn afficher_agenda(&self, agenda: i32, affiche: bool) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.afficher_agenda(agenda as i64, affiche);
        }
    }

    pub fn vue_agenda(&self, genre: &QString, date: &QString) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("{}");
        };
        let date = chrono::NaiveDate::parse_from_str(&date.to_string(), "%Y-%m-%d")
            .unwrap_or_else(|_| chrono::Local::now().date_naive());
        QString::from(&crate::agenda::vue(magasin, &genre.to_string(), date))
    }

    pub fn synchroniser_agendas(mut self: Pin<&mut Self>, insister: bool) {
        if self.agenda_occupe {
            return;
        }
        let Some(magasin) = self.magasin.as_ref() else { return };
        // Les comptes dont on a le mot de passe : ceux qui sont connectés. Un
        // compte Google n'a pas d'agenda CalDAV ; un compte Microsoft 365 a
        // les siens par Graph (0.9.0), une fois leur lecture autorisée — un
        // refus de la session n'est redemandé qu'à la demande.
        let mut comptes: Vec<(i64, String, Identifiants)> = Vec::new();
        // Par compte Microsoft 365 : ses agendas, ses contacts (0.9.0), chacun
        // selon son autorisation.
        let mut microsoft: Vec<(i64, String, crate::oauth::Partage, bool, bool)> = Vec::new();
        // Comptes Microsoft 365 qui suivent l'agenda d'un collègue, selon leur
        // autorisation à part.
        let mut collegues: Vec<(i64, String, crate::oauth::Partage)> = Vec::new();
        let suivis: Vec<i64> = magasin
            .agendas()
            .unwrap_or_default()
            .iter()
            .filter(|a| crate::microsoft::agenda::collegue(&a.adresse).is_some())
            .map(|a| a.compte)
            .collect();
        for c in magasin.comptes().unwrap_or_default() {
            let Some(id) = self.identites.get(&c.id) else { continue };
            match &id.oauth {
                None => comptes.push((c.id, c.adresse, id.clone())),
                Some(j) if crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft => {
                    let agenda = insister || self.agendas_microsoft.get(&c.id) != Some(&false);
                    let contacts = insister || self.contacts_microsoft.get(&c.id) != Some(&false);
                    if suivis.contains(&c.id) && (insister || self.agendas_collegues.get(&c.id) != Some(&false)) {
                        collegues.push((c.id, c.adresse.clone(), j.clone()));
                    }
                    if agenda || contacts {
                        microsoft.push((c.id, c.adresse, j.clone(), agenda, contacts));
                    }
                }
                Some(_) => {}
            }
        }
        if comptes.is_empty() && microsoft.is_empty() && collegues.is_empty() {
            return;
        }
        // Serveur de MMEDIA ou non : une fois par compte et par lancement,
        // hors de l'interface (recherche DNS), pour le service de visio
        // d'office.
        let a_verifier: Vec<(i64, String)> = comptes
            .iter()
            .filter(|(compte, _, _)| !self.serveurs_mmedia.contains_key(compte))
            .map(|(compte, _, id)| (*compte, id.hote.clone()))
            .collect();
        let profil = self.profil.clone();
        let fil = self.qt_thread();
        self.as_mut().set_agenda_occupe(true);
        let lance = thread::Builder::new().name("mmail-agenda".into()).spawn(move || {
            let verifies: Vec<(i64, bool)> = a_verifier
                .iter()
                .filter_map(|(compte, hote)| {
                    crate::visio::meme_serveur(hote, crate::visio::HOTE_MMEDIA).map(|oui| (*compte, oui))
                })
                .collect();
            // Une boîte MMEDIA reconnue : ses agendas reçoivent le service.
            let mut change = verifies.iter().any(|(_, oui)| *oui);
            let mut erreurs = Vec::new();
            let (mut autorises, mut refuses) = (Vec::new(), Vec::new());
            let (mut contacts_autorises, mut contacts_refuses) = (Vec::new(), Vec::new());
            let (mut collegues_autorises, mut collegues_refuses) = (Vec::new(), Vec::new());
            match Magasin::ouvrir(&profil) {
                Ok(magasin) => {
                    for (compte, adresse, jetons, _, contacts) in &microsoft {
                        if !*contacts {
                            continue;
                        }
                        match crate::microsoft::jeton_acces(jetons, crate::microsoft::PORTEE_CONTACTS) {
                            Ok(jeton) => {
                                contacts_autorises.push(*compte);
                                match crate::microsoft::contacts::synchroniser(&magasin, *compte, &jeton) {
                                    Ok(bilan) => {
                                        change |= bilan.change;
                                        erreurs.extend(bilan.erreurs.into_iter().map(|e| format!("{adresse} : {e}")));
                                    }
                                    Err(e) => erreurs.push(format!("{adresse} (contacts) : {e}")),
                                }
                            }
                            Err(crate::microsoft::ErreurOAuth::Reseau(m)) => {
                                erreurs.push(format!("{adresse} (contacts) : {m}"))
                            }
                            Err(_) => contacts_refuses.push(*compte),
                        }
                    }
                    for (compte, adresse, jetons, agenda, _) in &microsoft {
                        if !*agenda {
                            continue;
                        }
                        match crate::microsoft::jeton_acces(jetons, crate::microsoft::PORTEE_AGENDA) {
                            Ok(jeton) => {
                                autorises.push(*compte);
                                match crate::microsoft::agenda::synchroniser(
                                    &magasin,
                                    *compte,
                                    adresse,
                                    &jeton,
                                    chrono::Utc::now(),
                                ) {
                                    Ok(bilan) => {
                                        change |= bilan.change;
                                        erreurs.extend(bilan.erreurs.into_iter().map(|e| format!("{adresse} : {e}")));
                                    }
                                    Err(e) => erreurs.push(format!("{adresse} : {e}")),
                                }
                            }
                            // Le réseau : au passage suivant.
                            Err(crate::microsoft::ErreurOAuth::Reseau(m)) => erreurs.push(format!("{adresse} : {m}")),
                            Err(_) => refuses.push(*compte),
                        }
                    }
                    // Les agendas des collègues, après ceux de la boîte : sa
                    // synchronisation garde leurs lignes.
                    for (compte, adresse, jetons) in &collegues {
                        match crate::microsoft::jeton_acces(jetons, crate::microsoft::PORTEE_AGENDAS_COLLEGUES) {
                            Ok(jeton) => {
                                collegues_autorises.push(*compte);
                                // L'agenda de la boîte, s'il est accordé : les
                                // agendas partagés en disponibilités seulement
                                // passent par lui (getSchedule).
                                let dispos =
                                    crate::microsoft::jeton_acces(jetons, crate::microsoft::PORTEE_AGENDA).ok();
                                match crate::microsoft::agenda::synchroniser_collegues(
                                    &magasin,
                                    *compte,
                                    &jeton,
                                    dispos.as_deref(),
                                    chrono::Utc::now(),
                                ) {
                                    Ok(bilan) => {
                                        change |= bilan.change;
                                        erreurs.extend(bilan.erreurs.into_iter().map(|e| format!("{adresse} : {e}")));
                                    }
                                    Err(e) => erreurs.push(format!("{adresse} (agendas des collègues) : {e}")),
                                }
                            }
                            Err(crate::microsoft::ErreurOAuth::Reseau(m)) => {
                                erreurs.push(format!("{adresse} (agendas des collègues) : {m}"))
                            }
                            Err(_) => collegues_refuses.push(*compte),
                        }
                    }
                    for (compte, adresse, id) in &comptes {
                        let acces =
                            crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
                        match crate::caldav::synchroniser(&magasin, *compte, &id.hote, &acces, maintenant(), insister) {
                            Ok(bilan) => change |= bilan.change,
                            Err(e) => erreurs.push(format!("{adresse} : {e}")),
                        }
                        // Les carnets d'adresses, au même serveur et au même
                        // rythme que les agendas.
                        if let Err(e) =
                            crate::carddav::synchroniser(&magasin, *compte, &id.hote, &acces, maintenant(), insister)
                        {
                            erreurs.push(format!("{adresse} (contacts) : {e}"));
                        }
                    }
                }
                Err(e) => erreurs.push(format!("index local : {e}")),
            }
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                for (compte, oui) in verifies {
                    boite.as_mut().rust_mut().serveurs_mmedia.insert(compte, oui);
                }
                for compte in autorises {
                    boite.as_mut().rust_mut().agendas_microsoft.insert(compte, true);
                }
                for compte in refuses {
                    boite.as_mut().rust_mut().agendas_microsoft.insert(compte, false);
                }
                for compte in contacts_autorises {
                    boite.as_mut().rust_mut().contacts_microsoft.insert(compte, true);
                }
                for compte in contacts_refuses {
                    boite.as_mut().rust_mut().contacts_microsoft.insert(compte, false);
                }
                for compte in collegues_autorises {
                    boite.as_mut().rust_mut().agendas_collegues.insert(compte, true);
                }
                for compte in collegues_refuses {
                    boite.as_mut().rust_mut().agendas_collegues.insert(compte, false);
                }
                boite.as_mut().set_agenda_occupe(false);
                boite.as_mut().agendas_synchronises(change, &QString::from(&erreurs.join("\n")));
                if std::mem::take(&mut boite.as_mut().rust_mut().agendas_a_relire) {
                    boite.as_mut().synchroniser_agendas(true);
                }
            });
        });
        if lance.is_err() {
            self.as_mut().set_agenda_occupe(false);
        }
    }

    pub fn agendas_microsoft(&self) -> QString {
        self.etats_microsoft(&self.agendas_microsoft)
    }

    pub fn contacts_microsoft(&self) -> QString {
        self.etats_microsoft(&self.contacts_microsoft)
    }

    pub fn agendas_collegues(&self) -> QString {
        self.etats_microsoft(&self.agendas_collegues)
    }

    pub fn ajouter_agenda_collegue(mut self: Pin<&mut Self>, compte: i32, adresse: &QString) -> QString {
        let compte = compte as i64;
        let boite = adresse.to_string().trim().to_lowercase();
        if !crate::microsoft::agenda::boite_valide(&boite) {
            return QString::from("adresse de boîte invalide");
        }
        let microsoft = self
            .identites
            .get(&compte)
            .and_then(|id| id.oauth.as_ref())
            .is_some_and(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft);
        if !microsoft {
            return QString::from("l'agenda d'un collègue ne s'ajoute qu'à une boîte Microsoft 365 connectée");
        }
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index local indisponible");
        };
        let propre = magasin.compte_par_id(compte).ok().flatten().map(|c| c.adresse.to_lowercase());
        if propre.as_deref() == Some(boite.as_str()) {
            return QString::from("c'est l'adresse de cette boîte : ses agendas y sont déjà");
        }
        let adresse_index = crate::microsoft::agenda::adresse_collegue(&boite);
        match magasin.ajouter_agenda(compte, &adresse_index, &boite) {
            Ok((_, false)) => return QString::from("cet agenda est déjà dans la liste"),
            Ok(_) => {}
            Err(e) => return QString::from(&format!("index local : {e}")),
        }
        // Une autorisation refusée plus tôt se redemande par le bouton ; sinon
        // la lecture part tout de suite.
        if self.agenda_occupe {
            self.as_mut().rust_mut().agendas_a_relire = true;
        } else {
            self.as_mut().synchroniser_agendas(true);
        }
        QString::default()
    }

    pub fn retirer_agenda_collegue(self: Pin<&mut Self>, agenda: i32) -> bool {
        let Some(magasin) = self.magasin.as_ref() else { return false };
        let suivi = magasin
            .agendas()
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.id == agenda as i64)
            .is_some_and(|a| crate::microsoft::agenda::collegue(&a.adresse).is_some());
        suivi && magasin.retirer_agenda(agenda as i64).unwrap_or(false)
    }

    /// Comptes Microsoft 365 connectés et l'état d'une autorisation à part
    /// (`carte` : agendas ou contacts), en JSON.
    fn etats_microsoft(&self, carte: &HashMap<i64, bool>) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let liste: Vec<serde_json::Value> = magasin
            .comptes()
            .unwrap_or_default()
            .into_iter()
            .filter(|c| {
                self.identites
                    .get(&c.id)
                    .and_then(|id| id.oauth.as_ref())
                    .is_some_and(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
            })
            .map(|c| {
                let etat = match carte.get(&c.id) {
                    Some(true) => "autorise",
                    Some(false) => "a_autoriser",
                    None => "inconnu",
                };
                serde_json::json!({ "compte": c.id, "adresse": c.adresse, "etat": etat })
            })
            .collect();
        QString::from(&serde_json::Value::from(liste).to_string())
    }

    pub fn sauvegarder_configuration(
        mut self: Pin<&mut Self>,
        reglages: &QString,
        poste: &QString,
        empreinte: &QString,
        mots_de_passe: bool,
    ) -> bool {
        let poste = poste.to_string();
        if self.sauvegarde_en_cours || !crate::sauvegarde::poste_valide(&poste) {
            return false;
        }
        let Some(magasin) = self.magasin.as_ref() else { return false };
        // La clé de chaque copie : un compte dont le serveur a accepté le mot
        // de passe.
        let comptes: Vec<(String, String)> = magasin
            .comptes()
            .unwrap_or_default()
            .into_iter()
            .filter(|c| self.authentifies.contains(&c.id) && !c.oauth())
            .filter_map(|c| self.identites.get(&c.id).map(|i| (c.adresse, i.mot_de_passe.clone())))
            .collect();
        if comptes.is_empty() {
            return false;
        }
        let mots: HashMap<String, String> =
            if mots_de_passe { comptes.iter().cloned().collect() } else { HashMap::new() };
        let document = crate::sauvegarde::composer(
            magasin,
            &dossier_signatures(&self.profil),
            &mots,
            &reglages.to_string(),
            &crate::poste::nom(),
            env!("CARGO_PKG_VERSION"),
            maintenant(),
        );
        let document = match document {
            Ok(d) => d,
            Err(e) => {
                self.as_mut().sauvegarde_echouee(&QString::from(&e.to_string()));
                return false;
            }
        };
        let neuve = crate::sauvegarde::empreinte(&document);
        if neuve == empreinte.to_string() {
            return false;
        }
        let fil = self.qt_thread();
        self.as_mut().rust_mut().sauvegarde_en_cours = true;
        let lance = thread::Builder::new().name("mmail-sauvegarde".into()).spawn(move || {
            let mut copies = 0;
            let mut erreurs = Vec::new();
            for (adresse, mot_de_passe) in &comptes {
                let cles = crate::sauvegarde::cles(adresse, mot_de_passe);
                // La copie de ce compte ne porte que son mot de passe.
                let clair = serde_json::to_vec(&crate::sauvegarde::pour_compte(&document, adresse)).unwrap_or_default();
                match crate::sauvegarde::chiffrer(&cles, &clair)
                    .and_then(|copie| crate::sauvegarde::deposer(&cles, &poste, &copie))
                {
                    Ok(()) => copies += 1,
                    Err(e) => erreurs.push(format!("{adresse} : {e}")),
                }
            }
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                boite.as_mut().rust_mut().sauvegarde_en_cours = false;
                if erreurs.is_empty() {
                    boite.as_mut().configuration_sauvegardee(&QString::from(&neuve), copies);
                } else {
                    boite.as_mut().sauvegarde_echouee(&QString::from(&erreurs.join("\n")));
                }
            });
        });
        if lance.is_err() {
            self.as_mut().rust_mut().sauvegarde_en_cours = false;
            return false;
        }
        true
    }

    pub fn chercher_sauvegardes(mut self: Pin<&mut Self>, compte: i32) {
        let id = compte as i64;
        let adresse = self.magasin.as_ref().and_then(|m| m.compte_par_id(id).ok().flatten()).map(|c| c.adresse);
        let (Some(adresse), Some(identifiants)) = (adresse, self.identites.get(&id).cloned()) else {
            self.as_mut().sauvegardes_trouvees(compte, &QString::from("[]"), &QString::from("compte non connecté"));
            return;
        };
        if let Some(jetons) = &identifiants.oauth {
            let motif = format!(
                "compte {} : une sauvegarde se retrouve par un compte à mot de passe",
                crate::oauth::fournisseur(jetons).nom()
            );
            self.as_mut().sauvegardes_trouvees(compte, &QString::from("[]"), &QString::from(&motif));
            return;
        }
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-sauvegarde".into()).spawn(move || {
            let cles = crate::sauvegarde::cles(&adresse, &identifiants.mot_de_passe);
            let mut lus = Vec::new();
            let erreur = match crate::sauvegarde::lister(&cles) {
                Ok(copies) => {
                    for copie in copies {
                        let document = crate::sauvegarde::lire(&cles, &copie.poste)
                            .ok()
                            .and_then(|brut| crate::sauvegarde::dechiffrer(&cles, &brut))
                            .and_then(|clair| crate::sauvegarde::lire_document(&clair));
                        if let Some(d) = document {
                            lus.push((copie.poste, d));
                        }
                    }
                    String::new()
                }
                Err(e) => e.to_string(),
            };
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                let nom = crate::poste::nom();
                let resume: Vec<serde_json::Value> = lus
                    .iter()
                    .map(|(poste, d)| {
                        serde_json::json!({
                            "poste": poste,
                            "nom": d.poste,
                            "memeNom": d.poste.eq_ignore_ascii_case(&nom),
                            "date": d.date,
                            "programme": d.programme,
                            "comptes": d.comptes.iter().map(|c| c.adresse.clone()).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                boite.as_mut().rust_mut().sauvegardes_lues = lus.into_iter().collect();
                let resume = serde_json::Value::Array(resume).to_string();
                boite.as_mut().sauvegardes_trouvees(compte, &QString::from(&resume), &QString::from(&erreur));
            });
        });
        if lance.is_err() {
            self.as_mut().sauvegardes_trouvees(
                compte,
                &QString::from("[]"),
                &QString::from("fil de travail impossible"),
            );
        }
    }

    pub fn restaurer_configuration(mut self: Pin<&mut Self>, poste: &QString) -> QString {
        let Some(document) = self.sauvegardes_lues.get(&poste.to_string()).cloned() else {
            self.as_mut().set_erreur(QString::from("sauvegarde introuvable : à chercher de nouveau"));
            return QString::from("");
        };
        let Some(magasin) = self.magasin.as_ref() else {
            self.as_mut().set_erreur(QString::from("le profil n'est pas ouvert"));
            return QString::from("");
        };
        if let Err(e) = crate::sauvegarde::appliquer(magasin, &document) {
            self.as_mut().set_erreur(QString::from(&format!("restauration : {e}")));
            return QString::from("");
        }
        let signatures = dossier_signatures(&self.profil);
        let images = match crate::sauvegarde::poser_images(&document, &signatures) {
            Ok(n) => n,
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("images des signatures : {e}")));
                0
            }
        };
        let reglages: serde_json::Value =
            serde_json::from_str(&crate::sauvegarde::reglages_pour(&document, &signatures)).unwrap_or_default();
        let comptes: Vec<serde_json::Value> = document
            .comptes
            .iter()
            .map(|c| serde_json::json!({ "adresse": c.adresse, "hote": c.hote, "motDePasse": c.mot_de_passe, "auth": c.auth }))
            .collect();
        self.as_mut().reviser();
        QString::from(&serde_json::json!({ "reglages": reglages, "comptes": comptes, "images": images }).to_string())
    }

    pub fn nouveau_poste(&self) -> QString {
        QString::from(&crate::sauvegarde::nouveau_poste())
    }

    pub fn saisie_evenement(&self, objet: i32, occurrence: &QString, serie: bool) -> QString {
        use crate::microsoft::agenda as graph;
        let Some(o) = self.magasin.as_ref().and_then(|m| m.objet(objet as i64).ok().flatten()) else {
            return QString::from("");
        };
        let texte_occurrence = occurrence.to_string();
        let occurrence = if serie { None } else { texte_occurrence.parse::<i64>().ok() };
        // Microsoft 365 : chaque occurrence est un objet seul, lu comme un
        // événement simple ; une série garde sa répétition, que le formulaire
        // ne décrit pas (« AUTRE »).
        let par_graph = self.est_agenda_graph(o.agenda);
        let (ical, occurrence) = if par_graph {
            (graph::pour_le_formulaire(&o.ical).unwrap_or_default(), None)
        } else {
            (o.ical.clone(), occurrence)
        };
        match crate::saisie::saisie_de(&ical, occurrence, crate::saisie::fuseau_du_poste()) {
            Some(mut s) => {
                s.agenda = o.agenda;
                s.objet = o.id;
                if par_graph {
                    s.occurrence = if serie { String::new() } else { texte_occurrence };
                    if serie && graph::serie_de(&o.ical).is_some() {
                        s.repetition = "AUTRE".into();
                    }
                }
                QString::from(&serde_json::to_string(&s).unwrap_or_default())
            }
            None => QString::from(""),
        }
    }

    pub fn enregistrer_evenement(mut self: Pin<&mut Self>, saisie: &QString) {
        let saisie: crate::saisie::Saisie = match serde_json::from_str(&saisie.to_string()) {
            Ok(s) => s,
            Err(e) => {
                self.as_mut().evenement_enregistre(false, &QString::from(&format!("saisie illisible : {e}")));
                return;
            }
        };
        let mut saisie = saisie;
        let objet = if saisie.objet > 0 {
            self.magasin.as_ref().and_then(|m| m.objet(saisie.objet).ok().flatten())
        } else {
            None
        };
        // L'organisateur d'une réunion nouvelle : la boîte de l'agenda.
        if saisie.organisateur.is_empty() {
            let agenda = objet.as_ref().map(|o| o.agenda).unwrap_or(saisie.agenda);
            if let Some(m) = self.magasin.as_ref() {
                let compte =
                    m.agendas().unwrap_or_default().into_iter().find(|a| a.id == agenda).map(|a| a.compte).unwrap_or(0);
                saisie.organisateur = m.compte_par_id(compte).ok().flatten().map(|c| c.adresse).unwrap_or_default();
            }
        }
        if saisie.objet > 0 && objet.is_none() {
            self.as_mut().evenement_enregistre(false, &QString::from("événement introuvable dans l'index"));
            return;
        }
        let agenda = objet.as_ref().map(|o| o.agenda).unwrap_or(saisie.agenda);
        if self.est_agenda_graph(agenda) {
            match Self::ecriture_graph(self.agenda_local(agenda), objet, saisie) {
                Ok(ecriture) => self.lancer_ecriture_graph(agenda, ecriture),
                Err(motif) => self.as_mut().evenement_enregistre(false, &QString::from(&motif)),
            }
            return;
        }
        self.lancer_ecriture(
            agenda,
            Box::new(move |dav, agenda| {
                let (tz, maintenant) = (crate::saisie::fuseau_du_poste(), chrono::Utc::now());
                match objet {
                    None => {
                        let (uid, ical) = crate::saisie::creer(&saisie, tz, maintenant)?;
                        let url = format!("{}/{uid}.ics", agenda.adresse.trim_end_matches('/'));
                        crate::caldav::deposer(dav, &url, &ical, None).map(|_| ()).map_err(|e| e.to_string())
                    }
                    Some(o) => {
                        let ical = crate::saisie::modifier(&o.ical, &saisie, tz, maintenant)?;
                        let url = crate::caldav::adresse(&agenda.adresse, &o.href)
                            .ok_or("adresse de l'événement invalide")?;
                        crate::caldav::deposer(dav, &url, &ical, Some(&o.etag)).map(|_| ()).map_err(|e| e.to_string())
                    }
                }
            }),
        );
    }

    pub fn supprimer_evenement(mut self: Pin<&mut Self>, objet: i32, occurrence: &QString, serie: bool) {
        let Some(o) = self.magasin.as_ref().and_then(|m| m.objet(objet as i64).ok().flatten()) else {
            self.as_mut().evenement_enregistre(false, &QString::from("événement introuvable dans l'index"));
            return;
        };
        let occurrence = if serie { None } else { occurrence.to_string().parse::<i64>().ok() };
        let agenda = o.agenda;
        // Microsoft 365 : l'occurrence (ou l'événement) elle-même, ou sa série.
        if self.est_agenda_graph(agenda) {
            let serie_graph = crate::microsoft::agenda::serie_de(&o.ical).filter(|_| occurrence.is_none());
            let id = serie_graph.unwrap_or(o.href);
            self.lancer_ecriture_graph(agenda, crate::microsoft::agenda::Ecriture::Supprimer { id });
            return;
        }
        self.lancer_ecriture(
            agenda,
            Box::new(move |dav, agenda| {
                let url = crate::caldav::adresse(&agenda.adresse, &o.href).ok_or("adresse de l'événement invalide")?;
                match occurrence {
                    None => {
                        crate::caldav::retirer(dav, &agenda.adresse, &url, Some(&o.etag)).map_err(|e| e.to_string())
                    }
                    Some(origine) => {
                        let ical = crate::saisie::retirer_occurrence(&o.ical, origine, chrono::Utc::now())?;
                        crate::caldav::deposer(dav, &url, &ical, Some(&o.etag)).map(|_| ()).map_err(|e| e.to_string())
                    }
                }
            }),
        );
    }

    /// Écrit dans un agenda depuis un fil à part, avec les identifiants de sa
    /// boîte ; relit ensuite l'agenda — réussite ou conflit — et rend compte.
    fn lancer_ecriture(mut self: Pin<&mut Self>, agenda: i64, travail: TravailAgenda) {
        let Some(magasin) = self.magasin.as_ref() else { return };
        let Some(local) = magasin.agendas().unwrap_or_default().into_iter().find(|a| a.id == agenda) else {
            self.as_mut().evenement_enregistre(false, &QString::from("agenda introuvable"));
            return;
        };
        // Un agenda Microsoft 365 s'écrit par Graph (`lancer_ecriture_graph`).
        if crate::microsoft::agenda::est_graph(&local.adresse) {
            let motif = "agenda Microsoft 365 : écriture à faire par Graph";
            self.as_mut().evenement_enregistre(false, &QString::from(motif));
            return;
        }
        let Some(id) = self.identites.get(&local.compte).cloned() else {
            self.as_mut().evenement_enregistre(false, &QString::from("la boîte de cet agenda n'est pas connectée"));
            return;
        };
        let profil = self.profil.clone();
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-agenda-ecriture".into()).spawn(move || {
            let acces = crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
            let issue = travail(&acces, &local);
            if let Ok(magasin) = Magasin::ouvrir(&profil) {
                let _ = crate::caldav::synchroniser(&magasin, local.compte, &id.hote, &acces, maintenant(), false);
            }
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                let message = issue.as_ref().err().cloned().unwrap_or_default();
                boite.as_mut().agendas_synchronises(true, &QString::from(""));
                boite.as_mut().evenement_enregistre(issue.is_ok(), &QString::from(&message));
            });
        });
        if lance.is_err() {
            self.as_mut().evenement_enregistre(false, &QString::from("impossible de lancer l'écriture"));
        }
    }

    /// Bandeau d'une invitation, en JSON : sa description (cf.
    /// `invitation::Invitation`), la boîte et son adresse, si le serveur
    /// distribue les invitations, la réunion telle que l'agenda la connaît, et
    /// la partie calendrier (`ical`), rendue telle quelle aux actions. Une
    /// réponse reçue par l'organisateur est inscrite dans sa copie au passage.
    fn decrire_invitation(mut self: Pin<&mut Self>, compte: i64, extrait: &crate::invitation::Extrait) -> String {
        let Some(magasin) = self.magasin.as_ref() else { return String::new() };
        let moi = magasin.compte_par_id(compte).ok().flatten().map(|c| c.adresse.to_lowercase()).unwrap_or_default();
        let tz = crate::saisie::fuseau_du_poste();
        let Some(description) = crate::invitation::decrire(extrait, &tz) else { return String::new() };
        let objet = magasin.objet_par_uid(compte, &description.uid).ok().flatten();
        // Un agenda Microsoft 365 : Exchange inscrit lui-même les réponses.
        let par_graph = objet.as_ref().is_some_and(|o| {
            magasin
                .agendas()
                .unwrap_or_default()
                .iter()
                .any(|a| a.id == o.agenda && crate::microsoft::agenda::est_graph(&a.adresse))
        });
        // `null` : pas encore demandé au serveur (première synchronisation de
        // l'agenda à venir) — les boutons restent actifs.
        let planification = magasin.planification(compte).ok().flatten();
        let (sequence_agenda, ma_reponse) = objet
            .as_ref()
            .map(|o| {
                (
                    crate::invitation::identite(&o.ical).map(|(_, s)| s).unwrap_or(0),
                    crate::invitation::reponse_de(&o.ical, &moi),
                )
            })
            .unwrap_or((-1, String::new()));
        let mut inscrite = false;
        if extrait.methode == "REPLY" {
            // Seule la copie de l'organisateur — la boîte — reçoit les réponses.
            let organisateur = description.organisateur.as_ref().is_some_and(|p| p.adresse == moi);
            if let Some(o) = objet.as_ref().filter(|_| organisateur && !par_graph) {
                if let Ok(Some(ical)) = crate::invitation::inscrire_reponse(&o.ical, &extrait.ical) {
                    inscrite = true;
                    let (agenda, href, etag) = (o.agenda, o.href.clone(), o.etag.clone());
                    self.as_mut().lancer_ecriture(
                        agenda,
                        Box::new(move |dav, agenda| {
                            let url = crate::caldav::adresse(&agenda.adresse, &href)
                                .ok_or("adresse de l'événement invalide")?;
                            crate::caldav::deposer(dav, &url, &ical, Some(&etag)).map(|_| ()).map_err(|e| e.to_string())
                        }),
                    );
                }
            }
        }
        serde_json::json!({
            "invitation": description,
            "compte": compte,
            "moi": moi,
            "planification": planification,
            "dansAgenda": objet.is_some(),
            "sequenceAgenda": sequence_agenda,
            "maReponse": ma_reponse,
            "inscrite": inscrite,
            "ical": extrait.ical,
        })
        .to_string()
    }

    /// Agenda où écrire une réunion reçue par la boîte `compte` : celui qui
    /// la porte déjà, sinon l'agenda personnel, sinon le premier qui accepte
    /// l'écriture.
    fn agenda_de_reception(
        magasin: &Magasin,
        compte: i64,
        objet: Option<&crate::magasin::ObjetLocal>,
    ) -> Option<crate::magasin::AgendaLocal> {
        let agendas: Vec<_> = magasin.agendas().ok()?.into_iter().filter(|a| a.compte == compte).collect();
        if let Some(o) = objet {
            return agendas.into_iter().find(|a| a.id == o.agenda);
        }
        let modifiables: Vec<_> = agendas.into_iter().filter(|a| a.ecriture).collect();
        modifiables
            .iter()
            .find(|a| a.adresse.trim_end_matches('/').ends_with("/personal"))
            .or(modifiables.first())
            .cloned()
    }

    /// Écrit, depuis un fil à part, la réponse `reponse` de la boîte `compte`
    /// à la réunion `uid` — `ical` : l'invitation, ou la réunion telle que
    /// l'agenda la connaît. L'agenda est d'abord relu : la réunion a pu y
    /// arriver depuis (SOGo y dépose l'invitation d'un collègue), et l'écrire
    /// à côté en ferait un doublon. Le serveur avertit l'organisateur ; après
    /// un refus, la réunion est retirée, comme le fait Outlook.
    fn ecrire_reponse(mut self: Pin<&mut Self>, compte: i64, uid: String, ical: String, reponse: String) {
        let moi = self
            .magasin
            .as_ref()
            .and_then(|m| m.compte_par_id(compte).ok().flatten())
            .map(|c| c.adresse.to_lowercase())
            .unwrap_or_default();
        self.as_mut().lancer_pour_compte(
            compte,
            Box::new(move |dav, magasin| {
                let objet = magasin.objet_par_uid(compte, &uid).map_err(|e| e.to_string())?;
                let agenda = Self::agenda_de_reception(magasin, compte, objet.as_ref())
                    .ok_or("aucun agenda de cette boîte n'accepte l'écriture")?;
                let ecrit =
                    crate::invitation::repondre(&ical, objet.as_ref().map(|o| o.ical.as_str()), &moi, &reponse)?;
                let url = match &objet {
                    Some(o) => {
                        crate::caldav::adresse(&agenda.adresse, &o.href).ok_or("adresse de l'événement invalide")?
                    }
                    None => format!("{}/{}.ics", agenda.adresse.trim_end_matches('/'), nom_d_objet(&uid)),
                };
                let etag = crate::caldav::deposer(dav, &url, &ecrit, objet.as_ref().map(|o| o.etag.as_str()))
                    .map_err(|e| e.to_string())?;
                if reponse == "DECLINED" {
                    crate::caldav::retirer(dav, &agenda.adresse, &url, etag.as_deref()).map_err(|e| e.to_string())?;
                }
                Ok(())
            }),
        );
    }

    pub fn repondre_invitation(mut self: Pin<&mut Self>, compte: i32, ical: &QString, reponse: &QString) {
        let ical = ical.to_string();
        let Some((uid, _)) = crate::invitation::identite(&ical) else {
            self.as_mut().evenement_enregistre(false, &QString::from("invitation illisible"));
            return;
        };
        // Microsoft 365 : Exchange a déjà inscrit la réunion dans l'agenda de
        // la boîte ; la réponse part de là, et Exchange prévient
        // l'organisateur.
        if self.compte_microsoft(compte as i64) {
            let ecriture = crate::microsoft::agenda::Ecriture::RepondreInvitation { uid, reponse: reponse.to_string() };
            self.lancer_graph(compte as i64, ecriture);
            return;
        }
        self.ecrire_reponse(compte as i64, uid, ical, reponse.to_string());
    }

    pub fn repondre_evenement(mut self: Pin<&mut Self>, objet: i32, reponse: &QString) {
        let Some(magasin) = self.magasin.as_ref() else { return };
        let Some(o) = magasin.objet(objet as i64).ok().flatten() else {
            self.as_mut().evenement_enregistre(false, &QString::from("événement introuvable dans l'index"));
            return;
        };
        let compte =
            magasin.agendas().unwrap_or_default().into_iter().find(|a| a.id == o.agenda).map(|a| a.compte).unwrap_or(0);
        // Microsoft 365 : Exchange prévient l'organisateur ; une série reçoit
        // la réponse pour toutes ses occurrences.
        if self.est_agenda_graph(o.agenda) {
            let id = crate::microsoft::agenda::serie_de(&o.ical).unwrap_or(o.href);
            let ecriture = crate::microsoft::agenda::Ecriture::Repondre { id, reponse: reponse.to_string() };
            self.lancer_ecriture_graph(o.agenda, ecriture);
            return;
        }
        let uid = crate::invitation::identite(&o.ical).map(|(u, _)| u).unwrap_or_default();
        self.ecrire_reponse(compte, uid, o.ical, reponse.to_string());
    }

    pub fn retirer_annulee(mut self: Pin<&mut Self>, compte: i32, ical: &QString) {
        let (compte, ical) = (compte as i64, ical.to_string());
        let Some((uid, _)) = crate::invitation::identite(&ical) else {
            self.as_mut().evenement_enregistre(false, &QString::from("annulation illisible"));
            return;
        };
        // Une occurrence annulée : une exception dans la série ; la réunion
        // entière : l'objet retiré.
        let occurrence = crate::agenda::analyser(&ical).and_then(|r| {
            r.enfants.iter().filter(|c| c.nom == "VEVENT").find_map(|c| crate::saisie::origine_de(&r, c))
        });
        // Microsoft 365 : la réunion entière retirée par Graph ; une occurrence
        // annulée reste dans l'agenda, marquée annulée par Exchange.
        if self.compte_microsoft(compte) {
            if occurrence.is_some() {
                let motif = "une occurrence annulée se retire dans Outlook ; l'agenda la montre déjà annulée";
                self.as_mut().evenement_enregistre(false, &QString::from(motif));
            } else {
                self.lancer_graph(compte, crate::microsoft::agenda::Ecriture::RetirerAnnulee { uid });
            }
            return;
        }
        self.as_mut().lancer_pour_compte(
            compte,
            Box::new(move |dav, magasin| {
                let Some(o) = magasin.objet_par_uid(compte, &uid).map_err(|e| e.to_string())? else { return Ok(()) };
                let agenda = Self::agenda_de_reception(magasin, compte, Some(&o)).ok_or("agenda introuvable")?;
                let url = crate::caldav::adresse(&agenda.adresse, &o.href).ok_or("adresse de l'événement invalide")?;
                match occurrence {
                    Some(origine) => {
                        let ical = crate::saisie::retirer_occurrence(&o.ical, origine, chrono::Utc::now())?;
                        crate::caldav::deposer(dav, &url, &ical, Some(&o.etag)).map(|_| ()).map_err(|e| e.to_string())
                    }
                    None => {
                        crate::caldav::retirer(dav, &agenda.adresse, &url, Some(&o.etag)).map_err(|e| e.to_string())
                    }
                }
            }),
        );
    }

    fn agenda_local(&self, agenda: i64) -> Option<crate::magasin::AgendaLocal> {
        self.magasin.as_ref()?.agendas().ok()?.into_iter().find(|a| a.id == agenda)
    }

    /// Le compte passe-t-il par Microsoft 365 (jetons de Microsoft) ?
    fn compte_microsoft(&self, compte: i64) -> bool {
        self.identites
            .get(&compte)
            .and_then(|id| id.oauth.as_ref())
            .is_some_and(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
    }

    fn est_agenda_graph(&self, agenda: i64) -> bool {
        self.agenda_local(agenda).is_some_and(|a| crate::microsoft::agenda::est_graph(&a.adresse))
    }

    /// Ce que le formulaire demande d'écrire dans un agenda Microsoft 365. Une
    /// série n'y change que son titre, son lieu, sa description, son rappel
    /// et ses participants : son horaire et sa répétition se changent dans
    /// Outlook.
    fn ecriture_graph(
        agenda: Option<crate::magasin::AgendaLocal>,
        objet: Option<crate::magasin::ObjetLocal>,
        saisie: crate::saisie::Saisie,
    ) -> Result<crate::microsoft::agenda::Ecriture, String> {
        use crate::microsoft::agenda::{self as graph, Ecriture};
        let Some(o) = objet else {
            let agenda = agenda.ok_or("agenda introuvable")?;
            return Ok(Ecriture::Creer { agenda: graph::identifiant(&agenda.adresse).to_string(), saisie });
        };
        match graph::serie_de(&o.ical) {
            Some(serie) if saisie.occurrence.is_empty() => {
                let tz = crate::saisie::fuseau_du_poste();
                let avant = graph::pour_le_formulaire(&o.ical).and_then(|i| crate::saisie::saisie_de(&i, None, tz));
                let horaire_change = avant
                    .is_some_and(|a| a.debut != saisie.debut || a.fin != saisie.fin || a.journee != saisie.journee);
                if horaire_change || saisie.repetition != "AUTRE" {
                    return Err("l'horaire et la répétition d'une série Microsoft 365 se changent dans Outlook ; \
                                ici, une occurrence à la fois"
                        .into());
                }
                Ok(Ecriture::ModifierSerie { serie, saisie })
            }
            Some(_) if !saisie.repetition.is_empty() => {
                Err("une occurrence d'une série ne se répète pas elle-même".into())
            }
            _ => Ok(Ecriture::Modifier { href: o.href, saisie }),
        }
    }

    /// Écrit dans un agenda Microsoft 365 depuis un fil à part, par Graph,
    /// puis relit les agendas de la boîte et rend compte, comme
    /// `lancer_ecriture`.
    fn lancer_ecriture_graph(mut self: Pin<&mut Self>, agenda: i64, ecriture: crate::microsoft::agenda::Ecriture) {
        let Some(local) = self.agenda_local(agenda) else {
            self.as_mut().evenement_enregistre(false, &QString::from("agenda introuvable"));
            return;
        };
        // L'agenda d'un collègue se lit seulement (`Calendars.Read.Shared`).
        if crate::microsoft::agenda::collegue(&local.adresse).is_some() {
            self.as_mut().evenement_enregistre(false, &QString::from("agenda d'un collègue, en lecture seule"));
            return;
        }
        self.lancer_graph(local.compte, ecriture);
    }

    /// Le travail de `lancer_ecriture_graph`, pour la boîte `compte`.
    fn lancer_graph(mut self: Pin<&mut Self>, compte: i64, ecriture: crate::microsoft::agenda::Ecriture) {
        let adresse = self
            .magasin
            .as_ref()
            .and_then(|m| m.compte_par_id(compte).ok().flatten())
            .map(|c| c.adresse)
            .unwrap_or_default();
        let Some(jetons) = self.identites.get(&compte).and_then(|id| id.oauth.clone()) else {
            self.as_mut().evenement_enregistre(false, &QString::from("la boîte de cet agenda n'est pas connectée"));
            return;
        };
        let profil = self.profil.clone();
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-agenda-ecriture".into()).spawn(move || {
            let tz = crate::saisie::fuseau_du_poste();
            let issue = crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_AGENDA)
                .map_err(|e| format!("autorisation des agendas : {e}"))
                .and_then(|jeton| {
                    let issue = crate::microsoft::agenda::ecrire(&jeton, &ecriture, tz);
                    if let Ok(magasin) = Magasin::ouvrir(&profil) {
                        let _ = crate::microsoft::agenda::synchroniser(
                            &magasin,
                            compte,
                            &adresse,
                            &jeton,
                            chrono::Utc::now(),
                        );
                    }
                    issue
                });
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                let message = issue.as_ref().err().cloned().unwrap_or_default();
                boite.as_mut().agendas_synchronises(true, &QString::from(""));
                boite.as_mut().evenement_enregistre(issue.is_ok(), &QString::from(&message));
            });
        });
        if lance.is_err() {
            self.as_mut().evenement_enregistre(false, &QString::from("impossible de lancer l'écriture"));
        }
    }

    /// Comme `lancer_ecriture`, pour une écriture dont l'agenda ne se décide
    /// qu'après avoir relu ceux de la boîte `compte` : le travail reçoit
    /// l'index à jour.
    fn lancer_pour_compte(mut self: Pin<&mut Self>, compte: i64, travail: TravailCompte) {
        let Some(id) = self.identites.get(&compte).cloned() else {
            self.as_mut().evenement_enregistre(false, &QString::from("cette boîte n'est pas connectée"));
            return;
        };
        if let Some(jetons) = &id.oauth {
            let motif = format!("pas d'agenda pour un compte {} dans MMail", crate::oauth::fournisseur(jetons).nom());
            self.as_mut().evenement_enregistre(false, &QString::from(&motif));
            return;
        }
        let profil = self.profil.clone();
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-agenda-ecriture".into()).spawn(move || {
            let acces = crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
            let issue = match Magasin::ouvrir(&profil) {
                Ok(magasin) => {
                    let _ = crate::caldav::synchroniser(&magasin, compte, &id.hote, &acces, maintenant(), true);
                    let issue = travail(&acces, &magasin);
                    let _ = crate::caldav::synchroniser(&magasin, compte, &id.hote, &acces, maintenant(), false);
                    issue
                }
                Err(e) => Err(format!("index local : {e}")),
            };
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                let message = issue.as_ref().err().cloned().unwrap_or_default();
                boite.as_mut().agendas_synchronises(true, &QString::from(""));
                boite.as_mut().evenement_enregistre(issue.is_ok(), &QString::from(&message));
            });
        });
        if lance.is_err() {
            self.as_mut().evenement_enregistre(false, &QString::from("impossible de lancer l'écriture"));
        }
    }

    pub fn rappels_echus(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let rappels = crate::agenda::rappels_echus(magasin, chrono::Utc::now());
        QString::from(&serde_json::to_string(&rappels).unwrap_or_else(|_| "[]".into()))
    }

    pub fn rappel_vu(&self, cle: &QString) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.poser_rappel(&cle.to_string(), true, 0, maintenant());
        }
    }

    pub fn repousser_rappel(&self, cle: &QString, minutes: i32) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ =
                magasin.poser_rappel(&cle.to_string(), false, maintenant() + minutes.max(1) as i64 * 60, maintenant());
        }
    }

    pub fn comptes(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let comptes = magasin.comptes().unwrap_or_default();
        let corps: Vec<String> = comptes
            .iter()
            .map(|c| {
                format!(
                    r#"{{"id":{},"adresse":{},"hote":{},"hoteEnvoi":{},"auth":{},"visio":{},"etat":{}}}"#,
                    c.id,
                    texte_json(&c.adresse),
                    texte_json(&c.hote),
                    texte_json(&c.hote_envoi),
                    texte_json(&c.auth),
                    texte_json(&c.visio),
                    texte_json(self.etat(c.id).code())
                )
            })
            .collect();
        QString::from(&format!("[{}]", corps.join(",")))
    }

    pub fn connecter(mut self: Pin<&mut Self>, hote: &QString, adresse: &QString, mot_de_passe: &QString) -> bool {
        let (hote, adresse) = (hote.to_string().trim().to_string(), adresse.to_string().trim().to_string());
        if hote.is_empty() || adresse.is_empty() {
            self.as_mut().set_erreur(QString::from("serveur et adresse sont obligatoires"));
            return false;
        }
        let compte = {
            let Some(magasin) = self.magasin.as_ref() else {
                self.as_mut().set_erreur(QString::from("le profil n'est pas ouvert"));
                return false;
            };
            let nouveau = matches!(magasin.compte_connu(&adresse), Ok(None));
            match magasin.compte(&adresse, &hote, PORT_IMAPS, &adresse) {
                Ok(id) => {
                    let present = magasin.compte_par_id(id).ok().flatten();
                    let hote_envoi = present.as_ref().map(|c| c.hote_envoi.clone()).unwrap_or_default();
                    let service = present.and_then(|c| c.fournisseur());
                    (id, nouveau, hote_envoi, service)
                }
                Err(e) => {
                    let message = QString::from(&format!("index local : {e}"));
                    self.as_mut().set_erreur(message);
                    return false;
                }
            }
        };
        let (id, nouveau, hote_envoi, service) = compte;
        // Compte à jetons (Microsoft, Google) : ce que l'interface tient du
        // coffre est le jeton de rafraîchissement, pas un mot de passe.
        let (mot_de_passe, oauth) = match service {
            Some(f) => (String::new(), Some(crate::oauth::partager_du_coffre(f, &mot_de_passe.to_string()))),
            None => (mot_de_passe.to_string(), None),
        };
        {
            let mut noyau = self.as_mut().rust_mut();
            if nouveau {
                noyau.nouveaux.insert(id);
            }
            noyau.identites.insert(id, Identifiants { hote, hote_envoi, utilisateur: adresse, mot_de_passe, oauth });
            noyau.authentifies.remove(&id);
        }
        self.as_mut().lancer(id, Vec::new())
    }

    pub fn microsoft_disponible(&self) -> bool {
        crate::microsoft::disponible()
    }

    pub fn consentement_microsoft(&self) -> QString {
        QString::from(&crate::microsoft::url_consentement(&crate::microsoft::identifiant_client()))
    }

    pub fn connecter_microsoft(mut self: Pin<&mut Self>, indice: &QString) -> QString {
        use crate::microsoft as ms;
        let client = ms::identifiant_client();
        if client.is_empty() {
            self.as_mut().set_erreur(QString::from(
                "connexion Microsoft indisponible : MMail n'a pas d'identifiant d'application Microsoft",
            ));
            return QString::default();
        }
        let indice = indice.to_string();
        // Sous Android, MMail est gelé en arrière-plan pendant que le navigateur
        // montre la connexion : l'écoute locale ne répond pas (retour du mainteneur
        // du 18/10). La connexion se fait dans une page intégrée à MMail, qui
        // intercepte le retour et le remet à terminer_microsoft.
        let (pkce, etat) = match crate::oauth::pkce_et_etat() {
            Ok(v) => v,
            Err(x) => {
                self.as_mut().set_erreur(QString::from(&x.to_string()));
                return QString::default();
            }
        };
        if cfg!(target_os = "android") {
            let url = ms::url_autorisation(&client, ms::REDIRECTION_ANDROID, &pkce.defi, &etat, &indice);
            self.as_mut().rust_mut().attente_microsoft = Some((client, etat, pkce.verificateur, indice));
            self.as_mut().set_erreur(QString::from(""));
            return QString::from(&url);
        }
        let ecoute = match ms::ecouter() {
            Ok(e) => e,
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("écoute locale : {e}")));
                return QString::default();
            }
        };
        let url = ms::url_autorisation(&client, &ecoute.redirection, &pkce.defi, &etat, &indice);
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-microsoft".into()).spawn(move || {
            let issue = ms::attendre_code(&ecoute, &etat, ms::DELAI_CONNEXION)
                .and_then(|code| ms::echanger_code(&client, &code, &pkce.verificateur, &ecoute.redirection, &indice))
                .and_then(|r| connexion_aboutie(r, "Microsoft", &client));
            let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.accueillir_microsoft(issue));
        });
        if let Err(e) = lance {
            self.as_mut().set_erreur(QString::from(&format!("connexion Microsoft : {e}")));
            return QString::default();
        }
        self.as_mut().set_erreur(QString::from(""));
        QString::from(&url)
    }

    pub fn autoriser_couleurs_outlook(mut self: Pin<&mut Self>, compte: i32) -> QString {
        use crate::microsoft as ms;
        let compte = compte as i64;
        let refus = |mut boite: Pin<&mut Self>, message: &str| {
            boite.as_mut().set_erreur(QString::from(message));
            QString::default()
        };
        let Some(id) = self.identites.get(&compte).cloned() else {
            return refus(self, "ce compte n'est pas connecté");
        };
        let Some(jetons) =
            id.oauth.clone().filter(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
        else {
            return refus(self, "les couleurs d'Outlook ne valent que pour un compte Microsoft 365");
        };
        // L'autorisation vaut pour la personne, pas pour le poste : donnée
        // depuis un ordinateur, elle sert aussi à MMail sous Android.
        if cfg!(target_os = "android") {
            return refus(
                self,
                "autorisez depuis MMail sur un ordinateur : les couleurs viendront ensuite ici d'elles-mêmes",
            );
        }
        let client = ms::client_du_compte(&jetons.lock().map(|j| j.client.clone()).unwrap_or_default());
        let adresse = id.utilisateur.clone();
        let (pkce, etat) = match crate::oauth::pkce_et_etat() {
            Ok(v) => v,
            Err(x) => return refus(self, &x.to_string()),
        };
        let ecoute = match ms::ecouter() {
            Ok(e) => e,
            Err(e) => return refus(self, &format!("écoute locale : {e}")),
        };
        let url = ms::url_autorisation_reglages(&client, &ecoute.redirection, &pkce.defi, &etat, &adresse);
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-microsoft".into()).spawn(move || {
            let issue = ms::attendre_code(&ecoute, &etat, ms::DELAI_CONNEXION)
                .and_then(|code| {
                    ms::echanger_code_reglages(&client, &code, &pkce.verificateur, &ecoute.redirection, &adresse)
                })
                .map(|r| crate::oauth::retenir(&jetons, ms::PORTEE_REGLAGES, &r.acces, r.duree))
                .map_err(|x| x.to_string());
            let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.accueillir_couleurs(compte, issue));
        });
        if let Err(e) = lance {
            return refus(self, &format!("autorisation Microsoft : {e}"));
        }
        self.as_mut().set_erreur(QString::from(""));
        QString::from(&url)
    }

    /// Issue de l'autorisation de lire les réglages de la boîte, sur le fil
    /// Qt : le fil du compte reprend les couleurs.
    fn accueillir_couleurs(mut self: Pin<&mut Self>, compte: i64, issue: Result<(), String>) {
        match issue {
            Ok(()) => {
                self.as_mut().envoyer(compte, Commande::CouleursOutlook);
                self.as_mut().envoyer(compte, Commande::Regles);
                self.as_mut().couleurs_outlook(compte as i32, &QString::default());
            }
            Err(message) => self.as_mut().couleurs_outlook(compte as i32, &QString::from(&message)),
        }
    }

    pub fn autoriser_agendas_microsoft(self: Pin<&mut Self>, compte: i32) -> QString {
        self.autoriser_graph(compte as i64, AutorisationGraph::Agendas)
    }

    pub fn autoriser_contacts_microsoft(self: Pin<&mut Self>, compte: i32) -> QString {
        self.autoriser_graph(compte as i64, AutorisationGraph::Contacts)
    }

    pub fn autoriser_absence(self: Pin<&mut Self>, compte: i32) -> QString {
        self.autoriser_graph(compte as i64, AutorisationGraph::Absence)
    }

    pub fn lire_absence(self: Pin<&mut Self>, compte: i32) -> bool {
        self.envoyer(compte as i64, Commande::Absence(None))
    }

    pub fn poser_absence(mut self: Pin<&mut Self>, compte: i32, json: &QString) -> bool {
        match serde_json::from_str(&json.to_string()) {
            Ok(reglage) => self.envoyer(compte as i64, Commande::Absence(Some(reglage))),
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("réponse automatique illisible : {e}")));
                false
            }
        }
    }

    pub fn autoriser_agendas_collegues(self: Pin<&mut Self>, compte: i32) -> QString {
        self.autoriser_graph(compte as i64, AutorisationGraph::AgendasCollegues)
    }

    /// Demande à part une autorisation de Microsoft 365 (agendas, contacts)
    /// pour un compte déjà connecté : l'adresse de la page de Microsoft, à
    /// ouvrir dans le navigateur ; l'issue revient par le signal du volet.
    fn autoriser_graph(mut self: Pin<&mut Self>, compte: i64, quoi: AutorisationGraph) -> QString {
        use crate::microsoft as ms;
        let refus = |mut boite: Pin<&mut Self>, message: &str| {
            boite.as_mut().set_erreur(QString::from(message));
            QString::default()
        };
        let Some(id) = self.identites.get(&compte).cloned() else {
            return refus(self, "ce compte n'est pas connecté");
        };
        let Some(jetons) =
            id.oauth.clone().filter(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
        else {
            return refus(self, "cette autorisation ne vaut que pour un compte Microsoft 365");
        };
        // Comme pour les couleurs d'Outlook : l'autorisation vaut pour la
        // personne, donnée depuis un ordinateur elle sert aussi sous Android.
        if cfg!(target_os = "android") {
            return refus(
                self,
                &format!("autorisez depuis MMail sur un ordinateur : {} viendront ensuite ici d'eux-mêmes", quoi.nom()),
            );
        }
        let client = ms::client_du_compte(&jetons.lock().map(|j| j.client.clone()).unwrap_or_default());
        let adresse = id.utilisateur.clone();
        let (pkce, etat) = match crate::oauth::pkce_et_etat() {
            Ok(v) => v,
            Err(x) => return refus(self, &x.to_string()),
        };
        let ecoute = match ms::ecouter() {
            Ok(e) => e,
            Err(e) => return refus(self, &format!("écoute locale : {e}")),
        };
        let url = match quoi {
            AutorisationGraph::Agendas => {
                ms::url_autorisation_agenda(&client, &ecoute.redirection, &pkce.defi, &etat, &adresse)
            }
            AutorisationGraph::Contacts => {
                ms::url_autorisation_contacts(&client, &ecoute.redirection, &pkce.defi, &etat, &adresse)
            }
            AutorisationGraph::AgendasCollegues => {
                ms::url_autorisation_agendas_collegues(&client, &ecoute.redirection, &pkce.defi, &etat, &adresse)
            }
            AutorisationGraph::Absence => {
                ms::url_autorisation_reglages(&client, &ecoute.redirection, &pkce.defi, &etat, &adresse)
            }
        };
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-microsoft".into()).spawn(move || {
            let issue = ms::attendre_code(&ecoute, &etat, ms::DELAI_CONNEXION)
                .and_then(|code| match quoi {
                    AutorisationGraph::Agendas => {
                        ms::echanger_code_agenda(&client, &code, &pkce.verificateur, &ecoute.redirection, &adresse)
                    }
                    AutorisationGraph::Contacts => {
                        ms::echanger_code_contacts(&client, &code, &pkce.verificateur, &ecoute.redirection, &adresse)
                    }
                    AutorisationGraph::AgendasCollegues => ms::echanger_code_agendas_collegues(
                        &client, &code, &pkce.verificateur, &ecoute.redirection, &adresse,
                    ),
                    AutorisationGraph::Absence => {
                        ms::echanger_code_reglages(&client, &code, &pkce.verificateur, &ecoute.redirection, &adresse)
                    }
                })
                .map(|r| crate::oauth::retenir(&jetons, quoi.portee(), &r.acces, r.duree))
                .map_err(|x| x.to_string());
            let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.accueillir_graph(compte, quoi, issue));
        });
        if let Err(e) = lance {
            return refus(self, &format!("autorisation Microsoft : {e}"));
        }
        self.as_mut().set_erreur(QString::from(""));
        QString::from(&url)
    }

    /// Issue d'une autorisation à part, sur le fil Qt : ce qu'elle ouvre est
    /// lu aussitôt — ou dès la fin de la synchronisation en cours.
    fn accueillir_graph(mut self: Pin<&mut Self>, compte: i64, quoi: AutorisationGraph, issue: Result<(), String>) {
        // La réponse automatique n'a rien à voir avec les agendas : elle est
        // relue par le fil du compte, et l'issue de cette lecture suffit.
        if quoi == AutorisationGraph::Absence {
            match issue {
                Ok(()) => {
                    self.as_mut().lire_absence(compte as i32);
                }
                Err(message) => self.as_mut().absence_recue(
                    compte as i32,
                    &QString::default(),
                    &QString::from(&message),
                    true,
                    false,
                ),
            }
            return;
        }
        let message = issue.as_ref().err().cloned().unwrap_or_default();
        if issue.is_ok() {
            match quoi {
                AutorisationGraph::Agendas => self.as_mut().rust_mut().agendas_microsoft.insert(compte, true),
                AutorisationGraph::Contacts => self.as_mut().rust_mut().contacts_microsoft.insert(compte, true),
                AutorisationGraph::AgendasCollegues => self.as_mut().rust_mut().agendas_collegues.insert(compte, true),
                AutorisationGraph::Absence => None,
            };
        }
        match quoi {
            AutorisationGraph::Agendas => {
                self.as_mut().agendas_microsoft_autorises(compte as i32, &QString::from(&message))
            }
            AutorisationGraph::Contacts => {
                self.as_mut().contacts_microsoft_autorises(compte as i32, &QString::from(&message))
            }
            AutorisationGraph::AgendasCollegues => {
                self.as_mut().agendas_collegues_autorises(compte as i32, &QString::from(&message))
            }
            AutorisationGraph::Absence => {}
        }
        if issue.is_ok() {
            if self.agenda_occupe {
                self.as_mut().rust_mut().agendas_a_relire = true;
            } else {
                self.as_mut().synchroniser_agendas(true);
            }
        }
    }

    pub fn terminer_microsoft(mut self: Pin<&mut Self>, url: &QString) -> bool {
        let url = url.to_string();
        let Some((client, etat, verificateur, adresse)) = self.attente_microsoft.clone() else {
            return false;
        };
        let code = match crate::oauth::lire_retour(&url, &etat) {
            None => return false,
            Some(Ok(code)) => code,
            Some(Err(e)) => {
                self.as_mut().rust_mut().attente_microsoft = None;
                self.as_mut().accueillir_microsoft(Err(e));
                return true;
            }
        };
        self.as_mut().rust_mut().attente_microsoft = None;
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-microsoft".into()).spawn(move || {
            let issue = crate::microsoft::echanger_code(
                &client,
                &code,
                &verificateur,
                crate::microsoft::REDIRECTION_ANDROID,
                &adresse,
            )
            .and_then(|r| connexion_aboutie(r, "Microsoft", &client));
            let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.accueillir_microsoft(issue));
        });
        lance.is_ok()
    }

    pub fn terminer_android(mut self: Pin<&mut Self>, issue: &QString) -> bool {
        use crate::oauth::Fournisseur;
        let Some((service, issue)) = crate::android::lire_connexion(&issue.to_string()) else {
            return false;
        };
        // Le compte garde, à la place du jeton de rafraîchissement que le
        // système ne rend pas, le repère qui lui fera demander ses jetons.
        let issue = issue.map(|c| ConnexionOAuth {
            adresse: c.adresse,
            client: match service {
                Fournisseur::Microsoft => crate::microsoft::identifiant_client(),
                Fournisseur::Google => String::new(),
            },
            rafraichissement: crate::android::repere(&c.compte),
            acces: c.acces,
            duree: c.duree,
        });
        match service {
            Fournisseur::Microsoft => self.as_mut().accueillir_microsoft(issue),
            Fournisseur::Google => self.as_mut().accueillir_google(issue),
        }
        true
    }

    /// Issue de la connexion Microsoft, sur le fil Qt : le compte est
    /// enregistré — ou converti, s'il existait avec un mot de passe — puis
    /// connecté.
    fn accueillir_microsoft(mut self: Pin<&mut Self>, issue: Result<ConnexionOAuth, crate::microsoft::ErreurOAuth>) {
        let c = match issue {
            Ok(c) => c,
            Err(e) => {
                self.as_mut().microsoft_refuse(&QString::from(&e.to_string()), e.consentement());
                return;
            }
        };
        match self.as_mut().enregistrer_oauth(crate::oauth::Fournisseur::Microsoft, &c) {
            Ok(()) => self.as_mut().microsoft_connecte(
                &QString::from(&c.adresse),
                &QString::from(crate::microsoft::HOTE_IMAP),
                &QString::from(&crate::microsoft::pour_le_coffre(&c.client, &c.rafraichissement)),
            ),
            Err(message) => self.as_mut().microsoft_refuse(&QString::from(&message), false),
        }
    }

    pub fn google_disponible(&self) -> bool {
        crate::google::disponible()
    }

    pub fn dossier_existe(&self, url: &QString) -> bool {
        let url = url.to_string();
        let chemin = match crate::rendu::chemin_de_url(&url) {
            Some(chemin) => chemin,
            None => {
                // « file://serveur/partage/… » : un partage réseau, sous Windows
                // « \\serveur\partage\… ».
                let partage = url
                    .get(..7)
                    .filter(|p| p.eq_ignore_ascii_case("file://"))
                    .and_then(|_| crate::rendu::decoder_pourcent(&url[7..]))
                    .filter(|reste| !reste.is_empty() && !reste.starts_with('/'));
                match partage {
                    Some(reste) if cfg!(windows) => PathBuf::from(format!(r"\\{}", reste.replace('/', r"\"))),
                    _ => return false,
                }
            }
        };
        dossier_present(chemin)
    }

    pub fn google_ajout_ouvert(&self) -> bool {
        crate::google::ajout_ouvert()
    }

    pub fn connecter_google(mut self: Pin<&mut Self>, indice: &QString) -> QString {
        use crate::google as g;
        let (client, secret) = (g::identifiant_client(), g::secret_client());
        if client.is_empty() || secret.is_empty() {
            self.as_mut().set_erreur(QString::from("connexion Google indisponible : MMail n'a pas de client Google"));
            return QString::default();
        }
        let ecoute = match g::ecouter() {
            Ok(e) => e,
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("écoute locale : {e}")));
                return QString::default();
            }
        };
        let (pkce, etat) = match crate::oauth::pkce_et_etat() {
            Ok(v) => v,
            Err(x) => {
                self.as_mut().set_erreur(QString::from(&x.texte("Google")));
                return QString::default();
            }
        };
        let url = g::url_autorisation(&client, &ecoute.redirection, &pkce.defi, &etat, &indice.to_string());
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-google".into()).spawn(move || {
            let issue = g::attendre_code(&ecoute, &etat, crate::oauth::DELAI_CONNEXION)
                .and_then(|code| g::echanger_code(&client, &secret, &code, &pkce.verificateur, &ecoute.redirection))
                .and_then(g::verifier_portee)
                .and_then(|r| connexion_aboutie(r, "Google", ""));
            let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.accueillir_google(issue));
        });
        if let Err(e) = lance {
            self.as_mut().set_erreur(QString::from(&format!("connexion Google : {e}")));
            return QString::default();
        }
        self.as_mut().set_erreur(QString::from(""));
        QString::from(&url)
    }

    /// Issue de la connexion Google, sur le fil Qt : comme pour Microsoft.
    fn accueillir_google(mut self: Pin<&mut Self>, issue: Result<ConnexionOAuth, crate::oauth::ErreurOAuth>) {
        let c = match issue {
            Ok(c) => c,
            Err(e) => {
                self.as_mut().google_refuse(&QString::from(&crate::google::message_refus(&e)));
                return;
            }
        };
        match self.as_mut().enregistrer_oauth(crate::oauth::Fournisseur::Google, &c) {
            Ok(()) => self.as_mut().google_connecte(
                &QString::from(&c.adresse),
                &QString::from(crate::google::HOTE_IMAP),
                &QString::from(&c.rafraichissement),
            ),
            Err(message) => self.as_mut().google_refuse(&QString::from(&message)),
        }
    }

    /// Enregistre le compte d'une connexion OAuth2 aboutie — ou le convertit,
    /// s'il existait avec un mot de passe —, garde ses jetons et le connecte.
    fn enregistrer_oauth(
        mut self: Pin<&mut Self>,
        service: crate::oauth::Fournisseur,
        c: &ConnexionOAuth,
    ) -> Result<(), String> {
        let hote = service.hote_imap();
        let (id, nouveau) = match self.magasin.as_ref() {
            None => return Err("le profil n'est pas ouvert".to_string()),
            Some(magasin) => {
                let nouveau = matches!(magasin.compte_connu(&c.adresse), Ok(None));
                magasin
                    .compte(&c.adresse, hote, PORT_IMAPS, &c.adresse)
                    .and_then(|id| magasin.poser_auth(&c.adresse, service.auth()).map(|_| id))
                    .map(|id| (id, nouveau))
                    .map_err(|e| format!("index local : {e}"))?
            }
        };
        let jetons = crate::oauth::partager_pour(service, &c.client, &c.rafraichissement);
        crate::oauth::retenir(&jetons, service.portee_imap(), &c.acces, c.duree);
        {
            let mut noyau = self.as_mut().rust_mut();
            if nouveau {
                noyau.nouveaux.insert(id);
            }
            noyau.identites.insert(
                id,
                Identifiants {
                    hote: hote.into(),
                    hote_envoi: String::new(),
                    utilisateur: c.adresse.clone(),
                    mot_de_passe: String::new(),
                    oauth: Some(jetons),
                },
            );
            noyau.authentifies.remove(&id);
        }
        self.as_mut().lancer(id, Vec::new());
        Ok(())
    }

    /// Jetons de rafraîchissement que Microsoft a renouvelés pendant le
    /// travail des fils : l'interface les confie au coffre.
    fn conserver_jetons(mut self: Pin<&mut Self>) {
        let renouveles: Vec<(String, String, String)> = self
            .identites
            .values()
            .filter_map(|i| {
                let jeton = crate::oauth::a_conserver(i.oauth.as_ref()?)?;
                Some((i.utilisateur.clone(), i.hote.clone(), jeton))
            })
            .collect();
        for (adresse, hote, jeton) in renouveles {
            self.as_mut().jeton_renouvele(&QString::from(&adresse), &QString::from(&hote), &QString::from(&jeton));
        }
    }

    pub fn poser_visio(mut self: Pin<&mut Self>, adresse: &QString, service: &QString) -> bool {
        let adresse = adresse.to_string().trim().to_string();
        let Some(service) = crate::visio::normaliser_service(&service.to_string()) else {
            self.as_mut().set_erreur(QString::from(&format!(
                "service de visio refusé : {service} (une adresse https://, sans paramètres)"
            )));
            return false;
        };
        let pose = match self.magasin.as_ref() {
            Some(magasin) => magasin.poser_visio(&adresse, &service),
            None => {
                self.as_mut().set_erreur(QString::from("le profil n'est pas ouvert"));
                return false;
            }
        };
        match pose {
            Ok(true) => true,
            Ok(false) => {
                self.as_mut().set_erreur(QString::from(&format!("compte inconnu : {adresse}")));
                false
            }
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("index local : {e}")));
                false
            }
        }
    }

    /// Adresse de la boîte et service de visio de l'agenda `agenda` (cf.
    /// `visio::service_de_l_agenda`), si son compte en a un.
    fn visio_de_l_agenda(&self, agenda: i32) -> Option<(String, String)> {
        let magasin = self.magasin.as_ref()?;
        let a = magasin.agendas().ok()?.into_iter().find(|a| a.id == agenda as i64)?;
        let c = magasin.compte_par_id(a.compte).ok()??;
        let service = crate::visio::service_de_l_agenda(
            crate::visio::service_du_compte(&c.visio, &c.hote, self.serveurs_mmedia.get(&c.id) == Some(&true)),
            crate::microsoft::agenda::est_graph(&a.adresse),
        );
        (!service.is_empty()).then(|| (c.adresse.clone(), service.to_string()))
    }

    pub fn visio_d_office(&self, compte: i32, hote: &QString) -> QString {
        let reconnu = self.serveurs_mmedia.get(&(compte as i64)) == Some(&true);
        QString::from(crate::visio::service_du_compte("", &hote.to_string(), reconnu))
    }

    pub fn visio_evenement(&self, agenda: i32, lieu: &QString, description: &QString) -> QString {
        let Some((adresse, service)) = self.visio_de_l_agenda(agenda) else {
            return QString::default();
        };
        match crate::visio::poser(&lieu.to_string(), &description.to_string(), &service, &adresse) {
            Some((lieu, description)) => {
                QString::from(&serde_json::json!({ "lieu": lieu, "description": description }).to_string())
            }
            None => QString::default(),
        }
    }

    pub fn lien_visio(&self, agenda: i32, lieu: &QString, organisateur: bool) -> QString {
        let Some((_, service)) = self.visio_de_l_agenda(agenda) else {
            return QString::default();
        };
        match crate::visio::reunion_dans(&lieu.to_string(), &service) {
            Some(nom) if organisateur => QString::from(&crate::visio::lien_organisateur(&service, &nom)),
            Some(nom) => QString::from(&crate::visio::lien(&service, &nom)),
            None => QString::default(),
        }
    }

    pub fn ouvrir_visio(mut self: Pin<&mut Self>, agenda: i32, lieu: &QString, organisateur: bool) {
        let reunion = self
            .visio_de_l_agenda(agenda)
            .and_then(|(_, service)| crate::visio::reunion_dans(&lieu.to_string(), &service).map(|nom| (service, nom)));
        let Some((service, nom)) = reunion else {
            self.as_mut()
                .visio_prete(&QString::default(), &QString::from("pas de lien de réunion du service de visio"));
            return;
        };
        let invite = crate::visio::lien(&service, &nom);
        let page_hote = crate::visio::lien_organisateur(&service, &nom);
        if !organisateur {
            self.as_mut().visio_prete(&QString::from(&invite), &QString::default());
            return;
        }
        let compte = self
            .magasin
            .as_ref()
            .and_then(|m| m.agendas().ok())
            .and_then(|liste| liste.into_iter().find(|a| a.id == agenda as i64))
            .map(|a| a.compte);
        // Compte à jetons, ou boîte non connectée : la page de connexion du
        // service, comme avant.
        let Some(id) = compte
            .and_then(|c| self.identites.get(&c).cloned())
            .filter(|i| i.oauth.is_none() && !i.mot_de_passe.is_empty())
        else {
            self.as_mut().visio_prete(&QString::from(&page_hote), &QString::default());
            return;
        };
        let fil = self.qt_thread();
        let (invite_fil, page_fil) = (invite.clone(), page_hote.clone());
        let lance = thread::Builder::new().name("mmail-visio-organisateur".into()).spawn(move || {
            let issue = crate::visio::demander_lien_organisateur(&service, &nom, &id.utilisateur, &id.mot_de_passe);
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| match issue {
                Ok(lien) => boite.as_mut().visio_prete(&QString::from(&lien), &QString::default()),
                // Une réunion d'un autre domaine ne s'ouvre qu'en invité ;
                // pour tout autre refus, la page de connexion du service
                // garde l'accès d'hôte.
                Err((403, motif)) => boite.as_mut().visio_prete(&QString::from(&invite_fil), &QString::from(&motif)),
                Err((_, motif)) => boite.as_mut().visio_prete(&QString::from(&page_fil), &QString::from(&motif)),
            });
        });
        if lance.is_err() {
            self.as_mut()
                .visio_prete(&QString::from(&page_hote), &QString::from("demande au service de visio impossible"));
        }
    }

    pub fn ouvrir_fenetre_visio(&self, lien: &QString) -> bool {
        let lien = lien.to_string();
        lien.starts_with("https://") && crate::visio::ouvrir_en_fenetre(&lien)
    }

    pub fn poser_serveur_envoi(mut self: Pin<&mut Self>, adresse: &QString, hote: &QString) -> bool {
        let (adresse, hote) = (adresse.to_string().trim().to_string(), hote.to_string().trim().to_ascii_lowercase());
        let valide = hote.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        if !valide {
            self.as_mut().set_erreur(QString::from(&format!("serveur d'envoi invalide : {hote}")));
            return false;
        }
        let pose = match self.magasin.as_ref() {
            Some(magasin) => magasin.poser_serveur_envoi(&adresse, &hote),
            None => {
                self.as_mut().set_erreur(QString::from("le profil n'est pas ouvert"));
                return false;
            }
        };
        match pose {
            Ok(true) => {
                let mut noyau = self.as_mut().rust_mut();
                for id in noyau.identites.values_mut().filter(|i| i.utilisateur == adresse) {
                    id.hote_envoi = hote.clone();
                }
                true
            }
            Ok(false) => {
                self.as_mut().set_erreur(QString::from(&format!("compte inconnu : {adresse}")));
                false
            }
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("index local : {e}")));
                false
            }
        }
    }

    pub fn deconnecter(mut self: Pin<&mut Self>, compte: i32) {
        let compte = compte as i64;
        self.as_mut().fermer_session(compte);
        self.as_mut().rust_mut().etats.insert(compte, Etat::HorsLigne);
        self.as_mut().rafraichir_occupe();
        self.as_mut().reviser();
    }

    pub fn retirer_compte(mut self: Pin<&mut Self>, compte: i32) {
        let id = compte as i64;
        // Compte Google connecté : son jeton est révoqué chez Google, qui ne
        // garde pas un accès que plus rien n'utilise. (Microsoft n'offre pas
        // de révocation d'un jeton à une application publique.)
        let a_revoquer = self
            .identites
            .get(&id)
            .and_then(|i| i.oauth.clone())
            .filter(|p| crate::oauth::fournisseur(p) == crate::oauth::Fournisseur::Google)
            .map(|p| crate::oauth::verrouiller(&p).rafraichissement.clone())
            // Connecté par Android : Google garde le jeton, pas MMail.
            .filter(|j| !j.is_empty() && !j.starts_with(crate::android::DELEGUE));
        if let Some(jeton) = a_revoquer {
            let _ = thread::Builder::new().name("mmail-revocation".into()).spawn(move || {
                if let Err(e) = crate::google::revoquer(&jeton) {
                    eprintln!("MMail : révocation du jeton Google : {}", e.texte("Google"));
                }
            });
        }
        self.as_mut().fermer_session(id);
        {
            let mut noyau = self.as_mut().rust_mut();
            noyau.identites.remove(&id);
            noyau.etats.remove(&id);
            noyau.nouveaux.remove(&id);
            noyau.authentifies.remove(&id);
        }
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.retirer_compte(id);
        }
        if self.courant.as_ref().map(|c| c.0) == Some(id) {
            self.as_mut().poser_courant(None);
        }
        self.as_mut().rafraichir_occupe();
        self.as_mut().reviser();
    }

    pub fn arborescence(&self, masques: bool) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let comptes = magasin.comptes().unwrap_or_default();
        let adresses: HashMap<i64, String> = comptes.iter().map(|c| (c.id, c.adresse.clone())).collect();
        let partagees_de: HashMap<i64, Vec<String>> = comptes.iter().map(|c| (c.id, c.partagees.clone())).collect();
        let mut lignes: Vec<String> = Vec::new();

        // La rubrique Favoris est toujours là, même vide : c'est une cible de
        // dépôt pour les dossiers qu'on y glisse (décision 3).
        let favoris = magasin.favoris().unwrap_or_default();
        lignes.push(r#"{"genre":"rubrique","nom":"Favoris"}"#.to_string());
        if favoris.is_empty() {
            lignes.push(r#"{"genre":"favori-vide"}"#.to_string());
        }
        for d in &favoris {
            let adresse = adresses.get(&d.compte_id).cloned().unwrap_or_default();
            let partagees = partagees_de.get(&d.compte_id).map(Vec::as_slice).unwrap_or_default();
            lignes.push(json_dossier("favori", d, &adresse, 0, false, 0, partagees));
        }
        for c in &comptes {
            let motif = if self.etat(c.id).code() == "erreur" {
                self.motifs.get(&c.id).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            let partagees: Vec<String> = c.partagees.iter().map(|a| texte_json(a)).collect();
            let tous = magasin.dossiers(c.id).unwrap_or_default();
            let visibles = if masques { tous } else { sans_masques(tous) };
            // Non-lus du compte entier (0.6.21) : l'interface les montre sur
            // la ligne du compte replié.
            let total = non_lus_cumules(visibles.iter());
            lignes.push(format!(
                r#"{{"genre":"compte","compte":{},"adresse":{},"hote":{},"etat":{},"replie":{},"motif":{},"nonLusSous":{},"partagees":[{}]}}"#,
                c.id,
                texte_json(&c.adresse),
                texte_json(&c.hote),
                texte_json(self.etat(c.id).code()),
                c.replie,
                texte_json(&motif),
                total,
                partagees.join(",")
            ));
            if c.replie {
                continue;
            }
            for (d, enfants) in arbre_visible(&visibles) {
                // Non-lus des sous-dossiers (0.6.21), montrés sur un dossier
                // parent replié, à côté des siens.
                let sous = if enfants { non_lus_cumules(visibles.iter().filter(|e| est_sous(d, e))) } else { 0 };
                lignes.push(json_dossier("dossier", d, &c.adresse, d.profondeur, enfants, sous, &c.partagees));
            }
        }
        QString::from(&format!("[{}]", lignes.join(",")))
    }

    pub fn dossiers_cibles(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let mut lignes = Vec::new();
        for c in magasin.comptes().unwrap_or_default() {
            if self.etat(c.id) != Etat::Pret {
                continue;
            }
            for d in magasin.dossiers(c.id).unwrap_or_default() {
                if !d.selectionnable {
                    continue;
                }
                lignes.push(json_dossier("cible", &d, &c.adresse, d.profondeur, false, 0, &c.partagees));
            }
        }
        QString::from(&format!("[{}]", lignes.join(",")))
    }

    pub fn placer_compte(mut self: Pin<&mut Self>, compte: i32, avant: i32) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.placer_compte(compte as i64, (avant > 0).then_some(avant as i64));
        }
        self.as_mut().reviser();
    }

    pub fn decaler_compte(mut self: Pin<&mut Self>, compte: i32, sens: i32) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.decaler_compte(compte as i64, sens);
        }
        self.as_mut().reviser();
    }

    pub fn replier_compte(mut self: Pin<&mut Self>, compte: i32, replie: bool) {
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.replier_compte(compte as i64, replie);
        }
        self.as_mut().reviser();
    }

    pub fn proprietes_dossier(&self, compte: i32, chemin: &QString) -> QString {
        let statistiques = self.magasin.as_ref().and_then(|magasin| {
            let id = magasin.dossier_id(compte as i64, &chemin.to_string()).ok()?;
            magasin.statistiques_dossier(id).ok()
        });
        QString::from(&match statistiques {
            Some((messages, non_lus, taille)) => {
                format!(r#"{{"messages":{messages},"nonLus":{non_lus},"taille":{taille}}}"#)
            }
            None => "{}".to_string(),
        })
    }

    pub fn replier_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, replie: bool) {
        if let Some(magasin) = self.magasin.as_ref() {
            if let Ok(id) = magasin.dossier_id(compte as i64, &chemin.to_string()) {
                let _ = magasin.replier_dossier(id, replie);
            }
        }
        self.as_mut().reviser();
    }

    pub fn masquer_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, masque: bool) {
        if let Some(magasin) = self.magasin.as_ref() {
            if let Ok(id) = magasin.dossier_id(compte as i64, &chemin.to_string()) {
                let _ = magasin.masquer(id, masque);
            }
        }
        self.as_mut().reviser();
    }

    pub fn placer_favori(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        compte_avant: i32,
        chemin_avant: &QString,
    ) {
        if let Some(magasin) = self.magasin.as_ref() {
            if let Ok(id) = magasin.dossier_id(compte as i64, &chemin.to_string()) {
                let avant = if chemin_avant.is_empty() {
                    None
                } else {
                    magasin.dossier_id(compte_avant as i64, &chemin_avant.to_string()).ok()
                };
                let _ = magasin.placer_favori(id, avant);
            }
        }
        self.as_mut().reviser();
    }

    pub fn epingler_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, favori: bool) {
        if let Some(magasin) = self.magasin.as_ref() {
            if let Ok(id) = magasin.dossier_id(compte as i64, &chemin.to_string()) {
                let _ = magasin.epingler(id, favori);
            }
        }
        self.as_mut().reviser();
    }

    pub fn ouvrir_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString) -> bool {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        let Some(id) = self.magasin.as_ref().and_then(|m| m.dossier_id(compte, &chemin).ok()) else {
            self.as_mut().set_erreur(QString::from(&format!("dossier inconnu : {chemin}")));
            return false;
        };
        self.as_mut().poser_courant(Some((compte, chemin.clone(), id)));
        // Hors connexion, la liste de l'index s'affiche quand même, et les
        // messages gardés sur le poste s'ouvrent.
        if !self.as_mut().envoyer(compte, Commande::OuvrirDossier(chemin)) {
            self.as_mut().set_erreur(QString::from("compte hors ligne : messages gardés sur le poste seulement"));
        }
        true
    }

    pub fn messages(&self) -> QString {
        let (Some(magasin), Some((_, _, id))) = (self.magasin.as_ref(), self.courant.as_ref()) else {
            return QString::from("[]");
        };
        match magasin.messages(*id) {
            Ok(messages) => QString::from(&json_messages(&messages)),
            Err(_) => QString::from("[]"),
        }
    }

    pub fn changements_liste(mut self: Pin<&mut Self>, complet: bool) -> QString {
        let (Some(magasin), Some((_, _, id))) = (self.magasin.as_ref(), self.courant.as_ref()) else {
            return QString::from(r#"{"complet":[],"suite":false}"#);
        };
        let id = *id;
        // Lue avant les messages : une écriture qui tombe entre les deux
        // laisse une version plus ancienne que la liste, et le rafraîchissement
        // suivant relit — jamais l'inverse.
        let version = magasin.version_dossier(id).unwrap_or(-1);
        if let Some(liste) = self.liste.as_ref().filter(|l| l.dossier == id && !complet) {
            if version >= 0 && liste.version == version {
                return QString::from(AUCUN_CHANGEMENT);
            }
            let fin = liste.fin;
            let apres = magasin.messages_jusqua(id, fin).unwrap_or_default();
            let empreintes = empreintes_de(&apres);
            if let Some(json) = changements(&liste.empreintes, &apres, &empreintes) {
                self.as_mut().rust_mut().liste = Some(ListeEnvoyee { dossier: id, empreintes, fin, version });
                return QString::from(&json);
            }
        }
        // La liste entière — sa première page, la suite par `suiteListe`.
        let page = magasin.messages_page(id, None, PREMIERE_PAGE).unwrap_or_default();
        let fin = (page.len() == PREMIERE_PAGE).then(|| page.last().map(|m| (m.horodatage, m.uid))).flatten();
        let json = format!(r#"{{"complet":{},"suite":{}}}"#, json_messages(&page), fin.is_some());
        self.as_mut().rust_mut().liste =
            Some(ListeEnvoyee { dossier: id, empreintes: empreintes_de(&page), fin, version });
        QString::from(&json)
    }

    pub fn suite_liste(mut self: Pin<&mut Self>, nombre: i32) -> QString {
        const FINI: &str = r#"{"lignes":[],"suite":false}"#;
        let (Some(magasin), Some((_, _, id))) = (self.magasin.as_ref(), self.courant.as_ref()) else {
            return QString::from(FINI);
        };
        let id = *id;
        let Some(fin) = self.liste.as_ref().filter(|l| l.dossier == id).and_then(|l| l.fin) else {
            return QString::from(FINI);
        };
        let nombre = nombre.max(1) as usize;
        let page = magasin.messages_page(id, Some(fin), nombre).unwrap_or_default();
        let fin = (page.len() == nombre).then(|| page.last().map(|m| (m.horodatage, m.uid))).flatten();
        let json = format!(r#"{{"lignes":{},"suite":{}}}"#, json_messages(&page), fin.is_some());
        if let Some(liste) = self.as_mut().rust_mut().liste.as_mut() {
            liste.empreintes.extend(empreintes_de(&page));
            liste.fin = fin;
        }
        QString::from(&json)
    }

    pub fn chercher(&self, texte: &QString, partout: bool) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let (texte, categories) = criteres_recherche(magasin, &texte.to_string());
        self.recherche_approchee.store(false, Ordering::SeqCst);
        // Rien d'exact : la même recherche, fautes de frappe tolérées (0.6.22).
        let chercher = |dossier| {
            let (trouves, approchee) =
                magasin.chercher_tolerant(dossier, &texte, &categories, RECHERCHE_MAX).unwrap_or_default();
            self.recherche_approchee.store(approchee, Ordering::SeqCst);
            trouves
        };
        if partout {
            return QString::from(&json_trouves(&chercher(None), &partagees_par_compte(magasin)));
        }
        let Some((_, _, id)) = self.courant.as_ref() else {
            return QString::from("[]");
        };
        let trouves = chercher(Some(*id));
        let messages: Vec<MessageLocal> = trouves.into_iter().map(|t| t.message).collect();
        QString::from(&json_messages(&messages))
    }

    pub fn chercher_selon(
        &self,
        texte: &QString,
        portee: i32,
        compte: i32,
        chemin: &QString,
        non_lus: bool,
    ) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let (texte, categories) = criteres_recherche(magasin, &texte.to_string());
        self.recherche_approchee.store(false, Ordering::SeqCst);
        let courant = self.courant.as_ref().map(|(_, _, id)| *id);
        // Éléments envoyés et brouillons : leurs destinataires à la place de
        // l'expéditeur.
        let envois = envois_de_l_index(magasin);
        let filtre = match (portee, courant) {
            (0, Some(id)) => crate::magasin::Filtre { dossier: Some(id), non_lus, envois, ..Default::default() },
            (1, _) if compte > 0 => {
                let compte = compte as i64;
                let parmi = dossiers_de_la_boite(magasin, compte, &chemin.to_string()).iter().map(|d| d.id).collect();
                crate::magasin::Filtre {
                    compte: Some(compte),
                    parmi: Some(parmi),
                    non_lus,
                    envois,
                    ..Default::default()
                }
            }
            (2, _) => crate::magasin::Filtre { non_lus, envois, ..Default::default() },
            _ => return QString::from("[]"),
        };
        let (trouves, approchee) =
            magasin.chercher_tolerant_selon(&filtre, &texte, &categories, RECHERCHE_MAX).unwrap_or_default();
        self.recherche_approchee.store(approchee, Ordering::SeqCst);
        if portee == 0 {
            let messages: Vec<MessageLocal> = trouves.into_iter().map(|t| t.message).collect();
            return QString::from(&json_messages(&messages));
        }
        QString::from(&json_trouves(&trouves, &partagees_par_compte(magasin)))
    }

    pub fn chercher_dans_le_compte_sur_le_serveur(
        self: Pin<&mut Self>,
        texte: &QString,
        compte: i32,
        chemin: &QString,
        objet_seul: bool,
        non_lus_seuls: bool,
    ) -> i32 {
        let boite = Some((compte as i64, chemin.to_string()));
        self.chercher_dans_les_comptes(texte, boite, champs_recherche(objet_seul, non_lus_seuls))
    }

    pub fn chercher_sur_le_serveur(
        mut self: Pin<&mut Self>,
        texte: &QString,
        objet_seul: bool,
        non_lus_seuls: bool,
    ) -> bool {
        // Une nouvelle recherche remplace la précédente, partout comprise.
        let numero = self.recherche.fetch_add(1, Ordering::SeqCst) + 1;
        let Some((compte, chemin, _)) = self.courant.clone() else {
            return false;
        };
        let texte = texte.to_string().trim().to_string();
        let champs = champs_recherche(objet_seul, non_lus_seuls);
        if (texte.is_empty() && champs != Champs::NonLus) || !self.sessions.contains_key(&compte) {
            return false;
        }
        self.as_mut().lancer_recherche(compte, texte, champs, vec![chemin], false, numero)
    }

    pub fn chercher_partout_sur_le_serveur(
        self: Pin<&mut Self>,
        texte: &QString,
        objet_seul: bool,
        non_lus_seuls: bool,
    ) -> i32 {
        self.chercher_dans_les_comptes(texte, None, champs_recherche(objet_seul, non_lus_seuls))
    }

    /// Recherche sur le serveur dans tous les dossiers d'une boîte — celle
    /// d'un dossier (compte, chemin) : cf. `dossiers_de_la_boite` —, ou de
    /// tous les comptes connectés (`boite` absente).
    fn chercher_dans_les_comptes(
        mut self: Pin<&mut Self>,
        texte: &QString,
        boite: Option<(i64, String)>,
        champs: Champs,
    ) -> i32 {
        // Nouvelle recherche ou arrêt : les fils de la précédente s'arrêtent.
        let numero = self.recherche.fetch_add(1, Ordering::SeqCst) + 1;
        let texte = texte.to_string().trim().to_string();
        if texte.is_empty() && champs != Champs::NonLus {
            return 0;
        }
        let mut comptes: Vec<i64> =
            self.sessions.keys().copied().filter(|c| boite.as_ref().is_none_or(|(s, _)| s == c)).collect();
        comptes.sort_unstable();
        let mut total = 0;
        for compte in comptes {
            // Tous les dossiers qui contiennent des messages, masqués compris :
            // la boîte de réception d'abord, puis l'ordre de l'arborescence.
            // « Cette boîte » : ceux de la boîte du dossier d'où l'on part.
            let dossiers = match (self.magasin.as_ref(), &boite) {
                (Some(m), Some((_, chemin))) => dossiers_de_la_boite(m, compte, chemin),
                (Some(m), None) => m.dossiers(compte).unwrap_or_default(),
                (None, _) => Vec::new(),
            };
            let chemins: Vec<String> = dossiers.into_iter().filter(|d| d.selectionnable).map(|d| d.chemin).collect();
            let nombre = chemins.len();
            if nombre > 0 && self.as_mut().lancer_recherche(compte, texte.clone(), champs, chemins, true, numero) {
                total += nombre;
            }
        }
        total as i32
    }

    /// Lance la recherche `numero` dans des dossiers d'un compte, dans son
    /// propre fil et par sa propre connexion (cf. `Recherche`). Faux si le
    /// compte n'a pas d'identifiants en mémoire, ou si le fil n'a pu partir.
    fn lancer_recherche(
        self: Pin<&mut Self>,
        compte: i64,
        texte: String,
        champs: Champs,
        chemins: Vec<String>,
        partout: bool,
        numero: u64,
    ) -> bool {
        let Some(identifiants) = self.identites.get(&compte).cloned() else {
            return false;
        };
        let recherche = Recherche {
            compte,
            texte,
            champs,
            chemins,
            partout,
            numero,
            courante: self.recherche.clone(),
            patience: PATIENCE_RECHERCHE,
            delai: delai_recherche(),
            graph: identifiants
                .oauth
                .as_ref()
                .filter(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
                .cloned(),
        };
        let profil = self.profil.clone();
        let fil = Destinataire::Qt(self.qt_thread());
        thread::Builder::new()
            .name(format!("mmail-recherche-{compte}"))
            .spawn(move || {
                let mut remettre = |issue: Issue| fil.remettre_recherche(compte, numero, issue);
                let mut graph = recherche.graph.clone().map(|jetons| GraphDuCompte { jetons });
                let graph = graph.as_mut().map(|g| g as &mut dyn RechercheGraph);
                match Magasin::ouvrir(&profil) {
                    Ok(magasin) => {
                        recherche.executer(&mut || ouvrir_imap(&identifiants), graph, &magasin, &mut remettre)
                    }
                    Err(e) => recherche.sans_index(&format!("index local : {e}"), &mut remettre),
                }
            })
            .is_ok()
    }

    pub fn trouves_par_uid(&self, compte: i32, chemin: &QString, uids: &QString) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        let Ok(id) = magasin.dossier_id(compte as i64, &chemin.to_string()) else {
            return QString::from("[]");
        };
        QString::from(&json_trouves(
            &magasin.trouves_par_uid(id, &lire_uids(uids)).unwrap_or_default(),
            &partagees_par_compte(magasin),
        ))
    }

    pub fn messages_par_uid(&self, uids: &QString) -> QString {
        let (Some(magasin), Some((_, _, id))) = (self.magasin.as_ref(), self.courant.as_ref()) else {
            return QString::from("[]");
        };
        QString::from(&json_messages(&magasin.messages_par_uid(*id, &lire_uids(uids)).unwrap_or_default()))
    }

    pub fn demander_corps(self: Pin<&mut Self>, uid: i32) -> bool {
        self.demander(uid, false, false)
    }

    pub fn afficher_images(self: Pin<&mut Self>, uid: i32) -> bool {
        self.demander(uid, false, true)
    }

    pub fn demander_source(self: Pin<&mut Self>, uid: i32) -> bool {
        self.demander(uid, true, false)
    }

    pub fn ouvrir_piece(self: Pin<&mut Self>, uid: i32, indice: i32) -> bool {
        self.demander_piece(uid, indice, None, false)
    }

    pub fn demander_dans(self: Pin<&mut Self>, compte: i32, chemin: &QString, uid: i32, brut: bool) -> bool {
        self.lire_dans(compte, chemin, uid, brut, false)
    }

    pub fn afficher_images_dans(self: Pin<&mut Self>, compte: i32, chemin: &QString, uid: i32) -> bool {
        self.lire_dans(compte, chemin, uid, false, true)
    }

    /// Corps d'un message pour sa fenêtre ; `distantes` : avec ses images
    /// distantes (0.6.24).
    fn lire_dans(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uid: i32,
        brut: bool,
        distantes: bool,
    ) -> bool {
        let (compte, chemin) = (compte as i64, chemin.to_string());
        let Some(dossier) = self.magasin.as_ref().and_then(|m| m.dossier_id(compte, &chemin).ok()) else {
            return false;
        };
        if uid <= 0 {
            return false;
        }
        let uid = uid as u32;
        // Numéro 0 : hors de la suite des affichages du volet de lecture, que
        // cette lecture n'interrompt pas (cf. `rendre_si_actuel`). `lu` vrai :
        // le marquage revient à la fenêtre.
        let local = Local { compte, chemin: chemin.clone(), dossier, uid, lu: true, brut, en_ligne: false };
        // Ses images distantes : un compte connecté les fait chercher par son
        // fil, comme au volet de lecture ; sinon, le poste les télécharge.
        let en_ligne = self.sessions.contains_key(&compte);
        let garde = if distantes && en_ligne {
            None
        } else {
            self.magasin.as_ref().and_then(|m| m.garde_sur_le_poste(dossier, uid).ok().flatten())
        };
        if let Some((id, _)) = garde {
            let profil = self.profil.clone();
            let fil = self.qt_thread();
            let reprise = self.magasin.as_ref().is_some_and(|m| dossier_de_reprise(m, compte, &chemin, dossier));
            let lancement = thread::Builder::new().name("mmail-fenetre".into()).spawn(move || {
                let preparation = Cache::du_profil(&profil).lire(id).and_then(|octets| {
                    rendre_si_actuel(0, &octets, brut, distantes, compte, &dossier_affichage(&profil), false, reprise)
                });
                let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| {
                    boite.afficher_du_poste(local, preparation, 0, distantes)
                });
            });
            if lancement.is_ok() {
                return true;
            }
        }
        self.as_mut().envoyer(compte, Commande::Corps { chemin, uid, brut, distantes, numero: 0 })
    }

    pub fn ouvrir_piece_dans(self: Pin<&mut Self>, compte: i32, chemin: &QString, uid: i32, indice: i32) -> bool {
        let designe = self.magasin.as_ref().and_then(|m| {
            let chemin = chemin.to_string();
            m.dossier_id(compte as i64, &chemin).ok().map(|id| (compte as i64, chemin, id))
        });
        self.demander_piece_dans(designe, uid, indice, None, false)
    }

    pub fn enregistrer_piece_dans(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uid: i32,
        indice: i32,
        url: &QString,
    ) -> bool {
        let fichier = QUrl::from(url).to_local_file().map(|c| c.to_string()).unwrap_or_default();
        if fichier.is_empty() {
            self.as_mut().set_erreur(QString::from("emplacement d'enregistrement invalide"));
            return false;
        }
        let designe = self.magasin.as_ref().and_then(|m| {
            let chemin = chemin.to_string();
            m.dossier_id(compte as i64, &chemin).ok().map(|id| (compte as i64, chemin, id))
        });
        self.demander_piece_dans(designe, uid, indice, Some(PathBuf::from(fichier)), false)
    }

    pub fn joindre_piece(self: Pin<&mut Self>, uid: i32, indice: i32) -> bool {
        self.demander_piece(uid, indice, None, true)
    }

    pub fn joindre_messages(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uids: &QString,
        jeton: &QString,
    ) -> bool {
        let uids = lire_uids(uids);
        if compte <= 0 || uids.is_empty() {
            self.as_mut().set_erreur(QString::from("aucun message à joindre"));
            return false;
        }
        let commande = Commande::JoindreMessages { chemin: chemin.to_string(), uids, jeton: jeton.to_string() };
        self.as_mut().envoyer(compte as i64, commande)
    }

    pub fn enregistrer_piece(mut self: Pin<&mut Self>, uid: i32, indice: i32, url: &QString) -> bool {
        let chemin = QUrl::from(url).to_local_file().map(|c| c.to_string()).unwrap_or_default();
        if chemin.is_empty() {
            self.as_mut().set_erreur(QString::from("emplacement d'enregistrement invalide"));
            return false;
        }
        self.demander_piece(uid, indice, Some(PathBuf::from(chemin)), false)
    }

    pub fn marquer_lu(self: Pin<&mut Self>, uids: &QString, lu: bool) -> bool {
        let Some((compte, chemin, _)) = self.courant.clone() else {
            return false;
        };
        self.marquer_lu_dans(compte as i32, &QString::from(&chemin), uids, lu)
    }

    pub fn marquer_lu_dans(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, uids: &QString, lu: bool) -> bool {
        let uids = lire_uids(uids);
        let (compte, chemin) = (compte as i64, chemin.to_string());
        let Some(id) = self.magasin.as_ref().and_then(|m| m.dossier_id(compte, &chemin).ok()) else {
            return false;
        };
        if uids.is_empty() {
            return false;
        }
        // L'index d'abord : la liste change tout de suite, le serveur suit.
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.marquer_lu(id, &uids, lu);
        }
        self.as_mut().noter_marquages(id, &uids);
        self.as_mut().reviser();
        self.as_mut().envoyer(compte, Commande::MarquerLu { chemin, uids, lu, discret: false })
    }

    pub fn marquer_lu_differe(mut self: Pin<&mut Self>, uid: i32) -> bool {
        let ouvert = self.courant.as_ref().map(|c| c.2);
        let attente = self.as_mut().rust_mut().lu_differe.take_if(|d| d.uid as i32 == uid && Some(d.dossier) == ouvert);
        let Some(LuDiffere { compte, chemin, dossier, uid, numero }) = attente else {
            return false;
        };
        self.as_mut().marquer_lu_a_l_affichage(compte, chemin, dossier, uid, numero);
        true
    }

    /// Retient que l'utilisateur vient de marquer ces messages : l'affichage en
    /// cours de l'un d'eux, demandé avant, ne le marquera plus « lu ». Sans
    /// cela, « Marquer comme non lu » fait pendant le chargement du message
    /// était défait par le marquage automatique, parti après lui (demande de
    /// une utilisatrice, 19/10).
    fn noter_marquages(mut self: Pin<&mut Self>, dossier: i64, uids: &[u32]) {
        let numero = AFFICHAGE.load(Ordering::SeqCst);
        let mut r = self.as_mut().rust_mut();
        // Seuls comptent les affichages en cours : la table ne grossit pas.
        if r.marquages.len() > 1000 {
            r.marquages.clear();
        }
        for &uid in uids {
            r.marquages.insert((dossier, uid), numero);
        }
    }

    /// Marque « lu » le message affiché par la demande `numero` — sauf si
    /// l'utilisateur l'a marqué lui-même depuis. L'index et la ligne de la
    /// liste changent tout de suite, sans relire le dossier ; le serveur suit.
    fn marquer_lu_a_l_affichage(
        mut self: Pin<&mut Self>,
        compte: i64,
        chemin: String,
        dossier: i64,
        uid: u32,
        numero: u64,
    ) {
        if marque_depuis(&self.marquages, dossier, uid, numero) {
            return;
        }
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.marquer_lu(dossier, &[uid], true);
        }
        self.as_mut().oublier_lignes(dossier, &[uid]);
        self.as_mut().reviser();
        self.as_mut().lus_modifies(&QString::from(&uid.to_string()), true);
        self.as_mut().envoyer(compte, Commande::MarquerLu { chemin, uids: vec![uid], lu: true, discret: true });
    }

    /// Lignes changées dans l'interface sans `changements_liste` (`lus_modifies`) :
    /// la liste envoyée ne sait plus ce qu'elles montrent, le rafraîchissement
    /// suivant les renvoie. Sinon, un message marqué « lu » à l'affichage puis
    /// « non lu » avant la veille suivante gardait sa ligne en « lu » : l'index
    /// disait non lu, comme la liste envoyée, et rien ne semblait à renvoyer.
    fn oublier_lignes(mut self: Pin<&mut Self>, dossier: i64, uids: &[u32]) {
        let mut r = self.as_mut().rust_mut();
        if let Some(liste) = r.liste.as_mut().filter(|l| l.dossier == dossier) {
            liste.oublier(uids);
        }
    }

    pub fn marquer_suivi(mut self: Pin<&mut Self>, uids: &QString, suivi: bool) -> bool {
        let uids = lire_uids(uids);
        let Some((compte, chemin, id)) = self.courant.clone() else {
            return false;
        };
        if uids.is_empty() {
            return false;
        }
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.marquer_suivi(id, &uids, suivi);
        }
        self.as_mut().reviser();
        self.as_mut().envoyer(compte, Commande::MarquerSuivi { chemin, uids, suivi })
    }

    pub fn marquer_suivi_dans(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uids: &QString,
        suivi: bool,
    ) -> bool {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        let uids = lire_uids(uids);
        if uids.is_empty() {
            return false;
        }
        if let Some(id) = self.magasin.as_ref().and_then(|m| m.dossier_id(compte, &chemin).ok()) {
            if let Some(magasin) = self.magasin.as_ref() {
                let _ = magasin.marquer_suivi(id, &uids, suivi);
            }
        }
        self.as_mut().reviser();
        self.as_mut().envoyer(compte, Commande::MarquerSuivi { chemin, uids, suivi })
    }

    /// Compte et chemin désignés par l'interface : `compte` 0, le dossier
    /// ouvert.
    fn dossier_designe(&self, compte: i32, chemin: &QString) -> Option<(i64, String)> {
        if compte == 0 {
            return self.courant.as_ref().map(|(c, chemin, _)| (*c, chemin.clone()));
        }
        Some((compte as i64, chemin.to_string()))
    }

    pub fn categories(&self, compte: i32, chemin: &QString) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("{}");
        };
        let Some((compte, chemin)) = self.dossier_designe(compte, chemin) else {
            return QString::from("{}");
        };
        let boite = boite_categories(magasin, compte, &chemin);
        let (valeur, serveur) = magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let catalogue = Catalogue::lire(&valeur);
        // Microsoft 365 (0.9.0) : le serveur IMAP ne garde pas les mots-clés,
        // mais les catégories passent par Graph.
        let refusees = !compte_microsoft(magasin, compte)
            && magasin.dossier_id(compte, &chemin).and_then(|id| magasin.sans_mots_cles(id)).unwrap_or(false);
        let liste: Vec<serde_json::Value> = catalogue
            .liste()
            .into_iter()
            .map(|c| {
                serde_json::json!({
                    "motCle": c.mot_cle,
                    "nom": c.nom,
                    "couleur": c.couleur,
                    "origine": categories::est_d_origine(&c.mot_cle),
                })
            })
            .collect();
        let json = serde_json::json!({
            "compte": compte,
            "boite": boite,
            "serveur": serveur,
            "refusees": refusees,
            "microsoft": compte_microsoft(magasin, compte),
            "creees": catalogue.creees(),
            "max": categories::MAX_CREEES,
            "liste": liste,
        });
        QString::from(&json.to_string())
    }

    pub fn marquer_categorie(self: Pin<&mut Self>, uids: &QString, mot_cle: &QString, present: bool) -> bool {
        let Some((compte, chemin, _)) = self.courant.clone() else {
            return false;
        };
        self.marquer_categorie_de(compte, chemin, lire_uids(uids), mot_cle.to_string(), present)
    }

    pub fn marquer_categorie_dans(
        self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uids: &QString,
        mot_cle: &QString,
        present: bool,
    ) -> bool {
        self.marquer_categorie_de(compte as i64, chemin.to_string(), lire_uids(uids), mot_cle.to_string(), present)
    }

    fn marquer_categorie_de(
        mut self: Pin<&mut Self>,
        compte: i64,
        chemin: String,
        uids: Vec<u32>,
        mot_cle: String,
        present: bool,
    ) -> bool {
        if uids.is_empty() || !crate::protocole::mot_cle_valide(&mot_cle) {
            return false;
        }
        if let Some(magasin) = self.magasin.as_ref() {
            if let Ok(id) = magasin.dossier_id(compte, &chemin) {
                if !compte_microsoft(magasin, compte) && magasin.sans_mots_cles(id).unwrap_or(false) {
                    self.as_mut().set_erreur(QString::from("ce serveur ne garde pas les catégories"));
                    return false;
                }
                let _ = magasin.marquer_categorie(id, &uids, &mot_cle, present);
            }
        }
        self.as_mut().reviser();
        self.as_mut().envoyer(compte, Commande::MarquerCategorie { chemin, uids, mot_cle, present })
    }

    pub fn poser_categorie(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        mot_cle: &QString,
        nom: &QString,
        couleur: &QString,
    ) -> QString {
        let Some((compte, chemin)) = self.dossier_designe(compte, chemin) else {
            return QString::from("");
        };
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("");
        };
        let boite = boite_categories(magasin, compte, &chemin);
        let (valeur, serveur) = magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let catalogue = Catalogue::lire(&valeur);
        let mut mot_cle = mot_cle.to_string();
        if mot_cle.is_empty() {
            let pris: Vec<String> = catalogue.liste().into_iter().map(|c| c.mot_cle).collect();
            mot_cle = categories::mot_cle_pour(&nom.to_string(), &pris);
        }
        let changement = Changement::Poser(Categorie {
            mot_cle: mot_cle.clone(),
            nom: nom.to_string().trim().to_string(),
            couleur: couleur.to_string().to_ascii_uppercase(),
        });
        if self.as_mut().changer_catalogue(compte, boite, catalogue, serveur, changement) {
            QString::from(&mot_cle)
        } else {
            QString::from("")
        }
    }

    pub fn retirer_categorie(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, mot_cle: &QString) -> bool {
        let Some((compte, chemin)) = self.dossier_designe(compte, chemin) else {
            return false;
        };
        let Some(magasin) = self.magasin.as_ref() else {
            return false;
        };
        let boite = boite_categories(magasin, compte, &chemin);
        let (valeur, serveur) = magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let catalogue = Catalogue::lire(&valeur);
        self.as_mut().changer_catalogue(compte, boite, catalogue, serveur, Changement::Retirer(mot_cle.to_string()))
    }

    /// Applique un changement au catalogue rangé — l'interface le voit tout de
    /// suite —, puis le confie au fil du compte, qui le reporte sur le
    /// serveur. Hors connexion, le serveur reprend la main à la relecture
    /// suivante : le changement n'y est pas.
    fn changer_catalogue(
        mut self: Pin<&mut Self>,
        compte: i64,
        boite: String,
        mut catalogue: Catalogue,
        serveur: bool,
        changement: Changement,
    ) -> bool {
        // La catégorie telle qu'elle était : le fil du compte relira l'index
        // déjà changé, et ne verrait plus un renommage.
        let mot_cle = match &changement {
            Changement::Poser(c) => c.mot_cle.clone(),
            Changement::Retirer(m) => m.clone(),
        };
        let avant = catalogue.liste().into_iter().find(|c| c.mot_cle.eq_ignore_ascii_case(&mot_cle));
        if let Err(motif) = catalogue.appliquer(&changement) {
            self.as_mut().set_erreur(QString::from(&motif));
            return false;
        }
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.poser_catalogue(compte, &boite, &catalogue.ecrire(), serveur);
        }
        self.as_mut().verifier_catalogues();
        if self.sessions.contains_key(&compte) || self.identites.contains_key(&compte) {
            self.as_mut().envoyer(compte, Commande::Catalogue { boite, changement, avant });
        }
        true
    }

    pub fn repondre_confirmation(mut self: Pin<&mut Self>, uid: i32, envoyer: bool) -> bool {
        let Some((compte, chemin, _)) = self.courant.clone() else {
            return false;
        };
        let identifiants = if envoyer {
            match self.identites.get(&compte).cloned() {
                Some(i) => Some(i),
                None => {
                    self.as_mut().set_erreur(QString::from("ce compte n'est pas connecté"));
                    return false;
                }
            }
        } else {
            None
        };
        self.as_mut().envoyer(compte, Commande::Confirmer { chemin, uid: uid as u32, identifiants })
    }

    pub fn desabonner(mut self: Pin<&mut Self>, url: &QString) -> bool {
        let url = url.to_string();
        let Ok(cible) = crate::http::analyser_url(&url) else {
            self.as_mut().set_erreur(QString::from(&format!("adresse de désabonnement refusée : {url}")));
            return false;
        };
        let fil = self.qt_thread();
        let lance = thread::Builder::new().name("mmail-desabonnement".into()).spawn(move || {
            let issue = crate::desabonnement::demander(&url);
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                let message = issue.as_ref().err().cloned().unwrap_or_default();
                boite.as_mut().desabonnement_fait(issue.is_ok(), &QString::from(&cible.hote), &QString::from(&message));
            });
        });
        if lance.is_err() {
            self.as_mut().set_erreur(QString::from("impossible de lancer la demande de désabonnement"));
            return false;
        }
        true
    }

    pub fn envoyer_differes(mut self: Pin<&mut Self>) {
        let comptes: Vec<(i64, Identifiants)> = self
            .identites
            .iter()
            .filter(|(c, _)| self.sessions.contains_key(c))
            .map(|(c, i)| (*c, i.clone()))
            .collect();
        for (compte, identifiants) in comptes {
            self.as_mut().envoyer(compte, Commande::EnvoyerDifferes { identifiants });
        }
    }

    pub fn deplacer(self: Pin<&mut Self>, uids: &QString, compte_cible: i32, chemin_cible: &QString) -> bool {
        let Some((compte, source, _)) = self.courant.clone() else {
            return false;
        };
        self.deplacer_dans(compte as i32, &QString::from(&source), uids, compte_cible, chemin_cible)
    }

    pub fn deplacer_dans(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uids: &QString,
        compte_cible: i32,
        chemin_cible: &QString,
    ) -> bool {
        let uids = lire_uids(uids);
        let (compte, source) = (compte as i64, chemin.to_string());
        let cible_compte = compte_cible as i64;
        let chemin_cible = chemin_cible.to_string();
        if uids.is_empty() || (cible_compte == compte && chemin_cible == source) {
            return false;
        }
        let identifiants = if cible_compte == compte {
            None
        } else {
            match self.identites.get(&cible_compte) {
                Some(i) if self.etat(cible_compte) == Etat::Pret => Some(i.clone()),
                _ => {
                    self.as_mut()
                        .set_erreur(QString::from("la boîte cible n'est pas connectée : le déplacement est refusé"));
                    return false;
                }
            }
        };
        let cible = Cible { compte: cible_compte, chemin: chemin_cible, identifiants };
        self.as_mut().envoyer(compte, Commande::Deplacer { source, uids, cible, annulable: true })
    }

    pub fn supprimer(self: Pin<&mut Self>, uids: &QString) -> bool {
        let Some((compte, source, _)) = self.courant.clone() else {
            return false;
        };
        self.supprimer_dans(compte as i32, &QString::from(&source), uids)
    }

    pub fn supprimer_dans(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, uids: &QString) -> bool {
        let compte = compte as i64;
        let source = chemin.to_string();
        let uids = lire_uids(uids);
        if uids.is_empty() {
            return false;
        }
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let partagees = self
            .magasin
            .as_ref()
            .and_then(|m| m.compte_par_id(compte).ok().flatten())
            .map(|c| c.partagees)
            .unwrap_or_default();
        // Dans une boîte partagée (0.6.35), sa corbeille à elle : celle du
        // compte retirait le message aux autres sans qu'ils le sachent.
        let corbeille = match corbeille_partagee(&dossiers, &source, &partagees) {
            Some(Some(c)) => Some(c),
            Some(None) => {
                self.as_mut().set_erreur(QString::from(
                    "la corbeille de cette boîte partagée n'est pas visible depuis ce compte : rien n'est supprimé",
                ));
                return false;
            }
            None => dossier_de_role(&dossiers, "Trash"),
        };
        // Un brouillon ne s'annule pas : celui qu'une rédaction remplace part
        // aussi par ici, sans que l'utilisateur l'ait supprimé.
        let annulable = dossier_de_role(&dossiers, "Drafts").as_deref() != Some(source.as_str());
        match corbeille {
            Some(corbeille) if corbeille != source => {
                let cible = Cible { compte, chemin: corbeille, identifiants: None };
                self.as_mut().envoyer(compte, Commande::Deplacer { source, uids, cible, annulable })
            }
            Some(_) => {
                self.as_mut().set_erreur(QString::from("ces messages sont déjà dans la corbeille"));
                false
            }
            None => {
                self.as_mut().set_erreur(QString::from("ce compte n'a pas de corbeille déclarée"));
                false
            }
        }
    }

    pub fn annuler(mut self: Pin<&mut Self>) -> bool {
        let Some(geste) = self.as_mut().rust_mut().annulations.pop() else {
            self.as_mut().set_erreur(QString::from("rien à annuler"));
            return false;
        };
        let annulation = match geste {
            Geste::Messages(a) => a,
            Geste::Dossier { compte, dans_corbeille, origine, separateur } => {
                return self.as_mut().remettre_dossier(compte, dans_corbeille, origine, separateur);
            }
        };
        let identifiants = if annulation.origine_compte == annulation.compte {
            None
        } else {
            match self.identites.get(&annulation.origine_compte) {
                Some(i) if self.etat(annulation.origine_compte) == Etat::Pret => Some(i.clone()),
                _ => {
                    // Rien n'est perdu : l'annulation attend la connexion.
                    self.as_mut().rust_mut().annulations.push(Geste::Messages(annulation));
                    self.as_mut().set_erreur(QString::from(
                        "la boîte d'origine n'est pas connectée : rien n'est annulé pour l'instant",
                    ));
                    return false;
                }
            }
        };
        let cible = Cible { compte: annulation.origine_compte, chemin: annulation.origine.clone(), identifiants };
        let compte = annulation.compte;
        let gardee = annulation.clone();
        let envoyee = self.as_mut().envoyer(compte, Commande::Rapatrier { annulation, cible });
        if !envoyee {
            self.as_mut().rust_mut().annulations.push(Geste::Messages(gardee));
        }
        self.as_mut().poser_libelle_annulation();
        envoyee
    }

    /// Ctrl+Z après « Supprimer le dossier » : le dossier sort de la corbeille
    /// et reprend son chemin, sous-dossiers compris. Le geste reste gardé si
    /// rien n'a pu partir.
    fn remettre_dossier(
        mut self: Pin<&mut Self>,
        compte: i64,
        dans_corbeille: String,
        origine: String,
        separateur: String,
    ) -> bool {
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let garder = |mut boite: Pin<&mut Self>, motif: &str| {
            boite.as_mut().rust_mut().annulations.push(Geste::Dossier {
                compte,
                dans_corbeille: dans_corbeille.clone(),
                origine: origine.clone(),
                separateur: separateur.clone(),
            });
            boite.as_mut().set_erreur(QString::from(motif));
            boite.as_mut().poser_libelle_annulation();
            false
        };
        if !dossiers.iter().any(|d| d.chemin == dans_corbeille) {
            // Effacé de la corbeille, ou déplacé ailleurs entre-temps : rien à
            // remettre, le geste s'oublie.
            self.as_mut().set_erreur(QString::from("le dossier n'est plus dans la corbeille : rien n'est annulé"));
            self.as_mut().poser_libelle_annulation();
            return false;
        }
        if dossiers.iter().any(|d| d.chemin == origine) {
            return garder(self, "un dossier porte de nouveau ce nom à son ancienne place : renommez-le d'abord");
        }
        if !self.sessions.contains_key(&compte) {
            return garder(self, "ce compte n'est pas connecté : rien n'est annulé pour l'instant");
        }
        let nom = crate::protocole::decoder_utf7(&feuille(&origine, &separateur));
        let envoyee = self.as_mut().envoyer(
            compte,
            Commande::RenommerDossier {
                ancien: dans_corbeille.clone(),
                nouveau: origine.clone(),
                nom,
                separateur: separateur.clone(),
            },
        );
        if !envoyee {
            return garder(self, "annulation impossible pour l'instant");
        }
        self.as_mut().poser_libelle_annulation();
        true
    }

    /// Après un déplacement ou son annulation : la cible a changé aussi — ses
    /// compteurs, et sa liste si c'est le dossier ouvert.
    fn apres_deplacement(mut self: Pin<&mut Self>, compte: i64, cible: i64, chemin_cible: &str) {
        if cible != compte && self.sessions.contains_key(&cible) {
            self.as_mut().envoyer(cible, Commande::Arborescence);
        }
        let courant = self.courant.clone();
        if let Some((c, chemin, _)) = courant {
            if c == cible && chemin == chemin_cible {
                self.as_mut().envoyer(cible, Commande::OuvrirDossier(chemin));
            }
        }
        self.as_mut().rafraichir_attente();
        self.as_mut().reviser();
    }

    fn retenir_annulation(mut self: Pin<&mut Self>, geste: Geste) {
        {
            let mut noyau = self.as_mut().rust_mut();
            noyau.annulations.push(geste);
            let trop = noyau.annulations.len().saturating_sub(ANNULATIONS_GARDEES);
            noyau.annulations.drain(..trop);
        }
        self.as_mut().poser_libelle_annulation();
    }

    /// `annulation`, d'après la dernière annulation gardée : une suppression
    /// a mis les messages dans la corbeille de leur compte.
    fn poser_libelle_annulation(mut self: Pin<&mut Self>) {
        let libelle = match self.annulations.last() {
            None => "",
            Some(Geste::Dossier { .. }) => "Annuler la suppression du dossier",
            Some(Geste::Messages(a)) => {
                let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(a.compte).ok()).unwrap_or_default();
                if dossier_de_role(&dossiers, "Trash").as_deref() == Some(a.chemin.as_str()) {
                    "Annuler la suppression"
                } else {
                    "Annuler le déplacement"
                }
            }
        };
        self.as_mut().set_annulation(QString::from(libelle));
    }

    pub fn effacable(&self, compte: i32, chemin: &QString) -> bool {
        let compte = compte as i64;
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let partagees = self
            .magasin
            .as_ref()
            .and_then(|m| m.compte_par_id(compte).ok().flatten())
            .map(|c| c.partagees)
            .unwrap_or_default();
        effacable_dans(&dossiers, &chemin.to_string(), &partagees)
    }

    pub fn effacer_dans(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, uids: &QString) -> bool {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        let uids = lire_uids(uids);
        if uids.is_empty() {
            return false;
        }
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let partagees = self
            .magasin
            .as_ref()
            .and_then(|m| m.compte_par_id(compte).ok().flatten())
            .map(|c| c.partagees)
            .unwrap_or_default();
        if !effacable_dans(&dossiers, &chemin, &partagees) {
            self.as_mut().set_erreur(QString::from(
                "seules la corbeille et les indésirables s'effacent pour de bon : ailleurs, « Supprimer » met à la corbeille",
            ));
            return false;
        }
        // Les UID viennent de l'index : ils valent pour la validité qu'il a
        // relevée (0 : dossier à relire, pas de contrôle possible).
        let validite = dossiers.iter().find(|d| d.chemin == chemin).map(|d| d.uid_validity).unwrap_or(0);
        self.as_mut().envoyer(compte, Commande::Effacer { chemin, validite, uids })
    }

    pub fn signaler_indesirable_dans(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, uids: &QString) -> bool {
        let compte = compte as i64;
        let source = chemin.to_string();
        let uids = lire_uids(uids);
        if uids.is_empty() {
            return false;
        }
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let Some(indesirables) = dossier_indesirables(&dossiers) else {
            self.as_mut().set_erreur(QString::from("ce compte n'a pas de dossier de courrier indésirable"));
            return false;
        };
        let chemin = if source == indesirables { "INBOX".to_string() } else { indesirables };
        let cible = Cible { compte, chemin, identifiants: None };
        self.as_mut().envoyer(compte, Commande::Deplacer { source, uids, cible, annulable: true })
    }

    pub fn carnet(&self, filtre: &QString) -> QString {
        let fiches =
            self.magasin.as_ref().and_then(|m| m.fiches_contacts(&filtre.to_string(), 500).ok()).unwrap_or_default();
        let lignes: Vec<serde_json::Value> = fiches
            .iter()
            .map(|f| {
                let motif = self.motif_carnet(f.compte_id, f.ecriture);
                serde_json::json!({
                    "id": f.id,
                    "nom": f.nom,
                    "organisation": f.organisation,
                    "courriels": f.courriels,
                    "telephones": f.telephones,
                    "carnet": f.carnet,
                    "compte": f.compte,
                    "modifiable": motif.is_empty(),
                    "motif": motif,
                })
            })
            .collect();
        QString::from(&serde_json::Value::Array(lignes).to_string())
    }

    /// Pourquoi les fiches d'un carnet ne se modifient pas depuis MMail ;
    /// vide si elles le peuvent.
    fn motif_carnet(&self, compte: i64, ecriture: bool) -> String {
        if !ecriture {
            return "carnet en lecture seule sur le serveur".into();
        }
        match self.identites.get(&compte) {
            None => "boîte non connectée".into(),
            Some(id) if id.oauth.is_some() => "carnet en lecture seule".into(),
            Some(_) if self.etats.get(&compte) == Some(&Etat::HorsLigne) => "boîte hors ligne".into(),
            Some(_) => String::new(),
        }
    }

    pub fn carnets_modifiables(&self) -> QString {
        let carnets = self.magasin.as_ref().and_then(|m| m.carnets_locaux().ok()).unwrap_or_default();
        let modifiables: Vec<&crate::magasin::CarnetLocal> =
            carnets.iter().filter(|c| self.motif_carnet(c.compte, c.ecriture).is_empty()).collect();
        // Par défaut : le carnet personnel (SOGo le nomme « personal ») de la
        // boîte ouverte, puis un carnet de cette boîte, puis un personnel.
        let ouverte = self.compte_courant as i64;
        let personnel = |c: &&&crate::magasin::CarnetLocal| c.adresse.trim_end_matches('/').ends_with("/personal");
        let defaut = modifiables
            .iter()
            .filter(|c| c.compte == ouverte)
            .find(personnel)
            .or_else(|| modifiables.iter().find(|c| c.compte == ouverte))
            .or_else(|| modifiables.iter().find(personnel))
            .or(modifiables.first())
            .map(|c| c.id);
        let liste: Vec<serde_json::Value> = modifiables
            .iter()
            .map(|c| serde_json::json!({ "id": c.id, "nom": c.nom, "boite": c.boite, "defaut": Some(c.id) == defaut }))
            .collect();
        QString::from(&serde_json::Value::Array(liste).to_string())
    }

    pub fn fiche_contact(&self, id: i32) -> QString {
        let Some(index) = self.magasin.as_ref().and_then(|m| m.fiche_contact(id as i64).ok().flatten()) else {
            return QString::from("");
        };
        match crate::fiche::lire(&index.vcard) {
            Some(mut f) => {
                f.id = index.id;
                f.carnet = index.carnet;
                f.etag = index.etag;
                QString::from(&serde_json::to_string(&f).unwrap_or_default())
            }
            // Fiche rangée avant la 0.6.20, sans son texte : la prochaine
            // synchronisation le relit.
            None => QString::from(r#"{"relire":true}"#),
        }
    }

    pub fn fiche_correspondant(&self, nom: &QString, adresse: &QString) -> QString {
        let f = crate::fiche::depuis_adresse(&nom.to_string(), &adresse.to_string());
        QString::from(&serde_json::to_string(&f).unwrap_or_default())
    }

    pub fn fiche_de_adresse(&self, adresse: &QString) -> i32 {
        let adresse = adresse.to_string();
        if adresse.trim().is_empty() {
            return 0;
        }
        self.magasin.as_ref().and_then(|m| m.fiche_par_adresse(&adresse).ok().flatten()).unwrap_or(0) as i32
    }

    pub fn importer_contacts(mut self: Pin<&mut Self>, carnet: i32, url: &QString) -> QString {
        let erreur = |m: &str| QString::from(&serde_json::json!({ "erreur": m }).to_string());
        let url = url.to_string();
        let chemin = crate::rendu::chemin_de_url(&url).unwrap_or_else(|| std::path::PathBuf::from(&url));
        let octets = match std::fs::read(&chemin) {
            Ok(o) => o,
            Err(e) => return erreur(&format!("lecture de {} : {e}", chemin.display())),
        };
        let lecture = match crate::carnet_csv::lire(&octets) {
            Ok(l) => l,
            Err(m) => return erreur(&m),
        };
        let Some(magasin) = self.magasin.as_ref() else {
            return erreur("le profil n'est pas ouvert");
        };
        let carnet_id = carnet as i64;
        let Some(destination) = magasin.carnets_locaux().unwrap_or_default().into_iter().find(|c| c.id == carnet_id)
        else {
            return erreur("carnet d'adresses introuvable");
        };
        let motif = self.motif_carnet(destination.compte, destination.ecriture);
        if !motif.is_empty() {
            return erreur(&format!("import impossible : {motif}"));
        }
        let lus = lecture.fiches.len();
        let mut doublons = 0;
        let mut fiches = Vec::new();
        for mut f in lecture.fiches {
            // Déjà dans un carnet sous l'une de ses adresses : pas de doublon.
            if f.courriels.iter().any(|c| self.fiche_de_adresse(&QString::from(&c.valeur)) != 0) {
                doublons += 1;
                continue;
            }
            f.carnet = carnet_id;
            fiches.push(f);
        }
        let bilan = serde_json::json!({
            "lus": lus, "doublons": doublons, "vides": lecture.vides, "retenus": fiches.len(), "erreur": ""
        })
        .to_string();
        if fiches.is_empty() {
            return QString::from(&bilan);
        }
        let compte = destination.compte;
        self.as_mut().lancer_contacts(
            vec![compte],
            Box::new(move |_, identites| {
                let id = identites.get(&compte).ok_or(("boîte non connectée".to_string(), false))?;
                let dav = crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
                let mut ecrites = 0usize;
                let mut echecs: Vec<String> = Vec::new();
                for f in &fiches {
                    let uid = crate::saisie::nouvel_uid();
                    let ecrite = crate::fiche::creer(f, &uid, chrono::Utc::now()).and_then(|vcard| {
                        let url = format!("{}/{uid}.vcf", destination.adresse.trim_end_matches('/'));
                        crate::carddav::deposer(&dav, &url, &vcard, None).map(|_| ()).map_err(|e| erreur_contacts(e).0)
                    });
                    match ecrite {
                        Ok(()) => ecrites += 1,
                        Err(e) => echecs.push(format!("« {} » ({e})", crate::fiche::nom_montre(f))),
                    }
                }
                if ecrites == 0 {
                    return Err((format!("aucun contact importé : {}", echecs.join(" ; ")), false));
                }
                let mut message = format!(
                    "{ecrites} contact{} importé{} dans le carnet « {} ».",
                    if ecrites > 1 { "s" } else { "" },
                    if ecrites > 1 { "s" } else { "" },
                    destination.nom
                );
                if !echecs.is_empty() {
                    message.push_str(&format!(" Non importés : {}.", echecs.join(" ; ")));
                }
                Ok(message)
            }),
        );
        QString::from(&bilan)
    }

    pub fn enregistrer_contact(mut self: Pin<&mut Self>, saisie: &QString, origine: &QString) {
        let lire = |t: &QString| serde_json::from_str::<crate::fiche::Fiche>(&t.to_string());
        let (saisie, origine) = match (lire(saisie), lire(origine)) {
            (Ok(s), Ok(o)) => (s, o),
            (Err(e), _) | (_, Err(e)) => {
                self.as_mut().contacts_ecrits(false, &QString::from(&format!("formulaire illisible : {e}")), false);
                return;
            }
        };
        let Some(magasin) = self.magasin.as_ref() else { return };
        let index = if saisie.id > 0 {
            match magasin.fiche_contact(saisie.id).ok().flatten() {
                Some(i) => Some(i),
                None => {
                    let message = "ce contact n'est plus dans le carnet : il a sans doute été supprimé ailleurs";
                    self.as_mut().contacts_ecrits(false, &QString::from(message), true);
                    return;
                }
            }
        } else {
            None
        };
        let carnet_id = index.as_ref().map_or(saisie.carnet, |i| i.carnet);
        let Some(carnet) = magasin.carnets_locaux().unwrap_or_default().into_iter().find(|c| c.id == carnet_id) else {
            self.as_mut().contacts_ecrits(false, &QString::from("carnet d'adresses introuvable"), false);
            return;
        };
        let motif = self.motif_carnet(carnet.compte, carnet.ecriture);
        if !motif.is_empty() {
            self.as_mut().contacts_ecrits(
                false,
                &QString::from(&format!("enregistrement impossible : {motif}")),
                false,
            );
            return;
        }
        if let Some(i) = &index {
            if i.vcard.is_empty() {
                let message =
                    "la fiche n'a pas encore été relue depuis la mise à jour de MMail : réessayez dans un instant";
                self.as_mut().contacts_ecrits(false, &QString::from(message), false);
                return;
            }
            // Une version plus récente est arrivée pendant la saisie : ce qui
            // a changé ailleurs et que la saisie change aussi n'est pas écrasé
            // sans le dire.
            if i.etag != saisie.etag {
                if let Some(courant) = crate::fiche::lire(&i.vcard) {
                    if !crate::fiche::reprendre(&courant, &origine, &saisie).1.is_empty() {
                        self.as_mut().contacts_ecrits(false, &QString::from(crate::carddav::CONFLIT), true);
                        return;
                    }
                }
            }
        }
        let compte = carnet.compte;
        self.lancer_contacts(
            vec![compte],
            Box::new(move |_, identites| {
                let id = identites.get(&compte).ok_or(("boîte non connectée".to_string(), false))?;
                let dav = crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
                let nom = crate::fiche::nom_montre(&saisie);
                match index {
                    None => {
                        let uid = crate::saisie::nouvel_uid();
                        let vcard = crate::fiche::creer(&saisie, &uid, chrono::Utc::now()).map_err(|e| (e, false))?;
                        let url = format!("{}/{uid}.vcf", carnet.adresse.trim_end_matches('/'));
                        crate::carddav::deposer(&dav, &url, &vcard, None).map_err(erreur_contacts)?;
                        Ok(format!("Contact « {nom} » ajouté au carnet « {} ».", carnet.nom))
                    }
                    Some(i) => {
                        let vcard = crate::fiche::modifier(&i.vcard, &origine, &saisie, chrono::Utc::now())
                            .map_err(|e| (e, false))?;
                        let url = crate::caldav::adresse(&carnet.adresse, &i.href)
                            .ok_or(("adresse de la fiche invalide".to_string(), false))?;
                        crate::carddav::deposer(&dav, &url, &vcard, Some(&i.etag)).map_err(erreur_contacts)?;
                        Ok(format!("Contact « {nom} » enregistré."))
                    }
                }
            }),
        );
    }

    pub fn reprendre_contact(&self, saisie: &QString, origine: &QString) -> QString {
        let lire = |t: &QString| serde_json::from_str::<crate::fiche::Fiche>(&t.to_string()).unwrap_or_default();
        let (mut saisie, origine) = (lire(saisie), lire(origine));
        let index = self.magasin.as_ref().and_then(|m| m.fiche_contact(saisie.id).ok().flatten());
        let courant = index.as_ref().and_then(|i| {
            crate::fiche::lire(&i.vcard).map(|mut f| {
                f.id = i.id;
                f.carnet = i.carnet;
                f.etag = i.etag.clone();
                f
            })
        });
        let json = match courant {
            Some(courant) => {
                let (fiche, conflits) = crate::fiche::reprendre(&courant, &origine, &saisie);
                serde_json::json!({ "fiche": fiche, "origine": courant, "conflits": conflits, "disparue": false })
            }
            // Supprimée ailleurs : enregistrer la recréera.
            None => {
                saisie.id = 0;
                saisie.etag.clear();
                for c in saisie.courriels.iter_mut().chain(saisie.telephones.iter_mut()) {
                    c.cle = None;
                }
                serde_json::json!({ "fiche": saisie, "origine": crate::fiche::Fiche::default(), "conflits": [], "disparue": true })
            }
        };
        QString::from(&json.to_string())
    }

    /// Les fiches désignées et leur carnet, si toutes se modifient ; sinon,
    /// pourquoi.
    fn fiches_modifiables(
        &self,
        ids: &[i64],
    ) -> Result<Vec<(crate::magasin::FicheIndex, crate::magasin::CarnetLocal)>, String> {
        let magasin = self.magasin.as_ref().ok_or("index local fermé")?;
        let carnets = magasin.carnets_locaux().map_err(|e| e.to_string())?;
        let mut sortie = Vec::new();
        for id in ids {
            let fiche =
                magasin.fiche_contact(*id).map_err(|e| e.to_string())?.ok_or("un contact n'est plus dans le carnet")?;
            let carnet = carnets.iter().find(|c| c.id == fiche.carnet).ok_or("carnet d'adresses introuvable")?.clone();
            let motif = self.motif_carnet(carnet.compte, carnet.ecriture);
            if !motif.is_empty() {
                return Err(format!("carnet « {} » : {motif}", carnet.nom));
            }
            sortie.push((fiche, carnet));
        }
        Ok(sortie)
    }

    pub fn supprimer_contacts(mut self: Pin<&mut Self>, ids: &QString) {
        let ids: Vec<i64> = serde_json::from_str(&ids.to_string()).unwrap_or_default();
        let fiches = match self.fiches_modifiables(&ids) {
            Ok(f) if !f.is_empty() => f,
            Ok(_) => return,
            Err(e) => {
                self.as_mut().contacts_ecrits(false, &QString::from(&format!("suppression impossible : {e}")), false);
                return;
            }
        };
        let copie = match copie_des_fiches(&self.profil, fiches.iter().map(|(f, _)| f)) {
            Ok(c) => c,
            Err(e) => {
                self.as_mut().contacts_ecrits(
                    false,
                    &QString::from(&format!("copie des fiches impossible, rien n'est supprimé : {e}")),
                    false,
                );
                return;
            }
        };
        let comptes: Vec<i64> = fiches.iter().map(|(_, c)| c.compte).collect::<HashSet<_>>().into_iter().collect();
        self.lancer_contacts(
            comptes,
            Box::new(move |_, identites| {
                let mut faits = 0;
                let mut echecs = Vec::new();
                let mut conflit = false;
                for (fiche, carnet) in &fiches {
                    match retirer_fiche(identites, fiche, carnet) {
                        Ok(()) => faits += 1,
                        Err((m, c)) => {
                            conflit |= c;
                            echecs.push(m);
                        }
                    }
                }
                bilan_contacts(&format!("{faits} contact(s) supprimé(s)."), &copie, echecs, conflit)
            }),
        );
    }

    pub fn nettoyage_carnets(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else { return QString::from("[]") };
        let mut sortie = Vec::new();
        for carnet in magasin.carnets_locaux().unwrap_or_default().into_iter().filter(|c| c.ecriture) {
            let index = magasin.fiches_du_carnet(carnet.id).unwrap_or_default();
            let lues: Vec<(i64, crate::fiche::Fiche, &str)> = index
                .iter()
                .filter_map(|i| crate::fiche::lire(&i.vcard).map(|f| (i.id, f, i.vcard.as_str())))
                .collect();
            let decrire =
                |id: i64, f: &crate::fiche::Fiche| serde_json::json!({ "id": id, "resume": crate::fiche::resume(f) });
            let vides: Vec<_> =
                lues.iter().filter(|(_, f, _)| crate::fiche::est_vide(f)).map(|(i, f, _)| decrire(*i, f)).collect();
            let sans: Vec<_> = lues
                .iter()
                .filter(|(_, f, _)| crate::fiche::sans_coordonnee(f))
                .map(|(i, f, _)| decrire(*i, f))
                .collect();
            let paires: Vec<(i64, crate::fiche::Fiche)> = lues.iter().map(|(i, f, _)| (*i, f.clone())).collect();
            let mut doublons = Vec::new();
            for groupe in crate::fiche::doublons(&paires) {
                let membres: Vec<&(i64, crate::fiche::Fiche, &str)> =
                    groupe.iter().filter_map(|id| lues.iter().find(|(i, _, _)| i == id)).collect();
                let vcards: Vec<&str> = membres.iter().map(|(_, _, v)| *v).collect();
                let resultat = crate::fiche::fusionner(&vcards, chrono::Utc::now())
                    .ok()
                    .and_then(|v| crate::fiche::lire(&v))
                    .map(|f| {
                        format!(
                            "{} ({} adresse(s), {} numéro(s))",
                            crate::fiche::resume(&f),
                            f.courriels.len(),
                            f.telephones.len()
                        )
                    })
                    .unwrap_or_default();
                doublons.push(serde_json::json!({
                    "garde": decrire(membres[0].0, &membres[0].1),
                    "autres": membres[1..].iter().map(|(i, f, _)| decrire(*i, f)).collect::<Vec<_>>(),
                    "resultat": resultat,
                }));
            }
            let motif = self.motif_carnet(carnet.compte, carnet.ecriture);
            sortie.push(serde_json::json!({
                "carnet": carnet.id,
                "nom": carnet.nom,
                "boite": carnet.boite,
                "modifiable": motif.is_empty(),
                "motif": motif,
                "fiches": index.len(),
                "nonLues": index.len() - lues.len(),
                "vides": vides,
                "sansCoordonnee": sans,
                "doublons": doublons,
            }));
        }
        QString::from(&serde_json::Value::Array(sortie).to_string())
    }

    pub fn nettoyer_carnets(mut self: Pin<&mut Self>, plan: &QString) {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Plan {
            retirer: Vec<i64>,
            fusions: Vec<Vec<i64>>,
        }
        let plan: Plan = serde_json::from_str(&plan.to_string()).unwrap_or_default();
        let fusions: Vec<Vec<i64>> = plan.fusions.into_iter().filter(|g| g.len() > 1).collect();
        // Une fiche d'un groupe fusionné ne se retire pas à part.
        let dans_fusions: HashSet<i64> = fusions.iter().flatten().copied().collect();
        let retirer: Vec<i64> = plan.retirer.into_iter().filter(|i| !dans_fusions.contains(i)).collect();
        let tous: Vec<i64> = retirer.iter().chain(dans_fusions.iter()).copied().collect();
        let fiches = match self.fiches_modifiables(&tous) {
            Ok(f) if !f.is_empty() => f,
            Ok(_) => return,
            Err(e) => {
                self.as_mut().contacts_ecrits(false, &QString::from(&format!("nettoyage impossible : {e}")), false);
                return;
            }
        };
        let copie = match copie_des_fiches(&self.profil, fiches.iter().map(|(f, _)| f)) {
            Ok(c) => c,
            Err(e) => {
                self.as_mut().contacts_ecrits(
                    false,
                    &QString::from(&format!("copie des fiches impossible, rien n'est changé : {e}")),
                    false,
                );
                return;
            }
        };
        let comptes: Vec<i64> = fiches.iter().map(|(_, c)| c.compte).collect::<HashSet<_>>().into_iter().collect();
        let par_id: HashMap<i64, (crate::magasin::FicheIndex, crate::magasin::CarnetLocal)> =
            fiches.into_iter().map(|(f, c)| (f.id, (f, c))).collect();
        self.lancer_contacts(
            comptes,
            Box::new(move |_, identites| {
                let (mut retirees, mut fusionnees) = (0, 0);
                let mut echecs = Vec::new();
                let mut conflit = false;
                let mut noter = |(m, c): (String, bool)| {
                    conflit |= c;
                    echecs.push(m);
                };
                for groupe in &fusions {
                    let membres: Vec<&(crate::magasin::FicheIndex, crate::magasin::CarnetLocal)> =
                        groupe.iter().filter_map(|id| par_id.get(id)).collect();
                    let (garde, carnet) = membres[0];
                    let vcards: Vec<&str> = membres.iter().map(|(f, _)| f.vcard.as_str()).collect();
                    // La fiche gardée d'abord : les autres ne partent qu'une
                    // fois leur contenu repris.
                    let ecrite = crate::fiche::fusionner(&vcards, chrono::Utc::now())
                        .map_err(|e| (e, false))
                        .and_then(|vcard| deposer_fiche(identites, garde, carnet, &vcard));
                    if let Err(e) = ecrite {
                        noter(e);
                        continue;
                    }
                    fusionnees += 1;
                    for (fiche, carnet) in &membres[1..] {
                        match retirer_fiche(identites, fiche, carnet) {
                            Ok(()) => retirees += 1,
                            Err(e) => noter(e),
                        }
                    }
                }
                for id in &retirer {
                    let (fiche, carnet) = &par_id[id];
                    match retirer_fiche(identites, fiche, carnet) {
                        Ok(()) => retirees += 1,
                        Err(e) => noter(e),
                    }
                }
                bilan_contacts(
                    &format!("{fusionnees} fiche(s) fusionnée(s), {retirees} fiche(s) retirée(s)."),
                    &copie,
                    echecs,
                    conflit,
                )
            }),
        );
    }

    /// Écrit dans les carnets depuis un fil à part, avec les identifiants des
    /// boîtes en jeu ; relit ensuite leurs carnets — réussite ou conflit — et
    /// rend compte par `contactsEcrits`.
    fn lancer_contacts(mut self: Pin<&mut Self>, comptes: Vec<i64>, travail: TravailContacts) {
        if self.contacts_occupe {
            self.as_mut().contacts_ecrits(
                false,
                &QString::from("une écriture dans les carnets est déjà en cours"),
                false,
            );
            return;
        }
        let identites: HashMap<i64, Identifiants> =
            comptes.iter().filter_map(|c| self.identites.get(c).map(|i| (*c, i.clone()))).collect();
        let profil = self.profil.clone();
        let fil = self.qt_thread();
        self.as_mut().set_contacts_occupe(true);
        let lance = thread::Builder::new().name("mmail-contacts".into()).spawn(move || {
            let issue = match Magasin::ouvrir(&profil) {
                Ok(magasin) => {
                    let issue = travail(&magasin, &identites);
                    for (compte, id) in &identites {
                        let acces =
                            crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe };
                        let _ = crate::carddav::synchroniser(&magasin, *compte, &id.hote, &acces, maintenant(), false);
                    }
                    issue
                }
                Err(e) => Err((format!("index local : {e}"), false)),
            };
            let _ = fil.queue(move |mut boite: Pin<&mut qobject::Boite>| {
                boite.as_mut().set_contacts_occupe(false);
                let (ok, message, conflit) = match issue {
                    Ok(m) => (true, m, false),
                    Err((m, c)) => (false, m, c),
                };
                boite.as_mut().contacts_ecrits(ok, &QString::from(&message), conflit);
            });
        });
        if lance.is_err() {
            self.as_mut().set_contacts_occupe(false);
            self.as_mut().contacts_ecrits(false, &QString::from("impossible de lancer l'écriture"), false);
        }
    }

    pub fn filtres(&self) -> QString {
        QString::from(&self.magasin.as_ref().and_then(|m| m.filtres().ok()).unwrap_or_default())
    }

    pub fn poser_filtres(mut self: Pin<&mut Self>, json: &QString) -> bool {
        let json = json.to_string();
        if let Err(e) = crate::filtres::lire(&json) {
            self.as_mut().set_erreur(QString::from(&e));
            return false;
        }
        match self.magasin.as_ref().map(|m| m.poser_filtres(&json)) {
            Some(Ok(())) => {
                let microsoft: Vec<i64> = match self.magasin.as_ref() {
                    Some(m) => self.sessions.keys().copied().filter(|c| compte_microsoft(m, *c)).collect(),
                    None => Vec::new(),
                };
                for compte in microsoft {
                    self.as_mut().envoyer(compte, Commande::Regles);
                }
                true
            }
            _ => {
                self.as_mut().set_erreur(QString::from("index local indisponible : filtres non enregistrés"));
                false
            }
        }
    }

    pub fn regle_outlook(&self, json: &QString) -> QString {
        let filtre = match serde_json::from_str::<crate::filtres::Filtre>(&json.to_string()) {
            Ok(f) => f,
            Err(e) => return QString::from(&format!("filtre illisible : {e}")),
        };
        let compte = filtre.compte.clone();
        QString::from(&crate::microsoft::regle_de(&filtre, &compte).err().unwrap_or_default())
    }

    pub fn appliquer_filtres(self: Pin<&mut Self>, compte: i32) -> i32 {
        self.filtrer(compte as i64, "INBOX", true)
    }

    /// Passe aux filtres les messages du dossier `chemin` du compte arrivés
    /// depuis leur dernier passage — tous si `tout`. La première fois (ou
    /// après une rupture d'`UIDVALIDITY`), ce qui est déjà là est seulement
    /// noté : les filtres ne valent que pour les arrivées, sauf demande. Rend
    /// le nombre de messages touchés.
    fn filtrer(mut self: Pin<&mut Self>, compte: i64, chemin: &str, tout: bool) -> i32 {
        let Some(magasin) = self.magasin.as_ref() else {
            return 0;
        };
        // Appelé à chaque relecture de la boîte de réception : rien n'est lu
        // de l'index au-delà de l'UID le plus haut tant qu'il n'a pas bougé.
        let etat = magasin.filtres_etat(compte, chemin).ok().flatten();
        let Ok((uidvalidity, dernier)) = magasin.uid_max(compte, chemin) else {
            return 0;
        };
        if uidvalidity == 0 {
            return 0;
        }
        let deja_lu = etat.filter(|(v, _)| *v == uidvalidity).map(|(_, u)| u);
        let apres = match deja_lu {
            _ if tout => 0,
            Some(uid) => uid,
            None => {
                let _ = magasin.poser_filtres_etat(compte, chemin, uidvalidity, dernier);
                return 0;
            }
        };
        if dernier <= apres {
            return 0;
        }
        if dernier > deja_lu.unwrap_or(0) {
            let _ = magasin.poser_filtres_etat(compte, chemin, uidvalidity, dernier);
        }
        let filtres = crate::filtres::lire(&magasin.filtres().unwrap_or_default()).unwrap_or_default();
        let Ok((_, recus)) = magasin.recus_apres(compte, chemin, apres) else {
            return 0;
        };
        if recus.is_empty() {
            return 0;
        }
        let mut plan = crate::filtres::Plan::default();
        let adresse = magasin.comptes().ok().and_then(|cs| cs.into_iter().find(|c| c.id == compte)).map(|c| c.adresse);
        if let (true, Some(adresse)) = (filtres.iter().any(|f| f.actif), adresse) {
            let ids: Vec<String> = recus.iter().map(|r| r.message_id.clone()).collect();
            let vus = magasin.filtres_vus(compte, &ids).unwrap_or_default();
            plan = crate::filtres::planifier(&filtres, &adresse, &recus, &|id| vus.contains(id));
            if !plan.vide() {
                let _ = magasin.noter_filtres_vus(compte, &plan.touches);
            }
        }
        // Les arrivées à signaler (0.6.2) — pas pour « appliquer à toute la
        // boîte » : le nombre, l'expéditeur et l'objet du dernier.
        let signal = if tout {
            None
        } else {
            let arrivees = crate::filtres::a_signaler(&recus, &plan);
            arrivees.last().map(|d| {
                let qui = if d.expediteur.is_empty() { d.adresse.clone() } else { d.expediteur.clone() };
                (arrivees.len() as i32, qui, d.sujet.clone())
            })
        };
        if plan.vide() {
            if let Some((nombre, qui, sujet)) = signal {
                self.as_mut().nouveau_courrier(compte as i32, nombre, &QString::from(&qui), &QString::from(&sujet));
            }
            return 0;
        }
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let comptes = magasin.comptes().unwrap_or_default();
        let corbeille = dossier_de_role(&dossiers, "Trash");
        let indesirables = dossier_indesirables(&dossiers).map(|j| if j == chemin { "INBOX".to_string() } else { j });
        let touches = plan.touches.len() as i32;
        let source = chemin.to_string();
        if !plan.lus.is_empty() {
            self.as_mut().envoyer(
                compte,
                Commande::MarquerLu { chemin: source.clone(), uids: plan.lus, lu: true, discret: false },
            );
        }
        if !plan.suivis.is_empty() {
            self.as_mut()
                .envoyer(compte, Commande::MarquerSuivi { chemin: source.clone(), uids: plan.suivis, suivi: true });
        }
        // Destinations : boîte (vide : celle du message) et dossier.
        let mut destinations: Vec<(String, String, Vec<u32>)> =
            plan.deplacements.into_iter().map(|((boite, dossier), uids)| (boite, dossier, uids)).collect();
        if let Some(c) = corbeille {
            destinations.push((String::new(), c, plan.corbeille));
        }
        if let Some(j) = indesirables {
            destinations.push((String::new(), j, plan.indesirables));
        }
        let mut lances = 0;
        for (boite, chemin_cible, uids) in destinations {
            if uids.is_empty() {
                continue;
            }
            let cible_compte = if boite.is_empty() {
                compte
            } else if let Some(c) = comptes.iter().find(|c| c.adresse.eq_ignore_ascii_case(&boite)) {
                c.id
            } else {
                let message = format!(
                    "filtres : la boîte {boite} n'est plus dans le profil — {} laissé(s) dans la boîte de réception",
                    uids.len()
                );
                self.as_mut().set_erreur(QString::from(&message));
                continue;
            };
            if cible_compte == compte {
                if chemin_cible == source {
                    continue;
                }
                let cible = Cible { compte, chemin: chemin_cible, identifiants: None };
                if self
                    .as_mut()
                    .envoyer(compte, Commande::Deplacer { source: source.clone(), uids, cible, annulable: false })
                {
                    lances += 1;
                }
                continue;
            }
            // Vers une autre boîte (0.6.33) : elle doit être connectée ; sinon
            // le déplacement attend sa connexion.
            let pret = self.etat(cible_compte) == Etat::Pret;
            match self.identites.get(&cible_compte).filter(|_| pret).cloned() {
                Some(identifiants) => {
                    let cible = Cible { compte: cible_compte, chemin: chemin_cible, identifiants: Some(identifiants) };
                    if self
                        .as_mut()
                        .envoyer(compte, Commande::Deplacer { source: source.clone(), uids, cible, annulable: false })
                    {
                        lances += 1;
                    }
                }
                None => self.as_mut().rust_mut().filtres_differes.push(DeplacementDiffere {
                    compte,
                    source: source.clone(),
                    uids,
                    cible_compte,
                    chemin: chemin_cible,
                }),
            }
        }
        self.as_mut().filtres_appliques(compte as i32, touches, lances);
        if let Some((nombre, qui, sujet)) = signal {
            self.as_mut().nouveau_courrier(compte as i32, nombre, &QString::from(&qui), &QString::from(&sujet));
        }
        touches
    }

    /// Envoie les déplacements des filtres qui attendaient la connexion de
    /// leur boîte cible, dès que source et cible sont connectées (0.6.33).
    fn relancer_filtres_differes(mut self: Pin<&mut Self>) {
        let differes = {
            let mut noyau = self.as_mut().rust_mut();
            std::mem::take(&mut noyau.filtres_differes)
        };
        let mut restants = Vec::new();
        for d in differes {
            let prets = self.etat(d.compte) == Etat::Pret && self.etat(d.cible_compte) == Etat::Pret;
            match self.identites.get(&d.cible_compte).filter(|_| prets).cloned() {
                Some(identifiants) => {
                    let cible = Cible { compte: d.cible_compte, chemin: d.chemin, identifiants: Some(identifiants) };
                    self.as_mut().envoyer(
                        d.compte,
                        Commande::Deplacer { source: d.source, uids: d.uids, cible, annulable: false },
                    );
                }
                None => restants.push(d),
            }
        }
        self.as_mut().rust_mut().filtres_differes.extend(restants);
    }

    pub fn signaler_indesirable(mut self: Pin<&mut Self>, uids: &QString) -> bool {
        let Some((compte, source, _)) = self.courant.clone() else {
            return false;
        };
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        let Some(indesirables) = dossier_indesirables(&dossiers) else {
            self.as_mut().set_erreur(QString::from("ce compte n'a pas de dossier de courrier indésirable"));
            return false;
        };
        let cible = if source == indesirables { "INBOX".to_string() } else { indesirables };
        self.deplacer(uids, compte as i32, &QString::from(&cible))
    }

    pub fn vider_corbeilles(mut self: Pin<&mut Self>) {
        // On enumère les comptes connus de l'index, puis, pour chacun, ses
        // dossiers de corbeille et d'indésirables. La commande n'est envoyée
        // qu'aux comptes qui en ont ; `envoyer` rouvrira au besoin une session
        // tombée dont on connaît les identifiants.
        let comptes: Vec<i64> = self
            .magasin
            .as_ref()
            .and_then(|m| m.comptes().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.id)
            .collect();
        for compte in comptes {
            let chemins: Vec<String> = self
                .magasin
                .as_ref()
                .and_then(|m| m.dossiers(compte).ok())
                .map(|dossiers| dossiers_a_vider(&dossiers))
                .unwrap_or_default();
            if !chemins.is_empty() {
                self.as_mut().envoyer(compte, Commande::ViderDossiers { chemins });
            }
        }
    }

    pub fn vider_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString) {
        let chemin = chemin.to_string();
        if chemin.is_empty() {
            return;
        }
        self.as_mut().envoyer(compte as i64, Commande::ViderDossiers { chemins: vec![chemin] });
    }

    pub fn preparer_purge(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, criteres: &QString) -> QString {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        // Un décompte précédent ne vaut plus : les critères ont pu changer.
        let numero = {
            let mut noyau = self.as_mut().rust_mut();
            noyau.purge = None;
            noyau.purge_numero += 1;
            noyau.purge_numero
        };
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte).ok()).unwrap_or_default();
        if !dossier_effacable(&dossiers, &chemin) {
            return QString::from("seules la corbeille et les indésirables se vident en partie");
        }
        let criteres = match crate::purge::lire(&criteres.to_string()) {
            Ok(c) => c,
            Err(motif) => return QString::from(&motif),
        };
        if !self.sessions.contains_key(&compte) && !self.identites.contains_key(&compte) {
            return QString::from("ce compte n'est pas connecté");
        }
        self.as_mut().envoyer(compte, Commande::PreparerPurge { chemin, criteres, numero });
        QString::from("")
    }

    pub fn executer_purge(mut self: Pin<&mut Self>, compte: i32, chemin: &QString) -> bool {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        let prete = self.as_mut().rust_mut().purge.take();
        let Some(p) = prete.filter(|p| p.compte == compte && p.chemin == chemin) else {
            self.as_mut().set_erreur(QString::from("le décompte n'est plus valable : relancez-le"));
            return false;
        };
        if p.uids.is_empty() {
            return false;
        }
        self.as_mut().envoyer(compte, Commande::Effacer { chemin, validite: p.validite, uids: p.uids })
    }

    pub fn creer_sous_dossier(mut self: Pin<&mut Self>, compte: i32, parent: &QString, nom: &QString) -> QString {
        let compte = compte as i64;
        let parent = parent.to_string();
        let nom = nom.to_string().trim().to_string();
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index indisponible");
        };
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let Some(separateur) = dossiers.iter().find(|d| d.chemin == parent).map(|d| d.separateur.clone()) else {
            return QString::from(&format!("dossier inconnu : {parent}"));
        };
        let chemin = match crate::protocole::chemin_de_sous_dossier(&parent, &separateur, &nom) {
            Ok(c) => c,
            Err(motif) => return QString::from(&motif),
        };
        if dossiers.iter().any(|d| d.chemin == chemin) {
            return QString::from(&format!("« {nom} » existe déjà dans ce dossier"));
        }
        if !self.sessions.contains_key(&compte) && !self.identites.contains_key(&compte) {
            return QString::from("ce compte n'est pas connecté");
        }
        self.as_mut().envoyer(compte, Commande::CreerDossier { parent, chemin, nom });
        QString::from("")
    }

    pub fn motif_renommage(&self, compte: i32, chemin: &QString) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index indisponible");
        };
        let compte = compte as i64;
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let partagees = magasin.compte_par_id(compte).ok().flatten().map(|c| c.partagees).unwrap_or_default();
        QString::from(&motif_non_renommable(&chemin.to_string(), &dossiers, &partagees).unwrap_or_default())
    }

    pub fn renommer_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString, nom: &QString) -> QString {
        let compte = compte as i64;
        let ancien = chemin.to_string();
        let nom = nom.to_string().trim().to_string();
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index indisponible");
        };
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let partagees = magasin.compte_par_id(compte).ok().flatten().map(|c| c.partagees).unwrap_or_default();
        if let Some(motif) = motif_non_renommable(&ancien, &dossiers, &partagees) {
            return QString::from(&motif);
        }
        let separateur = dossiers.iter().find(|d| d.chemin == ancien).map(|d| d.separateur.clone()).unwrap_or_default();
        let nouveau = match crate::protocole::chemin_renomme(&ancien, &separateur, &nom) {
            Ok(c) => c,
            Err(motif) => return QString::from(&motif),
        };
        if nouveau == ancien {
            return QString::from("le dossier porte déjà ce nom");
        }
        if dossiers.iter().any(|d| d.chemin == nouveau) {
            return QString::from(&format!("« {nom} » existe déjà à cet endroit"));
        }
        // Un déplacement en attente vise le dossier par son chemin : il le
        // perdrait en route.
        if magasin.deplacements_en_attente(compte, &ancien, &separateur).unwrap_or(0) > 0 {
            return QString::from("des messages sont en cours de déplacement vers ce dossier ou depuis lui : réessayez quand ils seront arrivés");
        }
        if !self.sessions.contains_key(&compte) && !self.identites.contains_key(&compte) {
            return QString::from("ce compte n'est pas connecté");
        }
        self.as_mut().envoyer(compte, Commande::RenommerDossier { ancien, nouveau, nom, separateur });
        QString::from("")
    }

    pub fn supprimer_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString) -> QString {
        let compte = compte as i64;
        let ancien = chemin.to_string();
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index indisponible");
        };
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let partagees = magasin.compte_par_id(compte).ok().flatten().map(|c| c.partagees).unwrap_or_default();
        if let Some(motif) = motif_non_renommable(&ancien, &dossiers, &partagees) {
            return QString::from(
                &motif
                    .replace("ne se renomme pas", "ne se supprime pas")
                    .replace("ne se renomment pas", "ne se suppriment pas"),
            );
        }
        let Some(corbeille) = dossier_de_role(&dossiers, "Trash") else {
            return QString::from("ce compte n'a pas de corbeille déclarée");
        };
        let separateur = dossiers.iter().find(|d| d.chemin == ancien).map(|d| d.separateur.clone()).unwrap_or_default();
        if sous_dossier_de(&ancien, &corbeille, &separateur) {
            return QString::from("ce dossier est déjà dans la corbeille");
        }
        if crate::protocole::chemin_de_sous_dossier(&corbeille, &separateur, "x").is_err() {
            return QString::from("la corbeille de ce compte ne peut pas recevoir de dossier");
        }
        // Le nom tel que l'utilisateur le lit : le serveur le garde encodé
        // (UTF-7 modifié), et le chemin de destination le réencode.
        let nom = crate::protocole::decoder_utf7(&feuille(&ancien, &separateur));
        // Un nom déjà pris dans la corbeille : « Projets (2) », comme Outlook.
        let mut nouveau = String::new();
        for n in 1..100 {
            let essai = if n == 1 { nom.clone() } else { format!("{nom} ({n})") };
            match crate::protocole::chemin_de_sous_dossier(&corbeille, &separateur, &essai) {
                Ok(c) if !dossiers.iter().any(|d| d.chemin == c) => {
                    nouveau = c;
                    break;
                }
                Ok(_) => continue,
                Err(motif) => return QString::from(&motif),
            }
        }
        if nouveau.is_empty() {
            return QString::from("trop de dossiers de ce nom dans la corbeille : videz-la d'abord");
        }
        if magasin.deplacements_en_attente(compte, &ancien, &separateur).unwrap_or(0) > 0 {
            return QString::from("des messages sont en cours de déplacement vers ce dossier ou depuis lui : réessayez quand ils seront arrivés");
        }
        if !self.sessions.contains_key(&compte) {
            return QString::from("ce compte n'est pas connecté");
        }
        self.as_mut().rust_mut().suppressions_dossiers.push((
            compte,
            nouveau.clone(),
            ancien.clone(),
            separateur.clone(),
        ));
        self.as_mut().envoyer(compte, Commande::RenommerDossier { ancien, nouveau, nom, separateur });
        QString::from("")
    }

    pub fn dans_la_corbeille(&self, compte: i32, chemin: &QString) -> bool {
        let dossiers = self.magasin.as_ref().and_then(|m| m.dossiers(compte as i64).ok()).unwrap_or_default();
        let chemin = chemin.to_string();
        let separateur = dossiers.iter().find(|d| d.chemin == chemin).map(|d| d.separateur.clone()).unwrap_or_default();
        dossier_de_role(&dossiers, "Trash").is_some_and(|c| sous_dossier_de(&chemin, &c, &separateur))
    }

    pub fn effacer_dossier(mut self: Pin<&mut Self>, compte: i32, chemin: &QString) -> QString {
        let compte = compte as i64;
        let chemin = chemin.to_string();
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("index indisponible");
        };
        let dossiers = magasin.dossiers(compte).unwrap_or_default();
        let Some(d) = dossiers.iter().find(|d| d.chemin == chemin) else {
            return QString::from(&format!("dossier inconnu : {chemin}"));
        };
        let separateur = d.separateur.clone();
        let Some(corbeille) = dossier_de_role(&dossiers, "Trash") else {
            return QString::from("ce compte n'a pas de corbeille déclarée");
        };
        if !sous_dossier_de(&chemin, &corbeille, &separateur) {
            return QString::from("seul un dossier de la corbeille s'efface pour de bon : supprimez-le d'abord");
        }
        if magasin.deplacements_en_attente(compte, &chemin, &separateur).unwrap_or(0) > 0 {
            return QString::from("des messages sont en cours de déplacement vers ce dossier ou depuis lui : réessayez quand ils seront arrivés");
        }
        if !self.sessions.contains_key(&compte) {
            return QString::from("ce compte n'est pas connecté");
        }
        // Le dossier et ses sous-dossiers, les plus profonds d'abord : un
        // serveur refuse d'effacer un dossier qui en a encore.
        let mut chemins: Vec<String> = dossiers
            .iter()
            .filter(|x| x.chemin == chemin || sous_dossier_de(&x.chemin, &chemin, &separateur))
            .map(|x| x.chemin.clone())
            .collect();
        chemins.sort_by_key(|c| std::cmp::Reverse(c.len()));
        self.as_mut().envoyer(compte, Commande::EffacerDossiers { chemins });
        QString::from("")
    }

    pub fn actualiser(mut self: Pin<&mut Self>) {
        let comptes: Vec<i64> = self
            .magasin
            .as_ref()
            .and_then(|m| m.comptes().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.id)
            .collect();
        let courant = self.courant.clone();
        for compte in comptes {
            // Une veille entière, et non plus la seule arborescence : la
            // boîte de réception d'un compte que l'on ne regarde pas, ou de la
            // boîte de réception unifiée, n'était pas relue — le bouton
            // semblait sans effet (30/10/2026).
            let mut commandes = vec![Commande::Veille];
            if let Some((c, chemin, _)) = courant.as_ref() {
                if *c == compte {
                    commandes.push(Commande::OuvrirDossier(chemin.clone()));
                }
            }
            if self.sessions.contains_key(&compte) {
                for commande in commandes {
                    self.as_mut().envoyer(compte, commande);
                }
            } else if self.identites.contains_key(&compte) {
                self.as_mut().lancer(compte, commandes);
            }
        }
    }

    pub fn reconnecter(mut self: Pin<&mut Self>) {
        let mut comptes: Vec<i64> =
            self.identites.keys().copied().filter(|compte| !self.sessions.contains_key(compte)).collect();
        comptes.sort_unstable();
        let courant = self.courant.clone();
        for compte in comptes {
            // La connexion relit d'elle-même la boîte de réception ; le
            // dossier affiché, s'il est de ce compte, suit.
            let commandes = match courant.as_ref() {
                Some((c, chemin, _)) if *c == compte => vec![Commande::OuvrirDossier(chemin.clone())],
                _ => Vec::new(),
            };
            self.as_mut().lancer(compte, commandes);
        }
    }

    pub fn marquer_erreur(mut self: Pin<&mut Self>, compte: i32, motif: &QString) {
        let compte = compte as i64;
        // Une session ouverte entre-temps l'emporte : le compte est prêt.
        if self.sessions.contains_key(&compte) {
            return;
        }
        {
            let mut noyau = self.as_mut().rust_mut();
            noyau.etats.insert(compte, Etat::Erreur);
            noyau.motifs.insert(compte, motif.to_string());
        }
        self.as_mut().reviser();
    }

    pub fn preparer(self: Pin<&mut Self>, uid: i32, mode: &QString, jeton: &QString, adresses: &QString) -> bool {
        let Some((compte, chemin, _)) = self.courant.clone() else {
            return false;
        };
        self.preparer_dans(compte as i32, &QString::from(&chemin), uid, mode, jeton, adresses)
    }

    pub fn preparer_dans(
        mut self: Pin<&mut Self>,
        compte: i32,
        chemin: &QString,
        uid: i32,
        mode: &QString,
        jeton: &QString,
        adresses: &QString,
    ) -> bool {
        let (compte, chemin) = (compte as i64, chemin.to_string());
        let autres: Vec<String> = serde_json::from_str(&adresses.to_string()).unwrap_or_default();
        let commande =
            Commande::Preparer { chemin, uid: uid as u32, mode: mode.to_string(), jeton: jeton.to_string(), autres };
        self.as_mut().envoyer(compte, commande)
    }

    /// Lit la rédaction transmise par l'interface ; `None` (et l'erreur posée)
    /// si le JSON est illisible.
    fn lire_redaction(mut self: Pin<&mut Self>, redaction: &QString) -> Option<Redaction> {
        match serde_json::from_str::<Redaction>(&redaction.to_string()) {
            Ok(r) => Some(r),
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("rédaction illisible : {e}")));
                None
            }
        }
    }

    pub fn importer_signature(mut self: Pin<&mut Self>, adresse: &QString, url: &QString) -> QString {
        let Some(fichier) = QUrl::from(url).to_local_file().map(|c| PathBuf::from(c.to_string())) else {
            self.as_mut().set_erreur(QString::from("fichier de signature introuvable"));
            return QString::from("");
        };
        let dossier = dossier_signatures(&self.profil).join(crate::signature::nom_de_dossier(&adresse.to_string()));
        match crate::signature::importer(&fichier, &dossier, &serie_signature()) {
            Ok(html) => QString::from(&html),
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("import de la signature : {e}")));
                QString::from("")
            }
        }
    }

    pub fn rapatrier_images_signature(&self, adresse: &QString, html: &QString) -> QString {
        let dossier = dossier_signatures(&self.profil).join(crate::signature::nom_de_dossier(&adresse.to_string()));
        QString::from(&crate::signature::rapatrier_distantes(&html.to_string(), &dossier, &serie_signature()))
    }

    pub fn image_signature(mut self: Pin<&mut Self>, adresse: &QString, url: &QString) -> QString {
        let Some(source) = QUrl::from(url).to_local_file().map(|c| PathBuf::from(c.to_string())) else {
            self.as_mut().set_erreur(QString::from("image introuvable"));
            return QString::from("");
        };
        let dossier = dossier_signatures(&self.profil).join(crate::signature::nom_de_dossier(&adresse.to_string()));
        match crate::signature::copier_image(&source, &dossier, &serie_signature()) {
            Ok(copie) => QString::from(&crate::rendu::url_fichier(&copie)),
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&e));
                QString::from("")
            }
        }
    }

    pub fn envoyer_message(mut self: Pin<&mut Self>, compte: i32, redaction: &QString) -> bool {
        let compte = compte as i64;
        let Some(redaction) = self.as_mut().lire_redaction(redaction) else {
            return false;
        };
        let Some(identifiants) = self.identites.get(&compte).cloned() else {
            self.as_mut().set_erreur(QString::from("ce compte n'est pas connecté"));
            return false;
        };
        self.as_mut().envoyer(compte, Commande::Envoyer { redaction, identifiants })
    }

    pub fn enregistrer_brouillon(mut self: Pin<&mut Self>, compte: i32, redaction: &QString) -> bool {
        let Some(redaction) = self.as_mut().lire_redaction(redaction) else {
            return false;
        };
        self.as_mut().envoyer(compte as i64, Commande::Brouillon { redaction })
    }

    pub fn garder_redaction(mut self: Pin<&mut Self>, id: &QString, etat: &QString) -> bool {
        if self.profil.is_empty() {
            return false;
        }
        let garde = crate::garde::Garde::du_profil(&self.profil);
        match garde.garder(&id.to_string(), &etat.to_string(), &dossier_pieces(&self.profil)) {
            Ok(()) => true,
            Err(e) => {
                self.as_mut().set_erreur(QString::from(&format!("rédaction gardée sur le poste : {e}")));
                false
            }
        }
    }

    pub fn oublier_redaction_gardee(&self, id: &QString) {
        if !self.profil.is_empty() {
            crate::garde::Garde::du_profil(&self.profil).oublier(&id.to_string());
        }
    }

    pub fn activite_en_cours(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("");
        };
        let comptes = magasin.comptes().unwrap_or_default();
        let phrases: Vec<String> = crate::activite::en_cours()
            .iter()
            .filter_map(|a| {
                let adresse = &comptes.iter().find(|c| c.id == a.compte)?.adresse;
                Some(crate::activite::phrase(a, adresse, a.debut.elapsed().as_secs_f64()))
            })
            .collect();
        QString::from(&match phrases.len() {
            0 => String::new(),
            1 => phrases[0].clone(),
            2 => format!("{} — et un autre compte", phrases[0]),
            n => format!("{} — et {} autres comptes", phrases[0], n - 1),
        })
    }

    pub fn recherche_approchee(&self) -> bool {
        self.recherche_approchee.load(Ordering::SeqCst)
    }

    pub fn redactions_gardees(&self) -> QString {
        if self.profil.is_empty() {
            return QString::from("[]");
        }
        let liste = crate::garde::Garde::du_profil(&self.profil).lister();
        QString::from(&serde_json::Value::Array(liste).to_string())
    }

    pub fn pieces_modifiees(&self) -> QString {
        if self.profil.is_empty() {
            return QString::from("[]");
        }
        QString::from(&crate::pieces_ouvertes::modifiees(&dossier_pieces(&self.profil)).to_string())
    }

    pub fn sortir_piece_modifiee(&self, chemin: &QString, url: &QString) -> QString {
        if self.profil.is_empty() {
            return QString::from("aucun profil ouvert");
        }
        let texte = url.to_string();
        let destination = if texte.starts_with("file:") {
            QUrl::from(url).to_local_file().map(|c| c.to_string()).unwrap_or_default()
        } else {
            texte
        };
        if destination.is_empty() {
            return QString::from("emplacement non reconnu");
        }
        let issue = crate::pieces_ouvertes::sortir(
            &dossier_pieces(&self.profil),
            Path::new(&chemin.to_string()),
            Path::new(&destination),
        );
        QString::from(&issue.err().unwrap_or_default())
    }

    pub fn abandonner_piece_modifiee(&self, chemin: &QString) -> QString {
        if self.profil.is_empty() {
            return QString::from("aucun profil ouvert");
        }
        let issue = crate::pieces_ouvertes::abandonner(&dossier_pieces(&self.profil), Path::new(&chemin.to_string()));
        QString::from(&issue.err().unwrap_or_default())
    }

    pub fn decrire_fichier(&self, url: &QString) -> QString {
        let texte = url.to_string();
        let chemin = if texte.starts_with("file:") {
            QUrl::from(url).to_local_file().map(|c| c.to_string()).unwrap_or_default()
        } else {
            texte
        };
        let Ok(meta) = std::fs::metadata(&chemin) else {
            return QString::from("");
        };
        if !meta.is_file() {
            return QString::from("");
        }
        let nom = Path::new(&chemin).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // `risquee` : la rédaction ne l'ouvre pas, comme à la lecture.
        QString::from(&format!(
            r#"{{"chemin":{},"nom":{},"taille":{},"risquee":{}}}"#,
            texte_json(&chemin),
            texte_json(&nom),
            meta.len(),
            crate::index::ouverture_risquee(&nom)
        ))
    }

    pub fn non_lus_receptions(&self) -> i32 {
        self.magasin.as_ref().and_then(|m| m.non_lus_receptions().ok()).unwrap_or(0) as i32
    }

    pub fn boites_de_reception(&self) -> QString {
        let Some(magasin) = self.magasin.as_ref() else {
            return QString::from("[]");
        };
        QString::from(&json_trouves(
            &magasin.boites_de_reception(UNIFIEE_MAX).unwrap_or_default(),
            &partagees_par_compte(magasin),
        ))
    }

    pub fn dossier_images_collees(&self) -> QString {
        let dossier = dossier_images_collees(&self.profil);
        let _ = std::fs::create_dir_all(&dossier);
        QString::from(&dossier.to_string_lossy().into_owned())
    }

    pub fn dossier_pieces_collees(&self) -> QString {
        let dossier = dossier_pieces(&self.profil).join("collees");
        let _ = std::fs::create_dir_all(&dossier);
        QString::from(&dossier.to_string_lossy().into_owned())
    }

    pub fn importer_image(&self, url: &QString) -> QString {
        QString::from(&importer_image(&self.profil, &url.to_string()).unwrap_or_default())
    }

    pub fn adresses_connues(&self, filtre: &QString) -> QString {
        let contacts = self.magasin.as_ref().and_then(|m| m.contacts(&filtre.to_string(), 8).ok()).unwrap_or_default();
        let lignes: Vec<String> = contacts
            .iter()
            .map(|(nom, adresse)| format!(r#"{{"nom":{},"adresse":{}}}"#, texte_json(nom), texte_json(adresse)))
            .collect();
        QString::from(&format!("[{}]", lignes.join(",")))
    }

    pub fn role_courant(&self) -> QString {
        let role = match (&self.courant, &self.magasin) {
            (Some((compte, chemin, id)), Some(m)) => role_du_dossier(m, *compte, chemin, *id),
            _ => String::new(),
        };
        QString::from(&role)
    }

    // ----------------------------------------------------------------- privé

    fn etat(&self, compte: i64) -> Etat {
        self.etats.get(&compte).copied().unwrap_or(Etat::HorsLigne)
    }

    fn reviser(mut self: Pin<&mut Self>) {
        let suivante = self.revision.wrapping_add(1);
        self.as_mut().set_revision(suivante);
        self.as_mut().verifier_catalogues();
    }

    /// Fait augmenter `revision_categories` si un catalogue rangé a changé —
    /// relu par un fil de compte, ou changé ici.
    fn verifier_catalogues(mut self: Pin<&mut Self>) {
        use std::hash::{Hash, Hasher};
        let Some(valeurs) = self.magasin.as_ref().and_then(|m| m.tous_les_catalogues().ok()) else {
            return;
        };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        valeurs.hash(&mut h);
        let empreinte = h.finish();
        if empreinte != self.empreinte_catalogues {
            self.as_mut().rust_mut().empreinte_catalogues = empreinte;
            let suivante = self.revision_categories.wrapping_add(1);
            self.as_mut().set_revision_categories(suivante);
        }
    }

    fn poser_courant(mut self: Pin<&mut Self>, courant: Option<(i64, String, i64)>) {
        let (compte, chemin) = match &courant {
            Some((c, chemin, _)) => (*c as i32, QString::from(chemin)),
            None => (0, QString::from("")),
        };
        self.as_mut().rust_mut().courant = courant;
        self.as_mut().set_compte_courant(compte);
        self.as_mut().set_dossier_courant(chemin);
    }

    fn demander_piece(
        self: Pin<&mut Self>,
        uid: i32,
        indice: i32,
        destination: Option<PathBuf>,
        joindre: bool,
    ) -> bool {
        let courant = self.courant.clone();
        self.demander_piece_dans(courant, uid, indice, destination, joindre)
    }

    /// Une pièce jointe d'un message du dossier `designe` (compte, chemin,
    /// identifiant dans l'index).
    fn demander_piece_dans(
        mut self: Pin<&mut Self>,
        designe: Option<(i64, String, i64)>,
        uid: i32,
        indice: i32,
        destination: Option<PathBuf>,
        joindre: bool,
    ) -> bool {
        if uid <= 0 || indice < 0 {
            return false;
        }
        let Some((compte, chemin, dossier)) = designe else {
            return false;
        };
        let (uid, indice) = (uid as u32, indice as usize);
        // Pièce d'un message gardé sur le poste : écrite sans réseau, et hors
        // du fil de l'interface — la lecture du message, son décodage et
        // l'écriture, sur un partage réseau parfois, la figeaient (0.6.6).
        let garde = self.magasin.as_ref().and_then(|m| m.garde_sur_le_poste(dossier, uid).ok().flatten());
        if let Some((id, _)) = garde {
            let ouvrir = destination.is_none() && !joindre;
            let travail = dossier_travail_piece(&self.profil, compte, uid, indice, joindre);
            let profil = self.profil.clone();
            let fil = self.qt_thread();
            let demande =
                PieceDuPoste { compte, chemin: chemin.clone(), uid, indice, destination: destination.clone(), joindre };
            let lancement = thread::Builder::new().name("mmail-piece".into()).spawn(move || {
                let issue = Cache::du_profil(&profil)
                    .lire(id)
                    .map(|octets| ecrire_piece_de(&octets, indice, demande.destination.clone(), &travail, ouvrir));
                let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| boite.piece_du_poste(demande, issue));
            });
            if lancement.is_ok() {
                return true;
            }
        }
        self.as_mut().envoyer(compte, Commande::Piece { chemin, uid, indice, destination, joindre })
    }

    /// Fin, sur le fil Qt, de l'écriture d'une pièce d'un message gardé sur le
    /// poste. Si son fichier manquait, le fil du compte la relit sur le serveur.
    fn piece_du_poste(mut self: Pin<&mut Self>, d: PieceDuPoste, issue: Option<Result<PathBuf, String>>) {
        let ouvrir = d.destination.is_none() && !d.joindre;
        match issue {
            Some(Ok(fichier)) => self.as_mut().recevoir(d.compte, Issue::Piece { fichier, ouvrir, joindre: d.joindre }),
            Some(Err(m)) => self.as_mut().set_erreur(QString::from(&format!("pièce jointe : {m}"))),
            None => {
                let PieceDuPoste { compte, chemin, uid, indice, destination, joindre } = d;
                self.as_mut().envoyer(compte, Commande::Piece { chemin, uid, indice, destination, joindre });
            }
        }
    }

    fn demander(mut self: Pin<&mut Self>, uid: i32, brut: bool, distantes: bool) -> bool {
        if uid <= 0 {
            return false;
        }
        let Some((compte, chemin, dossier)) = self.courant.clone() else {
            return false;
        };
        let uid = uid as u32;
        // Un autre message : le marquage différé du précédent n'a plus cours.
        // Le même (ses images distantes) le garde.
        if self.lu_differe.as_ref().is_some_and(|d| d.uid != uid || d.dossier != dossier) {
            self.as_mut().rust_mut().lu_differe = None;
        }
        let numero = AFFICHAGE.fetch_add(1, Ordering::SeqCst) + 1;
        // Un message gardé sur le poste s'affiche sans réseau — sauf pour en
        // télécharger les images distantes, que le fil du compte va chercher.
        let en_ligne = self.sessions.contains_key(&compte);
        if !(distantes && en_ligne) {
            let garde = self.magasin.as_ref().and_then(|m| m.garde_sur_le_poste(dossier, uid).ok().flatten());
            if let Some((id, lu)) = garde {
                // Lecture, analyse, assainissement et images hors du fil de
                // l'interface : sur une lettre d'information chargée, ils
                // figeaient la fenêtre à chaque message parcouru.
                let profil = self.profil.clone();
                let fil = self.qt_thread();
                let local = Local { compte, chemin: chemin.clone(), dossier, uid, lu, brut, en_ligne };
                let reprise = self.magasin.as_ref().is_some_and(|m| dossier_de_reprise(m, compte, &chemin, dossier));
                let lancement = thread::Builder::new().name("mmail-affichage".into()).spawn(move || {
                    let preparation = Cache::du_profil(&profil).lire(id).and_then(|octets| {
                        let atelier = dossier_affichage(&profil);
                        rendre_si_actuel(numero, &octets, brut, distantes, compte, &atelier, !lu, reprise)
                    });
                    if AFFICHAGE.load(Ordering::SeqCst) == numero {
                        let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| {
                            boite.afficher_du_poste(local, preparation, numero, distantes);
                        });
                    }
                });
                if lancement.is_ok() {
                    return true;
                }
            }
        }
        self.as_mut().envoyer(compte, Commande::Corps { chemin, uid, brut, distantes, numero })
    }

    /// Fin, sur le fil Qt, de l'affichage d'un message gardé sur le poste. Si
    /// son fichier manquait, le fil du compte le relit sur le serveur.
    fn afficher_du_poste(mut self: Pin<&mut Self>, l: Local, preparation: Option<Lu>, numero: u64, distantes: bool) {
        let Some(preparation) = preparation else {
            let Local { compte, chemin, uid, brut, .. } = l;
            self.as_mut().envoyer(compte, Commande::Corps { chemin, uid, brut, distantes, numero });
            return;
        };
        if let Some(magasin) = self.magasin.as_ref() {
            let _ = magasin.poser_pieces(l.dossier, l.uid, preparation.pieces != "[]");
        }
        // Le marquage « lu » part au serveur s'il est joignable ; hors
        // connexion, le message reste non lu.
        let non_lu = !l.brut && !l.lu && l.en_ligne;
        self.as_mut()
            .recevoir(l.compte, Issue::Corps { chemin: l.chemin, uid: l.uid, lu: preparation, non_lu, numero });
    }

    /// Lance le fil de travail d'un compte, avec des commandes à traiter dès la
    /// connexion ouverte.
    fn lancer(mut self: Pin<&mut Self>, compte: i64, commandes: Vec<Commande>) -> bool {
        let Some(identifiants) = self.identites.get(&compte).cloned() else {
            return false;
        };
        self.as_mut().fermer_session(compte);

        let generation = self.generation + 1;
        // La connexion, et les seules commandes qui comptent : les autres ne
        // le décomptent jamais, et l'indicateur d'activité tournait sans fin
        // (revue du 19/10, n° 13).
        let attente = Arc::new(AtomicUsize::new(1 + commandes.iter().filter(|c| c.comptee()).count()));
        let (envoi, reception) = mpsc::channel();
        for commande in commandes {
            let _ = envoi.send(commande);
        }
        let travail = Travail {
            fil: Destinataire::Qt(self.qt_thread()),
            compte,
            generation,
            attente: attente.clone(),
            atelier: atelier(&self.profil),
            profil: self.profil.clone(),
        };
        let lancement = thread::Builder::new()
            .name(format!("mmail-imap-{compte}"))
            .spawn(move || travail.executer(identifiants, reception));
        if let Err(e) = lancement {
            self.as_mut().set_erreur(QString::from(&format!("fil de travail : {e}")));
            return false;
        }
        {
            let mut noyau = self.as_mut().rust_mut();
            noyau.generation = generation;
            noyau.sessions.insert(compte, Session { envoi, attente, generation });
            noyau.etats.insert(compte, Etat::Connexion);
        }
        self.as_mut().set_erreur(QString::from(""));
        self.as_mut().rafraichir_occupe();
        self.as_mut().reviser();
        true
    }

    fn envoyer(mut self: Pin<&mut Self>, compte: i64, commande: Commande) -> bool {
        if !self.sessions.contains_key(&compte) {
            // Session tombée, identifiants connus : on la rouvre, la commande
            // attendra la connexion.
            if self.identites.contains_key(&compte) {
                return self.as_mut().lancer(compte, vec![commande]);
            }
            self.as_mut().set_erreur(QString::from("ce compte n'est pas connecté"));
            return false;
        }
        let refusee = {
            let session = &self.sessions[&compte];
            let comptee = commande.comptee();
            if comptee {
                session.attente.fetch_add(1, Ordering::SeqCst);
            }
            match session.envoi.send(commande) {
                Ok(()) => None,
                Err(mpsc::SendError(commande)) => {
                    if comptee {
                        session.attente.fetch_sub(1, Ordering::SeqCst);
                    }
                    Some(commande)
                }
            }
        };
        if let Some(commande) = refusee {
            // Le fil du compte s'est arrêté sans rendre son issue : on le
            // relance, la commande attendra la connexion au lieu d'être perdue.
            self.as_mut().rust_mut().sessions.remove(&compte);
            if self.identites.contains_key(&compte) {
                return self.as_mut().lancer(compte, vec![commande]);
            }
            self.as_mut().set_erreur(QString::from("la session du compte s'est fermée"));
            self.as_mut().rafraichir_occupe();
            return false;
        }
        self.as_mut().rafraichir_occupe();
        true
    }

    /// Lâche la session d'un compte sans l'attendre. Son fil s'arrête de
    /// lui-même dès qu'il constate la fermeture du canal ; ce qu'il rendrait
    /// d'ici là porte une génération périmée et sera ignoré.
    fn fermer_session(mut self: Pin<&mut Self>, compte: i64) {
        self.as_mut().rust_mut().sessions.remove(&compte);
    }

    /// `rechercheInachevee`, avec le nom lisible du dossier.
    fn signaler_inachevee(self: Pin<&mut Self>, compte: i64, chemin: &str, texte: &str, motif: &str) {
        let separateur = self
            .magasin
            .as_ref()
            .and_then(|m| m.dossiers(compte).ok())
            .and_then(|d| d.into_iter().find(|d| d.chemin == chemin).map(|d| d.separateur))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/".into());
        let mut noms = segments_du_chemin(chemin, &separateur);
        if noms.first().is_some_and(|n| n.eq_ignore_ascii_case("INBOX")) {
            noms[0] = "Boîte de réception".into();
        }
        self.recherche_inachevee(
            compte as i32,
            &QString::from(chemin),
            &QString::from(&noms.join(" › ")),
            &QString::from(texte),
            &QString::from(motif),
        );
    }

    fn rafraichir_occupe(mut self: Pin<&mut Self>) {
        let occupe = self.sessions.values().any(|s| s.attente.load(Ordering::SeqCst) > 0);
        self.as_mut().set_occupe(occupe);
    }

    fn rafraichir_attente(mut self: Pin<&mut Self>) {
        let attente = self.magasin.as_ref().and_then(|m| m.nombre_operations().ok()).unwrap_or(0) as i32;
        self.as_mut().set_en_attente(attente);
    }

    /// Applique sur le fil Qt ce que le fil de travail d'un compte a rendu.
    fn recevoir(mut self: Pin<&mut Self>, compte: i64, issue: Issue) {
        self.as_mut().conserver_jetons();
        let compte_qt = compte as i32;
        match issue {
            Issue::Precharge { .. } => {}
            Issue::Connecte => {
                let adresse = self.identites.get(&compte).map(|i| i.utilisateur.clone()).unwrap_or_default();
                {
                    let mut noyau = self.as_mut().rust_mut();
                    noyau.etats.insert(compte, Etat::Pret);
                    noyau.nouveaux.remove(&compte);
                    noyau.authentifies.insert(compte);
                }
                // Ce compte peut être la source ou la cible de déplacements
                // interrompus : chaque session connectée reprend les siens.
                let identites = self.identites.clone();
                let connectes: Vec<i64> =
                    self.sessions.keys().copied().filter(|c| *c == compte || self.etat(*c) == Etat::Pret).collect();
                for c in connectes {
                    self.as_mut().envoyer(c, Commande::Reprendre(identites.clone()));
                }
                self.as_mut().relancer_filtres_differes();
                self.as_mut().set_erreur(QString::from(""));
                self.as_mut().reviser();
                self.as_mut().connecte(compte_qt, &QString::from(&adresse));
            }
            Issue::Arborescence => {
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                // La boîte de réception, relue en fond : les filtres voient
                // les arrivées.
                self.as_mut().filtrer(compte, "INBOX", false);
            }
            Issue::Dossier { chemin, veille } => {
                self.as_mut().reviser();
                self.as_mut().dossier_ouvert(compte_qt, &QString::from(&chemin), veille);
                if chemin == "INBOX" {
                    self.as_mut().filtrer(compte, "INBOX", false);
                }
            }
            Issue::Corps { chemin, uid, lu, non_lu, numero } => {
                let chemin_qt = QString::from(&chemin);
                // Numéro 0 : la fenêtre d'un message, qui le marque elle-même.
                if non_lu && numero != 0 {
                    // Les compteurs de l'arborescence, et la seule ligne du
                    // message : relire la liste entière ralentissait le passage
                    // d'un message à l'autre.
                    let dossier = self.magasin.as_ref().and_then(|m| m.dossier_id(compte, &chemin).ok());
                    match (dossier, self.delai_lu) {
                        (Some(dossier), 0) => {
                            self.as_mut().marquer_lu_a_l_affichage(compte, chemin, dossier, uid, numero)
                        }
                        // Après un délai : l'interface en rappelle la fin.
                        (Some(dossier), secondes) if secondes > 0 => {
                            self.as_mut().rust_mut().lu_differe =
                                Some(LuDiffere { compte, chemin, dossier, uid, numero });
                            self.as_mut().marquage_lu_differe(uid as i32, secondes);
                        }
                        // Jamais : à la main seulement.
                        _ => {}
                    }
                }
                self.as_mut().corps_recu(
                    uid as i32,
                    &QString::from(&lu.texte),
                    lu.brut,
                    lu.html,
                    lu.bloquees as i32,
                    &QString::from(&lu.pieces),
                    &QString::from(&lu.confirmation),
                    &QString::from(&lu.entete),
                    compte_qt,
                    &chemin_qt,
                );
                let invitation =
                    lu.invitation.as_ref().map(|e| self.as_mut().decrire_invitation(compte, e)).unwrap_or_default();
                self.as_mut().invitation_recue(uid as i32, &QString::from(&invitation));
            }
            Issue::Programme { jeton, echeance } => {
                self.as_mut().reviser();
                self.as_mut().programme(&QString::from(&jeton), &QString::from(&echeance.to_string()));
            }
            Issue::DifferesEnvoyes { nombre, erreurs } => {
                self.as_mut().reviser();
                self.as_mut().differes_envoyes(nombre as i32, &QString::from(&erreurs));
            }
            Issue::Piece { fichier, ouvrir, joindre } => {
                let chemin = QString::from(fichier.to_string_lossy().as_ref());
                let url = QUrl::from_local_file(&chemin).to_qstring();
                if joindre {
                    self.as_mut().piece_a_joindre(&url);
                } else {
                    self.as_mut().piece_ecrite(&url, &chemin, ouvrir);
                }
            }
            Issue::MessagesAJoindre { jeton, fichiers, erreurs } => {
                let urls: Vec<String> = fichiers
                    .iter()
                    .map(|f| {
                        QUrl::from_local_file(&QString::from(f.to_string_lossy().as_ref())).to_qstring().to_string()
                    })
                    .collect();
                let urls = serde_json::to_string(&urls).unwrap_or_else(|_| "[]".into());
                self.as_mut().messages_a_joindre(
                    &QString::from(&jeton),
                    &QString::from(&urls),
                    &QString::from(&erreurs.join(" ; ")),
                );
            }
            Issue::Marque { discret } => {
                self.as_mut().reviser();
                if !discret {
                    self.as_mut().drapeaux_modifies();
                }
            }
            Issue::Regles { envoyes, ecritures, refus, erreur, a_autoriser } => {
                let mut parties = Vec::new();
                if let Some(erreur) = erreur {
                    parties.push(format!("règles d'Outlook non mises à jour : {erreur}"));
                } else if a_autoriser {
                    parties.push(
                        "pour envoyer des filtres à Outlook, autorisez MMail à modifier les réglages de la boîte"
                            .to_string(),
                    );
                } else if ecritures > 0 {
                    parties.push(if envoyes == 0 {
                        "règles de MMail retirées d'Outlook".to_string()
                    } else {
                        format!("{envoyes} filtre(s) dans les règles d'Outlook")
                    });
                }
                for (nom, raison) in refus {
                    parties.push(format!("« {nom} » reste appliqué par MMail seul : {raison}"));
                }
                self.as_mut().regles_outlook(compte_qt, &QString::from(&parties.join(" ; ")), a_autoriser);
            }
            Issue::Absence { ecrite, lue } => {
                let (json, message, a_autoriser) = match lue {
                    Ok(absence) => (serde_json::to_string(&absence).unwrap_or_default(), String::new(), false),
                    Err((message, a_autoriser)) => (String::new(), message, a_autoriser),
                };
                self.as_mut().absence_recue(
                    compte_qt,
                    &QString::from(&json),
                    &QString::from(&message),
                    a_autoriser,
                    ecrite,
                );
            }
            Issue::Deplace { cible, chemin_cible, rapport, annulation } => {
                self.as_mut().apres_deplacement(compte, cible, &chemin_cible);
                let erreurs = rapport.erreurs.join("\n");
                if !erreurs.is_empty() {
                    self.as_mut().set_erreur(QString::from(&erreurs));
                }
                let annulable = annulation.is_some();
                if let Some(annulation) = annulation {
                    self.as_mut().retenir_annulation(Geste::Messages(annulation));
                }
                self.as_mut().deplacement_termine(rapport.deplaces as i32, &QString::from(&erreurs), annulable);
            }
            Issue::Rapatrie { cible, chemin_cible, rapport } => {
                self.as_mut().apres_deplacement(compte, cible, &chemin_cible);
                let erreurs = rapport.erreurs.join("\n");
                if !erreurs.is_empty() {
                    self.as_mut().set_erreur(QString::from(&erreurs));
                }
                self.as_mut().annulation_terminee(
                    rapport.deplaces as i32,
                    rapport.absents as i32,
                    &QString::from(&erreurs),
                );
            }
            Issue::DeplacementEchoue { message } => {
                // Le message d'erreur arrive par l'échec qui suit, ou par celui
                // de la connexion : ici, seulement de quoi rendre les lignes.
                self.as_mut().deplacement_termine(0, &QString::from(&message), false);
            }
            Issue::RecherchePartout { chemin, texte, uids, restants, inacheve } => {
                if let Some(motif) = inacheve {
                    self.as_mut().signaler_inachevee(compte, &chemin, &texte, &motif);
                }
                let uids: Vec<String> = uids.iter().map(u32::to_string).collect();
                self.as_mut().resultats_partout(
                    compte_qt,
                    &QString::from(&chemin),
                    &QString::from(&texte),
                    &QString::from(&uids.join(",")),
                    restants as i32,
                );
            }
            Issue::Recherche { chemin, texte, uids, inacheve } => {
                let uids: Vec<String> = uids.iter().map(u32::to_string).collect();
                self.as_mut().resultats_serveur(
                    compte_qt,
                    &QString::from(&chemin),
                    &QString::from(&texte),
                    &QString::from(&uids.join(",")),
                );
                if let Some(motif) = inacheve {
                    self.as_mut().signaler_inachevee(compte, &chemin, &texte, &motif);
                }
            }
            Issue::MarquageAbandonne { chemin } => {
                if let Some(magasin) = self.magasin.as_ref() {
                    if let Ok(id) = magasin.dossier_id(compte, &chemin) {
                        let _ = magasin.oublier_modseq(id);
                    }
                }
            }
            Issue::Prepare { jeton, contenu } => {
                self.as_mut().preparation(&QString::from(&jeton), &QString::from(&contenu));
            }
            Issue::Envoye { jeton, avertissement } => {
                // « Éléments envoyés » et l'original (répondu) ont changé.
                self.as_mut().reviser();
                self.as_mut().envoye(&QString::from(&jeton), &QString::from(&avertissement));
            }
            Issue::Parti { redaction, erreur: Some(message), hors_connexion, .. } => {
                let jeton = QString::from(&redaction.jeton);
                if hors_connexion {
                    self.as_mut().envoi_en_attente(&jeton, &QString::from(&message));
                } else {
                    self.as_mut().echec_redaction(&jeton, &QString::from(&message));
                }
            }
            Issue::Parti { redaction, copie, erreur: None, .. } => {
                // La suite passe par le fil du compte, rouvert au besoin.
                let jeton = redaction.jeton.clone();
                if !self.as_mut().envoyer(compte, Commande::ApresEnvoi { redaction, copie }) {
                    let avertissement = "compte hors ligne : pas de copie dans les éléments envoyés";
                    self.as_mut().envoye(&QString::from(&jeton), &QString::from(avertissement));
                }
            }
            Issue::BrouillonEnregistre { jeton, uid, compte, chemin } => {
                self.as_mut().reviser();
                self.as_mut().brouillon_enregistre(
                    &QString::from(&jeton),
                    uid as i32,
                    compte as i32,
                    &QString::from(&chemin),
                );
            }
            Issue::EchecRedaction { jeton, message } => {
                self.as_mut().echec_redaction(&QString::from(&jeton), &QString::from(&message));
            }
            Issue::EnvoiEnAttente { jeton, message } => {
                self.as_mut().envoi_en_attente(&QString::from(&jeton), &QString::from(&message));
            }
            Issue::Vide { nombre } => {
                // Le fil a déjà relu l'arborescence : les compteurs des dossiers
                // vidés sont à jour dans l'index, il ne reste qu'à rafraîchir.
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                self.as_mut().corbeilles_videes(nombre as i32);
            }
            Issue::Efface { chemin, nombre, erreur } => {
                // Comme pour un vidage : le fil a retiré les messages de
                // l'index et relu les compteurs.
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                self.as_mut().messages_effaces(
                    compte_qt,
                    &QString::from(&chemin),
                    nombre as i32,
                    &QString::from(&erreur),
                );
            }
            Issue::PurgePreparee { chemin, numero, validite, uids, erreur } => {
                if numero == self.purge_numero {
                    let nombre = if erreur.is_empty() { uids.len() as i32 } else { -1 };
                    if erreur.is_empty() {
                        self.as_mut().rust_mut().purge =
                            Some(PurgePrete { compte, chemin: chemin.clone(), validite, uids });
                    }
                    self.as_mut().purge_preparee(compte_qt, &QString::from(&chemin), nombre, &QString::from(&erreur));
                }
            }
            Issue::DossierCree { parent, chemin, nom } => {
                // Déplié, le parent montre le dossier qu'on vient de créer.
                if let Some(magasin) = self.magasin.as_ref() {
                    if let Ok(id) = magasin.dossier_id(compte, &parent) {
                        let _ = magasin.replier_dossier(id, false);
                    }
                }
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                self.as_mut().dossier_cree(compte_qt, &QString::from(&chemin), &QString::from(&nom));
            }
            Issue::DossierRenomme { ancien, nouveau, nom, separateur } => {
                // « Supprimer le dossier » fait (0.8.5) : Ctrl+Z le remettra.
                let attendue = self
                    .suppressions_dossiers
                    .iter()
                    .position(|(c, dans, origine, _)| *c == compte && *dans == nouveau && *origine == ancien);
                if let Some(i) = attendue {
                    let (_, dans_corbeille, origine, sep) = self.as_mut().rust_mut().suppressions_dossiers.remove(i);
                    self.as_mut().retenir_annulation(Geste::Dossier {
                        compte,
                        dans_corbeille,
                        origine,
                        separateur: sep,
                    });
                }
                // Le dossier affiché, s'il était l'un des renommés, suit.
                if self.compte_courant as i64 == compte {
                    let courant = self.dossier_courant.to_string();
                    if let Some(chemin) =
                        crate::protocole::chemin_apres_renommage(&courant, &ancien, &nouveau, &separateur)
                    {
                        self.as_mut().set_dossier_courant(QString::from(&chemin));
                    }
                }
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                self.as_mut().dossier_renomme(
                    compte_qt,
                    &QString::from(&ancien),
                    &QString::from(&nouveau),
                    &QString::from(&nom),
                );
            }
            Issue::Repris { rapport } => {
                // Les cibles ont reçu des messages : leurs compteurs aussi.
                let connectes: Vec<i64> = self.sessions.keys().copied().filter(|c| *c != compte).collect();
                for c in connectes {
                    self.as_mut().envoyer(c, Commande::Arborescence);
                }
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                if !rapport.erreurs.is_empty() {
                    let message = format!("reprise des déplacements : {}", rapport.erreurs.join("\n"));
                    self.as_mut().set_erreur(QString::from(&message));
                }
            }
            Issue::Echec { etape, message, session_perdue } => {
                if session_perdue {
                    let nouveau = self.nouveaux.contains(&compte);
                    {
                        let mut noyau = self.as_mut().rust_mut();
                        noyau.sessions.remove(&compte);
                        noyau.etats.insert(compte, Etat::Erreur);
                        noyau.motifs.insert(compte, format!("{etape} — {message}"));
                    }
                    if nouveau && (etape == "connexion" || etape == "identifiants") {
                        // Un compte dont la toute première connexion échoue
                        // n'a rien à faire dans le profil.
                        {
                            let mut noyau = self.as_mut().rust_mut();
                            noyau.nouveaux.remove(&compte);
                            noyau.identites.remove(&compte);
                            noyau.etats.remove(&compte);
                        }
                        if let Some(magasin) = self.magasin.as_ref() {
                            let _ = magasin.retirer_compte(compte);
                        }
                    }
                    if etape == "identifiants" {
                        self.as_mut().rust_mut().identites.remove(&compte);
                    }
                }
                self.as_mut().rafraichir_attente();
                self.as_mut().reviser();
                let message = QString::from(&message);
                self.as_mut().set_erreur(message.clone());
                self.as_mut().echec(compte_qt, &QString::from(etape), &message);
            }
        }
        self.as_mut().rafraichir_occupe();
    }
}

/// Dossier des copies de travail des déplacements, à côté de l'index.
fn atelier(profil: &str) -> PathBuf {
    Path::new(profil).parent().map(|p| p.join("operations")).unwrap_or_else(|| PathBuf::from("operations"))
}

/// Dossier de travail des pièces jointes ouvertes, à côté de l'index. Vidé à
/// chaque ouverture du profil.
/// Écriture dans un agenda, faite sur un fil à part (cf. `lancer_ecriture`).
type TravailAgenda = Box<dyn FnOnce(&crate::caldav::Acces, &crate::magasin::AgendaLocal) -> Result<(), String> + Send>;

/// Écriture dans un agenda choisi après relecture de ceux de la boîte (cf.
/// `lancer_pour_compte`).
type TravailCompte = Box<dyn FnOnce(&crate::caldav::Acces, &Magasin) -> Result<(), String> + Send>;

/// Travail d'une écriture dans les carnets (cf. `lancer_contacts`) : rend le
/// compte rendu, ou le motif de l'échec et s'il vient d'un conflit.
type TravailContacts = Box<dyn FnOnce(&Magasin, &HashMap<i64, Identifiants>) -> Result<String, (String, bool)> + Send>;

/// Une erreur d'écriture dans un carnet, et si c'est un conflit.
fn erreur_contacts(e: Erreur) -> (String, bool) {
    let conflit = matches!(&e, Erreur::Refuse(m) if m == crate::carddav::CONFLIT);
    (e.to_string(), conflit)
}

/// Une autorisation de Microsoft 365 demandée à part (0.9.0), après la
/// connexion : les agendas, les contacts, ou la réponse automatique d'absence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AutorisationGraph {
    Agendas,
    Contacts,
    AgendasCollegues,
    Absence,
}

impl AutorisationGraph {
    fn portee(self) -> &'static str {
        match self {
            AutorisationGraph::Agendas => crate::microsoft::PORTEE_AGENDA,
            AutorisationGraph::Contacts => crate::microsoft::PORTEE_CONTACTS,
            AutorisationGraph::AgendasCollegues => crate::microsoft::PORTEE_AGENDAS_COLLEGUES,
            AutorisationGraph::Absence => crate::microsoft::PORTEE_REGLAGES,
        }
    }

    fn nom(self) -> &'static str {
        match self {
            AutorisationGraph::Agendas => "les agendas",
            AutorisationGraph::Contacts => "les contacts",
            AutorisationGraph::AgendasCollegues => "les agendas de vos collègues",
            AutorisationGraph::Absence => "les réglages de la boîte",
        }
    }
}

fn acces_contacts(
    identites: &HashMap<i64, Identifiants>,
    compte: i64,
) -> Result<crate::caldav::Acces<'_>, (String, bool)> {
    let id = identites.get(&compte).ok_or(("boîte non connectée".to_string(), false))?;
    Ok(crate::caldav::Acces { utilisateur: &id.utilisateur, mot_de_passe: &id.mot_de_passe })
}

fn adresse_fiche(
    fiche: &crate::magasin::FicheIndex,
    carnet: &crate::magasin::CarnetLocal,
) -> Result<String, (String, bool)> {
    crate::caldav::adresse(&carnet.adresse, &fiche.href).ok_or(("adresse de la fiche invalide".to_string(), false))
}

fn retirer_fiche(
    identites: &HashMap<i64, Identifiants>,
    fiche: &crate::magasin::FicheIndex,
    carnet: &crate::magasin::CarnetLocal,
) -> Result<(), (String, bool)> {
    let dav = acces_contacts(identites, carnet.compte)?;
    crate::carddav::retirer(&dav, &carnet.adresse, &adresse_fiche(fiche, carnet)?, &fiche.etag).map_err(erreur_contacts)
}

fn deposer_fiche(
    identites: &HashMap<i64, Identifiants>,
    fiche: &crate::magasin::FicheIndex,
    carnet: &crate::magasin::CarnetLocal,
    vcard: &str,
) -> Result<(), (String, bool)> {
    let dav = acces_contacts(identites, carnet.compte)?;
    crate::carddav::deposer(&dav, &adresse_fiche(fiche, carnet)?, vcard, Some(&fiche.etag))
        .map(|_| ())
        .map_err(erreur_contacts)
}

/// Compte rendu d'une suppression ou d'un nettoyage : ce qui est fait, où est
/// la copie des fiches d'avant, et les échecs.
fn bilan_contacts(fait: &str, copie: &str, echecs: Vec<String>, conflit: bool) -> Result<String, (String, bool)> {
    let mut message = format!("{fait} Copie des fiches d'avant : {copie}");
    if echecs.is_empty() {
        return Ok(message);
    }
    message.push_str(&format!("\n{} échec(s) : {}", echecs.len(), echecs.join(" ; ")));
    Err((message, conflit))
}

/// Copie sur le poste des fiches qu'une suppression ou une fusion va changer,
/// une vCard à la suite de l'autre, dans `contacts-retires` à côté de
/// l'index : de quoi les réimporter (webmail, autre logiciel). Rend son
/// chemin.
fn copie_des_fiches<'a>(
    profil: &str,
    fiches: impl Iterator<Item = &'a crate::magasin::FicheIndex>,
) -> Result<String, String> {
    let dossier = Path::new(profil)
        .parent()
        .map(|p| p.join("contacts-retires"))
        .unwrap_or_else(|| PathBuf::from("contacts-retires"));
    std::fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
    let horodatage = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    let mut chemin = dossier.join(format!("{horodatage}.vcf"));
    let mut n = 1;
    while chemin.exists() {
        n += 1;
        chemin = dossier.join(format!("{horodatage}-{n}.vcf"));
    }
    let mut texte = String::new();
    for f in fiches {
        texte.push_str(f.vcard.trim_end());
        texte.push_str("\r\n");
    }
    std::fs::write(&chemin, texte).map_err(|e| e.to_string())?;
    Ok(chemin.display().to_string())
}

fn dossier_pieces(profil: &str) -> PathBuf {
    Path::new(profil).parent().map(|p| p.join("pieces-jointes")).unwrap_or_else(|| PathBuf::from("pieces-jointes"))
}

/// Dossier de travail des images des messages affichés, à côté de l'index.
/// Vidé à chaque ouverture du profil, et au fil des affichages.
fn dossier_affichage(profil: &str) -> PathBuf {
    Path::new(profil).parent().map(|p| p.join("affichage")).unwrap_or_else(|| PathBuf::from("affichage"))
}

/// Dossier de travail d'une pièce jointe écrite pour être ouverte, ou jointe
/// à une rédaction : un par pièce, le nom d'origine pouvant se répéter.
fn dossier_travail_piece(profil: &str, compte: i64, uid: u32, indice: usize, joindre: bool) -> PathBuf {
    let prefixe = if joindre { "joindre-" } else { "" };
    dossier_pieces(profil).join(format!("{prefixe}{compte}-{uid}-{indice}"))
}

/// Dossier de travail d'un message entier joint à une rédaction : un par
/// message — un UID ne le désigne que dans son dossier (`dossier`, son
/// identifiant dans l'index), et deux messages peuvent porter le même objet.
fn dossier_message_a_joindre(profil: &str, compte: i64, dossier: i64, uid: u32) -> PathBuf {
    dossier_pieces(profil).join(format!("message-{compte}-{dossier}-{uid}"))
}

/// Écrit un message entier, tel que le serveur le garde, pour le joindre à une
/// rédaction : `<dossier>/<objet>.eml` (cf. `redaction::nom_message_joint`).
fn ecrire_message_a_joindre(octets: &[u8], dossier: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dossier).map_err(|x| format!("{} : {x}", dossier.display()))?;
    let fichier = dossier.join(redaction::nom_message_joint(&redaction::objet_du_message(octets)));
    std::fs::write(&fichier, octets).map_err(|x| format!("{} : {x}", fichier.display()))?;
    marquer_provenance(&fichier);
    Ok(fichier)
}

/// Images des signatures, à côté de l'index : l'un des deux seuls dossiers
/// d'où une image part intégrée à un message.
fn dossier_signatures(profil: &str) -> PathBuf {
    Path::new(profil).parent().map(|p| p.join("signatures")).unwrap_or_else(|| PathBuf::from("signatures"))
}

/// Images des brouillons repris, l'autre dossier autorisé.
fn dossier_images_redaction(profil: &str) -> PathBuf {
    Path::new(profil).parent().map(|p| p.join("images-redaction")).unwrap_or_else(|| PathBuf::from("images-redaction"))
}

/// Préfixe unique des fichiers d'une signature : une image remplacée ne
/// réutilise jamais le nom d'une autre, que le moteur de Qt garde en cache.
/// Images collées ou glissées dans le corps d'une rédaction : sous le dossier
/// des images de rédaction, l'un des deux dont l'envoi intègre les images.
fn dossier_images_collees(profil: &str) -> PathBuf {
    dossier_images_redaction(profil).join("collees")
}

/// Copie une image locale parmi les images collées et rend son adresse
/// `file:`. Ce qui n'est pas une image, ou dépasse 10 Mo — la limite de
/// l'envoi —, n'est pas copié.
fn importer_image(profil: &str, adresse: &str) -> Option<String> {
    let source = crate::rendu::chemin_de_url(adresse)?;
    let type_mime = crate::rendu::type_image(&source.to_string_lossy())?;
    let meta = std::fs::metadata(&source).ok()?;
    if !meta.is_file() || meta.len() > 10 * 1024 * 1024 {
        return None;
    }
    let dossier = dossier_images_collees(profil);
    std::fs::create_dir_all(&dossier).ok()?;
    let cible = dossier.join(format!("glissee-{}.{}", serie_signature(), crate::rendu::extension_image(type_mime)));
    std::fs::copy(&source, &cible).ok()?;
    Some(crate::rendu::url_fichier(&cible))
}

fn serie_signature() -> String {
    format!("{}-{}", maintenant(), SERIE_AFFICHAGE.fetch_add(1, Ordering::Relaxed))
}

/// Image désignée par une adresse `file:` du HTML à envoyer, si elle est dans
/// l'un des dossiers autorisés du profil. Le HTML vient de la fenêtre de
/// rédaction, mais un brouillon repris ou un texte collé peut désigner
/// n'importe quel fichier : il ne part jamais.
fn image_autorisee(profil: &str, adresse: &str) -> Option<(String, Vec<u8>)> {
    let chemin = crate::rendu::chemin_de_url(adresse)?.canonicalize().ok()?;
    let autorise = [dossier_signatures(profil), dossier_images_redaction(profil)]
        .iter()
        .filter_map(|d| d.canonicalize().ok())
        .any(|d| chemin.starts_with(d));
    if !autorise {
        return None;
    }
    let type_mime = crate::rendu::type_image(&chemin.to_string_lossy())?;
    (std::fs::metadata(&chemin).ok()?.len() <= 10 * 1024 * 1024)
        .then(|| std::fs::read(&chemin).ok())
        .flatten()
        .map(|octets| (type_mime.to_string(), octets))
}

/// « 3,5,7 » → [3, 5, 7] ; ce qui n'est pas un nombre est ignoré.
/// Mots et critères de catégorie d'un texte cherché (cf.
/// `categories::separer_criteres`) : chaque nom devient les mots-clés qu'il
/// désigne dans les catalogues rangés.
fn criteres_recherche(magasin: &Magasin, texte: &str) -> (String, Vec<Vec<String>>) {
    let (mots, noms) = categories::separer_criteres(texte);
    if noms.is_empty() {
        return (mots, Vec::new());
    }
    let catalogues = magasin.tous_les_catalogues().unwrap_or_default();
    (mots, noms.iter().map(|n| categories::mots_cles_nommes(n, &catalogues)).collect())
}

/// Boîte dont le catalogue de catégories vaut pour un dossier (0.6.15) : la
/// boîte partagée qui le contient — chemin de sa boîte de réception, comme
/// « Shared/contact@exemple.fr/INBOX » —, à défaut la boîte de réception du
/// compte.
/// Validité des couleurs d'Outlook lues (cf. `lire_couleurs_outlook`).
const COULEURS_OUTLOOK: Duration = Duration::from_secs(30 * 60);

/// Donne aux catégories du catalogue la couleur de la catégorie d'Outlook du
/// même nom : toutes (`toutes`, à la demande), ou celles restées grises — une
/// couleur choisie dans MMail reste alors. Rend vrai si une a changé.
fn colorer(catalogue: &mut Catalogue, couleurs: &[(String, String)], toutes: bool) -> bool {
    let mut change = false;
    for c in catalogue.liste() {
        let Some((_, couleur)) = couleurs.iter().find(|(nom, _)| nom.trim().eq_ignore_ascii_case(c.nom.trim())) else {
            continue;
        };
        if c.couleur.eq_ignore_ascii_case(couleur)
            || !(toutes || c.couleur.eq_ignore_ascii_case(categories::COULEUR_INCONNUE))
        {
            continue;
        }
        let nouvelle = Categorie { couleur: couleur.clone(), ..c };
        change |= catalogue.appliquer(&Changement::Poser(nouvelle)).is_ok();
    }
    change
}

/// Compte Microsoft 365 : ses catégories passent par Graph (0.9.0).
fn compte_microsoft(magasin: &Magasin, compte: i64) -> bool {
    magasin
        .compte_par_id(compte)
        .ok()
        .flatten()
        .is_some_and(|c| c.fournisseur() == Some(crate::oauth::Fournisseur::Microsoft))
}

fn boite_categories(magasin: &Magasin, compte: i64, chemin: &str) -> String {
    let partagees = magasin.compte_par_id(compte).ok().flatten().map(|c| c.partagees).unwrap_or_default();
    if partagees.is_empty() {
        return "INBOX".into();
    }
    let dossiers = magasin.dossiers(compte).unwrap_or_default();
    let separateur = dossiers
        .iter()
        .find(|d| d.chemin == chemin)
        .map(|d| d.separateur.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/".into());
    let segments: Vec<&str> = chemin.split(separateur.as_str()).collect();
    for (i, segment) in segments.iter().enumerate() {
        let adresse = crate::protocole::decoder_utf7(segment);
        if partagees.iter().any(|a| a.eq_ignore_ascii_case(&adresse)) {
            let racine = segments[..=i].join(&separateur);
            let reception = format!("{racine}{separateur}INBOX");
            if dossiers.iter().any(|d| d.chemin == reception && d.selectionnable) {
                return reception;
            }
            return racine;
        }
    }
    "INBOX".into()
}

fn lire_uids(texte: &QString) -> Vec<u32> {
    texte.to_string().split(',').filter_map(|u| u.trim().parse().ok()).filter(|&u: &u32| u > 0).collect()
}

/// Dossier d'indésirables d'un compte : celui qui porte l'attribut `\Junk`,
/// à défaut celui qui s'appelle « Junk » — c'est sur ce nom que Mailcow fait
/// apprendre son filtre —, à défaut un nom usuel.
fn dossier_indesirables(dossiers: &[DossierLocal]) -> Option<String> {
    let selectionnables = || dossiers.iter().filter(|d| d.selectionnable);
    selectionnables()
        .find(|d| d.role == "Junk")
        .or_else(|| selectionnables().find(|d| d.chemin.eq_ignore_ascii_case("Junk")))
        .or_else(|| {
            selectionnables().find(|d| {
                let nom = d.nom.to_lowercase();
                d.role.is_empty()
                    && ["indésirable", "indesirable", "pourriel", "junk", "spam"].iter().any(|m| nom.contains(m))
            })
        })
        .map(|d| d.chemin.clone())
}

/// Noms usuels des dossiers de rôle, pour un serveur qui ne les désigne pas
/// (OVH n'annonce pas SPECIAL-USE). Les noms standard d'abord : sur la boîte
/// d'essai OVH, « Sent » et « Éléments envoyés » coexistent, et « Sent » est
/// celui qui a reçu le dernier envoi (relevé du 08/10/2026).
fn noms_de_role(role: &str) -> &'static [&'static str] {
    match role {
        "Drafts" => &["drafts", "brouillons"],
        "Sent" => &["sent", "sent items", "sent messages", "envoyés", "éléments envoyés", "messages envoyés"],
        "Trash" => &["trash", "deleted items", "deleted messages", "corbeille", "éléments supprimés"],
        _ => &[],
    }
}

/// Dossier qui tient un rôle : celui qui porte l'attribut SPECIAL-USE ; à
/// défaut, un dossier sans rôle qui en porte un nom usuel — le moins profond
/// d'abord, puis dans l'ordre de `noms_de_role`. Sert à ranger (brouillons,
/// copie des envois, corbeille où déplacer), jamais à purger : cf.
/// `dossiers_a_vider`.
fn dossier_de_role(dossiers: &[DossierLocal], role: &str) -> Option<String> {
    if let Some(d) = dossiers.iter().find(|d| d.role == role) {
        return Some(d.chemin.clone());
    }
    let noms = noms_de_role(role);
    dossiers
        .iter()
        .filter(|d| d.selectionnable && d.role.is_empty())
        .filter_map(|d| {
            let nom = d.nom.to_lowercase();
            noms.iter().position(|n| *n == nom).map(|rang| ((d.profondeur, rang), d))
        })
        .min_by_key(|(cle, _)| *cle)
        .map(|(_, d)| d.chemin.clone())
}

/// Rôle d'un dossier, celui que l'interface lit (`roleCourant`) : son
/// attribut SPECIAL-USE ; à défaut « Differe » pour le dossier des envois
/// différés, ou le rôle que son nom désigne (« Junk », « Drafts », « Sent »,
/// « Trash ») ; vide sinon.
fn role_du_dossier(m: &Magasin, compte: i64, chemin: &str, id: i64) -> String {
    m.dossier(id)
        .ok()
        .flatten()
        .filter(|d| d.chemin == chemin)
        .map(|d| {
            if !d.role.is_empty() {
                return d.role;
            }
            role_parmi(&d, &roles_par_nom(&m.dossiers(compte).unwrap_or_default()))
        })
        .unwrap_or_default()
}

/// Dossiers d'un compte que leur nom désigne pour un rôle, faute d'attribut
/// SPECIAL-USE, dans l'ordre où `role_parmi` les essaie : relevés une fois
/// pour tous les dossiers du compte.
type RolesParNom = [(&'static str, Option<String>); 4];

fn roles_par_nom(dossiers: &[DossierLocal]) -> RolesParNom {
    [
        ("Junk", dossier_indesirables(dossiers)),
        ("Drafts", dossier_de_role(dossiers, "Drafts")),
        ("Sent", dossier_de_role(dossiers, "Sent")),
        ("Trash", dossier_de_role(dossiers, "Trash")),
    ]
}

/// Rôle du dossier `d` (cf. `role_du_dossier`) ; `par_nom` : relevé par
/// `roles_par_nom` sur les dossiers de son compte.
fn role_parmi(d: &DossierLocal, par_nom: &RolesParNom) -> String {
    if !d.role.is_empty() {
        return d.role.clone();
    }
    if d.profondeur == 0 && d.nom == DOSSIER_DIFFERE {
        return "Differe".to_string();
    }
    // Rôle reconnu au nom du dossier, faute d'attribut SPECIAL-USE : un
    // brouillon s'y reprend d'un double clic.
    par_nom
        .iter()
        .find(|(_, chemin)| chemin.as_deref() == Some(d.chemin.as_str()))
        .map(|(role, _)| role.to_string())
        .unwrap_or_default()
}

/// Éléments envoyés et brouillons d'un compte, ceux dont l'interface voit le
/// rôle (`role_du_dossier`) : attribut SPECIAL-USE, ou nom usuel. L'expéditeur
/// y est partout soi-même : la recherche y regarde les destinataires, « À » et
/// « Cc », à sa place. Dans un dossier d'envois, le nom d'une société ne
/// trouvait que les messages qui le portaient dans leur objet, et non ceux
/// envoyés à ses adresses (signalé le 24/11).
fn dossiers_d_envoi(dossiers: &[DossierLocal]) -> Vec<&DossierLocal> {
    let par_nom = roles_par_nom(dossiers);
    dossiers.iter().filter(|d| matches!(role_parmi(d, &par_nom).as_str(), "Sent" | "Drafts")).collect()
}

/// Identifiants des éléments envoyés et des brouillons de tous les comptes de
/// l'index (cf. `dossiers_d_envoi`), pour la recherche dans l'index.
fn envois_de_l_index(magasin: &Magasin) -> Vec<i64> {
    let mut ids = Vec::new();
    for compte in magasin.comptes().unwrap_or_default() {
        let dossiers = magasin.dossiers(compte.id).unwrap_or_default();
        ids.extend(dossiers_d_envoi(&dossiers).iter().map(|d| d.id));
    }
    ids
}

/// Vrai pour un dossier d'où un message se reprend en rédaction — brouillons,
/// envois différés —, comme `dossierDeReprise` dans l'interface : ses
/// messages s'affichent tels qu'ils se reprendront (cf.
/// `rendu::corps_html_brouillon`).
fn dossier_de_reprise(m: &Magasin, compte: i64, chemin: &str, id: i64) -> bool {
    matches!(role_du_dossier(m, compte, chemin, id).as_str(), "Drafts" | "Differe")
}

/// Noms usuels d'une corbeille ou d'un dossier d'indésirables, pour un
/// serveur qui n'annonce aucun rôle. Comparés au nom entier : « Spambox » ou
/// « Signalements spam » sont des dossiers de l'utilisateur.
const NOMS_A_VIDER: &[&str] = &[
    "trash", "corbeille", "deleted items", "deleted messages", "éléments supprimés", "junk", "junk e-mail", "spam",
    "indésirables", "courrier indésirable", "pourriel",
];

/// Dossiers que « Vider les corbeilles » purge définitivement. Dès que le
/// serveur annonce des rôles (SPECIAL-USE), seuls ceux qui portent `\Trash`
/// ou `\Junk` : un nom ne suffit jamais à justifier une purge. Sans aucun rôle
/// annoncé, les noms usuels, à l'identique.
fn dossiers_a_vider(dossiers: &[DossierLocal]) -> Vec<String> {
    let par_role = |d: &DossierLocal| d.role == "Trash" || d.role == "Junk";
    let roles_annonces = dossiers.iter().any(|d| !d.role.is_empty());
    dossiers
        .iter()
        .filter(|d| d.selectionnable)
        .filter(|d| if roles_annonces { par_role(d) } else { NOMS_A_VIDER.contains(&d.nom.to_lowercase().as_str()) })
        .map(|d| d.chemin.clone())
        .collect()
}

/// Vrai si `chemin` est la corbeille ou un dossier d'indésirables du compte
/// (0.6.24), au sens de `dossiers_a_vider` — ceux que « Vider les corbeilles »
/// vide —, et seulement lui : un dossier de l'utilisateur dont le nom évoque
/// le pourriel (« Signalements spam ») n'efface jamais pour de bon.
fn dossier_effacable(dossiers: &[DossierLocal], chemin: &str) -> bool {
    !chemin.is_empty() && dossiers_a_vider(dossiers).iter().any(|c| c == chemin)
}

/// Corbeille de la boîte partagée qui contient `chemin` (0.6.35) : le dossier
/// de premier niveau de cette boîte qui porte `\Trash`, à défaut celui que
/// `protocole::role_partage` lit « Trash » à son nom — l'espace partagé de
/// Mailcow n'annonce pas SPECIAL-USE. « Supprimer » y met les messages de la
/// boîte partagée : ils partaient dans la corbeille personnelle de qui les
/// supprimait, hors de la vue des autres, et y compris depuis la corbeille
/// partagée elle-même. `None` hors d'une boîte partagée ; `Some(None)` pour
/// une boîte partagée sans corbeille.
pub(crate) fn corbeille_partagee(
    dossiers: &[DossierLocal],
    chemin: &str,
    partagees: &[String],
) -> Option<Option<String>> {
    let separateur = dossiers
        .iter()
        .find(|d| d.chemin == chemin)
        .map(|d| d.separateur.clone())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("NIL"))
        .unwrap_or_else(|| "/".into());
    let (rang, _) = crate::protocole::boite_partagee(chemin, &separateur, partagees)?;
    let racine = chemin.split(separateur.as_str()).take(rang + 1).collect::<Vec<_>>().join(&separateur);
    let prefixe = format!("{racine}{separateur}");
    let candidats: Vec<&DossierLocal> = dossiers
        .iter()
        .filter(|d| d.selectionnable)
        .filter(|d| {
            d.chemin
                .strip_prefix(&prefixe)
                .is_some_and(|reste| !reste.is_empty() && !reste.contains(separateur.as_str()))
        })
        .collect();
    let par_role = candidats.iter().find(|d| d.role == "Trash");
    // Plusieurs noms possibles : « Trash » d'abord, celui de Mailcow.
    let par_nom = || {
        candidats
            .iter()
            .filter(|d| crate::protocole::role_partage(&d.nom) == "Trash")
            .min_by_key(|d| !d.nom.eq_ignore_ascii_case("trash"))
    };
    Some(par_role.or_else(par_nom).map(|d| d.chemin.clone()))
}

/// Vrai si « Supprimer » efface pour de bon dans `chemin`, après
/// confirmation : la corbeille ou les indésirables du compte
/// (`dossier_effacable`), ou la corbeille d'une boîte partagée (0.6.35), d'où
/// un message n'a plus de corbeille où aller. « Vider les corbeilles » et le
/// vidage partiel n'y touchent pas : elle est aux autres aussi.
fn effacable_dans(dossiers: &[DossierLocal], chemin: &str, partagees: &[String]) -> bool {
    dossier_effacable(dossiers, chemin)
        || corbeille_partagee(dossiers, chemin, partagees).flatten().as_deref() == Some(chemin)
}

/// Pourquoi le dossier `chemin` d'un compte ne se renomme pas depuis MMail ;
/// `None` s'il se renomme. `partagees` : adresses des boîtes partagées du
/// compte. Dossiers du système : ceux qui portent un rôle, et ceux que MMail
/// tient pour tels faute de rôle annoncé — brouillons, envois, corbeille,
/// indésirables, sur lesquels Mailcow fait apprendre son filtre.
/// Dernier segment d'un chemin de dossier : son nom.
fn feuille(chemin: &str, separateur: &str) -> String {
    if separateur.is_empty() || separateur.eq_ignore_ascii_case("NIL") {
        return chemin.to_string();
    }
    chemin.rsplit(separateur).next().unwrap_or(chemin).to_string()
}

/// Vrai si `chemin` est sous `parent` (pas `parent` lui-même).
fn sous_dossier_de(chemin: &str, parent: &str, separateur: &str) -> bool {
    !separateur.is_empty()
        && !separateur.eq_ignore_ascii_case("NIL")
        && chemin.len() > parent.len() + separateur.len()
        && chemin.starts_with(parent)
        && chemin[parent.len()..].starts_with(separateur)
}

fn motif_non_renommable(chemin: &str, dossiers: &[DossierLocal], partagees: &[String]) -> Option<String> {
    let Some(d) = dossiers.iter().find(|d| d.chemin == chemin) else {
        return Some(format!("dossier inconnu : {chemin}"));
    };
    if chemin.eq_ignore_ascii_case("INBOX") {
        return Some("la boîte de réception ne se renomme pas".into());
    }
    let mut systeme: Vec<String> = dossiers.iter().filter(|d| !d.role.is_empty()).map(|d| d.chemin.clone()).collect();
    systeme.extend(["Drafts", "Sent", "Trash"].iter().filter_map(|r| dossier_de_role(dossiers, r)));
    systeme.extend(dossier_indesirables(dossiers));
    if systeme.iter().any(|s| s == chemin) {
        return Some("un dossier du système — brouillons, envois, corbeille, indésirables… — ne se renomme pas".into());
    }
    let separateur = d.separateur.as_str();
    let segments: Vec<&str> = if separateur.is_empty() || separateur.eq_ignore_ascii_case("NIL") {
        vec![chemin]
    } else {
        chemin.split(separateur).collect()
    };
    if matches!(segments.first(), Some(&"[Gmail]") | Some(&"[Google Mail]")) {
        return Some("les dossiers de Gmail entre crochets ne se renomment pas".into());
    }
    let partage = segments.iter().any(|s| {
        let adresse = crate::protocole::decoder_utf7(s);
        partagees.iter().any(|p| p.eq_ignore_ascii_case(&adresse))
    });
    if partage {
        return Some(
            "un dossier partagé ne se renomme pas depuis MMail : son nom est aussi celui que voient les autres boîtes"
                .into(),
        );
    }
    if !d.selectionnable {
        return Some("ce dossier sert de structure au serveur et ne se renomme pas".into());
    }
    let sous_le_dossier =
        |s: &String| crate::protocole::chemin_apres_renommage(s, chemin, chemin, separateur).is_some();
    if systeme.iter().any(sous_le_dossier) {
        return Some("ce dossier contient un dossier du système — envois, corbeille… — et ne se renomme pas".into());
    }
    None
}

// -------------------------------------------------------------- fil de travail

struct Travail {
    fil: Destinataire,
    compte: i64,
    generation: u64,
    attente: Arc<AtomicUsize>,
    atelier: PathBuf,
    profil: String,
}

/// Ce que possède le fil de travail d'un compte.
struct Etabli {
    client: Client,
    magasin: Magasin,
    /// Sessions ouvertes sur d'autres boîtes, pour y déposer des messages.
    annexes: HashMap<i64, Client>,
    /// Identifiants des autres boîtes, reçus avec les commandes.
    identites: HashMap<i64, Identifiants>,
    /// Dossier que l'utilisateur regarde, celui que la veille resynchronise.
    /// Pas forcément le dossier sélectionné : un vidage, une reprise ou un
    /// envoi différé en sélectionnent d'autres.
    ouvert: Option<String>,
    /// Dernier passage du ménage des messages sortis de la fenêtre gardée.
    menage: Option<Instant>,
    /// Dernier message entier lu sur le serveur (dossier, UIDVALIDITY, UID) :
    /// ouvrir ses pièces jointes une à une, y répondre ou le transférer ne le
    /// retélécharge pas, même hors de la fenêtre gardée sur le poste.
    dernier: Option<(String, u32, u32, Vec<u8>)>,
    /// Envois différés vus réservés, et depuis quand (cf. `differes_interrompus`).
    differes_reserves: HashMap<u32, i64>,
    /// Compte Microsoft 365 : ses jetons, pour les catégories par Graph
    /// (0.9.0) ; `None` pour tout autre compte.
    graph: Option<crate::oauth::Partage>,
    /// Identifiants du compte, pour le service des filtres du serveur ;
    /// `None` dans les tests du fil.
    acces: Option<Identifiants>,
    /// Identifiants Graph des dossiers déjà trouvés, par chemin IMAP.
    dossiers_graph: HashMap<String, String>,
    /// Couleurs des catégories d'Outlook, et quand elles ont été lues ;
    /// `couleurs_refusees` : pas d'autorisation, on ne redemande pas avant
    /// la prochaine session.
    couleurs: Option<(Instant, Vec<(String, String)>)>,
    couleurs_refusees: bool,
}

/// À qui le fil d'un compte remet ses issues : l'objet Qt — ou, dans les
/// tests du fil, un canal (0.6.6).
#[derive(Clone)]
enum Destinataire {
    Qt(CxxQtThread<qobject::Boite>),
    #[cfg(test)]
    Essai(mpsc::Sender<Issue>),
}

impl Destinataire {
    /// Remet l'issue d'une recherche sur le serveur, que l'interface ignore
    /// si une autre recherche l'a remplacée entre-temps (0.6.16).
    fn remettre_recherche(&self, compte: i64, numero: u64, issue: Issue) {
        match self {
            // Échoue seulement si l'objet Qt n'existe plus : rien à faire alors.
            Destinataire::Qt(fil) => {
                let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| {
                    if boite.recherche.load(Ordering::SeqCst) == numero {
                        boite.recevoir(compte, issue);
                    }
                });
            }
            #[cfg(test)]
            Destinataire::Essai(canal) => {
                let _ = canal.send(issue);
            }
        }
    }
}

/// De quoi remettre une issue à l'interface depuis un autre fil que celui du
/// compte (l'envoi SMTP).
struct Retour {
    fil: Destinataire,
    compte: i64,
    generation: u64,
}

impl Retour {
    /// Remet une issue à l'interface, qui l'ignorera si la session a changé
    /// — sauf `toujours`.
    fn remettre(&self, issue: Issue, toujours: bool) {
        let generation = self.generation;
        let compte = self.compte;
        match &self.fil {
            // Échoue seulement si l'objet Qt n'existe plus : rien à faire alors.
            Destinataire::Qt(fil) => {
                let _ = fil.queue(move |boite: Pin<&mut qobject::Boite>| {
                    let a_jour = boite.sessions.get(&compte).map(|s| s.generation) == Some(generation);
                    if a_jour || toujours {
                        boite.recevoir(compte, issue);
                    }
                });
            }
            #[cfg(test)]
            Destinataire::Essai(canal) => {
                let _ = canal.send(issue);
            }
        }
    }
}

impl Travail {
    fn retour(&self) -> Retour {
        Retour { fil: self.fil.clone(), compte: self.compte, generation: self.generation }
    }

    /// Remet une issue à l'interface, qui l'ignorera si la session a changé.
    fn remettre(&self, issue: Issue) {
        self.retour().remettre(issue, false);
    }

    fn terminer(&self, nombre: usize) {
        if nombre > 0 {
            self.attente.fetch_sub(nombre, Ordering::SeqCst);
        }
    }

    /// Vrai si une commande de l'interface attend son tour. Pendant une tâche
    /// de fond (préchargement), aucune commande comptée n'est en cours dans ce
    /// fil : le compteur ne compte alors que celles qui attendent.
    fn demande_en_attente(&self) -> bool {
        self.attente.load(Ordering::SeqCst) > 0
    }

    /// Rend l'issue d'une commande qui ne sera jamais traitée (connexion
    /// impossible, session perdue) : une rédaction ne doit pas rester « en
    /// cours d'envoi », ni une ligne masquée par un déplacement qui n'aura pas
    /// lieu, ni un marquage local que le serveur n'a pas reçu.
    /// `hors_connexion` : le serveur n'a pas pu être joint, ou la session a
    /// été perdue — un message à envoyer attend alors le retour du réseau
    /// (0.6.34) ; des identifiants refusés le rendent à la personne.
    fn abandonner(&self, commande: Commande, motif: &str, hors_connexion: bool) {
        let issue = match commande {
            Commande::Envoyer { redaction, .. } if hors_connexion => Issue::EnvoiEnAttente {
                jeton: redaction.jeton,
                message: format!("{motif} — le message n'est pas parti, il partira au retour du réseau"),
            },
            Commande::Envoyer { redaction, .. } => Issue::EchecRedaction {
                jeton: redaction.jeton,
                message: format!("{motif} — le message n'est pas parti"),
            },
            Commande::Brouillon { redaction } => Issue::EchecRedaction {
                jeton: redaction.jeton,
                message: format!("{motif} — le brouillon n'est pas enregistré"),
            },
            // Le message est parti : seule sa suite manque.
            Commande::ApresEnvoi { redaction, .. } => Issue::Envoye {
                jeton: redaction.jeton,
                avertissement: format!("{motif} — pas de copie dans les éléments envoyés"),
            },
            Commande::Preparer { jeton, .. } => Issue::EchecRedaction { jeton, message: motif.to_string() },
            Commande::Deplacer { .. } => {
                Issue::DeplacementEchoue { message: format!("{motif} — messages non déplacés") }
            }
            Commande::Rapatrier { cible, .. } => Issue::Rapatrie {
                cible: cible.compte,
                chemin_cible: cible.chemin,
                rapport: Rapport { erreurs: vec![format!("{motif} — rien n'est rétabli")], ..Default::default() },
            },
            Commande::Effacer { chemin, .. } => {
                Issue::Efface { chemin, nombre: 0, erreur: format!("{motif} — rien n'est effacé") }
            }
            Commande::PreparerPurge { chemin, numero, .. } => Issue::PurgePreparee {
                chemin,
                numero,
                validite: 0,
                uids: Vec::new(),
                erreur: format!("{motif} — pas de décompte"),
            },
            Commande::MarquerLu { chemin, .. }
            | Commande::MarquerSuivi { chemin, .. }
            | Commande::MarquerCategorie { chemin, .. } => Issue::MarquageAbandonne { chemin },
            // La rédaction le dit, au lieu d'attendre une pièce qui ne vient pas.
            Commande::JoindreMessages { jeton, .. } => Issue::MessagesAJoindre {
                jeton,
                fichiers: Vec::new(),
                erreurs: vec![format!("{motif} — rien n'est joint")],
            },
            _ => return,
        };
        self.remettre(issue);
    }

    /// Attend la prochaine chose à faire : une commande de l'interface,
    /// l'échéance de la veille, ou — en `IDLE` sur le dossier ouvert, quand le
    /// serveur le sait — un changement qu'il signale. Un nouveau message
    /// apparaît ainsi en quelques secondes, au lieu d'attendre la veille.
    fn attendre(&self, e: &mut Etabli, reception: &Receiver<Commande>, veille: Instant) -> Reveil {
        let perdue =
            |err: Echec| Reveil::Perdue(echec("reseau", format!("attente des nouveaux messages : {err}"), &err));
        // Le dossier ouvert ; à défaut, la boîte de réception : un compte que
        // l'on ne regarde pas voit arriver son courrier sans attendre la veille
        // (compteurs, pastille, boîte de réception unifiée).
        let ouvert = e.client.sait("IDLE").then(|| dossier_surveille(e));
        if let Some(chemin) = ouvert {
            let debut = assurer_selection(&mut e.client, &chemin).and_then(|()| Ok(e.client.idle_commencer()?));
            match debut {
                Ok(()) => {
                    let reveil = loop {
                        match reception.try_recv() {
                            Ok(commande) => break Reveil::Commande(commande),
                            Err(TryRecvError::Disconnected) => break Reveil::Fermee,
                            Err(TryRecvError::Empty) => {}
                        }
                        if Instant::now() >= veille {
                            break Reveil::Veille;
                        }
                        // Une commande attend au plus ce délai : le canal de
                        // l'interface et la socket ne s'attendent pas ensemble.
                        match e.client.idle_attendre(Duration::from_millis(100)) {
                            Ok(Some(ligne)) if signale_un_changement(&ligne) => break Reveil::Signal,
                            Ok(_) => {}
                            Err(err) => return perdue(Echec::Imap(err)),
                        }
                    };
                    return match e.client.idle_terminer() {
                        Err(err) if matches!(err, Erreur::Reseau(_)) => perdue(Echec::Imap(err)),
                        _ => reveil,
                    };
                }
                Err(err) if err.reseau() => return perdue(err),
                // Dossier disparu, IDLE refusé : attente ordinaire, jusqu'à
                // la prochaine ouverture d'un dossier.
                Err(_) => e.ouvert = None,
            }
        }
        match reception.recv_timeout(veille.saturating_duration_since(Instant::now())) {
            Ok(commande) => Reveil::Commande(commande),
            Err(RecvTimeoutError::Timeout) => Reveil::Veille,
            Err(RecvTimeoutError::Disconnected) => Reveil::Fermee,
        }
    }

    fn abandonner_toutes(&self, commandes: Vec<Commande>, cause: &Issue) {
        let (motif, hors_connexion) = match cause {
            Issue::Echec { message, etape, .. } => (message.as_str(), *etape == "connexion" || *etape == "reseau"),
            _ => ("session perdue", true),
        };
        for commande in commandes {
            self.abandonner(commande, motif, hors_connexion);
        }
    }

    fn executer(self, identifiants: Identifiants, reception: Receiver<Commande>) {
        let etabli = match self.etablir(&identifiants) {
            Ok(etabli) => etabli,
            Err(issue) => {
                // La connexion et les commandes qui l'attendaient sont perdues ;
                // chacune rend son issue avant l'échec, qui ferme la session.
                let restantes: Vec<Commande> = reception.try_iter().collect();
                self.terminer(1 + restantes.iter().filter(|c| c.comptee()).count());
                self.abandonner_toutes(restantes, &issue);
                self.remettre(issue);
                return;
            }
        };
        drop(identifiants);
        self.travailler(etabli, reception);
    }

    /// Traite les commandes d'une session établie, jusqu'à la fermeture du
    /// canal par l'interface ou la perte de la session.
    fn travailler(self, mut etabli: Etabli, reception: Receiver<Commande>) {
        self.terminer(1);
        self.remettre(Issue::Connecte);

        // La boîte de réception s'indexe dès la connexion ouverte — même celle
        // d'un compte que l'on ne regarde pas : la boîte de réception unifiée
        // et la pastille de la barre en ont besoin — puis se précharge, pour se
        // lire hors connexion. Celles des boîtes partagées s'indexent ensuite
        // (0.6.25), pour la boîte de réception unifiée.
        let mut file: Vec<Commande> =
            vec![Commande::Signale, Commande::RelevePartagees, Commande::Precharger { chemin: "INBOX".into() }];
        // Échéance fixe : les commandes reçues entre-temps ne la repoussent pas.
        // Mesurée en temps d'inactivité, la veille ne venait jamais — la
        // minuterie des envois différés écrit à chaque compte toutes les minutes.
        let mut veille = Instant::now() + VEILLE;
        loop {
            if file.is_empty() {
                match self.attendre(&mut etabli, &reception, veille) {
                    Reveil::Commande(commande) => file.push(commande),
                    Reveil::Veille => file.push(Commande::Veille),
                    Reveil::Signal => file.push(Commande::Signale),
                    Reveil::Fermee => break,
                    Reveil::Perdue(issue) => {
                        let restantes: Vec<Commande> = reception.try_iter().collect();
                        self.terminer(restantes.iter().filter(|c| c.comptee()).count());
                        self.abandonner_toutes(restantes, &issue);
                        self.remettre(issue);
                        return;
                    }
                }
            }
            loop {
                match reception.try_recv() {
                    Ok(commande) => file.push(commande),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        etabli.client.fermer();
                        return;
                    }
                }
            }
            // Échéance passée pendant un long préchargement : la veille passe
            // devant lui.
            if Instant::now() >= veille && !file.iter().any(|c| matches!(c, Commande::Veille)) {
                file.push(Commande::Veille);
            }
            let (restantes, abandonnees) = regrouper(file);
            file = restantes;
            // Le préchargement passe après tout ce que l'utilisateur demande
            // (tri stable).
            file.sort_by_key(Commande::rang);
            self.terminer(abandonnees);

            let commande = file.remove(0);
            // Un dossier qu'on vient de lire se précharge ensuite.
            let a_precharger = match &commande {
                Commande::OuvrirDossier(chemin) => Some(chemin.clone()),
                Commande::Veille => etabli.ouvert.clone(),
                Commande::Signale => Some(dossier_surveille(&etabli)),
                _ => None,
            };
            let est_veille = matches!(commande, Commande::Veille);
            let comptee = commande.comptee();
            let issue = self.traiter(commande, &mut etabli);
            if est_veille {
                veille = Instant::now() + VEILLE;
            }
            let perdue = matches!(issue, Some(Issue::Echec { session_perdue: true, .. }));
            self.terminer(comptee as usize);
            let issue = match issue {
                Some(Issue::Precharge { chemin, reste }) => {
                    if reste {
                        file.push(Commande::Precharger { chemin });
                    }
                    None
                }
                autre => autre,
            };
            if let (false, Some(chemin)) = (perdue, a_precharger) {
                file.push(Commande::Precharger { chemin });
            }
            if est_veille && !perdue {
                file.push(Commande::RelevePartagees);
            }
            if perdue {
                // Les commandes en attente ne seront pas traitées : chacune
                // rend son issue avant l'échec, qui ferme la session — après
                // lui, l'interface ne les écouterait plus.
                let restantes: Vec<Commande> = file.drain(..).chain(reception.try_iter()).collect();
                self.terminer(restantes.iter().filter(|c| c.comptee()).count());
                if let Some(issue) = issue {
                    self.abandonner_toutes(restantes, &issue);
                    self.remettre(issue);
                }
                return;
            }
            if let Some(issue) = issue {
                self.remettre(issue);
            }
        }
        etabli.client.fermer();
    }

    /// Connexion, authentification et relevé de l'arborescence.
    // L'échec rend l'`Issue` remise telle quelle à l'interface (cf. `Issue`).
    #[allow(clippy::result_large_err)]
    fn etablir(&self, p: &Identifiants) -> Result<Etabli, Issue> {
        let perdue = |etape, message| Issue::Echec { etape, message, session_perdue: true };
        let magasin = Magasin::ouvrir(&self.profil).map_err(|e| perdue("connexion", format!("index local : {e}")))?;
        let mut client = Client::connecter(&p.hote, PORT_IMAPS)
            .map_err(|e| perdue("connexion", format!("connexion à {} : {e}", p.hote)))?;
        authentifier(&mut client, p).map_err(|e| match e {
            Erreur::Reseau(_) => perdue("connexion", format!("connexion à {} : {e}", p.hote)),
            _ => perdue("identifiants", format!("{} : identifiants refusés ({e})", p.utilisateur)),
        })?;
        synchro::arborescence(&mut client, &magasin, self.compte)
            .map_err(|e| perdue("connexion", format!("lecture des dossiers : {e}")))?;
        Ok(Etabli {
            client,
            magasin,
            annexes: HashMap::new(),
            identites: HashMap::new(),
            ouvert: None,
            menage: None,
            dernier: None,
            differes_reserves: HashMap::new(),
            acces: Some(p.clone()),
            graph: p
                .oauth
                .as_ref()
                .filter(|j| crate::oauth::fournisseur(j) == crate::oauth::Fournisseur::Microsoft)
                .cloned(),
            dossiers_graph: HashMap::new(),
            couleurs: None,
            couleurs_refusees: false,
        })
    }

    fn traiter(&self, commande: Commande, e: &mut Etabli) -> Option<Issue> {
        let compte = self.compte;
        match commande {
            Commande::Arborescence => Some(match synchro::arborescence(&mut e.client, &e.magasin, compte) {
                Ok(_) => Issue::Arborescence,
                Err(err) => echec("dossier", format!("lecture des dossiers : {err}"), &err),
            }),
            Commande::OuvrirDossier(chemin) => {
                e.ouvert = Some(chemin.clone());
                Some(match synchro::synchroniser(&mut e.client, &e.magasin, compte, &chemin) {
                    Ok(_) if e.graph.is_none() => Issue::Dossier { chemin, veille: false },
                    // Microsoft 365 : la liste s'affiche d'abord ; les
                    // catégories lues dans Graph — au premier passage, des
                    // milliers de messages — la font relire si l'une a changé.
                    // Un refus de Graph n'empêche pas le dossier de s'ouvrir.
                    Ok(_) => {
                        self.remettre(Issue::Dossier { chemin: chemin.clone(), veille: false });
                        if self.categories_graph(e, &chemin).unwrap_or(false) {
                            Issue::Dossier { chemin, veille: true }
                        } else {
                            Issue::Arborescence
                        }
                    }
                    Err(err) => echec("dossier", format!("ouverture de {chemin} : {err}"), &err),
                })
            }
            Commande::Precharger { chemin } => Some(match self.precharger(e, &chemin) {
                Ok(reste) => Issue::Precharge { chemin, reste },
                Err(err) if err.reseau() => echec("reseau", format!("préchargement de {chemin} : {err}"), &err),
                // Une erreur d'index ou de disque n'arrête rien : le message se
                // relira sur le serveur.
                Err(_) => Issue::Precharge { chemin, reste: false },
            }),
            Commande::RelevePartagees => {
                // Celles que ce compte apporte à la boîte de réception unifiée
                // (cf. `Magasin::receptions_partagees`) ; celle qui est ouverte
                // se relit déjà à chaque veille.
                let chemins: Vec<String> = e
                    .magasin
                    .receptions_partagees()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(c, d)| *c == compte && e.ouvert.as_deref() != Some(d.chemin.as_str()))
                    .map(|(_, d)| d.chemin)
                    .collect();
                let mut change = false;
                for chemin in chemins {
                    match synchro::synchroniser(&mut e.client, &e.magasin, compte, &chemin) {
                        Ok(bilan) => change |= bilan.change_la_liste(),
                        Err(err) if err.reseau() => {
                            return Some(echec("reseau", format!("boîte partagée {chemin} : {err}"), &err));
                        }
                        // Partage retiré, droit de lecture refusé : la boîte
                        // suivante, sans rien signaler — la veille relit
                        // l'arborescence.
                        Err(_) => {}
                    }
                }
                change.then_some(Issue::Arborescence)
            }
            Commande::Corps { chemin, uid, brut, distantes, numero } => {
                let atelier = dossier_affichage(&self.profil);
                let cache = Cache::du_profil(&self.profil);
                match lire_corps(e, compte, &chemin, uid, brut, distantes, &atelier, &cache, numero) {
                    Ok(Some((lu, non_lu))) => Some(Issue::Corps { chemin, uid, lu, non_lu, numero }),
                    // Un autre message a été demandé entre-temps.
                    Ok(None) => None,
                    Err(err) => Some(echec("message", format!("lecture du message {uid} : {err}"), &err)),
                }
            }
            Commande::Piece { chemin, uid, indice, destination, joindre } => {
                let ouvrir = destination.is_none() && !joindre;
                let dossier = dossier_travail_piece(&self.profil, compte, uid, indice, joindre);
                Some(match ecrire_piece(e, &self.profil, compte, &chemin, uid, indice, destination, &dossier, ouvrir) {
                    Ok(fichier) => Issue::Piece { fichier, ouvrir, joindre },
                    Err(err) => echec("piece", format!("pièce jointe : {err}"), &err),
                })
            }
            Commande::JoindreMessages { chemin, uids, jeton } => {
                let (mut fichiers, mut erreurs) = (Vec::new(), Vec::new());
                let dossier = e.magasin.dossier_id(compte, &chemin).unwrap_or(0);
                for uid in uids {
                    match message_entier(e, &self.profil, compte, &chemin, uid) {
                        Ok(octets) => {
                            let travail = dossier_message_a_joindre(&self.profil, compte, dossier, uid);
                            match ecrire_message_a_joindre(&octets, &travail) {
                                Ok(fichier) => fichiers.push(fichier),
                                Err(m) => erreurs.push(m),
                            }
                        }
                        // Session perdue : la suite échouerait de même, et le
                        // fil doit se reconnecter.
                        Err(err) if err.reseau() => {
                            return Some(echec("piece", format!("message à joindre : {err}"), &err));
                        }
                        Err(err) => erreurs.push(format!("message {uid} : {err}")),
                    }
                }
                Some(Issue::MessagesAJoindre { jeton, fichiers, erreurs })
            }
            Commande::MarquerSuivi { chemin, uids, suivi } => {
                Some(match synchro::marquer_suivi(&mut e.client, &e.magasin, compte, &chemin, &uids, suivi) {
                    Ok(()) => Issue::Marque { discret: false },
                    Err(err) => echec("tri", format!("drapeau de suivi : {err}"), &err),
                })
            }
            Commande::Regles => Some(self.accorder_regles(e)),
            Commande::Absence(reglage) => {
                Some(Issue::Absence { ecrite: reglage.is_some(), lue: self.absence(e, reglage) })
            }
            Commande::CouleursOutlook => Some(match self.reprendre_couleurs(e) {
                Ok(()) => Issue::Marque { discret: true },
                Err(message) => Issue::Echec {
                    etape: "tri",
                    message: format!("couleurs d'Outlook : {message}"),
                    session_perdue: false,
                },
            }),
            // Microsoft 365 (0.9.0) : la catégorie se pose par Graph ; l'index
            // l'a déjà.
            Commande::MarquerCategorie { chemin, uids, mot_cle, present } if e.graph.is_some() => {
                Some(match self.marquer_categorie_graph(e, &chemin, &uids, &mot_cle, present) {
                    Ok(()) => Issue::Marque { discret: false },
                    Err(message) => {
                        Issue::Echec { etape: "tri", message: format!("catégorie : {message}"), session_perdue: false }
                    }
                })
            }
            Commande::MarquerCategorie { chemin, uids, mot_cle, present } => Some(
                match synchro::marquer_categorie(&mut e.client, &e.magasin, compte, &chemin, &uids, &mot_cle, present) {
                    Ok(()) => Issue::Marque { discret: false },
                    Err(err) => echec("tri", format!("catégorie : {err}"), &err),
                },
            ),
            // Microsoft 365 (0.9.0) : un nom qui change — renommage, ou
            // catégorie d'origine qui reprend le sien — change aussi sur les
            // messages qui la portent, comme dans Outlook. Un retrait les
            // laisse, comme Outlook aussi. Avec l'autorisation des réglages de
            // la boîte, la liste d'Outlook suit (`reporter_vers_outlook`).
            // L'état d'avant vient de l'interface (`changer_catalogue`), qui a
            // déjà rangé le nouveau dans l'index.
            Commande::Catalogue { boite, changement, avant } if e.graph.is_some() => {
                let mot_cle = match &changement {
                    Changement::Poser(c) => c.mot_cle.clone(),
                    Changement::Retirer(m) => m.clone(),
                };
                let categorie = |magasin: &Magasin| {
                    let (valeur, _) = magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
                    Catalogue::lire(&valeur).liste().into_iter().find(|c| c.mot_cle.eq_ignore_ascii_case(&mot_cle))
                };
                if let Err(err) = synchro::changer_catalogue(&mut e.client, &e.magasin, compte, &boite, &changement) {
                    return Some(echec("tri", format!("catégories : {err}"), &err));
                }
                let apres = categorie(&e.magasin);
                let mut problemes = Vec::new();
                if let (Some(ancien), Some(nouveau)) = (&avant, &apres) {
                    if ancien.nom != nouveau.nom {
                        if let Err(message) = self.renommer_categorie_graph(e, &ancien.nom, &nouveau.nom) {
                            problemes.push(format!(
                                "catégorie renommée dans MMail, mais pas sur les messages dans Outlook : {message}"
                            ));
                        }
                    }
                }
                if let Err(message) = self.reporter_vers_outlook(e, avant.as_ref(), apres.as_ref()) {
                    problemes
                        .push(format!("catégorie changée dans MMail, pas encore dans la liste d'Outlook : {message}"));
                }
                Some(if problemes.is_empty() {
                    Issue::Marque { discret: true }
                } else {
                    Issue::Echec { etape: "tri", message: problemes.join(" ; "), session_perdue: false }
                })
            }
            Commande::Catalogue { boite, changement, .. } => {
                Some(match synchro::changer_catalogue(&mut e.client, &e.magasin, compte, &boite, &changement) {
                    // Le catalogue rangé a pu changer : l'interface le relit.
                    Ok(()) => Issue::Marque { discret: true },
                    Err(err) => echec("tri", format!("catégories : {err}"), &err),
                })
            }
            Commande::Confirmer { chemin, uid, identifiants } => {
                Some(match self.confirmer(e, &chemin, uid, identifiants) {
                    Ok(()) => Issue::Marque { discret: false },
                    Err(message) => Issue::Echec { etape: "message", message, session_perdue: false },
                })
            }
            Commande::EnvoyerDifferes { identifiants } => match self.envoyer_differes(e, &identifiants) {
                Ok((0, _)) => None,
                Ok((nombre, erreurs)) => Some(Issue::DifferesEnvoyes { nombre, erreurs: erreurs.join(" ; ") }),
                Err(message) => Some(Issue::DifferesEnvoyes { nombre: 0, erreurs: message }),
            },
            Commande::MarquerLu { chemin, uids, lu, discret } => {
                Some(match synchro::marquer_lu(&mut e.client, &e.magasin, compte, &chemin, &uids, lu) {
                    Ok(()) => Issue::Marque { discret },
                    Err(err) => echec("tri", format!("marquage : {err}"), &err),
                })
            }
            Commande::Deplacer { source, uids, cible, annulable } => {
                if let Some(identifiants) = cible.identifiants.clone() {
                    e.identites.insert(cible.compte, identifiants);
                }
                // Lus avant le déplacement, qui retire les messages de l'index.
                let message_ids =
                    if annulable { message_ids_de(&e.magasin, compte, &source, &uids) } else { Vec::new() };
                let resultat = if cible.compte == compte {
                    deplacement::dans_la_boite(&mut e.client, &e.magasin, compte, &source, &uids, &cible.chemin)
                } else {
                    self.entre_boites(e, &source, &uids, &cible)
                };
                // Les compteurs des deux dossiers ont changé.
                let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                Some(match resultat {
                    Ok(rapport) => {
                        let annulation = (annulable && rapport.deplaces > 0)
                            .then(|| Annulation::apres(compte, &source, &cible, &uids, message_ids, &rapport));
                        Issue::Deplace { cible: cible.compte, chemin_cible: cible.chemin, rapport, annulation }
                    }
                    Err(err) => {
                        let issue = self.echec_de_tri(e, cible.compte, err);
                        // Avant l'échec, qui peut fermer la session : l'interface
                        // doit remettre les lignes quoi qu'il arrive ensuite.
                        if let Issue::Echec { message, .. } = &issue {
                            self.remettre(Issue::DeplacementEchoue { message: message.clone() });
                        }
                        issue
                    }
                })
            }
            Commande::Rapatrier { annulation, cible } => {
                if let Some(identifiants) = cible.identifiants.clone() {
                    e.identites.insert(cible.compte, identifiants);
                }
                // Comme `ailleurs` : la veille relit le dossier sélectionné,
                // qui doit redevenir celui que l'utilisateur regarde.
                let avant = e.client.selection().map(str::to_string);
                let resultat = self.rapatrier(e, &annulation, &cible);
                let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                if let Some(avant) = avant {
                    let _ = assurer_selection(&mut e.client, &avant);
                }
                Some(match resultat {
                    Ok(rapport) => Issue::Rapatrie { cible: cible.compte, chemin_cible: cible.chemin, rapport },
                    Err(err) => {
                        let issue = self.echec_de_tri(e, cible.compte, err);
                        if let Issue::Echec { message, .. } = &issue {
                            self.remettre(Issue::Rapatrie {
                                cible: cible.compte,
                                chemin_cible: cible.chemin.clone(),
                                rapport: Rapport { erreurs: vec![message.clone()], ..Default::default() },
                            });
                        }
                        issue
                    }
                })
            }
            Commande::ViderDossiers { chemins } => {
                let mut nombre = 0u32;
                let mut echec_dossier = None;
                for chemin in &chemins {
                    match e.client.vider(chemin) {
                        Ok(k) => {
                            nombre += k;
                            // Vide sur le serveur, vide dans l'index : la liste
                            // affichée se vide avec lui, sans attendre la
                            // prochaine synchronisation du dossier.
                            if let Ok(id) = e.magasin.dossier_id(compte, chemin) {
                                let _ = e.magasin.retirer_tout(id);
                            }
                        }
                        Err(err) => {
                            echec_dossier = Some((chemin.clone(), err));
                            break;
                        }
                    }
                }
                // Les compteurs des dossiers vidés ont changé.
                let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                Some(match echec_dossier {
                    None => Issue::Vide { nombre },
                    Some((chemin, err)) => {
                        let echec_imap = Echec::Imap(err);
                        echec("tri", format!("vidage de {chemin} : {echec_imap}"), &echec_imap)
                    }
                })
            }
            Commande::Effacer { chemin, validite, uids } => {
                let resultat = crate::purge::effacer(&mut e.client, &chemin, validite, &uids);
                if resultat.is_ok() {
                    // Effacés du serveur, effacés de l'index : la liste suit
                    // sans attendre la prochaine synchronisation du dossier.
                    if let Ok(id) = e.magasin.dossier_id(compte, &chemin) {
                        let _ = e.magasin.retirer(id, &uids);
                    }
                }
                let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                Some(match resultat {
                    Ok(()) => Issue::Efface { chemin, nombre: uids.len() as u32, erreur: String::new() },
                    Err(err) => {
                        let issue = echec("tri", format!("effacement dans {chemin} : {err}"), &err);
                        // Avant l'échec, qui peut fermer la session : l'interface
                        // doit remettre les lignes quoi qu'il arrive ensuite.
                        if let Issue::Echec { message, .. } = &issue {
                            self.remettre(Issue::Efface { chemin, nombre: 0, erreur: message.clone() });
                        }
                        issue
                    }
                })
            }
            Commande::PreparerPurge { chemin, criteres, numero } => {
                Some(match crate::purge::chercher(&mut e.client, &chemin, &criteres) {
                    Ok((validite, uids)) => {
                        Issue::PurgePreparee { chemin, numero, validite, uids, erreur: String::new() }
                    }
                    Err(err) => {
                        let issue = echec("tri", format!("décompte dans {chemin} : {err}"), &err);
                        if let Issue::Echec { message, .. } = &issue {
                            let erreur = message.clone();
                            self.remettre(Issue::PurgePreparee {
                                chemin,
                                numero,
                                validite: 0,
                                uids: Vec::new(),
                                erreur,
                            });
                        }
                        issue
                    }
                })
            }
            Commande::CreerDossier { parent, chemin, nom } => {
                Some(match e.client.creer(&chemin) {
                    Ok(()) => {
                        // L'abonnement n'est qu'une commodité pour les autres
                        // logiciels : son refus n'annule pas la création.
                        let _ = e.client.abonner(&chemin);
                        let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                        Issue::DossierCree { parent, chemin, nom }
                    }
                    Err(err) => {
                        let echec_imap = Echec::Imap(err);
                        echec("dossier", format!("création de « {nom} » : {echec_imap}"), &echec_imap)
                    }
                })
            }
            Commande::EffacerDossiers { chemins } => {
                let mut erreur = None;
                for chemin in &chemins {
                    if let Err(err) = e.client.supprimer_dossier(chemin) {
                        erreur = Some((chemin.clone(), err));
                        break;
                    }
                    if e.ouvert.as_deref() == Some(chemin.as_str()) {
                        e.ouvert = None;
                    }
                }
                // L'arborescence relue retire de l'index ce qui n'est plus sur le
                // serveur, effacé ou non.
                let _ = synchro::arborescence(&mut e.client, &e.magasin, compte);
                Some(match erreur {
                    None => Issue::Arborescence,
                    Some((chemin, err)) => {
                        let echec_imap = Echec::Imap(err);
                        echec("dossier", format!("effacement de « {chemin} » : {echec_imap}"), &echec_imap)
                    }
                })
            }
            Commande::RenommerDossier { ancien, nouveau, nom, separateur } => {
                let adresse = e.magasin.compte_par_id(compte).ok().flatten().map(|c| c.adresse).unwrap_or_default();
                Some(
                    match synchro::renommer_dossier(
                        &mut e.client, &e.magasin, compte, &adresse, &ancien, &nouveau, &separateur,
                    ) {
                        Ok(()) => {
                            // La veille et le dernier message lu suivent leur
                            // dossier sous son nouveau nom.
                            let apres = |chemin: &str| {
                                crate::protocole::chemin_apres_renommage(chemin, &ancien, &nouveau, &separateur)
                            };
                            if let Some(chemin) = e.ouvert.as_deref().and_then(apres) {
                                e.ouvert = Some(chemin);
                            }
                            if let Some((chemin, ..)) = e.dernier.as_mut() {
                                if let Some(nouveau_chemin) = apres(chemin.as_str()) {
                                    *chemin = nouveau_chemin;
                                }
                            }
                            Issue::DossierRenomme { ancien, nouveau, nom, separateur }
                        }
                        Err(err) => echec("dossier", format!("renommage en « {nom} » : {err}"), &err),
                    },
                )
            }
            Commande::Reprendre(identites) => {
                e.identites.extend(identites);
                self.reprendre(e)
            }
            Commande::Preparer { chemin, uid, mode, jeton, autres } => {
                Some(match self.preparer(e, &chemin, uid, &mode, &autres) {
                    Ok(p) => Issue::Prepare { jeton, contenu: serde_json::to_string(&p).unwrap_or_default() },
                    Err(message) => Issue::EchecRedaction { jeton, message },
                })
            }
            Commande::Envoyer { redaction, identifiants: _ } if redaction.envoi_differe > maintenant() => {
                let jeton = redaction.jeton.clone();
                Some(match self.programmer(e, &redaction) {
                    Ok(()) => Issue::Programme { jeton, echeance: redaction.envoi_differe },
                    Err(message) => Issue::EchecRedaction { jeton, message },
                })
            }
            Commande::Envoyer { redaction, identifiants } => self.lancer_envoi(redaction, identifiants),
            Commande::ApresEnvoi { redaction, copie } => {
                let avertissement = self.apres_envoi(e, &redaction, &copie);
                Some(Issue::Envoye { jeton: redaction.jeton, avertissement })
            }
            Commande::Brouillon { redaction } => {
                let jeton = redaction.jeton.clone();
                match self.deposer_brouillon(e, &redaction) {
                    // Enregistré dès qu'il est déposé (#178) : la fenêtre de
                    // rédaction le sait aussitôt, et un « Envoyer » qui
                    // attendait peut partir. Le retrait de la version
                    // précédente vient après ; il peut faire attendre le
                    // serveur longtemps — son index plein texte occupé, une
                    // minute puis la session coupée, le 16/11 —, sans plus
                    // retenir la rédaction.
                    Ok((uid, chemin)) => {
                        self.remettre(Issue::BrouillonEnregistre { jeton, uid, compte: self.compte, chemin });
                        self.apres_brouillon(e, &redaction)
                    }
                    Err(message) => Some(Issue::EchecRedaction { jeton, message }),
                }
            }
            Commande::Signale => {
                let chemin = dossier_surveille(e);
                let ouvert = e.ouvert.as_deref() == Some(chemin.as_str());
                match synchro::synchroniser(&mut e.client, &e.magasin, compte, &chemin) {
                    Ok(bilan) if bilan.change_la_liste() && ouvert => Some(Issue::Dossier { chemin, veille: true }),
                    // Boîte de réception surveillée en fond : ses compteurs ont
                    // changé, l'arborescence est à relire.
                    Ok(bilan) if bilan.change_la_liste() => Some(Issue::Arborescence),
                    Ok(_) => None,
                    Err(err) => Some(echec("reseau", format!("nouveaux messages : {err}"), &err)),
                }
            }
            Commande::Veille => {
                if let Err(err) = synchro::arborescence(&mut e.client, &e.magasin, compte) {
                    return Some(echec("reseau", format!("veille : {err}"), &err));
                }
                // Une reprise faite pendant la veille se remet à part ; la
                // veille continue.
                if let Some(issue) = self.reprendre(e) {
                    if matches!(issue, Issue::Echec { session_perdue: true, .. }) {
                        return Some(issue);
                    }
                    self.remettre(issue);
                }
                // La boîte de réception, quand elle n'est pas le dossier
                // ouvert : un compte que l'on ne regarde pas, ou la boîte de
                // réception unifiée, ne la voyaient changer que par la
                // notification du serveur (IDLE) ; qu'elle manque, et le
                // courrier n'arrivait plus qu'au redémarrage — la pastille
                // comptait des messages que la liste ne montrait pas
                // (30/10/2026). Son `SELECT` dit s'il y a du neuf : elle n'est
                // relue qu'alors. Avant le dossier ouvert, qui reste ainsi
                // sélectionné.
                if e.ouvert.as_deref() != Some("INBOX") {
                    let relire = match reception_a_change(&mut e.client, &e.magasin, compte) {
                        Ok(relire) => relire,
                        Err(err) => return Some(echec("reseau", format!("veille : {err}"), &err)),
                    };
                    if relire {
                        if let Err(err) = synchro::synchroniser(&mut e.client, &e.magasin, compte, "INBOX") {
                            return Some(echec("reseau", format!("veille : {err}"), &err));
                        }
                    }
                }
                match e.ouvert.clone() {
                    Some(chemin) => Some(match synchro::synchroniser(&mut e.client, &e.magasin, compte, &chemin) {
                        Ok(bilan) => {
                            // Catégories posées depuis Outlook (Microsoft 365) :
                            // la liste se relit si l'une a changé.
                            let categories = self.categories_graph(e, &chemin).unwrap_or(false);
                            if bilan.change_la_liste() || categories {
                                Issue::Dossier { chemin, veille: true }
                            } else {
                                Issue::Arborescence
                            }
                        }
                        Err(err) => echec("reseau", format!("veille : {err}"), &err),
                    }),
                    None => Some(Issue::Arborescence),
                }
            }
        }
    }

    /// Jeton Graph et identifiant Graph d'un dossier d'un compte Microsoft
    /// 365 ; `None` pour un autre compte.
    fn graph_du_dossier(&self, e: &mut Etabli, chemin: &str) -> Result<Option<(String, String)>, String> {
        let Some(jetons) = e.graph.clone() else {
            return Ok(None);
        };
        let jeton =
            crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_ENVOI).map_err(|x| x.to_string())?;
        let id = match e.dossiers_graph.get(chemin) {
            Some(id) => id.clone(),
            None => {
                let separateur = e
                    .magasin
                    .dossiers(self.compte)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|d| d.chemin == chemin)
                    .map(|d| d.separateur)
                    .unwrap_or_default();
                let id = crate::microsoft::dossier_graph(&jeton, chemin, &separateur).map_err(|x| x.to_string())?;
                e.dossiers_graph.insert(chemin.to_string(), id.clone());
                id
            }
        };
        Ok(Some((jeton, id)))
    }

    /// Catégories d'Outlook d'un dossier d'un compte Microsoft 365 (0.9.0) :
    /// lues dans Graph depuis le dernier passage, posées dans l'index d'après
    /// le `Message-ID`. Un nom que le catalogue ne connaît pas y entre, en
    /// gris. Rend vrai si un message a changé ; rien pour un autre compte.
    fn categories_graph(&self, e: &mut Etabli, chemin: &str) -> Result<bool, String> {
        let Some((jeton, id_graph)) = self.graph_du_dossier(e, chemin)? else {
            return Ok(false);
        };
        let compte = self.compte;
        let lien = e.magasin.lien_delta(compte, chemin).map_err(|x| x.to_string())?;
        let (vus, nouveau) = crate::microsoft::categories_delta(&jeton, &id_graph, &lien).map_err(|x| x.to_string())?;
        let boite = boite_categories(&e.magasin, compte, chemin);
        let (valeur, serveur) = e.magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let mut catalogue = Catalogue::lire(&valeur);
        let mut ajoute = false;
        let mut mot_cle_de = |nom: &str, catalogue: &mut Catalogue| -> Option<String> {
            let liste = catalogue.liste();
            if let Some(c) =
                liste.iter().find(|c| c.nom.eq_ignore_ascii_case(nom) || c.mot_cle.eq_ignore_ascii_case(nom))
            {
                return Some(c.mot_cle.clone());
            }
            let pris: Vec<String> = liste.iter().map(|c| c.mot_cle.clone()).collect();
            let mot_cle = categories::mot_cle_pour(nom, &pris);
            let nouvelle = categories::Categorie {
                mot_cle: mot_cle.clone(),
                nom: nom.to_string(),
                couleur: categories::COULEUR_INCONNUE.to_string(),
            };
            catalogue.appliquer(&categories::Changement::Poser(nouvelle)).ok()?;
            ajoute = true;
            Some(mot_cle)
        };
        let trouvees: Vec<(String, Vec<String>)> = vus
            .iter()
            .map(|(mid, noms)| (mid.clone(), noms.iter().filter_map(|n| mot_cle_de(n, &mut catalogue)).collect()))
            .collect();
        // Couleurs d'Outlook, si la lecture des réglages est autorisée :
        // elles colorent les catégories restées grises.
        if let Ok(Some(couleurs)) = self.lire_couleurs_outlook(e, false) {
            ajoute |= colorer(&mut catalogue, &couleurs, false);
        }
        if ajoute {
            let _ = e.magasin.poser_catalogue(compte, &boite, &catalogue.ecrire(), serveur);
        }
        let connues: Vec<String> = catalogue.liste().into_iter().map(|c| c.mot_cle).collect();
        let dossier = e.magasin.dossier_id(compte, chemin).map_err(|x| x.to_string())?;
        let change = e.magasin.poser_categories_trouvees(dossier, &trouvees, &connues).map_err(|x| x.to_string())?;
        if !nouveau.is_empty() {
            let _ = e.magasin.poser_lien_delta(compte, chemin, &nouveau);
        }
        Ok(change)
    }

    /// Couleurs des catégories d'Outlook (0.9.0), relues au plus toutes les
    /// trente minutes. Sans autorisation de lire les réglages de la boîte, la
    /// session n'en redemande pas. `forcer` : relues quoi qu'il en soit, et un
    /// refus rendu en erreur.
    fn lire_couleurs_outlook(&self, e: &mut Etabli, forcer: bool) -> Result<Option<Vec<(String, String)>>, String> {
        let Some(jetons) = e.graph.clone() else {
            return Ok(None);
        };
        if !forcer {
            if e.couleurs_refusees {
                return Ok(None);
            }
            if let Some((quand, couleurs)) = &e.couleurs {
                if quand.elapsed() < COULEURS_OUTLOOK {
                    return Ok(Some(couleurs.clone()));
                }
            }
        }
        let lues = crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_REGLAGES)
            .and_then(|jeton| crate::microsoft::couleurs_categories(&jeton));
        match lues {
            Ok(couleurs) => {
                e.couleurs = Some((Instant::now(), couleurs.clone()));
                e.couleurs_refusees = false;
                Ok(Some(couleurs))
            }
            Err(x) if forcer => Err(x.to_string()),
            // Le réseau : on réessaiera au passage suivant.
            Err(crate::microsoft::ErreurOAuth::Reseau(_)) => Ok(None),
            Err(_) => {
                e.couleurs_refusees = true;
                Ok(None)
            }
        }
    }

    /// Reprend toutes les couleurs d'Outlook dans le catalogue de la boîte,
    /// après l'autorisation (« Relier à Outlook… »), et complète la liste
    /// d'Outlook des catégories créées dans MMail.
    fn reprendre_couleurs(&self, e: &mut Etabli) -> Result<(), String> {
        let Some(couleurs) = self.lire_couleurs_outlook(e, true)? else {
            return Err("ce compte ne passe pas par Microsoft 365".into());
        };
        let compte = self.compte;
        let boite = boite_categories(&e.magasin, compte, "INBOX");
        let (valeur, serveur) = e.magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let mut catalogue = Catalogue::lire(&valeur);
        if colorer(&mut catalogue, &couleurs, true) {
            e.magasin.poser_catalogue(compte, &boite, &catalogue.ecrire(), serveur).map_err(|x| x.to_string())?;
        }
        // Les catégories créées dans MMail entrent dans la liste d'Outlook ;
        // celles d'origine (les cinq de MMail et de Thunderbird) non : la
        // liste d'Outlook sert aussi aux autres postes.
        let voulues: Vec<(String, Option<String>)> = catalogue
            .liste()
            .into_iter()
            .filter(|c| !categories::est_d_origine(&c.mot_cle))
            .map(|c| {
                let connue = !c.couleur.eq_ignore_ascii_case(categories::COULEUR_INCONNUE);
                (c.nom, connue.then_some(c.couleur))
            })
            .collect();
        if let Some(jetons) = e.graph.clone() {
            let jeton =
                crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_REGLAGES).map_err(|x| x.to_string())?;
            if crate::microsoft::completer_liste(&jeton, &voulues).map_err(|x| x.to_string())? > 0 {
                e.couleurs = None;
            }
        }
        Ok(())
    }

    /// Règles de la boîte de réception d'Outlook (0.9.0) : celles des filtres
    /// « aussi dans Outlook » du compte, créées, mises à jour ou retirées.
    /// Sans l'autorisation de modifier les réglages de la boîte, rien ne part ;
    /// l'interface le dit si un filtre le voulait.
    fn accorder_regles(&self, e: &mut Etabli) -> Issue {
        let adresse = e.magasin.compte_par_id(self.compte).ok().flatten().map(|c| c.adresse).unwrap_or_default();
        let filtres = crate::filtres::lire(&e.magasin.filtres().unwrap_or_default()).unwrap_or_default();
        let (voulues, refus) = crate::microsoft::regles_voulues(&filtres, &adresse);
        let issue = |ecritures: usize, erreur: Option<String>, a_autoriser: bool| Issue::Regles {
            envoyes: if erreur.is_none() && !a_autoriser { voulues.len() } else { 0 },
            ecritures,
            refus: refus.clone(),
            erreur,
            a_autoriser,
        };
        let Some(jetons) = e.graph.clone() else {
            return issue(0, None, false);
        };
        let jeton = match crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_REGLAGES) {
            Ok(jeton) => jeton,
            Err(crate::microsoft::ErreurOAuth::Reseau(message)) => return issue(0, Some(message), false),
            // Pas d'autorisation : à dire seulement si un filtre attend.
            Err(_) => return issue(0, None, !voulues.is_empty()),
        };
        let separateur = e
            .magasin
            .dossiers(self.compte)
            .unwrap_or_default()
            .into_iter()
            .map(|d| d.separateur)
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        match crate::microsoft::accorder_regles(&jeton, &voulues, &separateur) {
            Ok(ecritures) => issue(ecritures, None, false),
            Err(x) => issue(0, Some(x.to_string()), false),
        }
    }

    /// Réponse automatique d'absence de la boîte : enregistrée si `reglage`,
    /// puis relue. En échec, le motif, et si l'autorisation manque.
    fn absence(
        &self,
        e: &Etabli,
        reglage: Option<crate::microsoft::absence::Reglage>,
    ) -> Result<crate::microsoft::absence::Absence, (String, bool)> {
        use crate::microsoft::{self as ms, ErreurOAuth};
        let Some(jetons) = e.graph.as_ref() else {
            let Some(p) = e.acces.as_ref().filter(|p| p.oauth.is_none()) else {
                return Err(("la réponse automatique de ce compte ne se règle pas dans MMail".into(), false));
            };
            return match reglage {
                Some(r) => crate::absence_sieve::poser(&p.hote, &p.utilisateur, &p.mot_de_passe, &r),
                None => crate::absence_sieve::lire(&p.hote, &p.utilisateur, &p.mot_de_passe),
            }
            .map_err(|x| (format!("{x} (filtres de {}, port {})", p.hote, crate::sieve::PORT), false));
        };
        let jeton = ms::jeton_acces(jetons, ms::PORTEE_REGLAGES)
            .map_err(|x| (x.to_string(), !matches!(x, ErreurOAuth::Reseau(_))))?;
        match reglage {
            Some(r) => ms::absence::poser(&jeton, &r),
            None => ms::absence::lire(&jeton),
        }
        .map_err(|x| (x.to_string(), false))
    }

    /// Reporte un changement du catalogue dans la liste des catégories
    /// d'Outlook (0.9.0), si les réglages de la boîte sont autorisés ; sans
    /// cette autorisation, rien, et la session ne la redemande pas. Le gris
    /// d'attente de MMail n'est pas une couleur : il ne recolore rien.
    fn reporter_vers_outlook(
        &self,
        e: &mut Etabli,
        avant: Option<&Categorie>,
        apres: Option<&Categorie>,
    ) -> Result<(), String> {
        let Some(jetons) = e.graph.clone() else {
            return Ok(());
        };
        if (avant.is_none() && apres.is_none()) || e.couleurs_refusees {
            return Ok(());
        }
        let jeton = match crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_REGLAGES) {
            Ok(jeton) => jeton,
            Err(crate::microsoft::ErreurOAuth::Reseau(message)) => return Err(message),
            Err(_) => {
                e.couleurs_refusees = true;
                return Ok(());
            }
        };
        let decrire = |c: &Categorie| {
            let couleur = c.couleur.clone();
            (c.nom.clone(), (!couleur.eq_ignore_ascii_case(categories::COULEUR_INCONNUE)).then_some(couleur))
        };
        let (avant, apres) = (avant.map(decrire), apres.map(decrire));
        crate::microsoft::reporter_categorie(
            &jeton,
            avant.as_ref().map(|(n, k)| (n.as_str(), k.as_deref())),
            apres.as_ref().map(|(n, k)| (n.as_str(), k.as_deref())),
        )
        .map_err(|x| x.to_string())?;
        // La liste d'Outlook a pu changer : relue au prochain passage.
        e.couleurs = None;
        Ok(())
    }

    /// Renomme une catégorie sur les messages de la boîte Microsoft 365 qui
    /// la portent (0.9.0).
    fn renommer_categorie_graph(&self, e: &mut Etabli, ancien: &str, nouveau: &str) -> Result<(), String> {
        let Some(jetons) = e.graph.clone() else {
            return Ok(());
        };
        let jeton =
            crate::microsoft::jeton_acces(&jetons, crate::microsoft::PORTEE_ENVOI).map_err(|x| x.to_string())?;
        crate::microsoft::renommer_categorie(&jeton, ancien, nouveau).map_err(|x| x.to_string())?;
        Ok(())
    }

    /// Pose ou retire une catégorie par Graph (Microsoft 365, 0.9.0) : sur
    /// chaque message, retrouvé par son `Message-ID` dans le dossier, sous le
    /// nom que le catalogue donne au mot-clé.
    fn marquer_categorie_graph(
        &self,
        e: &mut Etabli,
        chemin: &str,
        uids: &[u32],
        mot_cle: &str,
        present: bool,
    ) -> Result<(), String> {
        let Some((jeton, id_graph)) = self.graph_du_dossier(e, chemin)? else {
            return Err("compte sans Graph".into());
        };
        let compte = self.compte;
        let boite = boite_categories(&e.magasin, compte, chemin);
        let (valeur, _) = e.magasin.catalogue(compte, &boite).ok().flatten().unwrap_or_default();
        let nom = Catalogue::lire(&valeur)
            .liste()
            .into_iter()
            .find(|c| c.mot_cle.eq_ignore_ascii_case(mot_cle))
            .map(|c| c.nom)
            .unwrap_or_else(|| mot_cle.to_string());
        let dossier = e.magasin.dossier_id(compte, chemin).map_err(|x| x.to_string())?;
        let mut sans_id = 0;
        for uid in uids {
            let message_id = e.magasin.message(dossier, *uid).ok().flatten().map(|m| m.message_id).unwrap_or_default();
            if message_id.is_empty() {
                sans_id += 1;
                continue;
            }
            crate::microsoft::poser_categorie(&jeton, &message_id, Some(&id_graph), &nom, present)
                .map_err(|x| x.to_string())?;
        }
        if sans_id > 0 {
            return Err(format!("{sans_id} message(s) sans Message-ID : Graph ne sait pas les retrouver"));
        }
        Ok(())
    }

    /// Défait un déplacement (Ctrl+Z) : les messages de `annulation`,
    /// retrouvés là où il les a mis, retournent dans `cible` — dans cette
    /// boîte par le serveur, ou vers une autre comme tout déplacement entre
    /// boîtes. Le rapport compte les introuvables dans `absents`.
    fn rapatrier(&self, e: &mut Etabli, annulation: &Annulation, cible: &Cible) -> Result<Rapport, Echec> {
        let (uids, absents) = retrouver(&mut e.client, annulation)?;
        let mut rapport = if uids.is_empty() {
            Rapport::default()
        } else if cible.compte == self.compte {
            deplacement::dans_la_boite(
                &mut e.client, &e.magasin, self.compte, &annulation.chemin, &uids, &cible.chemin,
            )?
        } else {
            self.entre_boites(e, &annulation.chemin, &uids, cible)?
        };
        rapport.absents += absents;
        Ok(rapport)
    }

    fn entre_boites(&self, e: &mut Etabli, source: &str, uids: &[u32], cible: &Cible) -> Result<Rapport, Echec> {
        let annexe = annexe(e, cible.compte)?;
        // L'annexe est retirée le temps de l'opération : les deux sessions
        // sont empruntées en même temps.
        let mut annexe = annexe;
        let resultat = deplacement::entre_boites(
            &mut e.client, &mut annexe, &e.magasin, self.compte, source, uids, cible.compte, &cible.chemin,
            &self.atelier,
        );
        e.annexes.insert(cible.compte, annexe);
        resultat
    }

    /// Reprend les déplacements interrompus dont ce compte est la source.
    fn reprendre(&self, e: &mut Etabli) -> Option<Issue> {
        let operations = e.magasin.operations(self.compte).ok()?;
        if operations.is_empty() {
            return None;
        }
        let mut erreurs = Vec::new();
        let mut soldees = 0;
        for operation in operations {
            if !e.identites.contains_key(&operation.compte_cible) {
                // Cible pas encore connectée : la reprise attendra.
                continue;
            }
            let mut annexe = match annexe(e, operation.compte_cible) {
                Ok(a) => a,
                Err(err) => {
                    erreurs.push(err.to_string());
                    continue;
                }
            };
            let resultat = deplacement::reprendre(&mut e.client, &mut annexe, &e.magasin, &operation);
            e.annexes.insert(operation.compte_cible, annexe);
            match resultat {
                Ok(()) => soldees += 1,
                Err(err) => {
                    let _ = e.magasin.noter_echec_operation(operation.id, &err.to_string());
                    if err.reseau() && e.client.noop().is_err() {
                        return Some(echec("reseau", format!("reprise : {err}"), &err));
                    }
                    e.annexes.remove(&operation.compte_cible);
                    erreurs.push(err.to_string());
                }
            }
        }
        if soldees == 0 && erreurs.is_empty() {
            return None;
        }
        let _ = synchro::arborescence(&mut e.client, &e.magasin, self.compte);
        Some(Issue::Repris { rapport: Rapport { deplaces: soldees, absents: 0, erreurs, ..Default::default() } })
    }

    /// Un déplacement a échoué : si c'est la boîte cible qui a lâché, la
    /// session de la source reste valable.
    fn echec_de_tri(&self, e: &mut Etabli, cible: i64, err: Echec) -> Issue {
        if err.reseau() {
            e.annexes.remove(&cible);
            if e.client.noop().is_ok() {
                return Issue::Echec {
                    etape: "tri",
                    message: format!(
                        "déplacement interrompu ({err}) : ce qui n'a pas été déplacé est resté à sa place"
                    ),
                    session_perdue: false,
                };
            }
        }
        echec("tri", format!("déplacement : {err}"), &err)
    }
}

/// Ce qui met fin à l'attente du fil d'un compte.
enum Reveil {
    Commande(Commande),
    Veille,
    /// Le serveur a signalé un changement du dossier ouvert.
    Signal,
    /// L'interface a lâché la session.
    Fermee,
    Perdue(Issue),
}

/// Vrai si la boîte de réception a changé depuis sa dernière lecture : son
/// `SELECT` annonce une autre UIDVALIDITY, un autre UIDNEXT ou un autre
/// nombre de messages que l'index. Léger — ni drapeaux ni en-têtes —, et à
/// jour : le `STATUS` d'une boîte que la session tient sélectionnée peut ne
/// pas l'être (RFC 3501, § 6.3.10) ; au banc, il ne voyait pas le message
/// arrivé.
fn reception_a_change(client: &mut Client, magasin: &Magasin, compte: i64) -> Result<bool, Echec> {
    let Ok(id) = magasin.dossier_id(compte, "INBOX") else {
        return Ok(false);
    };
    let Some(local) = magasin.dossier(id)? else {
        return Ok(false);
    };
    let (messages, _, _) = magasin.statistiques_dossier(id)?;
    let etat = client.selectionner("INBOX", None)?.etat;
    Ok(etat.uid_validity != local.uid_validity || etat.uid_next != local.uid_next || etat.messages != messages)
}

/// Dossier qu'un compte surveille en `IDLE` : celui qu'on y a ouvert, à défaut
/// sa boîte de réception.
fn dossier_surveille(e: &Etabli) -> String {
    e.ouvert.clone().unwrap_or_else(|| "INBOX".into())
}

/// Vrai si une ligne reçue pendant `IDLE` annonce un changement du dossier :
/// message arrivé ou retiré, drapeaux changés. « * OK Still here » n'en est pas un.
fn signale_un_changement(ligne: &str) -> bool {
    let ligne = ligne.to_ascii_uppercase();
    ligne.starts_with("* ")
        && (ligne.ends_with(" EXISTS")
            || ligne.ends_with(" EXPUNGE")
            || ligne.starts_with("* VANISHED")
            || ligne.contains(" FETCH "))
}

/// Le message entier : gardé sur le poste, ou dernier lu par ce fil, sinon relu
/// sur le serveur. Une pièce jointe, une réponse, un transfert ou une
/// confirmation de lecture ne retéléchargent plus un message déjà là.
fn message_entier(e: &mut Etabli, profil: &str, compte: i64, chemin: &str, uid: u32) -> Result<Vec<u8>, Echec> {
    let id = e.magasin.dossier_id(compte, chemin)?;
    if let Some((mid, _)) = e.magasin.garde_sur_le_poste(id, uid)? {
        if let Some(octets) = Cache::du_profil(profil).lire(mid) {
            return Ok(octets);
        }
    }
    let validite = e.magasin.dossier(id)?.map(|d| d.uid_validity).unwrap_or(0);
    if let Some((c, v, u, octets)) = &e.dernier {
        if c == chemin && *v == validite && *u == uid {
            return Ok(octets.clone());
        }
    }
    assurer_selection(&mut e.client, chemin)?;
    let octets = e.client.corps(uid)?;
    e.dernier = Some((chemin.to_string(), validite, uid, octets.clone()));
    Ok(octets)
}

/// En-têtes lus sur les messages du dossier des envois différés.
const CHAMPS_DIFFERE: &str = "X-MMAIL-ENVOI-DIFFERE X-MMAIL-POSTE-DIFFERE MESSAGE-ID";

/// Au-delà, une réservation qui n'a pas abouti est tenue pour un envoi
/// interrompu (arrêt du poste, réponse perdue).
const RESERVATION_MAX: i64 = 10 * 60;

/// Sur un serveur sans CONDSTORE, délai après l'échéance au-delà duquel un
/// autre poste que celui d'origine envoie le message (celui-ci est fermé).
const RELAIS_AUTRE_POSTE: i64 = 15 * 60;

/// Identifiant du poste et du profil qui programment un envoi différé : deux
/// sessions d'un même serveur RDS n'ont pas le même.
fn poste_differe(profil: &str) -> String {
    let empreinte =
        aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, format!("{}\n{profil}", crate::poste::nom()).as_bytes());
    empreinte.as_ref()[..8].iter().map(|o| format!("{o:02x}")).collect()
}

/// Valeur d'un champ dans les en-têtes lus par `champs`.
fn champ_differe(brut: &[u8], nom: &str) -> Option<String> {
    let texte = String::from_utf8_lossy(brut);
    texte.lines().find_map(|ligne| {
        let (cle, valeur) = ligne.split_once(':')?;
        cle.trim().eq_ignore_ascii_case(nom).then(|| valeur.trim().to_string())
    })
}

/// Messages du dossier des envois différés arrivés à échéance, avec leur
/// `MODSEQ`. Sont exclus ceux qu'un client a réservés (`\Draft`) ou retirés
/// (`\Deleted`, réservation des versions antérieures à la 0.6.4) ; et, sur un
/// serveur sans CONDSTORE — où la réservation ne départage pas deux postes —,
/// ceux qu'un autre poste a programmés, tant qu'il a le temps de les envoyer.
fn differes_echus(
    entetes: &[crate::protocole::Entete],
    maintenant: i64,
    condstore: bool,
    poste: &str,
) -> Vec<(u32, u64)> {
    entetes
        .iter()
        .filter(|en| !en.supprime() && !en.reserve())
        .filter(|en| {
            let Some(echeance) = redaction::echeance(&en.brut) else { return false };
            if echeance > maintenant {
                return false;
            }
            condstore
                || maintenant >= echeance + RELAIS_AUTRE_POSTE
                || champ_differe(&en.brut, redaction::ENTETE_POSTE).is_none_or(|p| p == poste)
        })
        .map(|en| (en.uid, en.modseq))
        .collect()
}

/// Messages réservés dont l'envoi n'a pas abouti : `vus` garde l'heure où ce
/// fil a vu chacun réservé pour la première fois ; rend ceux qui le sont
/// depuis `RESERVATION_MAX`, avec leur `Message-ID`.
fn differes_interrompus(
    entetes: &[crate::protocole::Entete],
    vus: &mut HashMap<u32, i64>,
    maintenant: i64,
) -> Vec<(u32, String)> {
    let reserves: Vec<(u32, String)> = entetes
        .iter()
        .filter(|en| en.reserve() && !en.supprime() && redaction::echeance(&en.brut).is_some())
        .map(|en| (en.uid, champ_differe(&en.brut, "Message-ID").unwrap_or_default()))
        .collect();
    vus.retain(|uid, _| reserves.iter().any(|(u, _)| u == uid));
    reserves
        .into_iter()
        .filter(|(uid, _)| maintenant - *vus.entry(*uid).or_insert(maintenant) >= RESERVATION_MAX)
        .collect()
}

/// Session annexe ouverte sur une autre boîte, retirée de la réserve pour
/// l'opération en cours.
fn annexe(e: &mut Etabli, compte: i64) -> Result<Client, Echec> {
    if let Some(mut client) = e.annexes.remove(&compte) {
        // Gardée depuis le dernier déplacement : le serveur a pu la fermer
        // entre-temps (Dovecot coupe une session inactive). Un premier dépôt
        // échouait alors, et les messages suivants n'étaient pas traités.
        if client.noop().is_ok() {
            return Ok(client);
        }
    }
    let identifiants = e
        .identites
        .get(&compte)
        .cloned()
        .ok_or_else(|| Echec::Imap(Erreur::Refuse("boîte cible non connectée".into())))?;
    Ok(ouvrir_imap(&identifiants)?)
}

// ------------------------------------------------------------- rédaction

impl Travail {
    /// Chemin du dossier de ce compte qui tient un rôle (« Drafts », « Sent »,
    /// « Trash ») : cf. `dossier_de_role`.
    fn dossier_de_role(&self, e: &Etabli, role: &str) -> Option<String> {
        dossier_de_role(&e.magasin.dossiers(self.compte).ok()?, role)
    }

    /// Fait une opération dans un autre dossier que celui qui est sélectionné,
    /// puis y revient : la veille relit le dossier sélectionné, qui doit rester
    /// celui que l'utilisateur regarde.
    fn ailleurs<T>(
        &self,
        e: &mut Etabli,
        chemin: &str,
        operation: impl FnOnce(&mut Client) -> Result<T, Erreur>,
    ) -> Result<T, String> {
        let avant = e.client.selection().map(str::to_string);
        assurer_selection(&mut e.client, chemin).map_err(|x| x.to_string())?;
        let resultat = operation(&mut e.client).map_err(|x| x.to_string());
        if let Some(avant) = avant {
            let _ = assurer_selection(&mut e.client, &avant);
        }
        resultat
    }

    /// Dossier des envois différés (« Envoi différé », à la racine), créé au
    /// besoin si `creer`.
    fn dossier_differe(&self, e: &mut Etabli, creer: bool) -> Result<Option<String>, String> {
        let trouve = e
            .magasin
            .dossiers(self.compte)
            .map_err(|x| x.to_string())?
            .into_iter()
            .find(|d| d.profondeur == 0 && d.nom == DOSSIER_DIFFERE)
            .map(|d| d.chemin);
        if trouve.is_some() || !creer {
            return Ok(trouve);
        }
        let chemin = crate::protocole::encoder_utf7(DOSSIER_DIFFERE);
        e.client.creer(&chemin).map_err(|x| format!("création de « {DOSSIER_DIFFERE} » : {x}"))?;
        synchro::arborescence(&mut e.client, &e.magasin, self.compte).map_err(|x| x.to_string())?;
        Ok(Some(chemin))
    }

    /// Retire définitivement un message repris (brouillon, envoi différé) :
    /// il est remplacé par ce qui vient d'être enregistré ou envoyé.
    ///
    /// Jamais dans un autre compte que celui du brouillon (0.6.24) : changer
    /// l'expéditeur en rédaction gardait l'UID du brouillon du premier compte,
    /// et ce numéro, purgé dans les brouillons du second, y aurait retiré un
    /// autre message. Le brouillon du premier compte, lui, part à sa corbeille
    /// par la fenêtre de rédaction.
    fn effacer_repris(&self, e: &mut Etabli, r: &Redaction) -> Result<(), String> {
        if !brouillon_du_compte(r, self.compte) {
            return Ok(());
        }
        let chemin = if r.brouillon_chemin.is_empty() {
            self.dossier_de_role(e, "Drafts").ok_or("ce compte n'a pas de dossier des brouillons")?
        } else {
            r.brouillon_chemin.clone()
        };
        let uid = r.brouillon_uid;
        self.ailleurs(e, &chemin, |c| c.supprimer(&[uid]))
    }

    /// Répond à une demande de confirmation de lecture, puis pose `$MDNSent`
    /// pour qu'elle ne soit plus posée — ici ni ailleurs.
    fn confirmer(&self, e: &mut Etabli, chemin: &str, uid: u32, id: Option<Identifiants>) -> Result<(), String> {
        if let Some(id) = id {
            let octets = message_entier(e, &self.profil, self.compte, chemin, uid).map_err(|x| x.to_string())?;
            let (destinataire, rapport) = redaction::confirmation_lecture(&octets, &id.utilisateur, "", maintenant())
                .ok_or("ce message ne demande pas de confirmation de lecture")?;
            remettre_message(&id, &id.utilisateur, &[destinataire], &rapport, false)
                .map_err(|x| format!("confirmation de lecture : {x}"))?;
        }
        self.ailleurs(e, chemin, |c| c.marquer(&[uid], "$MDNSent", true))
    }

    /// Envoie les messages différés arrivés à échéance. Rend combien, et les
    /// erreurs de ceux qui n'ont pas pu partir (ils restent pour la prochaine
    /// fois).
    fn envoyer_differes(&self, e: &mut Etabli, id: &Identifiants) -> Result<(usize, Vec<String>), String> {
        let Some(dossier) = self.dossier_differe(e, false)? else {
            return Ok((0, Vec::new()));
        };
        let avant = e.client.selection().map(str::to_string);
        let resultat = (|| -> Result<(usize, Vec<String>), String> {
            let selection = e.client.selectionner(&dossier, None).map_err(|x| x.to_string())?;
            if selection.etat.messages == 0 {
                return Ok((0, Vec::new()));
            }
            let maintenant = maintenant();
            let entetes = e.client.champs("1:*", CHAMPS_DIFFERE).map_err(|x| x.to_string())?;
            let condstore = e.client.condstore();
            let echus = differes_echus(&entetes, maintenant, condstore, &poste_differe(&self.profil));
            let interrompus = differes_interrompus(&entetes, &mut e.differes_reserves, maintenant);
            let envoyes = self.dossier_de_role(e, "Sent");
            let (mut nombre, mut erreurs) = (0, Vec::new());
            for (uid, modseq) in echus {
                // Réservé d'abord : tout MMail ouvert sur le compte fait ce même
                // relevé chaque minute. Celui qui pose `\Draft` le premier
                // envoie ; les autres voient le message modifié et passent.
                match e.client.reserver(uid, modseq) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(x) => {
                        erreurs.push(format!("message {uid} : {x}"));
                        continue;
                    }
                }
                let envoi = e
                    .client
                    .corps(uid)
                    .map_err(|x| x.to_string())
                    .and_then(|brut| redaction::preparer_envoi_differe(&brut, maintenant));
                let envoi = match envoi {
                    Ok(envoi) => envoi,
                    Err(x) => {
                        let _ = e.client.marquer(&[uid], "\\Draft", false);
                        erreurs.push(format!("message {uid} : {x}"));
                        continue;
                    }
                };
                match remettre_message(id, &envoi.de, &envoi.destinataires, &envoi.envoi, envoi.accuse) {
                    Ok(()) => {}
                    // Refusé par le serveur : pas parti. La réservation est
                    // levée, il repartira à la prochaine minute.
                    Err(x @ Erreur::Refuse(_)) => {
                        let _ = e.client.marquer(&[uid], "\\Draft", false);
                        erreurs.push(format!("message {uid} : {x}"));
                        continue;
                    }
                    // Coupure : il a pu partir. Il reste réservé, et sera
                    // vérifié dans « Éléments envoyés » avant d'être repris.
                    Err(x) => {
                        erreurs.push(format!(
                            "message {uid} : envoi incertain ({x}) ; vérifié dans 10 min avant d'être repris"
                        ));
                        continue;
                    }
                }
                nombre += 1;
                // Graph range lui-même la copie d'un compte Microsoft, Gmail
                // celle d'un compte Google.
                if let (Some(envoyes), None) = (&envoyes, &id.oauth) {
                    let _ = e.client.deposer(envoyes, &["\\Seen".into()], "", &envoi.copie);
                }
                // Parti : il quitte « Envoi différé ». S'il y reste, il garde
                // `\Draft` et ne repartira pas avant d'être retrouvé dans
                // « Éléments envoyés ».
                if let Err(x) = e.client.supprimer(&[uid]) {
                    erreurs.push(format!("message {uid} envoyé mais resté dans « {DOSSIER_DIFFERE} » : {x}"));
                }
            }
            // Envois interrompus : partis s'ils sont dans « Éléments envoyés »
            // (ils quittent alors « Envoi différé »), repris sinon.
            for (uid, message_id) in interrompus {
                e.differes_reserves.remove(&uid);
                let lisible = !message_id.is_empty() && !message_id.contains(['\r', '\n', '"', '\\']);
                let parti = match (&envoyes, lisible) {
                    (Some(envoyes), true) => {
                        self.ailleurs(e, envoyes, |c| c.chercher_message_id(&message_id)).map(|v| !v.is_empty())
                    }
                    _ => Err("dossier des éléments envoyés introuvable".to_string()),
                };
                let _ = assurer_selection(&mut e.client, &dossier);
                match parti {
                    Ok(true) => {
                        let _ = e.client.supprimer(&[uid]);
                    }
                    Ok(false) => {
                        let _ = e.client.marquer(&[uid], "\\Draft", false);
                        erreurs.push(format!("message {uid} : envoi interrompu, repris"));
                    }
                    Err(x) => erreurs.push(format!(
                        "message {uid} : envoi interrompu, à vérifier ({x}) ; il reste réservé dans « {DOSSIER_DIFFERE} »"
                    )),
                }
            }
            Ok((nombre, erreurs))
        })();
        if let Some(avant) = avant {
            let _ = assurer_selection(&mut e.client, &avant);
        }
        if resultat.as_ref().is_ok_and(|(n, _)| *n > 0) {
            let _ = synchro::arborescence(&mut e.client, &e.magasin, self.compte);
        }
        resultat
    }

    /// Garde sur le poste, par lot de quelques messages, ceux d'un dossier reçus
    /// depuis moins d'un mois (décision 17), et retire ceux qui sont sortis de
    /// la fenêtre. Le dossier ouvert reste sélectionné. Rend vrai s'il en
    /// reste à garder.
    fn precharger(&self, e: &mut Etabli, chemin: &str) -> Result<bool, Echec> {
        const LOT: usize = 8;
        const OCTETS_PAR_LOT: usize = 8 * 1024 * 1024;
        let cache = Cache::du_profil(&self.profil);
        let limite = crate::cache::limite(maintenant());
        // Une fois par heure : la fenêtre se compte en jours, et ce relevé
        // parcourait l'index à chaque lot de huit messages.
        if e.menage.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            for id in e.magasin.gardes_perimes(limite)? {
                cache.retirer(id);
                e.magasin.poser_etat_corps(id, "headers")?;
            }
            e.menage = Some(Instant::now());
        }
        let dossier = e.magasin.dossier_id(self.compte, chemin)?;
        let a_faire = e.magasin.a_garder(dossier, limite, LOT + 1, crate::cache::taille_max())?;
        if a_faire.is_empty() {
            return Ok(false);
        }
        // Ce qui reste à mettre sur le poste pour ce dossier, annoncé dans la
        // barre d'état (0.6.22) ; le lot en fait une part.
        let (reste, volume) = e.magasin.reste_a_garder(dossier, limite, crate::cache::taille_max()).unwrap_or((0, 0));
        let _activite =
            crate::activite::commencer(self.compte, crate::activite::Tache::Contenus, chemin, reste, volume);
        let avant = e.client.selection().map(str::to_string);
        assurer_selection(&mut e.client, chemin)?;
        let mut faits = 0;
        let mut octets_lus = 0;
        let mut ecriture_impossible = false;
        for (id, uid) in a_faire.iter().take(LOT) {
            match e.client.corps(*uid) {
                Ok(octets) => {
                    octets_lus += octets.len();
                    if cache.ecrire(*id, &octets).is_err() {
                        // Disque plein, droits : le message reste à garder, et
                        // le préchargement s'arrête jusqu'à la veille suivante
                        // — marqué en échec, il ne l'aurait jamais été (0.6.6).
                        ecriture_impossible = true;
                        break;
                    }
                    e.magasin.poser_etat_corps(*id, "full")?;
                }
                Err(Erreur::Reseau(m)) => return Err(Echec::Imap(Erreur::Reseau(m))),
                // Disparu entre-temps, ou refusé : pas de nouvel essai.
                Err(_) => e.magasin.poser_etat_corps(*id, "echec")?,
            }
            faits += 1;
            crate::activite::avancer(self.compte, faits as u64, octets_lus as u64);
            if octets_lus > OCTETS_PAR_LOT {
                break;
            }
            // Une demande de l'interface attend (un message cliqué, un dossier
            // ouvert) : le lot s'arrête entre deux messages et elle passe
            // devant ; le reste suit, rangé après elle dans la file (#179).
            // Sur Exchange Online, un lot de huit messages entiers prend
            // plusieurs secondes.
            if self.demande_en_attente() {
                break;
            }
        }
        if let Some(avant) = avant {
            if avant != chemin {
                assurer_selection(&mut e.client, &avant)?;
            }
        }
        Ok(!ecriture_impossible && a_faire.len() > faits)
    }

    /// La rédaction, ses images locales autorisées remplacées par `cid:`, et
    /// ces images.
    fn avec_images(&self, r: &Redaction) -> (Redaction, Vec<redaction::ImageIntegree>) {
        if r.html.is_empty() {
            return (r.clone(), Vec::new());
        }
        let profil = self.profil.clone();
        let (html, images) = redaction::integrer_images(&r.html, |adresse| image_autorisee(&profil, adresse));
        (Redaction { html, ..r.clone() }, images)
    }

    fn preparer(
        &self,
        e: &mut Etabli,
        chemin: &str,
        uid: u32,
        mode: &str,
        autres: &[String],
    ) -> Result<Preparation, String> {
        let octets = message_entier(e, &self.profil, self.compte, chemin, uid)
            .map_err(|x| format!("lecture du message : {x}"))?;
        // L'adresse du compte, puis ses autres adresses d'envoi.
        let mut propres: Vec<String> =
            e.magasin.compte_par_id(self.compte).ok().flatten().map(|c| vec![c.adresse]).unwrap_or_default();
        propres.extend(autres.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
        let mut p = redaction::preparer(&octets, mode, &propres);
        if mode == "brouillon" {
            p.brouillon_uid = uid;
            p.brouillon_chemin = chemin.to_string();
            p.brouillon_compte = self.compte;
        } else {
            p.origine_chemin = chemin.to_string();
            p.origine_uid = uid;
        }
        if mode == "brouillon" && !p.html.is_empty() {
            // Images du corps (signature) : remises en fichiers, que la
            // fenêtre de rédaction affiche et que l'envoi réintégrera.
            let dossier =
                dossier_images_redaction(&self.profil).join(format!("{}-{uid}-{}", self.compte, serie_signature()));
            for (rang, (cid, type_mime, contenu)) in redaction::images_du_brouillon(&octets).into_iter().enumerate() {
                let fichier = dossier.join(format!("i{rang}.{}", crate::rendu::extension_image(&type_mime)));
                if std::fs::create_dir_all(&dossier).and_then(|_| std::fs::write(&fichier, contenu)).is_ok() {
                    p.html = redaction::remplacer_cid(&p.html, &cid, &crate::rendu::url_fichier(&fichier));
                }
            }
        }
        if mode != "brouillon" && !p.html.is_empty() {
            // Images du message cité : remises en fichiers, dans le dossier
            // dont l'envoi réintègre les images.
            let dossier =
                dossier_images_redaction(&self.profil).join(format!("{}-{uid}-{}", self.compte, serie_signature()));
            let mut html = std::mem::take(&mut p.html);
            for (rang, (type_mime, contenu)) in std::mem::take(&mut p.images).into_iter().enumerate() {
                let repere = format!("\"{}{rang}\"", crate::rendu::REPERE_IMAGE);
                let fichier = dossier.join(format!("c{rang}.{}", crate::rendu::extension_image(&type_mime)));
                let adresse = (std::fs::create_dir_all(&dossier).is_ok() && std::fs::write(&fichier, &contenu).is_ok())
                    .then(|| crate::rendu::url_fichier(&fichier));
                html = match adresse {
                    Some(adresse) => html.replace(&repere, &format!("\"{adresse}\"")),
                    None => html.replace(&repere, "\"\""),
                };
            }
            p.html = html;
        }
        if mode == "transferer" || mode == "brouillon" {
            // Pièces reprises : écrites à part, elles se joignent ensuite comme
            // n'importe quel fichier.
            let racine = dossier_pieces(&self.profil).join(format!("redaction-{}-{uid}-{}", self.compte, maintenant()));
            for piece in crate::index::pieces_jointes(&octets) {
                let Some((nom, contenu)) = crate::index::extraire_piece(&octets, piece.indice) else {
                    continue;
                };
                let dossier = racine.join(piece.indice.to_string());
                let fichier = dossier.join(&nom);
                std::fs::create_dir_all(&dossier)
                    .and_then(|_| std::fs::write(&fichier, contenu))
                    .map_err(|x| format!("pièce jointe {nom} : {x}"))?;
                p.pieces.push(fichier.to_string_lossy().into_owned());
            }
        }
        Ok(p)
    }

    /// Range un message dans « Envoi différé », daté de son heure d'envoi.
    fn programmer(&self, e: &mut Etabli, r: &Redaction) -> Result<(), String> {
        let fichiers = lire_fichiers(&r.pieces)?;
        let (r_images, images) = self.avec_images(r);
        let f = redaction::fabriquer_avec_images(&r_images, r.envoi_differe, &fichiers, &images)?;
        if f.destinataires.is_empty() {
            return Err("aucun destinataire".into());
        }
        let dossier = self.dossier_differe(e, true)?.ok_or("dossier des envois différés introuvable")?;
        let copie =
            [format!("{}: {}\r\n", redaction::ENTETE_POSTE, poste_differe(&self.profil)).as_bytes(), &f.copie[..]]
                .concat();
        e.client.deposer(&dossier, &["\\Seen".into()], "", &copie).map_err(|x| format!("mise en attente : {x}"))?;
        let _ = self.effacer_repris(e, r);
        let _ = synchro::arborescence(&mut e.client, &e.magasin, self.compte);
        Ok(())
    }

    /// Fabrique le message, puis l'envoie par SMTP dans un fil à lui : un
    /// gros envoi, ou un serveur lent, tenait le compte entier — ni message
    /// à lire, ni dossier à ouvrir jusqu'à la fin. Rien n'est rendu s'il part :
    /// son issue (`Parti`) revient par l'interface, qui en confie la suite au
    /// fil du compte.
    fn lancer_envoi(&self, r: Redaction, id: Identifiants) -> Option<Issue> {
        let jeton = r.jeton.clone();
        let fabrique = lire_fichiers(&r.pieces).and_then(|fichiers| {
            let (r_images, images) = self.avec_images(&r);
            redaction::fabriquer_avec_images(&r_images, maintenant(), &fichiers, &images)
        });
        let f = match fabrique {
            Ok(f) if f.destinataires.is_empty() => {
                return Some(Issue::EchecRedaction { jeton, message: "aucun destinataire".into() })
            }
            Ok(f) => f,
            Err(message) => return Some(Issue::EchecRedaction { jeton, message }),
        };
        let retour = self.retour();
        // Microsoft 365 envoie par Graph (une requête HTTP) : une coupure n'y
        // dit pas si le message est parti — pas de nouvel essai automatique.
        let par_graph =
            id.oauth.as_ref().is_some_and(|j| crate::oauth::fournisseur(j) != crate::oauth::Fournisseur::Google);
        let lance = thread::Builder::new().name("mmail-smtp".into()).spawn(move || {
            let echec = remettre_message(&id, &r.de, &f.destinataires, &f.envoi, r.accuse_remise).err();
            // Coupure du réseau avant le texte du message (0.6.34) : il n'est
            // pas parti, il repartira seul.
            let hors_connexion =
                !par_graph && echec.as_ref().is_some_and(|x| matches!(x, Erreur::Reseau(_)) && !smtp::incertain(x));
            let erreur = echec.map(|x| {
                // Coupure après le texte du message (0.6.22) : le dire, la
                // rédaction rouverte proposerait sinon un double sans prévenir.
                if smtp::incertain(&x) {
                    format!("{x} — le serveur a pu garder le message : le renvoyer risque un double")
                } else {
                    format!("envoi : {x}")
                }
            });
            retour.remettre(Issue::Parti { redaction: r, copie: f.copie, erreur, hors_connexion }, true);
        });
        match lance {
            Ok(_) => None,
            Err(x) => Some(Issue::EchecRedaction { jeton, message: format!("envoi : {x}") }),
        }
    }

    /// Ce qui suit un envoi réussi. Le message est parti : rien ici ne peut
    /// plus le faire échouer, seulement donner lieu à un avertissement.
    fn apres_envoi(&self, e: &mut Etabli, r: &Redaction, copie: &[u8]) -> String {
        // Ceux à qui l'on écrit seront proposés à la prochaine saisie.
        let destinataires: Vec<(String, String)> =
            [&r.a, &r.cc, &r.cci].iter().filter_map(|liste| redaction::adresses(liste).ok()).flatten().collect();
        let _ = e.magasin.noter_correspondants(&destinataires, maintenant());
        let mut avertissements = Vec::new();
        // Envoyé par Graph ou par Gmail : le service a déjà rangé la copie.
        let copie_rangee = e.magasin.compte_par_id(self.compte).ok().flatten().is_some_and(|c| c.oauth());
        match self.dossier_de_role(e, "Sent") {
            _ if copie_rangee => {}
            Some(envoyes) => {
                if let Err(x) = e.client.deposer(&envoyes, &["\\Seen".into()], "", copie) {
                    avertissements.push(format!("copie dans « {envoyes} » : {x}"));
                }
            }
            None => avertissements.push("aucun dossier des éléments envoyés : pas de copie gardée".into()),
        }
        if let Err(x) = self.effacer_repris(e, r) {
            avertissements.push(format!("brouillon non effacé : {x}"));
        }
        if r.origine_uid > 0 && !r.origine_chemin.is_empty() {
            let drapeaux = drapeaux_d_origine(&r.origine_mode);
            let uid = r.origine_uid;
            let marquage =
                self.ailleurs(e, &r.origine_chemin, |c| drapeaux.iter().try_for_each(|d| c.marquer(&[uid], d, true)));
            if let Err(x) = marquage {
                avertissements.push(format!("marquage du message d'origine : {x}"));
            }
        }
        let _ = synchro::arborescence(&mut e.client, &e.magasin, self.compte);
        avertissements.join(" ; ")
    }

    /// Dépose le brouillon dans son dossier : son UID et ce dossier. La version
    /// précédente reste en place, `apres_brouillon` la retire.
    fn deposer_brouillon(&self, e: &mut Etabli, r: &Redaction) -> Result<(u32, String), String> {
        let fichiers = lire_fichiers(&r.pieces)?;
        let (r_images, images) = self.avec_images(r);
        let f = redaction::fabriquer_avec_images(&r_images, maintenant(), &fichiers, &images)?;
        let brouillons = self.dossier_de_role(e, "Drafts").ok_or("ce compte n'a pas de dossier des brouillons")?;
        let uid = e
            .client
            .deposer(&brouillons, &["\\Draft".into(), "\\Seen".into()], "", &f.copie)
            .map_err(|x| format!("enregistrement du brouillon : {x}"))?;
        Ok((uid.unwrap_or(0), brouillons))
    }

    /// Ce qui suit le dépôt d'un brouillon : la version précédente retirée,
    /// les compteurs relus. Un échec n'y est qu'un ménage manqué, sauf une
    /// session perdue entre-temps, qui se dit pour que le fil se reconnecte :
    /// le 16/11, le serveur a coupé la session au bout d'une minute d'attente
    /// sur ce retrait, et elle restait tenue pour vivante.
    fn apres_brouillon(&self, e: &mut Etabli, r: &Redaction) -> Option<Issue> {
        let perdue = |resultat: Result<(), Echec>| resultat.err().filter(Echec::reseau);
        let err = match perdue(self.retirer_repris(e, r)) {
            Some(err) => err,
            None => perdue(synchro::arborescence(&mut e.client, &e.magasin, self.compte).map(|_| ()))?,
        };
        Some(echec("reseau", format!("après l'enregistrement du brouillon : {err}"), &err))
    }

    /// Comme `effacer_repris`, l'erreur gardée telle quelle : une session
    /// perdue doit pouvoir se dire.
    fn retirer_repris(&self, e: &mut Etabli, r: &Redaction) -> Result<(), Echec> {
        if !brouillon_du_compte(r, self.compte) {
            return Ok(());
        }
        let chemin = match (r.brouillon_chemin.is_empty(), self.dossier_de_role(e, "Drafts")) {
            (false, _) => r.brouillon_chemin.clone(),
            (true, Some(chemin)) => chemin,
            (true, None) => return Ok(()),
        };
        let avant = e.client.selection().map(str::to_string);
        let resultat = assurer_selection(&mut e.client, &chemin)
            .and_then(|()| e.client.supprimer(&[r.brouillon_uid]).map_err(Echec::from));
        if let Some(avant) = avant {
            if !resultat.as_ref().is_err_and(Echec::reseau) {
                let _ = assurer_selection(&mut e.client, &avant);
            }
        }
        resultat
    }
}

/// Le brouillon que remplace `r` est-il porté par `compte` ? Compte inconnu
/// (0, rédaction d'avant la 0.6.24) : celui de l'envoi, comme avant.
fn brouillon_du_compte(r: &Redaction, compte: i64) -> bool {
    r.brouillon_uid != 0 && (r.brouillon_compte == 0 || r.brouillon_compte == compte)
}

/// Lit les fichiers à joindre. Un fichier disparu entre-temps arrête tout : un
/// message qui partirait sans l'une de ses pièces serait pire qu'un refus.
fn lire_fichiers(chemins: &[String]) -> Result<Vec<Fichier>, String> {
    chemins
        .iter()
        .map(|chemin| {
            let nom = Path::new(chemin).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            std::fs::read(chemin)
                .map(|contenu| Fichier { nom: nom.clone(), contenu })
                .map_err(|x| format!("pièce jointe « {nom} » illisible : {x}"))
        })
        .collect()
}

/// Nom de fichier d'un nouvel objet de l'agenda, tiré de son UID quand il s'y
/// prête — lettres, chiffres, tiret, point —, aléatoire sinon : un UID
/// d'Outlook contient souvent `/`, `+` ou `=`.
fn nom_d_objet(uid: &str) -> String {
    if !uid.is_empty()
        && uid.len() <= 120
        && uid.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        uid.to_string()
    } else {
        crate::saisie::nouvel_uid()
    }
}

fn maintenant() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Ce qu'il faut à l'interface pour afficher un message lu.
struct Lu {
    texte: String,
    brut: bool,
    /// `texte` est du HTML assaini.
    html: bool,
    /// Images distantes laissées de côté.
    bloquees: usize,
    /// Pièces jointes, en JSON.
    pieces: String,
    /// Adresse à qui confirmer la lecture, si l'expéditeur le demande.
    confirmation: String,
    /// Partie calendrier d'une invitation, d'une réponse ou d'une annulation.
    invitation: Option<crate::invitation::Extrait>,
    /// De, À, Cc et date, pour la fenêtre du message (0.6.16, JSON ; vide
    /// pour la source).
    entete: String,
}

/// Lit le corps d'un message du dossier ouvert. Un message de moins d'un mois
/// est gardé sur le poste au passage. Rend de quoi l'afficher, et vrai si le
/// message, affiché (et non sa source), était non lu : l'interface le marque
/// alors comme lu, comme le fait Outlook.
#[allow(clippy::too_many_arguments)]
fn lire_corps(
    e: &mut Etabli,
    compte: i64,
    chemin: &str,
    uid: u32,
    brut: bool,
    distantes: bool,
    atelier: &Path,
    cache: &Cache,
    numero: u64,
) -> Result<Option<(Lu, bool)>, Echec> {
    let id = e.magasin.dossier_id(compte, chemin)?;
    let garde = e.magasin.garde_sur_le_poste(id, uid)?.and_then(|(mid, lu)| cache.lire(mid).map(|o| (o, lu)));
    let (octets, confirmation_possible) = match garde {
        // Gardé sur le poste — on vient ici pour ses images distantes : la
        // confirmation de lecture se propose comme à l'affichage local, tant
        // que le message n'est pas lu.
        Some((octets, lu)) => (octets, !lu),
        None => {
            assurer_selection(&mut e.client, chemin)?;
            match lire_sans_pieces(e, id, uid, brut)? {
                // Recomposé pour l'affichage seulement : ni gardé sur le poste,
                // ni retenu comme dernier message lu — une pièce jointe, une
                // réponse ou un transfert relisent le message entier.
                Some((octets, drapeaux)) => {
                    let deja = drapeaux.iter().any(|d| d.eq_ignore_ascii_case("$MDNSent"));
                    (octets, !deja)
                }
                None => {
                    let complet = e
                        .client
                        .message_complet(uid)?
                        .ok_or_else(|| Echec::Imap(Erreur::Refuse(format!("message {uid} disparu"))))?;
                    if let Some((mid, horodatage, _)) = e.magasin.identite_message(id, uid)? {
                        // Même règle qu'au préchargement : récent, et sous le
                        // plafond de taille.
                        if horodatage >= crate::cache::limite(maintenant())
                            && complet.octets.len() as i64 <= crate::cache::taille_max()
                            && cache.ecrire(mid, &complet.octets).is_ok()
                        {
                            e.magasin.poser_etat_corps(mid, "full")?;
                        }
                    }
                    let validite = e.magasin.dossier(id)?.map(|d| d.uid_validity).unwrap_or(0);
                    e.dernier = Some((chemin.to_string(), validite, uid, complet.octets.clone()));
                    // Demande de confirmation de lecture, sauf si l'on y a déjà
                    // répondu.
                    let deja = complet.drapeaux.iter().any(|d| d.eq_ignore_ascii_case("$MDNSent"));
                    (complet.octets, !deja)
                }
            }
        }
    };
    let reprise = dossier_de_reprise(&e.magasin, compte, chemin, id);
    let Some(lu) = rendre_si_actuel(numero, &octets, brut, distantes, compte, atelier, confirmation_possible, reprise)
    else {
        return Ok(None);
    };
    // Le message entier dit s'il porte des pièces jointes : cela prime sur ce
    // que ses en-têtes laissaient supposer dans la liste.
    e.magasin.poser_pieces(id, uid, lu.pieces != "[]")?;
    // Le marquage « lu » se décide dans l'interface, qui sait si l'utilisateur
    // a marqué le message entre-temps. Les images distantes d'un message déjà
    // affiché ne le marquent pas : marqué « non lu », il le reste.
    let non_lu = !brut && !distantes && matches!(e.magasin.message(id, uid)?, Some(m) if !m.lu);
    Ok(Some((lu, non_lu)))
}

/// Message lu sans ses grosses pièces jointes, et ses drapeaux.
type SansPieces = (Vec<u8>, Vec<String>);

/// Un message que cette lecture ne garderait pas sur le poste — reçu il y a
/// plus d'un mois, ou au-delà du plafond de taille — et assez gros pour que
/// cela compte, lu sans ses grosses pièces jointes (#179) : avec ses drapeaux,
/// ou `None` s'il se lit entier. La source (`brut`) se lit toujours entière.
/// Un refus du serveur ou une réponse qui ne se recompose pas le font lire
/// entier ; une session perdue remonte.
fn lire_sans_pieces(e: &mut Etabli, dossier: i64, uid: u32, brut: bool) -> Result<Option<SansPieces>, Echec> {
    if brut {
        return Ok(None);
    }
    let Some(message) = e.magasin.message(dossier, uid)? else {
        return Ok(None);
    };
    let gardable = message.horodatage >= crate::cache::limite(maintenant())
        && i64::from(message.taille) <= crate::cache::taille_max();
    if gardable || message.taille < crate::structure::TAILLE_MIN {
        return Ok(None);
    }
    match e.client.message_allege(uid) {
        Ok(allege) => Ok(allege),
        Err(Erreur::Refuse(_) | Erreur::Protocole(_)) => Ok(None),
        Err(err) => Err(Echec::Imap(err)),
    }
}

/// De quoi afficher un message entier : sa source, son HTML assaini et ses
/// images, ou son texte ; ses pièces jointes ; la confirmation de lecture
/// demandée, si `confirmation_possible`. `None` si sa demande n'est plus la
/// dernière (cf. `AFFICHAGE`).
///
/// Seule l'écriture des images tient le verrou de l'atelier : l'analyse et le
/// téléchargement des images distantes se font avant, si bien qu'un hôte
/// d'images lent ne fige plus l'affichage des autres messages ; et un message
/// quitté abandonne ses téléchargements entre deux lots (0.6.6).
///
/// `reprise` : le message est dans un dossier d'où il se reprend en rédaction
/// (`dossier_de_reprise`). Il s'affiche alors tel que la rédaction le
/// montrera, sans les liens que l'affichage pose de lui-même sur ce qui est
/// écrit en clair (0.6.43).
#[allow(clippy::too_many_arguments)]
fn rendre_si_actuel(
    numero: u64,
    octets: &[u8],
    brut: bool,
    distantes: bool,
    compte: i64,
    atelier: &Path,
    confirmation_possible: bool,
    reprise: bool,
) -> Option<Lu> {
    // Numéro 0 : la fenêtre d'un message (0.6.16), hors du volet de lecture
    // — toujours actuelle.
    let actuel = || numero == 0 || AFFICHAGE.load(Ordering::SeqCst) == numero;
    if !actuel() {
        return None;
    }
    let confirmation = if brut || !confirmation_possible {
        String::new()
    } else {
        redaction::confirmation_demandee(octets).unwrap_or_default()
    };
    let invitation = if brut { None } else { crate::invitation::extraire(octets) };
    let entete = if brut { String::new() } else { crate::index::entete_affichable(octets) };
    let mut lu = Lu {
        texte: String::new(),
        brut,
        html: false,
        bloquees: 0,
        pieces: String::new(),
        confirmation,
        invitation,
        entete,
    };
    lu.pieces = json_pieces(&crate::index::pieces_jointes(octets));
    let corps_html: fn(&[u8]) -> Option<crate::rendu::CorpsHtml> =
        if reprise { crate::rendu::corps_html_brouillon } else { crate::rendu::corps_html };
    if brut {
        lu.texte = String::from_utf8_lossy(octets).into_owned();
    } else if let Some(corps) = corps_html(octets) {
        let telechargees =
            if distantes { telecharger(&corps.distantes, &actuel)? } else { vec![None; corps.distantes.len()] };
        let _verrou = ATELIER.lock().unwrap_or_else(|e| e.into_inner());
        if !actuel() {
            return None;
        }
        // Les images ne servent qu'à l'affichage : si leur écriture échoue,
        // le message s'affiche sans elles plutôt que pas du tout.
        let largeur = corps.largeur;
        let (html, bloquees) = poser_images(corps, compte, telechargees, atelier, numero == 0);
        // La largeur de conception, en tête : l'interface y centre le message.
        lu.texte = match largeur {
            Some(largeur) => format!("{}{largeur}-->{html}", crate::rendu::REPERE_LARGEUR),
            None => html,
        };
        lu.html = true;
        lu.bloquees = bloquees;
        return Some(lu);
    } else {
        lu.texte = crate::index::corps_affichable(octets);
        // Ses adresses écrites en clair deviennent cliquables (0.6.21) : il
        // passe alors en HTML, sans images. Pas celles d'un brouillon.
        if let Some(html) = crate::rendu::texte_en_html(&lu.texte).filter(|_| !reprise) {
            lu.texte = html;
            lu.html = true;
        }
    }
    actuel().then_some(lu)
}

/// Numéro de la dernière demande d'affichage d'un message, d'où qu'elle vienne.
/// Un rendu commencé pour un message que l'utilisateur a déjà quitté est
/// abandonné : il effacerait, en posant ses images, celles du message affiché.
static AFFICHAGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Une seule écriture d'images à la fois dans le dossier d'affichage : le fil
/// du compte et les fils d'affichage local y effacent puis y écrivent.
static ATELIER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Vrai si `chemin` est un dossier présent, sans attendre plus d'une seconde :
/// un partage réseau ou un lecteur réseau dont le serveur ne répond pas fait
/// attendre le système plusieurs secondes, et la question vient du fil de
/// l'interface (0.6.6). Faute de réponse à temps, le dossier est tenu pour
/// absent ; le fil qui le teste finit seul.
fn dossier_present(chemin: PathBuf) -> bool {
    let (envoi, reponse) = std::sync::mpsc::channel();
    let lance = thread::Builder::new().name("mmail-dossier".into()).spawn(move || {
        let _ = envoi.send(chemin.is_dir());
    });
    lance.is_ok() && reponse.recv_timeout(Duration::from_secs(1)).unwrap_or(false)
}

/// Une pièce jointe demandée d'un message gardé sur le poste, de quoi la
/// redemander au serveur si son fichier manque.
struct PieceDuPoste {
    compte: i64,
    chemin: String,
    uid: u32,
    indice: usize,
    destination: Option<PathBuf>,
    joindre: bool,
}

/// Ce qu'il faut, une fois un message du poste rendu, pour terminer son
/// affichage sur le fil Qt.
struct Local {
    compte: i64,
    chemin: String,
    dossier: i64,
    uid: u32,
    lu: bool,
    brut: bool,
    en_ligne: bool,
}

/// Numéro de série des affichages : chaque affichage a son propre dossier, et
/// donc ses propres adresses de fichier — le moteur de Qt garde en cache une
/// image par adresse, et montrerait sinon celle du message précédent.
static SERIE_AFFICHAGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Écrit les images d'un message HTML dans le dossier de travail du compte, et
/// remplace leurs repères par l'adresse des fichiers. Les images distantes
/// sont celles déjà téléchargées (`telechargees`, une par adresse) ; les
/// autres cèdent la place à un aplat discret, aux dimensions annoncées. Rend
/// le HTML et le nombre d'images distantes non affichées.
fn poser_images(
    corps: crate::rendu::CorpsHtml,
    compte: i64,
    telechargees: Vec<Option<(String, Vec<u8>)>>,
    atelier: &Path,
    fenetre: bool,
) -> (String, usize) {
    use crate::rendu::{extension_image, REPERE_DISTANTE, REPERE_IMAGE};
    let serie = SERIE_AFFICHAGE.fetch_add(1, Ordering::Relaxed);
    let prefixe = format!("{compte}-");
    // Seuls les affichages précédents de ce compte s'effacent : un autre
    // compte peut être en train d'écrire les siens. Les images d'une fenêtre
    // de message (0.6.16) restent tant qu'elle est ouverte — jusqu'au
    // prochain lancement, qui vide le dossier.
    if !fenetre {
        if let Ok(entrees) = std::fs::read_dir(atelier) {
            for entree in entrees.flatten() {
                if entree.file_name().to_string_lossy().starts_with(&prefixe) {
                    let _ = std::fs::remove_dir_all(entree.path());
                }
            }
        }
    }
    let dossier = atelier.join(if fenetre { format!("fenetre-{serie}") } else { format!("{compte}-{serie}") });
    let pret = std::fs::create_dir_all(&dossier).is_ok();
    let ecrire = |nom: String, octets: &[u8]| -> Option<String> {
        let fichier = dossier.join(nom);
        (pret && std::fs::write(&fichier, octets).is_ok()).then(|| crate::rendu::url_fichier(&fichier))
    };

    let mut html = corps.html;
    for (rang, (type_mime, octets)) in corps.images.iter().enumerate() {
        let adresse = ecrire(format!("i{rang}.{}", extension_image(type_mime)), octets).unwrap_or_default();
        html = html.replace(&format!("\"{REPERE_IMAGE}{rang}\""), &format!("\"{adresse}\""));
    }
    let aplat = ecrire("aplat.png".to_string(), APLAT_PNG).unwrap_or_default();
    let mut bloquees = 0;
    for (rang, image) in telechargees.into_iter().enumerate() {
        let adresse = match image
            .and_then(|(type_mime, octets)| ecrire(format!("d{rang}.{}", extension_image(&type_mime)), &octets))
        {
            Some(adresse) => adresse,
            None => {
                bloquees += 1;
                aplat.clone()
            }
        };
        html = html.replace(&format!("\"{REPERE_DISTANTE}{rang}\""), &format!("\"{adresse}\""));
    }
    (html, bloquees)
}

/// Une image PNG d'un pixel gris très clair : la place d'une image distante
/// non téléchargée.
const APLAT_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x78, 0xf7, 0xee, 0x1d, 0x00, 0x05, 0x98, 0x02, 0xcb, 0x29, 0x7b, 0x1d, 0xb4,
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Image distante téléchargée : type MIME et octets ; `None` si elle n'est pas
/// venue.
type ImageDistante = Option<(String, Vec<u8>)>;

/// Images distantes d'un message, à la demande de l'utilisateur : HTTPS seul,
/// 5 Mo par image, quatre téléchargements à la fois, une seconde tentative
/// après une erreur de réseau. Une image qui ne vient pas reste un aplat —
/// rien n'empêche l'affichage du message. `None` si
/// `actuel` cesse d'être vrai : vérifié entre deux lots, il abandonne les
/// téléchargements d'un message que l'utilisateur a quitté.
fn telecharger(adresses: &[String], actuel: &dyn Fn() -> bool) -> Option<Vec<ImageDistante>> {
    const TAILLE: usize = 5 * 1024 * 1024;
    const MAX: usize = 60;
    const EN_PARALLELE: usize = 4;
    let mut resultats: Vec<ImageDistante> = vec![None; adresses.len()];
    let a_faire: Vec<usize> =
        (0..adresses.len().min(MAX)).filter(|&i| adresses[i].to_ascii_lowercase().starts_with("https://")).collect();
    for lot in a_faire.chunks(EN_PARALLELE) {
        if !actuel() {
            return None;
        }
        let lus: Vec<(usize, ImageDistante)> = thread::scope(|portee| {
            let fils: Vec<_> = lot
                .iter()
                .map(|&i| {
                    let adresse = adresses[i].replace("&amp;", "&");
                    portee.spawn(move || {
                        // Un échec passager laissait en aplat la photo de
                        // l'article d'un avis de remboursement (29/10/2026), les logos
                        // du même serveur venus : une seconde tentative. Une
                        // réponse reçue, refus compris, fait foi.
                        let essai = || crate::http::requete_bornee("GET", &adresse, "image/*", TAILLE);
                        let reponse = match essai() {
                            Err(crate::imap::Erreur::Reseau(_)) => essai(),
                            autre => autre,
                        }
                        .ok()?;
                        let type_mime =
                            reponse.type_contenu.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                        (reponse.statut == 200 && type_mime.starts_with("image/") && !reponse.corps.is_empty())
                            .then_some((type_mime, reponse.corps))
                    })
                })
                .collect();
            lot.iter().zip(fils).map(|(&i, f)| (i, f.join().ok().flatten())).collect()
        });
        for (i, image) in lus {
            resultats[i] = image;
        }
    }
    Some(resultats)
}

/// Relit un message et écrit l'une de ses pièces jointes : à l'emplacement
/// choisi, ou dans `dossier` pour l'ouvrir. Une pièce exécutable n'est jamais
/// écrite pour être ouverte — le refus est ici, et pas seulement dans
/// l'interface.
#[allow(clippy::too_many_arguments)]
fn ecrire_piece(
    e: &mut Etabli,
    profil: &str,
    compte: i64,
    chemin: &str,
    uid: u32,
    indice: usize,
    destination: Option<PathBuf>,
    dossier: &Path,
    pour_ouvrir: bool,
) -> Result<PathBuf, Echec> {
    let octets = message_entier(e, profil, compte, chemin, uid)?;
    ecrire_piece_de(&octets, indice, destination, dossier, pour_ouvrir)
        .map_err(|m| Echec::Index(crate::magasin::Erreur(m)))
}

/// Écrit l'une des pièces jointes d'un message entier : à l'emplacement
/// choisi, ou dans `dossier` pour l'ouvrir ou la joindre. Une pièce
/// exécutable n'est jamais écrite pour être ouverte (`pour_ouvrir`) — le refus
/// est ici, et pas seulement dans l'interface.
fn ecrire_piece_de(
    octets: &[u8],
    indice: usize,
    destination: Option<PathBuf>,
    dossier: &Path,
    pour_ouvrir: bool,
) -> Result<PathBuf, String> {
    let (nom, contenu) =
        crate::index::extraire_piece(octets, indice).ok_or_else(|| format!("pièce jointe {indice} introuvable"))?;
    let a_ouvrir = pour_ouvrir && destination.is_none();
    let fichier = match destination {
        Some(destination) => destination,
        None => {
            if pour_ouvrir && crate::index::ouverture_risquee(&nom) {
                return Err(format!(
                    "{nom} peut lancer un programme ou un script : enregistrez-le plutôt que de l'ouvrir"
                ));
            }
            // Une copie ouverte n'est jamais réécrite (0.7.10) : rouverte, la
            // pièce reprend sa copie restée intacte, que le logiciel qui
            // l'affiche déjà ramène au premier plan, sinon prend un dossier
            // neuf.
            if pour_ouvrir {
                if let Some(copie) = crate::pieces_ouvertes::copie_intacte(dossier, &nom, &contenu) {
                    return Ok(copie);
                }
            }
            let dossier =
                if pour_ouvrir { crate::pieces_ouvertes::dossier_libre(dossier) } else { dossier.to_path_buf() };
            std::fs::create_dir_all(&dossier).map_err(|x| format!("{} : {x}", dossier.display()))?;
            dossier.join(&nom)
        }
    };
    std::fs::write(&fichier, &contenu).map_err(|x| format!("{} : {x}", fichier.display()))?;
    marquer_provenance(&fichier);
    if a_ouvrir {
        // Lecture seule, dans un dossier qui refuse les nouveaux fichiers :
        // « Enregistrer » oblige à choisir un emplacement à soi (0.7.10).
        // Sans protection, la pièce s'ouvre quand même.
        if let Some(racine) = dossier.parent() {
            let _ = crate::pieces_ouvertes::proteger(racine, &fichier);
        }
    }
    Ok(fichier)
}

/// Marque un fichier reçu par courrier comme « provenant d'Internet » (zone 3,
/// flux `Zone.Identifier`) : Office l'ouvre en mode protégé et n'en exécute
/// pas les macros, SmartScreen avertit avant de lancer un programme (0.6.4).
/// Sans effet hors de Windows ou sur un disque qui ne garde pas de flux.
fn marquer_provenance(fichier: &Path) {
    if cfg!(windows) {
        let mut flux = fichier.as_os_str().to_owned();
        flux.push(":Zone.Identifier");
        let _ = std::fs::write(PathBuf::from(flux), b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

// ------------------------------------------------- recherche sur le serveur

/// Attente d'une recherche sur le serveur (0.6.16) : 5 min 30 s, sauf réglage
/// de la machine (`MMAIL_DELAI_RECHERCHE`, en secondes, de 5 à 3 600). Un
/// dossier dont l'index plein texte n'est pas construit fait attendre le
/// serveur que son indexeur ait fini, sans rien envoyer : Mailcow l'attend
/// 300 s (`fts_index_timeout`) avant de répondre `NO [INUSE]`. MMail coupait
/// au bout de 30 s, et le compte passait « erreur » (22/10, chez un client).
fn delai_recherche() -> Duration {
    static DELAI: OnceLock<Duration> = OnceLock::new();
    *DELAI.get_or_init(|| {
        let secondes = std::env::var("MMAIL_DELAI_RECHERCHE")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .filter(|s| (5..=3600).contains(s))
            .unwrap_or(330);
        Duration::from_secs(secondes)
    })
}

/// Première attente d'un dossier, dans une recherche sur plusieurs : au-delà,
/// il passe après les autres, qui n'ont pas à l'attendre. Un dossier dont
/// l'index est construit répond en une seconde ou deux.
const PATIENCE_RECHERCHE: Duration = Duration::from_secs(15);

/// Recherche sur le serveur dans des dossiers d'un compte, par sa propre
/// connexion et dans son propre fil (0.6.16). Elle passait par la session du
/// compte, qui ne faisait rien d'autre en attendant — et qui tombait au bout
/// de 30 s sans réponse, le compte passant « erreur ». Ici, la session du
/// compte n'est pas touchée ; un dossier qui tarde passe après les autres,
/// puis a toute l'attente (`delai`) ; une recherche remplacée s'arrête.
struct Recherche {
    compte: i64,
    texte: String,
    /// Où chercher chaque mot (0.6.38).
    champs: Champs,
    chemins: Vec<String>,
    /// Recherche dans toutes les boîtes : issues `RecherchePartout`.
    partout: bool,
    numero: u64,
    /// Numéro de la recherche en cours, tenu par l'interface.
    courante: Arc<AtomicU64>,
    /// Première attente de chaque dossier quand il y en a plusieurs
    /// (`PATIENCE_RECHERCHE`).
    patience: Duration,
    /// Attente d'un dossier seul, ou des dossiers reportés (`delai_recherche`).
    delai: Duration,
    /// Compte Microsoft 365 : ses jetons, pour chercher par Graph (#179) ;
    /// `None` pour tout autre compte.
    graph: Option<crate::oauth::Partage>,
}

/// Ce qu'un dossier a donné.
enum Etape {
    Trouves(Vec<u32>),
    /// Pas de réponse à la première attente : repris après les autres.
    Reporte,
    /// Le serveur n'a pas fini : pourquoi.
    Inacheve(String),
    /// Recherche remplacée : on s'arrête là.
    Abandon,
}

impl Recherche {
    fn actuelle(&self) -> bool {
        self.courante.load(Ordering::SeqCst) == self.numero
    }

    /// Éléments envoyés et brouillons du compte (cf. `dossiers_d_envoi`),
    /// quand la recherche porte sur l'objet et l'expéditeur ; aucun sinon.
    fn envois(&self, magasin: &Magasin) -> Vec<String> {
        if self.champs != Champs::ObjetExpediteur {
            return Vec::new();
        }
        let dossiers = magasin.dossiers(self.compte).unwrap_or_default();
        dossiers_d_envoi(&dossiers).into_iter().map(|d| d.chemin.clone()).collect()
    }

    /// Où chercher dans le dossier `chemin` : l'objet et les destinataires
    /// dans les éléments envoyés et les brouillons (`envois`), où l'expéditeur
    /// est partout soi-même, à la place de l'objet et de l'expéditeur ;
    /// ailleurs, `champs`.
    fn champs_du_dossier(&self, chemin: &str, envois: &[String]) -> Champs {
        if self.champs == Champs::ObjetExpediteur && envois.iter().any(|e| e == chemin) {
            Champs::ObjetDestinataires
        } else {
            self.champs
        }
    }

    /// Interroge le serveur dossier après dossier et remet une issue pour
    /// chacun. `ouvrir` ouvre une session authentifiée sur le compte ;
    /// `graph`, pour un compte Microsoft 365, cherche par Graph les dossiers
    /// qu'il connaît, les autres passant par IMAP (#179).
    fn executer(
        &self,
        ouvrir: &mut dyn FnMut() -> Result<Client, Erreur>,
        graph: Option<&mut dyn RechercheGraph>,
        magasin: &Magasin,
        remettre: &mut dyn FnMut(Issue),
    ) {
        let (mots, categories) = criteres_recherche(magasin, &self.texte);
        let mut client = None;
        let mut restants = self.chemins.len();
        let par_graph = match graph {
            Some(g) => {
                let criteres = (mots.as_str(), categories.as_slice());
                self.par_graph(g, &mut client, ouvrir, magasin, criteres, &mut restants, remettre)
            }
            None => Vec::new(),
        };
        let chemins: Vec<String> = self.chemins.iter().filter(|c| !par_graph.contains(*c)).cloned().collect();
        // Un dossier seul a toute l'attente d'emblée ; à plusieurs, ceux qui
        // tardent passent après les autres.
        let seul = chemins.len() == 1;
        let premiere = if seul { self.delai } else { self.patience };
        let mut reportes = Vec::new();
        for chemin in &chemins {
            if !self.actuelle() {
                break;
            }
            match self.dans_le_dossier(
                &mut client,
                ouvrir,
                magasin,
                chemin,
                (mots.as_str(), categories.as_slice()),
                premiere,
                seul,
            ) {
                Etape::Reporte => reportes.push(chemin.clone()),
                Etape::Abandon => return,
                etape => {
                    restants -= 1;
                    let premiers = match &etape {
                        Etape::Trouves(uids) if seul => Some(uids.clone()),
                        _ => None,
                    };
                    remettre(self.issue(chemin, etape, restants));
                    if let Some(premiers) = premiers {
                        let criteres = (mots.as_str(), categories.as_slice());
                        if let Some(issue) = self.noms_de_pieces(&mut client, magasin, chemin, criteres, premiers) {
                            remettre(issue);
                        }
                    }
                }
            }
        }
        for chemin in &reportes {
            if !self.actuelle() {
                break;
            }
            match self.dans_le_dossier(
                &mut client,
                ouvrir,
                magasin,
                chemin,
                (mots.as_str(), categories.as_slice()),
                self.delai,
                true,
            ) {
                Etape::Abandon => return,
                etape => {
                    restants -= 1;
                    remettre(self.issue(chemin, etape, restants));
                }
            }
        }
        if let Some(mut client) = client {
            client.fermer();
        }
    }

    /// Seconde passe du dossier ouvert : le texte, et aussi le nom des pièces
    /// jointes, que l'index plein texte du serveur ne découpe pas — un numéro
    /// de commande qui n'est que dans « BonCommande12345678.pdf » n'y était pas
    /// trouvé. Le serveur peut y passer une minute sur un grand dossier la
    /// première fois : les résultats de la première passe sont déjà rendus, et
    /// celle-ci ne rend que s'il trouve davantage. Muette sinon : délai,
    /// recherche remplacée, serveur qui ne connaît pas `MIMEPART`.
    fn noms_de_pieces(
        &self,
        client: &mut Option<Client>,
        magasin: &Magasin,
        chemin: &str,
        (mots, categories): (&str, &[Vec<String>]),
        premiers: Vec<u32>,
    ) -> Option<Issue> {
        if self.partout || self.champs != Champs::Texte || mots.trim().is_empty() || !self.actuelle() {
            return None;
        }
        // La session de la première passe, sur le dossier qu'elle a examiné.
        let c = client.as_mut()?;
        let courante = self.courante.clone();
        let numero = self.numero;
        let attente = Attente {
            delai: self.delai,
            prolonger: false,
            continuer: Arc::new(move || courante.load(Ordering::SeqCst) == numero),
        };
        let uids = match c.chercher_patiemment(mots, categories, Champs::TexteEtNomsDePieces, attente) {
            Ok(uids) => uids,
            Err(Erreur::Refuse(_)) => return None,
            // Au milieu d'une commande, ou coupée : la session ne sert plus.
            Err(_) => {
                *client = None;
                return None;
            }
        };
        let nouveaux: Vec<u32> = uids.into_iter().filter(|u| !premiers.contains(u)).collect();
        if nouveaux.is_empty() || !self.actuelle() {
            return None;
        }
        if let Ok(id) = magasin.dossier_id(self.compte, chemin) {
            if let Err(e) = synchro::completer(magasin, c, id, &nouveaux, RECHERCHE_MAX) {
                if e.reseau() {
                    *client = None;
                }
            }
        }
        let mut tous = premiers;
        tous.extend(nouveaux);
        tous.sort_unstable();
        Some(self.issue(chemin, Etape::Trouves(tous), 0))
    }

    /// L'index du poste ne s'ouvre pas : chaque dossier rend son motif.
    fn sans_index(&self, motif: &str, remettre: &mut dyn FnMut(Issue)) {
        for (rang, chemin) in self.chemins.iter().enumerate() {
            let restants = self.chemins.len() - rang - 1;
            remettre(self.issue(chemin, Etape::Inacheve(motif.to_string()), restants));
        }
    }

    fn issue(&self, chemin: &str, etape: Etape, restants: usize) -> Issue {
        let (uids, inacheve) = match etape {
            Etape::Trouves(uids) => (uids, None),
            Etape::Inacheve(motif) => (Vec::new(), Some(motif)),
            Etape::Reporte | Etape::Abandon => (Vec::new(), None),
        };
        self.issue_de(chemin, uids, inacheve, restants)
    }

    /// Issue d'un dossier : ce qu'il a donné et, si ce n'est pas tout,
    /// pourquoi.
    fn issue_de(&self, chemin: &str, uids: Vec<u32>, inacheve: Option<String>, restants: usize) -> Issue {
        let (chemin, texte) = (chemin.to_string(), self.texte.clone());
        if self.partout {
            Issue::RecherchePartout { chemin, texte, uids, restants, inacheve }
        } else {
            Issue::Recherche { chemin, texte, uids, inacheve }
        }
    }

    /// Recherche par Graph d'un compte Microsoft 365 (#179), dans ceux de ses
    /// dossiers que Graph connaît — pas ceux des boîtes partagées vues par
    /// IMAP —, une issue par dossier ; rend les chemins traités. Un dossier
    /// seul se cherche en lui-même ; plusieurs, d'une requête dans toute la
    /// boîte, chaque résultat allant à son dossier (`parentFolderId`) — sur
    /// l'objet et l'expéditeur, les éléments envoyés et les brouillons ont la
    /// leur, sur leurs destinataires. Les
    /// autres dossiers, et tous si Graph échoue (jeton, réseau, refus),
    /// passent ensuite par IMAP, comme les catégories et les non-lus seuls.
    #[allow(clippy::too_many_arguments)]
    fn par_graph(
        &self,
        graph: &mut dyn RechercheGraph,
        client: &mut Option<Client>,
        ouvrir: &mut dyn FnMut() -> Result<Client, Erreur>,
        magasin: &Magasin,
        (mots, categories): (&str, &[Vec<String>]),
        restants: &mut usize,
        remettre: &mut dyn FnMut(Issue),
    ) -> Vec<String> {
        if !categories.is_empty()
            || !self.actuelle()
            || crate::microsoft::requete_recherche(mots, self.champs).is_none()
        {
            return Vec::new();
        }
        let locaux = magasin.dossiers(self.compte).unwrap_or_default();
        let partagees = magasin
            .comptes()
            .unwrap_or_default()
            .into_iter()
            .find(|c| c.id == self.compte)
            .map(|c| c.partagees)
            .unwrap_or_default();
        let cibles: Vec<(String, String)> = self
            .chemins
            .iter()
            .map(|c| {
                (c.clone(), locaux.iter().find(|d| d.chemin == *c).map(|d| d.separateur.clone()).unwrap_or_default())
            })
            .filter(|(c, s)| crate::protocole::boite_partagee(c, s, &partagees).is_none())
            .collect();
        if cibles.is_empty() {
            return Vec::new();
        }
        let ids = match graph.dossiers(&cibles) {
            Ok(ids) if !ids.is_empty() => ids,
            _ => return Vec::new(),
        };
        // Les éléments envoyés et les brouillons à part : leur requête porte
        // sur les destinataires (cf. `champs_du_dossier`).
        let envois = self.envois(magasin);
        let (dans_les_envois, autres): (Vec<_>, Vec<_>) =
            cibles.into_iter().partition(|(c, _)| self.champs_du_dossier(c, &envois) != self.champs);
        let mut faits = Vec::new();
        for (groupe, champs) in [(autres, self.champs), (dans_les_envois, Champs::ObjetDestinataires)] {
            if groupe.is_empty() || !self.actuelle() {
                continue;
            }
            let Some(requete) = crate::microsoft::requete_recherche(mots, champs) else {
                continue;
            };
            let seul = match groupe.as_slice() {
                [(chemin, _)] => ids.get(chemin).cloned(),
                _ => None,
            };
            let Ok(trouves) = graph.chercher(seul.as_deref(), &requete, RECHERCHE_MAX) else {
                continue;
            };
            for (chemin, _) in &groupe {
                if !self.actuelle() {
                    break;
                }
                let Some(id_graph) = ids.get(chemin) else {
                    continue;
                };
                let mids: Vec<String> = trouves
                    .iter()
                    .filter(|t| seul.is_some() || t.dossier == *id_graph)
                    .map(|t| t.message_id.clone())
                    .collect();
                let (uids, inacheve) = self.rattacher(client, ouvrir, magasin, chemin, &mids);
                *restants -= 1;
                remettre(self.issue_de(chemin, uids, inacheve, *restants));
                faits.push(chemin.clone());
            }
        }
        faits
    }

    /// UID des messages que Graph a trouvés dans un dossier : ceux de l'index,
    /// d'après leur `Message-ID` ; les autres — dossier jamais ouvert sur le
    /// poste, message arrivé depuis sa dernière lecture — retrouvés sur le
    /// serveur IMAP par leur `Message-ID` et rangés dans l'index, comme
    /// `dans_le_dossier` range ce qu'il trouve. Ce qui manque encore est dit
    /// dans le motif.
    fn rattacher(
        &self,
        client: &mut Option<Client>,
        ouvrir: &mut dyn FnMut() -> Result<Client, Erreur>,
        magasin: &Magasin,
        chemin: &str,
        mids: &[String],
    ) -> (Vec<u32>, Option<String>) {
        let Ok(id) = magasin.dossier_id(self.compte, chemin) else {
            return (Vec::new(), None);
        };
        let (uids, mut absents) = magasin.uids_par_message_id(id, mids).unwrap_or_default();
        if absents.is_empty() || !self.actuelle() {
            return (uids, None);
        }
        absents.truncate(RECHERCHE_MAX);
        if client.is_none() {
            if let Ok(c) = ouvrir() {
                *client = Some(c);
            }
        }
        if let Some(c) = client.as_mut() {
            let perdue = match c.examiner(chemin) {
                // Dossier recréé depuis la dernière synchronisation : ses UID
                // ne désignent plus les messages de l'index.
                Ok(etat)
                    if magasin
                        .dossier(id)
                        .ok()
                        .flatten()
                        .is_some_and(|d| d.uid_validity != 0 && d.uid_validity != etat.uid_validity) =>
                {
                    false
                }
                Ok(_) => match c.chercher_messages_id(&absents) {
                    Ok(retrouves) => {
                        synchro::completer(magasin, c, id, &retrouves, RECHERCHE_MAX).is_err_and(|e| e.reseau())
                    }
                    Err(Erreur::Refuse(_)) => false,
                    Err(_) => true,
                },
                Err(Erreur::Refuse(_)) => false,
                Err(_) => true,
            };
            if perdue {
                *client = None;
            }
        }
        let (uids, absents) = magasin.uids_par_message_id(id, mids).unwrap_or((uids, absents));
        let motif = match absents.len() {
            0 => None,
            1 => Some("1 message trouvé par Microsoft 365 n'a pas pu être relu sur le serveur".to_string()),
            n => Some(format!("{n} messages trouvés par Microsoft 365 n'ont pas pu être relus sur le serveur")),
        };
        (uids, motif)
    }

    /// Cherche dans un dossier, et range dans l'index ceux des messages
    /// trouvés qu'il n'a pas encore — les plus récents, `RECHERCHE_MAX` au
    /// plus : un dossier jamais ouvert rend ses résultats comme les autres.
    /// Sans réponse, la session est fermée (elle est au milieu d'une
    /// commande) ; `dernier` : pas de reprise après, l'échec est rendu.
    #[allow(clippy::too_many_arguments)]
    fn dans_le_dossier(
        &self,
        client: &mut Option<Client>,
        ouvrir: &mut dyn FnMut() -> Result<Client, Erreur>,
        magasin: &Magasin,
        chemin: &str,
        (mots, categories): (&str, &[Vec<String>]),
        delai: Duration,
        dernier: bool,
    ) -> Etape {
        let echec = |motif: String| if dernier { Etape::Inacheve(motif) } else { Etape::Reporte };
        if client.is_none() {
            match ouvrir() {
                Ok(c) => *client = Some(c),
                Err(e) => return echec(format!("connexion impossible ({e})")),
            }
        }
        let c = client.as_mut().expect("session de recherche");
        let etat = match c.examiner(chemin) {
            Ok(etat) => etat,
            // Disparu, ou refusé : il ne rend rien.
            Err(Erreur::Refuse(_)) => return Etape::Trouves(Vec::new()),
            Err(e) => {
                *client = None;
                return echec(format!("connexion perdue ({e})"));
            }
        };
        let courante = self.courante.clone();
        let numero = self.numero;
        let attente = Attente {
            delai,
            // Au dernier passage, la progression envoyée par le serveur
            // (`* OK Indexed 40% …`) prolonge l'attente.
            prolonger: dernier,
            continuer: Arc::new(move || courante.load(Ordering::SeqCst) == numero),
        };
        // Éléments envoyés et brouillons : leurs destinataires à la place de
        // l'expéditeur.
        let champs = self.champs_du_dossier(chemin, &self.envois(magasin));
        let debut = Instant::now();
        let uids = match c.chercher_patiemment(mots, categories, champs, attente) {
            Ok(uids) => uids,
            Err(Erreur::Abandon) => {
                *client = None;
                return Etape::Abandon;
            }
            Err(Erreur::Delai) => {
                *client = None;
                return echec(format!("pas de réponse du serveur en {}", duree_lisible(debut.elapsed())));
            }
            // Dovecot a attendu son indexeur jusqu'au bout (`fts_index_timeout`).
            Err(Erreur::Refuse(m)) if m.contains("[INUSE]") => {
                return Etape::Inacheve("le serveur prépare encore l'index de recherche de ce dossier".into())
            }
            // Recherche refusée (texte que le serveur ne sait pas chercher…).
            Err(Erreur::Refuse(_)) => return Etape::Trouves(Vec::new()),
            Err(e) => {
                *client = None;
                return echec(format!("connexion perdue ({e})"));
            }
        };
        let Ok(id) = magasin.dossier_id(self.compte, chemin) else {
            return Etape::Trouves(uids);
        };
        // Dossier recréé sur le serveur depuis la dernière synchronisation :
        // ces UID ne désignent plus les messages de l'index, que la session
        // du compte reprendra.
        if magasin
            .dossier(id)
            .ok()
            .flatten()
            .is_some_and(|d| d.uid_validity != 0 && d.uid_validity != etat.uid_validity)
        {
            return Etape::Trouves(Vec::new());
        }
        if let Err(e) = synchro::completer(magasin, c, id, &uids, RECHERCHE_MAX) {
            if e.reseau() {
                *client = None;
            }
        }
        Etape::Trouves(uids)
    }
}

/// Ce dont la recherche d'un compte Microsoft 365 a besoin de Graph (#179) :
/// un faux dans les essais.
trait RechercheGraph {
    /// Identifiants Graph des dossiers `(chemin, séparateur)` ; un dossier
    /// introuvable dans Graph n'y est pas. Erreur : Graph n'a pas répondu.
    fn dossiers(&mut self, cibles: &[(String, String)]) -> Result<HashMap<String, String>, String>;
    /// Messages trouvés par la requête KQL `requete`, dans le dossier Graph
    /// `dossier` ou dans toute la boîte, `limite` au plus.
    fn chercher(
        &mut self,
        dossier: Option<&str>,
        requete: &str,
        limite: usize,
    ) -> Result<Vec<crate::microsoft::TrouveGraph>, String>;
}

/// Graph d'un compte Microsoft 365, par ses jetons — ceux de la session du
/// compte, partagés : un jeton renouvelé ici sert aussi là.
struct GraphDuCompte {
    jetons: crate::oauth::Partage,
}

impl GraphDuCompte {
    fn jeton(&self) -> Result<String, String> {
        crate::microsoft::jeton_acces(&self.jetons, crate::microsoft::PORTEE_ENVOI).map_err(|e| e.to_string())
    }
}

impl RechercheGraph for GraphDuCompte {
    fn dossiers(&mut self, cibles: &[(String, String)]) -> Result<HashMap<String, String>, String> {
        let jeton = self.jeton()?;
        // Un dossier : sa descente suffit ; plusieurs : l'arborescence,
        // relevée une fois.
        if let [(chemin, separateur)] = cibles {
            return match crate::microsoft::dossier_graph(&jeton, chemin, separateur) {
                Ok(id) => Ok(HashMap::from([(chemin.clone(), id)])),
                Err(crate::microsoft::ErreurOAuth::Refus { code, .. }) if code == "DossierInconnu" => {
                    Ok(HashMap::new())
                }
                Err(e) => Err(e.to_string()),
            };
        }
        let arbre = crate::microsoft::arborescence(&jeton).map_err(|e| e.to_string())?;
        Ok(cibles.iter().filter_map(|(c, s)| arbre.id_du_chemin(c, s).map(|id| (c.clone(), id))).collect())
    }

    fn chercher(
        &mut self,
        dossier: Option<&str>,
        requete: &str,
        limite: usize,
    ) -> Result<Vec<crate::microsoft::TrouveGraph>, String> {
        let jeton = self.jeton()?;
        crate::microsoft::chercher(&jeton, dossier, requete, limite).map_err(|e| e.to_string())
    }
}

/// La case « Objet et expéditeur seulement » de la recherche (0.6.38) : sans
/// elle, le serveur cherche aussi dans le texte des messages et, sur Mailcow,
/// dans celui de leurs pièces jointes. Avec elle, les éléments envoyés et les
/// brouillons se cherchent par leurs destinataires (`ObjetDestinataires`,
/// cf. `Recherche::champs_du_dossier`).
fn champs_recherche(objet_seul: bool, non_lus_seuls: bool) -> Champs {
    if non_lus_seuls {
        Champs::NonLus
    } else if objet_seul {
        Champs::ObjetExpediteur
    } else {
        Champs::Texte
    }
}

/// Dossiers de la boîte qui contient le dossier `chemin` du compte (0.6.45) :
/// la boîte partagée dont il fait partie — ses seuls dossiers
/// « Shared/contact@exemple.fr/… » —, sinon la boîte personnelle du compte,
/// tous ses dossiers hors des boîtes partagées qu'il voit. « Cette boîte »
/// comprenait jusque-là tout le compte IMAP : chercher dans sa boîte
/// ramenait aussi les messages des boîtes partagées, et plus lentement.
fn dossiers_de_la_boite(magasin: &Magasin, compte: i64, chemin: &str) -> Vec<DossierLocal> {
    let dossiers = magasin.dossiers(compte).unwrap_or_default();
    let partagees = magasin
        .comptes()
        .unwrap_or_default()
        .into_iter()
        .find(|c| c.id == compte)
        .map(|c| c.partagees)
        .unwrap_or_default();
    let boite_de =
        |d: &DossierLocal| crate::protocole::boite_partagee(&d.chemin, &d.separateur, &partagees).map(|(_, a)| a);
    let visee = dossiers.iter().find(|d| d.chemin == chemin).and_then(boite_de);
    dossiers.into_iter().filter(|d| boite_de(d) == visee).collect()
}

/// Une durée pour l'utilisateur : « 45 s », « 5 min », « 5 min 30 s ».
fn duree_lisible(duree: Duration) -> String {
    let secondes = duree.as_secs();
    match (secondes / 60, secondes % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

fn echec(etape: &'static str, message: String, erreur: &Echec) -> Issue {
    let session_perdue = erreur.reseau();
    Issue::Echec { etape: if session_perdue { "reseau" } else { etape }, message, session_perdue }
}

// ---------------------------------------------------------------- sérialisation

/// Sérialise un dossier pour l'interface.
/// Vrai si `d` est dans `parent`, à quelque profondeur que ce soit : la
/// parenté se lit au chemin — « A/B/C » est sous « A ».
fn est_sous(parent: &DossierLocal, d: &DossierLocal) -> bool {
    !parent.separateur.is_empty()
        && d.chemin.len() > parent.chemin.len() + parent.separateur.len()
        && d.chemin.starts_with(&parent.chemin)
        && d.chemin[parent.chemin.len()..].starts_with(&parent.separateur)
}

/// Dossiers montrés quand les dossiers masqués sont cachés : ni un dossier
/// masqué, ni rien de ce qu'il contient — ses sous-dossiers réapparaissaient
/// seuls, à la racine (retour du mainteneur, 01/10).
fn sans_masques(dossiers: Vec<DossierLocal>) -> Vec<DossierLocal> {
    let masques: Vec<DossierLocal> = dossiers.iter().filter(|d| d.masque).cloned().collect();
    dossiers.into_iter().filter(|d| !d.masque && !masques.iter().any(|p| est_sous(p, d))).collect()
}

/// Dossiers d'un compte tels que l'arborescence les montre : chacun suivi de
/// ses sous-dossiers — et non plus à sa place dans l'ordre alphabétique, où
/// « INBOX/Banque » tombait après « Eléments infectés » et semblait en
/// dépendre —, rien sous un dossier replié, et pour chacun l'indication
/// qu'il a des sous-dossiers (le chevron). La parenté se lit au chemin :
/// « A/B » est sous « A ». Les dossiers de tête gardent l'ordre de l'index
/// (boîte de réception, dossiers à rôle, puis les autres) ; les
/// sous-dossiers suivent l'ordre alphabétique, sans égard aux majuscules ni
/// aux accents : « Véolia » se rangeait après « Vulco », où personne ne le
/// cherchait (retour d'un utilisateur, 22/12).
fn arbre_visible(dossiers: &[DossierLocal]) -> Vec<(&DossierLocal, bool)> {
    let sous = est_sous;
    // Parent direct : le plus long des dossiers qui contiennent celui-ci.
    let parents: Vec<Option<usize>> = dossiers
        .iter()
        .map(|d| (0..dossiers.len()).filter(|&i| sous(&dossiers[i], d)).max_by_key(|&i| dossiers[i].chemin.len()))
        .collect();
    let enfants = |i: Option<usize>| -> Vec<usize> {
        let mut liste: Vec<usize> = (0..dossiers.len()).filter(|&j| parents[j] == i).collect();
        if i.is_some() {
            liste.sort_by_cached_key(|&j| (categories::pour_le_tri(&dossiers[j].nom), j));
        }
        liste
    };
    fn visiter<'a>(
        i: usize,
        dossiers: &'a [DossierLocal],
        enfants: &dyn Fn(Option<usize>) -> Vec<usize>,
        sortie: &mut Vec<(&'a DossierLocal, bool)>,
    ) {
        let directs = enfants(Some(i));
        sortie.push((&dossiers[i], !directs.is_empty()));
        if !dossiers[i].replie {
            for j in directs {
                visiter(j, dossiers, enfants, sortie);
            }
        }
    }
    let mut sortie = Vec::with_capacity(dossiers.len());
    for racine in enfants(None) {
        visiter(racine, dossiers, &enfants, &mut sortie);
    }
    sortie
}

/// Non-lus cumulés de `dossiers`, pour un compte ou un dossier parent : ni la
/// corbeille ni les indésirables n'y comptent, comme dans Outlook.
fn non_lus_cumules<'a>(dossiers: impl Iterator<Item = &'a DossierLocal>) -> u32 {
    dossiers.filter(|d| d.selectionnable && d.role != "Trash" && d.role != "Junk").map(|d| d.non_lus).sum()
}

/// Boîte partagée d'un dossier et, au premier niveau de cette boîte, rôle lu à
/// son nom (0.6.25, cf. `protocole::boite_partagee`) : de quoi l'afficher
/// « Boîte de réception — contact@exemple.fr » plutôt que « INBOX — » suivi de
/// l'adresse du compte. Vides hors d'une boîte partagée.
fn partage_du_dossier(chemin: &str, separateur: &str, nom: &str, partagees: &[String]) -> (String, &'static str) {
    match crate::protocole::boite_partagee(chemin, separateur, partagees) {
        Some((rang, adresse)) => {
            let premier_niveau = chemin.split(separateur).count() == rang + 2;
            (adresse, if premier_niveau { crate::protocole::role_partage(nom) } else { "" })
        }
        None => (String::new(), ""),
    }
}

/// Ligne d'un dossier pour l'arborescence ; `sous` : non-lus de ses
/// sous-dossiers ; `partagees` : adresses des boîtes partagées du compte.
fn json_dossier(
    genre: &str,
    d: &DossierLocal,
    adresse: &str,
    profondeur: u32,
    enfants: bool,
    sous: u32,
    partagees: &[String],
) -> String {
    let (proprietaire, role_partage) = partage_du_dossier(&d.chemin, &d.separateur, &d.nom, partagees);
    format!(
        r#"{{"genre":{},"compte":{},"adresse":{},"chemin":{},"nom":{},"separateur":{},"profondeur":{},"role":{},"selectionnable":{},"messages":{},"nonLus":{},"nonLusSous":{},"masque":{},"favori":{},"enfants":{},"replie":{},"proprietaire":{},"rolePartage":{}}}"#,
        texte_json(genre),
        d.compte_id,
        texte_json(adresse),
        texte_json(&d.chemin),
        texte_json(&d.nom),
        texte_json(&d.separateur),
        profondeur,
        texte_json(&d.role),
        d.selectionnable,
        d.messages,
        d.non_lus,
        sous,
        d.masque,
        d.favori.is_some(),
        enfants,
        d.replie,
        texte_json(&proprietaire),
        texte_json(role_partage)
    )
}

/// Sérialise les pièces jointes d'un message pour l'interface.
fn json_pieces(pieces: &[crate::index::PieceJointe]) -> String {
    let corps: Vec<String> = pieces
        .iter()
        .map(|p| {
            format!(
                r#"{{"indice":{},"nom":{},"type":{},"taille":{},"risquee":{}}}"#,
                p.indice,
                texte_json(&p.nom),
                texte_json(&p.type_mime),
                p.taille,
                p.risquee
            )
        })
        .collect();
    format!("[{}]", corps.join(","))
}

/// Résultats d'une recherche dans l'index ; au-delà, l'interface demande de
/// préciser.
const RECHERCHE_MAX: usize = 500;

/// Boîte de réception unifiée : les messages les plus récents de toutes les
/// boîtes de réception, au plus.
const UNIFIEE_MAX: usize = 1000;

/// Messages trouvés dans tous les comptes : la ligne d'une liste, plus son
/// compte, son chemin et le nom de son dossier.
/// Drapeaux posés sur le message d'origine une fois la réponse ou le
/// transfert parti.
fn drapeaux_d_origine(mode: &str) -> &'static [&'static str] {
    match mode {
        "transferer" => &["$Forwarded"],
        "repondre_tous" => &["\\Answered", "$ReplyAll"],
        _ => &["\\Answered"],
    }
}

/// Chemin d'un dossier découpé en noms lisibles, du premier niveau au dossier
/// lui-même : « INBOX.&AMk-l&AOk-ments envoy&AOk-s » → « INBOX »,
/// « Éléments envoyés ».
fn segments_du_chemin(chemin: &str, separateur: &str) -> Vec<String> {
    match separateur.chars().next() {
        Some(sep) => chemin.split(sep).map(crate::protocole::decoder_utf7).collect(),
        None => vec![crate::protocole::decoder_utf7(chemin)],
    }
}

/// Messages trouvés, avec leur dossier ; `partagees` : adresses des boîtes
/// partagées de chaque compte (cf. `partage_du_dossier`).
fn json_trouves(trouves: &[crate::magasin::Trouve], partagees: &HashMap<i64, Vec<String>>) -> String {
    let corps: Vec<String> = trouves
        .iter()
        .map(|t| {
            let ligne = json_message(&t.message);
            let segments: Vec<String> =
                segments_du_chemin(&t.chemin, &t.separateur).iter().map(|s| texte_json(s)).collect();
            let (proprietaire, role_partage) = partage_du_dossier(
                &t.chemin,
                &t.separateur,
                &t.nom_dossier,
                partagees.get(&t.compte).map(Vec::as_slice).unwrap_or_default(),
            );
            format!(
                r#"{},"compte":{},"chemin":{},"dossier":{},"proprietaire":{},"rolePartage":{},"segments":[{}],"role":{}}}"#,
                &ligne[..ligne.len() - 1],
                t.compte,
                texte_json(&t.chemin),
                texte_json(&t.nom_dossier),
                texte_json(&proprietaire),
                texte_json(role_partage),
                segments.join(","),
                texte_json(&t.role)
            )
        })
        .collect();
    format!("[{}]", corps.join(","))
}

/// Adresses des boîtes partagées de chaque compte, pour `json_trouves`.
fn partagees_par_compte(magasin: &Magasin) -> HashMap<i64, Vec<String>> {
    magasin.comptes().unwrap_or_default().into_iter().map(|c| (c.id, c.partagees)).collect()
}

/// Sérialise une liste de messages pour l'interface.
fn json_messages(messages: &[MessageLocal]) -> String {
    let corps: Vec<String> = messages.iter().map(json_message).collect();
    format!("[{}]", corps.join(","))
}

fn json_message(m: &MessageLocal) -> String {
    format!(
        r#"{{"uid":{},"h":{},"expediteur":{},"adresse":{},"destinataires":{},"sujet":{},"date":{},"taille":{},"lu":{},"repondu":{},"reponduTous":{},"transfere":{},"pieces":{},"suivi":{},"importance":{},"motsCles":{}}}"#,
        m.uid,
        m.horodatage,
        texte_json(&m.expediteur),
        texte_json(&m.adresse),
        texte_json(&m.destinataires),
        texte_json(&m.sujet),
        texte_json(&m.date),
        m.taille,
        m.lu,
        m.repondu,
        m.repondu_tous,
        m.transfere,
        m.pieces,
        m.suivi,
        m.importance,
        texte_json(&m.mots_cles)
    )
}

/// Au-delà, l'interface relit la liste entière plutôt que d'appliquer les
/// changements un à un.
const CHANGEMENTS_MAX: usize = 2000;

/// Réponse de `changements_liste` quand la version du dossier n'a pas bougé.
const AUCUN_CHANGEMENT: &str = r#"{"retires":[],"ajoutes":[],"modifies":[]}"#;

/// UID, date et empreinte de chaque message d'une liste.
fn empreintes_de(liste: &[MessageLocal]) -> Vec<(u32, i64, u64)> {
    liste.iter().map(|m| (m.uid, m.horodatage, empreinte(m))).collect()
}

/// Empreinte des champs affichés d'un message.
fn empreinte(m: &MessageLocal) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.hash(&mut h);
    h.finish()
}

/// Différence entre la liste envoyée (`avant`) et l'index (`apres`, avec ses
/// empreintes) : retirés, ajoutés et modifiés, en JSON ; `None` s'il y en a
/// trop. Un message dont la date a changé est retiré puis ajouté : sa place
/// dans la liste triée n'est plus la même.
fn changements(avant: &[(u32, i64, u64)], apres: &[MessageLocal], empreintes: &[(u32, i64, u64)]) -> Option<String> {
    let connus: HashMap<u32, (i64, u64)> = avant.iter().map(|&(u, h, e)| (u, (h, e))).collect();
    let nouveaux: HashMap<u32, i64> = empreintes.iter().map(|&(u, h, _)| (u, h)).collect();
    let retires: Vec<String> = avant
        .iter()
        .filter(|(u, h, _)| nouveaux.get(u) != Some(h))
        .map(|(u, h, _)| format!(r#"{{"uid":{u},"h":{h}}}"#))
        .collect();
    if retires.len() > CHANGEMENTS_MAX {
        return None;
    }
    let (mut ajoutes, mut modifies) = (Vec::new(), Vec::new());
    for (m, &(_, h, e)) in apres.iter().zip(empreintes) {
        match connus.get(&m.uid) {
            Some(&(h0, e0)) if h0 == h => {
                if e0 != e {
                    modifies.push(m.clone());
                }
            }
            _ => ajoutes.push(m.clone()),
        }
        if retires.len() + ajoutes.len() + modifies.len() > CHANGEMENTS_MAX {
            return None;
        }
    }
    Some(format!(
        r#"{{"retires":[{}],"ajoutes":{},"modifies":{}}}"#,
        retires.join(","),
        json_messages(&ajoutes),
        json_messages(&modifies)
    ))
}

/// Chaîne JSON échappée. Écrite ici pour ne pas dépendre d'un sérialiseur
/// entier là où quelques champs suffisent — et testée pour les cas qui mordent.
fn texte_json(valeur: &str) -> String {
    let mut sortie = String::with_capacity(valeur.len() + 2);
    sortie.push('"');
    for c in valeur.chars() {
        match c {
            '"' => sortie.push_str("\\\""),
            '\\' => sortie.push_str("\\\\"),
            '\n' => sortie.push_str("\\n"),
            '\r' => sortie.push_str("\\r"),
            '\t' => sortie.push_str("\\t"),
            c if (c as u32) < 0x20 => sortie.push_str(&format!("\\u{:04x}", c as u32)),
            // Séparateurs de ligne Unicode : valides en JSON, mais pas dans un
            // littéral JavaScript ancien ; on les échappe par prudence.
            '\u{2028}' => sortie.push_str("\\u2028"),
            '\u{2029}' => sortie.push_str("\\u2029"),
            c => sortie.push(c),
        }
    }
    sortie.push('"');
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    /// « Supprimer ce dossier » (0.8.5) : le nom d'un dossier, et ce qui est
    /// sous un autre (la corbeille).
    #[test]
    fn dossiers_sous_la_corbeille() {
        assert_eq!(feuille("Projets/2025/Devis", "/"), "Devis");
        assert_eq!(feuille("INBOX.Projets", "."), "Projets");
        assert_eq!(feuille("Projets", ""), "Projets");
        assert!(sous_dossier_de("Trash/Projets", "Trash", "/"));
        assert!(sous_dossier_de("Trash/Projets/2025", "Trash", "/"));
        assert!(!sous_dossier_de("Trash", "Trash", "/"));
        // « Trash2 » n'est pas sous « Trash ».
        assert!(!sous_dossier_de("Trash2/Projets", "Trash", "/"));
        assert!(!sous_dossier_de("Trash/Projets", "Trash", ""));
        assert!(sous_dossier_de("INBOX.Trash.Projets", "INBOX.Trash", "."));
    }

    /// Couleurs d'Outlook (0.9.0) : d'office sur les catégories grises
    /// seulement ; toutes à la demande.
    #[test]
    fn couleurs_d_outlook_sur_le_catalogue() {
        let mut catalogue = Catalogue::lire("");
        let grise =
            Categorie { mot_cle: "devis".into(), nom: "Devis".into(), couleur: categories::COULEUR_INCONNUE.into() };
        catalogue.appliquer(&Changement::Poser(grise)).unwrap();
        let couleurs =
            vec![("devis".to_string(), "#0078D4".to_string()), (" Important".to_string(), "#13A10E".to_string())];
        let couleur = |c: &Catalogue, mot: &str| c.liste().into_iter().find(|x| x.mot_cle == mot).unwrap().couleur;
        assert!(colorer(&mut catalogue, &couleurs, false));
        assert_eq!(couleur(&catalogue, "devis"), "#0078D4");
        // Une couleur choisie dans MMail reste.
        assert_eq!(couleur(&catalogue, "$label1"), "#FF0000");
        assert!(colorer(&mut catalogue, &couleurs, true));
        assert_eq!(couleur(&catalogue, "$label1"), "#13A10E");
        assert!(!colorer(&mut catalogue, &couleurs, true));
    }

    fn dossier(chemin: &str) -> Commande {
        Commande::OuvrirDossier(chemin.into())
    }
    /// Lecture pour le volet : son numéro d'affichage n'est jamais 0.
    fn corps(uid: u32) -> Commande {
        Commande::Corps { chemin: "INBOX".into(), uid, brut: false, distantes: false, numero: uid as u64 }
    }
    fn noms(file: &[Commande]) -> Vec<String> {
        file.iter()
            .map(|c| match c {
                Commande::OuvrirDossier(d) => format!("ouvrir {d}"),
                Commande::Corps { uid, .. } => format!("corps {uid}"),
                Commande::Piece { uid, .. } => format!("piece {uid}"),
                Commande::JoindreMessages { uids, .. } => format!("joindre {uids:?}"),
                Commande::MarquerLu { .. } => "marquer".into(),
                Commande::MarquerSuivi { .. } => "suivi".into(),
                Commande::MarquerCategorie { .. } => "categorie".into(),
                Commande::Catalogue { .. } => "catalogue".into(),
                Commande::CouleursOutlook => "couleurs".into(),
                Commande::Regles => "regles".into(),
                Commande::Absence(None) => "absence".into(),
                Commande::Absence(Some(_)) => "poser-absence".into(),
                Commande::Confirmer { .. } => "confirmer".into(),
                Commande::EnvoyerDifferes { .. } => "differes".into(),
                Commande::Deplacer { .. } => "deplacer".into(),
                Commande::Rapatrier { .. } => "rapatrier".into(),
                Commande::ViderDossiers { .. } => "vider".into(),
                Commande::Effacer { .. } => "effacer".into(),
                Commande::PreparerPurge { .. } => "preparer-purge".into(),
                Commande::CreerDossier { .. } => "creer".into(),
                Commande::RenommerDossier { .. } => "renommer".into(),
                Commande::EffacerDossiers { .. } => "effacer-dossiers".into(),
                Commande::Arborescence => "arborescence".into(),
                Commande::Reprendre(_) => "reprendre".into(),
                Commande::Veille => "veille".into(),
                Commande::Signale => "signale".into(),
                Commande::Precharger { chemin } => format!("precharger {chemin}"),
                Commande::RelevePartagees => "releve-partagees".into(),
                Commande::Preparer { .. } => "preparer".into(),
                Commande::Envoyer { .. } => "envoyer".into(),
                Commande::ApresEnvoi { .. } => "apres-envoi".into(),
                Commande::Brouillon { .. } => "brouillon".into(),
            })
            .collect()
    }

    #[test]
    fn prechargement_derriere_ce_que_l_utilisateur_demande() {
        let (mut file, abandonnees) =
            regrouper(vec![Commande::Precharger { chemin: "INBOX".into() }, dossier("Sent"), corps(4)]);
        file.sort_by_key(Commande::rang);
        assert_eq!(noms(&file), vec!["ouvrir Sent", "corps 4", "precharger INBOX"]);
        assert_eq!(abandonnees, 0);
        assert!(!Commande::Precharger { chemin: "INBOX".into() }.comptee());
    }

    /// La lecture pour la fenêtre d'un message (numéro 0, 0.6.16) reste dans
    /// la file, quoi que l'on demande ensuite au volet.
    #[test]
    fn lecture_d_une_fenetre_jamais_abandonnee() {
        let fenetre = Commande::Corps { chemin: "Archives".into(), uid: 9, brut: false, distantes: false, numero: 0 };
        let (file, abandonnees) = regrouper(vec![fenetre, corps(1), dossier("Sent"), corps(2)]);
        assert_eq!(noms(&file), vec!["corps 9", "ouvrir Sent", "corps 2"]);
        assert_eq!(abandonnees, 1);
    }

    #[test]
    fn seul_le_dernier_dossier_demande_est_lu() {
        let (file, abandonnees) = regrouper(vec![dossier("INBOX"), dossier("Sent"), dossier("Archives")]);
        assert_eq!(noms(&file), vec!["ouvrir Archives"]);
        assert_eq!(abandonnees, 2);
    }

    #[test]
    fn un_message_delaisse_n_est_pas_telecharge() {
        let (file, _) = regrouper(vec![corps(1), corps(2), corps(3)]);
        assert_eq!(noms(&file), vec!["corps 3"]);
        // Changer de dossier rend caduque la lecture d'un message de l'ancien.
        let (file, _) = regrouper(vec![corps(4), dossier("Sent")]);
        assert_eq!(noms(&file), vec!["ouvrir Sent"]);
    }

    #[test]
    fn un_deplacement_n_est_jamais_abandonne() {
        let deplacer = Commande::Deplacer {
            source: "INBOX".into(),
            uids: vec![1],
            cible: Cible { compte: 1, chemin: "Archives".into(), identifiants: None },
            annulable: true,
        };
        let marquer = Commande::MarquerLu { chemin: "INBOX".into(), uids: vec![2], lu: true, discret: false };
        let (file, abandonnees) = regrouper(vec![dossier("INBOX"), deplacer, marquer, dossier("Sent"), corps(9)]);
        assert_eq!(noms(&file), vec!["deplacer", "marquer", "ouvrir Sent", "corps 9"]);
        assert_eq!(abandonnees, 1);
    }

    #[test]
    fn la_veille_cede_la_place_et_ne_compte_pas() {
        let (file, abandonnees) = regrouper(vec![Commande::Veille, dossier("INBOX")]);
        assert_eq!(noms(&file), vec!["ouvrir INBOX"]);
        assert_eq!(abandonnees, 0, "la veille n'a pas été comptée à l'envoi");
    }

    #[test]
    fn la_veille_n_est_pas_chassee_par_une_tache_de_fond() {
        // La minuterie des envois différés écrit à chaque compte toutes les
        // minutes : elle ne doit pas faire sauter la veille.
        let differes = Commande::EnvoyerDifferes {
            identifiants: Identifiants {
                hote: "h".into(),
                hote_envoi: String::new(),
                utilisateur: "u".into(),
                mot_de_passe: "p".into(),
                oauth: None,
            },
        };
        let (file, _) = regrouper(vec![Commande::Veille, differes]);
        assert_eq!(noms(&file), vec!["veille", "differes"]);
        let (file, _) = regrouper(vec![Commande::Veille, Commande::Veille]);
        assert_eq!(noms(&file), vec!["veille"]);
    }

    fn local(chemin: &str, role: &str) -> DossierLocal {
        let nom = chemin.rsplit('/').next().unwrap_or(chemin).to_string();
        DossierLocal { chemin: chemin.into(), nom, role: role.into(), selectionnable: true, ..Default::default() }
    }

    #[test]
    fn seuls_les_roles_corbeille_et_indesirables_sont_vides() {
        let dossiers = vec![
            local("INBOX", ""),
            local("Trash", "Trash"),
            local("Junk", "Junk"),
            local("Spambox", ""),
            local("Clients/Signalements spam", ""),
            local("Corbeille", ""),
            local("Sent", "Sent"),
        ];
        assert_eq!(dossiers_a_vider(&dossiers), vec!["Trash", "Junk"]);
    }

    #[test]
    fn effacables_la_corbeille_et_les_indesirables() {
        let avec_roles = vec![
            local("INBOX", ""),
            local("Trash", "Trash"),
            local("Junk", "Junk"),
            local("Clients/Signalements spam", ""),
            local("Corbeille", ""),
            local("Sent", "Sent"),
        ];
        let effacables: Vec<&str> =
            avec_roles.iter().map(|d| d.chemin.as_str()).filter(|c| dossier_effacable(&avec_roles, c)).collect();
        assert_eq!(effacables, vec!["Trash", "Junk"]);
        // Rôles annoncés, sans `\Junk` : « Indésirable » y range, mais le
        // dossier reste à l'utilisateur, « Supprimer » y met à la corbeille.
        let sans_junk = vec![local("Trash", "Trash"), local("Signalements spam", "")];
        assert_eq!(dossier_indesirables(&sans_junk).as_deref(), Some("Signalements spam"));
        assert!(!dossier_effacable(&sans_junk, "Signalements spam"));
        // OVH : pas de rôle annoncé, les noms usuels.
        let sans_roles = vec![local("INBOX", ""), local("Corbeille", ""), local("Spam", ""), local("Clients", "")];
        let effacables: Vec<&str> =
            sans_roles.iter().map(|d| d.chemin.as_str()).filter(|c| dossier_effacable(&sans_roles, c)).collect();
        assert_eq!(effacables, vec!["Corbeille", "Spam"]);
        assert!(!dossier_effacable(&sans_roles, ""));
        assert!(!dossier_effacable(&sans_roles, "Inconnu"));
    }

    /// Supprimer dans une boîte partagée (0.6.35) : sa corbeille, jamais celle
    /// du compte ; dans cette corbeille, effacement après confirmation, sans
    /// que « Vider les corbeilles » y touche.
    #[test]
    fn corbeille_d_une_boite_partagee() {
        let avec = |chemin: &str, role: &str| DossierLocal { separateur: "/".into(), ..local(chemin, role) };
        let mut racine = avec("Shared", "");
        racine.selectionnable = false;
        let mut boite = avec("Shared/contact@exemple.fr", "");
        boite.selectionnable = false;
        let dossiers = vec![
            avec("INBOX", ""),
            avec("Trash", "Trash"),
            avec("Junk", "Junk"),
            racine,
            boite,
            avec("Shared/contact@exemple.fr/INBOX", ""),
            avec("Shared/contact@exemple.fr/INBOX/Commandes", ""),
            avec("Shared/contact@exemple.fr/INBOX/Commandes/Trash", ""),
            avec("Shared/contact@exemple.fr/Trash", ""),
            avec("Shared/contact@exemple.fr/Junk", ""),
            avec("Shared/admin@x.fr/INBOX", ""),
        ];
        let partagees = vec!["contact@exemple.fr".to_string(), "admin@x.fr".to_string()];
        let corbeille = |chemin: &str| corbeille_partagee(&dossiers, chemin, &partagees);
        let partagee = Some(Some("Shared/contact@exemple.fr/Trash".to_string()));
        assert_eq!(corbeille("Shared/contact@exemple.fr/INBOX"), partagee);
        // Un sous-dossier nommé « Trash » n'est pas la corbeille de la boîte.
        assert_eq!(corbeille("Shared/contact@exemple.fr/INBOX/Commandes"), partagee);
        assert_eq!(corbeille("Shared/contact@exemple.fr/INBOX/Commandes/Trash"), partagee);
        assert_eq!(corbeille("Shared/contact@exemple.fr/Junk"), partagee);
        assert_eq!(corbeille("Shared/contact@exemple.fr/Trash"), partagee);
        // Boîte partagée sans corbeille : rien, plutôt que celle du compte.
        assert_eq!(corbeille("Shared/admin@x.fr/INBOX"), Some(None));
        // Hors d'une boîte partagée : la corbeille du compte, comme avant.
        assert_eq!(corbeille("INBOX"), None);
        assert_eq!(corbeille("Shared/inconnu@exemple.fr/INBOX"), None);
        assert_eq!(dossier_de_role(&dossiers, "Trash").as_deref(), Some("Trash"));

        let effacable = |chemin: &str| effacable_dans(&dossiers, chemin, &partagees);
        assert!(effacable("Trash"));
        assert!(effacable("Junk"));
        assert!(effacable("Shared/contact@exemple.fr/Trash"));
        assert!(!effacable("Shared/contact@exemple.fr/Junk"));
        assert!(!effacable("Shared/contact@exemple.fr/INBOX"));
        assert!(!effacable("Shared/contact@exemple.fr/INBOX/Commandes/Trash"));
        assert!(!effacable("INBOX"));
        assert_eq!(dossiers_a_vider(&dossiers), vec!["Trash", "Junk"]);

        // Un serveur qui annonce le rôle dans l'espace partagé : il prime sur le nom.
        let annonce = vec![
            avec("Shared/contact@exemple.fr/INBOX", ""),
            avec("Shared/contact@exemple.fr/Trash", ""),
            avec("Shared/contact@exemple.fr/Corbeille", "Trash"),
        ];
        assert_eq!(
            corbeille_partagee(&annonce, "Shared/contact@exemple.fr/INBOX", &partagees),
            Some(Some("Shared/contact@exemple.fr/Corbeille".to_string()))
        );
    }

    #[test]
    fn sans_role_annonce_seuls_les_noms_exacts() {
        let mut non_selectionnable = local("Deleted Items", "");
        non_selectionnable.selectionnable = false;
        let dossiers = vec![
            local("INBOX", ""),
            local("INBOX/Trash", ""),
            local("Courrier indésirable", ""),
            local("Spambox", ""),
            local("Archives/spam 2025", ""),
            non_selectionnable,
        ];
        assert_eq!(dossiers_a_vider(&dossiers), vec!["INBOX/Trash", "Courrier indésirable"]);
    }

    #[test]
    fn dossiers_qui_ne_se_renomment_pas() {
        let avec = |chemin: &str, role: &str| DossierLocal { separateur: "/".into(), ..local(chemin, role) };
        let mut gmail = avec("[Gmail]", "");
        gmail.selectionnable = false;
        let mut racine = avec("Shared", "");
        racine.selectionnable = false;
        let dossiers = vec![
            avec("INBOX", ""),
            avec("Sent", "Sent"),
            avec("Junk", ""),
            avec("Clients", ""),
            avec("Clients/Acme", ""),
            avec("Archives", ""),
            avec("Archives/Trash", "Trash"),
            gmail,
            avec("[Gmail]/Important", ""),
            racine,
            avec("Shared/contact@exemple.fr/Commandes", ""),
        ];
        let partagees = vec!["contact@exemple.fr".to_string()];
        let motif = |chemin: &str| motif_non_renommable(chemin, &dossiers, &partagees);
        assert_eq!(motif("Clients"), None);
        assert_eq!(motif("Clients/Acme"), None);
        assert!(motif("INBOX").unwrap().contains("boîte de réception"));
        assert!(motif("Sent").unwrap().contains("système"));
        // Sans rôle, « Junk » reste celui où Mailcow fait apprendre son filtre.
        assert!(motif("Junk").unwrap().contains("système"));
        assert!(motif("Archives").unwrap().contains("contient"));
        assert!(motif("[Gmail]/Important").unwrap().contains("Gmail"));
        assert!(motif("Shared/contact@exemple.fr/Commandes").unwrap().contains("partagé"));
        assert!(motif("Shared").unwrap().contains("structure"));
        assert!(motif("Inconnu").unwrap().contains("inconnu"));
    }

    #[test]
    fn differes_echus_sans_ceux_deja_reserves() {
        use crate::simule::{echange, session, DOVECOT};
        let fetch = |seq: u32, uid: u32, modseq: u64, drapeaux: &str, t: i64, poste: &str| {
            let mut e = format!("X-MMail-Envoi-Differe: {t}\r\nMessage-ID: <m{uid}@x>\r\n");
            if !poste.is_empty() {
                e.push_str(&format!("X-MMail-Poste-Differe: {poste}\r\n"));
            }
            e.push_str("\r\n");
            format!(
                "* {seq} FETCH (UID {uid} FLAGS ({drapeaux}) INTERNALDATE \"05-Oct-2026 10:00:00 +0200\" \
                 RFC822.SIZE 9 MODSEQ ({modseq}) BODY[HEADER.FIELDS ({CHAMPS_DIFFERE})] {{{}}}\r\n{e})\r\n",
                e.len()
            )
        };
        let reponses = [
            fetch(1, 11, 300, "", 1_000, ""),
            fetch(2, 12, 301, "\\Deleted", 1_000, ""),
            fetch(3, 13, 302, "", 9_000, ""),
            fetch(4, 14, 303, "\\Draft", 1_000, ""),
            fetch(5, 15, 304, "", 4_500, "autre"),
            fetch(6, 16, 305, "", 4_500, "moi"),
        ]
        .concat();
        let (mut client, journal) = session(
            DOVECOT,
            vec![echange("UID FETCH 1:* (UID FLAGS INTERNALDATE RFC822.SIZE MODSEQ", &reponses, "OK")],
        );
        let entetes = client.champs("1:*", CHAMPS_DIFFERE).unwrap();
        assert!(journal.lock().unwrap()[0].contains("X-MMAIL-POSTE-DIFFERE"));
        // 12 est retiré, 14 réservé par un autre MMail, 13 pas échu. Avec
        // CONDSTORE, la réservation départage les postes : 15 part d'ici aussi.
        assert_eq!(differes_echus(&entetes, 5_000, true, "moi"), vec![(11, 300), (15, 304), (16, 305)]);
        // Sans CONDSTORE, 15 est laissé à son poste…
        assert_eq!(differes_echus(&entetes, 5_000, false, "moi"), vec![(11, 300), (16, 305)]);
        // … tant qu'il a le temps de l'envoyer.
        assert_eq!(
            differes_echus(&entetes, 4_500 + RELAIS_AUTRE_POSTE, false, "moi"),
            vec![(11, 300), (15, 304), (16, 305)]
        );

        // 14 est réservé : interrompu s'il l'est encore 10 min plus tard.
        let mut vus = HashMap::new();
        assert!(differes_interrompus(&entetes, &mut vus, 5_000).is_empty());
        assert!(differes_interrompus(&entetes, &mut vus, 5_000 + RESERVATION_MAX - 1).is_empty());
        assert_eq!(
            differes_interrompus(&entetes, &mut vus, 5_000 + RESERVATION_MAX),
            vec![(14, "<m14@x>".to_string())]
        );
        // Une réservation levée sort du suivi.
        let sans: Vec<_> = entetes.iter().filter(|e| e.uid != 14).cloned().collect();
        assert!(differes_interrompus(&sans, &mut vus, 9_000).is_empty());
        assert!(vus.is_empty());
    }

    #[test]
    fn annulation_retrouve_par_uid_puis_par_message_id() {
        use crate::simule::{echange, session, DOVECOT};
        // 4, 5 et 6 mis à la corbeille ; le serveur a donné 21 et 22 aux deux
        // premiers, et rien dit du troisième, sans Message-ID.
        let cible = Cible { compte: 1, chemin: "Trash".into(), identifiants: None };
        let rapport = Rapport { deplaces: 3, correspondances: Some((9, vec![(4, 21), (5, 22)])), ..Default::default() };
        let a = Annulation::apres(
            1,
            "INBOX",
            &cible,
            &[4, 5, 6],
            vec!["a@x".into(), "b@x".into(), String::new()],
            &rapport,
        );
        assert_eq!(a.reperes, vec![(21, "a@x".to_string()), (22, "b@x".to_string()), (0, String::new())]);
        assert_eq!((a.compte, a.chemin.as_str(), a.origine_compte, a.origine.as_str()), (1, "Trash", 1, "INBOX"));
        // 22 a quitté la corbeille, mais une copie de b@x y est, sous 30 — et
        // une plus ancienne sous 3 : la plus récente revient.
        let (mut client, journal) = session(
            DOVECOT,
            vec![
                echange(
                    "SELECT \"Trash\"",
                    "* 3 EXISTS\r\n* OK [UIDVALIDITY 9] v\r\n* OK [UIDNEXT 31] n\r\n",
                    "OK fait",
                ),
                echange("UID SEARCH UID 21:22", "* SEARCH 21\r\n", "OK"),
                echange("UID SEARCH HEADER Message-ID \"b@x\"", "* SEARCH 3 30\r\n", "OK"),
            ],
        );
        assert_eq!(retrouver(&mut client, &a).unwrap(), (vec![21, 30], 1));
        assert_eq!(journal.lock().unwrap().len(), 3);
        // Dossier renuméroté depuis : ses UID ne valent plus, tout se cherche.
        let (mut client, journal) = session(
            DOVECOT,
            vec![
                echange("SELECT \"Trash\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 10] v\r\n", "OK fait"),
                echange("UID SEARCH HEADER Message-ID \"a@x\"", "* SEARCH 2\r\n", "OK"),
                echange("UID SEARCH HEADER Message-ID \"b@x\"", "* SEARCH\r\n", "OK"),
            ],
        );
        assert_eq!(retrouver(&mut client, &a).unwrap(), (vec![2], 2));
        assert_eq!(journal.lock().unwrap().len(), 3);
    }

    #[test]
    fn annulation_ne_cherche_pas_un_message_id_piege() {
        use crate::simule::{echange, session, DOVECOT};
        // Un Message-ID porteur d'un retour à la ligne, lu dans un message
        // reçu, ne part pas au serveur : son message compte parmi les
        // introuvables, les autres reviennent.
        let cible = Cible { compte: 1, chemin: "Trash".into(), identifiants: None };
        let rapport = Rapport { deplaces: 2, ..Default::default() };
        let ids = vec!["a@x".to_string(), "b@x>\r\nm9 DELETE INBOX".to_string()];
        let a = Annulation::apres(1, "INBOX", &cible, &[4, 5], ids, &rapport);
        let (mut client, journal) = session(
            DOVECOT,
            vec![
                echange("SELECT \"Trash\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 10] v\r\n", "OK fait"),
                echange("UID SEARCH HEADER Message-ID \"a@x\"", "* SEARCH 2\r\n", "OK"),
            ],
        );
        assert_eq!(retrouver(&mut client, &a).unwrap(), (vec![2], 1));
        assert_eq!(journal.lock().unwrap().len(), 2);
    }

    #[test]
    fn brouillon_purge_dans_son_seul_compte() {
        let r: Redaction =
            serde_json::from_str(r#"{"brouillonUid":7,"brouillonChemin":"Drafts","brouillonCompte":1}"#).unwrap();
        assert_eq!(r.brouillon_compte, 1);
        assert!(brouillon_du_compte(&r, 1));
        assert!(!brouillon_du_compte(&r, 2), "« De » changé : rien n'est purgé dans l'autre compte");
        let ancien: Redaction = serde_json::from_str(r#"{"brouillonUid":7}"#).unwrap();
        assert!(brouillon_du_compte(&ancien, 2), "compte inconnu : celui de l'envoi");
        assert!(!brouillon_du_compte(&Redaction::default(), 1));
    }

    #[test]
    fn poste_d_origine_d_un_envoi_differe() {
        let a = poste_differe("/home/a/profil/index.sqlite");
        assert_eq!(a.len(), 16);
        assert_eq!(a, poste_differe("/home/a/profil/index.sqlite"));
        assert_ne!(a, poste_differe("D:\\MMail\\gmartin\\index.sqlite"), "deux profils d'un même poste diffèrent");
        assert_eq!(
            champ_differe(b"X-MMail-Poste-Differe: abc\r\nMessage-ID: <x@y>\r\n", "message-id").as_deref(),
            Some("<x@y>")
        );
    }

    fn ligne(uid: u32, h: i64, lu: bool) -> MessageLocal {
        MessageLocal { uid, horodatage: h, lu, sujet: format!("m{uid}"), ..Default::default() }
    }

    fn empreintes(liste: &[MessageLocal]) -> Vec<(u32, i64, u64)> {
        liste.iter().map(|m| (m.uid, m.horodatage, empreinte(m))).collect()
    }

    #[test]
    fn changements_de_la_liste() {
        let avant = vec![ligne(4, 40, false), ligne(3, 30, false), ligne(2, 20, true), ligne(1, 10, false)];
        let e_avant = empreintes(&avant);
        // Rien n'a changé : trois listes vides.
        assert_eq!(changements(&e_avant, &avant, &e_avant).unwrap(), r#"{"retires":[],"ajoutes":[],"modifies":[]}"#);
        // 5 arrive, 2 part, 3 est lu, 1 change de date (déplacé puis revenu).
        let apres = vec![ligne(5, 50, false), ligne(4, 40, false), ligne(3, 30, true), ligne(1, 15, false)];
        let json = changements(&e_avant, &apres, &empreintes(&apres)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let uids =
            |cle: &str| v[cle].as_array().unwrap().iter().map(|m| m["uid"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(uids("retires"), vec![2, 1]);
        assert_eq!(uids("ajoutes"), vec![5, 1]);
        assert_eq!(uids("modifies"), vec![3]);
        // La date voyage avec chaque ligne : l'interface s'en sert pour placer.
        assert_eq!(v["retires"][1]["h"], 10);
        assert_eq!(v["ajoutes"][1]["h"], 15);
    }

    /// Le défaut de la 0.6.6 : 3 est marqué « lu » à l'affichage, par sa seule
    /// ligne ; marqué « non lu » ensuite, l'index redit ce que disait la liste
    /// envoyée, et la ligne restait « lu ». Oubliée, elle est renvoyée.
    #[test]
    fn ligne_marquee_a_l_affichage_renvoyee() {
        let avant = vec![ligne(4, 40, false), ligne(3, 30, false)];
        let mut liste = ListeEnvoyee { dossier: 1, empreintes: empreintes(&avant), fin: None, version: 7 };
        assert_eq!(
            changements(&liste.empreintes, &avant, &empreintes(&avant)).unwrap(),
            r#"{"retires":[],"ajoutes":[],"modifies":[]}"#
        );
        liste.oublier(&[3]);
        assert_eq!(liste.version, -1);
        let json = changements(&liste.empreintes, &avant, &empreintes(&avant)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let modifies: Vec<u64> = v["modifies"].as_array().unwrap().iter().map(|m| m["uid"].as_u64().unwrap()).collect();
        assert_eq!(modifies, vec![3]);
        assert_eq!(v["modifies"][0]["lu"], false);
        assert!(v["ajoutes"].as_array().unwrap().is_empty());
    }

    #[test]
    fn marquage_de_l_utilisateur_apres_l_affichage() {
        let mut marquages = HashMap::new();
        // Jamais marqué : l'affichage marque « lu ».
        assert!(!marque_depuis(&marquages, 1, 3, 5));
        // Marqué pendant l'affichage n° 5 (demande 5, puis Ctrl+U) : celui-ci
        // ne marque plus.
        marquages.insert((1, 3), 5);
        assert!(marque_depuis(&marquages, 1, 3, 5));
        // Rouvert ensuite (affichage 6) : il se marque de nouveau « lu ».
        assert!(!marque_depuis(&marquages, 1, 3, 6));
        // Un autre message, ou le même UID dans un autre dossier : sans effet.
        assert!(!marque_depuis(&marquages, 1, 4, 5));
        assert!(!marque_depuis(&marquages, 2, 3, 5));
    }

    #[test]
    fn trop_de_changements_fait_tout_relire() {
        let avant: Vec<MessageLocal> = (1..=10).map(|u| ligne(u, u as i64, false)).collect();
        let apres: Vec<MessageLocal> = (1..=CHANGEMENTS_MAX as u32 + 20).map(|u| ligne(u, u as i64, true)).collect();
        assert!(changements(&empreintes(&avant), &apres, &empreintes(&apres)).is_none());
    }

    #[test]
    fn signaux_d_idle() {
        for ligne in [
            "* 12 EXISTS",
            "* 3 EXPUNGE",
            "* VANISHED 7:9",
            "* 2 FETCH (UID 8 FLAGS (\\Seen) MODSEQ (4))",
            "* 5 exists",
        ] {
            assert!(signale_un_changement(ligne), "{ligne}");
        }
        for ligne in ["* OK Still here", "* 1 RECENT", "+ idling", "m0004 OK Idle completed"] {
            assert!(!signale_un_changement(ligne), "{ligne}");
        }
    }

    #[test]
    fn file_vide() {
        assert!(regrouper(Vec::new()).0.is_empty());
    }

    #[test]
    fn uids_lus_depuis_l_interface() {
        assert_eq!(lire_uids(&QString::from("3, 5,x,0,7")), vec![3, 5, 7]);
        assert!(lire_uids(&QString::from("")).is_empty());
    }

    #[test]
    fn atelier_a_cote_de_l_index() {
        assert_eq!(atelier("/profil/index.sqlite"), PathBuf::from("/profil/operations"));
    }

    #[test]
    fn echappement_json() {
        assert_eq!(texte_json("simple"), "\"simple\"");
        assert_eq!(texte_json(r#"gui"llemet"#), r#""gui\"llemet""#);
        assert_eq!(texte_json("deux\nlignes"), r#""deux\nlignes""#);
        assert_eq!(texte_json("tab\t"), r#""tab\t""#);
        // Un caractère de contrôle casserait l'analyse côté QML : il doit sortir
        // sous sa forme échappée, et non tel quel.
        assert_eq!(texte_json("a\u{1}b"), "\"a\\u0001b\"");
        // Les accents restent tels quels : le JSON est de l'UTF-8.
        assert_eq!(texte_json("été"), "\"été\"");
    }

    #[test]
    fn non_lus_cumules_sans_corbeille_ni_indesirables() {
        let d = |chemin: &str, role: &str, non_lus, selectionnable| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('/').next().unwrap_or("").into(),
            separateur: "/".into(),
            role: role.into(),
            non_lus,
            selectionnable,
            ..Default::default()
        };
        let dossiers = [
            d("INBOX", "", 3, true),
            d("INBOX/clients", "", 2, true),
            d("INBOX/clients/2026", "", 1, true),
            d("Trash", "Trash", 5, true),
            d("Junk", "Junk", 4, true),
            d("Projets", "", 0, false),
            d("Projets/a", "", 6, true),
        ];
        assert_eq!(non_lus_cumules(dossiers.iter()), 12);
        let sous = |i: usize| non_lus_cumules(dossiers.iter().filter(|e| est_sous(&dossiers[i], e)));
        assert_eq!(sous(0), 3);
        assert_eq!(sous(1), 1);
        assert_eq!(sous(5), 6);
    }

    #[test]
    fn dossier_serialise() {
        let json = json_dossier(
            "dossier",
            &DossierLocal {
                id: 4,
                compte_id: 2,
                chemin: "Essais/Factures".into(),
                nom: "Factures".into(),
                separateur: "/".into(),
                profondeur: 1,
                selectionnable: true,
                messages: 5,
                non_lus: 2,
                favori: Some(1),
                ..Default::default()
            },
            "a@b.fr",
            1,
            true,
            7,
            &[],
        );
        assert!(json.starts_with('{') && json.ends_with('}'));
        assert!(json.contains(r#""enfants":true"#));
        assert!(json.contains(r#""nom":"Factures""#));
        assert!(json.contains(r#""nonLus":2"#));
        assert!(json.contains(r#""nonLusSous":7"#));
        assert!(json.contains(r#""compte":2"#));
        assert!(json.contains(r#""favori":true"#));
    }

    #[test]
    fn pieces_serialisees() {
        let json = json_pieces(&[crate::index::PieceJointe {
            indice: 1,
            nom: "outil \"x\".exe".into(),
            type_mime: "application/octet-stream".into(),
            taille: 42,
            risquee: true,
        }]);
        assert!(json.contains(r#""indice":1"#));
        assert!(json.contains(r#""risquee":true"#));
        assert!(json.contains(r#"outil \"x\".exe"#));
    }

    #[test]
    fn dossier_des_pieces_a_cote_de_l_index() {
        assert_eq!(dossier_pieces("/profil/index.sqlite"), PathBuf::from("/profil/pieces-jointes"));
    }

    #[test]
    fn messages_serialises() {
        let json = json_messages(&[MessageLocal {
            uid: 3,
            expediteur: "Service \"compta\"".into(),
            destinataires: "Dupont, Jean; Marie".into(),
            sujet: "Réunion d'équipe".into(),
            lu: true,
            ..Default::default()
        }]);
        assert!(json.contains(r#""uid":3"#));
        assert!(json.contains(r#""destinataires":"Dupont, Jean; Marie""#));
        assert!(json.contains(r#""lu":true"#));
        assert!(json.contains(r#""pieces":false"#));
        assert!(json.contains("Réunion"));
        assert!(json.contains(r#"Service \"compta\""#));
    }

    #[test]
    fn prechargement_regroupe_et_non_compte() {
        let pre = |c: &str| Commande::Precharger { chemin: c.into() };
        // Deux préchargements du même dossier n'en font qu'un ; deux dossiers
        // différents restent.
        let (file, abandonnees) = regrouper(vec![pre("INBOX"), corps(1), pre("INBOX"), pre("Sent")]);
        assert_eq!(noms(&file), vec!["corps 1", "precharger INBOX", "precharger Sent"]);
        assert_eq!(abandonnees, 0);
        assert!(!pre("INBOX").comptee());
    }

    #[test]
    fn sous_dossiers_replies() {
        let d = |chemin: &str, replie: bool| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('/').next().unwrap_or(chemin).into(),
            separateur: "/".into(),
            replie,
            ..Default::default()
        };
        let liste = [
            d("INBOX", false),
            d("Clients", true),
            d("Clients/A", false),
            d("Clients/A/x", false),
            d("ClientsB", false),
            d("Archives", false),
            d("Archives/2025", false),
        ];
        let vus: Vec<(&str, bool)> = arbre_visible(&liste).into_iter().map(|(d, e)| (d.chemin.as_str(), e)).collect();
        assert_eq!(
            vus,
            vec![
                ("INBOX", false),
                ("Clients", true),
                ("ClientsB", false),
                ("Archives", true),
                ("Archives/2025", false)
            ]
        );
    }

    #[test]
    fn masquer_un_dossier_masque_sa_descendance() {
        let d = |chemin: &str, masque: bool| DossierLocal {
            chemin: chemin.into(),
            separateur: "/".into(),
            masque,
            ..Default::default()
        };
        let liste = vec![
            d("INBOX", false),
            d("Archives", true),
            d("Archives/2025", false),
            d("Archives/2025/Mars", false),
            d("ArchivesB", false),
        ];
        let restants: Vec<String> = sans_masques(liste).into_iter().map(|d| d.chemin).collect();
        assert_eq!(restants, vec!["INBOX", "ArchivesB"]);
    }

    #[test]
    fn sous_dossiers_accentues_a_leur_place() {
        let d = |nom: &str| DossierLocal {
            chemin: if nom == "INBOX" { nom.into() } else { format!("INBOX/{nom}") },
            nom: nom.into(),
            separateur: "/".into(),
            ..Default::default()
        };
        // L'ordre de l'index, binaire sur les noms de l'IMAP : « Véolia » y
        // est « V&AOk-olia ».
        let liste = [
            d("INBOX"),
            d("Zep"),
            d("Écoles"),
            d("Véolia agriculture"),
            d("Vulco"),
            d("Veolia "),
            d("eaux"),
            d("Œuvres"),
            d("Orange"),
            d("Odéon"),
        ];
        let ordre: Vec<&str> = arbre_visible(&liste).into_iter().map(|(d, _)| d.nom.as_str()).collect();
        assert_eq!(
            ordre,
            vec![
                "INBOX", "eaux", "Écoles", "Odéon", "Œuvres", "Orange", "Veolia ", "Véolia agriculture", "Vulco", "Zep"
            ]
        );
    }

    #[test]
    fn sous_dossiers_sous_leur_parent() {
        // L'ordre de l'index : boîte de réception, rôles, puis l'alphabet
        // binaire — qui plaçait les sous-dossiers de la boîte de réception
        // après « Eléments infectés ».
        let d = |chemin: &str, replie: bool| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('/').next().unwrap_or(chemin).into(),
            separateur: "/".into(),
            replie,
            ..Default::default()
        };
        let liste = [
            d("INBOX", false),
            d("Sent", false),
            d("Eléments infectés", false),
            d("INBOX/Banque", false),
            d("INBOX/FRP2I", false),
            d("INBOX/clients", false),
            d("INBOX/fournisseurs", false),
            d("INBOX/fournisseurs/3CX", false),
            d("INBOX/fournisseurs/Althus", false),
            d("Spambox", false),
        ];
        let ordre = |l: &[DossierLocal]| -> Vec<String> {
            arbre_visible(l).into_iter().map(|(d, _)| d.chemin.clone()).collect()
        };
        assert_eq!(
            ordre(&liste),
            vec![
                "INBOX",
                "INBOX/Banque",
                "INBOX/clients",
                "INBOX/fournisseurs",
                "INBOX/fournisseurs/3CX",
                "INBOX/fournisseurs/Althus",
                "INBOX/FRP2I",
                "Sent",
                "Eléments infectés",
                "Spambox"
            ]
        );
        // Replier « fournisseurs » cache ses sous-dossiers, rien d'autre.
        let mut repliee = liste.clone();
        repliee[6].replie = true;
        assert_eq!(
            ordre(&repliee),
            vec![
                "INBOX", "INBOX/Banque", "INBOX/clients", "INBOX/fournisseurs", "INBOX/FRP2I", "Sent",
                "Eléments infectés", "Spambox"
            ]
        );
        // Replier la boîte de réception cache tout ce qu'elle contient.
        let mut inbox = liste.clone();
        inbox[0].replie = true;
        assert_eq!(ordre(&inbox), vec!["INBOX", "Sent", "Eléments infectés", "Spambox"]);
    }

    #[test]
    fn dossiers_de_role_par_le_nom_sans_special_use() {
        // Arborescence d'une boîte d'essai chez OVH, relevée le
        // 08/10 : aucun attribut de rôle, des doublons laissés par d'autres
        // clients sous « INBOX.INBOX ».
        let d = |chemin: &str| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('.').next().unwrap_or(chemin).into(),
            profondeur: chemin.matches('.').count() as u32,
            selectionnable: true,
            ..Default::default()
        };
        let ovh = [
            d("INBOX"),
            d("INBOX.Éléments supprimés"),
            d("INBOX.Éléments envoyés"),
            d("INBOX.INBOX.Junk"),
            d("INBOX.INBOX.Trash"),
            d("INBOX.INBOX.Drafts"),
            d("INBOX.INBOX.Sent"),
            d("INBOX.Courrier indésirable"),
            d("INBOX.Brouillons"),
            d("INBOX.Trash"),
            d("INBOX.Spambox"),
            d("INBOX.Sent"),
        ];
        assert_eq!(dossier_de_role(&ovh, "Drafts").as_deref(), Some("INBOX.Brouillons"));
        assert_eq!(dossier_de_role(&ovh, "Sent").as_deref(), Some("INBOX.Sent"));
        assert_eq!(dossier_de_role(&ovh, "Trash").as_deref(), Some("INBOX.Trash"));
        assert_eq!(dossier_de_role(&ovh, "Archive"), None);
        // Seuls les noms traduits : ils suffisent.
        let traduits = [d("INBOX"), d("INBOX.Éléments envoyés"), d("INBOX.Corbeille")];
        assert_eq!(dossier_de_role(&traduits, "Sent").as_deref(), Some("INBOX.Éléments envoyés"));
        assert_eq!(dossier_de_role(&traduits, "Trash").as_deref(), Some("INBOX.Corbeille"));
        assert_eq!(dossier_de_role(&traduits, "Drafts"), None);

        // L'attribut prime sur le nom ; un dossier qui porte un autre rôle ou
        // ne s'ouvre pas n'est jamais retenu pour son nom.
        let mut noeud = d("Drafts");
        noeud.selectionnable = false;
        let mut archive = d("Sent");
        archive.role = "Archive".into();
        let mut envoyes = d("Envois");
        envoyes.role = "Sent".into();
        let mailcow = [d("INBOX"), noeud, archive, envoyes];
        assert_eq!(dossier_de_role(&mailcow, "Sent").as_deref(), Some("Envois"));
        assert_eq!(dossier_de_role(&mailcow, "Drafts"), None);

        // Et la purge reste aux seuls rôles annoncés, ou aux noms exacts
        // quand aucun ne l'est : la reconnaissance par le nom n'y change rien.
        assert_eq!(
            dossiers_a_vider(&ovh),
            vec![
                "INBOX.Éléments supprimés",
                "INBOX.INBOX.Junk",
                "INBOX.INBOX.Trash",
                "INBOX.Courrier indésirable",
                "INBOX.Trash"
            ]
        );
    }

    #[test]
    fn image_glissee_copiee_puis_integree_a_l_envoi() {
        let racine = std::env::temp_dir().join(format!("mmail-essai-images-{}", serie_signature()));
        std::fs::create_dir_all(&racine).unwrap();
        let profil = racine.join("index.sqlite").to_string_lossy().into_owned();
        let source = racine.join("capture d'écran.png");
        std::fs::write(&source, b"\x89PNG\r\n\x1a\nessai").unwrap();
        let texte = racine.join("note.txt");
        std::fs::write(&texte, b"pas une image").unwrap();

        let url = importer_image(&profil, &crate::rendu::url_fichier(&source)).expect("image copiée");
        let copie = crate::rendu::chemin_de_url(&url).unwrap();
        assert!(copie.starts_with(dossier_images_collees(&profil)), "{copie:?}");
        // L'envoi l'intègre : elle est dans un dossier autorisé.
        let (type_mime, octets) = image_autorisee(&profil, &url).expect("image autorisée");
        assert_eq!((type_mime.as_str(), octets.len()), ("image/png", 13));
        // L'original, hors du profil, ne partirait pas.
        assert!(image_autorisee(&profil, &crate::rendu::url_fichier(&source)).is_none());
        assert!(importer_image(&profil, &crate::rendu::url_fichier(&texte)).is_none());
        assert!(importer_image(&profil, "https://exemple.fr/image.png").is_none());
        let _ = std::fs::remove_dir_all(&racine);
    }

    #[test]
    fn drapeaux_poses_sur_l_origine() {
        assert_eq!(drapeaux_d_origine("repondre"), ["\\Answered"]);
        assert_eq!(drapeaux_d_origine("repondre_tous"), ["\\Answered", "$ReplyAll"]);
        assert_eq!(drapeaux_d_origine("transferer"), ["$Forwarded"]);
    }

    #[test]
    fn chemin_d_un_resultat_de_recherche() {
        assert_eq!(segments_du_chemin("INBOX/fournisseurs/3CX", "/"), vec!["INBOX", "fournisseurs", "3CX"]);
        assert_eq!(segments_du_chemin("INBOX.&AMk-l&AOk-ments envoy&AOk-s", "."), vec!["INBOX", "Éléments envoyés"]);
        assert_eq!(segments_du_chemin("Archives", ""), vec!["Archives"]);
        let t = crate::magasin::Trouve {
            message: MessageLocal { uid: 7, sujet: "Devis".into(), ..Default::default() },
            compte: 2,
            chemin: "INBOX/Clients".into(),
            nom_dossier: "Clients".into(),
            separateur: "/".into(),
            role: String::new(),
        };
        let json = json_trouves(std::slice::from_ref(&t), &HashMap::new());
        assert!(
            json.contains(r#""proprietaire":"","rolePartage":"","segments":["INBOX","Clients"],"role":""}]"#),
            "{json}"
        );
        // Dans une boîte partagée (0.6.25) : son adresse, et le rôle lu au nom.
        let partagee =
            crate::magasin::Trouve { chemin: "Shared/admin@x.fr/INBOX".into(), nom_dossier: "INBOX".into(), ..t };
        let json = json_trouves(&[partagee], &HashMap::from([(2, vec!["admin@x.fr".to_string()])]));
        assert!(
            json.contains(
                r#""proprietaire":"admin@x.fr","rolePartage":"Inbox","segments":["Shared","admin@x.fr","INBOX"]"#
            ),
            "{json}"
        );
    }

    #[test]
    fn dossier_d_une_boite_partagee() {
        // Capture du 27/10/2026 : trois favoris « INBOX — » suivis de l'adresse du compte.
        let partagees = vec!["administratif@exemple.fr".to_string()];
        let d = |chemin: &str| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('/').next().unwrap_or(chemin).into(),
            separateur: "/".into(),
            selectionnable: true,
            ..Default::default()
        };
        let json =
            json_dossier("favori", &d("Shared/administratif@exemple.fr/INBOX"), "s@t.fr", 0, false, 0, &partagees);
        assert!(json.contains(r#""proprietaire":"administratif@exemple.fr","rolePartage":"Inbox""#), "{json}");
        let json =
            json_dossier("dossier", &d("Shared/administratif@exemple.fr/Sent"), "s@t.fr", 2, false, 0, &partagees);
        assert!(json.contains(r#""rolePartage":"Sent""#), "{json}");
        // Plus bas que le premier niveau, ou hors des boîtes partagées : aucun rôle.
        let json = json_dossier(
            "dossier",
            &d("Shared/administratif@exemple.fr/INBOX/Trash"),
            "s@t.fr",
            3,
            false,
            0,
            &partagees,
        );
        assert!(json.contains(r#""proprietaire":"administratif@exemple.fr","rolePartage":"""#), "{json}");
        let json = json_dossier("dossier", &d("Trash"), "s@t.fr", 0, false, 0, &partagees);
        assert!(json.contains(r#""proprietaire":"","rolePartage":"""#), "{json}");
    }

    #[test]
    fn dossier_des_indesirables() {
        let d = |chemin: &str, role: &str| DossierLocal {
            chemin: chemin.into(),
            nom: chemin.rsplit('/').next().unwrap_or(chemin).into(),
            role: role.into(),
            selectionnable: true,
            ..Default::default()
        };
        // L'attribut prime ; puis « Junk », sur lequel Mailcow apprend ; puis un nom usuel.
        assert_eq!(dossier_indesirables(&[d("Spambox", ""), d("Junk", "Junk")]).as_deref(), Some("Junk"));
        assert_eq!(dossier_indesirables(&[d("Spambox", ""), d("Junk", "")]).as_deref(), Some("Junk"));
        assert_eq!(
            dossier_indesirables(&[d("INBOX", ""), d("Courrier indésirable", "")]).as_deref(),
            Some("Courrier indésirable")
        );
        assert_eq!(dossier_indesirables(&[d("INBOX", ""), d("Trash", "Trash")]), None);
    }

    /// « Cette boîte » (0.6.45) : la boîte personnelle sans les boîtes
    /// partagées que le compte voit, ou une boîte partagée seule.
    #[test]
    fn dossiers_d_une_boite() {
        let magasin = Magasin::en_memoire().unwrap();
        let d = |chemin: &str| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: Vec::new(),
        };
        let a = magasin.compte("a@exemple.fr", "h", 993, "a@exemple.fr").unwrap();
        magasin
            .poser_dossiers(
                a,
                &[
                    d("INBOX"),
                    d("INBOX/Clients"),
                    d("Sent"),
                    d("Shared"),
                    d("Shared/contact@exemple.fr"),
                    d("Shared/contact@exemple.fr/INBOX"),
                    d("Shared/contact@exemple.fr/INBOX/Livraisons"),
                    d("Shared/commande@exemple.fr/INBOX"),
                ],
            )
            .unwrap();
        magasin.poser_partagees(a, &["commande@exemple.fr".into(), "contact@exemple.fr".into()]).unwrap();
        let chemins = |chemin: &str| {
            let mut c: Vec<String> = dossiers_de_la_boite(&magasin, a, chemin).into_iter().map(|d| d.chemin).collect();
            c.sort();
            c
        };
        assert_eq!(chemins("INBOX/Clients"), vec!["INBOX", "INBOX/Clients", "Sent", "Shared"]);
        assert_eq!(
            chemins("Shared/contact@exemple.fr/INBOX"),
            vec![
                "Shared/contact@exemple.fr",
                "Shared/contact@exemple.fr/INBOX",
                "Shared/contact@exemple.fr/INBOX/Livraisons"
            ]
        );
        assert_eq!(chemins("Shared/commande@exemple.fr/INBOX"), vec!["Shared/commande@exemple.fr/INBOX"]);
        // Dossier inconnu : la boîte personnelle.
        assert_eq!(chemins(""), vec!["INBOX", "INBOX/Clients", "Sent", "Shared"]);
    }

    /// Dossiers dont les messages s'affichent tels qu'ils se reprendront
    /// (0.6.43) : ceux dont `roleCourant` fait des dossiers de reprise.
    #[test]
    fn dossiers_de_reprise() {
        let magasin = Magasin::en_memoire().unwrap();
        let d = |chemin: &str, attributs: &[&str]| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: attributs.iter().map(|a| a.to_string()).collect(),
        };
        let reprise = |compte: i64, chemin: &str| {
            let id = magasin.dossier_id(compte, chemin).unwrap();
            (dossier_de_reprise(&magasin, compte, chemin, id), role_du_dossier(&magasin, compte, chemin, id))
        };
        // Rôles annoncés (SPECIAL-USE).
        let a = magasin.compte("a@exemple.fr", "h", 993, "a@exemple.fr").unwrap();
        magasin
            .poser_dossiers(
                a,
                &[d("INBOX", &[]), d("Drafts", &["\\Drafts"]), d("Sent", &["\\Sent"]), d("Brouillons", &[])],
            )
            .unwrap();
        assert_eq!(reprise(a, "Drafts"), (true, "Drafts".to_string()));
        assert_eq!(reprise(a, "INBOX"), (false, String::new()));
        assert_eq!(reprise(a, "Sent"), (false, "Sent".to_string()));
        // Un dossier de l'utilisateur nommé comme des brouillons, quand le
        // serveur désigne les siens, n'en est pas un.
        assert_eq!(reprise(a, "Brouillons"), (false, String::new()));
        // Sans SPECIAL-USE : les noms usuels, et les envois différés.
        let b = magasin.compte("b@exemple.fr", "h", 993, "b@exemple.fr").unwrap();
        let differe = crate::protocole::encoder_utf7(DOSSIER_DIFFERE);
        magasin.poser_dossiers(b, &[d("INBOX", &[]), d("Brouillons", &[]), d(&differe, &[])]).unwrap();
        assert_eq!(reprise(b, "Brouillons"), (true, "Drafts".to_string()));
        assert_eq!(reprise(b, &differe), (true, "Differe".to_string()));
        assert_eq!(reprise(b, "INBOX"), (false, String::new()));
    }

    /// Éléments envoyés et brouillons, où la recherche regarde les
    /// destinataires : ceux dont `roleCourant` dit « Sent » ou « Drafts »,
    /// attribut SPECIAL-USE ou nom usuel — ni un dossier de l'utilisateur nommé
    /// comme eux quand le serveur désigne les siens, ni les envois différés.
    #[test]
    fn dossiers_d_envoi_selon_leur_role() {
        let magasin = Magasin::en_memoire().unwrap();
        let d = |chemin: &str, attributs: &[&str]| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: attributs.iter().map(|a| a.to_string()).collect(),
        };
        let envois = |compte: i64| {
            let dossiers = magasin.dossiers(compte).unwrap();
            let mut chemins: Vec<String> = dossiers_d_envoi(&dossiers).iter().map(|x| x.chemin.clone()).collect();
            let mut selon_le_role: Vec<String> = dossiers
                .iter()
                .filter(|x| matches!(role_du_dossier(&magasin, compte, &x.chemin, x.id).as_str(), "Sent" | "Drafts"))
                .map(|x| x.chemin.clone())
                .collect();
            chemins.sort();
            selon_le_role.sort();
            assert_eq!(chemins, selon_le_role, "comme `roleCourant`");
            chemins
        };
        let a = magasin.compte("a@exemple.fr", "h", 993, "a@exemple.fr").unwrap();
        let dossiers_a = [
            d("INBOX", &[]),
            d("Drafts", &["\\Drafts"]),
            d("Sent", &["\\Sent"]),
            d("Trash", &["\\Trash"]),
            d("Brouillons", &[]),
            d("Clients", &[]),
        ];
        magasin.poser_dossiers(a, &dossiers_a).unwrap();
        assert_eq!(envois(a), ["Drafts", "Sent"]);
        // Sans SPECIAL-USE (OVH) : les noms usuels ; pas les envois différés.
        let b = magasin.compte("b@exemple.fr", "h", 993, "b@exemple.fr").unwrap();
        let differe = crate::protocole::encoder_utf7(DOSSIER_DIFFERE);
        let envoyes = crate::protocole::encoder_utf7("Éléments envoyés");
        let dossiers_b =
            [d("INBOX", &[]), d("Brouillons", &[]), d(&envoyes, &[]), d(&differe, &[]), d("Corbeille", &[])];
        magasin.poser_dossiers(b, &dossiers_b).unwrap();
        // Chemins en UTF-7 modifié : « &AMk-l&AOk-ments… » avant « Brouillons ».
        assert_eq!(envois(b), [envoyes, "Brouillons".to_string()]);
        // Ceux de tous les comptes, pour la recherche dans l'index.
        assert_eq!(envois_de_l_index(&magasin).len(), 4);
    }

    /// Un message d'un dossier de reprise s'affiche sans les liens que
    /// l'affichage pose de lui-même (capture du 10/11/2026, valeurs fictives).
    #[test]
    fn brouillon_affiche_sans_liens_ajoutes() {
        let atelier = std::env::temp_dir().join(format!("mmail-reprise-{}", std::process::id()));
        let html: &[u8] = b"From: a@exemple.fr\r\nSubject: x\r\nMIME-Version: 1.0\r\n\
            Content-Type: text/html; charset=utf-8\r\n\r\n<p>1 rue de l'Exemple 12345 VILLE</p>\r\n";
        let texte: &[u8] = b"From: a@exemple.fr\r\nSubject: x\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
            Voir https://www.exemple.fr/\r\n";
        let lu = |octets: &[u8], reprise: bool| {
            rendre_si_actuel(0, octets, false, false, 1, &atelier, false, reprise).unwrap()
        };
        // Message reçu : l'adresse postale mène à la carte.
        assert!(lu(html, false).texte.contains("openstreetmap"));
        // Brouillon : du texte, comme à la reprise.
        let brouillon = lu(html, true);
        assert!(brouillon.html && !brouillon.texte.contains("<a "), "{}", brouillon.texte);
        // Brouillon en texte brut : il reste du texte, son adresse web aussi.
        assert!(lu(texte, false).html);
        let brouillon = lu(texte, true);
        assert!(!brouillon.html && brouillon.texte.contains("https://www.exemple.fr/"), "{}", brouillon.texte);
        let _ = std::fs::remove_dir_all(&atelier);
    }

    #[test]
    fn adresse_de_fichier() {
        use crate::rendu::{chemin_de_url, url_fichier};
        assert_eq!(url_fichier(Path::new("/home/a b/é.png")), "file:///home/a%20b/%C3%A9.png");
        assert_eq!(url_fichier(Path::new("C:\\Users\\x#1\\i0.png")), "file:///C:/Users/x%231/i0.png");
        assert_eq!(chemin_de_url("file:///home/a%20b/%C3%A9.png"), Some(PathBuf::from("/home/a b/é.png")));
        assert_eq!(chemin_de_url("file:///C:/Users/x%231/i0.png"), Some(PathBuf::from("C:/Users/x#1/i0.png")));
        assert_eq!(chemin_de_url("file://serveur/partage/x.png"), None);
        assert_eq!(chemin_de_url("https://exemple.fr/x.png"), None);
    }

    /// Un fil de compte sur le faux serveur, ses issues remises à un canal :
    /// index en mémoire, une boîte de réception, profil jetable.
    fn fil_d_essai(client: Client, nom: &str) -> (Travail, Etabli, Receiver<Issue>) {
        let magasin = Magasin::en_memoire().unwrap();
        let compte = magasin.compte("essai@exemple.fr", "h", 993, "essai@exemple.fr").unwrap();
        let inbox = crate::protocole::Dossier { chemin: "INBOX".into(), separateur: "/".into(), attributs: vec![] };
        magasin.poser_dossiers(compte, &[inbox]).unwrap();
        let racine = std::env::temp_dir().join(format!("mmail-fil-{}-{nom}", std::process::id()));
        let (envoi, issues) = mpsc::channel();
        let travail = Travail {
            fil: Destinataire::Essai(envoi),
            compte,
            generation: 1,
            attente: Arc::new(AtomicUsize::new(0)),
            atelier: racine.join("atelier"),
            profil: racine.join("index.sqlite").to_string_lossy().into_owned(),
        };
        let etabli = Etabli {
            client,
            magasin,
            annexes: HashMap::new(),
            identites: HashMap::new(),
            ouvert: None,
            menage: None,
            dernier: None,
            differes_reserves: HashMap::new(),
            acces: None,
            graph: None,
            dossiers_graph: HashMap::new(),
            couleurs: None,
            couleurs_refusees: false,
        };
        (travail, etabli, issues)
    }

    /// Comme `lancer` : la connexion, et les seules commandes comptées.
    fn attente_initiale(travail: &Travail, commandes: &[Commande]) -> Arc<AtomicUsize> {
        travail.attente.store(1 + commandes.iter().filter(|c| c.comptee()).count(), Ordering::SeqCst);
        travail.attente.clone()
    }

    /// Le fil d'un compte (revue du 19/10, n° 9 et 13) : la boîte de réception
    /// relue à la connexion, une commande de l'interface traitée, et le canal
    /// fermé par l'interface qui termine la session — `attente`, qui fait
    /// tourner l'indicateur d'activité, revenu à zéro.
    #[test]
    fn fil_de_travail_jusqu_a_la_fermeture_du_canal() {
        use crate::simule::{echange, session};
        let (client, journal) = session(
            "UIDPLUS",
            vec![
                echange(
                    "SELECT \"INBOX\"",
                    "* 0 EXISTS\r\n* OK [UIDVALIDITY 7] v\r\n* OK [UIDNEXT 1] n\r\n",
                    "OK [READ-WRITE] fait",
                ),
                echange("LIST \"\" \"*\"", "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n", "OK fait"),
                echange(
                    "STATUS \"INBOX\" (MESSAGES UNSEEN)",
                    "* STATUS \"INBOX\" (MESSAGES 0 UNSEEN 0)\r\n",
                    "OK fait",
                ),
                echange("LOGOUT", "* BYE\r\n", "OK fait"),
            ],
        );
        let (travail, etabli, issues) = fil_d_essai(client, "fermeture");
        let commandes = vec![Commande::Arborescence];
        let attente = attente_initiale(&travail, &commandes);
        let (envoi, reception) = mpsc::channel();
        for commande in commandes {
            envoi.send(commande).unwrap();
        }
        let fil = thread::spawn(move || travail.travailler(etabli, reception));
        let mut recues = Vec::new();
        while recues.len() < 3 {
            recues.push(issues.recv_timeout(Duration::from_secs(10)).expect("issue du fil"));
        }
        // La connexion ; la boîte de réception surveillée relue la première
        // fois, d'où l'arborescence ; puis la commande de l'interface.
        assert!(matches!(recues.as_slice(), [Issue::Connecte, Issue::Arborescence, Issue::Arborescence]));
        drop(envoi);
        fil.join().expect("le fil finit sans panique");
        assert_eq!(attente.load(Ordering::SeqCst), 0);
        assert_eq!(
            journal.lock().unwrap().as_slice(),
            ["SELECT \"INBOX\"", "LIST \"\" \"*\"", "STATUS \"INBOX\" (MESSAGES UNSEEN)", "LOGOUT"]
        );
    }

    /// Session perdue en pleine commande : le fil s'arrête, les commandes qui
    /// attendaient rendent leur issue avant l'échec, et `attente` revient à
    /// zéro — une commande non comptée (préchargement) n'y laisse rien.
    #[test]
    fn fil_de_travail_coupe_en_pleine_commande() {
        use crate::simule::{coupure, session};
        let (client, journal) = session("UIDPLUS", vec![coupure("SELECT \"INBOX\"", "* 3 EXISTS\r\n")]);
        let (travail, etabli, issues) = fil_d_essai(client, "coupure");
        let commandes = vec![
            Commande::Arborescence,
            Commande::MarquerSuivi { chemin: "INBOX".into(), uids: vec![1], suivi: true },
            Commande::Precharger { chemin: "Archives".into() },
        ];
        let attente = attente_initiale(&travail, &commandes);
        assert_eq!(attente.load(Ordering::SeqCst), 3);
        let (envoi, reception) = mpsc::channel();
        for commande in commandes {
            envoi.send(commande).unwrap();
        }
        // Le fil rend la main de lui-même : la session est perdue.
        travail.travailler(etabli, reception);
        assert_eq!(attente.load(Ordering::SeqCst), 0);
        let recues: Vec<Issue> = issues.try_iter().collect();
        assert!(matches!(recues.first(), Some(Issue::Connecte)));
        assert!(matches!(recues.last(), Some(Issue::Echec { session_perdue: true, .. })));
        // Ni LOGOUT sur une connexion morte, ni commande après la coupure.
        assert_eq!(journal.lock().unwrap().as_slice(), ["SELECT \"INBOX\""]);
        drop(envoi);
    }

    /// #178 : un brouillon s'annonce enregistré dès son dépôt, avant le
    /// retrait de sa version précédente, que le serveur peut faire attendre
    /// longtemps — le 16/11, son index plein texte occupé, une minute, puis
    /// la session coupée ; « Envoyer » attendait avec lui. Une session coupée
    /// pendant ce retrait se dit : le fil se reconnecte au lieu de tenir pour
    /// vivante une connexion morte.
    #[test]
    fn brouillon_annonce_des_son_depot() {
        use crate::simule::{coupure, echange, session};
        let (client, journal) = session(
            "UIDPLUS",
            vec![
                echange("APPEND \"Drafts\" (\\Draft \\Seen)", "", "OK [APPENDUID 7 12] fait"),
                echange("SELECT \"Drafts\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 7] v\r\n", "OK [READ-WRITE] fait"),
                echange("UID STORE 11 +FLAGS.SILENT (\\Deleted)", "", "OK fait"),
                coupure("UID EXPUNGE 11", "* BYE index plein texte indisponible\r\n"),
            ],
        );
        let (travail, mut etabli, issues) = fil_d_essai(client, "brouillon");
        let dossier = |chemin: &str| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: vec![],
        };
        etabli.magasin.poser_dossiers(travail.compte, &[dossier("INBOX"), dossier("Drafts")]).unwrap();
        let redaction = Redaction {
            jeton: "r1".into(),
            de: "essai@exemple.fr".into(),
            a: "destinataire@exemple.fr".into(),
            objet: "Essai".into(),
            texte: "Bonjour".into(),
            brouillon_uid: 11,
            brouillon_chemin: "Drafts".into(),
            brouillon_compte: travail.compte,
            ..Default::default()
        };
        let issue = travail.traiter(Commande::Brouillon { redaction }, &mut etabli);
        match issues.try_recv() {
            Ok(Issue::BrouillonEnregistre { jeton, uid, chemin, .. }) => {
                assert_eq!((jeton.as_str(), uid, chemin.as_str()), ("r1", 12, "Drafts"));
            }
            _ => panic!("le brouillon s'annonce enregistré dès son dépôt"),
        }
        assert!(
            matches!(issue, Some(Issue::Echec { session_perdue: true, .. })),
            "la session coupée pendant le retrait de la version précédente se dit"
        );
        assert!(issues.try_recv().is_err(), "une seule annonce");
        let journal = journal.lock().unwrap();
        let attendues =
            ["APPEND \"Drafts\" (\\Draft \\Seen) {", "SELECT \"Drafts\"", "UID STORE 11 ", "UID EXPUNGE 11"];
        assert_eq!(journal.len(), attendues.len(), "rien après la coupure : {journal:?}");
        for (recue, attendue) in journal.iter().zip(attendues) {
            assert!(recue.starts_with(attendue), "« {recue} », attendue « {attendue}… »");
        }
    }

    // ---------------------------------------- recherche sur le serveur (0.6.16)

    /// Recherche de « devis », numéro 1, en cours.
    fn recherche(chemins: &[&str], partout: bool, patience_ms: u64, delai_ms: u64) -> Recherche {
        Recherche {
            compte: 1,
            texte: "devis".into(),
            champs: Champs::Texte,
            chemins: chemins.iter().map(|c| c.to_string()).collect(),
            partout,
            numero: 1,
            courante: Arc::new(AtomicU64::new(1)),
            patience: Duration::from_millis(patience_ms),
            delai: Duration::from_millis(delai_ms),
            graph: None,
        }
    }

    fn examen(chemin: &str) -> crate::simule::Echange {
        crate::simule::echange(
            &format!("EXAMINE \"{chemin}\""),
            "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] UIDs valid\r\n",
            "OK [READ-ONLY] fait",
        )
    }

    /// Issues d'une recherche contre des sessions simulées, ouvertes l'une
    /// après l'autre, et le nombre de sessions ouvertes.
    fn issues_de(r: &Recherche, sessions: Vec<Client>) -> (Vec<String>, usize) {
        issues_avec(r, None, &Magasin::en_memoire().unwrap(), sessions)
    }

    /// Comme `issues_de`, avec un index et, pour un compte Microsoft 365, un
    /// Graph (#179).
    fn issues_avec(
        r: &Recherche,
        graph: Option<&mut dyn RechercheGraph>,
        magasin: &Magasin,
        sessions: Vec<Client>,
    ) -> (Vec<String>, usize) {
        let mut sessions = std::collections::VecDeque::from(sessions);
        let mut ouvertes = 0;
        let mut issues = Vec::new();
        let mut ouvrir = || {
            ouvertes += 1;
            sessions.pop_front().ok_or_else(|| Erreur::Reseau("serveur injoignable".into()))
        };
        r.executer(&mut ouvrir, graph, magasin, &mut |issue| {
            issues.push(match issue {
                Issue::RecherchePartout { chemin, uids, restants, inacheve, .. } => {
                    format!("{chemin} {uids:?} reste {restants} : {}", inacheve.as_deref().unwrap_or("fini"))
                }
                Issue::Recherche { chemin, uids, inacheve, .. } => {
                    format!("{chemin} {uids:?} : {}", inacheve.as_deref().unwrap_or("fini"))
                }
                _ => "autre issue".into(),
            })
        });
        (issues, ouvertes)
    }

    /// Un dossier qui tarde passe après les autres, par une nouvelle session :
    /// celle qui attendait est au milieu d'une commande. Aucune issue ne
    /// touche au compte (ni `Echec`, ni `session_perdue`).
    #[test]
    fn dossier_lent_apres_les_autres() {
        use crate::simule::{echange, lente, session, DOVECOT};
        let (s1, j1) =
            session(DOVECOT, vec![examen("INBOX"), lente("UID SEARCH", &[(usize::MAX, "* SEARCH 2\r\n")], "OK")]);
        let (s2, j2) = session(
            DOVECOT,
            vec![
                examen("Archives"),
                echange("UID SEARCH", "* SEARCH\r\n", "OK"),
                examen("INBOX"),
                lente("UID SEARCH", &[(20, "* SEARCH 4\r\n")], "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, ouvertes) = issues_de(&recherche(&["INBOX", "Archives"], true, 30, 5_000), vec![s1, s2]);
        assert_eq!(issues, ["Archives [] reste 1 : fini", "INBOX [4] reste 0 : fini"]);
        assert_eq!(ouvertes, 2);
        assert_eq!(j1.lock().unwrap().len(), 2, "pas de LOGOUT au milieu d'une commande");
        assert_eq!(j2.lock().unwrap().last().unwrap(), "LOGOUT");
    }

    /// « Objet et expéditeur seulement » (0.6.38) : chaque dossier est
    /// interrogé sur l'objet et l'expéditeur, et non sur le texte.
    #[test]
    fn recherche_objet_et_expediteur_seulement() {
        use crate::simule::{echange, session, DOVECOT};
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 OR SUBJECT", "* SEARCH 4\r\n", "OK"),
                examen("Archives"),
                echange("UID SEARCH CHARSET UTF-8 OR SUBJECT", "* SEARCH\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let r = Recherche { champs: Champs::ObjetExpediteur, ..recherche(&["INBOX", "Archives"], true, 5_000, 5_000) };
        let (issues, _) = issues_de(&r, vec![s]);
        assert_eq!(issues, ["INBOX [4] reste 1 : fini", "Archives [] reste 0 : fini"]);
        let journal = journal.lock().unwrap();
        assert_eq!(journal[1], "UID SEARCH CHARSET UTF-8 OR SUBJECT \"devis\" FROM \"devis\"");
        assert!(!journal.iter().any(|l| l.contains(" TEXT ")), "{journal:?}");
    }

    /// Objet et expéditeur seulement, dans les éléments envoyés : l'objet et
    /// les destinataires, l'expéditeur y étant partout soi-même ; ailleurs,
    /// l'objet et l'expéditeur. Dans le texte entier, rien ne change.
    #[test]
    fn recherche_objet_et_destinataires_dans_les_envoyes() {
        use crate::simule::{echange, session, DOVECOT};
        let magasin = Magasin::en_memoire().unwrap();
        let compte = magasin.compte("a@exemple.fr", "h", 993, "a@exemple.fr").unwrap();
        assert_eq!(compte, 1, "le compte des recherches d'essai");
        let d = |chemin: &str, attributs: &[&str]| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: attributs.iter().map(|a| a.to_string()).collect(),
        };
        magasin.poser_dossiers(compte, &[d("INBOX", &[]), d("Sent", &["\\Sent"])]).unwrap();
        // Déjà dans l'index : rien à relire sur le serveur.
        let ligne = |uid| MessageLocal { uid, ..Default::default() };
        magasin.poser_messages(magasin.dossier_id(compte, "INBOX").unwrap(), &[ligne(4)]).unwrap();
        magasin.poser_messages(magasin.dossier_id(compte, "Sent").unwrap(), &[ligne(2), ligne(5)]).unwrap();
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 OR SUBJECT", "* SEARCH 4\r\n", "OK"),
                examen("Sent"),
                echange("UID SEARCH CHARSET UTF-8 OR SUBJECT", "* SEARCH 2 5\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let r = Recherche { champs: Champs::ObjetExpediteur, ..recherche(&["INBOX", "Sent"], true, 5_000, 5_000) };
        let (issues, _) = issues_avec(&r, None, &magasin, vec![s]);
        assert_eq!(issues, ["INBOX [4] reste 1 : fini", "Sent [2, 5] reste 0 : fini"]);
        let lignes = journal.lock().unwrap().clone();
        assert_eq!(lignes[1], "UID SEARCH CHARSET UTF-8 OR SUBJECT \"devis\" FROM \"devis\"");
        assert_eq!(lignes[3], "UID SEARCH CHARSET UTF-8 OR SUBJECT \"devis\" OR TO \"devis\" CC \"devis\"");
        // Texte entier : `TEXT` parcourt déjà les en-têtes.
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("Sent"),
                echange("UID SEARCH CHARSET UTF-8 TEXT", "* SEARCH 2\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, _) = issues_avec(&recherche(&["Sent"], true, 5_000, 5_000), None, &magasin, vec![s]);
        assert_eq!(issues, ["Sent [2] reste 0 : fini"]);
        assert_eq!(journal.lock().unwrap()[1], "UID SEARCH CHARSET UTF-8 TEXT \"devis\"");
    }

    /// Un dossier seul a toute l'attente ; sans réponse, ou si Dovecot a
    /// renoncé à attendre son indexeur, le motif est rendu avec le dossier.
    #[test]
    fn dossier_sans_reponse_rendu_avec_son_motif() {
        use crate::simule::{echange, lente, session, DOVECOT};
        let (s, _) =
            session(DOVECOT, vec![examen("INBOX"), lente("UID SEARCH", &[(usize::MAX, "* SEARCH 2\r\n")], "OK")]);
        let (issues, _) = issues_de(&recherche(&["INBOX"], false, 30, 40), vec![s]);
        assert_eq!(issues, ["INBOX [] : pas de réponse du serveur en 0 s"]);
        let (s, _) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH", "", "NO [INUSE] Timeout while waiting for indexing to finish"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, _) = issues_de(&recherche(&["INBOX"], false, 30, 5_000), vec![s]);
        assert_eq!(issues, ["INBOX [] : le serveur prépare encore l'index de recherche de ce dossier"]);
        // Serveur injoignable : le dossier le dit, rien de plus.
        let (issues, ouvertes) = issues_de(&recherche(&["INBOX"], false, 30, 5_000), vec![]);
        assert_eq!(issues, ["INBOX [] : connexion impossible (réseau : serveur injoignable)"]);
        assert_eq!(ouvertes, 1);
    }

    /// Dossier ouvert : une seconde passe cherche aussi le nom des pièces
    /// jointes, et ne rend que si elle trouve davantage ; un serveur qui ne
    /// connaît pas `MIMEPART` la refuse sans rien changer. Pas de seconde passe
    /// dans plusieurs dossiers, ni sur l'objet et l'expéditeur.
    #[test]
    fn seconde_passe_dans_le_nom_des_pieces() {
        use crate::simule::{echange, session, DOVECOT};
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 TEXT", "* SEARCH 4\r\n", "OK"),
                echange("UID SEARCH CHARSET UTF-8 OR TEXT", "* SEARCH 4 9\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, _) = issues_de(&recherche(&["INBOX"], false, 30, 5_000), vec![s]);
        assert_eq!(issues, ["INBOX [4] : fini", "INBOX [4, 9] : fini"]);
        assert_eq!(
            journal.lock().unwrap()[2],
            "UID SEARCH CHARSET UTF-8 OR TEXT \"devis\" MIMEPART FILENAME CONTAINS \"devis\""
        );
        // Rien de plus : une seule issue.
        let (s, _) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 TEXT", "* SEARCH 4\r\n", "OK"),
                echange("UID SEARCH CHARSET UTF-8 OR TEXT", "* SEARCH 4\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, _) = issues_de(&recherche(&["INBOX"], false, 30, 5_000), vec![s]);
        assert_eq!(issues, ["INBOX [4] : fini"]);
        // Refusée : la session reste bonne, et se ferme proprement.
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 TEXT", "* SEARCH 4\r\n", "OK"),
                echange("UID SEARCH CHARSET UTF-8 OR TEXT", "", "BAD Unknown argument MIMEPART"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let (issues, _) = issues_de(&recherche(&["INBOX"], false, 30, 5_000), vec![s]);
        assert_eq!(issues, ["INBOX [4] : fini"]);
        assert_eq!(journal.lock().unwrap().last().unwrap(), "LOGOUT");
        // Objet et expéditeur seulement : une seule passe.
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH CHARSET UTF-8 OR SUBJECT", "* SEARCH 4\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let r = Recherche { champs: Champs::ObjetExpediteur, ..recherche(&["INBOX"], false, 30, 5_000) };
        let (issues, _) = issues_de(&r, vec![s]);
        assert_eq!(issues, ["INBOX [4] : fini"]);
        assert!(!journal.lock().unwrap().iter().any(|l| l.contains("MIMEPART")));
    }

    /// Une recherche remplacée ne rend plus rien, et n'ouvre rien.
    #[test]
    fn recherche_remplacee_muette() {
        let r = recherche(&["INBOX", "Archives"], true, 30, 5_000);
        r.courante.store(2, Ordering::SeqCst);
        let (issues, ouvertes) = issues_de(&r, vec![]);
        assert!(issues.is_empty());
        assert_eq!(ouvertes, 0);
    }

    // ------------------------------------------ recherche par Graph (#179)

    /// Un faux Graph : les dossiers qu'il connaît, ce qu'il trouve — ou sa
    /// panne —, et les appels reçus.
    struct FauxGraph {
        connus: HashMap<String, String>,
        trouves: Result<Vec<crate::microsoft::TrouveGraph>, String>,
        appels: Vec<String>,
    }

    impl FauxGraph {
        fn nouveau(connus: &[(&str, &str)], trouves: &[(&str, &str)]) -> Self {
            FauxGraph {
                connus: connus.iter().map(|(c, i)| (c.to_string(), i.to_string())).collect(),
                trouves: Ok(trouves
                    .iter()
                    .map(|(m, d)| crate::microsoft::TrouveGraph { message_id: m.to_string(), dossier: d.to_string() })
                    .collect()),
                appels: Vec::new(),
            }
        }
    }

    impl RechercheGraph for FauxGraph {
        fn dossiers(&mut self, cibles: &[(String, String)]) -> Result<HashMap<String, String>, String> {
            let noms: Vec<&str> = cibles.iter().map(|(c, _)| c.as_str()).collect();
            self.appels.push(format!("dossiers {}", noms.join(",")));
            Ok(cibles.iter().filter_map(|(c, _)| self.connus.get(c).map(|i| (c.clone(), i.clone()))).collect())
        }

        fn chercher(
            &mut self,
            dossier: Option<&str>,
            requete: &str,
            limite: usize,
        ) -> Result<Vec<crate::microsoft::TrouveGraph>, String> {
            self.appels.push(format!("chercher {} {requete} {limite}", dossier.unwrap_or("partout")));
            self.trouves.clone()
        }
    }

    /// Index d'un compte Microsoft 365 : boîte de réception (3, 5, 6),
    /// archives (2), et une boîte partagée vue par IMAP.
    fn index_microsoft() -> Magasin {
        let m = Magasin::en_memoire().unwrap();
        let compte = m.compte("a@exemple.fr", "outlook.office365.com", 993, "a@exemple.fr").unwrap();
        assert_eq!(compte, 1, "le compte des recherches d'essai");
        let d = |chemin: &str| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: Vec::new(),
        };
        m.poser_dossiers(compte, &[d("INBOX"), d("Archives"), d("Shared/partage@exemple.fr/INBOX")]).unwrap();
        m.poser_partagees(compte, &["partage@exemple.fr".to_string()]).unwrap();
        let recu = |uid, mid: &str| MessageLocal { uid, message_id: mid.into(), ..Default::default() };
        let inbox = m.dossier_id(compte, "INBOX").unwrap();
        m.poser_messages(inbox, &[recu(3, "a@x"), recu(5, "<b@x>"), recu(6, "c@x")]).unwrap();
        let archives = m.dossier_id(compte, "Archives").unwrap();
        m.poser_messages(archives, &[recu(2, "d@x")]).unwrap();
        m
    }

    /// En-tête d'un message rendu par `UID FETCH` : son UID et son
    /// Message-ID.
    fn entete_fetch(uid: u32, message_id: &str) -> String {
        let e = format!("Message-ID: <{message_id}>\r\nSubject: retrouve\r\n\r\n");
        format!(
            "* 1 FETCH (UID {uid} FLAGS () INTERNALDATE \"05-Oct-2026 10:00:00 +0200\" RFC822.SIZE 9 \
             BODY[HEADER.FIELDS (MESSAGE-ID SUBJECT)] {{{}}}\r\n{e})\r\n",
            e.len()
        )
    }

    /// Un dossier seul : Graph y cherche, ses résultats sont rattachés à
    /// l'index par leur Message-ID, sans ouvrir de session IMAP.
    #[test]
    fn recherche_graph_dans_un_dossier() {
        let magasin = index_microsoft();
        let mut g = FauxGraph::nouveau(&[("INBOX", "I")], &[("<a@x>", "I"), ("b@x", "I")]);
        let (issues, ouvertes) = issues_avec(&recherche(&["INBOX"], false, 30, 5_000), Some(&mut g), &magasin, vec![]);
        assert_eq!(issues, ["INBOX [3, 5] : fini"]);
        assert_eq!(ouvertes, 0, "rien à demander au serveur IMAP");
        assert_eq!(g.appels, ["dossiers INBOX", "chercher I (devis OR attachment:devis) 500"]);
        // Objet et expéditeur seulement.
        let mut g = FauxGraph::nouveau(&[("INBOX", "I")], &[]);
        let r = Recherche { champs: Champs::ObjetExpediteur, ..recherche(&["INBOX"], false, 30, 5_000) };
        let (issues, _) = issues_avec(&r, Some(&mut g), &magasin, vec![]);
        assert_eq!(issues, ["INBOX [] : fini"]);
        assert_eq!(g.appels[1], "chercher I (subject:devis OR from:devis) 500");
    }

    /// Objet et expéditeur seulement, dans plusieurs dossiers d'un compte
    /// Microsoft 365 : les éléments envoyés et les brouillons ont leur propre
    /// requête, sur l'objet et les destinataires ; dans le texte entier, une
    /// seule requête, comme avant.
    #[test]
    fn recherche_graph_dans_les_envoyes() {
        let magasin = Magasin::en_memoire().unwrap();
        let compte = magasin.compte("a@exemple.fr", "outlook.office365.com", 993, "a@exemple.fr").unwrap();
        assert_eq!(compte, 1, "le compte des recherches d'essai");
        let d = |chemin: &str, attributs: &[&str]| crate::protocole::Dossier {
            chemin: chemin.into(),
            separateur: "/".into(),
            attributs: attributs.iter().map(|a| a.to_string()).collect(),
        };
        magasin
            .poser_dossiers(
                compte,
                &[d("INBOX", &[]), d("Archives", &[]), d("Sent", &["\\Sent"]), d("Drafts", &["\\Drafts"])],
            )
            .unwrap();
        let recu = |uid, mid: &str| MessageLocal { uid, message_id: mid.into(), ..Default::default() };
        magasin.poser_messages(magasin.dossier_id(compte, "INBOX").unwrap(), &[recu(3, "a@x")]).unwrap();
        magasin.poser_messages(magasin.dossier_id(compte, "Sent").unwrap(), &[recu(4, "s@x")]).unwrap();
        let connus = [("INBOX", "I"), ("Archives", "A"), ("Sent", "S"), ("Drafts", "D")];
        let trouves = [("a@x", "I"), ("s@x", "S")];
        let chemins = ["INBOX", "Archives", "Sent", "Drafts"];
        let attendues = [
            "INBOX [3] reste 3 : fini",
            "Archives [] reste 2 : fini",
            "Sent [4] reste 1 : fini",
            "Drafts [] reste 0 : fini",
        ];
        let mut g = FauxGraph::nouveau(&connus, &trouves);
        let r = Recherche { champs: Champs::ObjetExpediteur, ..recherche(&chemins, true, 30, 5_000) };
        let (issues, ouvertes) = issues_avec(&r, Some(&mut g), &magasin, vec![]);
        assert_eq!(issues, attendues);
        assert_eq!(ouvertes, 0, "rien à demander au serveur IMAP");
        assert_eq!(
            g.appels,
            [
                "dossiers INBOX,Archives,Sent,Drafts",
                "chercher partout (subject:devis OR from:devis) 500",
                "chercher partout (subject:devis OR to:devis OR cc:devis) 500",
            ]
        );
        let mut g = FauxGraph::nouveau(&connus, &trouves);
        let (issues, _) = issues_avec(&recherche(&chemins, true, 30, 5_000), Some(&mut g), &magasin, vec![]);
        assert_eq!(issues, attendues);
        assert_eq!(
            g.appels,
            ["dossiers INBOX,Archives,Sent,Drafts", "chercher partout (devis OR attachment:devis) 500"]
        );
    }

    /// Un message trouvé par Graph que l'index n'a pas : retrouvé sur le
    /// serveur IMAP par son Message-ID et rangé dans l'index ; introuvable,
    /// il est dit dans le motif.
    #[test]
    fn recherche_graph_complete_l_index() {
        use crate::simule::{echange, session, DOVECOT};
        let magasin = index_microsoft();
        let (s, journal) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH HEADER Message-ID \"n@x\"", "* SEARCH 8\r\n", "OK"),
                echange("UID FETCH 8 (UID FLAGS", &entete_fetch(8, "n@x"), "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let mut g = FauxGraph::nouveau(&[("INBOX", "I")], &[("a@x", "I"), ("n@x", "I")]);
        let (issues, ouvertes) = issues_avec(&recherche(&["INBOX"], false, 30, 5_000), Some(&mut g), &magasin, vec![s]);
        assert_eq!(issues, ["INBOX [3, 8] : fini"]);
        assert_eq!(ouvertes, 1);
        assert_eq!(journal.lock().unwrap().last().unwrap(), "LOGOUT");
        let inbox = magasin.dossier_id(1, "INBOX").unwrap();
        assert!(magasin.uids(inbox).unwrap().contains(&8), "rangé dans l'index");
        // Introuvable sur le serveur : le motif le dit, le reste est rendu.
        let (s, _) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH OR HEADER", "* SEARCH\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let mut g = FauxGraph::nouveau(&[("INBOX", "I")], &[("a@x", "I"), ("y@x", "I"), ("z@x", "I")]);
        let (issues, _) = issues_avec(&recherche(&["INBOX"], false, 30, 5_000), Some(&mut g), &magasin, vec![s]);
        assert_eq!(issues, ["INBOX [3] : 2 messages trouvés par Microsoft 365 n'ont pas pu être relus sur le serveur"]);
    }

    /// Plusieurs dossiers : une requête dans toute la boîte, chaque résultat
    /// à son dossier ; la boîte partagée, que Graph ne voit pas, passe par
    /// IMAP ; le décompte des dossiers restants suit les deux.
    #[test]
    fn recherche_graph_dans_toute_la_boite() {
        use crate::simule::{echange, session, DOVECOT};
        let magasin = index_microsoft();
        let partagee = "Shared/partage@exemple.fr/INBOX";
        let (s, journal) = session(
            DOVECOT,
            vec![examen(partagee), echange("UID SEARCH", "* SEARCH\r\n", "OK"), echange("LOGOUT", "* BYE\r\n", "OK")],
        );
        let mut g = FauxGraph::nouveau(
            &[("INBOX", "I"), ("Archives", "A")],
            &[("a@x", "I"), ("d@x", "A"), ("c@x", "Autre"), ("b@x", "")],
        );
        let r = recherche(&["INBOX", "Archives", partagee], true, 30, 5_000);
        let (issues, ouvertes) = issues_avec(&r, Some(&mut g), &magasin, vec![s]);
        assert_eq!(
            issues,
            [
                "INBOX [3] reste 2 : fini",
                "Archives [2] reste 1 : fini",
                "Shared/partage@exemple.fr/INBOX [] reste 0 : fini",
            ]
        );
        assert_eq!(ouvertes, 1);
        assert_eq!(g.appels, ["dossiers INBOX,Archives", "chercher partout (devis OR attachment:devis) 500"]);
        assert!(journal.lock().unwrap()[0].starts_with("EXAMINE \"Shared/"));
    }

    /// Graph en panne, ou qui ne connaît pas le dossier : la recherche passe
    /// par IMAP comme avant. Les non-lus seuls n'interrogent pas Graph.
    #[test]
    fn recherche_graph_repli_sur_imap() {
        use crate::simule::{echange, session, DOVECOT};
        let magasin = index_microsoft();
        let imap = || {
            session(
                DOVECOT,
                vec![
                    examen("INBOX"),
                    echange("UID SEARCH CHARSET UTF-8 TEXT", "* SEARCH 5\r\n", "OK"),
                    echange("UID SEARCH CHARSET UTF-8 OR TEXT", "* SEARCH 5\r\n", "OK"),
                    echange("LOGOUT", "* BYE\r\n", "OK"),
                ],
            )
            .0
        };
        let mut panne = FauxGraph::nouveau(&[("INBOX", "I")], &[]);
        panne.trouves = Err("HTTP 503".into());
        let (issues, _) =
            issues_avec(&recherche(&["INBOX"], false, 30, 5_000), Some(&mut panne), &magasin, vec![imap()]);
        assert_eq!(issues, ["INBOX [5] : fini"]);
        assert_eq!(panne.appels.len(), 2);
        let mut inconnu = FauxGraph::nouveau(&[], &[("a@x", "I")]);
        let (issues, _) =
            issues_avec(&recherche(&["INBOX"], false, 30, 5_000), Some(&mut inconnu), &magasin, vec![imap()]);
        assert_eq!(issues, ["INBOX [5] : fini"]);
        assert_eq!(inconnu.appels, ["dossiers INBOX"], "rien cherché par Graph");
        let (s, _) = session(
            DOVECOT,
            vec![
                examen("INBOX"),
                echange("UID SEARCH UNSEEN", "* SEARCH 6\r\n", "OK"),
                echange("LOGOUT", "* BYE\r\n", "OK"),
            ],
        );
        let mut g = FauxGraph::nouveau(&[("INBOX", "I")], &[("a@x", "I")]);
        let r = Recherche { champs: Champs::NonLus, ..recherche(&["INBOX"], false, 30, 5_000) };
        let (issues, _) = issues_avec(&r, Some(&mut g), &magasin, vec![s]);
        assert_eq!(issues, ["INBOX [6] : fini"]);
        assert!(g.appels.is_empty());
    }

    #[test]
    fn durees_lisibles() {
        assert_eq!(duree_lisible(Duration::from_secs(45)), "45 s");
        assert_eq!(duree_lisible(Duration::from_secs(300)), "5 min");
        assert_eq!(duree_lisible(Duration::from_secs(330)), "5 min 30 s");
    }

    /// Une pièce ouverte (0.7.10) : écrite en lecture seule ; rouverte, elle
    /// reprend sa copie restée intacte, et prend un dossier neuf si celle-ci a
    /// été modifiée — une copie déjà là n'est jamais réécrite — ; une pièce à
    /// joindre reste modifiable ; le ménage du démarrage efface les copies
    /// intactes et garde la copie modifiée.
    #[test]
    fn piece_ouverte_protegee_puis_menage() {
        let brut: &[u8] = b"From: a@exemple.fr\r\nSubject: Releve\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"XX\"\r\n\r\n--XX\r\nContent-Type: text/plain\r\n\r\nVoir le releve.\r\n\
--XX\r\nContent-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet; name=\"releve.xlsx\"\r\n\
Content-Disposition: attachment; filename=\"releve.xlsx\"\r\nContent-Transfer-Encoding: base64\r\n\r\nUEsDBBQ=\r\n--XX--\r\n";
        let profil = std::env::temp_dir().join(format!("mmail-piece-ouverte-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profil);
        std::fs::create_dir_all(&profil).unwrap();
        let index = profil.join("index.sqlite").to_string_lossy().into_owned();
        let indice = crate::index::pieces_jointes(brut)[0].indice;
        let travail = dossier_travail_piece(&index, 1, 7, indice, false);
        let premiere = ecrire_piece_de(brut, indice, None, &travail, true).unwrap();
        assert_eq!(premiere.parent().unwrap(), travail);
        assert!(std::fs::metadata(&premiere).unwrap().permissions().readonly());
        assert_eq!(std::fs::read(&premiere).unwrap(), b"PK\x03\x04\x14");
        // Rouverte intacte : la même copie.
        assert_eq!(ecrire_piece_de(brut, indice, None, &travail, true).unwrap(), premiere);
        let jointe =
            ecrire_piece_de(brut, indice, None, &dossier_travail_piece(&index, 1, 7, indice, true), false).unwrap();
        assert!(!std::fs::metadata(&jointe).unwrap().permissions().readonly());
        // Le tableur passe outre la lecture seule et enregistre la copie ;
        // rouverte, la pièce prend un dossier neuf.
        let mut permissions = std::fs::metadata(&premiere).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&premiere, permissions).unwrap();
        std::fs::write(&premiere, b"saisie").unwrap();
        let seconde = ecrire_piece_de(brut, indice, None, &travail, true).unwrap();
        assert_ne!(premiere.parent(), seconde.parent());
        assert!(std::fs::metadata(&seconde).unwrap().permissions().readonly());
        assert_eq!(std::fs::read(&seconde).unwrap(), b"PK\x03\x04\x14");
        let racine = dossier_pieces(&index);
        let gardees = crate::pieces_ouvertes::menage(&racine);
        assert_eq!(gardees, vec![premiere.clone()]);
        assert!(!seconde.exists());
        assert!(!jointe.exists());
        assert_eq!(std::fs::read(&premiere).unwrap(), b"saisie");
        let _ = crate::pieces_ouvertes::abandonner(&racine, &premiere);
        let _ = std::fs::remove_dir_all(&profil);
    }

    /// « Joindre à un nouveau message » : chaque message, absent du poste, est
    /// relu entier sur le serveur et écrit tel quel en `.eml`, nommé d'après son
    /// objet, dans un dossier à lui ; un message disparu entre-temps est dit,
    /// sans empêcher les autres.
    #[test]
    fn messages_joints_ecrits_en_eml() {
        use crate::simule::{echange, session};
        let brut = "From: helene@exemple.fr\r\nSubject: =?UTF-8?Q?RE=3A_Devis_n=C2=B012?=\r\n\r\nBonjour\r\n";
        let (client, journal) = session(
            "UIDPLUS",
            vec![
                echange("SELECT \"INBOX\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 7] v\r\n", "OK [READ-WRITE] fait"),
                echange(
                    "UID FETCH 12 (BODY.PEEK[])",
                    &format!("* 1 FETCH (UID 12 BODY[] {{{}}}\r\n{brut})\r\n", brut.len()),
                    "OK fait",
                ),
                echange("UID FETCH 13 (BODY.PEEK[])", "", "OK fait"),
            ],
        );
        let (travail, mut etabli, _issues) = fil_d_essai(client, "joindre");
        let commande = Commande::JoindreMessages { chemin: "INBOX".into(), uids: vec![12, 13], jeton: "r4".into() };
        let Some(Issue::MessagesAJoindre { jeton, fichiers, erreurs }) = travail.traiter(commande, &mut etabli) else {
            panic!("issue inattendue");
        };
        assert_eq!(jeton, "r4");
        assert_eq!(fichiers.len(), 1, "{erreurs:?}");
        assert_eq!(fichiers[0].file_name().unwrap().to_string_lossy(), "RE Devis n°12.eml");
        assert!(fichiers[0].starts_with(dossier_pieces(&travail.profil)), "{:?}", fichiers[0]);
        assert_eq!(std::fs::read(&fichiers[0]).unwrap(), brut.as_bytes());
        assert_eq!(erreurs.len(), 1, "{erreurs:?}");
        assert!(erreurs[0].starts_with("message 13"), "{erreurs:?}");
        let commandes = journal.lock().unwrap().clone();
        assert_eq!(commandes.len(), 3, "{commandes:?}");
        // Deux messages de même objet, de deux dossiers : deux fichiers.
        let a = dossier_message_a_joindre(&travail.profil, 1, 3, 12);
        let b = dossier_message_a_joindre(&travail.profil, 1, 4, 12);
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(Path::new(&travail.profil).parent().unwrap());
    }

    /// Un lot de préchargement cède la place à une demande de l'interface
    /// (#179) : il s'arrête après le message en cours, et le reste du dossier
    /// demeure à garder pour le lot suivant.
    #[test]
    fn prechargement_cede_a_une_demande() {
        use crate::simule::{echange, session};
        let corps = |n: u32| {
            let brut = format!("From: a@exemple.fr\r\nSubject: m{n}\r\n\r\nCorps {n}\r\n");
            echange(
                &format!("UID FETCH {n} (BODY.PEEK[])"),
                &format!("* {n} FETCH (UID {n} BODY[] {{{}}}\r\n{brut})\r\n", brut.len()),
                "OK fait",
            )
        };
        let (client, journal) = session(
            "UIDPLUS",
            vec![
                echange("SELECT \"INBOX\"", "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] v\r\n", "OK [READ-WRITE] fait"),
                corps(1),
                corps(2),
                corps(3),
            ],
        );
        let (travail, mut etabli, _issues) = fil_d_essai(client, "precharger-cede");
        let inbox = etabli.magasin.dossier_id(travail.compte, "INBOX").unwrap();
        let h = maintenant();
        let messages: Vec<MessageLocal> = (1..=3u32)
            .map(|uid| MessageLocal {
                uid,
                message_id: format!("<m{uid}@exemple.fr>"),
                horodatage: h - i64::from(uid),
                taille: 60,
                ..Default::default()
            })
            .collect();
        etabli.magasin.poser_messages(inbox, &messages).unwrap();
        let lus = |journal: &crate::simule::Journal| {
            journal.lock().unwrap().iter().filter(|c| c.starts_with("UID FETCH")).count()
        };
        // Un message cliqué attend son tour : un seul message, puis la main.
        travail.attente.store(1, Ordering::SeqCst);
        assert!(matches!(travail.precharger(&mut etabli, "INBOX"), Ok(true)), "il en reste à garder");
        assert_eq!(lus(&journal), 1);
        // Plus personne n'attend : le lot va jusqu'au bout.
        travail.attente.store(0, Ordering::SeqCst);
        assert!(matches!(travail.precharger(&mut etabli, "INBOX"), Ok(false)));
        assert_eq!(lus(&journal), 3);
        let _ = std::fs::remove_dir_all(Path::new(&travail.profil).parent().unwrap());
    }

    /// Un message ancien et gros s'affiche sans ses grosses pièces jointes
    /// (#179) : sa structure, puis les seules sections utiles. Il n'est ni
    /// gardé sur le poste, ni retenu comme dernier message lu.
    #[test]
    fn message_ancien_affiche_sans_ses_pieces_jointes() {
        use crate::simule::{echange, session};
        let structure = "* 1 FETCH (UID 7 BODYSTRUCTURE ((\"text\" \"plain\" (\"charset\" \"utf-8\") NIL NIL \"8bit\" \
            14 1 NIL NIL NIL NIL)(\"application\" \"pdf\" (\"name\" \"plan.pdf\") NIL NIL \"base64\" 780000 NIL \
            (\"attachment\" (\"filename\" \"plan.pdf\")) NIL NIL) \"mixed\" (\"boundary\" \"b1\") NIL NIL NIL))\r\n";
        let litteral = |s: &str| format!("{{{}}}\r\n{s}", s.len());
        let sections = format!(
            "* 1 FETCH (UID 7 FLAGS (\\Seen) BODY[HEADER] {} BODY[1.MIME] {} BODY[1] {} BODY[2.MIME] {})\r\n",
            litteral("Subject: Plan\r\nContent-Type: multipart/mixed; boundary=b1\r\n\r\n"),
            litteral("Content-Type: text/plain; charset=utf-8\r\n\r\n"),
            litteral("Voici le plan."),
            litteral("Content-Type: application/pdf; name=plan.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\n"),
        );
        let (client, journal) = session(
            "UIDPLUS",
            vec![
                echange("SELECT \"INBOX\"", "* 1 EXISTS\r\n* OK [UIDVALIDITY 7] v\r\n", "OK [READ-WRITE] fait"),
                echange("UID FETCH 7 (UID BODYSTRUCTURE)", structure, "OK fait"),
                echange("UID FETCH 7 (UID FLAGS BODY.PEEK[HEADER]", &sections, "OK fait"),
            ],
        );
        let (travail, mut etabli, _issues) = fil_d_essai(client, "sans-pieces");
        let inbox = etabli.magasin.dossier_id(travail.compte, "INBOX").unwrap();
        let ancien = MessageLocal {
            uid: 7,
            message_id: "<plan@exemple.fr>".into(),
            horodatage: maintenant() - 90 * 86400,
            taille: 800_000,
            lu: true,
            ..Default::default()
        };
        etabli.magasin.poser_messages(inbox, &[ancien]).unwrap();
        let commande = Commande::Corps { chemin: "INBOX".into(), uid: 7, brut: false, distantes: false, numero: 0 };
        let Some(Issue::Corps { lu, .. }) = travail.traiter(commande, &mut etabli) else {
            panic!("issue inattendue");
        };
        assert!(lu.pieces.contains("plan.pdf"), "{}", lu.pieces);
        assert!(etabli.dernier.is_none(), "un message recomposé n'est pas le dernier lu");
        assert_eq!(journal.lock().unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(Path::new(&travail.profil).parent().unwrap());
    }
}
