// SPDX-License-Identifier: GPL-3.0-or-later
//
// Installation d'une mise à jour téléchargée par le noyau (cf.
// core/src/mise_a_jour.rs) : elle suit la fin du processus, puisqu'un programme
// en marche ne remplace pas ses propres fichiers (demande du mainteneur du
// 10/10/2026 : « maintenant », « à l'arrêt » ou « jamais »).
//
// Windows : l'installeur Inno Setup, lancé sans question à la fermeture
// (/VERYSILENT ; /SILENT, avec sa barre d'avancement, quand MMail doit se
// rouvrir). Il attend la fin de MMail avant de remplacer ses fichiers
// (/ATTENDRE=<pid>) et le relance s'il le faut (/RELANCER=1), cf.
// build/socle-mmail.iss. Une installation pour tous les utilisateurs (dans
// Program Files) demande l'autorisation d'un administrateur : elle n'est
// proposée qu'à un compte qui peut la donner.
//
// Linux, en AppImage : le noyau remplace le fichier lui-même, d'un seul
// renommage ; ne reste ici que la relance.
//
// Ailleurs — Android, programme compilé sur place — rien ne s'installe
// seul : la page de la version s'ouvre.
//
// Un paquet accepté qu'aucune fermeture n'a pu installer (session fermée,
// serveur redémarré, arrêt forcé) s'installe au démarrage suivant, avant tout
// travail : cf. `reprendre` et core/src/mise_a_jour/reprise.rs.
#pragma once

#include <QtCore/QCoreApplication>
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QObject>
#include <QtCore/QProcess>
#include <QtCore/QStandardPaths>
#include <QtCore/QString>
#include <QtCore/QStringList>

#include <cstddef>
#include <string>

#include "mmail_core/src/pont_reprise.cxx.h"

#ifdef Q_OS_WIN
#include <windows.h>
#include <tlhelp32.h>
#endif

class Installeur : public QObject
{
  Q_OBJECT
public:
  explicit Installeur(QObject* parent = nullptr)
    : QObject(parent)
  {
  }

  /// Paquet que cette copie de MMail sait installer : « setup », « appimage »,
  /// ou vide.
  Q_INVOKABLE QString genre() const
  {
#ifdef Q_OS_WIN
    // Installé par l'installeur, et non copié à la main ou lancé depuis le
    // dossier de compilation.
    const QString dossier = QCoreApplication::applicationDirPath();
    if (!QFileInfo::exists(dossier + QStringLiteral("/unins000.exe")))
      return {};
    if (pourLaMachine() && !administrateur())
      return {};
    return QStringLiteral("setup");
#elif defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
    const QFileInfo image(appImage());
    // Le renommage final se fait dans le dossier de l'AppImage.
    if (image.fileName().isEmpty() || !image.isFile() || !QFileInfo(image.absolutePath()).isWritable())
      return {};
    return QStringLiteral("appimage");
#else
    return {};
#endif
  }

  /// Vrai si MMail est installé pour tous les utilisateurs de l'ordinateur :
  /// sa mise à jour demande alors l'autorisation d'un administrateur.
  Q_INVOKABLE bool pourTousLesUtilisateurs() const { return pourLaMachine(); }

  /// Dossier où le paquet est téléchargé.
  Q_INVOKABLE QString dossier() const
  {
    if (genre() == QStringLiteral("appimage"))
      return QFileInfo(appImage()).absolutePath();
    return QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation) +
           QStringLiteral("/mises-a-jour");
  }

  /// Chemin du paquet de `version` une fois téléchargé : l'AppImage elle-même,
  /// remplacée sur place pour que ses raccourcis restent bons ; l'installeur
  /// dans `dossier()`.
  Q_INVOKABLE QString destination(const QString& version) const
  {
    if (genre() == QStringLiteral("appimage"))
      return QFileInfo(appImage()).absoluteFilePath();
    return dossier() + QStringLiteral("/MMail-") + version + QStringLiteral("-setup.exe");
  }

  /// Installe `fichier` à la fermeture de MMail ; `relancer` rouvre MMail
  /// ensuite.
  Q_INVOKABLE void programmer(const QString& fichier, bool relancer)
  {
    s_fichier = fichier;
    s_relancer = relancer;
  }

  Q_INVOKABLE void annuler() { s_fichier.clear(); }

  Q_INVOKABLE bool programme() const { return !s_fichier.isEmpty(); }

  /// La session se ferme (arrêt ou déconnexion) : Windows n'attendrait pas la
  /// fin d'un installeur lancé maintenant, et un remplacement à moitié fait
  /// laisserait MMail hors d'usage. L'installation attend la fermeture
  /// suivante.
  static void sessionFinie() { s_sessionFinie = true; }

  /// Au démarrage, avant tout travail : le paquet accepté et téléchargé
  /// qu'une fermeture précédente n'a pas pu installer, s'il y en a un, de
  /// nouveau contrôlé (empreinte, signature des empreintes), s'installe
  /// maintenant, et MMail se rouvre à jour — comme par « Redémarrer ». Une
  /// seule tentative par paquet ; la règle est dans le noyau (cf.
  /// core/src/mise_a_jour/reprise.rs). Rien tant qu'un autre MMail du même
  /// dossier tourne, dans cette session ou dans une autre (installation pour
  /// la machine sur un serveur RDS), ni pendant l'installeur d'un autre.
  /// Vrai si l'installeur est lancé : MMail s'arrête alors aussitôt.
  static bool reprendre()
  {
#ifdef Q_OS_WIN
    const Installeur installeur;
    if (installeur.genre() != QStringLiteral("setup"))
      return false;
    if (autreInstance()) {
      qInfo("mise à jour : un autre MMail ou son installeur tourne, pas d'installation au démarrage");
      return false;
    }
    const QByteArray dossier = installeur.dossier().toUtf8();
    const rust::String paquet =
      mmail::reprise::paquet_a_installer(rust::Str(dossier.constData(), std::size_t(dossier.size())));
    if (paquet.empty())
      return false;
    s_fichier = QString::fromUtf8(paquet.data(), qsizetype(paquet.size()));
    s_relancer = true;
    qInfo("mise à jour : installation au démarrage de %s", qUtf8Printable(s_fichier));
    if (executer())
      return true;
    s_fichier.clear();
    return false;
#else
    return false;
#endif
  }

  /// À appeler une fois la boucle d'événements finie. Vrai si l'installeur
  /// (ou la relance de l'AppImage) est lancé.
  static bool executer()
  {
    if (s_fichier.isEmpty() || s_sessionFinie || !QFileInfo::exists(s_fichier))
      return false;
    const QString pid = QString::number(QCoreApplication::applicationPid());
#ifdef Q_OS_WIN
    QStringList arguments{ s_relancer ? QStringLiteral("/SILENT") : QStringLiteral("/VERYSILENT"),
                           QStringLiteral("/SUPPRESSMSGBOXES"), QStringLiteral("/NORESTART"),
                           QStringLiteral("/SP-"),
                           pourLaMachine() ? QStringLiteral("/ALLUSERS") : QStringLiteral("/CURRENTUSER"),
                           QStringLiteral("/ATTENDRE=") + pid,
                           // Journal de l'installation, à côté du paquet : de quoi
                           // comprendre une mise à jour restée sans effet.
                           QStringLiteral("/LOG=") +
                             QDir::toNativeSeparators(QFileInfo(s_fichier).absolutePath() +
                                                      QStringLiteral("/derniere-installation.log")) };
    if (s_relancer)
      arguments << QStringLiteral("/RELANCER=1");
    return QProcess::startDetached(QDir::toNativeSeparators(s_fichier), arguments);
#elif defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
    // L'AppImage est déjà remplacée. La relance attend la fin de ce processus :
    // le verrou du profil ne laisse ouvrir qu'un MMail à la fois.
    if (!s_relancer)
      return false;
    QProcess relance;
    relance.setProgram(QStringLiteral("/bin/sh"));
    relance.setArguments({ QStringLiteral("-c"),
                           QStringLiteral("while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; exec \"$1\""),
                           pid, s_fichier });
    // Ce que l'AppImage en marche a posé pour elle-même : la nouvelle pose le
    // sien.
    QProcessEnvironment environnement = QProcessEnvironment::systemEnvironment();
    for (const char* nom : { "APPDIR", "APPIMAGE", "ARGV0", "OWD" })
      environnement.remove(QString::fromLatin1(nom));
    relance.setProcessEnvironment(environnement);
    return relance.startDetached();
#else
    return false;
#endif
  }

private:
  static inline QString s_fichier;
  static inline bool s_relancer = false;
  static inline bool s_sessionFinie = false;

  static bool pourLaMachine()
  {
#ifdef Q_OS_WIN
    const QString dossier = QDir::cleanPath(QCoreApplication::applicationDirPath()) + QLatin1Char('/');
    for (const char* variable : { "ProgramW6432", "ProgramFiles", "ProgramFiles(x86)" }) {
      const QString racine = QDir::fromNativeSeparators(qEnvironmentVariable(variable));
      if (!racine.isEmpty() && dossier.startsWith(QDir::cleanPath(racine) + QLatin1Char('/'), Qt::CaseInsensitive))
        return true;
    }
#endif
    return false;
  }

#if defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
  /// Chemin de l'AppImage en marche, que son lanceur pose dans l'environnement.
  static QString appImage() { return qEnvironmentVariable("APPIMAGE"); }
#else
  static QString appImage() { return {}; }
#endif

#ifdef Q_OS_WIN
  /// Vrai si un autre processus de ce même MMail.exe tourne, dans cette
  /// session ou dans une autre, ou si un installeur de MMail est en cours
  /// (« MMail-<version>-setup.exe », puis sa partie décompressée en
  /// « …-setup.tmp ») : l'installeur fermerait l'un, ou se heurterait à
  /// l'autre. Le chemin d'un processus d'un autre compte ne se lit pas : pour
  /// une installation par utilisateur, ce n'est pas la nôtre ; pour une
  /// installation pour la machine, il compte, dans le doute.
  static bool autreInstance()
  {
    const QString moi = QDir::toNativeSeparators(QCoreApplication::applicationFilePath());
    const QString nom = QFileInfo(moi).fileName();
    const DWORD pid = GetCurrentProcessId();
    HANDLE instantane = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (instantane == INVALID_HANDLE_VALUE)
      return true;
    PROCESSENTRY32W entree{};
    entree.dwSize = sizeof(entree);
    bool trouve = false;
    for (BOOL suite = Process32FirstW(instantane, &entree); suite && !trouve;
         suite = Process32NextW(instantane, &entree)) {
      if (entree.th32ProcessID == pid)
        continue;
      const QString exe = QString::fromWCharArray(entree.szExeFile);
      if (exe.startsWith(QStringLiteral("MMail-"), Qt::CaseInsensitive) &&
          (exe.endsWith(QStringLiteral("-setup.exe"), Qt::CaseInsensitive) ||
           exe.endsWith(QStringLiteral("-setup.tmp"), Qt::CaseInsensitive))) {
        trouve = true;
        continue;
      }
      if (exe.compare(nom, Qt::CaseInsensitive) != 0)
        continue;
      HANDLE processus = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, entree.th32ProcessID);
      if (!processus) {
        trouve = pourLaMachine();
        continue;
      }
      std::wstring chemin(32768, L'\0');
      DWORD taille = DWORD(chemin.size());
      const bool lu = QueryFullProcessImageNameW(processus, 0, chemin.data(), &taille);
      CloseHandle(processus);
      trouve = lu ? QString::fromWCharArray(chemin.data(), qsizetype(taille)).compare(moi, Qt::CaseInsensitive) == 0
                  : pourLaMachine();
    }
    CloseHandle(instantane);
    return trouve;
  }

  /// Vrai si ce compte peut autoriser une installation : administrateur, que
  /// son jeton soit restreint par le contrôle de compte (UAC) ou déjà élevé.
  static bool administrateur()
  {
    HANDLE jeton = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &jeton))
      return false;
    TOKEN_ELEVATION_TYPE type = TokenElevationTypeDefault;
    DWORD taille = 0;
    const bool lu = GetTokenInformation(jeton, TokenElevationType, &type, sizeof(type), &taille);
    CloseHandle(jeton);
    if (lu && type != TokenElevationTypeDefault)
      return true;
    // Contrôle de compte désactivé, ou compte standard : l'appartenance au
    // groupe des administrateurs tranche.
    SID_IDENTIFIER_AUTHORITY autorite = SECURITY_NT_AUTHORITY;
    PSID administrateurs = nullptr;
    if (!AllocateAndInitializeSid(&autorite, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0,
                                  0, 0, 0, &administrateurs))
      return false;
    BOOL membre = FALSE;
    CheckTokenMembership(nullptr, administrateurs, &membre);
    FreeSid(administrateurs);
    return membre;
  }
#endif
};
