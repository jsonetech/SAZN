-- Verified Cooks belong to an account.
--
-- 0001 created `verified_cooks` from the DESIGN A.1.5 sketch without any link
-- to `users`: the server could not tell whose cook a row was, so the Verified
-- Cook gate (DESIGN A.5.3, "solo quien tiene Verified Cook puede valorar")
-- lived only in the UI and a client could fabricate it. The server now owns
-- the fact: every row names the account that cooked.
--
-- Backfill: a cook recorded before this migration is attributed to the owner
-- of the recipe it was cooked from, the only account the old row could have
-- belonged to. No production code inserts verified cooks yet (Cook Mode runs
-- in the client and no cook session is persisted server-side), so in practice
-- the table is empty and this step is a no-op; it keeps a development database
-- with rows valid instead of failing the NOT NULL below.

ALTER TABLE verified_cooks ADD COLUMN uid TEXT;

UPDATE verified_cooks v
   SET uid = r.owner_uid
  FROM recipes r
 WHERE r.id = v.recipe_id;

ALTER TABLE verified_cooks ALTER COLUMN uid SET NOT NULL;

-- Account deletion removes the account's cooks with it (PRIVACY.md rights).
ALTER TABLE verified_cooks
  ADD CONSTRAINT verified_cooks_uid_fkey
  FOREIGN KEY (uid) REFERENCES users(uid) ON DELETE CASCADE;

-- The review gate asks exactly "does this account have a cook of this
-- recipe", and the GDPR export reads by account: one index serves both.
CREATE INDEX verified_cooks_uid_recipe_idx ON verified_cooks (uid, recipe_id);

-- A deleted recipe takes its cook records with it, whichever account cooked
-- them: a cook of a recipe that no longer exists can neither be exported nor
-- counted. This replaces the implicit NO ACTION of 0001 (default constraint
-- name of its inline single-column foreign key).
ALTER TABLE verified_cooks DROP CONSTRAINT verified_cooks_recipe_id_fkey;
ALTER TABLE verified_cooks
  ADD CONSTRAINT verified_cooks_recipe_id_fkey
  FOREIGN KEY (recipe_id) REFERENCES recipes(id) ON DELETE CASCADE;
