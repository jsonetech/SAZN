-- Community reviews (DESIGN A.5.3, R18): the write side of the review screen.
-- One review per account and recipe: a second submission updates the first.
-- Ratings are centi-stars, an integer (RS-04); the text is capped in bytes.
-- `recipe_ref` is the recipe id as the client posts it (sazn-core RecipeId is
-- a numeric id today); it becomes a foreign key to recipes(id) once the id
-- spaces converge. Reviews are personal data: they cascade with the account.

CREATE TABLE recipe_reviews (
  id UUID PRIMARY KEY,
  uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
  recipe_ref TEXT NOT NULL,
  rating_centi SMALLINT NOT NULL CHECK (rating_centi BETWEEN 0 AND 500),
  body TEXT NOT NULL CHECK (octet_length(body) <= 2000),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (uid, recipe_ref)
);

CREATE INDEX recipe_reviews_recipe_idx
  ON recipe_reviews (recipe_ref, created_at DESC);
