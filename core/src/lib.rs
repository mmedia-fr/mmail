// SPDX-License-Identifier: GPL-3.0-or-later
//! Noyau de MMail : protocole IMAP, index local, et les objets exposés à QML.
pub mod absence_sieve;
pub mod activite;
pub mod android;
pub mod agenda;
pub mod badge;
pub mod boite;
pub mod cache;
pub mod caldav;
pub mod carddav;
pub mod carnet_csv;
pub mod categories;
pub mod configuration;
pub mod deplacement;
pub mod desabonnement;
pub mod fiche;
pub mod filtres;
pub mod garde;
pub mod google;
pub mod http;
pub mod imap;
pub mod index;
pub mod invitation;
pub mod magasin;
pub mod microsoft;
pub mod mise_a_jour;
pub mod mise_en_page;
pub mod oauth;
pub mod orthographe;
pub mod pieces_ouvertes;
pub mod pont_badge;
pub mod pont_presse_papier;
pub mod pont_reprise;
pub mod poste;
pub mod presse_papier;
pub mod protocole;
pub mod purge;
pub mod redaction;
pub mod releve;
pub mod rendu;
pub mod saisie;
pub mod sauvegarde;
pub mod sieve;
pub mod signature;
pub mod smtp;
pub mod socle;
pub mod structure;
pub mod synchro;
pub mod visio;

// Épreuves contre un vrai serveur : ignorées par défaut, elles exigent un
// compte fourni par l'environnement (cf. le module).
#[cfg(test)]
mod essais_serveur;

// Faux serveur IMAP : les mêmes enchaînements, sans compte ni réseau.
#[cfg(test)]
mod simule;
