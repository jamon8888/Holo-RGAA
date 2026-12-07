-- F-OPP-5 : cycle de vie saisi par l'agence. Aucun montant : les prix restent au catalogue (R9).
CREATE TABLE opportunites (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL,
    compte_id UUID NOT NULL,
    regle_id TEXT NOT NULL,
    offre_id TEXT NOT NULL,
    actif TEXT NOT NULL,
    levier_id TEXT NOT NULL,
    preuves TEXT[] NOT NULL CHECK (cardinality(preuves) > 0),
    etat TEXT NOT NULL CHECK (etat IN ('proposee', 'presentee', 'devis', 'gagnee', 'perdue')),
    proposee_le TIMESTAMPTZ NOT NULL,
    presentee_le TIMESTAMPTZ,
    devis_le TIMESTAMPTZ,
    cloture_le TIMESTAMPTZ,
    motif_perte TEXT,
    FOREIGN KEY (org_id, compte_id) REFERENCES comptes_clients(org_id, id) ON DELETE CASCADE,
    CHECK ((etat = 'perdue') = (motif_perte IS NOT NULL))
);

CREATE INDEX opportunites_org_id_compte_id ON opportunites (org_id, compte_id);
-- Une seule opportunité ouverte par règle et actif, pour ne pas gonfler O2.
CREATE UNIQUE INDEX opportunites_ouverte ON opportunites (org_id, compte_id, regle_id, actif)
    WHERE etat NOT IN ('gagnee', 'perdue');
