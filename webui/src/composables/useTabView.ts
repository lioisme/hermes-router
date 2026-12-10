/**
 * 同界面 Tab 视图状态（BROMINE_V1 D8；第八十二次业主令⑨；ADR-BR-04）。
 *
 * 令⑨ 逐字：「所有 Tab 只能做同界面视图切换，禁止作为进入其它界面的入口」。
 *
 * **THORIUM_V1 D3（第八十九次业主令②）真源反转**：「先进入对应 Tab 页面，而不是
 * 加载出数据后再进入」—— 旧形态 `computed(get: route.query, set: router.replace)`
 * 把 Tab 身份受控于**异步导航管线**：`router.replace` 要走完整条 beforeEach
 * 守卫（会话探测在飞时含网络等待）后才回写 `route.query` ⇒ 点击 TabsTrigger 后
 * 指示器/内容滞留旧位直到导航完成 = 业主所报「加载出数据后再进入」。
 *
 * 现形态（对外签名不变，8 页消费面零改动）：
 *  * `tab` = **本地 ref** —— 点击即切（同帧内指示器位移与内容挂载，零数据依赖）；
 *  * `watch(tab)` → `router.replace` 把 `?view=` 事后镜像进 URL（不产生历史，
 *    深链/刷新/分享行为不变）；
 *  * `watch(route.query[key])` → 把深链/浏览器后退/外链归一回本地（值相等时跳过，
 *    防镜像回写造成回环）；
 *  * 非法/缺失值回落 `fallback`（不 404、不空屏）；
 *  * 跨界面跳转必须由显式链接/按钮承担，禁 `TabsTrigger as-child` 包 `RouterLink`。
 */
import { ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

export function useTabView<T extends string>(
  views: readonly T[],
  fallback: T,
  key = 'view',
) {
  const route = useRoute()
  const router = useRouter()

  function normalize(raw: unknown): T {
    return typeof raw === 'string' && (views as readonly string[]).includes(raw)
      ? (raw as T)
      : fallback
  }

  // 本地先行:初值 = 当前 URL 归一(深链首挂仍直达对应 Tab)。
  const tab = ref<T>(normalize(route.query[key]))

  // 点击即切 → URL 事后镜像(replace 不产生历史;镜像失败不影响本地态)。
  watch(tab, (next) => {
    if (route.query[key] === next) return
    void router.replace({ query: { ...route.query, [key]: next } })
  })

  // 深链/后退/外链 → 归一回本地(route 是唯一的外部真源入口;值相等跳过防回环)。
  watch(() => route.query[key], (raw) => {
    const next = normalize(raw)
    if (tab.value === next) return
    tab.value = next
  })

  return { tab, normalize }
}
