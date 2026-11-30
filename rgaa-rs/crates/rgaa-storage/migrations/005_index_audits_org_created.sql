-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_audits_org_created ON audits (org_id, created_at DESC);
