//! 兑换码生成与归一(PRISM_V1 D6;PLATINUM_V1 D4 自网关 `crypto.rs` 迁入):
//! Crockford Base32(排除 I/L/O/U 歧义字符):20 符号 × 5 bit = 100 bit 熵,
//! 暴力枚举不可行。存储/比对用归一形态(20 符号大写无分隔符);展示层分组
//! 5-5-5-5(展示分隔符不参与唯一性)。

// ─── 兑换码生成(PRISM_V1 D6 单源;RUTHENIUM_V1 D10 原语上移 shared::crockford)──
// Crockford Base32 原语(字母表/生成/归一/分组)迁至 `hermes_core_primitives::crockford`
// —— 邀请域同用「人读无歧义」码形,原语层恰一份实现;本模块保留薄壳委托。

/// 码符号数(20 × 5 bit = 100 bit 熵)
pub const REDEEM_CODE_LEN: usize = 20;

/// 生成一枚兑换码(OsRng;归一形态,大写无分隔符)。
pub fn generate_redeem_code() -> String {
    hermes_core_primitives::crockford::generate(REDEEM_CODE_LEN)
}

/// 归一化用户输入(Crockford 译码规则);长度校验由端点层完成。
pub fn normalize_redeem_code(input: &str) -> String {
    hermes_core_primitives::crockford::normalize(input)
}

/// 展示形态:5-5-5-5 分组(仅展示;存储为归一形态)。
pub fn format_redeem_code(normalized: &str) -> String {
    hermes_core_primitives::crockford::format_groups(normalized)
}

/// 列表掩码位(前 6 + 末 4,省略号相连;TG06/D7 唯一实现点 —— 兑换码明文
/// 列退役后,列表掩码由**写入时冻结**的本位承载,运行期零解密)。
pub fn code_hint(normalized: &str) -> String {
    if normalized.len() > 10 {
        format!(
            "{}…{}",
            &normalized[..6],
            &normalized[normalized.len() - 4..]
        )
    } else {
        normalized.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PRISM_V1 D6:兑换码生成器(100 bit 熵 / Crockford 字母表 / 归一化)。
    #[test]
    fn redeem_code_shape_and_normalization() {
        let a = generate_redeem_code();
        let b = generate_redeem_code();
        assert_eq!(a.len(), REDEEM_CODE_LEN);
        assert_ne!(a, b, "100-bit codes must not collide on consecutive draws");
        assert!(
            a.chars()
                .all(|c| hermes_core_primitives::crockford::ALPHABET.contains(&(c as u8))),
            "alphabet restricted to crockford: {a}"
        );
        // 归一化:分隔符剔除 + 小写输入大写归一 + 易混字符映射(I/L→1,O→0)
        assert_eq!(normalize_redeem_code(&format_redeem_code(&a)), a);
        assert_eq!(normalize_redeem_code("abcd-efgh ijkl"), "ABCDEFGH1JK1");
        // 展示形态:5-5-5-5 分组
        assert_eq!(
            format_redeem_code(&"A".repeat(20)),
            "AAAAA-AAAAA-AAAAA-AAAAA"
        );
    }

    /// TG06/D7:掩码位(前6+末4;写入时冻结,运行期零解密)。
    #[test]
    fn code_hint_masks_middle() {
        let a = "A".repeat(20);
        assert_eq!(code_hint(&a), "AAAAAA…AAAA");
        assert_eq!(code_hint("SHORTCODE1"), "SHORTCODE1");
    }
}
