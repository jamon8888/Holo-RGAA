-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_bundle_versions_org_audit ON audit_bundle_versions (org_id, audit_id);
