# MMail

Client de messagerie IMAP pour Windows, Linux et Android. Il remplace Outlook
sur le poste dans le cadre de la sortie de Microsoft 365.

Noyau en **Rust**, interface en **Qt 6 / QML**, sous **GNU GPL v3**.

Ce que MMail envoie, et à qui : [politique de confidentialité](CONFIDENTIALITE.md).
Signature des fichiers Windows : [Code signing policy](#code-signing-policy).

## Ce qu'il cherche à faire

**La boîte n'est pas une cloison.** Tous les clients existants, libres ou
payants, partent du compte : une arborescence par compte, et le déplacement d'un
message vers le dossier d'une autre boîte va du pénible à l'impossible. MMail
part du message.

Le cadrage complet — exigences, décisions actées (les « décisions » numérotées
citées dans le code), pistes écartées et leur motif — est tenu dans un dossier
de projet interne.

## État

**Lecture, tri, rédaction et envoi.** La version en cours est la dernière
publiée sur la page des versions du dépôt ; un numéro entre parenthèses, plus
bas, dit dans quelle version une fonction est arrivée.

- **rédaction** dans une fenêtre à part (un volet sur téléphone) : nouveau
  message, réponse, réponse à tous, transfert — à la manière d'Outlook, avec
  « RE : », « TR : » et le message d'origine sous un bloc « De / Envoyé / À /
  Objet » — cité en HTML quand il l'est, tableaux et images intégrées compris
  (ses images distantes et ses feuilles de style sont écartées) ; Cc et Cci ; pièces jointes par « Joindre… » ou glisser-déposer,
  celles d'un message transféré reprises d'office, et qu'un clic ouvre pour
  les vérifier avant l'envoi (0.6.9 ; jamais un programme ni un script) ;
  **un courriel en pièce jointe**, quel qu'il soit : « Autres actions ›
  Joindre à un nouveau message » (ou « … au message en cours ») au clic droit
  sur un message de la liste, ou les messages glissés de la liste sur la fenêtre de rédaction
  (Windows, Linux sous X11) — chacun joint entier, en `.eml` (message/rfc822)
  nommé d'après son objet, comme « Transférer en tant que pièce jointe »
  d'Outlook ; une capture d'écran se
  colle dans le corps (Ctrl+V) et une image glissée sur le corps s'y insère,
  intégrée au message à l'envoi ; envoi par la soumission
  SMTP (port 465) — celle du serveur de lecture, ou un **serveur d'envoi**
  distinct quand le fournisseur en a un (Orange, Free, SFR) —, dans un fil à part — le compte reste
  utilisable pendant un gros envoi —, copie dans « Éléments envoyés », original
  marqué « répondu » ou « transféré » ; brouillons enregistrés sur le serveur et
  repris d'un double clic — un brouillon reste dans le compte où il a été écrit,
  même quand on change « De » (0.6.24) ; le dossier Brouillons affiche entre
  crochets le nombre de ses éléments, comme Outlook ;
- **correcteur d'orthographe** (0.6.36) : à la rédaction, les mots inconnus du
  dictionnaire sont soulignés d'une vague rouge — pas celui qu'on est en train
  de taper — (la vague ne s'affichait pas avant la 0.6.33 : Qt Quick ne trace
  pas ce soulignement, MMail le dessine lui-même), et le clic droit sur l'un d'eux propose ses corrections et « Ajouter
  au dictionnaire » (les mots ajoutés suivent la sauvegarde de la
  configuration). Dictionnaire français de Grammalecte (version 7.7, licence
  MPL 2.0, celui de LibreOffice et de Firefox), embarqué dans MMail : rien à
  installer, rien ne quitte le poste. Sigles en capitales, mots à chiffres,
  adresses web et de courriel ne sont pas vérifiés. « Réglages › Vérifier
  l'orthographe en tapant » le coupe ;
- **mise en forme** à la rédaction — gras, italique, souligné, listes à
  puces ou numérotées, liens — envoyée en HTML avec sa version en texte brut ;
  « Mise en forme » décochée, le message part en texte brut. Le texte sans
  police ni taille part en Arial 11 : la rédaction l'affiche ainsi, au zoom de
  la colonne du message près, et la lecture d'un brouillon aussi, qui garde la
  même apparence avant et après sa reprise (0.6.43) ;
- **envoi hors connexion** (0.6.34) : un message qui n'a pas pu partir faute
  de réseau — serveur injoignable, connexion coupée avant que son texte ne
  parte — reste dans la boîte d'envoi, sa fenêtre fermée, et repart seul au
  retour du réseau : à la reconnexion de son compte, et toutes les minutes. La
  barre d'état compte les messages en attente ; un clic les rouvre, et ils ne
  repartent plus qu'à « Envoyer ». MMail fermé d'ici là, ils reprennent leur
  place au lancement suivant. Une coupure après l'envoi du texte, qui laisse
  ignorer s'il est parti, et un refus du serveur rouvrent la fenêtre avec le
  motif, comme avant ; de même une coupure pendant l'envoi d'un compte
  Microsoft 365, qui passe par Graph et ne dit pas si le message est parti
  (un compte Microsoft qui ne se connecte pas du tout attend, lui, le
  réseau) ;
- **nom affiché et signature** par compte (menu « Comptes », « Nom et
  signature… »), ajoutée aux nouveaux messages, aux réponses, ou sur demande ;
- **autres adresses d'envoi** d'un compte, proposées dans le champ « De » :
  ses boîtes partagées, reconnues d'office, et les alias saisis (cf. « Modifier
  un compte ») ; une réponse ou un transfert part de celle à qui le message
  était adressé, un brouillon de celle où il a été écrit ;
- **adresses proposées** en tapant un destinataire : celles à qui l'on a
  écrit, puis les expéditeurs connus ;
- **options d'envoi** : importance haute ou basse (`Importance`,
  `X-Priority`), accusé de réception demandé au serveur (DSN, RFC 3461),
  confirmation de lecture demandée au destinataire (`Disposition-Notification-To`) ;
- **envoi différé** : le message attend sur le serveur, dans un dossier
  « Envoi différé » créé au besoin, et part à l'heure dite si MMail est ouvert
  — sur ce poste ou un autre ; sinon à la prochaine ouverture. Le premier MMail
  qui le réserve (`\Draft`, sous condition CONDSTORE) l'envoie, les autres le
  laissent : il ne part qu'une fois. Sur un serveur sans CONDSTORE (Office
  365), seul le poste qui l'a programmé l'envoie, un autre prenant le relais
  quinze minutes après l'heure dite. Un envoi interrompu (arrêt du poste,
  réponse perdue) est repris dix minutes plus tard s'il n'est pas dans
  « Éléments envoyés », retiré s'il y est ;
- **corbeille sur chaque ligne** : au survol de la souris, une corbeille en bout
  de ligne envoie ce message à la corbeille de sa boîte sans l'ouvrir — dans un
  dossier comme dans « Toutes les BàL » ; le message affiché et la sélection ne
  bougent pas ; dans les indésirables, elle l'efface, après confirmation (0.6.24) ;
- **drapeau de suivi** (`\Flagged`) posé ou retiré d'un clic en bout de ligne,
  par le menu ou la touche Insertion ; importance des messages reçus signalée
  dans la liste (« ! », « ↓ ») et dans l'en-tête ;
- **répondu et transféré** signalés par une pastille devant l'objet, aux
  préfixes d'Outlook (« RE », « TR »), que la réponse ou le transfert vienne
  de MMail ou d'un autre logiciel — téléphone, webmail (`\Answered`,
  `$Forwarded`) ; « RE TOUS » pour une réponse à tous faite depuis MMail, qui
  pose en plus le mot-clé `$ReplyAll` (aucun drapeau standard ne distingue une
  réponse à tous : faite ailleurs, elle reste « RE ») ;
- **confirmation de lecture** demandée par un expéditeur : proposée, jamais
  envoyée d'office ; la réponse — envoi ou refus — n'est demandée qu'une fois
  (`$MDNSent`) ;
- **nouveau courrier** : le nombre de non-lus des boîtes de réception de tous
  les comptes s'affiche en pastille sur l'icône de MMail dans la barre des
  tâches (Windows ; compteur du lanceur sous Linux) ; la boîte de réception
  d'un compte qu'on ne regarde pas est surveillée en continu (IDLE) ;
- **groupes par date** (0.6.29), comme Outlook : la liste se range sous des
  intitulés selon la date de réception — « Aujourd'hui », « Hier »,
  « Avant-hier », le nom des autres jours de la semaine (qui commence le
  lundi), « La semaine dernière », « Il y a deux semaines », « Il y a trois
  semaines », « Plus tôt ce mois-ci », « Le mois dernier », « Plus ancien » ;
  dans un dossier, dans « Toutes les BàL » et dans une recherche, triés par
  date. Les intitulés suivent le jour (« Aujourd'hui » devient « Hier » passé
  minuit) ; « Affichage › Regrouper les messages par date » les retire. Un
  clic sur un intitulé replie ou déplie son groupe ; le clic droit (l'appui
  long sous Android) les replie ou les déplie tous — dossier par dossier, le
  temps de la session. Le clavier et Maj+clic sautent les messages repliés ;
- **« Trier par »** au-dessus de la liste : plus récents (par défaut), plus
  anciens, expéditeur, objet, plus gros — dans un dossier, dans « Toutes les
  BàL » et dans une recherche (« Dossier » en plus dans toutes les boîtes). Un
  seul choix, gardé d'une session à l'autre, pour tous les dossiers ; dans les
  éléments envoyés et les brouillons, « Expéditeur » devient « Destinataire »,
  et la liste y nomme les destinataires. Le tri se fait sur le poste ; l'objet
  se compare sans ses « RE : », « TR : » ;
- **molette** : dans la liste des messages, un cran fait défiler autant de
  messages que le réglage du poste (« Nombre de lignes à faire défiler » sous
  Windows, 3 par défaut), comme Outlook ; un pavé tactile garde son défilement
  fin ;
- **gros dossiers** : la liste s'affiche dès sa première page (une vingtaine
  de millisecondes pour 40 000 messages), le reste suit par paquets sans figer
  la fenêtre ; de même en sortant d'une recherche. Triée autrement que du plus
  récent au plus ancien, elle se lit en entier avant de s'afficher ;
- **« Toutes les BàL »** : les boîtes de réception de tous les comptes en une
  seule liste (les 1 000 messages les plus récents), chacun avec son compte ;
  un message s'y lit, s'y répond, s'y déplace comme ailleurs. Celles des
  boîtes partagées y entrent aussi, messages et compteur (0.6.25) : relues en
  arrière-plan à la connexion puis toutes les deux minutes, une seule fois
  quand deux comptes voient la même boîte, et pas du tout quand la boîte est
  elle-même un compte du profil ou qu'elle est masquée ;
- **impression** (menu d'un message › « Imprimer… », ou Ctrl+P) : le message
  tel qu'il s'affiche — objet, expéditeur, date et pièces jointes en tête —, par
  la boîte d'impression du système (Windows, Linux) ; « Enregistrer en PDF… »
  en fait un document A4 ;
- **notification du nouveau courrier** (Windows, Linux ; « Affichage › Notifier
  le nouveau courrier ») : quand la fenêtre n'est pas au premier plan, un
  message arrivé dans une boîte de réception — et que les filtres n'ont ni lu
  ni rangé — s'annonce ; un clic ramène MMail ;
- **carnet d'adresses** (« Comptes › Carnet d'adresses… ») : les contacts des
  carnets du serveur (CardDAV — SOGo, le webmail des boîtes Mailcow), relus avec
  les agendas ; à chercher par nom, organisation ou adresse, et à qui écrire. Ils
  viennent en tête des adresses proposées à la saisie. Un contact se crée, se
  modifie ou se supprime dans MMail (0.6.20) ; « Importer d'Outlook (CSV)… »
  (0.6.35) verse dans un carnet le dossier Contacts exporté par Outlook en
  valeurs séparées par une virgule — colonnes en français ou en anglais,
  fichier en Windows-1252 ou en UTF-8, virgules ou points-virgules —, sans
  reprendre un contact dont une adresse de messagerie est déjà dans un
  carnet ;
- **réponse automatique d'absence** (« Réglages › Réponse automatique
  d'absence… ») des comptes Microsoft 365 et des boîtes Mailcow : le texte, la
  période, et à qui répondre hors de l'organisation. C'est le serveur qui
  répond, MMail ouvert ou fermé. Pour Microsoft 365, Outlook montre le même
  réglage. La première fois,
  MMail demande à part le droit de modifier les réglages de la boîte
  (`MailboxSettings.ReadWrite`), qui relie aussi ses catégories et ses règles à
  celles d'Outlook ; une organisation peut réserver ce consentement à son
  administrateur. Pour une boîte Mailcow, MMail dépose un script Sieve sur le
  serveur (ManageSieve, port 4190, à ouvrir au pare-feu ; un mot de passe
  d'application doit y avoir l'accès « Sieve »). Les filtres du webmail restent
  actifs. Une personne reçoit la réponse une fois par semaine au plus, les
  listes de diffusion et les indésirables jamais ;
- **filtres du courrier** (« Comptes › Filtres du courrier… », ou « Créer un
  filtre… » sur un message) : selon l'expéditeur — nom ou adresse —, l'objet
  et les destinataires (À, Cc, ou l'un ou l'autre, chacun par son nom ou son
  adresse, 0.6.33) — contient, est, commence par, se termine par ; toutes les
  conditions ou une au moins —, un message arrivé dans la boîte de réception
  est marqué lu, suivi, rangé dans un dossier de son compte ou d'une autre
  boîte du profil (0.6.33 ; si cette boîte n'est pas encore connectée, le
  déplacement attend sa connexion), mis à la corbeille ou classé indésirable ;
  les filtres se lisent dans l'ordre. Les destinataires ne sont connus que des
  messages arrivés depuis la 0.6.33. MMail les applique lui-même,
  pour tous les comptes (Mailcow, Microsoft 365, Gmail…), aux messages qui
  arrivent pendant qu'il est ouvert — ou à toute la boîte sur demande. Un
  message ramené à la main n'est pas refiltré. Les filtres partent avec la
  sauvegarde de la configuration ;
- **mise à jour assistée** : une nouvelle version s'installe maintenant (un
  redémarrage de MMail), à la fermeture, ou jamais — téléchargée et contrôlée
  par MMail, installée sans question (cf. « Données sur le poste ») ;
- **plusieurs comptes dans une seule arborescence**, repliables, avec la
  rubrique **Favoris** au-dessus : on l'alimente en y **glissant un dossier**,
  et l'on réordonne ses favoris de la même façon ; un blanc et un trait
  séparent chaque compte de ce qui le précède ;
- **nouveau sous-dossier** par clic droit sur un dossier : créé sur le
  serveur et abonné, pour que le webmail et Outlook le montrent aussi ; un nom
  vide, déjà pris ou portant le séparateur du serveur est refusé dans le
  dialogue même ;
- **menu « Comptes »** : ajouter un compte — le serveur est trouvé d'après
  l'adresse quand le domaine publie sa configuration —, en ajouter un ou
  plusieurs par un **lien de configuration**, ou en retirer un (voir
  « Configuration d'un compte ») ;
- **menu « ? »** : aide (F1), « Envoyer une suggestion… » (rédaction adressée
  à l'équipe de MMail, version et système dans l'objet ; sans compte, par la
  messagerie du poste) et « À propos » — versions de MMail, du noyau et
  de Qt. Sur ordinateur, le bouton « Suggestion », tout à droite de la barre
  du haut (fenêtre d'au moins 1 024 points, ou disposition « Deux étages »),
  fait la même chose que « Envoyer une suggestion… » ;
- **ascenseurs toujours visibles** dès qu'une colonne a de quoi défiler ;
- **trombone** dans la liste pour un message à pièces jointes : supposé
  d'après les en-têtes (`multipart/mixed`, ou corps entier qui n'est pas du
  texte ; mot-clé `$HasAttachment` du serveur s'il existe), puis constaté à
  l'ouverture du message ;
- **destinataires dans les éléments envoyés** : la liste y nomme les
  destinataires (« À : Nom; Nom », ceux de la copie à défaut), comme
  Outlook, au lieu de l'expéditeur, partout soi-même ;
- **menus contextuels et « Déplacer vers… » au zoom de la colonne** d'où ils
  sont ouverts ;
- **déplacement par glisser-déposer ou par clic droit**, vers un dossier de la
  même boîte ou de n'importe quelle autre boîte connectée — le message va au
  dossier sous la pointe de la souris ; dialogue
  « Déplacer vers… » avec filtre (Ctrl+Maj+V) ;
- **recherche** (Ctrl+E), comme dans Outlook : le champ propose les dernières
  recherches (dix visibles, ascenseur au-delà), Entrée lance la recherche ; la
  liste des messages ne contient alors que les résultats — dans le dossier
  actif, objet et expéditeur d'après l'index puis le texte entier des messages
  par le serveur ; dans toutes les boîtes, l'index du poste tout de suite, puis
  le serveur dossier par dossier (texte entier, dossiers jamais ouverts
  compris, progression dans la barre d'état, après ce que l'on demande par
  ailleurs), chaque résultat avec son dossier, un seul choisi à la fois, et
  l'on revient au dossier de départ en sortant de la recherche (Échap). Un
  message trouvé par le serveur mais pas encore sur le poste y est rangé (les
  500 plus récents par dossier) ; la liste s'arrête aux 1 000 résultats les
  plus récents. La case **« Objet et expéditeur seulement »** (0.6.38, gardée
  d'une session à l'autre) borne aussi le serveur à l'objet et à l'expéditeur :
  ni le texte des messages, ni celui des pièces jointes, que l'index plein
  texte d'un serveur Mailcow parcourt. Dans les **éléments envoyés et les
  brouillons** (rôle annoncé par le serveur, ou nom usuel), où l'expéditeur
  est partout soi-même, ce sont les destinataires (« À » et « Cc », nom ou
  adresse) qui prennent sa place, dans l'index comme sur le serveur, et la
  barre d'état dit « objet et destinataires seulement ». Les résultats se
  **trient** — plus récents, plus anciens, expéditeur, objet (sans ses
  « RE : »), plus gros,
  dossier dans toutes les boîtes — sur le poste : le tri n'est jamais demandé
  au serveur, pour qui il coûte cher sur un gros dossier. Sur un **compte
  Microsoft 365**, la part du serveur passe par Microsoft Graph (`$search`) et
  non par la recherche IMAP, qu'Exchange Online applique selon ses propres
  règles : les résultats sont ceux d'Outlook. Chaque mot doit se trouver dans
  l'objet, l'expéditeur, le texte ou le nom d'une pièce jointe — l'objet ou
  l'expéditeur seulement avec la case ci-dessus (l'objet, « À » ou « Cc » dans
  les éléments envoyés et les brouillons). Un dossier se cherche en
  lui-même, toute la boîte d'une seule requête ; chaque résultat est rattaché
  au message de l'index par son `Message-ID`, et celui que le poste n'a pas
  encore est relu sur le serveur IMAP puis rangé. Les boîtes partagées vues
  par IMAP, les catégories et les non-lus seuls restent à la recherche IMAP,
  comme tout le reste si Graph ne répond pas ;
- **Supprimer** envoie à la corbeille de la boîte (touche Suppr) ; dans la
  corbeille et les indésirables, d'où un message n'a plus de corbeille où aller,
  il l'efface pour de bon, après confirmation (0.6.24). Dans une **boîte
  partagée**, c'est la corbeille de cette boîte, visible des autres, et non
  celle du compte ; dans cette corbeille, effacement pour de bon après
  confirmation (0.6.35). Si la corbeille de la boîte partagée n'est pas visible
  depuis le compte, rien n'est supprimé ;
- **Ctrl+Z**, comme dans Outlook : défait la dernière suppression ou le dernier
  déplacement — un autre Ctrl+Z, le précédent, jusqu'à vingt —, les messages
  reviennent dans leur dossier, d'une boîte à l'autre comprise ; aussi par le
  menu d'un message (« Annuler la suppression », « Annuler le déplacement »).
  Un effacement pour de bon (corbeille, indésirables) ne se défait pas ;
- **dossiers de rôle** — brouillons, éléments envoyés, corbeille — désignés
  par le serveur (SPECIAL-USE) ; à défaut (OVH), reconnus à leur nom usuel,
  « Drafts » ou « Brouillons », « Sent » ou « Éléments envoyés »… : le moins
  profond d'abord, puis le nom standard avant sa traduction ;
- **vider les corbeilles et indésirables** de tous les comptes : seuls les
  dossiers que le serveur désigne comme tels (`\Trash`, `\Junk`) sont purgés,
  jamais un dossier sur la foi de son nom ;
- **vider partiellement** une corbeille ou un dossier d'indésirables (0.6.24,
  clic droit sur le dossier) : les messages reçus avant une date, et ceux dont
  l'expéditeur ou l'objet remplissent des conditions — celles des filtres :
  contient, est, commence par, se termine par. Le serveur compte d'abord, y
  compris les messages que le poste n'a pas encore ; seuls les messages comptés
  partent, à la confirmation ;
- marquage lu / non lu (Ctrl+Q, Ctrl+U) ; un message affiché est marqué lu,
  sauf s'il a été marqué entre-temps — « non lu » pendant son chargement le
  laisse non lu ; « Affichage › Marquer comme lu » choisit quand, comme le volet
  de lecture d'Outlook (0.6.9) : à l'affichage, après 3 à 30 secondes — un
  message quitté avant reste non lu —, ou jamais, à la main seulement. Quel
  que soit ce réglage, répondre, répondre à tous ou transférer marque le
  message lu (0.7.6), comme l'ouvrir dans sa fenêtre ;
- **marges du message** (0.6.23) : « Affichage › Marges du message » écarte le
  corps du message des quatre bords (en haut et en bas aussi depuis la 0.6.27),
  dans le volet de lecture comme dans la fenêtre d'un message — « Aucune » (par
  défaut, au ras du volet), « Étroites » ou « Larges », en proportion de la
  taille du texte ;
- **largeur de conception** : une lettre d'information composée pour une
  largeur fixe (600 pixels le plus souvent) s'affiche à cette largeur, centrée,
  sur fond blanc de part et d'autre, comme dans un navigateur, au lieu de
  s'étaler sur tout un grand écran — dans le volet de lecture comme dans la
  fenêtre d'un message, la largeur suivant le zoom. Un message ordinaire n'en
  a pas : il faut des conteneurs de largeur fixe qui portent les quatre
  cinquièmes du texte ;
- **expéditeurs de confiance** (0.6.24) : « Toujours pour cet expéditeur », à
  côté de « Télécharger les images », fait télécharger d'office les images
  distantes de ses messages, dans le volet de lecture comme dans la fenêtre d'un
  message — jamais quand le serveur a noté l'échec de son authentification
  (DMARC), une adresse d'expéditeur se falsifiant ; la liste se revoit dans
  « Réglages › Expéditeurs de confiance… » et suit la sauvegarde de la
  configuration. Une image en `http://` se demande en HTTPS, seul protocole du
  téléchargement ; une image masquée par l'expéditeur (logo du thème sombre) ne
  se télécharge pas ; une erreur de réseau vaut une seconde tentative. Une
  image demandée qui n'est pas venue est dite telle dans le bandeau, qui
  propose alors de réessayer ;
- **numéros de téléphone et adresses postales cliquables** (0.6.32) : dans le
  texte d'un message, en texte brut comme en HTML, un numéro de téléphone
  ouvre le logiciel d'appel du poste (`tel:` — l'application de téléphonie
  sous Windows, le composeur sous Android) et une adresse postale la carte
  d'OpenStreetMap dans le navigateur ; la barre d'état dit, au survol, le
  numéro ou l'adresse. Numéros repérés : français à dix chiffres, d'un seul
  tenant ou par paires (« 05 57 00 00 00 », « 05.57.00.00.00 »), et
  internationaux (« +33 5 57 00 00 00 », « +33 (0)5… », « 0033… »). Adresses
  repérées : numéro et type de voie (« 12 rue… », « 3 bis avenue… », ou sans
  numéro « ZA des… », « Lieu-dit… »), puis code postal et commune sur la même
  ligne ou la suivante, boîte postale et CEDEX compris. Les liens d'appel
  posés par l'expéditeur (`tel:`) restent cliquables. Un brouillon, ou un
  message en attente d'envoi différé, s'affiche sans ces liens ajoutés
  (0.6.43) : tel qu'il se reprendra et partira ; le message cité d'une
  réponse ou d'un transfert ne les emporte pas non plus ;
- **se désabonner** (0.6.30) : une lettre d'information ou un message de liste
  de diffusion qui offre le moyen de s'en retirer porte un bandeau « Se
  désabonner… », dans le volet de lecture comme dans la fenêtre d'un message.
  Rien ne part sans confirmation, qui nomme le serveur ou l'adresse visés.
  Désabonnement en un clic quand l'expéditeur l'annonce (RFC 8058) : MMail
  envoie lui-même la demande, sans ouvrir de page ; sinon, d'après l'en-tête
  `List-Unsubscribe`, un courriel de désabonnement préparé (il ne part qu'à
  « Envoyer ») ou la page de l'expéditeur ouverte dans le navigateur ; à
  défaut d'en-tête, le lien de désinscription du corps, ouvert dans le
  navigateur — jamais celui d'une réponse ou d'un transfert, qui désabonnerait
  le premier destinataire. Aucun bandeau quand le serveur a noté l'échec de
  l'authentification de l'expéditeur (DMARC) ;
- **messagerie de Windows** : MMail peut être la messagerie dans laquelle les
  autres logiciels créent un courriel — « Envoyer vers › Destinataire » de
  l'Explorateur, envoi d'un document ou d'un état « par courriel » depuis un
  logiciel de gestion (MAPI simple, logiciels 32 et 64 bits). Le courriel
  s'ouvre dans une rédaction de MMail, pièces jointes comprises : on le relit,
  on complète le destinataire et on l'envoie ; rien ne part sans « Envoyer ».
  Le choix se fait pour la session dans « Réglages › Messagerie par
  défaut… », comme Outlook ou Thunderbird le proposent ; MMail n'y figure que
  s'il a été installé pour tous les utilisateurs (droits d'administrateur).
  MMail se propose aussi pour les liens « mailto: », dans les applications par
  défaut de Windows ;
- **masquage local** des dossiers peu utilisés, réaffichage en un clic ;
- affichage du **message brut** (bouton « Source » ; sous Android, « … ›
  Autres › Afficher la source », qui ramène aussi au message) ;
- **barres d'actions compactes** : au-dessus du message affiché (bureau comme
  téléphone), dans la barre du haut du bureau et en tête du menu d'un message,
  des pictogrammes encadrés pour répondre, répondre à tous, transférer,
  déplacer, classer indésirable, marquer lu ou non lu, poser un drapeau,
  supprimer, écrire un nouveau message, actualiser ; un nom court pour ce qui
  est propre à MMail (« Source », « BàL », « Masqués », « Autres ») ; le nom
  complet et le raccourci en infobulle, à l'appui long au doigt. La barre du
  message range ses boutons en quatre groupes : répondre, répondre à tous,
  transférer ; marquer lu ou non lu, déplacer ; indésirable, supprimer ;
  imprimer (au bureau), source. Le menu d'un message tient en sept lignes, la barre du message en
  une, avec les pictogrammes seuls. Au bureau, « Affichage › Boutons des barres › Pictogrammes et texte »
  met le nom à côté de chaque pictogramme, dans la barre du message (qui passe
  alors à la ligne si le volet est étroit) et dans la barre du haut (sur une
  seule ligne, à partir de 1 180 points de large) ;
- **copie automatique de la sélection**, comme dans MMdedit : un texte
  sélectionné dans un message part au presse-papier, sauf ce qu'un autre
  logiciel vient d'y déposer, protégé une minute ; clic droit sur le message :
  « Copier », « Tout sélectionner » ; sur une ligne de la liste : copier
  l'adresse de l'expéditeur ou l'objet. L'objet et l'expéditeur, en tête du
  message, se sélectionnent eux aussi (Ctrl+C) ; leur clic droit propose
  « Copier », « Copier l'adresse de l'expéditeur », « Copier l'objet ».
  Sous Android, ni copie automatique ni
  menu : l'appui long choisit le mot et ouvre la barre d'Android (Copier, Tout
  sélectionner), qu'un toucher ou le défilement referme ;
- **barre d'information** : compte et dossier ouverts, nombre de messages et de
  non-lus, sélection, état de la synchronisation, déplacements en attente ;
- **pièces jointes** mises en valeur sous l'en-tête du message — sous Android,
  sur une seule ligne qui défile au doigt, un appui sur une pièce ouvrant son
  menu (ouvrir, enregistrer, joindre à un message) ; au bureau, une ligne par
  pièce : type en couleur (PDF, XLSX, JPG…), nom, taille, « Ouvrir » et
  « Enregistrer sous… » — qui propose le dernier dossier choisi, s'il existe
  encore, sinon les téléchargements ; clic droit, « Ouvrir avec… » un logiciel choisi, pour
  cette fois ou pour tous les fichiers du même type — retenu sur ce poste
  seulement, revu par « Logiciels d'ouverture… » (menu « Affichage ») ; sans
  choix, le logiciel du système. Sous Windows, une pièce enregistrée ou ouverte
  porte la marque « provenant d'Internet » : Office l'ouvre en mode protégé,
  SmartScreen avertit avant de lancer un programme. Sous Windows, un type que le système ne sait
  pas ouvrir fait choisir le logiciel par MMail, qui le retient d'emblée :
  choisi dans la fenêtre de Windows, il lui échappait. Ce qui peut lancer un
  programme ou un script ne s'ouvre pas depuis MMail, il s'enregistre :
  programmes et scripts (`.exe`, `.js`, `.bat`…), pages web (`.html`, `.svg`…),
  connexions Bureau à distance (`.rdp`), carnets OneNote (`.one`) et documents
  Office à macros (`.docm`, `.xlsm`, `.pptm`…), y compris quand leur nom finit
  par des points ou des espaces, que Windows retire ;
- **zoom propre à chaque colonne** : Ctrl + molette sur la colonne, ou Ctrl +,
  Ctrl − et Ctrl 0 sur la dernière colonne survolée ; pincement au doigt. Au
  volet de lecture comme dans la fenêtre d'un message, il grossit le corps du
  message, et lui seul : barre d'actions, en-tête (objet, expéditeur,
  destinataires), pièces jointes, bandeaux des images et des invitations
  gardent la taille de l'apparence ;
- **apparences** (menu « Affichage › Apparence ») : MMEDIA, aux couleurs du
  site mmedia.fr — en-tête en bandeau nuit, boutons en pastilles, non-lus en
  pastilles rouges, dossier et message choisis sur un cyan pâle, marqués d'un
  filet — ; **Nuit** (0.6.37), fonds sombres et texte clair, la page d'un
  message HTML et celle de la rédaction restant blanches pour garder les
  couleurs de l'expéditeur ; Système, les couleurs du poste ; et **une
  apparence personnelle** (0.6.37, « Créer mon
  apparence… ») : à partir de MMEDIA ou de Nuit, le fond, le bandeau, l'accent et
  la sélection aux couleurs de chacun, le texte posé dessus réglé par MMail
  pour rester lisible (4,5:1 au moins) ; elle suit la sauvegarde de la
  configuration. Classique, Moderne, Pomme et Outlook sont retirées depuis
  la revue de l'interface du 08/12/2026 : un poste réglé sur l'une d'elles
  passe à MMEDIA, et une apparence personnelle bâtie sur l'une d'elles garde
  ses couleurs, sur la base MMEDIA ;
- mot de passe confié au **coffre du système**, jamais écrit par MMail ;
- **synchronisation incrémentale** (QRESYNC) : seul ce qui a changé depuis la
  dernière visite est relu ; le dossier ouvert suit le serveur en temps réel
  (IDLE) — un message arrivé apparaît en quelques secondes —, les compteurs des
  autres dossiers se mettent à jour toutes les deux minutes, ou sur F5. Une
  liste de dizaines de milliers de messages ne se met à jour que des lignes
  qui changent. Toutes les deux minutes aussi, la boîte de réception de
  chaque compte est relue si le serveur y annonce des messages arrivés ou
  retirés — même quand elle n'est pas le dossier ouvert, et même si le
  serveur ne signale rien en IDLE ; « Actualiser » (F5) en fait autant
  sur-le-champ. Une session perdue (réseau coupé, poste sorti de veille,
  serveur qui ferme) se rouvre d'elle-même une minute après.

### L'agenda

**Agenda** (bouton « Agenda », Ctrl+2 ; Ctrl+1 ramène au courrier) :
les agendas CalDAV des boîtes connectées — SOGo pour une boîte Mailcow, ou tout
serveur CalDAV qui accepte les identifiants de la boîte —, trouvés sans
réglage sur le serveur de la boîte (`/.well-known/caldav`, RFC 6764). Vues jour, semaine et mois à la
manière d'Outlook ; un agenda se coche ou se décoche ; un clic sur un
événement en montre la fiche (horaire, lieu, description, agenda). Les
répétitions, leurs exceptions et les occurrences déplacées sont calculées sur
le poste, dans le fuseau du poste ; les fuseaux nommés à la manière de Windows
(« Romance Standard Time ») sont reconnus. L'agenda reste consultable hors
connexion ; il se synchronise au démarrage, tous les quarts d'heure, et sur
« Actualiser ».

**Agenda d'un collègue (Microsoft 365)** : Microsoft ne donne à MMail que les
agendas que la boîte a ajoutés à sa liste. L'agenda d'un collègue qui vous en a
donné la lecture dans Outlook s'ajoute par « Agenda d'un collègue… », sous la
liste des agendas, et l'adresse de sa boîte. Il se range sous « Collègues », au
nom de son propriétaire, en lecture seule et sans rappels ; sa croix le retire
de MMail sans rien changer chez Microsoft. La première fois, MMail demande à
part le droit de lire les agendas partagés avec la boîte
(`Calendars.Read.Shared`) : une organisation qui réserve ce consentement à son
administrateur doit l'accorder.

**Créer, modifier, supprimer** : « Nouvel événement », ou un double clic sur un
créneau de la semaine, du jour ou sur une case du mois, ou encore, à la
souris, un cliquer-glisser sur les demi-heures voulues de la semaine ou du jour
(0.6.9) : la fiche s'ouvre avec ces horaires ; titre, lieu, horaires
ou journée entière, agenda, répétition (chaque jour, jour ouvré, semaine, mois,
année, jusqu'à une date), rappel, description. Dans une série, la fiche
demande s'il s'agit de cette occurrence ou de toute la série. Un événement
modifié ailleurs entre-temps n'est pas écrasé : l'agenda est relu et la
modification est à refaire. Les propriétés que MMail ne gère pas (celles d'un
autre logiciel) sont conservées.

**L'agenda dans sa propre fenêtre** : « Fenêtre à part », en haut de l'agenda,
le met dans une fenêtre à lui, à côté du courrier — l'autre moitié de l'écran,
ou un second écran. La fenêtre principale revient au courrier ; l'onglet
« Agenda » et Ctrl+2 ramènent la fenêtre de l'agenda au premier plan ; F5 et
Ctrl+N y agissent sur l'agenda, Ctrl+1 rend la main au courrier. « Rattacher »,
ou la fermeture de la fenêtre, le remet dans la fenêtre principale. Fermé avec
MMail, il rouvre dans sa fenêtre au lancement suivant, à la même place. C'est
la même vue qui change de fenêtre, et non une seconde : jour, vue et événement
en cours de saisie la suivent.

**Dates et heures** (mmail#175) : elles se tapent librement et se remettent en
forme en sortant du champ — `1356`, `13h56`, `13,56` ou `13 56` donnent
`13:56`, `9h` donne `09:00` ; `171126`, `17/11/26`, `17-11-2026` ou `1711`
donnent `17/11/2026`. Sans année, c'est l'année en cours, ou la suivante si la
date est passée de plus de six mois ; sans mois, le mois en cours. À la souris,
la molette et les flèches haut et bas avancent ou reculent d'un quart d'heure
(sur le quart d'heure rond) ou d'un jour ; « ▾ » propose les heures de la
journée par quart d'heure, et le pictogramme de calendrier ouvre le petit
calendrier. La fin suit le début, durée gardée.

**Invitations** : un courriel d'invitation affiche un bandeau — objet, horaire,
lieu, organisateur — avec « Accepter », « Provisoire », « Refuser » ; la réunion
entre dans l'agenda (un refus l'en retire) et l'organisateur reçoit la réponse.
Une réponse reçue s'inscrit d'elle-même dans l'agenda de l'organisateur, une
annulation propose de retirer la réunion. Dans l'agenda, une réunion où l'on
est invité se répond depuis sa fiche ; « Participants » fait d'un événement une
réunion. C'est le serveur d'agenda qui envoie les courriels d'invitation, de
mise à jour, d'annulation et de réponse (SOGo le fait ; un serveur qui ne le
fait pas laisse ces boutons inactifs).

**Déplacer et retailler** (mmail#175) : dans les vues Jour et Semaine, un
événement se glisse à une autre heure ou un autre jour, et sa poignée du bas
(curseur en double flèche) change l'heure de fin ; de quart d'heure en quart
d'heure, une case fantôme montrant les nouvelles heures. À la souris, on glisse
directement, un clic ouvrant toujours la fiche ; au doigt, un appui long
d'abord, un glissement simple faisant défiler la grille. La grille défile
d'elle-même quand le pointeur touche son bord. Dans une série, seule
l'occurrence change ; une réunion qui a des participants demande confirmation,
car ils reçoivent la nouvelle heure. Un événement non modifiable depuis MMail
(invitation reçue, agenda en lecture seule) ou sur plusieurs jours ne bouge
pas, et la barre d'état dit pourquoi.

**Visio** (0.7.0) : pour un compte qui a un **service de visio** (« Modifier
le compte… », ou le lien de configuration), la fiche d'un événement porte un
bouton « Visio » à côté du lieu. Il y met le lien d'une nouvelle réunion
(`https://visio.exemple.fr/exemple-fr-k3mz-8qhw-tp2a`) — le texte déjà saisi
suit le lien — et ajoute « Rejoindre la visio : <lien> » en tête de la
description, qui part avec l'invitation. Un lieu qui porte déjà un lien du
service le garde : le lien d'une réunion envoyée ne change pas. La fiche d'un
événement dont le lieu porte ce lien propose « Ouvrir la visio » : en
organisateur pour la boîte qui organise la réunion (ou un événement sans
participants), en invité sinon. Depuis la 0.7.1, l'organisateur entre
directement en hôte, sans page de connexion ni salle d'attente : MMail
présente l'adresse et le mot de passe de la boîte au service
(`POST <service>/organiser/mmail`, en HTTPS, à la seule adresse du réglage du
compte), qui les vérifie auprès du serveur de messagerie et rend le lien de la
réunion avec un jeton de deux minutes. Si le service refuse ou ne connaît pas
encore ce point d'entrée, c'est la page de connexion du service qui s'ouvre,
comme avant ; pour un compte à jetons (Microsoft, Google), aussi. Dans la
fenêtre de l'événement, « Rejoindre maintenant » enregistre l'événement puis
ouvre la réunion. Sous Windows, la réunion s'ouvre dans une fenêtre
d'application d'Edge (`--app`), sans onglets ni barre d'adresse ; sous Linux,
dans celle de Chromium ou de Chrome s'ils sont installés ; sinon, et sous
Android, dans le navigateur par défaut. Après « Visio », un rappel invite à
remplir « Participants ». Une visio ajoutée sans participant n'est pas
enregistrée au premier clic : MMail avertit que personne ne recevra
l'invitation et place le curseur dans « Participants » ; un second clic
enregistre quand même (mmail#175). Un événement passé qui a des participants
est signalé, car le serveur n'envoie pas d'invitation pour un événement passé.
Le nom de la réunion commence par le domaine du compte, points changés en
tirets, suivi de trois groupes de quatre signes tirés au hasard (sans `l`, `o`,
`0` ni `1`) : le service n'accepte en organisateur que la boîte de ce domaine.
Une boîte hébergée par MMEDIA a d'office le service de MMEDIA,
`https://visio.mmedia.fr`. Elle se reconnaît à son serveur : `mail.mmedia.fr`,
ou un nom qui a une adresse IP en commun avec lui, comme `mail.<domaine du
client>`. La vérification se fait une fois par compte et par lancement, avec la
synchronisation des agendas ; hors connexion, la boîte n'est pas reconnue. Pour un compte sans service — autre
hébergeur, ou agenda Microsoft 365 —, « Visio » explique que la visio est
comprise dans les boîtes hébergées par MMEDIA et propose « Faire la demande à
MMEDIA » : un message depuis ce compte, adressé à `contact@mmedia.fr`, que la
personne relit et envoie elle-même.

**Rappels** : ceux des agendas affichés, posés depuis MMail ou ailleurs,
s'affichent à l'heure dite tant que MMail est ouvert, avec « Ignorer » et
« Répéter dans… » ; la fenêtre clignote dans la barre des tâches.

### Le déplacement entre boîtes

Aucun protocole ne déplace un message d'une boîte vers une autre. MMail le lit
en entier à la source, le **copie sur disque**, le dépose dans la cible avec ses
drapeaux et sa date de réception d'origine, et **ne le retire de la source
qu'une fois le dépôt accepté**. Une coupure au milieu ne perd rien : le
déplacement reprend à la connexion suivante, et la cible est d'abord interrogée
par `Message-ID` pour ne pas créer de doublon.

## Configuration d'un compte

### Configuration automatique

À l'ajout d'un compte, dès que l'adresse est saisie, MMail cherche le serveur
IMAP dans le document de configuration que publie le domaine, au format
« autoconfig » de Thunderbird. Il interroge, dans l'ordre :

1. `https://autoconfig.<domaine>/mail/config-v1.1.xml?emailaddress=<adresse>`
2. `https://<domaine>/.well-known/autoconfig/mail/config-v1.1.xml?emailaddress=<adresse>`

Il retient le premier serveur `imap` en `SSL` sur le port 993 dont
l'identifiant est l'adresse elle-même. Aucun annuaire tiers n'est interrogé.
Mailcow sert ce document : il suffit que `autoconfig.<domaine>` désigne le
serveur. Un serveur saisi à la main n'est jamais remplacé.

### Serveur d'envoi

L'envoi passe par défaut par le serveur de lecture, sur le port 465. Quand le
fournisseur reçoit l'envoi ailleurs — Orange lit sur `imap.orange.fr` et
reçoit sur `smtp.orange.fr` —, le compte porte un **serveur d'envoi** : champ
« Serveur d'envoi » à l'ajout d'un compte, ou « Modifier le compte… » pour un
compte déjà présent. Même port (465, TLS d'emblée), mêmes
identifiants que la lecture ; laissé vide, c'est de nouveau le serveur de
lecture. Il vaut dès l'envoi suivant, sans reconnexion, et suit la sauvegarde
de la configuration.

### Modifier un compte

« Comptes › Modifier un compte », ou « Modifier ce compte… » au clic droit sur
le compte, rouvre la fenêtre de l'ajout pour un compte présent : serveur de
lecture, serveur d'envoi, mot de passe (laissé vide, il ne change pas),
service de visio (une adresse `https://` ; vide, celui de MMEDIA pour une boîte
MMEDIA, aucun sinon ; cf. « L'agenda »),
et de là « Nom et signature… ». L'adresse ne change pas : c'est elle qui désigne le
compte, son index et ses réglages. Un nouveau serveur de lecture reprend le
mot de passe mémorisé, qui change de clé dans le coffre avec lui ; s'il est
injoignable, la fenêtre revient avec le motif.

**Compte en erreur** (0.6.31) : une connexion automatique refusée — au
démarrage, au réveil du poste, à la reconnexion après une coupure — n'ouvre
plus la fenêtre du compte. Le compte passe en « erreur » dans la liste, le
motif s'affiche dans la barre d'état (mot de passe ou jeton refusé, secret
absent du coffre du système), et un clic sur « erreur » ouvre la fenêtre du
compte, motif compris, avec « Se reconnecter… » pour un compte Microsoft ou
Google. Après un geste de la personne — ajout ou modification d'un compte,
« Se connecter… », reconnexion à Microsoft ou à Google —, la fenêtre revient
d'elle-même en cas de refus, comme avant. Sans « Mémoriser le mot de passe »,
le mot de passe reste demandé à chaque lancement.

**Autres adresses d'envoi** (0.6.7) : séparées par « ; », elles s'ajoutent à
l'adresse du compte dans le champ « De » des messages. L'envoi passe par le
serveur et les identifiants du compte, sous l'adresse choisie (`From` et
enveloppe) ; c'est donc le serveur qui accepte ou refuse — sur Mailcow, les
droits d'envoi de la boîte (`sender_acl`). La copie va dans les
éléments envoyés du compte. Chaque adresse peut avoir son nom et sa signature
(« Nom et signature… ») ; à défaut, elle reprend ceux du compte. Elles suivent
la sauvegarde de la configuration.

**Boîtes partagées** (0.6.8) : leurs adresses sont proposées d'office, sans
rien saisir. MMail les reconnaît dans l'arborescence du compte : l'espace des
boîtes d'autres utilisateurs annoncé par le serveur (`NAMESPACE`, RFC 2342 —
`Shared/` sur Mailcow), puis chaque boîte dont la boîte de réception est
visible (`Shared/contact@exemple.fr/INBOX` sur Mailcow ; selon la configuration
de Dovecot, `Shared/contact@exemple.fr` lui-même). Un dossier partagé seul n'en
donne pas, ni une boîte qui est aussi un compte du profil. « Modifier le
compte… » les rappelle. Voir une boîte et envoyer en son nom sont deux droits
distincts : si le serveur refuse l'envoi, le message reste en rédaction avec le
motif. Leurs dossiers de premier niveau se nomment en français, d'après leur
nom (`INBOX`, `Sent`, `Drafts`, `Trash`, `Junk`, `Archive` — l'espace partagé
de Mailcow n'annonce pas leur rôle), sans rien renommer sur le serveur ; un
favori pris dans une boîte partagée porte son adresse — « Boîte de réception —
contact@exemple.fr » —, et non celle du compte (0.6.25).

### Comptes Microsoft (Office 365, Outlook.com)

Office 365 n'accepte plus de mot de passe en IMAP : « Comptes › Ajouter un
compte Microsoft (Office 365, Outlook.com)… » ouvre la page de connexion de
Microsoft dans le navigateur. La personne s'y connecte — mot de passe, double
authentification, tout se passe chez Microsoft — et consent ; MMail reçoit le
retour sur une écoute locale (`http://localhost`, flux « code
d'autorisation » avec PKCE) et ne voit jamais le mot de passe. Il garde, dans
le coffre du système, le **jeton de rafraîchissement** que Microsoft lui
délivre, à la place du mot de passe ; les jetons d'accès, valables une heure,
ne vivent qu'en mémoire.

- **Une seule application pour tous** : MMail est une application publique
  (sans secret), ouverte à toutes les organisations et aux comptes
  personnels. Rien n'est à inscrire chez le client.
- **Consentement** : l'utilisateur consent lui-même si son organisation le
  permet. Sinon, MMail affiche un lien de consentement à transmettre à
  l'administrateur du Microsoft 365 de l'organisation
  (`https://login.microsoftonline.com/organizations/adminconsent?client_id=…`) :
  ouvert une fois, il autorise MMail pour tous les utilisateurs.
- **Lecture** en IMAPS sur `outlook.office365.com` (`AUTHENTICATE XOAUTH2`) ;
  **envoi par Microsoft Graph** (`Mail.Send`) et non par SMTP, coupé par
  défaut dans Office 365. Microsoft range lui-même la copie dans « Éléments
  envoyés ». Un message trop lourd pour une seule requête Graph (4 Mo) passe
  par un brouillon (`Mail.ReadWrite`) : MMail le crée sans ses plus grosses
  pièces jointes, les y ajoute une à une — par morceaux au-delà de 3 Mo —,
  puis l'envoie. La limite est alors celle de la boîte : 35 Mo par message
  par défaut dans Office 365, 150 Mo par pièce jointe au plus.
- « Modifier le compte… » n'y propose ni serveur ni mot de passe, mais « Se
  reconnecter à Microsoft… ».

Limites : IMAP doit être permis pour la boîte (c'est le réglage par défaut
d'Office 365) ; le texte et les images du corps d'un message tiennent en
3 Mo — les pièces jointes, à part, n'y comptent pas ; pas d'accusé de remise ; pas d'agenda (Office 365 ne parle pas
CalDAV) ; la sauvegarde de la configuration garde le compte, mais pas son
jeton — il se reconnecte à Microsoft sur le poste où elle est remise — et ne
se chiffre que par les comptes à mot de passe.

### Comptes Google (Gmail)

Même principe : « Comptes › Ajouter un compte Google (Gmail)… » ouvre la page
de connexion de Google dans le navigateur ; la personne s'y connecte et
autorise MMail ; le retour arrive sur une écoute locale
(`http://127.0.0.1:<port>`, flux « code d'autorisation » avec PKCE). Le jeton
de rafraîchissement va au coffre du système, à la place du mot de passe.

- **Inscription chez Google** : MMail y est inscrit comme « application de
  bureau » ; son identifiant et son secret sont livrés avec le programme — Google
  ne tient pas ce secret pour confidentiel dans ce cas. Le secret n'est pas dans
  le code source : il est donné à la compilation (variable
  `MMAIL_GOOGLE_CLIENT_SECRET`, secret de l'intégration continue). Une
  compilation sans lui n'affiche pas le menu. À l'exécution,
  `MMAIL_GOOGLE_CLIENT_ID` et `MMAIL_GOOGLE_CLIENT_SECRET` remplacent ceux du
  programme (essais, autre inscription).
- **Portée** : `https://mail.google.com/`, tout le courrier — lecture et envoi ;
  `openid email` pour l'adresse du compte. C'est la seule que Google accepte
  pour IMAP et SMTP ; les portées plus étroites (`gmail.modify`…) ne valent que
  pour l'API Gmail.
- **Avant la page de Google**, un dialogue « Connexion à Google » prévient : Google
  demandera d'autoriser MMail à « supprimer définitivement » tout le courrier —
  son texte, pour toute application qui lit Gmail en IMAP —, alors que MMail
  n'efface définitivement que ce qu'on lui demande d'effacer (« Supprimer » met
  à la corbeille ; il n'efface que dans la corbeille ou les indésirables, comme
  « Vider », toujours après confirmation). La page ne s'ouvre
  qu'à « Continuer chez Google » ; ajout comme reconnexion.
- **Lecture** en IMAPS sur `imap.gmail.com` (`AUTHENTICATE XOAUTH2`) ; **envoi**
  en SMTP sur TLS, `smtp.gmail.com:465` (`AUTH XOAUTH2`). Gmail range lui-même
  la copie dans ses messages envoyés : MMail n'en dépose pas.
- « Modifier le compte… » propose « Se reconnecter à Google… », de même quand
  Google refuse le jeton (expiré ou révoqué).

Limites : tant que Google n'a pas vérifié l'application, il l'annonce comme non
vérifiée à la connexion, et n'accepte que cent utilisateurs. Sur la page
d'autorisation, l'accès à Gmail est une case décochée d'origine : sans elle,
MMail ne peut rien lire et dit quelle case cocher. Pas d'agenda ; la sauvegarde
de la configuration garde le compte, pas son jeton.

**Ajout ouvert sur le bureau, masqué sous Android.** L'application Google est
en production depuis le 19/10/2026 : « Ajouter un compte Google (Gmail)… »
s'affiche sous Windows et Linux. Sous Android, où la connexion par le
navigateur n'a pas été éprouvée, il ne s'affiche que si la variable
`MMAIL_GOOGLE_ESSAI` est posée (n'importe quelle valeur non vide) ; un compte
Gmail déjà ajouté reste utilisable et se reconnecte normalement (constante
`APPLICATION_PUBLIEE` de `core/src/google.rs`).

### Lien de configuration

Un administrateur peut préparer un ou plusieurs comptes, mot de passe compris,
derrière une adresse HTTPS **à usage unique**, celle du service de M-Media
(`https://agent.mmedia.fr/mmail/<jeton>`) : MMail refuse tout autre lien, qui
pourrait détourner des mots de passe vers un serveur piégé. La personne la colle dans
« Comptes › Ajouter avec un lien de configuration… », sans rien saisir
d'autre ; les mots de passe vont au coffre du système sans être affichés.

Ce que MMail attend du serveur qui sert le lien :

- MMail l'interroge en **`POST`**, sans corps, avec `Accept: application/json`,
  et ne suit aucune redirection ;
- `200` : le document ci-dessous, que le serveur **détruit en le remettant** ;
  `404` ou `410` : lien inconnu, déjà utilisé ou expiré ;
- un `GET` — la même adresse ouverte dans un navigateur — ne doit pas le
  consommer ; le serveur peut y afficher le mode d'emploi.

```json
{
  "mmail": 1,
  "comptes": [
    { "adresse": "nom@exemple.fr", "hote": "mail.exemple.fr", "motDePasse": "…" },
    { "adresse": "nom@orange.fr", "hote": "imap.orange.fr", "hoteEnvoi": "smtp.orange.fr", "motDePasse": "…" },
    { "adresse": "nom@exemple.fr", "hote": "mail.exemple.fr", "visio": "https://visio.exemple.fr", "motDePasse": "…" }
  ]
}
```

`visio`, facultatif, est le service de visio du compte (0.7.0) : une adresse
`https://` sans paramètres ; absent, celui d'un compte déjà présent est
conservé ; vide, il est retiré. Une adresse refusée est signalée, le compte
est tout de même ajouté. `port`, facultatif, ne peut valoir que 993. `hoteEnvoi`, facultatif, désigne le
serveur d'envoi (port 465) ; absent, celui d'un compte déjà présent est
conservé, celui d'un compte nouveau est le serveur de lecture. Un compte incomplet est écarté, et
signalé ; les autres sont ajoutés. Comme pour une saisie à la main, un mot de
passe n'est confié au coffre qu'une fois accepté par le serveur.

### Sauvegarde de la configuration

MMail sauvegarde sa configuration hors du poste : les comptes et leurs mots de
passe, les noms et signatures avec leurs images, les dossiers favoris, masqués
ou repliés, les agendas affichés, l'apparence et les réglages. Restent sur le
poste la position de la fenêtre et les logiciels choisis pour les pièces
jointes. La sauvegarde se refait d'elle-même, chaque minute où la
configuration a changé ; « Réglages › Sauvegarder la configuration » la fait
sur-le-champ.

La sauvegarde automatique se coupe (0.8.0) : « Réglages › Sauvegarder la
configuration automatiquement », la case de l'installeur Windows, ou
`SauvegardeAutomatique` à 0 pour toute la machine (cf. « Serveur partagé »).
Coupée, MMail ne s'adresse plus de lui-même au service, pas même pour chercher
une sauvegarde à reprendre sur un poste neuf ; la sauvegarde et la
restauration par le menu restent possibles.

Elle est **chiffrée sur le poste**, par une clé tirée de l'adresse et du mot de
passe de chaque compte (PBKDF2-HMAC-SHA256, 600 000 tours) : chaque compte en
porte une copie (AES-256-GCM), que le service qui la range ne peut pas lire.
La copie d'un compte ne porte que **son** mot de passe : connaître celui d'une
boîte partagée ne donne pas ceux des autres comptes, qui sont redemandés à la
restauration.
D'où la restauration sans code à garder : sur un poste neuf, dès que le premier
compte est ajouté — à la main ou par un lien de configuration —, MMail propose
de reprendre la configuration sauvegardée. « Réglages › Restaurer une
configuration sauvegardée… » le fait à tout moment. Un changement de mot de
passe rend illisibles les copies antérieures ; la suivante se fait avec le
nouveau. Si les mots de passe ne sont pas gardés sur le poste, ils ne sont pas
sauvegardés non plus.

Chaque poste range sa copie sous son propre numéro : deux postes ne
s'écrasent pas, et la restauration propose le poste à reprendre.

Ce que MMail attend du service (`https://agent.mmedia.fr/mmail/sauvegardes`,
celui de M-Media) — `<identifiant>` : 64 chiffres hexadécimaux tirés de la
clé, qui n'en livrent rien ; `<poste>` : 32 chiffres hexadécimaux :

- `PUT <service>/<identifiant>/<poste>` : dépose une copie (16 Mo au plus) ;
- `GET <service>/<identifiant>` : `[{"poste", "date", "taille"}]`, la dernière
  copie de chaque poste, `date` en secondes depuis 1970 ;
- `GET <service>/<identifiant>/<poste>` : la dernière copie du poste.

Une copie : `MMS1`, 12 octets d'aléa, le document JSON chiffré et son sceau ;
l'identifiant est authentifié avec. Le module `sauvegarde` du noyau décrit le
document.

## Données sur le poste

Le serveur reste la référence : MMail garde sur le poste un **index** (dossiers,
en-têtes des messages, favoris, ordre des comptes, événements des agendas) et,
pour lire hors connexion, les **messages des 31 derniers jours**, entiers, en
fichiers `.eml` — ceux de 10 Mio au plus : un message plus gros, une grosse
pièce jointe le plus souvent, reste sur le serveur.
La boîte de réception et chaque dossier ouvert se préchargent en arrière-plan ;
au-delà de la fenêtre, un message est relu sur le serveur.

Le préchargement passe après ce que l'on demande : un message cliqué ou un
dossier ouvert l'interrompt entre deux messages, et il reprend ensuite. Un
message relu sur le serveur, et de plus de 512 Kio, s'affiche **sans ses
grosses pièces jointes** : MMail lit sa structure, puis ses en-têtes, ses
textes et ses images intégrées. La liste des pièces jointes est complète, avec
leur taille ; ouvrir ou enregistrer une pièce, répondre ou transférer relisent
le message entier. Sur Microsoft 365, qui transmet un message bien plus
lentement qu'un serveur Dovecot, l'affichage ne dépend plus de la taille des
pièces jointes (#179).

Un message en cours de rédaction est gardé sur le poste toutes les 10 secondes
et à la fermeture de MMail, et enregistré en brouillon sur le serveur 30
secondes après la première frappe, puis chaque minute tant qu'il change : le
brouillon paraît dans son dossier pendant la rédaction. Si MMail se ferme avant son envoi (mise à
jour, arrêt du poste), il est proposé à la reprise au démarrage suivant.
Pendant un enregistrement, un indicateur tourne à côté de « Enregistrement du
brouillon… ». « Envoyer » reste cliquable : le bouton passe à « Envoi en
attente… », et le message part dès la fin de l'enregistrement, même s'il
échoue. Le brouillon compte pour enregistré dès son dépôt sur le serveur ; le
retrait de sa version précédente vient ensuite, sans retenir la rédaction.
Les images du corps d'un brouillon repris, y compris celles d'un brouillon
préparé par un autre logiciel, repartent intégrées au message.

| | Windows | Linux |
|---|---|---|
| Profil (index, messages gardés, rédactions en cours, images des signatures) | `%APPDATA%\M-Media\MMail` | `~/.local/share/M-Media/MMail` |
| Réglages (comptes, signatures, apparence) | `HKCU\Software\M-Media\MMail` | `~/.config/M-Media/MMail.conf` |
| Mots de passe | Gestionnaire d'identification | Secret Service |

**Présentation au serveur.** Après la connexion, MMail se présente au serveur
IMAP qui l'accepte (commande `ID`, RFC 2971) : `name` (MMail), `version`, `os`
(Windows, Linux, Android), `os-version` (le système et sa version, tels
que Qt les nomme) et `x-poste` (le nom de l'ordinateur ; « Android » sur un
téléphone). Le serveur peut l'inscrire à son journal : c'est ce qui permet de
compter les postes où MMail fonctionne.

**Serveur partagé (RDS).** Ces réglages valent pour toute la machine, dans
`HKLM\Software\M-Media\MMail` (ou `/etc/xdg/M-Media/MMail.conf`), ou par
variable d'environnement :

| Valeur | Variable | Effet |
|---|---|---|
| `DossierProfil` | `MMAIL_DOSSIER_PROFIL` | emplacement du profil, variables développées — par exemple `D:\MMail\%USERNAME%`. Un profil itinérant ou redirigé partirait sur le réseau, où l'index SQLite se comporte mal. MMail réserve ce dossier à l'utilisateur, à SYSTEM et aux Administrateurs (droits sans héritage), et refuse de démarrer s'il ne peut pas le faire |
| `JoursCache` | `MMAIL_JOURS_CACHE` | jours de messages gardés sur le poste (31 par défaut ; 0 : aucun) |
| `TailleCache` | `MMAIL_TAILLE_CACHE` | taille, en Mio, au-delà de laquelle un message n'est pas gardé sur le poste (10 par défaut ; 0 : sans plafond) |
| `AvisVersion` | `MMAIL_AVIS_VERSION` | 0 : ne pas chercher les nouvelles versions (parc dont l'administrateur déploie les mises à jour). Posée aussi par l'installation pour tous les utilisateurs, case « Rechercher les nouvelles versions » décochée (0.8.0) |
| `SauvegardeAutomatique` | `MMAIL_SAUVEGARDE_AUTOMATIQUE` | 0 : pas de sauvegarde automatique de la configuration (0.8.0) ; la sauvegarde et la restauration par le menu restent possibles. Posée aussi par l'installation pour tous les utilisateurs, case de la sauvegarde décochée |
| `Rendu` | `MMAIL_RENDU` | `logiciel` ou `materiel` : impose le moteur de rendu de l'interface. Sans ce réglage (0.6.9), MMail choisit seul : sur une machine sans carte graphique — serveur RDS, machine virtuelle —, Direct3D retomberait sur WARP, le rendu logiciel de Windows, trois à quatre fois plus coûteux en processeur que le moteur logiciel de Qt Quick, que MMail prend alors. `QT_QUICK_BACKEND`, s'il est posé, l'emporte. « À propos » indique « rendu logiciel » |

Un seul MMail s'ouvre par profil : un second lancement ramène au premier plan
la fenêtre déjà ouverte, puis s'arrête.

La fenêtre retrouve sa position, sa taille et son état agrandi. Une position
tombée hors de tout écran (écran débranché, autre bureau) est remise au centre
de l'écran principal au démarrage ; à tout moment, le clic droit sur l'icône de
MMail dans la barre des tâches propose **« Ramener la fenêtre »** (`mmail
--ramener`).

MMail signale une nouvelle version par un bandeau, après avoir demandé à
l'API de GitHub la dernière publication du dépôt — au démarrage, puis une fois
par jour. Rien d'autre n'est envoyé. « Réglages › Rechercher les nouvelles
versions » la coupe pour l'utilisateur (0.8.0), la case de l'installeur
Windows ou `AvisVersion` à 0 pour toute la machine.

**Mise à jour assistée.** Le bandeau propose de l'installer **maintenant**, **à
la fermeture** de MMail, ou **jamais** :

- *Maintenant* : le paquet se télécharge, son empreinte est contrôlée contre le
  fichier `SHA256SUMS` de la publication — lui-même signé par MMEDIA (Ed25519,
  `SHA256SUMS-<version>.txt.sig`, clé hors de GitHub, partie publique compilée
  dans MMail ; sans signature valide, rien n'est téléchargé) —, puis le bandeau invite à
  **redémarrer MMail** — un clic : MMail se ferme, la mise à jour s'installe
  sans question et MMail se rouvre. Sans ce clic, elle s'installe à la
  fermeture.
- *À la fermeture* : même téléchargement, en silence ; l'installation suit la
  fermeture de MMail. Pas pendant un arrêt ou une déconnexion de la session :
  elle attend alors la fermeture suivante.
- *Jamais* : cette version n'est plus proposée ; son lien reste dans « À propos
  de MMail ». Une version plus récente se propose de nouveau.

Sous Windows, l'installeur est lancé sans question (`/VERYSILENT`, ou
`/SILENT` avec sa barre d'avancement quand MMail doit se rouvrir) et attend la
fin de MMail avant de remplacer ses fichiers. Une installation pour tous les
utilisateurs (dans Program Files) demande l'autorisation d'un administrateur :
elle n'est proposée qu'à un compte qui peut la donner — sinon, comme sous
Android ou pour un programme compilé sur place, le bandeau ouvre la page de la
version. En AppImage, le fichier est remplacé sur place, sous son nom : ses
raccourcis restent bons. Les rédactions ouvertes au redémarrage sont gardées et
reproposées.

## Installation sous Windows

L'installeur (`MMail-<version>-setup.exe`) s'installe pour la personne qui le
lance, sans droits d'administrateur, ou pour tous les utilisateurs de
l'ordinateur. Il présente la licence, puis la [politique de
confidentialité](CONFIDENTIALITE.md), puis le dossier d'installation et les
tâches : raccourci sur le Bureau, et les deux connexions automatiques,
cochées par défaut — « Sauvegarder automatiquement la configuration chez
M-Media » et « Rechercher les nouvelles versions de MMail auprès de GitHub ».
Décochées pour tous les utilisateurs, elles sont coupées pour la machine
(`SauvegardeAutomatique`, `AvisVersion`) ; pour une seule personne, ses
réglages de MMail passent à faux, et elle peut les rallumer dans le menu
« Réglages ». Une mise à jour garde les choix de l'installation précédente.

Déploiement sans question : `MMail-<version>-setup.exe /VERYSILENT /ALLUSERS`
(ou `/CURRENTUSER`), et `/MERGETASKS="!sauvegardeauto,!versions"` pour
décocher les deux connexions automatiques.

Désinstallation : Paramètres de Windows › Applications › MMail, ou
`unins000.exe` dans le dossier d'installation (`/VERYSILENT` pour la faire sans
question). Elle retire le programme, ses raccourcis et ce qu'il a déclaré à
Windows ; le profil et les réglages restent sur le poste (cf. « Données sur le
poste »).

## Limites connues

- Connexion en **IMAPS (port 993)** et envoi en **SMTP sur TLS (port 465)**
  seulement ; pas de STARTTLS. OAuth2 pour les seuls comptes Microsoft et
  Google (cf. plus haut) ; les autres comptes se connectent par mot de passe.
- Le rendu HTML est celui du texte riche de Qt : pas de mise en page par
  feuille de style élaborée. Les tableaux de mise en page à une colonne des
  lettres d'information sont ramenés à des blocs, et une image plus large que
  la colonne est réduite ; les images SVG ne s'affichent pas. Sous un fond
  coloré, l'interligne imposé par l'expéditeur est retiré (0.6.25 : Qt le
  laissait hors du fond, en bandes blanches), et les retraits intérieurs
  (`padding`) des encadrés sont perdus : le texte y touche les bords. Dans un
  tableau à plusieurs colonnes, la largeur d'une cellule fusionnée est ignorée :
  Qt la reportait sur les colonnes qu'elle couvre, au mépris des largeurs des
  autres lignes. Qt ne dessine pas la bordure d'une cellule : un tableau collé
  d'Excel ou de Word, dont les cellules sont bordées, reçoit une bordure de
  tableau d'un pixel, de la couleur des leurs, et ses colonnes se règlent sur
  leur texte plutôt que sur leurs largeurs fixes, qui coupaient les mots en
  deux (0.6.37) ; ses cellules gardent leurs retraits intérieurs, que Qt ne lit
  qu'en pixels, sauf sous un fond de case ou de ligne, que Qt Quick ne peint que
  sous le texte (0.7.3).
- Sous Android, une pièce jointe s'enregistre par la fenêtre d'enregistrement
  du système (Téléchargements, stockage du téléphone…) depuis la 0.7.5 ; un
  programme (APK) ne s'ouvre pas depuis MMail : il s'enregistre, puis s'installe
  depuis l'application Fichiers.
- Hors connexion, un message ouvert reste non lu sur le serveur ; pas de
  filtres.
- Agenda : une écriture exige la connexion ; les rappels
  ne s'affichent que MMail ouvert (pas de notification du système, ni sous
  Android en arrière-plan). Les tâches (VTODO) ne s'affichent pas.
- L'envoi se fait sur le port 465 seulement (TLS d'emblée), avec les
  identifiants de la lecture ; pas de soumission en STARTTLS sur le port 587.
- Sous Android, les autorités de certification sont celles de Mozilla,
  embarquées dans l'application — et non celles du téléphone.

## Construction

```sh
cmake -S . -B _build -DCMAKE_BUILD_TYPE=Release
cmake --build _build
QT_QPA_PLATFORM=offscreen _build/mmail --smoke
```

Qt 6.4 au minimum, Rust stable, `libsecret-1-dev` sous Linux. Les paquets —
installeur Windows, AppImage, APK — sont produits par l'intégration continue
(`.github/workflows/socle.yml`). L'APK publié est signé à part, par la clé de MMEDIA
(empreinte du certificat `D4:97:9E:5F…:D7:75` depuis la 0.5.17 ; les versions
précédentes portaient une clé d'essai : passer de l'une à l'autre demande de
désinstaller MMail une fois).

**Windows Server 2016** (0.6.39). Qt 6.8 vise Windows 10 1809 et au-delà ; sur
Windows Server 2016 (build 14393), MMail ne démarrait pas (« point d'entrée
introuvable »). Il n'y manque que deux fonctions importées par Qt :
`SetThreadDescription` (dans `KERNELBASE` seulement en 1607) et
`UiaRaiseNotificationEvent` (Windows 10 1709). À la fabrication du paquet,
`build/cales-server2016.py` les fait passer par deux petites DLL posées à côté
de `MMail.exe` — `MMKRNL32.dll`, que des renvois, et `MMUIACORE.dll`, qui
appelle la vraie fonction si le système l'a et ne fait rien sinon — en
changeant, dans `Qt6Core.dll` et `platforms/qwindows.dll`, le seul nom de la
DLL importée. Un seul paquet pour tous les Windows.

**Ni macOS ni iOS.** Les systèmes d'Apple ne sont pas des cibles de MMail, et
leur prise en charge est retirée du code et de l'intégration continue depuis le
02/11/2026 : la distribution par l'App Store est incompatible avec la licence
GPL, et une distribution hors de l'App Store passe par une démarche lourde et
payante (signature et notarisation par un compte de développeur Apple).

L'interface est en QML, dans `core/qml/` : `Main.qml` porte la fenêtre, ses
réglages, ses raccourcis et ses actions ; chaque élément a son fichier — les trois
volets (`VoletArborescence.qml`, `VoletListe.qml`, `VoletLecture.qml`), la
rédaction (`Redaction.qml`), les lignes de la liste et de l'arborescence, les
dialogues et menus, les réactions aux signaux du noyau (`ReactionsNoyau.qml`),
l'agenda (`Agenda.qml`). Les scénarios d'essai de `Scenarios.qml` pilotent
l'interface sans écran contre une boîte d'essai, chaque étape tracée sur la
console : `MMAIL_HOTE`, `MMAIL_UTILISATEUR`, `MMAIL_MOTDEPASSE` (et
`MMAIL_UTILISATEUR2`, `MMAIL_MOTDEPASSE2` pour un second compte),
`MMAIL_SCENARIO` (`aller-retour`, `glisser`, `recherche`, `accessibilite`…),
`MMAIL_PROFIL` pour un profil jetable.

Épreuves contre un vrai serveur, ignorées par défaut (identifiants fournis par
l'environnement, cf. `core/src/essais_serveur.rs`) :

```sh
cargo test --manifest-path core/Cargo.toml -- --ignored --test-threads=1
```

L'intégration continue les passe sous Linux contre un Dovecot monté pour
l'occasion — deux comptes jetables, certificat signé par une autorité d'essai
posée dans le magasin du système —, hors envoi SMTP, agenda et carnet d’adresses.

Épreuves de l'interface : des composants de `core/qml` éprouvés seuls, sans
serveur ni noyau (`core/essais-qml/tst_*.qml` ; les noms qu'ils empruntent à
`Main.qml` y sont posés). L'intégration continue les passe sous Linux :

```sh
QT_QPA_PLATFORM=offscreen qmltestrunner -input core/essais-qml -import core/essais-qml/modules
```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

Les fichiers Windows de MMail sont signés par le certificat de SignPath
Foundation : `MMail.exe`, les fournisseurs MAPI `MMailMAPI32.dll` et
`MMailMAPI64.dll`, et l'installeur `MMail-<version>-setup.exe`. Ils sont
construits par l'intégration continue de ce dépôt (GitHub Actions,
`.github/workflows/socle.yml`), à partir du code source publié ici ; aucun
fichier construit ailleurs n'est signé. Chacun porte le nom de produit
« MMail » et le numéro de la version. Les bibliothèques d'autres éditeurs
livrées avec MMail (Qt, runtime Visual C++ de Microsoft) ne sont pas signées
par ce certificat. Chaque version est **approuvée à la main** par un
approbateur avant d'être signée, puis publiée sur la [page des
versions](https://github.com/mmedia-fr/mmail/releases).

Rôles (*roles*) :

- **Committers and reviewers** (auteurs et relecteurs) :
  [madmanu47](https://github.com/madmanu47), mainteneur, seul compte à pouvoir
  écrire dans le dépôt. Toute contribution extérieure passe par une demande de
  fusion (*pull request*), relue par lui avant d'être fusionnée.
- **Approvers** (approbateurs) : [madmanu47](https://github.com/madmanu47).

**Privacy policy** (politique de confidentialité) :
[CONFIDENTIALITE.md](CONFIDENTIALITE.md), affichée par l'installeur. Elle
décrit les deux connexions que MMail ouvre de lui-même — sauvegarde chiffrée de
la configuration chez M-Media, recherche des nouvelles versions auprès de
GitHub —, qui se coupent à l'installation et dans les réglages, et renvoie aux
déclarations de confidentialité de GitHub, de Microsoft et de Google pour les
comptes que l'utilisateur y ajoute.

## Licence

GNU General Public License version 3 ou ultérieure — texte intégral dans
[`LICENSE`](LICENSE).
