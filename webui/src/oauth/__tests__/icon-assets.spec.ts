import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { poolHit } from '@/lib/brandIcons'

/**
 * 品牌图标声明 ↔ 池 ⇄ 出处台账对账门禁(HORIZON D6.5 起,MOLYBDENUM_V1 D20 重写)。
 *
 * 三条判据各自挡一种腐化:
 *  1. **声明的键必须在池内**:内置 OAuth 平台从 rust 声明面派生(`pub mod` ∩
 *     含注册桩的模块)—— 本文件因此**零品牌名字面量**(N5 呈现层
 *     具名禁令对测试面同样生效),新增一个声明而未落池 = 当场红。
 *     厂商驱动面已随 FERRUM_V1 D3 退役,本判据只剩 OAuth 平台声明面。
 *     池内确无该品牌资产 ⇒ 必须在 `assets/lobe/NOTICE.md` 的 `ASSET_GAPS:` 登记,
 *     而登记了却池内有文件 ⇒ 同样红(缺口表不得养死资产)。
 *  2. **磁盘 ⇄ lock.json 逐项等值(双向)+ sha256 相符**:挡「静默换图」与
 *     「加一枚无人登记的图」两个方向;台账由 `scripts/lobe_assets.mjs --sync` 生成,
 *     手抄 950 行哈希必然过期,故台账本身也是产物。
 *  3. **全量集成不得缩水**:池样本下限 + lock.version 与 NOTICE 登记的上游版本一致。
 *
 * 旧形态的「三域三目录 + 每域一份手抄 NOTICE」随 D20 退役(挑选与改名本身就是
 * 二次加工);解析一律经 `poolHit` 单源,本文件顺带自证编译期 glob 未失配。
 */

const here = dirname(fileURLToPath(import.meta.url))
// spec 位于 webui/src/oauth/__tests__ → 回溯 4 层 = 仓库根
const repoRoot = join(here, '..', '..', '..', '..')
const oauthSrcDir = join(repoRoot, 'rust', 'foundation', 'oauth', 'src')
const poolDir = join(repoRoot, 'webui', 'src', 'assets', 'lobe')
const noticePath = join(poolDir, 'NOTICE.md')

const poolAssets = import.meta.glob('../../assets/lobe/*.svg', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>

const poolStems = new Set(
  Object.keys(poolAssets).map(k => k.match(/\/([^/]+)(-color)?\.svg$/)?.[1] ?? ''),
)

const notice = readFileSync(noticePath, 'utf-8')

/** 缺口名单从 NOTICE 的 `ASSET_GAPS:` 标记读(平台/厂商名不进测试源码) */
const ASSET_GAPS = new Set(
  (notice.match(/ASSET_GAPS:\s*([^\n-]+)/)?.[1] ?? '')
    .split(',')
    .map(s => s.trim().toLowerCase())
    .filter(Boolean),
)

/** 逐枚 sha256 台账(scripts/lobe_assets.mjs --sync 的产物) */
interface AssetLock {
  source: string
  version: string
  license: string
  files: Record<string, string>
}
const lockPath = join(poolDir, 'lock.json')
const lock: AssetLock = JSON.parse(readFileSync(lockPath, 'utf-8')) as AssetLock

/** 声明面事实源:lib.rs 模块清单 ∩ 含 inventory 注册桩的模块(provider) */
function declaredBuiltinProviders(): string[] {
  let libSource: string
  try {
    libSource = readFileSync(join(oauthSrcDir, 'lib.rs'), 'utf-8')
  } catch (err) {
    // fail-closed:声明面不可读时红测,绝不静默放行
    throw new Error(`无法读取 OAuth 声明面(${oauthSrcDir}/lib.rs):对账门禁需要仓库完整检出; ${String(err)}`, { cause: err })
  }
  return [...libSource.matchAll(/^pub mod (\w+);$/gm)]
    .map(m => m[1] ?? '')
    .filter((mod) => {
      const source = readFileSync(join(oauthSrcDir, `${mod}.rs`), 'utf-8')
      return source.includes('crate::OAuthProviderRegistration')
    })
}


/** 键 → 池内是否可解析(走生产同一单源,禁在测试里复刻解析式) */
function resolvesInPool(key: string): boolean {
  return Boolean(poolHit(key))
}

describe('声明 ↔ 全量池对账(D20/D21)', () => {
  it('池非空且达规模下限(扫描器自证,禁「零文件 = 零违规」假绿)', () => {
    expect(Object.keys(poolAssets).length).toBeGreaterThanOrEqual(900)
  })

  it('每个内置 OAuth 平台声明键在池内可解析,或在 NOTICE 登记缺口', () => {
    const builtins = declaredBuiltinProviders()
    expect(builtins.length, '内置平台派生为空 = 声明面正则失效').toBeGreaterThanOrEqual(2)
    for (const id of builtins) {
      const key = id.toLowerCase().replace(/[^a-z0-9]/g, '')
      if (ASSET_GAPS.has(key)) continue
      expect(resolvesInPool(id), `内置平台资产缺失,且未登记缺口: ${key}`).toBe(true)
    }
  })

  it('缺口表自证:在册缺口必须真无资产(禁「挂缺口名头养死资产」)', () => {
    expect(ASSET_GAPS.size, '缺口表为空 = 本判据空转').toBeGreaterThanOrEqual(1)
    for (const key of ASSET_GAPS) {
      expect(poolStems.has(key), `在册缺口 ${key} 却存在资产文件(缺口表过期)`).toBe(false)
    }
  })
})

describe('磁盘 ⇄ lock.json 逐项等值(D20 出处台账)', () => {
  const disk = Object.keys(poolAssets).map(k => k.split('/').pop()!).filter(Boolean)

  it('lock 覆盖磁盘每一枚,且字节哈希相符(挡静默换图)', () => {
    for (const file of disk) {
      const expected = lock.files[file]
      expect(expected, `池内文件未经 lock.json 登记: ${file}`).toBeTruthy()
      const actual = createHash('sha256').update(readFileSync(join(poolDir, file))).digest('hex')
      expect(actual, `${file}: 资产字节与 lock.json 不符`).toBe(expected)
    }
    expect(disk.length).toBeGreaterThanOrEqual(900)
  })

  it('lock 的每一条都在磁盘上(挡「清单领先于文件」的半拷贝)', () => {
    for (const file of Object.keys(lock.files)) {
      expect(disk, `lock 登记而池内缺失: ${file}`).toContain(file)
    }
  })

  it('台账元数据与 NOTICE 归属登记同源(版本 / 许可 / 来源)', () => {
    expect(lock.source).toBe('@lobehub/icons-static-svg')
    expect(lock.license).toBe('MIT')
    expect(notice).toContain(lock.source)
    expect(notice).toContain(lock.version)
    expect(notice.toLowerCase()).toContain('nominative use')
  })
})
