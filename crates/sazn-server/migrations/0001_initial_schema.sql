-- Initial SAZN server schema (DESIGN A.1.5).
-- Every numeric column is an integer: money is micro-USD (RS-04).

CREATE TABLE users (
  uid TEXT PRIMARY KEY,
  alias TEXT NOT NULL,
  locale TEXT NOT NULL DEFAULT 'es',
  entitlement_plan TEXT NOT NULL DEFAULT 'free',
  entitlement_expires_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE recipes (
  id UUID PRIMARY KEY,
  owner_uid TEXT NOT NULL REFERENCES users(uid),
  household_id UUID,
  title TEXT NOT NULL,
  content JSONB NOT NULL,
  checksum TEXT NOT NULL,
  safety_evaluation JSONB,
  safety_evaluated_at TIMESTAMPTZ,
  safety_engine_version TEXT,
  safety_knowledge_version TEXT,
  rts_label TEXT,
  visibility TEXT NOT NULL DEFAULT 'private',
  cook_count INT NOT NULL DEFAULT 0,
  last_cooked_at TIMESTAMPTZ,
  deleted_at TIMESTAMPTZ,
  rev INT NOT NULL DEFAULT 1,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Append-only credit ledger. `amount` is a whole number of micro-USD and
-- `idempotency_key` makes retries safe (the client never writes here).
CREATE TABLE ai_credits_ledger (
  id UUID PRIMARY KEY,
  uid TEXT NOT NULL REFERENCES users(uid),
  kind TEXT NOT NULL,                 -- grant|reserve|consume|refund|expire
  amount BIGINT NOT NULL,             -- integer (RS-04)
  capability TEXT,
  cost_micro_usd BIGINT,
  idempotency_key TEXT UNIQUE,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ai_credits_ledger_uid_created_idx
  ON ai_credits_ledger (uid, created_at DESC);

CREATE TABLE verified_cooks (
  id UUID PRIMARY KEY,
  recipe_id UUID NOT NULL REFERENCES recipes(id),
  household_ref BYTEA NOT NULL,
  all_members_safe BOOLEAN NOT NULL,
  rating_centi SMALLINT NOT NULL,
  completed BOOLEAN NOT NULL,
  feedback_present BOOLEAN NOT NULL,
  cooked_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE shopping_items (
  id UUID PRIMARY KEY,
  list_id UUID NOT NULL,
  canonical_id TEXT,
  name TEXT NOT NULL,
  quantity_num BIGINT,
  quantity_den INT,
  unit TEXT,
  checked BOOLEAN NOT NULL DEFAULT false,
  checked_at TIMESTAMPTZ,
  added_by TEXT NOT NULL,
  deleted_at TIMESTAMPTZ,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  rev INT NOT NULL DEFAULT 1
);

-- LISTEN/NOTIFY for the realtime SSE endpoints: one channel per shopping list.
CREATE FUNCTION notify_shopping() RETURNS trigger AS $$
BEGIN
  PERFORM pg_notify('shopping_' || NEW.list_id, row_to_json(NEW)::text);
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER shopping_notify
  AFTER INSERT OR UPDATE ON shopping_items
  FOR EACH ROW EXECUTE FUNCTION notify_shopping();
