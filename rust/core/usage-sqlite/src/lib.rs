//! Hermes Router usage records, query specifications, attribution, and SQLite persistence.
//!
//! The host schema and reporting policy live together here. Historical DDL remains
//! in the host migration chain; `UsageSpecExec` preserves the query API.

pub mod attribution;
pub mod call_logs;
pub mod call_matches;
pub mod client_registry;
pub mod rankings;
pub mod raw_rows;
pub mod reporter;
pub mod reward_queries;
pub mod settings;
pub mod spec;
pub mod spec_exec;
pub mod spec_tests;
pub mod vendor_registry;

pub use attribution::{AttributionExistence, AttributionMask};
pub use call_logs::{CallLog, CredentialOwnership};
pub use spec::{
    format_bucket, like_escape, Grain, GroupDim, GroupSummary, ModelSummary, SeriesCell, Track,
    TzParseError, TzRules, UsageDims, UsagePoint, UsageRange, UsageScope, UsageSourceRow,
    UsageSources, UsageSpec, UsageSummary,
};

/// Host failure sources, shared by query filters and record writers.
pub const ERROR_SOURCES: [&str; 6] = [
    "client", "offer", "routing", "driver", "upstream", "platform",
];

/// Protective rejections excluded from the host success-rate denominator.
pub const PROTECTION_REJECTION_CODES: [&str; 5] = [
    "rate_limit_exceeded",
    "quota_exceeded",
    "concurrency_limit_exceeded",
    "provider_capacity_exhausted",
    "provider_credential_cooling",
];

pub use client_registry::{
    classify as classify_client, name_of as client_name_of, reload as reload_client_registry,
};
pub use rankings::{ranking_envelope, RankMetric, SeriesGranularity, RANK_TOP};
pub use reporter::SqliteUsageReporter;
pub use reward_queries::{
    calls_of_user_since, client_call_count, client_called, clients_called_of_user, tokens_of_user,
    total_tokens,
};
pub use spec_exec::UsageSpecExec;
pub use vendor_registry::{
    classify as classify_model_vendor, name_of as model_vendor_name_of,
    reload as reload_vendor_registry,
};
