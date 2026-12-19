//! Credit ledger: integer micro-USD accounting with checked arithmetic.
//!
//! Postgres holds the append-only truth (`ai_credits_ledger`); this module
//! holds the pure projection used to decide requests and to assert the
//! invariants in tests. Every amount is a whole number of micro-USD (RS-04),
//! so no floats ever enter the path.

use sazn_core::num::MicroUsd;
use sqlx::{PgPool, Row};
use uuid::Uuid;

/// Kinds of ledger entries, mirroring the `kind` column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerKind {
    /// Credits added (purchase, allowance, admin).
    Grant,
    /// Credits moved from available to held before an AI call.
    Reserve,
    /// Held credits turned into spend once a call succeeds.
    Consume,
    /// Held credits returned to available (failed call, over-reservation).
    Refund,
    /// Available credits removed (expiry, chargeback).
    Expire,
}

impl LedgerKind {
    /// Database representation.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grant => "grant",
            Self::Reserve => "reserve",
            Self::Consume => "consume",
            Self::Refund => "refund",
            Self::Expire => "expire",
        }
    }

    /// Parses the database representation, `None` when unknown.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "grant" => Some(Self::Grant),
            "reserve" => Some(Self::Reserve),
            "consume" => Some(Self::Consume),
            "refund" => Some(Self::Refund),
            "expire" => Some(Self::Expire),
            _ => None,
        }
    }
}

/// Why a ledger operation is impossible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LedgerError {
    /// Not enough available credits.
    #[error("insufficient available credits: need {requested} microUSD, have {available}")]
    InsufficientFunds {
        /// Micro-USD needed.
        requested: u64,
        /// Micro-USD available.
        available: u64,
    },
    /// The operation touches more held credits than exist.
    #[error("operation exceeds held reservation: requested {requested} microUSD, held {held}")]
    ReservationExceeded {
        /// Micro-USD requested.
        requested: u64,
        /// Micro-USD currently held.
        held: u64,
    },
    /// The counter would wrap.
    #[error("credit counter overflow")]
    Overflow,
}

/// Running projection of a user's ledger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CreditsAccount {
    available: u64,
    held: u64,
    spent: u64,
}

impl CreditsAccount {
    /// Empty account.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Credits ready to be reserved.
    #[must_use]
    pub fn available(&self) -> MicroUsd {
        MicroUsd::new(self.available)
    }

    /// Credits reserved by in-flight AI calls.
    #[must_use]
    pub fn held(&self) -> MicroUsd {
        MicroUsd::new(self.held)
    }

    /// Credits definitively spent.
    #[must_use]
    pub fn spent(&self) -> MicroUsd {
        MicroUsd::new(self.spent)
    }

    /// Adds credits to the available balance.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::Overflow`] when the counter would wrap.
    pub fn grant(&mut self, amount: MicroUsd) -> Result<(), LedgerError> {
        self.available = self
            .available
            .checked_add(amount.value())
            .ok_or(LedgerError::Overflow)?;
        Ok(())
    }

    /// Moves credits from available to held.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::InsufficientFunds`] when the balance is short or
    /// [`LedgerError::Overflow`] when the held counter would wrap.
    pub fn reserve(&mut self, amount: MicroUsd) -> Result<(), LedgerError> {
        let available =
            self.available
                .checked_sub(amount.value())
                .ok_or(LedgerError::InsufficientFunds {
                    requested: amount.value(),
                    available: self.available,
                })?;
        let held = self
            .held
            .checked_add(amount.value())
            .ok_or(LedgerError::Overflow)?;
        self.available = available;
        self.held = held;
        Ok(())
    }

    /// Settles a reservation with the real cost: unused credits return to
    /// available, an excess is taken from available.
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::ReservationExceeded`] when `reserved` is larger
    /// than the held balance, [`LedgerError::InsufficientFunds`] when the
    /// excess cannot be covered, or [`LedgerError::Overflow`] on wrap.
    pub fn settle(&mut self, reserved: MicroUsd, actual: MicroUsd) -> Result<(), LedgerError> {
        if reserved.value() > self.held {
            return Err(LedgerError::ReservationExceeded {
                requested: reserved.value(),
                held: self.held,
            });
        }
        let held_after = self.held.saturating_sub(reserved.value());
        let available_after = if actual.value() <= reserved.value() {
            self.available
                .checked_add(reserved.value().saturating_sub(actual.value()))
                .ok_or(LedgerError::Overflow)?
        } else {
            let excess = actual.value().saturating_sub(reserved.value());
            self.available
                .checked_sub(excess)
                .ok_or(LedgerError::InsufficientFunds {
                    requested: excess,
                    available: self.available,
                })?
        };
        let spent_after = self
            .spent
            .checked_add(actual.value())
            .ok_or(LedgerError::Overflow)?;
        self.held = held_after;
        self.available = available_after;
        self.spent = spent_after;
        Ok(())
    }

    /// Returns held credits to available (failed call or over-reservation).
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::ReservationExceeded`] when `amount` exceeds the
    /// held balance or [`LedgerError::Overflow`] when available would wrap.
    pub fn refund(&mut self, amount: MicroUsd) -> Result<(), LedgerError> {
        let held =
            self.held
                .checked_sub(amount.value())
                .ok_or(LedgerError::ReservationExceeded {
                    requested: amount.value(),
                    held: self.held,
                })?;
        let available = self
            .available
            .checked_add(amount.value())
            .ok_or(LedgerError::Overflow)?;
        self.held = held;
        self.available = available;
        Ok(())
    }

    /// Removes available credits (expiry, chargeback).
    ///
    /// # Errors
    ///
    /// Returns [`LedgerError::InsufficientFunds`] when the balance is short.
    pub fn expire(&mut self, amount: MicroUsd) -> Result<(), LedgerError> {
        self.available =
            self.available
                .checked_sub(amount.value())
                .ok_or(LedgerError::InsufficientFunds {
                    requested: amount.value(),
                    available: self.available,
                })?;
        Ok(())
    }

    /// Replays one ledger entry onto the account.
    ///
    /// Settlement is expressed as `Consume(actual)` followed by
    /// `Refund(reserved - actual)` when the real cost is lower, or as
    /// `Reserve(delta)` before `Consume(actual)` when it is higher.
    ///
    /// # Errors
    ///
    /// Propagates the arithmetic error of the underlying operation.
    pub fn apply(&mut self, kind: LedgerKind, amount: MicroUsd) -> Result<(), LedgerError> {
        match kind {
            LedgerKind::Grant => self.grant(amount),
            LedgerKind::Reserve => self.reserve(amount),
            LedgerKind::Consume => {
                let held = self.held.checked_sub(amount.value()).ok_or(
                    LedgerError::ReservationExceeded {
                        requested: amount.value(),
                        held: self.held,
                    },
                )?;
                let spent = self
                    .spent
                    .checked_add(amount.value())
                    .ok_or(LedgerError::Overflow)?;
                self.held = held;
                self.spent = spent;
                Ok(())
            }
            LedgerKind::Refund => self.refund(amount),
            LedgerKind::Expire => self.expire(amount),
        }
    }
}

/// One row of `ai_credits_ledger`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    /// Primary key.
    pub id: Uuid,
    /// Owner (`users.uid`).
    pub uid: String,
    /// Entry kind.
    pub kind: LedgerKind,
    /// Whole micro-USD amount.
    pub amount: MicroUsd,
    /// Capability the entry pays for, when metered.
    pub capability: Option<String>,
    /// Caller-supplied deduplication key.
    pub idempotency_key: Option<String>,
}

/// Ledger persistence failures.
#[derive(Debug, thiserror::Error)]
pub enum LedgerQueryError {
    /// Postgres failed.
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    /// The replayed entries violate an invariant.
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    /// A stored amount is negative, which the projection cannot represent.
    #[error("ledger amount must be non-negative, found {0}")]
    NegativeAmount(i64),
    /// A stored kind is unknown.
    #[error("unknown ledger kind `{0}`")]
    UnknownKind(String),
    /// An amount does not fit the `BIGINT` column.
    #[error("ledger amount {0} microUSD does not fit in BIGINT")]
    AmountTooLarge(u64),
}

/// Appends `entry` unless its idempotency key already exists.
///
/// Returns `true` when the row was inserted.
///
/// # Errors
///
/// Returns [`LedgerQueryError`] when Postgres fails, the amount does not fit
/// in `BIGINT`, or the statement cannot be encoded.
pub async fn append_entry(pool: &PgPool, entry: &LedgerEntry) -> Result<bool, LedgerQueryError> {
    let amount = i64::try_from(entry.amount.value())
        .map_err(|_| LedgerQueryError::AmountTooLarge(entry.amount.value()))?;
    let result = sqlx::query(
        "INSERT INTO ai_credits_ledger (id, uid, kind, amount, capability, idempotency_key) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         ON CONFLICT (idempotency_key) DO NOTHING",
    )
    .bind(entry.id)
    .bind(&entry.uid)
    .bind(entry.kind.as_str())
    .bind(amount)
    .bind(entry.capability.as_deref())
    .bind(entry.idempotency_key.as_deref())
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Rebuilds a user's account from the ledger, in insertion order.
///
/// # Errors
///
/// Returns [`LedgerQueryError`] when Postgres fails, a stored row is
/// unreadable, or the replayed entries violate a ledger invariant.
pub async fn load_account(pool: &PgPool, uid: &str) -> Result<CreditsAccount, LedgerQueryError> {
    let rows = sqlx::query(
        "SELECT kind, amount FROM ai_credits_ledger WHERE uid = $1 ORDER BY created_at, id",
    )
    .bind(uid)
    .fetch_all(pool)
    .await?;
    let mut account = CreditsAccount::new();
    for row in rows {
        let kind: String = row.try_get("kind")?;
        let amount: i64 = row.try_get("amount")?;
        let kind = LedgerKind::parse(&kind).ok_or(LedgerQueryError::UnknownKind(kind))?;
        let amount = u64::try_from(amount).map_err(|_| LedgerQueryError::NegativeAmount(amount))?;
        account.apply(kind, MicroUsd::new(amount))?;
    }
    Ok(account)
}

#[cfg(test)]
mod tests {
    use sazn_core::num::MicroUsd;

    use super::{CreditsAccount, LedgerError, LedgerKind};

    fn usd(micro: u64) -> MicroUsd {
        MicroUsd::new(micro)
    }

    #[test]
    fn reserve_then_settle_returns_the_change() -> Result<(), LedgerError> {
        let mut account = CreditsAccount::new();
        account.grant(usd(1_000))?;
        account.reserve(usd(300))?;
        assert_eq!(account.available(), usd(700));
        assert_eq!(account.held(), usd(300));
        account.settle(usd(300), usd(250))?;
        assert_eq!(account.available(), usd(750));
        assert_eq!(account.held(), usd(0));
        assert_eq!(account.spent(), usd(250));
        Ok(())
    }

    #[test]
    fn settle_over_reservation_takes_from_available() -> Result<(), LedgerError> {
        let mut account = CreditsAccount::new();
        account.grant(usd(1_000))?;
        account.reserve(usd(100))?;
        account.settle(usd(100), usd(180))?;
        assert_eq!(account.available(), usd(820));
        assert_eq!(account.held(), usd(0));
        assert_eq!(account.spent(), usd(180));
        Ok(())
    }

    #[test]
    fn over_reservation_fails_without_mutating() {
        let mut account = CreditsAccount::new();
        assert_eq!(
            account.reserve(usd(10)),
            Err(LedgerError::InsufficientFunds {
                requested: 10,
                available: 0
            })
        );
        assert_eq!(account.available(), usd(0));
        assert_eq!(account.held(), usd(0));
    }

    #[test]
    fn settle_requires_a_matching_reservation() {
        let mut account = CreditsAccount::new();
        assert!(account.grant(usd(100)).is_ok());
        assert_eq!(
            account.settle(usd(10), usd(10)),
            Err(LedgerError::ReservationExceeded {
                requested: 10,
                held: 0
            })
        );
    }

    #[test]
    fn counters_never_wrap() {
        let mut account = CreditsAccount::new();
        assert!(account.grant(usd(u64::MAX)).is_ok());
        assert_eq!(account.grant(usd(1)), Err(LedgerError::Overflow));
    }

    #[test]
    fn replay_matches_the_primitive_flow() -> Result<(), LedgerError> {
        let mut account = CreditsAccount::new();
        account.apply(LedgerKind::Grant, usd(1_000))?;
        account.apply(LedgerKind::Reserve, usd(300))?;
        account.apply(LedgerKind::Consume, usd(250))?;
        account.apply(LedgerKind::Refund, usd(50))?;
        assert_eq!(account.available(), usd(750));
        assert_eq!(account.held(), usd(0));
        assert_eq!(account.spent(), usd(250));
        account.apply(LedgerKind::Expire, usd(50))?;
        assert_eq!(account.available(), usd(700));
        Ok(())
    }

    #[test]
    fn ledger_kinds_round_trip() {
        for kind in [
            LedgerKind::Grant,
            LedgerKind::Reserve,
            LedgerKind::Consume,
            LedgerKind::Refund,
            LedgerKind::Expire,
        ] {
            assert_eq!(LedgerKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(LedgerKind::parse("chargeback"), None);
    }
}
