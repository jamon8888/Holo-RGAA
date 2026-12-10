-- F-ONB-4 : mémoire éditoriale de l'agence, isolée par instance/organisation.
CREATE TABLE agence_memoires (
    org_id UUID PRIMARY KEY REFERENCES organizations(id) ON DELETE CASCADE,
    ton TEXT NOT NULL DEFAULT '',
    secteurs TEXT[] NOT NULL DEFAULT '{}',
    references_agence TEXT[] NOT NULL DEFAULT '{}',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
