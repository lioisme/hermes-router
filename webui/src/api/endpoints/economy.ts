/**
 * 经济域端点常量(TANTALUM_V1 D8;§7.3 领域化拆分)。
 *
 * FERRUM_V1 D5(订阅/限额全清):计划、订阅、额度窗口与指派桥接的路由在后端
 * 已物理删除 ⇒ 本表不再保留任何死常量(死常量 = 下一次误接线到 404/405 的入口)。
 *
 * 归属:钱包/兑换(本人与管理面)、支付域。域界:
 *  * 身份/邮件/保留名/OAuth/备份(通用域)见 `identity.ts`;
 *  * 渠道/模型/密钥/用量报表(网关域)见 `gateway.ts`;
 *  * AX3 既有禁令延续:identity.ts 禁业务域词;TA-07a 键清单在本文件在位、
 *    TA-07b 钉 identity.ts 零经济域字面量回潮。
 */
export const economyEndpoints = {
  // AURUM_V1 D3:用户侧钱包(仅 JWT)
  wallet: '/api/v1/wallet',
  walletTransactions: '/api/v1/wallet/transactions',
  // FERRUM_V1 D7:提现(申请/本人单列表/详情;单活动单 + 余额校验在服务端)
  walletWithdrawals: '/api/v1/wallet/withdrawals',
  // PRISM_V1 D6:兑换码核销(仅 JWT;per-user 节流)
  walletRedeem: '/api/v1/wallet/redeem',

  // BISMUTH_V1:支付域(通道目录 / 充值单创建与查询,仅 JWT;
  // 回调腿 /payments/notify 免鉴权,不走前端)
  paymentProviders: '/api/v1/payment/providers',
  paymentOrders: '/api/v1/payment/orders',
  paymentOrder: (topupNo: string) => `/api/v1/payment/orders/${topupNo}`,
  paymentOrderCancel: (topupNo: string) => `/api/v1/payment/orders/${topupNo}/cancel`,

  // admin · 钱包与兑换码治理(AURUM D3 / PRISM D6 / SPECTRUM D4;自 identity.ts 归位)
  adminUserWallet: (id: number | string) => `/api/v1/admin/users/${id}/wallet`,
  adminUserWalletAdjust: (id: number | string) => `/api/v1/admin/users/${id}/wallet/adjust`,
  adminRedeemCodes: '/api/v1/admin/redeem-codes',
  adminRedeemCodesStats: '/api/v1/admin/redeem-codes/stats',
  adminRedeemCode: (id: number) => `/api/v1/admin/redeem-codes/${id}`,
  adminRedeemCodesBatch: '/api/v1/admin/redeem-codes/batch',
  adminRedeemCodeReveal: (id: number) => `/api/v1/admin/redeem-codes/${id}/reveal`,
  // WO-127 批4 U4-3(令⑯):单码全部核销记录
  adminRedeemCodeClaims: (id: number) => `/api/v1/admin/redeem-codes/${id}/claims`,

  // FERRUM_V1 D7:提现处理队列(人工打款/驳回)
  adminWithdrawals: '/api/v1/admin/withdrawals',
  adminWithdrawalPay: (id: number) => `/api/v1/admin/withdrawals/${id}/pay`,
  adminWithdrawalReject: (id: number) => `/api/v1/admin/withdrawals/${id}/reject`,

  // LAWRENCIUM_V1 D8:铸币待批单(双人复核)
  adminMintRequests: '/api/v1/admin/mint-requests',
  adminMintRequestApprove: (id: number) => `/api/v1/admin/mint-requests/${id}/approve`,
  adminMintRequestReject: (id: number) => `/api/v1/admin/mint-requests/${id}/reject`,

  // UNTRINILIUM_V1 D3(令⑤):全站用户钱包流水
  adminWalletTransactions: '/api/v1/admin/wallet/transactions',
} as const
