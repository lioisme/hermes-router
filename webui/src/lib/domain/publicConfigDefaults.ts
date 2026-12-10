/**
 * 公开配置缺省快照(未升级/离线后端的静默回落面;品牌位零字面量,OBSIDIAN_V2 要求⑥)。
 * URANIUM_V1 D12:自 `stores/public-config.ts` 外置 —— 该 store 受「≤200 行」设计预算
 * (`VS-36e`)约束,缺省快照是纯数据面,外置后 store 只留取数与派生逻辑(结构整改,非放宽阈值)。
 */
import type { PublicConfigDto } from '@/api'

/** 缺省快照 = 未升级/离线后端的静默回落面(品牌位零字面量,OBSIDIAN_V2 要求⑥)。 */
export function defaultPublicConfig(brandName: string): PublicConfigDto {
  return {
    brand_name: brandName,
    // CALIFORNIUM_V1 D1(CF-02):部署角色缺省 standalone(缺字段 = 未升级后端/生产腿)
    deployment_role: 'standalone',
    registration_enabled: true,
    login_password_enabled: true,
    email_enabled: true,
    oauth: { providers: [] },
    verification: { code_length: 6, ttl_secs: 600, resend_interval_secs: 60, daily_limit: 10 },
    // LUMEN D4:入口腿只出自服务端下发,首帧空 = 接入卡缺位(禁前端自造清单)
    ingress: [],
    ingress_lines: [],
    // IRIDIUM D5:空 = 未设置(CSS 出厂色)
    brand_color: '',
    // OPAL_V1 D4/D6/D7 → EINSTEINIUM_V1 D4:公开面出厂值与 127 迁移同值
    // (业主令④「非控制台功能界面与门户同地位」;缺字段 = 未升级后端,放行)
    landing_enabled: true,
    ecosystem_public: true,
    rankings_public: true,
    // STRONTIUM_V1 D6/D14 → EINSTEINIUM_V1 D4:模型目录出厂开 + 网站图标(空 = 出厂)
    models_public: true,
    // WO-164 令⑦:法务页默认停用
    legal_privacy_enabled: false,
    legal_terms_enabled: false,
    site_avatar_url: '',
    // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(空串 = 未配置)
    redeem_code_url: '',
    redeem_code_note: '',
    // 令①:社群群组(空数组 = 未配置)
    community_groups: [],
    // WO-162 令⑤:公共页脚(缺字段/未升级后端 = 不渲染自定义内容;enabled 缺省 true
    // 与服务端播种一致 —— 未升级后端时 footer 整体缺字段,由消费面 `footer?` 判空)
    footer: { enabled: true, tagline: '', links: [], legal: '' },
    // IODINE_V1 D1:Uptime 日桶窗口（服务端设置键；缺字段 = 未升级后端）
    uptime_window_days: 30,
    // URANIUM_V1 D3 → UNTRIHEXIUM_V1 令②(2026-11-19):充/提入口启停 ——
    // 业主明令「默认停用」(后端缺行/脏值 = 停用,显式 'true' 才放行;164 播种 false)
    topup_enabled: false,
    withdraw_enabled: false,
  }
}
