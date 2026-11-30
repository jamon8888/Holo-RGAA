-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_checkpoints_org_audit ON checkpoints (org_id, audit_id);
