//! `hermes-router-reward` — 奖励域(WO-162 第一百六十二次业主令)。
//!
//! 职责边界:
//! * **本域所有**:任务/投放(发放通道)、奖励项(额度卡)、门槛(条件)、任务⇄奖励/
//!   门槛关联、领取事实、额度卡与卡用量审计;
//! * **本域不知**:模型/凭证/邀请/调用/第三方绑定 —— 任务证据由宿主(API 层)取数后
//!   传入,模型名由宿主解析后作为发卡快照传入(零跨域 JOIN);
//! * **经济语义**:额度卡 = 非资金服务权益(不入钱包/备付);消费时由调用结算按实
//!   走平台代付,守恒式不变(`docs/ECONOMY_CONSERVATION_V1.md`)。
//!
//! 零后台任务:卡状态派生、无过期扫描、无缓存;全部查询有界且走索引。

pub mod model;
pub mod store;

pub use model::{card_status, RewardError, CARD_STATUSES};
pub use store::{
    all_drop_gates, all_drop_grants, all_item_models, all_task_gates, all_task_grants,
    business_day_window, card_models, card_usage_paged, claim_and_issue, claim_of, claim_of_drop,
    claim_of_task, claimed_drop_ids, claimed_task_ids, claimed_today_counts,
    claimed_today_drop_counts, consume_tx, count_claims_of_task, create_drop, create_gate,
    create_item, create_task, drop_claimed_totals, drop_gate_ids, drop_item_ids, eligible_card,
    eligible_card_tx, gate_in_use, gates_for_drop, gates_for_task, get_card_user, get_drop,
    get_gate, get_item, get_task, grants_for_drop, grants_for_task, item_in_use, item_models,
    list_cards_admin, list_cards_user, list_claims_admin, list_drops_admin, list_drops_for_user,
    list_gates_admin, list_items_admin, list_tasks_admin, list_tasks_for_user, next_reset_at,
    set_drop_enabled, set_gate_enabled, set_item_enabled, set_task_enabled, soft_delete_drop,
    soft_delete_gate, soft_delete_item, soft_delete_task, task_claimed_totals, task_item_ids,
    update_drop, update_gate, update_item, update_task, user_drop_claim_counts,
    user_task_claim_counts, CardPick, ClaimOutcome, ClaimSource, DropUpsert, GateUpsert, IssueItem,
    ItemUpsert, QuotaCardRow, QuotaCardUsageRow, RewardClaimRow, RewardDropRow, RewardGateRow,
    RewardItemRow, RewardTaskRow, TaskUpsert,
};
