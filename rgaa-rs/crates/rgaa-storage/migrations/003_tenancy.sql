-- Multi-organization tenancy.
--
-- Every pre-existing row (audits and every child table, plus API keys) is
-- moved into one legacy organization. Unscoped writers (orchestrator, CLI,
-- MCP) keep working: the org_id columns carry a DEFAULT of that legacy org,
-- so an INSERT that does not name an owner lands in the same place rather
-- than becoming an unowned row. Scoped writers name their org explicitly and
-- are filtered by it on every read/write.
--
-- The legacy id is a fixed identifier, not a secret. Keeping it as a literal
-- here and in `rgaa-storage` means the migration and the code agree without a
-- lookup or config flag.

CREATE TABLE IF NOT EXISTS organizations (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    plan TEXT NOT NULL DEFAULT 'free',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

INSERT INTO organizations (id, name, plan)
VALUES ('00000000-0000-0000-0000-000000000001', 'Legacy', 'free')
ON CONFLICT (id) DO NOTHING;

-- Ownership columns. Kept nullable during backfill, then defaulted and made
-- NOT NULL so no future row can escape tenancy.
ALTER TABLE audits ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE findings ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE checkpoints ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE audit_bundle_versions ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE audit_logs ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE audit_batches ADD COLUMN IF NOT EXISTS org_id UUID;
ALTER TABLE api_keys ADD COLUMN IF NOT EXISTS org_id UUID;

UPDATE audits SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE findings SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE checkpoints SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE audit_bundle_versions SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE audit_logs SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE audit_batches SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;
UPDATE api_keys SET org_id = '00000000-0000-0000-0000-000000000001' WHERE org_id IS NULL;

ALTER TABLE audits ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE findings ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE checkpoints ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE audit_bundle_versions ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE audit_logs ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE audit_batches ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';
ALTER TABLE api_keys ALTER COLUMN org_id SET DEFAULT '00000000-0000-0000-0000-000000000001';

-- Archive before adding the FK/cascade. A child row whose parent is gone must
-- survive as evidence of the pre-tenancy data; if we added ON DELETE CASCADE
-- first, the first delete (or the FK validation itself) would silently drop
-- it. `LIKE` copies columns/types/NOT NULL but not the PK, unique constraints
-- or indexes, so archived rows can never collide with live ones.
CREATE TABLE IF NOT EXISTS archived_findings (LIKE findings INCLUDING DEFAULTS);
CREATE TABLE IF NOT EXISTS archived_checkpoints (LIKE checkpoints INCLUDING DEFAULTS);
CREATE TABLE IF NOT EXISTS archived_audit_bundle_versions (LIKE audit_bundle_versions INCLUDING DEFAULTS);
ALTER TABLE archived_findings ADD COLUMN IF NOT EXISTS archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW();
ALTER TABLE archived_checkpoints ADD COLUMN IF NOT EXISTS archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW();
ALTER TABLE archived_audit_bundle_versions ADD COLUMN IF NOT EXISTS archived_at TIMESTAMPTZ NOT NULL DEFAULT NOW();

INSERT INTO archived_findings
SELECT f.*, NOW() FROM findings f
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = f.audit_id
);
DELETE FROM findings f
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = f.audit_id
);

INSERT INTO archived_checkpoints
SELECT c.*, NOW() FROM checkpoints c
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = c.audit_id
);
DELETE FROM checkpoints c
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = c.audit_id
);

INSERT INTO archived_audit_bundle_versions
SELECT v.*, NOW() FROM audit_bundle_versions v
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = v.audit_id
);
DELETE FROM audit_bundle_versions v
WHERE NOT EXISTS (
    SELECT 1 FROM audits a WHERE a.id = v.audit_id
);

-- Parent ids stay TEXT: bundle audit ids are caller-supplied strings and
-- must remain so. The FK only constrains child -> existing parent.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_findings_audit' AND conrelid = 'findings'::regclass) THEN
        ALTER TABLE findings ADD CONSTRAINT fk_findings_audit
            FOREIGN KEY (audit_id) REFERENCES audits(id) ON DELETE CASCADE NOT VALID;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_checkpoints_audit' AND conrelid = 'checkpoints'::regclass) THEN
        ALTER TABLE checkpoints ADD CONSTRAINT fk_checkpoints_audit
            FOREIGN KEY (audit_id) REFERENCES audits(id) ON DELETE CASCADE NOT VALID;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'fk_bundle_versions_audit' AND conrelid = 'audit_bundle_versions'::regclass) THEN
        ALTER TABLE audit_bundle_versions ADD CONSTRAINT fk_bundle_versions_audit
            FOREIGN KEY (audit_id) REFERENCES audits(id) ON DELETE CASCADE NOT VALID;
    END IF;
END $$;

DO $$
DECLARE
    table_name TEXT;
BEGIN
    FOREACH table_name IN ARRAY ARRAY[
        'audits', 'findings', 'checkpoints', 'audit_bundle_versions',
        'audit_logs', 'audit_batches', 'api_keys'
    ] LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = 'fk_' || table_name || '_org'
              AND conrelid = table_name::regclass
        ) THEN
            EXECUTE format(
                'ALTER TABLE %I ADD CONSTRAINT %I FOREIGN KEY (org_id) REFERENCES organizations(id) NOT VALID',
                table_name,
                'fk_' || table_name || '_org'
            );
        END IF;
    END LOOP;
END $$;

-- Let the follow-up migration validate these checks before PostgreSQL applies
-- the metadata-only NOT NULL flags, avoiding a repeated table scan here.
ALTER TABLE audits ADD CONSTRAINT audits_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE findings ADD CONSTRAINT findings_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE checkpoints ADD CONSTRAINT checkpoints_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE audit_bundle_versions ADD CONSTRAINT versions_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE audit_logs ADD CONSTRAINT audit_logs_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE audit_batches ADD CONSTRAINT audit_batches_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;
ALTER TABLE api_keys ADD CONSTRAINT api_keys_org_id_not_null CHECK (org_id IS NOT NULL) NOT VALID;

-- Bootstrap secret is accepted only until the first admin key is issued.
-- The flag is sticky: revoking that key must not re-open the bootstrap path.
CREATE TABLE IF NOT EXISTS admin_bootstrap (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    consumed BOOLEAN NOT NULL DEFAULT FALSE
);
INSERT INTO admin_bootstrap (singleton, consumed) VALUES (TRUE, FALSE)
ON CONFLICT (singleton) DO NOTHING;
UPDATE admin_bootstrap SET consumed = TRUE
WHERE singleton = TRUE AND EXISTS (
    SELECT 1 FROM api_keys WHERE 'admin:*' = ANY(scopes) OR '*' = ANY(scopes)
);
