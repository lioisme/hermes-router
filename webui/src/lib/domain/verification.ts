import { usePublicConfigStore } from '@/stores/public-config'

/**
 * 验证码策略前端单源(ZENITH_V1 D5):位数/有效期/重发间隔来自
 * /public/config 匿名面(ui store 启动拉取),读取失败回落编译期缺省。
 * OTP 槽位渲染、zod 校验、倒计时秒数、提示文案全部经此取值。
 */

export interface VerificationPolicy {
  codeLength: number
  ttlSecs: number
  resendIntervalSecs: number
  dailyLimit: number
}

/** 策略读取(store 未激活的测试环境回落缺省,不抛) */
export function verificationPolicy(): VerificationPolicy {
  try {
    return { ...usePublicConfigStore().verification }
  }
  catch {
    return { codeLength: 6, ttlSecs: 600, resendIntervalSecs: 60, dailyLimit: 10 }
  }
}

export function verificationCodeLength(): number {
  return verificationPolicy().codeLength
}

/** 验证码形态校验单源(位数随 settings) */
export function isValidVerificationCode(code: string): boolean {
  return new RegExp(`^\\d{${verificationCodeLength()}}$`).test(code)
}

/** 有效期分钟数(提示文案参数化;秒数非 60 整倍向上取整) */
export function verificationTtlMinutes(): number {
  return Math.max(1, Math.ceil(verificationPolicy().ttlSecs / 60))
}
