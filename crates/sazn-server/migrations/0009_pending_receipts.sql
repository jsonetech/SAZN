-- Pending receipts: a seal that succeeded is reused, never repeated.
--
-- `safety_evaluation::evaluate_and_store` seals the verdict through NexusZT
-- BEFORE the verdict row is written (the receipt id is a column of that
-- write). A failed write - a revision conflict, a dropped connection - would
-- otherwise orphan the sealed receipt: the NexusZT log is append-only and the
-- receipt is already in it, while the retry would seal a second leaf for the
-- same evaluation. This table remembers the sealed evaluation between the two
-- steps, so a retry of the same (recipe, constraints snapshot, recipe
-- checksum) reuses the receipt instead of sealing again. The row is deleted in
-- the same transaction that stores the verdict, so it only survives a failed
-- write; a write that fails for good (a void evaluation) deletes it too.
--
-- The key includes the recipe checksum and the constraints snapshot: a recipe
-- whose content or household constraints changed is a different evaluation and
-- must never reuse an older receipt. The engine and knowledge versions are
-- re-checked on reuse as well.
CREATE TABLE pending_receipts (
  recipe_id UUID NOT NULL REFERENCES recipes(id) ON DELETE CASCADE,
  -- NULL when the household has no constraint: the snapshot is unknown, not zero.
  constraints_snapshot_at TIMESTAMPTZ,
  recipe_checksum TEXT NOT NULL,
  engine_version TEXT NOT NULL,
  knowledge_version TEXT NOT NULL,
  -- The exact evaluation document the receipt's result hash commits to.
  evaluation JSONB NOT NULL,
  receipt_id BYTEA NOT NULL,
  sealed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  CONSTRAINT pending_receipts_receipt_id_len CHECK (octet_length(receipt_id) = 32),
  -- NULLS NOT DISTINCT (Postgres 15+): a recipe without constraints has a
  -- NULL snapshot, and two evaluations of it are still the same key.
  CONSTRAINT pending_receipts_key UNIQUE NULLS NOT DISTINCT
    (recipe_id, constraints_snapshot_at, recipe_checksum)
);
