import { describe, expect, it } from 'vitest'
import { ALL_LANGS, dictKeys, lang, t, setLang } from '../../locales'
import zhDict from '../../locales/zh'
import enDict from '../../locales/en'
import jaDict from '../../locales/ja'
import koDict from '../../locales/ko'
import ptDict from '../../locales/pt'
import { DYNAMIC_KEY_DOMAINS as SHARED_DYNAMIC_KEY_DOMAINS } from '../../tests/dynamic-key-domains'

/**
 * RHODIUM_V1 D14(业主要求⑮)/ 不变量 V63:语种清单一律从 `locales::ALL_LANGS`
 * 派生 —— 本文件不再自持一份语种字面量表(旧 `['zh','en','ja','ko'] as const`
 * 加一语就漏一处的形态退役)。下限自证仍在:清单少于 5 即红(防「空集合恒真」)。
 */
const DICTS_BY_LANG: Record<string, unknown> = {
  zh: zhDict,
  en: enDict,
  ja: jaDict,
  ko: koDict,
  pt: ptDict,
}

/** 词典展平为 dot-path 键集(门禁面共用;运行期取词由 vue-i18n 自己解析)。 */
function flatDict(obj: unknown, prefix = '', out: Record<string, string> = {}): Record<string, string> {
  for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
    const p = prefix ? `${prefix}.${k}` : k
    if (typeof v === 'string') out[p] = v
    else if (v && typeof v === 'object') flatDict(v, p, out)
  }
  return out
}

/** 值等值门禁白名单(LUMEN D5 / Q6):四语必须逐字同串的在册键 */
const ZH_INVARIANT_KEYS = new Set<string>([
    // BISMUTH_V1 ①跨语不变串:行标签取跨语技术串(V46/TERMS §2「Base URL」为技术标识)
    'payment.colBaseUrl',
    // MENDELEVIUM_V1 D3(令④):`Cookie` = 跨语技术名词(HTTP 凭证形态;五语同串)
    // (S10/G14:provider.token 键随 pasteKindLabel 双实现退役除名 —— 提交类型
    // 词面单源住 credentialAcquisitionLabel,provider.methodApiKey/methodCookie 承接)
    'provider.cookie',
    // LAWRENCIUM_V1 D2(令②③):`API Key` / `Cookie` / `Value` = 跨语技术名词
    // (凭证表列头与认证方式词面;五语同串是正确形态,不是未翻译)
    'provider.methodApiKey',
    'provider.methodCookie',
    'provider.value',
    // BARIUM_V1 D4(TG09):「成功/中断」在 ja 语与 zh 同字(日语汉字同形,
    // 正确形态非未翻译;TERMS §25 键面)
    'metrics.callStatus.ok',
    'metrics.callStatus.streamInterrupted',
    // 日语「倍率」与中文同形，是正确术语而非未翻译。
    'billing.multiplier',
    // SAMARIUM_V1 D4:request_id = 技术标识;ja「解除/名称」= 日汉同形正确日语(LUMEN Q6 同判)
    'routing.replayPlaceholder',
    'routing.accountWindowResetAction',
    // HYDRARGYUM_V1 D5:同族动作按钮(ja「解除」= 日汉同形正确日语,同上判)
    'routing.accountBlockResolve',
    'routing.colName',
    // THORIUM_V1 D6:取色器 HSL 轴名(ja「色相/明度」= 日汉同形正确日语,同上判;
    // sat=彩度 与 zh 饱和度不同形,本就不触)
    'consoleSettings.brandPickerHue',
    'consoleSettings.brandPickerLig',
    // SAMARIUM_V1 D5:协议显示名 = 上游品牌产品名(专有名词,五语同串)
    'protocols.openaiCompletions',
    'protocols.openaiResponses',
    'protocols.anthropicMessages',
    'protocols.gemini',
    // HYDRARGYUM_V1 D8:图像入口显示名 = 上游产品名(专有名词,五语同串,同上判)
    'protocols.openaiImages',
    // 2026-12-09:语音/视频入口显示名 = 上游产品名(专有名词,五语同串)
    'protocols.openaiSpeech',
    'protocols.openaiVideos',
    // TELLUR_V1 批次四:微信/支付宝的应用身份位 = 协议字面技术标识(五语同串)
    'payment.colAppId',
    // PROMETHIUM_V1 D2(令③「Key 而不是 Key 名称」):列头 = 跨语技术串「Key」
    'billing.columnKeyName',
    // WO-120 令⑩:实例 ID 占位示例 = 技术标识(slug 形状;五语同串正确)
    'provider.instanceIdPlaceholder',
    // EUROPIUM_V1 D7(第六十一次业主令③):列头改判为跨语技术串 ——
    // `Token`(Token 用量→Token)与 `IP`(客户端 IP→IP)五语同串;
    // 详情面同名词条(billing/adminUsage 两处 columnClientIp)一并收口为 `IP`。
    'metrics.tokens',
    'metrics.clientIp',
    'billing.columnClientIp',
    'adminUsage.columnClientIp',
    // BISMUTH_V1 ②日汉同形词:用途/名称 在日语里就是这两字,改词才是缺陷(LUMEN Q6 同判)
    'payment.colName',
    // RADIUM_V1 D2:提供商域技术标识(Base URL / API Key / Token 单位)与 ja 日汉同形「成功率」
    // (S10/G14:provider.apiKey 键随双实现退役除名,methodApiKey 承接)
    'provider.baseUrl',
    'provider.tokens',
    'provider.successRate',
    // FERRUM_V1 D8:账单方向列 —— ja「方向」= 正确日语同形词(LUMEN Q6 同判)
    'billing.columnDirection',
    // URANIUM_V1 D8(令⑨值级校对):状态档统一 —— ja「正常」= 日汉同形正确日语
    // (旧值「良好」与 zh「正常」属语义/语域漂移;对齐后同形,按 LUMEN Q6 同判登记)
    'models.statusHealthy',
    // RADON_V1:Base URL / API Key = 跨语技术串;ja「名称」= 日汉同形正确日语
    'radon.baseUrl',
    'radon.apiKey',
    'radon.displayName',
    'radon.successRate',
    'radon.tokens',
  // T7(2026-12-15 令⑦):SHA-256 = 跨语技术标识(算法名),五语同串正确。
  'dataMaintenance.archiveColChecksum',
  // ① 跨语不变串:技术标识 / 单位 / 占位样例 / 语种自称名 / 版权模板
  // **PLUMBUM_V1 D1(令⑩)**:客户端标签 = lobe 应用键的产品名(专有名词,五语同串,
  // 上游 title 逐字);值域改建后仅剩 19 键,`other`/`unknown` 是翻译键
  // (zh「其他客户端/未知客户端」),刻意不在册。
  'clients.zai',
  'clients.claudecode',
  'clients.cursor',
  'clients.roocode',
  'clients.cline',
  'clients.kilocode',
  'clients.windsurf',
  'clients.geminicli',
  'clients.copilot',
  'clients.opencode',
  'clients.qoder',
  'clients.openclaw',
  'clients.cherrystudio',
  'clients.openwebui',
  'clients.dify',
  'clients.trae',
  'clients.sillytavern',
  'clients.langchain',
  'clients.poe',  'adminUsage.columnTokens',
  'auth.emailPlaceholder',
  // IRIDIUM D7(业主要求⑦「杜绝繁杂」):同名概念全语种收敛为**技术串本体** ——
  // 「接入点 Base URL」→「Base URL」、「用户 UUID」→「UUID」后,四语逐字同串,
  // 属跨语不变技术标识(非未翻译),按 ① 类在册。
  // FERRUM_V1 D3:提供商面三条(`channels.fieldApiKey` / `channels.endpointBaseUrlLabel`
  // / `channels.sectionEndpoints`)随页面族退役删键,登记行一并撤销。
  // FERRUM_V1 D4（模型托管页字段名）:`Base URL` = 跨语技术串（TERMS「接入点服务根」段;
  // IRIDIUM D7 同判）
  'userProfile.userId',
  // TITANIUM D5a/D5b(业主要求④⑤):行标签与卡题分离后统一取跨语技术串 `Base URL`
  // (Q4 拍板:每行重复「接入地址」= 词 stutter);测速成功态只剩一枚单位串 `{ms} ms`。
  // 15D D11:上述行标签与裸 Base URL 整链退役。
  'consoleSettings.ingressLinesOrigin',
  'keys.ingressProbeSpeed',
  'common.copyright',
  'consoleSettings.trustedProxy.placeholder',
  'lang.en',
  'lang.ja',
  'lang.ko',
  'lang.pt',
  'lang.zh',
  'logs.columnCompletion',
  'logs.columnPrompt',
  'logs.columnTokens',
  'logs.detailRequestId',
  'logs.latencyMs',
  // WO-141 令④:吞吐单位串 = 单位符号跨语不变(与 `logs.latencyMs` 同类)
  'models.throughputTps',
  // STRATUM D9:测速耗时同型 = 单位串跨语不变(与 `logs.latencyMs` 同类)
  'mailTemplates.locale_en',
  'mailTemplates.locale_zh',
  'oauth.admin.clientId',
  'oauth.admin.clientSecret',
  'oauth.fields.scope',
  'playground.topP',
  'userProfile.eventIp',
  'virtualModels.priceUnitPer1m',
  // ② 日汉同形词(ja 专用):以下汉字词本身即正确日语,改词才是缺陷
  // GERMANIUM_V1 D6(业主令③):目录列头「倍率」「成功率」= 正确日语写法
  'models.columnMultiplier',
  'models.columnSuccessRate',
  'consoleSettings.mailLabel', // 名称
  'keys.columnName',
  'keys.keyName',
  // FERRUM_V1 D4（模型托管页）:ja「名称」= 日汉同形正确日语（LUMEN Q6 同判;keys.keyName 同族）
  // DYZPROSIUM_V1 登记的 ja「出金」两键已过期退役（WO-118 令⑧ zh 改判「提现」,ja/ko 不再照抄 zh）
  'mailTemplates.setName',
  'mailTemplates.setKind', // 素材(日语固有同形词;改译反而不如原词准确)
  'metrics.successRate', // 成功率
  'nav.adminSection', // 管理
  'physicalModels.columnSuccessRate',
  'playground.sending', // 生成中…
  'playground.stop', // 停止
  'status.success', // 成功
  'usageHub.activityLess', // 少
  'usageHub.activityMore', // 多
  'usageKpi.columnSuccessRate',
  'usageKpi.metricSuccessRate',
  'validation.classDigit', // 数字
  'validation.classJoin', // 、(日读点)
  'virtualModels.fieldMultiplier', // 倍率
  // COPERNICIUM_V1 S02(G1-T1,令⑥):ja「匿名」「公益」= 日汉同形正确日语(LUMEN Q6 同判)
  'provider.driverTags.anonymous',
  'provider.driverTags.publicWelfare',
])

/**
 * en 复制白名单(WO-152 令③,第一百五十二次业主令):非 en 语种值**不得照抄
 * 英文** —— 旧门禁只防「抄中文」,日语区把 `Presence Penalty`/`Status` 原样
 * 留在英文是未翻译的另一种形态。
 *
 * 白名单只收两类:
 *  ① 中文也不翻译的技术串/品牌/单位(由 `ZH_INVARIANT_KEYS ∧ zh==en` 派生);
 *  ② 逐条登记的跨语同形词/技术借词(如 pt 的 `Status`/`Driver`/`Endpoint`、
 *     ko 的列表分隔符 `, `)。除此之外任何 en 同串即红。
 */
const EN_INVARIANT_EXTRA = new Set<string>([
  'validation.classJoin', // pt/ko 列表分隔符 ", "(zh 用「、」)
  'announcement.level.normal', // pt Normal = 正确葡语同形
  'nav.portal', // pt Portal = 正确葡语同形
  'virtualModels.tierNormal', // pt Normal = 正确葡语同形
  'adminUsage.kpiTokensTotal', // pt Tokens = 葡语复数同形
  'usageKpi.seriesCached', // pt Cache = 葡语技术借词
  'metrics.endpoint', // pt Endpoint = 行业技术借词
  'routing.kindFailover', // pt Failover = 行业技术借词
  'checkout.intent', // pt Item = 葡语同形
  'payment.colStatus', // pt Status = 葡语同形
  'provider.driver', // pt Driver = 技术借词
  'provider.driverFilter', // pt Driver = 技术借词
  'provider.status', // pt Status = 葡语同形
  'provider.tokens', // pt Tokens = 葡语复数同形
  'provider.ttftP95', // pt TTFT P95 = 指标缩写
  'provider.endpointsTitle', // pt Endpoints = 行业技术借词
])

describe('i18n', () => {
  it('语种清单非空集(防「零语种恒真」空门禁)', () => {
    expect(ALL_LANGS.length).toBeGreaterThanOrEqual(5)
  })

  it('全部语种词典键对等(zh 为基准;HARMONY_V1 D4 持久门禁)', () => {
    const base = dictKeys('zh')
    for (const l of ALL_LANGS) {
      expect(dictKeys(l), `locale ${l} keys must match zh`).toEqual(base)
    }
  })

  it('词典值非空且叶子为字符串(业主令⑤:空串是缺失的隐蔽形态)', () => {
    // 键对等/照抄门禁都不检查空串：某语种值为 '' 时既不算缺键、也不会与 zh
    // 同串，旧门禁会全绿出厂，用户看到空白。叶子类型同理（数字/布尔混入）。
    const bad: string[] = []
    for (const [l, d] of Object.entries(DICTS_BY_LANG)) {
      const walk = (obj: unknown, path: string) => {
        for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
          const p = path ? `${path}.${k}` : k
          if (typeof v === 'string') {
            if (v.trim() === '') bad.push(`${l}.${p} (empty)`)
          }
          else if (v && typeof v === 'object') {
            walk(v, p)
          }
          else {
            bad.push(`${l}.${p} (non-string leaf)`)
          }
        }
      }
      walk(d, l)
    }
    expect(bad, `空值/非字符串叶子:\n${bad.join('\n')}`).toEqual([])
  })

  it('值级编码门禁:任何词典值不得含 C1 控制字符/替换符(CREST_V1 D6)', () => {
    // 根因 = 4e21b87 写入管线以 Latin-1 误读 UTF-8,81 行双重编码乱码全绿出厂。
    // 键对等/存在性门禁只看结构,值级编码必须显式断言。
    const dicts = DICTS_BY_LANG
    const bad: string[] = []
    const walk = (obj: unknown, path: string) => {
      for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
        const p = path ? `${path}.${k}` : k
        if (typeof v === 'string') {
          if (/[\u0080-\u009f\uFFFD]/.test(v)) bad.push(`${p} (${v.slice(0, 20)})`)
        }
        else if (v && typeof v === 'object') walk(v, p)
      }
    }
    for (const [l, d] of Object.entries(dicts)) walk(d, l)
    expect(bad, `双重编码乱码(C1/U+FFFD):\n${bad.join('\n')}`).toEqual([])
  })

  it('源文件引用的字面量键必须存在于 zh 词典(SPECTRUM_V1 D9 存在性门禁)', () => {
    const known = new Set(dictKeys('zh'))
    // Vite 原生 ?raw 全量源码扫描(零 node 类型依赖;排除词典与测试)
    const sources = import.meta.glob('../../**/*.{vue,ts}', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>
    // t('key') / t("key") / t(`key`) 字面量形态;含 ${} 的动态模板由
    // MessageKey 类型门禁(vue-tsc)保障,此处不扫
    const re = /\bt\(\s*(?:'([^'$`{}]+)'|"([^"$`{}]+)"|`([^`$]*?)`)\s*[,)]/g
    const orphans: string[] = []
    for (const [path, text] of Object.entries(sources)) {
      if (path.includes('/locales/') || path.includes('__tests__')) continue
      for (const m of text.matchAll(re)) {
        const key = m[1] ?? m[2] ?? m[3]
        if (!key) continue
        if (!known.has(key)) orphans.push(`${path} → ${key}`)
      }
    }
    expect(orphans, `引用了词典不存在的键(运行时键名直穿 UI):\n${orphans.join('\n')}`).toEqual([])
  })

  it('值等值门禁:非 zh 语种不得照抄 zh 文案(LUMEN D5 / Q6)', () => {
    // 业主原话「依旧有语言缺失」的一种形态 = 键在对也在、值是中文原样。
    // 白名单只准收**跨语不变串**(自称语种名、技术标识、单位词)与
    // 日汉同形词(ja 的 保存/操作/名称 本身就是正确日语),逐条登记不放宽判据。
    const base = flatDict(zhDict)
    const others = Object.fromEntries(
      ALL_LANGS.filter(l => l !== 'zh').map(l => [l, flatDict(DICTS_BY_LANG[l])]),
    ) as Record<string, Record<string, string>>
    const bad: string[] = []
    for (const [l, dict] of Object.entries(others)) {
      for (const [k, v] of Object.entries(dict)) {
        if (v === base[k] && !ZH_INVARIANT_KEYS.has(k)) bad.push(`${l}.${k} = ${v}`)
      }
    }
    // 白名单自证:在册键必须**仍有语种照抄 zh**,否则登记已过期(防空转集合)
    const stale = [...ZH_INVARIANT_KEYS].filter(
      k => !Object.values(others).some(d => d[k] === base[k]),
    )
    expect(stale, `白名单在册但已无语种照抄(登记过期):\n${stale.join('\n')}`).toEqual([])
    expect(bad, `照抄中文的未翻译值:\n${bad.join('\n')}`).toEqual([])
  })

  it('值等值门禁:非英语区不得照抄英文(WO-152 令③)', () => {
    // 旧门禁只防「抄中文」;日语/韩语/葡语把英文原样留着 = 未翻译的另一形态。
    // zh==en 的技术串已由中文白名单覆盖;本臂专收「zh 有译文而某语种仍是 en」。
    const zh = flatDict(zhDict)
    const en = flatDict(enDict)
    const allowed = new Set<string>([
      ...EN_INVARIANT_EXTRA,
      ...[...ZH_INVARIANT_KEYS].filter(k => zh[k] === en[k]),
    ])
    const others = ALL_LANGS.filter(l => l !== 'zh' && l !== 'en')
    const dicts = Object.fromEntries(
      others.map(l => [l, flatDict(DICTS_BY_LANG[l])]),
    ) as Record<string, Record<string, string>>
    const bad: string[] = []
    for (const [l, dict] of Object.entries(dicts)) {
      for (const [k, v] of Object.entries(dict)) {
        if (v === en[k] && en[k] !== zh[k] && !allowed.has(k)) bad.push(`${l}.${k} = ${v}`)
      }
    }
    // 白名单自证:每条 extra 必须**仍有语种与 en 同串**,否则登记过期
    const stale = [...EN_INVARIANT_EXTRA].filter(
      k => !Object.values(dicts).some(d => d[k] === en[k]),
    )
    expect(stale, `en 白名单在册但已无语种同串(登记过期):\n${stale.join('\n')}`).toEqual([])
    expect(bad, `照抄英文的未翻译值:\n${bad.join('\n')}`).toEqual([])
  })

  it('全语种取词互异且非缺键回退', () => {
    const samples = ALL_LANGS.map((l) => {
      setLang(l)
      return t('common.close')
    })
    for (const v of samples) {
      expect(v).not.toBe('common.close')
    }
    expect(new Set(samples).size).toBe(ALL_LANGS.length)
  })

  it('插值 {param}', () => {
    setLang('zh')
    expect(t('common.total', { n: 5 })).toContain('5')
    expect(t('common.goToPage', { n: 2 })).toContain('2')
  })

  it('未知键原样返回', () => {
    expect(t('nope.missing' as never)).toBe('nope.missing')
  })

  it('语言切换影响取词(逐语种;V63 清单派生)', () => {
    setLang('zh')
    const zhValue = t('common.close')
    const seen = new Set([zhValue])
    for (const l of ALL_LANGS) {
      setLang(l)
      expect(t('common.close'), `${l} 取词回落 zh 或未定义`).not.toBe('common.close')
      seen.add(t('common.close'))
    }
    expect(seen.size).toBe(ALL_LANGS.length)
    setLang('zh')
  })

  it('lang ref 持久化往返(合法域 = ALL_LANGS 全集)', () => {
    for (const l of ALL_LANGS) {
      setLang(l)
      expect(lang.value).toBe(l)
    }
    setLang('zh')
  })
})

/**
 * T4(2026-12-15 令④):源码级重复键。JS 对象字面量后者覆盖前者 ⇒ 运行时扁平化
 * 看不见「同路径写了两遍」;旧门禁因此可能全绿,而前一份译文已被静默丢弃。
 * 判据 = 原始文本按缩进栈检测同层重复声明。
 */
describe('词典源码重复键 (T4)', () => {
  it('五语源码同一对象路径不得重复声明', () => {
    const sources = import.meta.glob('../../locales/*.ts', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>
    const failures: string[] = []
    let scanned = 0
    for (const [path, text] of Object.entries(sources)) {
      if (path.endsWith('index.ts') || path.endsWith('langs.ts')) continue
      scanned += 1
      const stack: Array<{ key: string, seen: Set<string> }> = [{ key: '', seen: new Set() }]
      for (const rawLine of text.split('\n')) {
        const line = rawLine.replace(/\/\/.*$/, '').trimEnd()
        if (!line.trim()) continue
        if (/^}\s*,?$/.test(line.trim())) {
          if (stack.length > 1) stack.pop()
          continue
        }
        const m = /^\s*([A-Za-z0-9_]+):\s*(.*)$/.exec(line)
        if (!m) continue
        const key = m[1]!
        const rest = m[2] ?? ''
        const top = stack[stack.length - 1]!
        if (top.seen.has(key)) failures.push(`${path}: ${[...stack.map(s => s.key), key].filter(Boolean).join('.')}`)
        top.seen.add(key)
        if (rest.trim() === '{') stack.push({ key, seen: new Set() })
      }
    }
    expect(scanned, '词典源扫描面').toBeGreaterThanOrEqual(5)
    expect(failures, `同路径重复声明:\n${failures.join('\n')}`).toEqual([])
  })
})

/**
 * STRATUM_V1 D12(业主要求⑩「完全整改修复多语言」的门禁面)。
 *
 * 业主引的生产串 `e=>qS(String(e.section??` 出自 `router/index.ts` 的**动态取键器**:
 * 键由字符串拼出 ⇒ 既有「引用存在性」门禁显式跳过含 `${}` 的模板键,而 `as MessageKey`
 * 断言又让 vue-tsc 失去校验 ⇒ 这条路径长期**不可证**。本 describe 把不可见面变红测:
 *  (a) 拼键穷举 —— 闭合值域逐值 × 四语取词必须命中且非键名回退;
 *  (b) 非 i18n 直穿 —— 业务面模板内禁中文文案字面量(注释除外)。
 */
describe('动态键与直穿门禁 (STRATUM D12 / 要求⑩)', () => {
  /**
   * STACK_V1 IC-06:拼键域**必须全在册**。旧形态只登 4 域,另有 6 域
   * (`batch.*`×9 处、`mailTemplates.purpose.*`×4、`strategy.*`×3、`wallet.kind.*`、
   * `redeemCodes.status.*`、`usageHub.*`)在 `as MessageKey` 断言下永久失去校验。
   * 值域逐条注明**代码侧真值源**(类型联合或常量表)⇒ 类型加了值而这里没加,
   * 由「逐值必命中键」臂当场红;新增拼键域而未登记,由下方扫描器臂红。
   */
  const DYNAMIC_KEY_DOMAINS: Array<[prefix: string, values: readonly string[]]> = SHARED_DYNAMIC_KEY_DOMAINS

  it('拼键穷举:闭合值域逐值在全语种都有料(D12-a)', () => {
    const known = new Set(dictKeys('zh'))
    for (const [prefix, values] of DYNAMIC_KEY_DOMAINS) {
      expect(values.length, `${prefix} 值域`).toBeGreaterThanOrEqual(3)
      for (const v of values) {
        const key = `${prefix}.${v}`
        expect(known.has(key), `zh 缺键 ${key}`).toBe(true)
        const perLang = ALL_LANGS.map((l) => {
          setLang(l)
          return t(key as never)
        })
        for (const [i, val] of perLang.entries()) {
          expect(val, `${perLang[i]} = ${key}(${ALL_LANGS[i]}) 未取得文案`).not.toBe(key)
        }
        // 非 zh 三语之间允许合法同串(白名单语义),但 zh 照抄面由上一门禁管
      }
    }
    setLang('zh')
  })

  /**
   * IC-06 反向臂:源码里每一处「模板拼出的词典键」都必须落在上表或开放域表内。
   * 判域不靠 `t(` 字面相邻(实际形态有两跳:`override(KEYS, \`prefix.${x}\`)`),
   * 而是**结构判据** —— 模板静态段必须恰为某个词典键的直接父段(`groups` 集),
   * 于是 `styles.foo.${x}` 之类噪声天然不入判域,而任何新的拼键面必入。
   *  ① 闭合域:值域 = 代码侧类型联合 ⇒ 逐值必须命中(上一臂管)。
   *  ② 开放域:键缺失是**设计**(回落声明原文/首字母大写)⇒ 只登记 + 规模自证,
   *    跨语种键集对账由「键对等」门禁管(那才是这类域的真判据)。
   */
  const OPEN_KEY_DOMAINS: Array<[prefix: string, min: number]> = [
    // COBALT_V1 D11:驱动文案的 i18n 覆盖表已迁入**驱动自带** `i18n.json`
    // (经 `/api/v1/admin/vendors` 下发)⇒ 前端词典的 `vendorI18n.*` / `vendorForm.*`
    // 开放域整体退役(`CT-11b` 臂禁回潮)。仅余 `oauth.*` 声明面字段标签。
    // `oauth.*` 字段标签:值域 = 驱动声明的 config_fields(+ 框架追加的门槛字段),
    // 自建平台可声明任意新名 ⇒ 未命中回落声明标签,属设计内开放域。
    // FERRUM_V1 FR-28:`subscription_min_account_age_days` 随订阅域退役删键
    // ⇒ 下限按剩余在役字段 16 校准(仍防「采集面空转」,非质量阈值)。
    ['oauth.fields', 16],
    // WO-165 令②⑥:营销驱动 manifest 标签(服务端声明;五语齐备由
    // `marketing_driver_i18n.mjs` 门禁管,本表只登记拼键域与下限防空转)。
    // WO-166 令③:条件域统一归门槛,任务专有驱动 4 件(bind_provider/token_usage
    // 已迁门槛域)⇒ 下限按在役 4 校准(仍防「采集面空转」,非质量阈值)。
    ['marketing.driver', 4],
    ['marketing.gate', 5],
  ]

  it('拼键域采集 ⇔ 在册表对账(IC-06)', () => {
    const sources = import.meta.glob('../../**/*.{vue,ts}', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>
    const known = dictKeys('zh')
    // 判域 = 词典**任意祖先段**(不止直接父段):`vendorForm.<vendor>.<field>.<part>`
    // 的拼键前缀只到第一段,直接父段判据会把它漏成「无拼键位」。
    const ancestors = new Set<string>()
    for (const k of known) {
      const parts = k.split('.')
      for (let i = 1; i < parts.length; i++) ancestors.add(`${parts.slice(0, i).join('.')}.`)
    }
    const scanned = new Map<string, number>()
    for (const [path, text] of Object.entries(sources)) {
      if (path.includes('/locales/') || path.includes('__tests__')) continue
      const bump = (p: string) => scanned.set(p, (scanned.get(p) ?? 0) + 1)
      for (const m of text.matchAll(/`([a-z][A-Za-z0-9_]*(?:\.[a-z][A-Za-z0-9_]*)*)\.\$\{/g)) {
        if (ancestors.has(`${m[1]}.`)) bump(`${m[1]}.`)
      }
      for (const m of text.matchAll(/\(\s*'([a-z][A-Za-z0-9_]*(?:\.[a-z][A-Za-z0-9_]*)*)\.'\s*\+/g)) {
        if (ancestors.has(`${m[1]}.`)) bump(`${m[1]}.`)
      }
    }
    // 采集面自证:拼键位必须成规模(防「扫描空转 ⇒ 恒真」)
    expect([...scanned.values()].reduce((a, b) => a + b, 0)).toBeGreaterThanOrEqual(20)
    const closed = new Set(DYNAMIC_KEY_DOMAINS.map(([p]) => `${p}.`))
    const open = new Set(OPEN_KEY_DOMAINS.map(([p]) => `${p}.`))
    const unregistered = [...scanned.keys()].filter(p => !closed.has(p) && !open.has(p))
    const dead = [...closed, ...open].filter(p => !scanned.has(p))
    expect(unregistered, `未登记的拼键域(补进 DYNAMIC_KEY_DOMAINS 或开放域表):\n${unregistered.join('\n')}`).toEqual([])
    expect(dead, `在册却已无拼键位的域(登记过期):\n${dead.join('\n')}`).toEqual([])
    for (const [prefix, min] of OPEN_KEY_DOMAINS) {
      const n = known.filter(k => k.startsWith(`${prefix}.`)).length
      expect(n, `开放域 ${prefix} 规模`).toBeGreaterThanOrEqual(min)
    }
  })

  it('errCodes 组键名即后端稳定码 ⇒ 全语种齐备', () => {
    const codes = Object.keys((zhDict as { errCodes: Record<string, string> }).errCodes)
    expect(codes.length, 'errCodes 采集下限').toBeGreaterThanOrEqual(50)
    const others = Object.fromEntries(
      ALL_LANGS.filter(l => l !== 'zh')
        .map(l => [l, Object.keys((DICTS_BY_LANG[l] as { errCodes: Record<string, string> }).errCodes)]),
    )
    for (const [l, keys] of Object.entries(others)) {
      expect(new Set(keys), `${l} errCodes 键集`).toEqual(new Set(codes))
    }
  })

  it('THORIUM D8:a11y 属性面 aria-label 禁裸英文(锚点须走 t())', () => {
    const sources = import.meta.glob('../../{pages,components,oauth}/**/*.vue', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>
    const files = Object.entries(sources).filter(([p]) => !p.includes('/ui/'))
    // 扫描面自证
    expect(files.length).toBeGreaterThanOrEqual(80)
    const bad: string[] = []
    for (const [path, text] of files) {
      const tpl = /<template>([\s\S]*)<\/template>/.exec(text)?.[1]
      if (!tpl) continue
      for (const m of tpl.matchAll(/(?<![:-])aria-label="([A-Za-z][\w -]{2,40})"/g)) {
        // 裸英文静态 aria-label = 读屏用户收到不经翻译的字符串(值若为技术串如
        // URL/许可证名,应经 :aria-label 绑定变量形态,不在本判据面)
        bad.push(`${path}: aria-label="${m[1]}"`)
      }
    }
    expect(bad, `a11y 属性面裸英文(应走 t()):\n${bad.join('\n')}`).toEqual([])
  })

  it('业务面模板内禁中文文案字面量(D12-b)', () => {
    const sources = import.meta.glob('../../{pages,components,composables,forms,oauth}/**/*.{vue,ts}', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>
    const files = Object.entries(sources).filter(([p]) => !p.includes('/ui/'))
    // 扫描面自证:glob 空命中即「零违规」假绿(本仓在册教训)
    expect(files.length).toBeGreaterThanOrEqual(50)
    const bad: string[] = []
    for (const [path, text] of files) {
      const tpl = /<template>([\s\S]*)<\/template>/.exec(text)?.[1]
      if (!tpl) continue
      const visible = tpl.replace(/<!--[\s\S]*?-->/g, '')
      const hit = /[一-鿿]/.exec(visible)
      if (hit) bad.push(`${path} → ${hit[0]}`)
    }
    expect(bad, `模板内出现未经词典的中文文案:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * STACK_V1 IC-07 编译门禁:引擎换 vue-i18n 后,消息文法(链接消息 `@` /
   * 复数分档 `|`)是**新的失效面**
   * —— 旧自研引擎按纯模板处理,`@`(邮箱)与 `|`(复数选择)永远不会报错;官方引擎
   * 会编译失败并把异常抛到取词点(实测 `admin@example.com` 即触发)。
   * 判据 = 全键 × 全语种逐一编译取词,任何一次抛错即红。
   */
  // THULIUM_V1 D2(第六十七次业主令②):「计价模式」一名一义 —— 五语列头值逐一
  // 期望钉死 + 旧词(计费方式 / 计价方式)禁以任何 locale 值形态复辟(历史叙述住
  //  docs/TERMS.md 与批次文档,不进词典)。
  it('计价模式词单源(令②:五语列头值钉死 + 旧词禁复辟)', () => {
    const want: Record<string, string> = {
      zh: '计价模式',
      en: 'Pricing mode',
      ja: '課金モード',
      ko: '과금 모드',
      pt: 'Modo de precificação',
    }
    for (const [l, expectValue] of Object.entries(want)) {
      const dict = DICTS_BY_LANG[l] as { metrics?: { billingMode?: string } }
      expect(dict.metrics?.billingMode, `${l}: metrics.billingMode 值不符(令② 期望「${expectValue}」)`)
        .toBe(expectValue)
    }
    const banned = ['计费方式', '计价方式']
    const bad: string[] = []
    for (const [l, dict] of Object.entries(DICTS_BY_LANG)) {
      for (const [k, v] of Object.entries(flatDict(dict))) {
        if (banned.some(w => v.includes(w))) bad.push(`${l}.${k} = ${v}`)
      }
    }
    expect(bad, `旧词以 locale 值形态复辟:\n${bad.join('\n')}`).toEqual([])
  })

  it('全键全语种可编译(IC-07:消息文法不容失效值)', () => {
    const keys = dictKeys('zh')
    // 采集面下限(PALLADIUM D5 调整:1400 → 1250)。
    // V82 孤儿键清算删掉 173 枚零消费键后,词典真实规模是 1277;这条下限的存在理由
    // 仍是防「什么都没扫到 = 假绿」,不是「不许删键」—— 故按清算后的规模留 25 枚余量。
    expect(keys.length).toBeGreaterThanOrEqual(1250)
    const bad: string[] = []
    for (const l of ALL_LANGS) {
      setLang(l)
      for (const k of keys) {
        try {
          t(k as never, { n: 2, count: 2, year: 2026, min: 1, max: 2, digits: 6, seconds: 60, models: 1, routes: 1, names: 'x', brand: 'B', rules: 'r', charset: 'c', limit: 1, window: 60, protocol: 'p', permission: 'x', permissionName: 'y', code: 'c2', message: 'm', extra: 'e' })
        }
        catch (e) {
          bad.push(`${l}.${k} → ${(e as Error).message.split('\n')[0]}`)
        }
      }
    }
    expect(bad, `消息编译失败(文法冲突):\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * STACK_V1 IC-01 复数门禁:手搓 `(s)` 在 n=1 时输出错形(`1 line(s)`)。
   * 有复数语法的语种(en/pt)必须走**官方复数轨**(`|` 分档 + `Intl.PluralRules`;
   * vue-i18n 不吃 ICU MessageFormat —— 基线 `docs/guide/advanced/format.md` 明写
   * 「要用 ICU 得自实现 message compiler」,故本仓采标准形态)⇒
   * 同一键 n=1 与 n=2 取词必须不同,且值内不得再出现 `(s)` 形态。
   */
  it('en/pt 计数短语走引擎复数分档且 n=1 形正确(IC-01)', () => {
    // FERRUM_V1 D3:提供商面计数键(channels.bulkLines / channels.bulkAdded /
    // channels.bulkSubmit / channels.deleteConfirmCascade / physicalModels.deleteConfirmCascade)
    // 随提供商页面族退役删除 ⇒ 余量 = 目录多选件的 `catalogSelected`(在役复数键)。
    const COUNT_KEYS = [
      'physicalModels.catalogSelected',
    ] as const
    const bag = (n: number) => ({ n, count: n, routes: n, names: 'a, b' })
    for (const l of ['en', 'pt'] as const) {
      setLang(l)
      for (const k of COUNT_KEYS) {
        const one = t(k as never, bag(1))
        const many = t(k as never, bag(2))
        expect(one, `${l}.${k} 未随数量变形`).not.toBe(many)
        expect(one).not.toMatch(/\(\s*s\s*\)/)
        expect(one).toContain('1')
        expect(many).toContain('2')
        // 分档不得丢插值位(与 IC-08 ② 同判据的取词侧回显)
        expect(one).not.toContain('{')
        expect(many).not.toContain('{')
      }
    }
    setLang('zh')
  })

  /**
   * STACK_V1 IC-01b `(s)` 遮丑形态禁回潮:引擎已有官方复数轨(`|` 分档 +
   * `Intl.PluralRules`),`model(s)` 这种「单复数塞一个括号」的写法只可能出现在
   * 无复数能力的自研模板引擎时代。判据 = en/pt 全值扫描(单位缩写 `TTL (s)`
   * 前面有空格,不构成 `[a-z](s)` 形态,天然不在判域内;`http(s)` 是协议族名,
   * 显式在册)。
   */
  it('en/pt 词典值内无 `(s)` 复数遮丑(IC-01b)', () => {
    const bad: string[] = []
    for (const l of ['en', 'pt'] as const) {
      for (const [k, v] of Object.entries(flatDict(DICTS_BY_LANG[l]))) {
        for (const m of v.matchAll(/[a-z]{2,}\(s\)/g)) {
          if (m[0] !== 'http(s)') bad.push(`${l}.${k} → ${m[0]}`)
        }
      }
    }
    expect(bad, `手搓复数遮丑未走引擎复数轨:\n${bad.join('\n')}`).toEqual([])
  })

  /**
   * STACK_V1 IC-08 占位符同源门禁:换 vue-i18n 后插值名是**契约**而非注释 ——
   * 语种间轴名不一致 ⇒ 该语种取词漏字面量,且复数选择轴只认 `n`/`count`,
   * 不一致还会**静默**丢掉复数变形(本批实测:已随 FERRUM_V1 D3 退役的
   * `channels.deleteConfirmCascade` 在五语里两种轴名并存;而「`|` 分档」在 vue-i18n 里
   * **不是字面量**,内含的插值位按集合而非重数比对)。
   * 判据 = 全键 × 全语种占位符集合与 zh 逐一相等(转义 `{'@'}` 不入判域)。
   */
  it('全语种插值占位符集合与 zh 相同(IC-08)', () => {
    /** 转义 `{'…'}` 先摘除(它是字面量文法,不是插值位)。 */
    const parseSlots = (s: string) => new Set(
      [...s.replace(/\{'[^']*'\}/g, '').matchAll(/\{([^{}]+)\}/g)].map(m => (m[1] ?? '').trim()),
    )
    const key = (set: Set<string>) => [...set].sort().join(',')
    const base = flatDict(zhDict)
    const bad: string[] = []
    let pluralCases = 0
    let compared = 0
    for (const l of ALL_LANGS) {
      for (const [k, v] of Object.entries(flatDict(DICTS_BY_LANG[l]))) {
        const zhValue = base[k]
        if (zhValue === undefined) continue
        compared++
        // ① 跨语种:占位符**集合**相同(复数分档会重复同一插值位 ⇒ 不按重数比)
        if (key(parseSlots(v)) !== key(parseSlots(zhValue))) {
          bad.push(`${l}.${k}: [${key(parseSlots(v))}] ≠ zh [${key(parseSlots(zhValue))}]`)
        }
        // ② 同一条消息内:每个 `|` 分档都必须携带全部插值位 ——
        //    漏一档 = n=1 时该值**静默消失**(本批施工期真实踩中:单数档漏了 `{names}`)
        const cases = v.replace(/\{'[^']*'\}/g, '').split('|')
        if (cases.length > 1) {
          pluralCases += cases.length
          const all = parseSlots(v)
          for (const [i, c] of cases.entries()) {
            const missing = [...all].filter(s => !parseSlots(c).has(s))
            if (missing.length) bad.push(`${l}.${k} 第 ${i + 1} 档漏插值位: ${missing.join(',')}`)
          }
        }
      }
    }
    // 采集面自证:比对次数与复数分档数都必须成规模(防「比较集为空 ⇒ 恒真」)
    expect(compared).toBeGreaterThanOrEqual(6000)
    expect(pluralCases).toBeGreaterThanOrEqual(8)
    expect(bad, `跨语种占位符不同源 / 分档漏位:\n${bad.slice(0, 30).join('\n')}`).toEqual([])
  })
})
