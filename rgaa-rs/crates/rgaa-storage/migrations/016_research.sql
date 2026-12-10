-- F-AR-1/2/3 (#749) : Auto Research. Le plan est un livrable : son
-- approbation vit dans la page de revue (#573), pas ici — c'est pourquoi
-- aucun champ `approved_by` n'expose un acteur d'approbation hors bande.
CREATE TABLE research_plans (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL,
    compte_id UUID NOT NULL,
    statut TEXT NOT NULL CHECK (statut IN (
        'draft', 'estimated', 'pending_approval', 'approved',
        'running', 'completed', 'partially_completed', 'refused', 'cancelled')),
    description TEXT NOT NULL,
    marche TEXT NOT NULL,
    langue TEXT NOT NULL,
    concurrents TEXT[] NOT NULL DEFAULT '{}',
    seeds TEXT[] NOT NULL DEFAULT '{}',
    pages_cibles INTEGER NOT NULL CHECK (pages_cibles > 0),
    requetes INTEGER NOT NULL CHECK (requetes > 0),
    estimation_cout NUMERIC(10, 2) NOT NULL CHECK (estimation_cout >= 0),
    cout_reel NUMERIC(10, 2) NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ,
    FOREIGN KEY (org_id, compte_id) REFERENCES comptes_clients(org_id, id) ON DELETE CASCADE
);

CREATE INDEX research_plans_org_id_compte_id ON research_plans (org_id, compte_id);

-- D13/D18 : une observation par plan, requête et page ; la preuve porte son
-- degré de complétude (D15). Les impressions et positions viennent d'un
-- export GSC hashé, jamais du modèle (R8).
CREATE TABLE research_observations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    plan_id UUID NOT NULL,
    requete TEXT NOT NULL,
    page_url TEXT,
    impressions INTEGER NOT NULL CHECK (impressions >= 0),
    clics INTEGER NOT NULL CHECK (clics >= 0),
    position_moyenne REAL,
    preuve_sha256 CHAR(64) NOT NULL,
    tronque BOOLEAN NOT NULL DEFAULT false,
    collecte_le TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (plan_id) REFERENCES research_plans(id) ON DELETE CASCADE
);

CREATE INDEX research_observations_plan_id ON research_observations (plan_id);
CREATE UNIQUE INDEX research_observations_plan_requete_page ON research_observations (plan_id, requete, page_url);

-- Clusters (F-AR-3) et cibles éditoriales. Le type de cible est déduit de
-- l'observation, jamais décidé par le modèle.
CREATE TABLE research_clusters (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    plan_id UUID NOT NULL,
    requete_principale TEXT NOT NULL,
    requetes TEXT[] NOT NULL CHECK (cardinality(requetes) > 0),
    pages_communes TEXT[] NOT NULL DEFAULT '{}',
    impressions INTEGER NOT NULL DEFAULT 0,
    cible TEXT NOT NULL CHECK (cible IN ('maj_page', 'nouvelle_page', 'consolidation')),
    FOREIGN KEY (plan_id) REFERENCES research_plans(id) ON DELETE CASCADE
);

CREATE INDEX research_clusters_plan_id ON research_clusters (plan_id);
