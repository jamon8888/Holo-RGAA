//! Clustering par co-rank GSC (F-AR-3, ADR-103) : aucun MinHash, aucun graphe
//! externe, aucune sémantique. Deux requêtes sont groupées si elles pointent
//! vers les mêmes pages réellement observées.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Une requête et les pages sur lesquelles GSC l'a vue (URL réelles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub requete: String,
    pub pages: BTreeSet<String>,
    pub impressions: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReglesClustering {
    /// Nombre minimal d'URL partagées.
    pub min_urls_communes: usize,
    /// Jaccard minimal, en complément du nombre d'URL (0.0 à 1.0).
    pub jaccard_min: f64,
}

impl Default for ReglesClustering {
    fn default() -> Self {
        Self {
            min_urls_communes: 3,
            jaccard_min: 0.3,
        }
    }
}

/// Cible éditoriale déduite de l'observation, jamais décidée par le modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cible {
    /// Une page existe déjà et reçoit des impressions.
    MajPage,
    /// Aucune page observée : gap de couverture.
    NouvellePage,
    /// Plusieurs pages du site_rankent sur la même requête.
    Consolidation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cluster {
    pub requete_principale: String,
    pub requetes: Vec<String>,
    pub pages_communes: Vec<String>,
    pub impressions: u64,
    pub cible: Cible,
}

fn racine(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn unir(parent: &mut [usize], a: usize, b: usize) {
    let ra = racine(parent, a);
    let rb = racine(parent, b);
    if ra != rb {
        parent[rb.max(ra)] = ra.min(rb);
    }
}

/// Regroupe les observations en cibles d'articles déterministes.
///
/// Les doublons de requête sont conservés tels quels ; l'appelant doit fournir
/// une observation par requête. L'ordre de sortie est stable (impressions
/// décroissantes, puis requête principale alphabétique).
#[must_use]
pub fn clusteriser(observations: &[Observation], regles: &ReglesClustering) -> Vec<Cluster> {
    let mut obs = observations.to_vec();
    obs.sort_by(|a, b| a.requete.cmp(&b.requete));
    let mut parent: Vec<usize> = (0..obs.len()).collect();

    for i in 0..obs.len() {
        for j in (i + 1)..obs.len() {
            let communs = obs[i].pages.intersection(&obs[j].pages).count();
            let union = obs[i].pages.union(&obs[j].pages).count();
            let jaccard = if union == 0 {
                0.0
            } else {
                communs as f64 / union as f64
            };
<<<<<<< HEAD
            // Minor 3: require at least one shared URL before applying thresholds
            if communs > 0 && (communs >= regles.min_urls_communes || jaccard >= regles.jaccard_min)
            {
=======
            if communs >= regles.min_urls_communes || jaccard >= regles.jaccard_min {
>>>>>>> 34599868 (feat(research): noyau Auto Research — plan, co-rank et constats (F-AR))
                unir(&mut parent, i, j);
            }
        }
    }

    let mut groupes: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..obs.len() {
        groupes.entry(racine(&mut parent, i)).or_default().push(i);
    }

    let mut clusters: Vec<Cluster> = groupes
        .into_values()
        .map(|indices| {
            let principal = indices
                .iter()
                .max_by(|a, b| {
                    obs[**a]
                        .impressions
                        .cmp(&obs[**b].impressions)
                        .then_with(|| obs[**b].requete.cmp(&obs[**a].requete))
                })
                .copied()
                .unwrap_or(0);
            let pages_communes: BTreeSet<String> = indices
                .iter()
                .skip(1)
                .fold(obs[indices[0]].pages.clone(), |commun, i| {
                    commun.intersection(&obs[*i].pages).cloned().collect()
                });
<<<<<<< HEAD
<<<<<<< HEAD
            // Major 1: empty intersection does NOT mean unobserved.
            // - If ALL members have empty pages → NouvellePage (gap).
            // - If some have pages but intersection is empty → Consolidation (divergent pages).
            // - If intersection non-empty → MajPage (shared page) or Consolidation if any has >1 page.
            let all_empty = indices.iter().all(|i| obs[*i].pages.is_empty());
            let any_multi = indices.iter().any(|i| obs[*i].pages.len() > 1);
            let cible = if all_empty {
                Cible::NouvellePage
            } else if any_multi || pages_communes.is_empty() {
=======
            let cible = if pages_communes.is_empty() {
=======
            // Une chaîne de requêtes liées deux à deux peut n'avoir aucune page
            // commune à toutes : seul un cluster sans aucune page est un gap.
            let cible = if indices.iter().all(|i| obs[*i].pages.is_empty()) {
>>>>>>> a44ab7c5 (fix(auto-research): borne max_lignes exacte, export tronqué signalé, gap de cluster)
                Cible::NouvellePage
            } else if indices.iter().any(|i| obs[*i].pages.len() > 1) {
>>>>>>> 34599868 (feat(research): noyau Auto Research — plan, co-rank et constats (F-AR))
                Cible::Consolidation
            } else {
                Cible::MajPage
            };
            Cluster {
                requete_principale: obs[principal].requete.clone(),
                requetes: indices.iter().map(|i| obs[*i].requete.clone()).collect(),
                pages_communes: pages_communes.into_iter().collect(),
                impressions: indices.iter().map(|i| obs[*i].impressions).sum(),
                cible,
            }
        })
        .collect();
    clusters.sort_by(|a, b| {
        b.impressions
            .cmp(&a.impressions)
            .then_with(|| a.requete_principale.cmp(&b.requete_principale))
    });
    clusters
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(requete: &str, pages: &[&str], impressions: u64) -> Observation {
        Observation {
            requete: requete.into(),
            pages: pages.iter().map(|p| (*p).into()).collect(),
            impressions,
        }
    }

    #[test]
    fn groupement_par_urls_reelles_et_rejouabilite() {
        let observations = vec![
            obs("calculateur audio", &["/a", "/b", "/c"], 900),
            obs("duree ecoute livre", &["/b", "/c", "/d"], 500),
            obs("meilleur casque", &["/x"], 100),
            obs("vitesse lecture", &[], 80),
        ];
        let clusters = clusteriser(&observations, &ReglesClustering::default());
        assert_eq!(clusters.len(), 3);
        assert_eq!(
            clusters[0].requetes,
            ["calculateur audio", "duree ecoute livre"]
        );
        assert_eq!(clusters[0].requete_principale, "calculateur audio");
        assert_eq!(clusters[0].pages_communes, ["/b", "/c"]);
        assert_eq!(clusters[0].cible, Cible::Consolidation);
        assert_eq!(clusters[1].cible, Cible::MajPage);
        assert_eq!(clusters[2].cible, Cible::NouvellePage);
        assert_eq!(
            clusters,
            clusteriser(&observations, &ReglesClustering::default())
        );
    }

    #[test]
<<<<<<< HEAD
<<<<<<< HEAD
=======
>>>>>>> a44ab7c5 (fix(auto-research): borne max_lignes exacte, export tronqué signalé, gap de cluster)
    fn chaine_sans_page_commune_n_est_pas_un_gap() {
        // a-b et b-c sont liées (Jaccard 1/3), a et c ne partagent rien.
        let observations = vec![
            obs("a", &["/1", "/2"], 30),
            obs("b", &["/2", "/3"], 20),
            obs("c", &["/3", "/4"], 10),
        ];
        let clusters = clusteriser(&observations, &ReglesClustering::default());
        assert_eq!(clusters.len(), 1);
        assert!(clusters[0].pages_communes.is_empty());
        assert_eq!(clusters[0].cible, Cible::Consolidation);
    }

    #[test]
<<<<<<< HEAD
=======
>>>>>>> 34599868 (feat(research): noyau Auto Research — plan, co-rank et constats (F-AR))
=======
>>>>>>> a44ab7c5 (fix(auto-research): borne max_lignes exacte, export tronqué signalé, gap de cluster)
    fn seuil_configurable_sans_surprise() {
        let observations = vec![obs("a", &["/1", "/2"], 10), obs("b", &["/1", "/3"], 9)];
        assert_eq!(
            clusteriser(&observations, &ReglesClustering::default()).len(),
            1
        );
        let strict = ReglesClustering {
            min_urls_communes: 3,
            jaccard_min: 0.9,
        };
        assert_eq!(clusteriser(&observations, &strict).len(), 2);
    }
}
