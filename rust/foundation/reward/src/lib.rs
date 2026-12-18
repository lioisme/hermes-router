//! `hermes-router-reward` — promotion domain (gifts, tasks, activities, codes).
//!
//! Ownership:
//! * gifts (balance / tokens / subscription payloads), tasks (verifiable
//!   conditions), activities (tasks + one gift + limits), gift codes, claims,
//!   gift issues and quota cards;
//! * the host supplies task evidence and resolved model names; this crate never
//!   joins another domain;
//! * token gifts are non-cash service entitlements; balance gifts are fulfilled
//!   by the host through `hermes-router-commerce`.
//!
//! No background tasks: card status is derived, claims are bounded queries.

pub mod model;
pub mod store;

pub use model::{card_status, RewardError, CARD_STATUSES};
pub use store::{
    activity_gift_ids, activity_task_ids, all_activity_gifts, all_activity_tasks, all_gift_models,
    batch_claim_count, business_day_window, card_models, card_usage_paged, claim_activity_tx,
    claim_limits_exhausted, claimed_activity_ids, code_batch_gift_ids, code_batch_unredeemed,
    consume_tx, count_claims_of_activity, create_activity, create_code_batch_tx, create_gift,
    create_task, delete_code_batch, delete_code_batch_tx, eligible_card, eligible_card_tx,
    get_activity, get_card_user, get_code, get_code_batch, get_gift, get_task, gift_in_use,
    gift_models, gift_models_tx, issue_token_card_tx, list_activities_admin, list_activities_user,
    list_cards_admin, list_cards_user, list_claims_admin, list_code_batches_admin,
    list_code_claims, list_codes_batch, list_gifts_admin, list_issues_user, list_tasks_admin,
    mark_issue_failed, mark_issue_issued_tx, next_reset_at, redeem_code_tx, set_activity_enabled,
    set_code_batch_active, set_code_batch_active_tx, set_gift_enabled, set_task_enabled,
    soft_delete_activity, soft_delete_gift, soft_delete_task, task_in_use, update_activity,
    update_gift, update_task, user_activity_claim_counts, user_daily_claim_count, ActivityClaimRow,
    ActivityRow, ActivityUpsert, CardPick, ClaimIssue, ClaimOutcome, CodeBatchUpsert,
    GiftCodeBatchRow, GiftCodeClaimRow, GiftCodeRow, GiftIssueRow, GiftRow, GiftUpsert,
    QuotaCardRow, QuotaCardUsageRow, RedeemOutcome, SealedGiftCode, TaskRow, TaskUpsert,
};
