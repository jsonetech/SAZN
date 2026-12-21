-- Member constraints: the household's safety input becomes a server fact.
--
-- SAFETY.md section 5 defines the HCS over the constraints of each household
-- member (allergies, intolerances, diets, medical conditions, tastes). Until
-- this migration they had no storage: an evaluation could not know which
-- constraints it was computed from, so a stored verdict stayed trusted after
-- an allergy changed. The rows here are the input of the verdict, and
-- `recipes.constraints_snapshot_at` records the instant an evaluation read
-- them, so a cook can be refused when they changed afterwards
-- (`sazn-server::constraints`, `sazn-server::verified_cooks`).
--
-- # Reconciliation with the handoff spec
--
-- The spec's schema references `household_members(id)`, but migration 0006
-- gave that table the natural key `(household_id, uid)` and no surrogate id.
-- This migration uses a composite foreign key on those two columns instead of
-- adding a surrogate `id UUID`: the primary key already identifies a member
-- uniquely, an account belongs to at most one household (`uid` is UNIQUE), and
-- the endpoints address a member by account id, so an extra id would be a
-- second identity to keep in sync with no reader.
--
-- `kind` is the serde name of `sazn_safety::Severity` (the closed HCS enum) and
-- `severity` is its HCS rank, 0 (least severe, `preference`) to 5 (most
-- severe, `medical`). Both columns are kept because the handoff schema names
-- both, but they are not independent: the pairing check below makes a row
-- where the name and the rank disagree impossible, so the enum stays the only
-- source of the hierarchy.
--
-- `allergen` is the ASCII code of a `sazn_kkg::Allergen` (for example
-- `crustaceans`). The closed set lives in the KKG and is validated by the
-- endpoints, not repeated here: a new allergen must not need a migration, and
-- the KKG is the only source of allergen knowledge.

CREATE TABLE member_constraints (
  id UUID PRIMARY KEY,
  household_id UUID NOT NULL,
  member_uid TEXT NOT NULL,
  kind TEXT NOT NULL,
  allergen TEXT,
  severity SMALLINT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  modified_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- Leaving a household or deleting the account removes the member's
  -- constraints with it (PRIVACY.md: health data cascades with its owner).
  CONSTRAINT member_constraints_member_fkey
    FOREIGN KEY (household_id, member_uid)
    REFERENCES household_members (household_id, uid) ON DELETE CASCADE,
  CONSTRAINT member_constraints_kind CHECK (
    kind IN ('preference', 'dislike', 'diet', 'intolerance', 'allergy', 'medical')
  ),
  CONSTRAINT member_constraints_severity CHECK (severity BETWEEN 0 AND 5),
  -- The name and the rank are one fact, never two.
  CONSTRAINT member_constraints_kind_severity CHECK (
    (kind = 'preference' AND severity = 0)
    OR (kind = 'dislike' AND severity = 1)
    OR (kind = 'diet' AND severity = 2)
    OR (kind = 'intolerance' AND severity = 3)
    OR (kind = 'allergy' AND severity = 4)
    OR (kind = 'medical' AND severity = 5)
  ),
  CONSTRAINT member_constraints_allergen_required CHECK (
    kind NOT IN ('allergy', 'intolerance') OR allergen IS NOT NULL
  )
);

-- Reading one member's constraints and their newest modification.
CREATE INDEX member_constraints_member_idx
  ON member_constraints (household_id, member_uid);
CREATE INDEX member_constraints_modified_idx
  ON member_constraints (household_id, modified_at DESC);

-- `modified_at` is the freshness proof: an evaluation is refused when it is
-- older than the newest change. The trigger makes every future UPDATE bump it
-- even if a writer forgets, so the proof cannot silently go stale.
CREATE FUNCTION touch_member_constraints() RETURNS trigger AS $$
BEGIN
  NEW.modified_at = now();
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER member_constraints_touch
  BEFORE UPDATE ON member_constraints
  FOR EACH ROW EXECUTE FUNCTION touch_member_constraints();

-- The instant an evaluation read the household's constraints, stored next to
-- `safety_evaluation`. NULL means the evaluation predates constraint storage
-- and is treated as stale whenever a constraint exists.
ALTER TABLE recipes ADD COLUMN constraints_snapshot_at TIMESTAMPTZ;
