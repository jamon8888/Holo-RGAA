//! Noyau déterministe de l'extension **Auto Research** (F-AR).
//!
//! Ce crate ne fait aucun réseau et ne chiffre rien : il transforme des
//! observations Search Console prouvées en clusters et en constats que le
//! moteur d'opportunités existant (`rgaa-opportunites`) peut évaluer (ADR-0004,
//! DC-5, R8/R9). Le plan est un livrable : son approbation reste un acte humain
//! hors bande (R10, #573) — ce crate interdit la transition vers `Approved`.

mod cluster;
mod contenu;
mod plan;
mod regles;

pub use cluster::{clusteriser, Cible, Cluster, Observation, ReglesClustering};
pub use contenu::{constats_contenu, MECANISME_DOUBLONS, MECANISME_OBSOLESCENCE};
pub use plan::{
    estimer, etat_apres_collecte, ComplétudeCollecte, ErreurTransition, Estimation, EtatPlan,
    PlanRecherche, PLAFOND_GSC_LIGNES,
};
pub use regles::{
    detecter, detecter_robots_ia, regles_par_defaut, LigneGsc, Seuils, MECANISME_CANNIBALISATION,
    MECANISME_GAP, MECANISME_ROBOTS_IA, MECANISME_STRIKING,
};
