-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_findings_org_audit ON findings (org_id, audit_id);
