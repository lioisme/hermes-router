// ELK 图布局仅被 @unovis 的 graph 组件使用;本应用只用图表容器,不加载图布局。
// 以空实现替换 EPL-2.0 的 elkjs,避免其进入 AGPL 发行物(AGPL-3.0-only 分发面)。
export default class ElkStub {
  async layout(): Promise<never> {
    throw new Error('ELK graph layout is not bundled in Hermes Router')
  }
}
