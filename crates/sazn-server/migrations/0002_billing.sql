-- Stripe billing (R16): customer links, subscription state and processed
-- webhook events (BLUEPRINT §8.1).
-- No money is stored here: prices and amounts live in Stripe, and entitlement
-- derives from the resolved price id, never from a payload amount (RS-04).

-- One Stripe customer per account. Cascades with the account: deleting a
-- user removes the link (PRIVACY.md "Derechos").
CREATE TABLE stripe_customers (
  uid TEXT PRIMARY KEY REFERENCES users(uid) ON DELETE CASCADE,
  customer_id TEXT NOT NULL UNIQUE,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Mirror of the Stripe subscriptions that touch this deployment. `state` is
-- the normalized value entitlement reads; `stripe_status` keeps the raw
-- provider value for audit.
CREATE TABLE stripe_subscriptions (
  subscription_id TEXT PRIMARY KEY,
  uid TEXT NOT NULL REFERENCES users(uid) ON DELETE CASCADE,
  customer_id TEXT NOT NULL,
  state TEXT NOT NULL,                 -- none|active|past_due|canceled
  stripe_status TEXT NOT NULL,         -- raw Stripe status
  price_id TEXT,                      -- resolved price, never an amount
  current_period_end TIMESTAMPTZ,
  cancel_at_period_end BOOLEAN NOT NULL DEFAULT false,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX stripe_subscriptions_uid_idx ON stripe_subscriptions (uid);

-- Idempotency ledger for webhook deliveries: an event id is applied once.
-- No payload is stored, so no customer or card data is kept here.
CREATE TABLE stripe_webhook_events (
  event_id TEXT PRIMARY KEY,
  event_type TEXT NOT NULL,
  received_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
