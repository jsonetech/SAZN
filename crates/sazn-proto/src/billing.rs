//! Client-safe billing DTOs: the checkout and portal hand-offs.
//!
//! The client never decides entitlements (BLUEPRINT §8.1): it asks the
//! server to start a purchase and only receives the provider URL to visit.
//! Price ids, amounts, the Stripe secret key and the webhook secret stay on
//! the server. Nothing in this module can grant a plan by itself.

use alloc::string::String;

use serde::{Deserialize, Serialize};

/// Request to start a Plus checkout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutRequest {
    /// Billing interval: `monthly` or `yearly`. The server validates it.
    pub interval: String,
}

/// Checkout session created by the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutCreated {
    /// Provider session id.
    pub session_id: String,
    /// Hosted checkout page the client redirects to.
    pub url: String,
}

/// Billing portal session created by the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortalCreated {
    /// Hosted portal page the client redirects to.
    pub url: String,
}

#[cfg(test)]
mod tests {
    use super::{CheckoutCreated, CheckoutRequest, PortalCreated};

    #[test]
    fn checkout_request_round_trips_through_json() {
        let request = CheckoutRequest {
            interval: "monthly".into(),
        };
        let json = serde_json::to_string(&request);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        assert_eq!(
            serde_json::from_str::<CheckoutRequest>(&json).ok(),
            Some(request)
        );
    }

    #[test]
    fn checkout_and_portal_results_round_trip_without_numbers() {
        let checkout = CheckoutCreated {
            session_id: "cs_test_123".into(),
            url: "https://checkout.stripe.com/c/pay/cs_test_123".into(),
        };
        let json = serde_json::to_string(&checkout);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        // Every field is a string: there is no numeric (and so no float)
        // value on this wire shape (RS-04).
        let value: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        assert!(
            value
                .as_object()
                .is_some_and(|object| object.values().all(serde_json::Value::is_string)),
            "{json}"
        );
        assert_eq!(
            serde_json::from_str::<CheckoutCreated>(&json).ok(),
            Some(checkout)
        );

        let portal = PortalCreated {
            url: "https://billing.stripe.com/p/session/test".into(),
        };
        let json = serde_json::to_string(&portal);
        assert!(json.is_ok());
        let Ok(json) = json else { return };
        assert_eq!(
            serde_json::from_str::<PortalCreated>(&json).ok(),
            Some(portal)
        );
    }

    #[test]
    fn nothing_here_carries_a_price_amount_or_secret() {
        let json = serde_json::to_string(&CheckoutRequest {
            interval: "yearly".into(),
        })
        .unwrap_or_default();
        for forbidden in ["price", "amount", "secret", "key"] {
            assert!(!json.contains(forbidden), "{json}");
        }
    }
}
