-- no-transaction
-- Validate existing rows outside the backfill/ownership-column migration.
ALTER TABLE findings VALIDATE CONSTRAINT fk_findings_audit;
ALTER TABLE checkpoints VALIDATE CONSTRAINT fk_checkpoints_audit;
ALTER TABLE audit_bundle_versions VALIDATE CONSTRAINT fk_bundle_versions_audit;
ALTER TABLE audits VALIDATE CONSTRAINT fk_audits_org;
ALTER TABLE findings VALIDATE CONSTRAINT fk_findings_org;
ALTER TABLE checkpoints VALIDATE CONSTRAINT fk_checkpoints_org;
ALTER TABLE audit_bundle_versions VALIDATE CONSTRAINT fk_audit_bundle_versions_org;
ALTER TABLE audit_logs VALIDATE CONSTRAINT fk_audit_logs_org;
ALTER TABLE audit_batches VALIDATE CONSTRAINT fk_audit_batches_org;
ALTER TABLE api_keys VALIDATE CONSTRAINT fk_api_keys_org;

ALTER TABLE audits VALIDATE CONSTRAINT audits_org_id_not_null;
ALTER TABLE findings VALIDATE CONSTRAINT findings_org_id_not_null;
ALTER TABLE checkpoints VALIDATE CONSTRAINT checkpoints_org_id_not_null;
ALTER TABLE audit_bundle_versions VALIDATE CONSTRAINT versions_org_id_not_null;
ALTER TABLE audit_logs VALIDATE CONSTRAINT audit_logs_org_id_not_null;
ALTER TABLE audit_batches VALIDATE CONSTRAINT audit_batches_org_id_not_null;
ALTER TABLE api_keys VALIDATE CONSTRAINT api_keys_org_id_not_null;

ALTER TABLE audits ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE findings ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE checkpoints ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE audit_bundle_versions ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE audit_logs ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE audit_batches ALTER COLUMN org_id SET NOT NULL;
ALTER TABLE api_keys ALTER COLUMN org_id SET NOT NULL;

ALTER TABLE audits DROP CONSTRAINT audits_org_id_not_null;
ALTER TABLE findings DROP CONSTRAINT findings_org_id_not_null;
ALTER TABLE checkpoints DROP CONSTRAINT checkpoints_org_id_not_null;
ALTER TABLE audit_bundle_versions DROP CONSTRAINT versions_org_id_not_null;
ALTER TABLE audit_logs DROP CONSTRAINT audit_logs_org_id_not_null;
ALTER TABLE audit_batches DROP CONSTRAINT audit_batches_org_id_not_null;
ALTER TABLE api_keys DROP CONSTRAINT api_keys_org_id_not_null;

