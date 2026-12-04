CREATE TABLE comptes_clients (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
    nom TEXT NOT NULL CHECK (length(trim(nom)) BETWEEN 1 AND 200),
    hote_import TEXT,
    statut TEXT NOT NULL DEFAULT 'prospect' CHECK (statut IN ('prospect', 'client')),
    mandat_portees TEXT[] NOT NULL DEFAULT '{}',
    mandat_date DATE,
    mandat_signataire TEXT,
    mandat_document TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (org_id, id),
    UNIQUE (org_id, hote_import),
    CHECK ((mandat_date IS NULL AND mandat_signataire IS NULL AND mandat_document IS NULL AND cardinality(mandat_portees) = 0)
        OR (mandat_date IS NOT NULL AND mandat_signataire IS NOT NULL AND mandat_document IS NOT NULL AND cardinality(mandat_portees) > 0))
);

CREATE TABLE actifs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL,
    compte_id UUID NOT NULL,
    type TEXT NOT NULL CHECK (type IN ('url', 'domaine', 'depot')),
    valeur TEXT NOT NULL CHECK (length(trim(valeur)) BETWEEN 1 AND 2048),
    hote TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (org_id, compte_id) REFERENCES comptes_clients(org_id, id) ON DELETE CASCADE,
    UNIQUE (org_id, compte_id, type, valeur)
);

CREATE INDEX comptes_clients_org_id_created ON comptes_clients (org_id, created_at DESC);
CREATE INDEX actifs_org_id_compte_id ON actifs (org_id, compte_id);
CREATE INDEX actifs_org_id_hote ON actifs (org_id, hote) WHERE type = 'url';
