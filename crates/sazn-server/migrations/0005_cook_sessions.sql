-- Cook sessions: the server owns the fact that a cook happened.
--
-- ADR-0017 recorded that `completed` and `feedback_present` were client
-- assertions because Cook Mode ran offline and no cook session was persisted
-- server-side. This table persists the session with integer-only progress, so
-- `POST /api/verified-cooks` reads both facts from the stored row instead of
-- the request body.
--
-- One open session per (account, recipe): reopening a cook resumes it.
-- Finished sessions stay as history, because one recipe is cooked many times.
-- Sessions are personal data: they cascade with the account and with the
-- recipe (PRIVACY.md).

CREATE TABLE cook_sessions (
  id UUID PRIMARY KEY,
  uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
  recipe_id UUID NOT NULL REFERENCES recipes(id) ON DELETE CASCADE,
  started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  completed_at TIMESTAMPTZ,
  feedback_present BOOLEAN NOT NULL DEFAULT false,
  feedback_rating_centi SMALLINT CHECK (feedback_rating_centi BETWEEN 0 AND 500),
  -- 0-based cursor on the recipe steps.
  step_index INT NOT NULL DEFAULT 0 CHECK (step_index >= 0),
  -- Highest step reached: completion needs every step visited.
  furthest_step INT NOT NULL DEFAULT 0 CHECK (furthest_step >= 0),
  -- Integer-only progress (RS-04): indexes of the checklist entries marked
  -- as prepared, and the timer state in whole seconds.
  checked_steps JSONB NOT NULL DEFAULT '[]'::jsonb,
  timers JSONB NOT NULL DEFAULT '[]'::jsonb,
  -- A feedback flag and its rating always agree.
  CONSTRAINT cook_sessions_feedback_rating CHECK (
    (feedback_present AND feedback_rating_centi IS NOT NULL)
    OR (NOT feedback_present AND feedback_rating_centi IS NULL)
  )
);

-- The verified-cook lookup and the GDPR export both read by account and
-- recipe.
CREATE INDEX cook_sessions_uid_recipe_idx ON cook_sessions (uid, recipe_id);

-- At most one cook in progress per account and recipe; a finished session is
-- history and does not block the next cook.
CREATE UNIQUE INDEX cook_sessions_one_open_idx ON cook_sessions (uid, recipe_id)
  WHERE completed_at IS NULL;

-- A verified cook is attested from exactly one completed session: the unique
-- index makes replaying the same session unable to inflate the count. Old
-- rows keep NULL (the column is nullable), so the constraint only binds new
-- ones; a session's attestation goes with the session.
ALTER TABLE verified_cooks ADD COLUMN cook_session_id UUID;
ALTER TABLE verified_cooks
  ADD CONSTRAINT verified_cooks_cook_session_fkey
  FOREIGN KEY (cook_session_id) REFERENCES cook_sessions(id) ON DELETE CASCADE;
CREATE UNIQUE INDEX verified_cooks_cook_session_idx
  ON verified_cooks (cook_session_id);
