// SPDX-License-Identifier: GPL-3.0-or-later
//! Passerelle C++ vers l'installation reprise au démarrage
//! (`crate::mise_a_jour::reprise`), appelée par `Installeur::reprendre`
//! (cpp/installeur.h) avant le moteur QML.

#[cxx::bridge(namespace = "mmail::reprise")]
mod ffi {
    extern "Rust" {
        /// Paquet à installer maintenant dans `dossier`, chemin complet, ou
        /// vide. Pose la marque de tentative du paquet rendu, et la marque
        /// d'échec d'un paquet déjà tenté.
        fn paquet_a_installer(dossier: &str) -> String;
    }
}

fn paquet_a_installer(dossier: &str) -> String {
    crate::mise_a_jour::reprise::paquet_a_installer(dossier)
}
