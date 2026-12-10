//! `hermes-router-platform-kit` — business-neutral platform consumption surface
//! (REQ17 TH-WP-01; the host application's dependency entry point).
//!
//! This crate is a **pure re-export facade**: it curates the proven
//! foundation modules into a single, business-neutral namespace. No new
//! logic — every export is `pub use` from `hermes-core-primitives` or
//! `hermes-core-data`, both of which carry their own docs and tests.
//!
//! ## What's in and what's out
//!
//! **In** (zero business vocabulary, independently tested):
//! * `crypto` — AES-256-GCM seal/open, RSA signing, SHA-256
//! * `net` — CIDR, client-IP resolution (XFF trusted-proxy chain)
//! * `ratelimit` — in-process sliding-window limiter (zero tokio lock)
//! * `time` — epoch helpers, RFC 3339 / RFC 1123 formatting
//! * `money` — integer micro-USD math
//! * `crockford` — Crockford Base32 generation/normalisation
//! * `auth_epoch` — process-wide auth invalidation epoch
//! * `data::pagination` — PageQuery / PageMeta / Page&lt;T&gt;
//!
//! **Out** (AI/business vocabulary — physically separated since TH-WP-06,
//! UNHEXQUADIUM_V1: the four AI modules (`client`/`modelidentity`/`modelvendor`/
//! `message_template::openai_error_envelope`) now live in their own crate
//! `hermes-core-ai-lexicon`; `hermes-core-primitives` no longer carries them, so
//! depending on it directly no longer pulls in AI semantics):
//!
//! ## Why a facade
//!
//! The foundation crates (`shared`/`data`) are workspace-internal and may
//! evolve their module layout. This kit is the **stable API contract**
//! between the host application and its consumers — a host application pins to this
//! crate, and internal reshuffling is invisible.

pub mod crypto {
    pub use hermes_core_primitives::crypto::*;
}

pub mod net {
    pub use hermes_core_primitives::net::*;
}

pub mod ratelimit {
    pub use hermes_core_primitives::ratelimit::*;
}

pub mod time {
    pub use hermes_core_primitives::time::*;
}

pub mod money {
    pub use hermes_core_primitives::money::*;
}

pub mod crockford {
    pub use hermes_core_primitives::crockford::*;
}

pub mod auth_epoch {
    pub use hermes_core_primitives::auth_epoch::*;
}

pub mod pagination {
    pub use hermes_core_data::Page;
    pub use hermes_core_data::{PageMeta, PageQuery, PageWindow};
}
