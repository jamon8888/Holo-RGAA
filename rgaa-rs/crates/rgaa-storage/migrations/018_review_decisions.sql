CREATE TABLE review_decisions (
    id UUID PRIMARY KEY,
    org_id UUID NOT NULL,
    account TEXT NOT NULL,
    evidence_digest TEXT,
    control_version TEXT,
    signature TEXT NOT NULL,
    decision JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX review_decisions_org_created_at ON review_decisions (org_id, created_at DESC);
