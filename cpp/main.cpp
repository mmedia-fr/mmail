// SPDX-License-Identifier: GPL-3.0-or-later
// Q_OS_ANDROID n’est pas encore défini ici, avant les en-têtes de Qt.
#ifdef __ANDROID__
#include <QtWebView/QtWebView>
#endif
#include <cstddef>
#include <QtCore/QCoreApplication>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDir>
#include <QtCore/QFile>
#include <QtCore/QFileInfo>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QLockFile>
#include <QtCore/QRegularExpression>
#include <QtCore/QSettings>
#include <QtCore/QStandardPaths>
#include <QtCore/QString>
#include <QtCore/QStringList>
#include <QtCore/QSysInfo>
#include <QtCore/QTimer>
#include <QtCore/QTranslator>
#include <QtCore/QUrl>
#include <QtCore/QVariant>
#include <QtCore/QVariantMap>
#include <QtGui/QColor>
#include <QtGui/QFont>
#include <QtGui/QGuiApplication>
#ifdef MMAIL_IMPRESSION
#include <QtWidgets/QApplication>
#endif
#include <QtGui/QIcon>
#if QT_CONFIG(opengl)
#  include <QtGui/QOffscreenSurface>
#  include <QtGui/QOpenGLContext>
#  include <QtGui/QSurfaceFormat>
#endif
#if QT_CONFIG(sessionmanager)
#  include <QtGui/QSessionManager>
#endif
#include <QtNetwork/QLocalServer>
#include <QtNetwork/QLocalSocket>
#include <QtQml/QQmlApplicationEngine>
#include <QtQml/QQmlContext>
#include <QtQuickControls2/QQuickStyle>
#include <QtQuick/QQuickWindow>
#include <QtQml/qqml.h>

#include "coffre.h"
#include "fenetre.h"
#include "installeur.h"
#include "lanceur.h"
#include "messagerie.h"
#include "pastille.h"

// Traductions françaises de Qt, embarquées (cf. CMakeLists.txt).
struct TraductionQt { const unsigned char* donnees; std::size_t taille; };
extern const TraductionQt traductionsQt[];
extern const std::size_t nombreTraductionsQt;
#include "impression.h"
#include "notifieur.h"
#include "presse_papier.h"
#include "correcteur.h"
#include "releve.h"
#include "connexion_android.h"
#include "personnalisation.h"
#include "mise_en_forme.h"
#include "rendu_complet.h"
#include "essai.h"

#ifdef Q_OS_WIN
#  include <windows.h>  // GetCommandLineW / CommandLineToArgvW
#  include <shellapi.h>
#  include <aclapi.h>   // droits du profil imposé (reserverProfil)
#  include <dxgi.h>     // cartes graphiques de la machine (choisirRendu)
#  include <dwrite_3.h> // IDWriteFactory6 (choisirMoteurPolices)
#endif

#include <cstdio>

/// Arguments du programme, en Unicode et sans perte.
///
/// Sous Windows, `argv` est encodé dans la page de code ANSI : la seule source
/// fiable est la ligne de commande native. Leçon prise sur MMdedit.
static QStringList argumentsUnicode()
{
#ifdef Q_OS_WIN
  int nombre = 0;
  LPWSTR* natifs = CommandLineToArgvW(GetCommandLineW(), &nombre);
  if (!natifs)
    return QCoreApplication::arguments();
  QStringList liste;
  liste.reserve(nombre);
  for (int i = 0; i < nombre; ++i)
    liste.append(QString::fromWCharArray(natifs[i]));
  LocalFree(natifs);
  return liste;
#else
  return QCoreApplication::arguments();
#endif
}

/// Fichier d'un message préparé par un autre logiciel : seulement celui que la
/// DLL MAPI écrit dans son dossier de travail
/// (…\MMail\mapi\envoi-…\message.json, cf. mapi/mmail_mapi.c). MMail l'efface
/// une fois lu — c'est le signe qu'attend la DLL — et ne doit pas pouvoir
/// effacer autre chose sur la foi d'un argument.
static bool fichierDeRedaction(const QString& chemin)
{
  const QFileInfo info(QFileInfo(chemin).canonicalFilePath());
  if (!info.isFile() || info.fileName() != QStringLiteral("message.json"))
    return false;
  QDir envoi = info.dir();
  if (!envoi.dirName().startsWith(QStringLiteral("envoi-")) || !envoi.cdUp()
      || envoi.dirName().compare(QStringLiteral("mapi"), Qt::CaseInsensitive) != 0 || !envoi.cdUp())
    return false;
  return envoi.dirName().compare(QStringLiteral("MMail"), Qt::CaseInsensitive) == 0;
}

/// Rédaction demandée de l'extérieur — `rediger` : message préparé par un
/// autre logiciel (MAPI, « Envoyer vers › Destinataire ») ; `mailto` : lien
/// « mailto: » dont MMail est le gestionnaire. Une rédaction remplie s'ouvre,
/// que la personne relit et envoie : rien ne part sans elle.
static void redigerDemande(QQmlApplicationEngine& engine, const QString& genre, const QString& valeur)
{
  if (engine.rootObjects().isEmpty())
    return;
  QObject* racine = engine.rootObjects().first();
  if (genre == QStringLiteral("mailto")) {
    if (valeur.startsWith(QStringLiteral("mailto:"), Qt::CaseInsensitive))
      QMetaObject::invokeMethod(racine, "ouvrirLien", Q_ARG(QVariant, valeur));
    return;
  }
  if (genre != QStringLiteral("rediger") || !fichierDeRedaction(valeur)) {
    std::fprintf(stderr, "MMail : message préparé ignoré (%s)\n", valeur.toLocal8Bit().constData());
    return;
  }
  QFile fichier(valeur);
  if (!fichier.open(QIODevice::ReadOnly))
    return;
  const QString json = QString::fromUtf8(fichier.readAll());
  fichier.close();
  QVariant ouverte;
  QMetaObject::invokeMethod(racine, "redigerExterne", Q_RETURN_ARG(QVariant, ouverte), Q_ARG(QVariant, json));
  QFile::remove(valeur);
}

/// Réglage de la machine, pour un serveur partagé (RDS) : la variable
/// d'environnement l'emporte, puis la base de registre de la machine
/// (HKLM\Software\M-Media\MMail sous Windows, /etc/xdg/M-Media/MMail.conf
/// ailleurs). Vide s'il n'y en a pas.
static QString reglageMachine(const char* variable, const QString& cle)
{
  const QString valeur = qEnvironmentVariable(variable);
  if (!valeur.isEmpty())
    return valeur;
  QSettings machine(QSettings::NativeFormat, QSettings::SystemScope, QCoreApplication::organizationName(),
                    QCoreApplication::applicationName());
  return machine.value(cle).toString().trimmed();
}

/// Personnalisation (0.8.6) : le dossier des paramètres d'une organisation —
/// nom du logiciel, icône, logo, couleurs. Le réglage du poste
/// `Personnalisation` (ou `MMAIL_PERSONNALISATION`) le désigne, un partage
/// réseau pour tout un parc ; sinon, `personnalisation` à côté du programme
/// (de l'AppImage sous Linux : le programme, lui, est dans son image montée) ;
/// sinon, celui importé dans le profil `index` (Android, cf.
/// personnalisation.h). `origine` reçoit « poste » ou « profil ». Vide s'il
/// n'y en a pas.
static QString dossierPersonnalisation(const QString& index, QString* origine)
{
  QString dossier = reglageMachine("MMAIL_PERSONNALISATION", QStringLiteral("Personnalisation"));
  if (dossier.isEmpty()) {
    const QString appimage = qEnvironmentVariable("APPIMAGE");
    const QString base = appimage.isEmpty() ? QCoreApplication::applicationDirPath() : QFileInfo(appimage).absolutePath();
    dossier = QDir(base).filePath(QStringLiteral("personnalisation"));
  }
  *origine = QStringLiteral("poste");
  QFileInfo info(dossier);
  if (!info.isDir()) {
    *origine = QStringLiteral("profil");
    info = QFileInfo(Personnalisation::dossierDuProfil(index));
  }
  return info.isDir() ? info.absoluteFilePath() : QString();
}

/// Icône des fenêtres et de la barre des tâches fournie par l'organisation :
/// `icone.ico`, `icone.png` ou `icone.svg`, d'1 Mio au plus. Rend son chemin,
/// vide si aucune ne convient.
static QString poserIconePersonnalisee(const QString& dossier)
{
  for (const QString& nom : {QStringLiteral("icone.ico"), QStringLiteral("icone.png"), QStringLiteral("icone.svg")}) {
    const QFileInfo info(QDir(dossier).filePath(nom));
    if (!info.isFile())
      continue;
    const QIcon icone(info.absoluteFilePath());
    if (info.size() > 1024 * 1024 || icone.pixmap(32, 32).isNull()) {
      qWarning("personnalisation : icône %s écartée (illisible, ou plus d'1 Mio)", qUtf8Printable(nom));
      continue;
    }
    QGuiApplication::setWindowIcon(icone);
    return info.absoluteFilePath();
  }
  return QString();
}

/// Vrai si la machine n'a aucune carte graphique : Direct3D n'y trouve que
/// des adaptateurs logiciels ou de Microsoft (« Microsoft Basic Render
/// Driver », « Remote Display Adapter » d'une session RDS).
static bool sansCarteGraphique()
{
#ifdef Q_OS_WIN
  IDXGIFactory1* fabrique = nullptr;
  if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(&fabrique))))
    return false;
  bool materiel = false;
  IDXGIAdapter1* adaptateur = nullptr;
  for (UINT i = 0; !materiel && fabrique->EnumAdapters1(i, &adaptateur) != DXGI_ERROR_NOT_FOUND; ++i) {
    DXGI_ADAPTER_DESC1 description;
    if (SUCCEEDED(adaptateur->GetDesc1(&description)))
      materiel = !(description.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) && description.VendorId != 0x1414;
    adaptateur->Release();
  }
  fabrique->Release();
  return !materiel;
#else
  return false;
#endif
}

/// Rendu de l'interface. Sans carte graphique (serveur RDS, machine
/// virtuelle), Qt Quick passe par Direct3D 11, qui retombe sur WARP, le rendu
/// logiciel de Windows : trois à quatre fois plus de processeur que le moteur
/// logiciel de Qt Quick, mesuré sur un serveur RDS les 19 et 20/10/2026. MMail
/// prend alors ce dernier. « Rendu » (« logiciel » ou « materiel ») impose le
/// choix pour la machine ; QT_QUICK_BACKEND, s'il est posé, l'emporte sur tout.
///
/// Carte graphique en panne : sur un bureau Linux, Qt Quick prend
/// OpenGL, et si la carte le refuse, il ferme MMail sans un mot (« Failed to
/// initialize graphics backend for OpenGL »). MMail l'essaie donc avant la
/// première fenêtre (cf. openGlEnPanne) ; en cas de refus, il passe au moteur
/// logiciel, même sous « Rendu » à « materiel » — sans quoi il ne démarrerait
/// pas —, et `secours` reçoit le motif que l'interface affiche (cf.
/// motifSecours). Vrai si le rendu est logiciel.
static bool openGlEnPanne();
static QVariantMap motifSecours();
static bool choisirRendu(QVariantMap* secours)
{
  const QByteArray impose = qgetenv("QT_QUICK_BACKEND");
  if (!impose.isEmpty())
    return impose == "software";
  const QString reglage = reglageMachine("MMAIL_RENDU", QStringLiteral("Rendu")).toLower();
  const bool materiel = reglage == QStringLiteral("materiel") || reglage == QStringLiteral("matériel");
  const bool logiciel = reglage == QStringLiteral("logiciel") || (!materiel && sansCarteGraphique());
  if (logiciel) {
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    return true;
  }
  // MMAIL_RENDU_SECOURS=1 (essais) : comme si la carte refusait OpenGL, pour
  // voir le bandeau sans carte en panne.
  if (qgetenv("MMAIL_RENDU_SECOURS") != "1" && !openGlEnPanne())
    return false;
  QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
  *secours = motifSecours();
  qWarning("rendu : la carte graphique refuse OpenGL, MMail passe au moteur logiciel (motif : %s)",
           qUtf8Printable(secours->value(QStringLiteral("motif")).toString()));
  return true;
}

/// Vrai si la carte graphique refuse OpenGL. L'essai est celui que fait Qt
/// Quick avant d'afficher sa première fenêtre (QRhiGles2) : un contexte créé
/// au format par défaut, puis rendu courant sur une surface hors écran. Fait
/// seulement sur un bureau réel (xcb, wayland), quand Qt Quick prendra
/// OpenGL : les contrôles de fabrication et les captures tournent sur la
/// plateforme hors écran, que ce garde ne doit pas changer ; Windows prend
/// Direct3D. Quelques millisecondes au démarrage.
static bool openGlEnPanne()
{
#if QT_CONFIG(opengl) && !defined(Q_OS_ANDROID)
  const QString plateforme = QGuiApplication::platformName();
  if (plateforme != QStringLiteral("xcb") && !plateforme.startsWith(QStringLiteral("wayland")))
    return false;
  if (QQuickWindow::graphicsApi() != QSGRendererInterface::OpenGL)
    return false;
  QOffscreenSurface surface;
  surface.setFormat(QSurfaceFormat::defaultFormat());
  surface.create();
  QOpenGLContext contexte;
  contexte.setFormat(QSurfaceFormat::defaultFormat());
  if (!contexte.create() || !contexte.makeCurrent(&surface))
    return true;
  contexte.doneCurrent();
#endif
  return false;
}

#if defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
/// Pilote NVIDIA sous Linux : version du module chargé dans le noyau
/// (/proc/driver/nvidia/version : « … Kernel Module  580.178.04  … », ou
/// « … Open Kernel Module for x86_64  580.95.05  … ») et version de la
/// bibliothèque OpenGL installée, que porte le fichier pointé par
/// libGLX_nvidia.so.0. Elles doivent être identiques : après une mise à jour
/// du pilote, l'ancien module reste chargé jusqu'au redémarrage, et le noyau
/// refuse toute nouvelle application graphique (« NVRM: API mismatch »).
/// Vides si le pilote n'est pas là.
static void versionsNvidia(QString* chargee, QString* installee)
{
  QFile module(QStringLiteral("/proc/driver/nvidia/version"));
  if (module.open(QIODevice::ReadOnly)) {
    static const QRegularExpression version(QStringLiteral(R"(Module.*?\s(\d+\.\d+(?:\.\d+)?)\s)"));
    // readAll et non readLine : un fichier de /proc annonce une taille nulle.
    const auto trouve = version.match(QString::fromLatin1(module.readAll()));
    if (trouve.hasMatch())
      *chargee = trouve.captured(1);
  }
  const QString prefixe = QStringLiteral("libGLX_nvidia.so.");
  for (const char* dossier : {"/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib64", "/usr/lib"}) {
    const QString cible =
      QFileInfo(QString::fromLatin1(dossier) + QStringLiteral("/libGLX_nvidia.so.0")).canonicalFilePath();
    const QString nom = QFileInfo(cible).fileName();
    if (nom.startsWith(prefixe) && nom != prefixe + QLatin1Char('0')) {
      *installee = nom.mid(prefixe.size());
      return;
    }
  }
}
#endif

/// Pourquoi la carte graphique refuse OpenGL, pour le bandeau de l'interface :
/// « pilote » (pilote NVIDIA mis à jour, l'ancien encore chargé ; versions
/// dans « installee » et « chargee »), « redemarrage » (une mise à jour du
/// système attend le redémarrage, /run/reboot-required de Debian et Ubuntu),
/// sinon « carte ».
static QVariantMap motifSecours()
{
  QVariantMap motif{{QStringLiteral("motif"), QStringLiteral("carte")}};
#if defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
  QString chargee, installee;
  versionsNvidia(&chargee, &installee);
  if (!chargee.isEmpty() && !installee.isEmpty() && chargee != installee) {
    motif.insert(QStringLiteral("motif"), QStringLiteral("pilote"));
    motif.insert(QStringLiteral("chargee"), chargee);
    motif.insert(QStringLiteral("installee"), installee);
  } else if (QFile::exists(QStringLiteral("/run/reboot-required"))
             || QFile::exists(QStringLiteral("/var/run/reboot-required"))) {
    motif.insert(QStringLiteral("motif"), QStringLiteral("redemarrage"));
  }
#endif
  return motif;
}

/// Moteur de polices sous Windows. Qt 6.8 lit les polices du système par
/// DirectWrite, et sa base de polices demande IDWriteFactory6 (Windows 10
/// 1709, build 16299) : sans elle — Windows Server 2016, Windows 10 1607 —,
/// il renonce sans en charger aucune (« Can't initialize IDWriteFactory6 », qt.qpa.fonts)
/// et tout le texte sort en carrés, constaté le 05/11/2026 sur un serveur RDS
/// Server 2016 (sources de Qt 6.8.3 : qwindowsdirectwritefontdatabase.cpp,
/// populateFontDatabase ; qwindowsintegration.cpp, fontDatabase, qui ne
/// retombe jamais de lui-même sur GDI). MMail demande alors l'ancien moteur,
/// GDI, par le paramètre de plateforme « fontengine=gdi », à poser avant la
/// création de l'application. QT_QPA_PLATFORM, s'il est déjà posé, l'emporte.
/// Vrai si MMail a posé la variable (à retirer ensuite, pour que les logiciels
/// lancés par MMail n'en héritent pas).
static bool choisirMoteurPolices()
{
#ifdef Q_OS_WIN
  if (qEnvironmentVariableIsSet("QT_QPA_PLATFORM"))
    return false;
  bool directWrite6 = false;
  // dwrite.dll existe sur tous les Windows visés ; elle reste chargée, Qt
  // s'en sert ensuite.
  if (HMODULE module = LoadLibraryW(L"dwrite.dll")) {
    using Creation = HRESULT(WINAPI*)(DWRITE_FACTORY_TYPE, REFIID, IUnknown**);
    const auto creer = reinterpret_cast<Creation>(GetProcAddress(module, "DWriteCreateFactory"));
    IUnknown* fabrique = nullptr;
    if (creer && SUCCEEDED(creer(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), &fabrique))) {
      IDWriteFactory6* fabrique6 = nullptr;
      directWrite6 = SUCCEEDED(fabrique->QueryInterface(__uuidof(IDWriteFactory6),
                                                        reinterpret_cast<void**>(&fabrique6)));
      if (fabrique6)
        fabrique6->Release();
      fabrique->Release();
    }
  }
  if (directWrite6)
    return false;
  qputenv("QT_QPA_PLATFORM", "windows:fontengine=gdi");
  return true;
#else
  return false;
#endif
}

/// Développe les variables d'un chemin réglé pour toute la machine :
/// « %USERNAME% » comme « $USER » ou « ${USER} ».
static QString developper(QString chemin)
{
  static const QRegularExpression variable(QStringLiteral(R"(%(\w+)%|\$\{(\w+)\}|\$(\w+))"));
  QString sortie;
  qsizetype debut = 0;
  for (auto it = variable.globalMatch(chemin); it.hasNext();) {
    const auto trouve = it.next();
    sortie += chemin.mid(debut, trouve.capturedStart() - debut);
    QString nom = trouve.captured(1);
    if (nom.isEmpty())
      nom = trouve.captured(2);
    if (nom.isEmpty())
      nom = trouve.captured(3);
    sortie += qEnvironmentVariable(nom.toUtf8().constData());
    debut = trouve.capturedEnd();
  }
  sortie += chemin.mid(debut);
  return QDir::cleanPath(sortie);
}

/// Dossier du profil, résolu par le système et jamais écrit en dur — sauf
/// réglage de la machine : sur un serveur RDS, un profil itinérant ou
/// redirigé partirait sur le réseau, où SQLite en WAL se comporte mal
/// (décision 18 du dossier de projet). L'administrateur pose alors
/// « DossierProfil », par exemple D:\MMail\%USERNAME%.
static QString dossierProfil(bool* impose = nullptr)
{
  const QString reglage = reglageMachine("MMAIL_DOSSIER_PROFIL", QStringLiteral("DossierProfil"));
  const QString base = reglage.isEmpty() ? QStandardPaths::writableLocation(QStandardPaths::AppDataLocation)
                                         : developper(reglage);
  QDir().mkpath(base);
  if (impose)
    *impose = !reglage.isEmpty();
  return base;
}

#ifdef Q_OS_WIN
/// Vrai si `sid` est l'utilisateur, SYSTEM ou le groupe des Administrateurs.
static bool sidAdmis(PSID sid, PSID utilisateur)
{
  if (EqualSid(sid, utilisateur))
    return true;
  return IsWellKnownSid(sid, WinLocalSystemSid) || IsWellKnownSid(sid, WinBuiltinAdministratorsSid);
}
#endif

/// Profil imposé par la machine (serveur RDS, « DossierProfil ») : réservé à
/// l'utilisateur, à SYSTEM et aux Administrateurs (0.6.4). Le dossier vit hors
/// du profil Windows, dont il ne reçoit pas la protection : selon les droits
/// du dossier parent, les autres utilisateurs du serveur liraient le cache des
/// messages, l'index et les pièces jointes. Un dossier déjà réservé n'est pas
/// touché ; sinon ses droits sont remplacés, sans héritage. Rend faux, avec le
/// motif, si l'utilisateur ne peut pas les poser.
static bool reserverProfil(const QString& dossier, QString* motif)
{
#ifdef Q_OS_WIN
  const std::wstring chemin = QDir::toNativeSeparators(dossier).toStdWString();
  HANDLE jeton = nullptr;
  if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &jeton)) {
    *motif = QStringLiteral("identité de la session illisible");
    return false;
  }
  DWORD taille = 0;
  GetTokenInformation(jeton, TokenUser, nullptr, 0, &taille);
  QByteArray tampon(int(taille), '\0');
  const bool lu = GetTokenInformation(jeton, TokenUser, tampon.data(), taille, &taille);
  CloseHandle(jeton);
  if (!lu) {
    *motif = QStringLiteral("identité de la session illisible");
    return false;
  }
  PSID utilisateur = reinterpret_cast<TOKEN_USER*>(tampon.data())->User.Sid;

  // Déjà réservé ? Toute entrée qui accorde un droit à un autre compte que
  // les trois admis le refuse — sauf « Créateur propriétaire » qui ne vaut que
  // pour les enfants (héritage seul).
  PACL dacl = nullptr;
  PSECURITY_DESCRIPTOR descripteur = nullptr;
  bool reserve = false;
  if (GetNamedSecurityInfoW(chemin.c_str(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, nullptr, nullptr, &dacl,
                            nullptr, &descripteur) == ERROR_SUCCESS && dacl) {
    reserve = true;
    for (DWORD i = 0; i < dacl->AceCount && reserve; ++i) {
      ACE_HEADER* entete = nullptr;
      if (!GetAce(dacl, i, reinterpret_cast<void**>(&entete)) || entete->AceType != ACCESS_ALLOWED_ACE_TYPE)
        continue;
      PSID sid = &reinterpret_cast<ACCESS_ALLOWED_ACE*>(entete)->SidStart;
      if (IsWellKnownSid(sid, WinCreatorOwnerSid) && (entete->AceFlags & INHERIT_ONLY_ACE))
        continue;
      reserve = sidAdmis(sid, utilisateur);
    }
  }
  if (descripteur)
    LocalFree(descripteur);
  if (reserve)
    return true;

  // Utilisateur, SYSTEM et Administrateurs, contrôle total, hérité par tout
  // ce que le dossier contient ; l'héritage du parent est coupé.
  BYTE systeme[SECURITY_MAX_SID_SIZE], admins[SECURITY_MAX_SID_SIZE];
  DWORD tailleSysteme = sizeof(systeme), tailleAdmins = sizeof(admins);
  CreateWellKnownSid(WinLocalSystemSid, nullptr, systeme, &tailleSysteme);
  CreateWellKnownSid(WinBuiltinAdministratorsSid, nullptr, admins, &tailleAdmins);
  EXPLICIT_ACCESS_W acces[3] = {};
  PSID sids[3] = {utilisateur, systeme, admins};
  for (int i = 0; i < 3; ++i) {
    acces[i].grfAccessPermissions = GENERIC_ALL;
    acces[i].grfAccessMode = SET_ACCESS;
    acces[i].grfInheritance = SUB_CONTAINERS_AND_OBJECTS_INHERIT;
    acces[i].Trustee.TrusteeForm = TRUSTEE_IS_SID;
    acces[i].Trustee.ptstrName = static_cast<LPWSTR>(sids[i]);
  }
  PACL nouvelle = nullptr;
  if (SetEntriesInAclW(3, acces, nullptr, &nouvelle) != ERROR_SUCCESS) {
    *motif = QStringLiteral("liste de droits impossible à composer");
    return false;
  }
  const DWORD issue = SetNamedSecurityInfoW(const_cast<LPWSTR>(chemin.c_str()), SE_FILE_OBJECT,
                                            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                                            nullptr, nullptr, nouvelle, nullptr);
  LocalFree(nouvelle);
  if (issue != ERROR_SUCCESS) {
    *motif = QStringLiteral("droits refusés (erreur %1)").arg(issue);
    return false;
  }
  return true;
#else
  // Ailleurs : lecture et écriture au seul propriétaire.
  const bool pose = QFile::setPermissions(dossier, QFileDevice::ReadOwner | QFileDevice::WriteOwner |
                                                     QFileDevice::ExeOwner);
  if (!pose)
    *motif = QStringLiteral("droits du dossier impossibles à poser");
  return pose;
#endif
}

/// Typographie française de l'interface (revue du 08/12/2026) : espace
/// insécable avant « : », « ; », « ! », « ? » et « » », et après « « », pour
/// qu'un signe ne tombe jamais seul en début de ligne. Appliquée à toutes les
/// chaînes qsTr de MMail à l'affichage, sans toucher aux sources ni aux
/// épreuves. Installé avant ceux de Qt, ce traducteur n'est consulté qu'après
/// eux : les textes que Qt traduit restent les siens ; ceux de Qt qu'il ne
/// traduit pas (contextes « Q… ») ne sont pas touchés. Une espace insécable
/// ordinaire (U+00A0) et non fine (U+202F) : toutes les polices l'ont.
class Typographie final : public QTranslator {
public:
  using QTranslator::QTranslator;
  bool isEmpty() const override { return false; }
  QString translate(const char* contexte, const char* source, const char* /*desambiguisation*/,
                    int /*n*/) const override {
    if (!contexte || !source || (contexte[0] == 'Q' && contexte[1] >= 'A' && contexte[1] <= 'Z'))
      return {};
    const QString texte = QString::fromUtf8(source);
    static const QRegularExpression avant(QStringLiteral(" (?=[:;!?»])"));
    static const QRegularExpression apres(QStringLiteral("« "));
    QString t = texte;
    t.replace(avant, QStringLiteral(" "));
    t.replace(apres, QStringLiteral("« "));
    return t == texte ? QString() : t;
  }
};

int main(int argc, char* argv[])
{
#ifdef Q_OS_ANDROID
  // Connexion Microsoft dans une page intégrée (cf. ConnexionIntegree.qml).
  QtWebView::initialize();
#endif
  // Avant l'application : la plateforme se choisit à sa création.
  const bool moteurPolicesImpose = choisirMoteurPolices();
#ifdef MMAIL_IMPRESSION
  // La boîte d'impression du système (QtPrintSupport) demande une
  // QApplication (cf. impression.h).
  QApplication app(argc, argv);
#else
  QGuiApplication app(argc, argv);
#endif
  if (moteurPolicesImpose)
    qunsetenv("QT_QPA_PLATFORM");
  QCoreApplication::setApplicationName(QStringLiteral("MMail"));
  // La typographie française d'abord : consultée en dernier (cf. Typographie).
  QCoreApplication::installTranslator(new Typographie(&app));
  // Les boutons standard des dialogues (« OK », « Annuler »…) et les boîtes
  // de Qt en français, quelle que soit la langue du système : MMail est en
  // français.
  for (std::size_t i = 0; i < nombreTraductionsQt; ++i) {
    auto* traduction = new QTranslator(&app);
    if (traduction->load(traductionsQt[i].donnees, int(traductionsQt[i].taille)))
      QCoreApplication::installTranslator(traduction);
  }
  QCoreApplication::setOrganizationName(QStringLiteral("M-Media"));
  QCoreApplication::setOrganizationDomain(QStringLiteral("mmedia.fr"));
  QCoreApplication::setApplicationVersion(QStringLiteral(MMAIL_VERSION));
  QGuiApplication::setWindowIcon(QIcon(QStringLiteral(":/assets/mmail.ico")));
  // Jours de messages gardés sur le poste (31 par défaut, 0 : aucun), réglables
  // pour la machine : le noyau les lit dans l'environnement.
  const QString joursCache = reglageMachine("MMAIL_JOURS_CACHE", QStringLiteral("JoursCache"));
  if (!joursCache.isEmpty())
    qputenv("MMAIL_JOURS_CACHE", joursCache.toUtf8());
  // Taille au-delà de laquelle un message n'est pas gardé (10 Mio par défaut,
  // 0 : sans plafond), de même.
  const QString tailleCache = reglageMachine("MMAIL_TAILLE_CACHE", QStringLiteral("TailleCache"));
  if (!tailleCache.isEmpty())
    qputenv("MMAIL_TAILLE_CACHE", tailleCache.toUtf8());
  // Avant la première fenêtre : le moteur de rendu ne change plus ensuite.
  QVariantMap renduSecours;
  const bool renduLogiciel = choisirRendu(&renduSecours);

  // Système du poste et sa version, que le noyau donne au serveur IMAP en se
  // présentant (commande ID) : Qt les nomme sur toutes les cibles, Rust non.
  qputenv("MMAIL_SYSTEME", QSysInfo::prettyProductName().toUtf8());

  // Fusion : le seul style qui honore une palette sur les trois cibles livrées.
  QQuickStyle::setStyle(QStringLiteral("Fusion"));

  // Polices de Windows demandées par les messages HTML (Outlook : Calibri),
  // absentes sous Linux et Android : sans équivalent désigné, le repli du
  // système peut tomber sur une police à chasse fixe. Sans effet là où la
  // police existe.
  QFont::insertSubstitutions(QStringLiteral("Calibri"),
                             {QStringLiteral("Carlito"), QStringLiteral("Liberation Sans"),
                              QStringLiteral("DejaVu Sans"), QStringLiteral("Noto Sans"),
                              QStringLiteral("Roboto")});
  QFont::insertSubstitutions(QStringLiteral("Cambria"),
                             {QStringLiteral("Caladea"), QStringLiteral("Liberation Serif"),
                              QStringLiteral("DejaVu Serif"), QStringLiteral("Noto Serif")});
  for (const char* famille : {"Segoe UI", "Tahoma", "Verdana", "Helvetica", "Aptos"})
    QFont::insertSubstitutions(QString::fromLatin1(famille),
                               {QStringLiteral("Liberation Sans"), QStringLiteral("DejaVu Sans"),
                                QStringLiteral("Noto Sans"), QStringLiteral("Roboto")});
  // Familles génériques de CSS : le moteur de texte riche les cherche comme
  // des polices ordinaires. Le noyau termine par « sans-serif » toute liste
  // de polices d'un message qui n'en a pas ; chacune désigne ici des polices
  // présentes sur l'une ou l'autre cible.
  QFont::insertSubstitutions(QStringLiteral("sans-serif"),
                             {QStringLiteral("Liberation Sans"), QStringLiteral("DejaVu Sans"),
                              QStringLiteral("Noto Sans"), QStringLiteral("Roboto"), QStringLiteral("Arial")});
  QFont::insertSubstitutions(QStringLiteral("serif"),
                             {QStringLiteral("Liberation Serif"), QStringLiteral("DejaVu Serif"),
                              QStringLiteral("Noto Serif"), QStringLiteral("Times New Roman")});
  QFont::insertSubstitutions(QStringLiteral("monospace"),
                             {QStringLiteral("Liberation Mono"), QStringLiteral("DejaVu Sans Mono"),
                              QStringLiteral("Noto Sans Mono"), QStringLiteral("Consolas"),
                              QStringLiteral("Courier New")});

  bool smoke = false;
  QString capture;
  int delaiCapture = 600;
  bool ramener = false;
  // Rédaction demandée par un autre logiciel (cf. redigerDemande).
  QString redigerFichier;
  QString mailto;
  const QStringList arguments = argumentsUnicode();
  for (int i = 1; i < arguments.size(); ++i) {
    const QString argument = arguments.at(i);
    // « --mailto <adresse> » (gestionnaire des liens, cf. build/socle-mmail.iss)
    // ou l'adresse seule : la suite de la ligne n'est pas lue, une adresse ne
    // doit pas pouvoir y glisser une option.
    if (argument == QStringLiteral("--mailto") || argument.startsWith(QStringLiteral("mailto:"), Qt::CaseInsensitive)) {
      mailto = argument.startsWith(QStringLiteral("--")) ? arguments.value(i + 1) : argument;
      break;
    }
    if (argument == QStringLiteral("--rediger") && i + 1 < arguments.size())
      redigerFichier = arguments.at(++i);
    else if (argument == QStringLiteral("--smoke"))
      smoke = true;
    // Clic droit sur la barre des tâches, « Ramener la fenêtre » (cf. fenetre.h).
    else if (argument == QStringLiteral("--ramener"))
      ramener = true;
    else if (argument == QStringLiteral("--capture") && i + 1 < arguments.size())
      capture = arguments.at(++i);
    // Délai avant la capture, en millisecondes : le temps qu'une session
    // d'essai se connecte et charge un dossier.
    else if (argument == QStringLiteral("--delai") && i + 1 < arguments.size())
      delaiCapture = arguments.at(++i).toInt();
  }

  // Mise à jour acceptée et téléchargée qu'une fermeture précédente n'a pas
  // pu installer (session fermée, serveur redémarré, arrêt forcé) : installée
  // maintenant, avant tout travail, et MMail se rouvre à jour (cf.
  // Installeur::reprendre). Pas pour une rédaction demandée par un autre
  // logiciel, qui se perdrait, ni pour un contrôle, une capture ou un scénario
  // d'essai (MMAIL_SCENARIO : le paquet qu'un essai précédent a laissé ne
  // s'installe pas sous l'essai suivant) ; ni sur un parc dont
  // l'administrateur déploie lui-même les mises à jour (« AvisVersion » à 0).
  if (!smoke && capture.isEmpty() && redigerFichier.isEmpty() && mailto.isEmpty() &&
      qEnvironmentVariableIsEmpty("MMAIL_SCENARIO") &&
      reglageMachine("MMAIL_AVIS_VERSION", QStringLiteral("AvisVersion")) != QStringLiteral("0") &&
      Installeur::reprendre())
    return 0;

  // Coffre des mots de passe, natif : exposé à QML comme un type à part, hors du
  // module Rust.
  qmlRegisterType<Coffre>("fr.mmedia.mmail.natif", 1, 0, "Coffre");
  // Presse-papier du système, que QML ne sait pas lire : la copie automatique
  // de la sélection en a besoin pour ne pas écraser ce qu'un tiers y a déposé.
  qmlRegisterType<PressePapier>("fr.mmedia.mmail.natif", 1, 0, "PressePapier");
  // Lancement d'un logiciel choisi sur une pièce jointe (décision 9).
  qmlRegisterType<Lanceur>("fr.mmedia.mmail.natif", 1, 0, "Lanceur");
  // Messagerie par défaut du poste, servie aux autres logiciels par MAPI.
  qmlRegisterType<Messagerie>("fr.mmedia.mmail.natif", 1, 0, "Messagerie");
  // Nombre de non-lus des boîtes de réception sur l'icône de la barre des tâches.
  qmlRegisterType<Pastille>("fr.mmedia.mmail.natif", 1, 0, "Pastille");
  qmlRegisterType<Notifieur>("fr.mmedia.mmail.natif", 1, 0, "Notifieur");
  qmlRegisterType<Impression>("fr.mmedia.mmail.natif", 1, 0, "Impression");
  // Installation d'une mise à jour à la fermeture (cf. core/src/mise_a_jour.rs).
  qmlRegisterType<Installeur>("fr.mmedia.mmail.natif", 1, 0, "Installeur");
  // Mise en forme du message en cours de rédaction (gras, listes, liens…).
  qmlRegisterType<MiseEnForme>("fr.mmedia.mmail.natif", 1, 0, "MiseEnForme");
  // Correcteur d'orthographe de la rédaction (0.6.36).
  qmlRegisterType<Correcteur>("fr.mmedia.mmail.natif", 1, 0, "Correcteur");
  // Relève en arrière-plan sous Android (0.7.0, cf. releve.h).
  qmlRegisterType<Releve>("fr.mmedia.mmail.natif", 1, 0, "Releve");
  // Connexion Microsoft et Google par Android (0.7.0, cf. connexion_android.h).
  qmlRegisterType<ConnexionAndroid>("fr.mmedia.mmail.natif", 1, 0, "ConnexionAndroid");
  // Long texte riche dessiné en entier (cf. cpp/rendu_complet.h).
  qmlRegisterType<RenduComplet>("fr.mmedia.mmail.natif", 1, 0, "RenduComplet");
  // Importation d'une personnalisation dans le profil (0.8.6, Android).
  qmlRegisterType<Personnalisation>("fr.mmedia.mmail.natif", 1, 0, "Personnalisation");

  // Gestes simulés des scénarios d'essai (cf. essai.h) : déclarés avant le
  // moteur, qui s'arrête avant eux.
  GestesEssai gestesEssai;
  QQmlApplicationEngine engine;
  // En contrôle de fabrication, l'interface ne touche ni au coffre ni au réseau
  // de sa propre initiative.
  engine.rootContext()->setContextProperty(QStringLiteral("modeControle"), smoke);
  // Avis de nouvelle version : coupé pour la machine (« AvisVersion » à 0) sur
  // un parc dont l'administrateur déploie lui-même les mises à jour, ou par
  // l'installation pour tous les utilisateurs, case décochée (0.8.0).
  engine.rootContext()->setContextProperty(
    QStringLiteral("avisVersion"),
    reglageMachine("MMAIL_AVIS_VERSION", QStringLiteral("AvisVersion")) != QStringLiteral("0"));
  // Sauvegarde automatique de la configuration chez M-Media (0.8.0) : coupée
  // pour la machine (« SauvegardeAutomatique » à 0) par son administrateur,
  // ou par l'installation pour tous les utilisateurs, case décochée. La
  // sauvegarde et la restauration demandées par le menu restent possibles
  // (cf. core/qml/ConnexionsAutomatiques.qml).
  engine.rootContext()->setContextProperty(
    QStringLiteral("sauvegardeAutomatiquePoste"),
    reglageMachine("MMAIL_SAUVEGARDE_AUTOMATIQUE", QStringLiteral("SauvegardeAutomatique")) != QStringLiteral("0"));
  // Version de Qt réellement chargée, pour « À propos » : elle diffère d'une
  // cible à l'autre, et c'est la première chose à demander sur un défaut
  // d'affichage.
  engine.rootContext()->setContextProperty(QStringLiteral("versionQt"),
                                           QString::fromLatin1(qVersion()));
  // De même pour le moteur de rendu choisi (cf. choisirRendu).
  engine.rootContext()->setContextProperty(QStringLiteral("renduLogiciel"), renduLogiciel);
  // Carte graphique en panne : le motif, que le bandeau du rendu explique
  // (vide sinon, cf. choisirRendu).
  engine.rootContext()->setContextProperty(QStringLiteral("renduSecours"), renduSecours);
  // Commodité de développement : des variables d'environnement ouvrent une ou
  // deux sessions au démarrage, ce qui permet de saisir l'interface en image
  // sans personne devant l'écran. Rien n'est lu si elles sont absentes.
  const QByteArray hoteEssai = qgetenv("MMAIL_HOTE");
  QVariantMap essai;
  if (!hoteEssai.isEmpty()) {
    essai.insert(QStringLiteral("hote"), QString::fromUtf8(hoteEssai));
    essai.insert(QStringLiteral("utilisateur"), QString::fromUtf8(qgetenv("MMAIL_UTILISATEUR")));
    essai.insert(QStringLiteral("motDePasse"), QString::fromUtf8(qgetenv("MMAIL_MOTDEPASSE")));
    essai.insert(QStringLiteral("utilisateur2"), QString::fromUtf8(qgetenv("MMAIL_UTILISATEUR2")));
    essai.insert(QStringLiteral("motDePasse2"), QString::fromUtf8(qgetenv("MMAIL_MOTDEPASSE2")));
    essai.insert(QStringLiteral("scenario"), QString::fromUtf8(qgetenv("MMAIL_SCENARIO")));
    essai.insert(QStringLiteral("dossier"), QString::fromUtf8(qgetenv("MMAIL_DOSSIER")));
    // Serveur d'envoi du premier compte, pour le scénario « envoi-fond ».
    essai.insert(QStringLiteral("hoteEnvoi"), QString::fromUtf8(qgetenv("MMAIL_HOTE_ENVOI")));
    // Vue tactile d'Android imposée sur le bureau (MMAIL_TACTILE=1) et taille
    // de la fenêtre (MMAIL_TAILLE=412x915) : la vue du téléphone en image,
    // sans téléphone.
    essai.insert(QStringLiteral("tactile"), qgetenv("MMAIL_TACTILE") == "1");
    essai.insert(QStringLiteral("taille"), QString::fromUtf8(qgetenv("MMAIL_TAILLE")));
    essai.insert(QStringLiteral("sortie"),
                 QUrl::fromLocalFile(QString::fromUtf8(qgetenv("MMAIL_SORTIE"))).toString());
    engine.rootContext()->setContextProperty(QStringLiteral("gestesEssai"), &gestesEssai);
  }
  engine.rootContext()->setContextProperty(QStringLiteral("identifiantsEssai"), essai);

  // Dossier proposé à l'enregistrement d'une pièce jointe : celui des
  // téléchargements de l'utilisateur, résolu par le système.
  const QString telechargements = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
  engine.rootContext()->setContextProperty(QStringLiteral("dossierTelechargements"),
                                           QUrl::fromLocalFile(telechargements).toString());

  // MMAIL_PROFIL : un profil jetable pour les essais, qui ne touche pas celui
  // de l'utilisateur.
  const QByteArray profilEssai = qgetenv("MMAIL_PROFIL");
  bool profilImpose = false;
  const QString profil = profilEssai.isEmpty()
    ? QDir(dossierProfil(&profilImpose)).filePath(QStringLiteral("index.sqlite"))
    : QString::fromUtf8(profilEssai);
  if (profilImpose) {
    QString motif;
    if (!reserverProfil(QFileInfo(profil).absolutePath(), &motif)) {
      // Un profil lisible par les autres utilisateurs du serveur exposerait
      // leurs messages : MMail ne démarre pas, et dit pourquoi.
      const QString texte = QStringLiteral(
        "Le dossier de MMail (%1) est lisible par d'autres utilisateurs de cet ordinateur, et MMail ne peut pas "
        "le réserver à votre session : %2.\n\nDemandez à votre administrateur de le réserver à votre compte.")
        .arg(QDir::toNativeSeparators(QFileInfo(profil).absolutePath()), motif);
      std::fprintf(stderr, "MMail : %s\n", texte.toLocal8Bit().constData());
#ifdef Q_OS_WIN
      MessageBoxW(nullptr, reinterpret_cast<LPCWSTR>(texte.utf16()), L"MMail", MB_OK | MB_ICONERROR);
#endif
      return 2;
    }
  }
  engine.rootContext()->setContextProperty(QStringLiteral("cheminProfil"), profil);

  // Personnalisation (0.8.6) : l'icône d'abord, avant la première fenêtre ;
  // le reste passe à l'interface (`personnalisationMachine`).
  QString originePerso;
  const QString dossierPerso = dossierPersonnalisation(profil, &originePerso);
  QVariantMap personnalisation = lirePersonnalisation(dossierPerso, originePerso);
  if (!dossierPerso.isEmpty()) {
    const QString icone = poserIconePersonnalisee(dossierPerso);
    if (!icone.isEmpty())
      personnalisation.insert(QStringLiteral("icone"), icone);
    qInfo("personnalisation : %s (%s) | logiciel %s | apparence %s | icône %s | logo %s", qUtf8Printable(dossierPerso),
          qUtf8Printable(originePerso),
          qUtf8Printable(personnalisation.value(QStringLiteral("logiciel"), QStringLiteral("MMail")).toString()),
          personnalisation.contains(QStringLiteral("apparence")) ? "oui" : "non", icone.isEmpty() ? "non" : "oui",
          personnalisation.contains(QStringLiteral("logo")) ? "oui" : "non");
  }
  engine.rootContext()->setContextProperty(QStringLiteral("personnalisationMachine"), personnalisation);

  // Un seul MMail par profil. Deux instances videraient l'une sous l'autre
  // les pièces jointes ouvertes, enverraient deux fois les messages différés
  // et rejoueraient ensemble les déplacements interrompus. Un double clic au
  // lancement suffisait. La seconde réveille la fenêtre de la première et
  // s'arrête. Le verrou d'un MMail arrêté net (processus disparu) est repris.
  QDir().mkpath(QFileInfo(profil).absolutePath());
  QLockFile verrou(QFileInfo(profil).absolutePath() + QStringLiteral("/mmail.lock"));
  verrou.setStaleLockTime(0);
  const QString canal = QStringLiteral("mmail-") +
    QString::fromLatin1(QCryptographicHash::hash(QFileInfo(profil).absoluteFilePath().toUtf8(),
                                                 QCryptographicHash::Sha1).toHex().left(16));
  if (!verrou.tryLock(0)) {
#ifdef Q_OS_WIN
    // Le premier plan revient à celui que l'utilisateur vient de lancer : il
    // le cède à l'instance déjà ouverte.
    AllowSetForegroundWindow(ASFW_ANY);
#endif
    QByteArray demande = ramener ? "ramener\n" : "montrer\n";
    if (!redigerFichier.isEmpty())
      demande = "rediger " + QFileInfo(redigerFichier).absoluteFilePath().toUtf8() + "\n";
    else if (!mailto.isEmpty())
      demande = "mailto " + mailto.toUtf8() + "\n";
    QLocalSocket appel;
    appel.connectToServer(canal);
    bool remise = false;
    if (appel.waitForConnected(1000)) {
      remise = appel.write(demande) == demande.size();
      appel.waitForBytesWritten(1000);
    }
    std::fprintf(stderr, "MMail est déjà ouvert sur ce profil.\n");
    // Une rédaction demandée qui n'a pas pu être remise : l'appelant (la DLL
    // MAPI) le saura par le code de sortie.
    return remise || (redigerFichier.isEmpty() && mailto.isEmpty()) ? 0 : 3;
  }
  QLocalServer reveil;
  QLocalServer::removeServer(canal);
  reveil.listen(canal);
  // Le second lancement dit ce qu'il veut : « montrer » la fenêtre, la
  // « ramener » au centre de l'écran principal, ou ouvrir une rédaction
  // (« rediger <fichier> », « mailto <adresse> », cf. redigerDemande).
  QObject::connect(&reveil, &QLocalServer::newConnection, &app, [&reveil, &engine] {
    while (QLocalSocket* appel = reveil.nextPendingConnection()) {
      QObject::connect(appel, &QLocalSocket::disconnected, appel, &QObject::deleteLater);
      QObject::connect(appel, &QLocalSocket::readyRead, appel, [appel, &engine] {
        if (!appel->canReadLine() || engine.rootObjects().isEmpty())
          return;
        const QByteArray demande = appel->readLine().trimmed();
        auto* principale = qobject_cast<QQuickWindow*>(engine.rootObjects().first());
        if (!principale)
          return;
        if (demande.startsWith("rediger ") || demande.startsWith("mailto ")) {
          const qsizetype espace = demande.indexOf(' ');
          redigerDemande(engine, QString::fromUtf8(demande.left(espace)), QString::fromUtf8(demande.mid(espace + 1)));
          return;
        }
        if (demande == "ramener") {
          fenetre::ramener(principale);
          return;
        }
        if (principale->windowStates() & Qt::WindowMinimized)
          principale->showNormal();
        principale->show();
        principale->raise();
        principale->requestActivate();
      });
    }
  });

  const QUrl url(QStringLiteral("qrc:/qt/qml/fr/mmedia/mmail/qml/Main.qml"));
  QObject::connect(
    &engine, &QQmlApplicationEngine::objectCreated, &app,
    [url](QObject* obj, const QUrl& objUrl) {
      if (!obj && url == objUrl)
        QCoreApplication::exit(1);
    },
    Qt::QueuedConnection);
  engine.load(url);

#ifndef Q_OS_ANDROID
  // Position de la fenêtre retenue d'une session à l'autre — sauf pour les
  // contrôles, les captures et les essais à taille imposée (MMAIL_TAILLE).
  if (!smoke && capture.isEmpty() && qgetenv("MMAIL_TAILLE").isEmpty() && !engine.rootObjects().isEmpty()) {
    if (auto* principale = qobject_cast<QQuickWindow*>(engine.rootObjects().first())) {
      fenetre::suivre(principale);
      if (ramener)
        fenetre::ramener(principale);
    }
  }
#endif
#ifdef Q_OS_WIN
  fenetre::poserListeRaccourcis();
#endif

  // MMail lancé pour une rédaction (DLL MAPI, lien « mailto: ») : elle s'ouvre
  // une fois la fenêtre chargée — les comptes sont lus à ce moment-là.
  if (!smoke && (!redigerFichier.isEmpty() || !mailto.isEmpty())) {
    const QString genre = redigerFichier.isEmpty() ? QStringLiteral("mailto") : QStringLiteral("rediger");
    const QString valeur = redigerFichier.isEmpty() ? mailto : QFileInfo(redigerFichier).absoluteFilePath();
    QTimer::singleShot(0, &app, [&engine, genre, valeur] { redigerDemande(engine, genre, valeur); });
  }

  if (smoke) {
    // Contrôle de fabrication : la fenêtre existe, le noyau Rust répond, et
    // l'index local s'ouvre et se relit. Rien de tout cela ne touche au réseau.
    QTimer::singleShot(0, &app, [&engine, profil] {
      if (engine.rootObjects().isEmpty()) {
        std::fprintf(stderr, "smoke: aucune fenetre creee\n");
        QCoreApplication::exit(1);
        return;
      }
      QObject* racine = engine.rootObjects().first();
      const QString noyau = racine->property("noyau").toString();
      QVariant controle;
      const bool appel =
        QMetaObject::invokeMethod(racine, "controleIndex", Q_RETURN_ARG(QVariant, controle));
      std::printf("smoke: %s | profil %s | index %s\n", noyau.toUtf8().constData(),
                  QFileInfo::exists(profil) ? "ecrit" : "absent",
                  controle.toString().toUtf8().constData());
      std::fflush(stdout);
      if (!noyau.startsWith(QStringLiteral("mmail_core"))) {
        QCoreApplication::exit(2);
        return;
      }
      QCoreApplication::exit(appel && controle.toString() == QStringLiteral("ok") ? 0 : 3);
    });
  }

  if (!capture.isEmpty()) {
    QTimer::singleShot(delaiCapture, &app, [&engine, capture] {
      if (engine.rootObjects().isEmpty()) {
        QCoreApplication::exit(1);
        return;
      }
      auto* fenetre = qobject_cast<QQuickWindow*>(engine.rootObjects().first());
      // MMAIL_CAPTURE_FENETRE (essais, 0.6.16) : la dernière fenêtre ouverte
      // par-dessus la principale — fenêtre d'un message, rédaction.
      if (!qgetenv("MMAIL_CAPTURE_FENETRE").isEmpty()) {
        const auto fenetres = QGuiApplication::topLevelWindows();
        for (auto* autre : fenetres) {
          auto* rapide = qobject_cast<QQuickWindow*>(autre);
          if (rapide && rapide != fenetre && rapide->isVisible())
            fenetre = rapide;
        }
      }
      if (!fenetre) {
        QCoreApplication::exit(5);
        return;
      }
      QCoreApplication::exit(fenetre->grabWindow().save(capture) ? 0 : 6);
    });
  }
#if QT_CONFIG(sessionmanager)
  // Arrêt ou déconnexion : pas d'installation lancée maintenant (cf.
  // cpp/installeur.h).
  QObject::connect(&app, &QGuiApplication::commitDataRequest, &app,
                   [](QSessionManager&) { Installeur::sessionFinie(); });
#endif
  const int code = app.exec();
  // Mise à jour retenue pour la fermeture : son installeur part maintenant, et
  // attend la fin de ce processus pour remplacer les fichiers.
  Installeur::executer();
  return code;
}
