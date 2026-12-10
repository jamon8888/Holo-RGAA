-- DC-12: every persisted audit artifact can be deleted with its client account.
-- Nullable keeps legacy/unscoped audits readable; account-scoped writers can
-- set the column and receive the same-org FK plus ON DELETE CASCADE.
DO $$
DECLARE
    table_name TEXT;
BEGIN
    FOREACH table_name IN ARRAY ARRAY[
        'audits', 'findings', 'checkpoints', 'audit_bundle_versions',
        'audit_logs', 'audit_batches'
    ] LOOP
        EXECUTE format('ALTER TABLE %I ADD COLUMN IF NOT EXISTS compte_id UUID', table_name);
        EXECUTE format(
            'CREATE INDEX IF NOT EXISTS %I ON %I (org_id, compte_id)',
            table_name || '_org_compte', table_name
        );
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = 'fk_' || table_name || '_compte'
              AND conrelid = table_name::regclass
        ) THEN
            EXECUTE format(
                'ALTER TABLE %I ADD CONSTRAINT %I FOREIGN KEY (org_id, compte_id) REFERENCES comptes_clients(org_id, id) ON DELETE CASCADE NOT VALID',
                table_name,
                'fk_' || table_name || '_compte'
            );
        END IF;
    END LOOP;
END $$;

-- Existing rows have no account owner and remain intentionally unassigned.
