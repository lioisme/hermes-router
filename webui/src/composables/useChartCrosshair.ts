/**
 * 图表十字线**回连契约**(NICKEL_V1 D3 / 不变量 V334–V335;业主第四十八次后令③)。
 *
 * 存在理由(结构性缺陷,已运行期复现):
 *  * `@unovis/vue` 的容器包装件把容器配置经 `toRaw` 快照传给
 *    `updateContainer`(`webui/node_modules/@unovis/vue/containers/xy-container/index.js:54`)
 *    ⇒ `crosshair`/`tooltip`/`axis` 的**注册变更不触发**该 watchEffect;
 *  * 而十字线组件的实例只在 `nextTick` 里注册一次(`.../components/crosshair/index.js:14`),
 *    真正把它接进容器(setContainer 绑 mousemove + 元素入树)的调用只发生在
 *    `updateContainer` 内(`webui/node_modules/@unovis/ts/containers/xy-container/index.js:83-86`)。
 *  ⇒ 一旦十字线实例被**重挂载**(`:key` 含数据身份),新实例永不被容器接纳:
 *    容器 `config.crosshair` 为空、监听未绑、`g` 元素未入树 ⇒ **悬停恒无 tooltip**,
 *    直到该图再发生一次组件注册变更才偶然自愈(业主所报「切换时间区间/口径后没有 tooltip」)。
 *
 * 本模块把「回连」从**偶发副作用**改成**显式契约**(ADR-NK-1 的落地形态;上游包装件
 * 的 DI 符号不在包公开导出面内 ⇒ 直接 vendor 容器不可行 —— 该否证与替代方案在册):
 *  ① 图表件**不再给十字线挂数据身份 key**(实例跨数据存活,监听与元素恒在);
 *  ② 本组合式在挂载与**依赖变化**后显式把当前实例交回容器(幂等;`preventRender=true`
 *     避免每次数据变更多一次整图重建 —— 渲染仍由容器自身的 setData 路径负责)。
 *
 * 判据:`webui/src/components/app/__tests__/chart-crosshair-rewire.spec.ts`
 * (真容器挂载 + 回连三真 + 负控:带 key 重挂载必失联)。
 */
import { nextTick, onMounted, watch, type Ref } from 'vue'

/** 容器句柄(结构类型:避开对 @unovis 内部类型的依赖,升级面收窄到公开字段) */
export interface ChartContainerHandle {
  /** 容器包装件 expose 的 `component`(容器实例;模板 ref 上已解包) */
  component?: ContainerLike | null
}

/** 十字线句柄(十字线组件 expose 的 `component`) */
export interface ChartCrosshairHandle {
  component?: CrosshairLike | null
}

/** 容器公开面(仅取本契约需要的两枚;其余字段不触) */
export interface ContainerLike {
  config?: Record<string, unknown>
  updateContainer?: (config: Record<string, unknown>, preventRender?: boolean) => void
}

/** 十字线公开面(setContainer 由容器在 updateContainer 内调用;此处只做存在性判据) */
export interface CrosshairLike {
  container?: unknown
}

/**
 * 把十字线实例显式交回容器(幂等)。
 * 空返回 = 尚未就绪(挂载时序),由调用方在下一 tick 或依赖变化后重试。
 */
export function rewireCrosshair(
  container: ChartContainerHandle | null | undefined,
  crosshair: ChartCrosshairHandle | null | undefined,
): boolean {
  const c = container?.component
  const ch = crosshair?.component
  if (!c || !ch || typeof c.updateContainer !== 'function' || !c.config) return false
  // 完整配置回传(容器 `updateContainer` 是 `merge(default, 入参)`,部分配置会**丢键**);
  // `config` 里的组件实例/交叉线实例经 unovis `cloneDeep` 原样保引用(类实例不深拷)。
  c.updateContainer({ ...c.config, crosshair: ch }, true)
  return true
}

/**
 * 回连订阅:挂载后 + `deps()` 变化后各重连一次。
 *
 * `deps` = 图表的**结构身份**(桶数、序列名、朝向、视图、语言…)—— 变更即重新确认回连。
 * 传 `() => []` 即只挂载一次(图件自身不再重挂载十字线时已足够,兜底仍在此)。
 */
export function useChartCrosshair(
  containerRef: Ref<ChartContainerHandle | null>,
  crosshairRef: Ref<ChartCrosshairHandle | null>,
  deps: () => unknown,
): void {
  const wire = () => { void nextTick(() => rewireCrosshair(containerRef.value, crosshairRef.value)) }
  onMounted(wire)
  watch(deps, wire, { flush: 'post' })
}
