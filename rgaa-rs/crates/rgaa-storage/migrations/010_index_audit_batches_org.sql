-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_audit_batches_org ON audit_batches (org_id);
