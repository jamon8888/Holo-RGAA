-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_audit_logs_org_audit ON audit_logs (org_id, audit_id);
