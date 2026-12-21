//! SAZN corpus gap scan (F9).
//!
//! Crosses coverage, source tiers and K3 thresholds into a prioritized
//! discovery frontier. Scores are integers in basis points (`0..=10_000`).

#![allow(clippy::module_name_repetitions)]

pub mod countries;
pub mod frontier;
pub mod scanner;

pub use countries::{
    all_home_countries, country_meta, home_countries, threshold_for, tier_of, variant_of,
    CountryMeta, VARIANTS,
};
pub use frontier::{write_coverage, write_frontier, write_plan, write_report, FrontierStateEntry};
pub use scanner::{
    coverage_csv, priority_bp, read_coverage, read_tiers, run_gapscan, CatGap, CountryGap,
    CoverageRow, FrontierItem, GapAction, GapScanReport, TierSource, VariantSummary,
};
