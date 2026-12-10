/**
 * POLONIUM_V1 D1(令③):用量点位**时间桶取键单源**。
 *
 * 为什么单独成模块:时间桶的 wire 键名由**粒度**决定 —— 后端手写出口
 * `rust/interface/api/src/api/reports.rs::point_json` 发 `date`,hour 粒度在
 * `series_payload` 里改名 `datetime`。任何消费方若直读其中一个字段名,就等于把
 * 「当前粒度」偷偷编进了组件;PLUMBUM D2 的 `bucket` 事故(两界面首列恒空 +
 * 活跃度热力图 TypeError)正是这条耦合的代价。
 *
 * 纪律:跨粒度消费(趋势图 / 派生行)一律经 {@link usagePointTime} 取键;
 * 已由调用方确定粒度的位置(日明细表 = `UsageDayPoint`)**可以直接**读 `date`,
 * 因为那里的字段名由类型而非运行时决定。
 */
import type { UsagePoint } from '@/api'

/** 取点位时间桶键:日桶 = `date`,时桶 = `datetime`(穷尽判别,无兜底分支)。 */
export function usagePointTime(p: UsagePoint): string {
  return 'date' in p ? p.date : p.datetime
}
