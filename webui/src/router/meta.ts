import type { RouteLocationNormalizedGeneric } from 'vue-router'
import type { MessageKey } from '@/locales'

/**
 * STACK_V1 RT-02(宪法④「路由须符合 Vue3 规范」;官方 Augment RouterMeta 轨):
 * `RouteMeta` 的**唯一声明位**。
 *
 * 旧形态没有任何增强 ⇒ 读侧只能在 `guards.ts` 就地做 `as` 形状断言(把「这张表
 * 的键与形状」抄第二份),而 `titleKey` 的函数形态还要靠 `lib/pageTitle.ts` 兜。
 * 增强落地后:写侧(路由表)与读侧(守卫/标题/面包屑)吃同一个类型,写错键名 = 编译期错。
 *
 * **本表同时是「哪些 meta 键真的有人读」的登记面**:每枚键必须同时有
 * ①路由表里的写入者 与 ②`router/` 之外的读取者(判据 =
 * `router/__tests__/route-meta.spec.ts`,按 V57「配置面无消费方字段禁令」立)。
 * 本批正是靠这条对账删掉两枚**零读取者**的键 —— `shell: 'auth'|'app'|'bare'` 8 处
 * (外壳实际由路由记录的 `component: AppShell` 嵌套决定,不由 meta 决定)、
 * `hidden: true` 12 处(侧栏与 ⌘K 各有各的登记表,全仓无一处读 `meta.hidden`)。
 * 20 枚写了没人读的元数据 = 与「设置项没有渲染者」同一类缺陷,只是藏在路由表里。
 */

/** 动态页题解析器(函数形态;消费侧一律经 `lib/pageTitle.ts::resolveTitleKey` 解引用) */
export type TitleKeyResolver = (params: RouteLocationNormalizedGeneric['params']) => MessageKey

declare module 'vue-router' {
  interface RouteMeta {
    /** 需登录(未登录 → /login?next=)。声明在 AppShell 父记录上,子路由经 meta 继承取用 */
    requiresAuth?: boolean
    /** 需管理员(已登录非管理员 → /403,未登录走 requiresAuth 腿) */
    requiresAdmin?: boolean
    /** 仅游客可达(已登录访问登录/注册/找回密码 → /dashboard) */
    guestOnly?: boolean
    /** 本人 ∨ 管理员(NOVA_V1 D3;他人且非 admin → /403) */
    selfOrAdmin?: boolean
    /** OPAL_V1 D7 → EINSTEINIUM_V1 D4:公共面路由 —— 声明的设置键
     * (`/api/v1/public/config` 同名布尔)为 true 时匿名放行;登录态恒可达。
     * 消费侧 = `guards.ts`(顶层公共路由;不再有 AppShell 匿名分支)。 */
    publicWhen?: 'rankings_public' | 'ecosystem_public' | 'models_public'
    /** 页题键:静态 `MessageKey`,或按 params 动态取键的函数(V41 两态单源) */
    titleKey?: MessageKey | TitleKeyResolver
  }
}
