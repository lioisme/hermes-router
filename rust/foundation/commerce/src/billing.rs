//! Host price books and sale/purchase quotes; integer arithmetic is shared with Hermes Core.

pub use hermes_core_pricing::*;

use serde::{Deserialize, Serialize};

/// LAWRENCIUM_V1 D5(令⑧)价格书 → FLEROVIUM_V1 D2(令⑥)改判:
/// **原价与折后应结额分离** —— 应付/应收 = 原价,倍率只作用于折后额。
///
/// 计价公式(唯一算术位 = 本模块):
/// ```text
/// 原价       = cost_micros(计量, base)                 // 仅计价模式 + 模型价,零倍率
/// 消费者应扣 = round(原价 × sale_multiplier_ppm / 1e6)
/// 生产者应收 = round(原价 × purchase_multiplier_ppm / 1e6)
/// ```
/// `purchase ≤ sale` 由 DB CHECK + 写入口 + 价格同步三重保证 ⇒ 乘算单调性
/// 直接给出「生产者应收 ≤ 消费者应扣」,平台毛利结构性非负。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriceBook {
    /// 基准价(计价模式 + 五价,单位按模式)
    pub base: BillingRates,
    /// 出售倍率(ppm;1_000_000 = 1.0×)
    pub sale_multiplier_ppm: i64,
    /// 收购倍率(ppm;必须 ≤ 出售倍率)
    pub purchase_multiplier_ppm: i64,
}

impl PriceBook {
    /// 单倍率价格书(基准价即最终价;历史行为零漂移)。
    pub const fn single(base: BillingRates) -> Self {
        Self {
            base,
            sale_multiplier_ppm: MULTIPLIER_PPM_ONE,
            purchase_multiplier_ppm: MULTIPLIER_PPM_ONE,
        }
    }

    /// 一次调用的三金额(原价 / 消费者应扣 / 生产者应收)。
    pub fn quote(&self, metering: &TokenMetering) -> CallQuote {
        let list = cost_micros(metering, &self.base);
        CallQuote {
            list_micros: list,
            sale_micros: apply_multiplier(list, self.sale_multiplier_ppm),
            purchase_micros: apply_multiplier(list, self.purchase_multiplier_ppm),
        }
    }

    /// 展示用有效售价费率(逐项乘倍率;**不参与结算** —— 结算走 [`Self::quote`]
    /// 的总额乘算,避免逐项取整引入第二套口径)。
    pub fn effective_sale_rates(&self) -> BillingRates {
        scale_rates(&self.base, self.sale_multiplier_ppm)
    }

    /// 展示用有效收购费率(逐项乘倍率;同上,不参与结算)。
    pub fn effective_purchase_rates(&self) -> BillingRates {
        scale_rates(&self.base, self.purchase_multiplier_ppm)
    }
}

/// 一次价格书计算的结果(原价 / 消费者应扣 / 生产者应收)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallQuote {
    /// 原价(仅计价模式 + 模型价;账单「应付/应收」的唯一口径)
    pub list_micros: i64,
    /// 消费者应扣 = 原价 × 出售倍率(余额封顶前的定价额)
    pub sale_micros: i64,
    /// 生产者应收 = 原价 × 收购倍率(生产者实际入账的定价额)
    pub purchase_micros: i64,
}

/// LAWRENCIUM_V1 D5 → FLEROVIUM_V1 D2:价格书报价(唯一入口;生产调用点同吃)。
pub fn quote_micros(metering: &TokenMetering, book: &PriceBook) -> CallQuote {
    book.quote(metering)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates(i: i64, o: i64, c: i64) -> BillingRates {
        BillingRates {
            input_per_mtok: i,
            output_per_mtok: o,
            cache_per_mtok: c,
            cache_write_per_mtok: 0,
            pricing_mode: PricingMode::PerToken,
            price_per_request_micros: 0,
        }
    }

    /// 15D D02:按次计价快照(单价 micro-USD / call)。
    fn per_request(price: i64) -> BillingRates {
        BillingRates {
            pricing_mode: PricingMode::PerRequest,
            price_per_request_micros: price,
            ..rates(0, 0, 0)
        }
    }

    /// 按次费同律:原价 = 按次单价(FLEROVIUM D2:倍率只作用于折后额)。
    #[test]
    fn per_request_list_price_is_multiplier_free() {
        let zero = TokenMetering::zero();
        let std = per_request(1_000);
        let book = PriceBook::single(std);
        let q = quote_micros(&zero, &book);
        assert_eq!(q.list_micros, 1_000);
        assert_eq!((q.sale_micros, q.purchase_micros), (1_000, 1_000));
    }

    /// ROENTGENIUM TG07(AC-08 报价半区) + FLEROVIUM D2(令⑥):
    /// 免费/测试倍率策略 —— 售出倍率 0 ⇒ 应扣恒 0,但**原价照常**显示
    /// (免费由倍率实现,不由改写价格实现)。
    #[test]
    fn zero_sale_multiplier_keeps_list_and_zeroes_charge() {
        let rates = BillingRates {
            pricing_mode: PricingMode::PerToken,
            input_per_mtok: 9_000_000, // $9/1M —— 高基准价
            output_per_mtok: 27_000_000,
            cache_per_mtok: 0,
            cache_write_per_mtok: 0,
            price_per_request_micros: 0,
        };
        let metering = TokenMetering {
            prompt: 1_000,
            completion: 1_000,
            cached: 0,
            cache_write: 0,
            cache_write_1h: 0,
        };
        let book = PriceBook {
            base: rates,
            sale_multiplier_ppm: 0,
            purchase_multiplier_ppm: 0,
        };
        let quote = quote_micros(&metering, &book);
        assert_eq!(quote.list_micros, 36_000, "原价 = 计价模式+模型价,零倍率");
        assert_eq!(quote.sale_micros, 0, "出售倍率 0 ⇒ 应扣 0");
        assert_eq!(quote.purchase_micros, 0, "收购倍率 0 ⇒ 应收 0");
        // 展示面有效费率同律归 0
        assert_eq!(book.effective_sale_rates().input_per_mtok, 0);
    }

    #[test]
    fn price_book_quote_separates_list_from_multipliers() {
        let m = TokenMetering {
            prompt: 1_000_000,
            ..Default::default()
        };
        let base = rates(1_000_000, 0, 0);
        let book = PriceBook {
            base,
            sale_multiplier_ppm: 1_500_000,
            purchase_multiplier_ppm: 900_000,
        };
        let q = quote_micros(&m, &book);
        assert_eq!(q.list_micros, 1_000_000, "原价 = 计价模式+模型价");
        assert_eq!(q.sale_micros, 1_500_000);
        assert_eq!(q.purchase_micros, 900_000);
        assert!(q.purchase_micros <= q.sale_micros);
        // 有效费率(展示)与结算同值(整数可整除时)
        assert_eq!(book.effective_sale_rates().input_per_mtok, 1_500_000);
        assert_eq!(book.effective_purchase_rates().input_per_mtok, 900_000);
        // 单倍率 = 历史行为零漂移
        let single = PriceBook::single(base);
        let s = single.quote(&m);
        assert_eq!((s.list_micros, s.sale_micros), (1_000_000, 1_000_000));
    }

    #[test]
    fn price_book_per_request_applies_multiplier() {
        let mut base = rates(0, 0, 0);
        base.pricing_mode = PricingMode::PerRequest;
        base.price_per_request_micros = 10_000;
        let book = PriceBook {
            base,
            sale_multiplier_ppm: 2_000_000,
            purchase_multiplier_ppm: 1_000_000,
        };
        let q = book.quote(&TokenMetering::zero());
        assert_eq!(q.list_micros, 10_000, "原价 = 按次单价");
        assert_eq!(q.sale_micros, 20_000);
        assert_eq!(q.purchase_micros, 10_000);
    }
}
