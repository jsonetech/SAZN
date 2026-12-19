//! The 14 EU allergens as a closed enum.
//!
//! Regulation (EU) No 1169/2011, Annex II. The enum is closed on purpose: a
//! new allergen breaks every exhaustive `match` at compile time instead of
//! slipping through at runtime (SAFETY.md §4.1). Allergens are never strings.

/// One of the 14 allergens that must be declared under EU law.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Allergen {
    /// Cereals containing gluten: wheat, rye, barley, oats, spelt, ...
    Gluten,
    /// Crustaceans and crustacean products.
    Crustaceans,
    /// Eggs and egg products.
    Eggs,
    /// Fish and fish products.
    Fish,
    /// Peanuts and peanut products.
    Peanuts,
    /// Soybeans and soybean products.
    Soy,
    /// Milk and milk products, including lactose.
    Milk,
    /// Tree nuts: almond, hazelnut, walnut, cashew, pecan, brazil, pistachio, macadamia.
    Nuts,
    /// Celery and celery products.
    Celery,
    /// Mustard and mustard products.
    Mustard,
    /// Sesame seeds and sesame products.
    Sesame,
    /// Sulphur dioxide and sulphites above 10 mg/kg or 10 mg/l.
    Sulphites,
    /// Lupin and lupin products.
    Lupin,
    /// Molluscs and mollusc products.
    Molluscs,
}

impl Allergen {
    /// Every allergen, in declaration order.
    pub const ALL: [Self; 14] = [
        Self::Gluten,
        Self::Crustaceans,
        Self::Eggs,
        Self::Fish,
        Self::Peanuts,
        Self::Soy,
        Self::Milk,
        Self::Nuts,
        Self::Celery,
        Self::Mustard,
        Self::Sesame,
        Self::Sulphites,
        Self::Lupin,
        Self::Molluscs,
    ];

    /// Stable ASCII code used in receipts, logs and i18n keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Gluten => "gluten",
            Self::Crustaceans => "crustaceans",
            Self::Eggs => "eggs",
            Self::Fish => "fish",
            Self::Peanuts => "peanuts",
            Self::Soy => "soy",
            Self::Milk => "milk",
            Self::Nuts => "nuts",
            Self::Celery => "celery",
            Self::Mustard => "mustard",
            Self::Sesame => "sesame",
            Self::Sulphites => "sulphites",
            Self::Lupin => "lupin",
            Self::Molluscs => "molluscs",
        }
    }
}
