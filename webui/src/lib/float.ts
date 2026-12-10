/**
 * 浮层几何与时序常量单源(OBSIDIAN_V2 D9;业主要求⑪「Tooltip 有些地方移动端调不出、
 * 有些地方一闪而过、有些地方正常」= 三套缺省值 + 每单元格一个 Provider 的失控结果)。
 *
 * 纪律:浮层的**宿主**只有一个(App.vue 的 TooltipProvider),时序参数只在此处声明;
 * 业务件与 primitive 一律吃本模块,禁在调用点逐处手写 delay。
 */

/** 悬停到浮现的时长(ms):短到不显迟钝,长到掠过单元格不误开 */
export const TOOLTIP_DELAY_MS = 150

/**
 * 连续悬停宽限期(ms):一个浮层已开后,移到相邻目标时**免延迟立即**换内容。
 * 这是「一闪而过 / 忽隐忽现」的正解 —— 每单元格各挂 Provider 时该机制逐格失效。
 */
export const TOOLTIP_SKIP_DELAY_MS = 300

/** 浮层与触发元素的间距(px):0 会让浮层压住相邻单元格并抢走指针事件 */
export const TOOLTIP_SIDE_OFFSET_PX = 6

/**
 * AMERICIUM_V1 D7(第九十二次业主令⑦):共享浮层的**离区宽限**(ms)。
 *
 * UptimeBars/ActivityHeatmap 的命中层由 3px/10px 小块组成,块间有 2/3px 隙;
 * 指针跨隙时若立即关浮层,下一块进入又立即开 = 业主所见「闪烁」。离区先等
 * 一个宽限窗,窗内进入任一命中块即取消关闭;窗满才真正收起。
 */
export const TOOLTIP_HOVER_CLOSE_MS = 120

/** 触屏 tap 开合后,自动收合时长(ms);0 = 不自动收(由点外/Esc 关) */
export const TOOLTIP_TOUCH_AUTO_CLOSE_MS = 2500

/**
 * LUMEN D7(业主要求⑥b「操作时不得既调出 Tooltip 又可操作」)—— 触发器性质判定纯函数。
 *
 * 触屏档四象限的唯一裁决点:
 *  - **可动作**(交互元素且未被禁用)⇒ 轻点只执行动作,提示完全介入 = `true`;
 *  - 静态值 / 禁用件 ⇒ 轻点开合提示(禁用件无动作可竞争,而「为何不可点」正是最需解释的时刻)。
 *
 * 单放在此而非 AppTooltip 内:组件面被 `tests/setup.ts` 的浮层 stub 蒙过(它恒渲染内容,
 * 无从观察开合),唯有把裁决抽成纯函数才能被真断言。
 */
const INTERACTIVE_SELECTOR
  = 'button,a[href],input,select,textarea,summary,[role=button],[role=link],[role=menuitem]'
  + ',[role=tab],[role=switch],[role=checkbox],[role=combobox],[role=option]'

export function hasActionableTrigger(node: EventTarget | null): boolean {
  // `Element`(而非 `HTMLElement`):按钮内的 `<svg>` 图标同样要被判为「有动作要执行」
  const target = node instanceof Element
    ? node.closest<HTMLElement>(INTERACTIVE_SELECTOR)
    : null
  if (!target) return false
  return !target.hasAttribute('disabled') && target.getAttribute('aria-disabled') !== 'true'
}

/**
 * OSMIUM_V1 D1(业主要求① · 不变量 V64):截断重测的**静默窗**(去抖,非节流)。
 *
 * 尺寸观察器在宽度过渡期间每帧都会投递数百条目,逐条测布局 = 逐帧强制同步重排;
 * 本窗把整段抖动合成一次批量测量(最后一次变更之后才读,读之前无写 ⇒ 一趟一次布局)。
 * 声明位放这里而非组件内:`truncated-text.spec` 要按它推进定时器,
 * 两处各写一个数字就是「测试跟着实现猜」的第二口径。
 */
// 400ms:连续侧栏折叠/缩放期间不测量截断,避免整表强制布局撞进帧预算窗。
export const TRUNCATION_MEASURE_QUIET_MS = 400

/**
 * OSMIUM_V1 D1(业主要求① · 不变量 V64):截断批量测量的**单帧节点上限**。
 *
 * 静默窗把「每帧数百次读取」收成「一趟读取」,但一趟本身仍是**一个独占任务**:
 * 375 窄屏折叠一次会让 100 行 × 9 格 ≈ 900 格同时改宽 ⇒ 一趟测完 = 实测 189ms
 * 长任务 + 252ms 帧间隙(p01 `mobile-375×6` 抓出)。现按帧切片:每帧最多测这么多格,
 * 其余顺延下一帧 —— 单任务被压到个位数毫秒,尾部格子的提示开关晚几帧落定
 * (视觉上早已截断可见,只是「能不能点出提示」晚到,业主不可感)。
 */
export const TRUNCATION_MEASURE_CHUNK = 64

