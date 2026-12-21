-- Households and their members: the level-0 unit of SAZN.
--
-- DESIGN section 2 defines the household ("HOGAR, 2-6 miembros") as the
-- minimum unit of the social graph, and SAFETY.md evaluates a recipe per
-- household member. Until this migration the concept had no tables:
-- `recipes.household_id` was a free UUID with no owner and no members, so a
-- Verified Cook could only be recorded by the recipe owner and its
-- `household_ref` hash could not be tied to any membership.
--
-- The model is the smallest one the docs support (the ADR-style rationale
-- lives in `sazn-server::households`; the docs/DECISIONS.md entry is pending
-- because this change does not touch docs):
--
-- - One household per account: `household_members.uid` is UNIQUE, so an
--   account belongs to at most one household.
-- - Exactly one owner per household: `households.owner_uid` is UNIQUE and a
--   partial unique index keeps a single `owner` row per household.
-- - Membership targets an existing account by OIDC subject; the docs define
--   no email invitations, so none are modeled.

CREATE TABLE households (
  id UUID PRIMARY KEY,
  -- The owner is the only account that may mutate membership.
  owner_uid TEXT NOT NULL UNIQUE REFERENCES users(uid),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE household_members (
  household_id UUID NOT NULL REFERENCES households(id) ON DELETE CASCADE,
  -- One household per account: joining another one is a conflict.
  uid TEXT NOT NULL UNIQUE REFERENCES users(uid) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('owner', 'member')),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, uid)
);

-- At most one owner row per household (the role is written by the server).
CREATE UNIQUE INDEX household_members_one_owner_idx
  ON household_members (household_id) WHERE role = 'owner';

-- Reconcile the free-form `recipes.household_id` values that already exist.
-- Each distinct UUID becomes a household owned by the deterministic first
-- recipe owner (smallest uid), and every recipe owner is added as a member.
-- The UNIQUE(uid) rule can leave a later household without a member when one
-- account owned recipes in several households; Verified Cooks then fail
-- closed for those recipes instead of trusting an unverifiable household.
INSERT INTO households (id, owner_uid)
SELECT DISTINCT ON (r.household_id) r.household_id, r.owner_uid
  FROM recipes r
 WHERE r.household_id IS NOT NULL
 ORDER BY r.household_id, r.owner_uid;

INSERT INTO household_members (household_id, uid, role)
SELECT DISTINCT r.household_id,
       r.owner_uid,
       CASE WHEN r.owner_uid = h.owner_uid THEN 'owner' ELSE 'member' END
  FROM recipes r
  JOIN households h ON h.id = r.household_id
 WHERE r.household_id IS NOT NULL
ON CONFLICT DO NOTHING;

-- A recipe now points at a real household. Deleting the household (account
-- deletion of the last member) detaches the recipes instead of blocking the
-- erasure or leaving a dangling reference.
ALTER TABLE recipes
  ADD CONSTRAINT recipes_household_id_fkey
  FOREIGN KEY (household_id) REFERENCES households(id) ON DELETE SET NULL;
