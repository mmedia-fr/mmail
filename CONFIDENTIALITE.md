# Politique de confidentialité de MMail

MMail est un client de messagerie libre (GNU GPL version 3), publié par M-Media (SAS M-Media, France). Ce document dit quelles données MMail envoie sur le réseau, à qui, quand, et comment l'en empêcher. Il vaut à partir de la version 0.8.0, sous Windows, Linux et Android. L'installeur Windows l'affiche avant l'installation.

# En bref

- MMail n'envoie ni statistiques d'utilisation, ni rapports de plantage, ni publicité, et ne contient aucun traceur.
- Il se connecte aux serveurs que vous avez configurés : votre messagerie, et Microsoft ou Google si vous y ajoutez un compte.
- De lui-même, il ouvre deux connexions, activées par défaut, que vous pouvez couper à l'installation ou dans ses réglages : la sauvegarde automatique de la configuration chez M-Media, chiffrée sur votre poste et illisible pour M-Media, et la recherche des nouvelles versions auprès de GitHub.

# 1. Les deux connexions automatiques

## 1.1 Sauvegarde automatique de la configuration

Destinataire : le service de sauvegarde de M-Media, https://agent.mmedia.fr/mmail/sauvegardes, hébergé par M-Media en France.

Quand : chaque minute où la configuration a changé ; rien ne part si rien n'a changé. Sur un poste neuf, à la connexion du premier compte, MMail demande aussi au service les sauvegardes de ce compte, pour proposer de les reprendre.

Ce qui part :

- Une copie de la configuration, chiffrée sur le poste avant l'envoi (AES-256-GCM, par une clé tirée de l'adresse et du mot de passe du compte par PBKDF2-HMAC-SHA256, 600 000 tours). Elle contient les comptes (adresses, serveurs, identifiants de connexion), le mot de passe du seul compte qui la chiffre s'il est mémorisé sur le poste, les noms et signatures avec leurs images, les dossiers favoris ou masqués, les agendas affichés, les filtres du courrier, les réglages de l'interface et le nom de l'ordinateur. Les comptes Microsoft et Google y figurent sans mot de passe ni jeton. M-Media ne reçoit ni la clé ni le mot de passe : il ne peut pas lire la copie.
- En clair, dans l'adresse de la demande, pour ranger la copie : un identifiant tiré de la clé par HMAC-SHA256 (64 chiffres hexadécimaux, qui ne permettent de retrouver ni l'adresse, ni le mot de passe, ni la clé) et un numéro de poste tiré au hasard.
- Comme pour toute connexion : l'adresse IP du poste, et la mention « MMail » suivie de sa version (en-tête User-Agent).

Conservation : le service garde les dix dernières copies de chaque poste. Le serveur web qui le porte tient un journal des accès : date et heure, adresse IP, méthode et adresse complète de la demande (donc l'identifiant et le numéro de poste), code de réponse, taille de la réponse et en-tête User-Agent (« MMail » et sa version). Ce journal est conservé 14 jours. Le service note en outre ses propres erreurs dans le journal du système, avec le seul début de l'identifiant ; ces notes sont gardées tant que la place le permet.

Pour la couper :

- dans MMail : menu Réglages, décocher « Sauvegarder la configuration automatiquement » ;
- à l'installation sous Windows : décocher « Sauvegarder automatiquement la configuration chez M-Media ». Pour une installation destinée à tous les utilisateurs, la coupure vaut pour toute la machine. Installation silencieuse : /MERGETASKS="!sauvegardeauto" ;
- pour toute une machine : la valeur SauvegardeAutomatique à 0 dans HKLM\Software\M-Media\MMail (sous Linux, dans /etc/xdg/M-Media/MMail.conf), ou la variable d'environnement MMAIL_SAUVEGARDE_AUTOMATIQUE à 0.

Coupée, MMail ne s'adresse plus de lui-même au service. Les commandes « Sauvegarder la configuration » et « Restaurer une configuration sauvegardée… » du menu Réglages restent disponibles : elles n'envoient rien tant que vous ne les choisissez pas.

## 1.2 Recherche des nouvelles versions

Destinataire : GitHub (GitHub, Inc.), qui héberge le projet : https://api.github.com/repos/mmedia-fr/mmail/releases/latest. Déclaration de confidentialité de GitHub : https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement

Quand : un quart de minute après le démarrage, puis une fois par jour.

Ce qui part : une demande du numéro de la dernière version publiée, sans aucune donnée vous concernant. GitHub voit l'adresse IP du poste et la version de MMail.

Si une version plus récente existe, MMail la signale par un bandeau. Le paquet n'est téléchargé, depuis github.com, que si vous choisissez de l'installer ; ce choix est retenu pour cette version, et un téléchargement interrompu reprend au démarrage suivant. Son empreinte est contrôlée avant toute installation.

Pour la couper :

- dans MMail : menu Réglages, décocher « Rechercher les nouvelles versions » ;
- à l'installation sous Windows : décocher « Rechercher les nouvelles versions de MMail auprès de GitHub ». Pour une installation destinée à tous les utilisateurs, la coupure vaut pour toute la machine. Installation silencieuse : /MERGETASKS="!versions" ;
- pour toute une machine : la valeur AvisVersion à 0 dans HKLM\Software\M-Media\MMail (sous Linux, dans /etc/xdg/M-Media/MMail.conf), ou la variable d'environnement MMAIL_AVIS_VERSION à 0.

# 2. Les connexions que vous demandez

Les connexions suivantes vont vers des systèmes que vous avez choisis, ou partent d'un geste de votre part.

- Votre serveur de messagerie (IMAP sur le port 993, envoi SMTP sur le port 465), toujours chiffré par TLS : identifiants, messages lus, envoyés ou déplacés. Après la connexion, MMail se présente au serveur IMAP (commande ID) : nom et version de MMail, système d'exploitation et sa version, nom de l'ordinateur.
- Les agendas et carnets d'adresses de ce même serveur (CalDAV, CardDAV), en HTTPS.
- La réponse automatique d'absence de ce même serveur (ManageSieve sur le port 4190, chiffré par TLS avant toute authentification), seulement quand vous ouvrez « Réponse automatique d'absence… » : identifiants, texte, période et adresses que vous y réglez.
- Comptes Microsoft 365 et Outlook.com : connexion chez Microsoft (login.microsoftonline.com), puis courrier, agendas, contacts et réponse automatique d'absence par outlook.office365.com, outlook.office.com et graph.microsoft.com. Déclaration de confidentialité de Microsoft : https://privacy.microsoft.com/fr-fr/privacystatement
- Comptes Google (Gmail) : connexion chez Google (accounts.google.com, oauth2.googleapis.com), puis courrier par imap.gmail.com et smtp.gmail.com ; au retrait du compte, MMail révoque son autorisation chez Google. Règles de confidentialité de Google : https://policies.google.com/privacy
- Configuration automatique d'un compte : à l'ajout, MMail demande la configuration que publie le domaine de l'adresse saisie (https://autoconfig.<domaine>/mail/config-v1.1.xml, puis https://<domaine>/.well-known/autoconfig/mail/config-v1.1.xml), l'adresse en paramètre. Aucun annuaire central n'est interrogé.
- Lien de configuration : un lien https://agent.mmedia.fr/mmail/… reçu de votre administrateur est lu chez M-Media quand vous le saisissez ; il ne sert qu'une fois.
- Images distantes d'un message : téléchargées seulement à votre demande (« Télécharger les images »), ou d'office pour les expéditeurs que vous avez déclarés de confiance. Le serveur qui les sert apprend que le message a été ouvert, avec l'adresse IP du poste et la version de MMail.
- Désabonnement en un clic : après votre confirmation, une demande part à l'adresse que donne l'expéditeur.
- Visio : quand vous ouvrez une réunion que vous organisez, MMail demande le lien d'organisateur au service de visio réglé pour le compte (pour une boîte hébergée par M-Media, celui de M-Media), avec les identifiants de la boîte, en HTTPS. Les autres réunions s'ouvrent dans le navigateur.
- Signature importée : les images distantes qu'elle désigne sont téléchargées au moment de l'import.
- Liens : un lien cliqué (dans un message, le lieu d'un événement sur OpenStreetMap, la page d'une version) s'ouvre dans votre navigateur.
- Messages envoyés : ils portent la mention « MMail » et sa version (en-tête User-Agent).

Deux opérations techniques, sans donnée vous concernant :

- une fois par lancement, MMail cherche dans le DNS les adresses du serveur de chaque compte et celles de mail.mmedia.fr, pour reconnaître une boîte hébergée par M-Media et lui proposer le service de visio de M-Media ;
- en vérifiant le certificat d'un serveur, le système (Windows, Linux) peut consulter les listes de révocation de l'autorité qui l'a émis.

# 3. Ce qui reste sur le poste

- Le profil (index, messages des 31 derniers jours, rédactions en cours, images des signatures) : %APPDATA%\M-Media\MMail sous Windows, ~/.local/share/M-Media/MMail sous Linux, le stockage privé de l'application sous Android.
- Les réglages : HKCU\Software\M-Media\MMail sous Windows, ~/.config/M-Media/MMail.conf sous Linux.
- Les mots de passe et jetons de connexion : le Gestionnaire d'identification de Windows, le Secret Service sous Linux, le magasin de clés d'Android.

La désinstallation retire le programme et laisse le profil et les réglages, pour une réinstallation ; supprimez ces dossiers et cette clé pour tout effacer.

# 4. Suivi de ce document

Ce document est tenu, avec son historique, dans le dépôt du projet : https://github.com/mmedia-fr/mmail/blob/main/CONFIDENTIALITE.md. Questions et signalements : https://github.com/mmedia-fr/mmail/issues

# Privacy policy (English summary)

MMail is a free email client (GNU GPL version 3) published by M-Media (France). This summary of the French text above applies from version 0.8.0 on Windows, Linux and Android.

- MMail sends no usage statistics, no crash reports and no advertising, and contains no tracker.
- It connects to the servers you configure: your mail server (IMAP, SMTP, CalDAV, CardDAV, over TLS), and Microsoft or Google if you add such an account. When connecting, it identifies itself to the IMAP server (ID command: program name and version, operating system, computer name).
- On its own, it opens two connections, both enabled by default and both optional:
  - Configuration backup to M-Media (https://agent.mmedia.fr/mmail/sauvegardes, hosted by M-Media in France), every minute in which the configuration changed, and once on a new computer to offer restoring an existing backup. The backup is encrypted on the computer (AES-256-GCM, key derived from the account address and password with PBKDF2-HMAC-SHA256, 600,000 iterations): M-Media can neither read it nor obtain the key. The backup is stored under an identifier derived from the key with HMAC-SHA256, from which neither the address nor the password can be recovered, and a random computer number. The service keeps the last ten copies per computer. The web server's access log (date and time, IP address, method and full request path including the identifier and computer number, status code, response size, User-Agent with the MMail version) is kept for 14 days; the service's own error messages, with only the beginning of the identifier, are kept in the system log as long as space allows.
  - Update check with GitHub (https://api.github.com/repos/mmedia-fr/mmail/releases/latest), 15 seconds after start-up and then once a day; no personal data is sent. A new version is downloaded from github.com only if you choose to install it.
- To turn them off: uncheck them in the Windows installer (silent installation: /MERGETASKS="!sauvegardeauto,!versions"), or in MMail's Réglages menu (« Sauvegarder la configuration automatiquement », « Rechercher les nouvelles versions »), or for a whole machine with the values SauvegardeAutomatique and AvisVersion set to 0 in HKLM\Software\M-Media\MMail. When turned off, nothing is sent to these services unless you explicitly ask MMail to back up or restore the configuration.
- Remote images, one-click unsubscribe, video meetings and links are only requested by you; automatic account configuration queries the domain of the address you enter.
- Third-party privacy statements: GitHub https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement, Microsoft https://privacy.microsoft.com/privacystatement, Google https://policies.google.com/privacy
