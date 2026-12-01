-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_api_keys_org ON api_keys (org_id);
