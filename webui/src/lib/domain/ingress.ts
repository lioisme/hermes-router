/**
 * 网关 Base URL 派生单源(LUMEN_V1 D4,业主要求③)。
 *
 * 前缀**不写死**:取服务端下发推理腿路径去掉末段(端点名)后的公共目录段;
 * origin 取浏览器自身 —— 反代/多域名部署下服务端猜 Host 必错,而客户端 origin
 * 恒等于它该调的那个。
 *
 * SELENIUM_V1 D8(R7 补 Gemini 后实测出的回归):各方言**保留自己的官方挂载位**
 * (OpenAI 系与 Anthropic 系在 `/v1`,Gemini 官方是 `/v1beta/models/{model}:…`)。
 * 若无条件求「全部腿的公共目录」,新增一个不同前缀的方言就会把公共段压成空 ⇒
 * 用户从接入卡复制到的 Base URL 退化为裸 origin,照抄进 SDK 即错(实测)。
 * 故规则 = **只在「主接入面命名空间」内求公共目录**,主接入面 = 服务端登记的
 * 第一条腿所属的首段(`INGRESS_LEGS` 序即权威序,服务端注释在册)。
 * 刻意不硬编码任何命名空间字面量(LM-04e:前端零 `/v1` 串)。
 */
export function gatewayBaseUrlOf(paths: readonly string[], origin: string): string {
  if (paths.length === 0) return ''
  const head = (p: string): string => p.split('/')[1] ?? ''
  const primary = head(paths[0]!)
  const dirs = paths
    .filter(p => head(p) === primary)
    .map(p => p.split('/').slice(0, -1))
  let common = dirs[0]!
  for (const d of dirs) {
    let i = 0
    while (i < common.length && i < d.length && common[i] === d[i]) i++
    common = common.slice(0, i)
  }
  return `${origin}${common.join('/')}`
}

/**
 * ZIRCONIUM_V1 D9(A-12):公开面线路行 → 展示行(单源)。
 *
 * `/api/v1/public/config.ingress_lines` 行对象(origin + 展示名)逐条经
 * {@link gatewayBaseUrlOf} 派生 URL(与腿面算术零第二份实现),名空 = null
 * (展示层回落泛标签)。旧形态在此注入**运行时 origin** 充当首行并自名「当前访问」
 * —— 运行时上下文伪装成配置数据,已根除:线路是管理员的数据面。
 */
export function gatewayLinesOf(
  lines: readonly { origin: string, name?: string | null }[],
  legPaths: readonly string[],
): Array<{ url: string, name: string | null }> {
  return lines.map(o => ({
    url: gatewayBaseUrlOf(legPaths, o.origin) || o.origin,
    name: o.name ?? null,
  }))
}
