//! Stripe webhook verification: signature, timestamp and typed events.
//!
//! Stripe authenticates every webhook with a `Stripe-Signature` header of the
//! form `t=<unix seconds>,v1=<hex HMAC>[,v1=<hex HMAC>...]`. The signed
//! message is `"{t}.{payload}"` and the key is the endpoint's webhook secret
//! (BLUEPRINT §8.1 rule 4). A valid signature proves the event came from
//! Stripe; the timestamp window bounds replay of an old captured request.
//!
//! Verification happens before the payload is parsed, and the comparison is
//! constant-time (`hmac::Mac::verify_slice`), so a forged signature leaks no
//! information through timing.

use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use sha2::Sha256;

use crate::billing::provider::BillingError;
use crate::billing::provider::{is_valid_provider_id, StripeSubscription, MAX_PROVIDER_ID_LEN};

/// Header carrying the webhook signature.
pub const SIGNATURE_HEADER: &str = "Stripe-Signature";

/// Default window, in seconds, in which an event timestamp is accepted.
pub const DEFAULT_TOLERANCE_S: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

/// Parsed `Stripe-Signature` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripeSignature {
    /// Unix seconds the sender claims the request was signed at.
    pub timestamp: i64,
    /// Hex HMAC-SHA256 candidates (`v1` entries; more than one during a
    /// secret rotation).
    pub signatures: Vec<String>,
}

/// Parses a `Stripe-Signature` header.
///
/// Unknown keys (`v0`, future versions) are ignored; `t` and at least one
/// `v1` are required.
///
/// # Errors
///
/// Returns [`BillingError::MalformedSignature`] when no `t` pair exists, when
/// `t` is not a Unix timestamp, or when there is no `v1` signature.
pub fn parse_signature_header(raw: &str) -> Result<StripeSignature, BillingError> {
    let mut timestamp: Option<i64> = None;
    let mut signatures: Vec<String> = Vec::new();
    for pair in raw.split(',') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        match key.trim() {
            "t" => {
                timestamp = Some(
                    value
                        .trim()
                        .parse::<i64>()
                        .map_err(|_| BillingError::MalformedSignature)?,
                );
            }
            "v1" => {
                let value = value.trim();
                if !value.is_empty() {
                    signatures.push(value.to_owned());
                }
            }
            _ => {}
        }
    }
    let timestamp = timestamp.ok_or(BillingError::MalformedSignature)?;
    if signatures.is_empty() {
        return Err(BillingError::MalformedSignature);
    }
    Ok(StripeSignature {
        timestamp,
        signatures,
    })
}

/// Verifies a `Stripe-Signature` header against the raw request body.
///
/// # Errors
///
/// Returns [`BillingError::MalformedSignature`] for an unparseable header,
/// [`BillingError::ExpiredTimestamp`] when `timestamp` is further than
/// `tolerance_s` from `now_epoch_s` in either direction, and
/// [`BillingError::InvalidSignature`] when no `v1` candidate matches.
pub fn verify_signature(
    secret: &str,
    payload: &[u8],
    header: &str,
    now_epoch_s: i64,
    tolerance_s: i64,
) -> Result<(), BillingError> {
    let signature = parse_signature_header(header)?;
    if now_epoch_s.abs_diff(signature.timestamp) > tolerance_s.unsigned_abs() {
        return Err(BillingError::ExpiredTimestamp);
    }
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|_| BillingError::InvalidSignature)?;
    mac.update(&signed_payload(signature.timestamp, payload));
    for candidate in &signature.signatures {
        if let Some(decoded) = hex_decode(candidate) {
            // `verify_slice` consumes the MAC; the clone keeps the loop
            // constant-time for every candidate.
            if mac.clone().verify_slice(&decoded).is_ok() {
                return Ok(());
            }
        }
    }
    Err(BillingError::InvalidSignature)
}

/// The exact message Stripe signs: `"{t}.{payload}"`.
fn signed_payload(timestamp: i64, payload: &[u8]) -> Vec<u8> {
    let mut signed = format!("{timestamp}.").into_bytes();
    signed.extend_from_slice(payload);
    signed
}

/// Builds the `Stripe-Signature` header value for `payload`.
///
/// Used by tests and by local webhook emulation (`stripe listen` without the
/// CLI): it needs the same webhook secret the server holds.
#[must_use]
pub fn signature_header(secret: &str, payload: &[u8], timestamp: i64) -> String {
    let digest = hmac_sha256_hex(secret, &signed_payload(timestamp, payload)).unwrap_or_default();
    format!("t={timestamp},v1={digest}")
}

/// Hex HMAC-SHA256 of `message` under `secret`.
fn hmac_sha256_hex(secret: &str, message: &[u8]) -> Result<String, BillingError> {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes())
        .map_err(|_| BillingError::InvalidSignature)?;
    mac.update(message);
    Ok(hex_encode(&mac.finalize().into_bytes()))
}

/// Lowercase hex of `bytes`.
fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// One hexadecimal digit.
fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Decodes an even-length hex string, `None` when it is not hex.
fn hex_decode(value: &str) -> Option<Vec<u8>> {
    if value.is_empty() {
        return None;
    }
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for [high, low] in pairs {
        out.push((nibble(*high)? << 4) | nibble(*low)?);
    }
    Some(out)
}

/// A Stripe event envelope. The inner object stays raw until
/// [`parse_event`] reads it as the shape its type promises.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StripeEvent {
    /// Provider event id (`evt_...`), the idempotency key.
    pub id: String,
    /// Event type (`checkout.session.completed`, ...).
    #[serde(rename = "type")]
    pub event_type: String,
    /// Event payload.
    pub data: EventData,
}

/// Event payload wrapper.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EventData {
    /// The object the event is about.
    pub object: serde_json::Value,
}

/// Completed checkout session as embedded in the event.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CheckoutSessionObject {
    /// Stripe customer, when one was attached.
    #[serde(default)]
    pub customer: Option<String>,
    /// Subscription created by the session.
    #[serde(default)]
    pub subscription: Option<String>,
    /// The account id the checkout was opened for.
    #[serde(default)]
    pub client_reference_id: Option<String>,
    /// `subscription` for Plus purchases, `payment` for one-off packs.
    #[serde(default)]
    pub mode: Option<String>,
}

/// The event types billing acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BillingEvent {
    /// A checkout finished; carry the session.
    CheckoutCompleted(CheckoutSessionObject),
    /// A subscription changed state.
    SubscriptionUpdated(StripeSubscription),
    /// A subscription was deleted (canceled for good).
    SubscriptionDeleted(StripeSubscription),
    /// A verified event billing does not act on; it is still recorded.
    Ignored(String),
}

/// Reads the envelope payload as the shape its type promises.
///
/// # Errors
///
/// Returns [`BillingError::MalformedEvent`] when the event id is unusable or
/// when the payload does not match the type's schema.
pub fn parse_event(event: &StripeEvent) -> Result<BillingEvent, BillingError> {
    if !is_valid_provider_id(&event.id) || event.id.len() > MAX_PROVIDER_ID_LEN {
        return Err(BillingError::MalformedEvent);
    }
    match event.event_type.as_str() {
        "checkout.session.completed" => {
            serde_json::from_value::<CheckoutSessionObject>(event.data.object.clone())
                .map(BillingEvent::CheckoutCompleted)
                .map_err(|_| BillingError::MalformedEvent)
        }
        "customer.subscription.updated" => {
            parse_subscription(&event.data.object).map(BillingEvent::SubscriptionUpdated)
        }
        "customer.subscription.deleted" => {
            parse_subscription(&event.data.object).map(BillingEvent::SubscriptionDeleted)
        }
        other => Ok(BillingEvent::Ignored(other.to_owned())),
    }
}

/// Reads one subscription object, rejecting empty or malformed identifiers.
fn parse_subscription(object: &serde_json::Value) -> Result<StripeSubscription, BillingError> {
    let subscription: StripeSubscription =
        serde_json::from_value(object.clone()).map_err(|_| BillingError::MalformedEvent)?;
    if !is_valid_provider_id(&subscription.id) || !is_valid_provider_id(&subscription.customer) {
        return Err(BillingError::MalformedEvent);
    }
    if subscription.status.is_empty() || subscription.status.len() > MAX_PROVIDER_ID_LEN {
        return Err(BillingError::MalformedEvent);
    }
    Ok(subscription)
}

#[cfg(test)]
mod tests {
    use super::{
        hex_decode, hex_encode, parse_event, parse_signature_header, signature_header,
        verify_signature, StripeEvent, DEFAULT_TOLERANCE_S,
    };
    use crate::billing::provider::BillingError;

    const SECRET: &str = "whsec_test_secret";
    const NOW: i64 = 1_700_000_000;
    const PAYLOAD: &[u8] = br#"{"id":"evt_1","type":"invoice.paid"}"#;

    #[test]
    fn hmac_matches_the_rfc_4231_vector() -> Result<(), BillingError> {
        // RFC 4231 case 2: key "Jefe", data "what do ya want for nothing?".
        assert_eq!(
            super::hmac_sha256_hex("Jefe", b"what do ya want for nothing?")?,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        Ok(())
    }

    #[test]
    fn hex_round_trips_and_rejects_garbage() {
        assert_eq!(hex_encode(&[0x00, 0x0F, 0xA1, 0xFF]), "000fa1ff");
        assert_eq!(hex_decode("000fa1ff"), Some(vec![0x00, 0x0F, 0xA1, 0xFF]));
        assert_eq!(hex_decode("000FA1FF"), Some(vec![0x00, 0x0F, 0xA1, 0xFF]));
        for bad in ["", "0", "zz", "0g"] {
            assert_eq!(hex_decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_freshly_signed_payload_verifies() {
        let header = signature_header(SECRET, PAYLOAD, NOW);
        assert_eq!(
            verify_signature(SECRET, PAYLOAD, &header, NOW, DEFAULT_TOLERANCE_S),
            Ok(())
        );
        // The window is symmetric: a slightly future timestamp also passes.
        assert_eq!(
            verify_signature(SECRET, PAYLOAD, &header, NOW + 10, DEFAULT_TOLERANCE_S),
            Ok(())
        );
    }

    #[test]
    fn a_tampered_payload_is_rejected() {
        let header = signature_header(SECRET, PAYLOAD, NOW);
        assert_eq!(
            verify_signature(
                SECRET,
                br#"{"id":"evt_1","type":"invoice.paid","extra":true}"#,
                &header,
                NOW,
                DEFAULT_TOLERANCE_S
            ),
            Err(BillingError::InvalidSignature)
        );
    }

    #[test]
    fn a_wrong_secret_is_rejected() {
        let header = signature_header(SECRET, PAYLOAD, NOW);
        assert_eq!(
            verify_signature("whsec_other", PAYLOAD, &header, NOW, DEFAULT_TOLERANCE_S),
            Err(BillingError::InvalidSignature)
        );
    }

    #[test]
    fn an_expired_or_future_timestamp_is_rejected() {
        let header = signature_header(SECRET, PAYLOAD, NOW);
        assert_eq!(
            verify_signature(
                SECRET,
                PAYLOAD,
                &header,
                NOW + DEFAULT_TOLERANCE_S + 1,
                DEFAULT_TOLERANCE_S
            ),
            Err(BillingError::ExpiredTimestamp)
        );
        assert_eq!(
            verify_signature(
                SECRET,
                PAYLOAD,
                &header,
                NOW - DEFAULT_TOLERANCE_S - 1,
                DEFAULT_TOLERANCE_S
            ),
            Err(BillingError::ExpiredTimestamp)
        );
        // Still inside the window.
        assert_eq!(
            verify_signature(
                SECRET,
                PAYLOAD,
                &header,
                NOW + DEFAULT_TOLERANCE_S,
                DEFAULT_TOLERANCE_S
            ),
            Ok(())
        );
    }

    #[test]
    fn malformed_headers_are_rejected() {
        for bad in [
            "",
            "v1=abcd",
            "t=not-a-number,v1=abcd",
            "t=1700000000",
            "t=1700000000,v1=",
        ] {
            assert_eq!(
                parse_signature_header(bad),
                Err(BillingError::MalformedSignature),
                "{bad}"
            );
        }
        let parsed = parse_signature_header("v0=old,t=1700000000,v1=aa,v1=bb");
        assert_eq!(
            parsed,
            Ok(super::StripeSignature {
                timestamp: 1_700_000_000,
                signatures: vec!["aa".to_owned(), "bb".to_owned()],
            })
        );
    }

    #[test]
    fn any_matching_v1_candidate_passes_rotation() {
        let good = signature_header(SECRET, PAYLOAD, NOW);
        let good_hex = good
            .split_once("v1=")
            .map(|(_, hex)| hex.to_owned())
            .unwrap_or_default();
        let header = format!("t={NOW},v1=deadbeef,v1={good_hex}");
        assert_eq!(
            verify_signature(SECRET, PAYLOAD, &header, NOW, DEFAULT_TOLERANCE_S),
            Ok(())
        );
    }

    fn envelope(event_type: &str, object: serde_json::Value) -> StripeEvent {
        StripeEvent {
            id: "evt_test_1".to_owned(),
            event_type: event_type.to_owned(),
            data: super::EventData { object },
        }
    }

    #[test]
    fn subscription_events_parse_with_price_and_period() {
        let object = serde_json::json!({
            "id": "sub_1",
            "customer": "cus_1",
            "status": "active",
            "current_period_end": 1_700_086_400_i64,
            "cancel_at_period_end": false,
            "items": { "data": [ { "price": { "id": "price_plus_monthly" } } ] }
        });
        let event = parse_event(&envelope("customer.subscription.updated", object));
        assert!(event.is_ok());
        let Ok(super::BillingEvent::SubscriptionUpdated(subscription)) = event else {
            return;
        };
        assert_eq!(subscription.id, "sub_1");
        assert_eq!(subscription.customer, "cus_1");
        assert_eq!(subscription.price_id(), Some("price_plus_monthly"));
        assert_eq!(subscription.period_end_epoch_s(), Some(1_700_086_400));
    }

    #[test]
    fn newer_api_period_end_on_the_item_is_understood() {
        let object = serde_json::json!({
            "id": "sub_1",
            "customer": "cus_1",
            "status": "active",
            "items": { "data": [ { "price": { "id": "price_1" }, "current_period_end": 42 } ] }
        });
        let Ok(super::BillingEvent::SubscriptionUpdated(subscription)) =
            parse_event(&envelope("customer.subscription.updated", object))
        else {
            return;
        };
        assert_eq!(subscription.period_end_epoch_s(), Some(42));
    }

    #[test]
    fn checkout_events_parse_the_linking_fields() {
        let object = serde_json::json!({
            "customer": "cus_1",
            "subscription": "sub_1",
            "client_reference_id": "user-1",
            "mode": "subscription"
        });
        let Ok(super::BillingEvent::CheckoutCompleted(checkout)) =
            parse_event(&envelope("checkout.session.completed", object))
        else {
            return;
        };
        assert_eq!(checkout.customer.as_deref(), Some("cus_1"));
        assert_eq!(checkout.subscription.as_deref(), Some("sub_1"));
        assert_eq!(checkout.client_reference_id.as_deref(), Some("user-1"));
        assert_eq!(checkout.mode.as_deref(), Some("subscription"));
    }

    #[test]
    fn unknown_event_types_are_ignored_not_failed() {
        let event = parse_event(&envelope("invoice.paid", serde_json::json!({})));
        assert_eq!(
            event,
            Ok(super::BillingEvent::Ignored("invoice.paid".to_owned()))
        );
    }

    #[test]
    fn malformed_events_are_rejected() {
        // A subscription event whose object is not a subscription.
        assert_eq!(
            parse_event(&envelope(
                "customer.subscription.updated",
                serde_json::json!({ "unexpected": true })
            )),
            Err(BillingError::MalformedEvent)
        );
        // A subscription with a path-like id never reaches a URL.
        assert_eq!(
            parse_event(&envelope(
                "customer.subscription.deleted",
                serde_json::json!({
                    "id": "sub/../x",
                    "customer": "cus_1",
                    "status": "canceled"
                })
            )),
            Err(BillingError::MalformedEvent)
        );
        // An empty event id cannot be used as an idempotency key.
        let mut event = envelope("invoice.paid", serde_json::json!({}));
        event.id = String::new();
        assert_eq!(parse_event(&event), Err(BillingError::MalformedEvent));
    }
}
