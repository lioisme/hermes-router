#!/usr/bin/env node
/**
 * STACK_V1 TY-01:契约对账 —— 后端**响应信封键** ⇔ 前端具名响应形状,双向两条判据。
 *
 * 为什么是「信封键」而不是原判据的「逐字段集合相等」(已如实降级并登记为 TY-01b):
 * 本仓响应形状绝大多数由 `json!` 现场拼装(实测 `api/admin.rs` 112 枚 `json!` vs
 * 全 api crate 25 处 `derive(Serialize)`),既没有可挂 `utoipa` 的结构体面,也无法从
 * Rust 侧可靠还原「某实体的字段全集」—— 同一实体的键会跨函数拼装(`public_channel`
 * + `public_channel_with_counts` 的 insert)或由 serde 派生。字段级对账的前置条件 =
 * 后端先有 typed DTO 波次。信封层则可靠:TY-03 之后单实体写一律 `{ "<entity>": dto }`
 * ⇒ 键名在响应位字面量上,任一侧改名即红,而这正是「前端静默拿 undefined」的入口。
 *
 * 采集下限自证:各段解析量低于阈值即红 —— 解析器坏掉不得伪装成「零违规」。
 */
import fs from 'node:fs'
import path from 'node:path'

const ROOT = process.argv[2] ?? '.'
// 两条 HTTP 呈现腿都要扫:`/admin/*`、`/v1/*` 在 api crate,而 `/auth/*`(含
// `/auth/oauth/identities`)在 iam crate —— 只扫前者会把后者的真形状误判成死契约。
const BACKEND_SRC = ['rust/interface/api/src', 'rust/interface/iam/src', 'rust/interface/platform/src']
const TYPES = path.join(ROOT, '..', 'hermes-web/src/api/types.ts')

/** 后端在响应位发的、前端**故意**不具名承载的键(键 → 理由)。
 *  实测现值仅一条(202 防枚举回执,SDK 返回 void)。此表是机制而非兜底:
 *  判据③会在条目不再必要(形状消失或前端已具名)时判红 —— 死豁免就是
 *  「代码改了门禁还绿」的现形形态,不留。 */
const BACKEND_NOT_ENVELOPE = new Map([
  ['accepted', '`/auth/*` 的 202 防枚举回执(iam 三处发码路径):前端 SDK 一律 `Promise<void>`,零消费者 ⇒ 不为其造具名形状'],
])

/** 前端 `*Envelope` 键在后端 `json!` 字面量里找不到的(如 serde 结构体直出)⇒ 豁免表。
 *  现为空集:`tools`(V14 `ClientEnvelope` 声明位)豁免已随厂商面退役删除
 *  (前端不再声明该信封键 ⇒ 判据③判「死豁免」并已清除);新增条目须确有形状。 */
const FRONTEND_NOT_JSON_LITERAL = new Map([
  ['flow_id', 'OAuth 流起点由 `flow_payload` Map 逐键插入（非 json! 字面量），实际发送见 upstream_oauth.rs::record_flow'],
  ['interval', '同上：device_code/qr/sms 的轮询间隔由 flow_payload Map 发送'],
  ['phone_hint', '同上：sms 起点由 flow_payload Map 发送'],
  ['poll_credential', '同上：device_code/qr/sms 的轮询凭据由 flow_payload Map 发送'],
  ['qr_content', '同上：qr 起点由 flow_payload Map 发送'],
  ['user_code', '同上：device_code 起点由 flow_payload Map 发送'],
  ['verification_url', '同上：device_code 起点由 flow_payload Map 发送'],
])

const read = p => fs.readFileSync(p, 'utf8')
function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name)
    if (e.isDirectory()) { walk(p, out); continue }
    if (e.name.endsWith('.rs')) out.push(p)
  }
  return out
}

/** 去注释后再取属性名:块注释里的 `STACK_V1 D1:` 之类曾被当成字段(假红两次)。 */
function stripComments(s) {
  return s.replace(/^[ \t]*\/\/.*$/gm, '').replace(/\/\*[\s\S]*?\*\//g, '')
}

/** 属性名切分:单行式(`{ a: X; b: Y }`)与多行式都要吃到 ⇒ 按 `;`/换行拆段取前导标识。
 *  (旧版只认「行首两空格」⇒ 39 枚单行信封里只认出 1 个键 = 假红遍地) */
function propsOf(body) {
  return body
    .split(/[;\n]/)
    .map(seg => /^\s*(\w+)\??:\s/.exec(seg)?.[1])
    .filter(Boolean)
}
const typesSrc = stripComments(read(TYPES))
/** 具名响应形状(TY-02 命名口径:`*Envelope` 信封 / `*PageDto` 分页 / `*Dto` 载荷)。 */
const shapes = [...typesSrc.matchAll(/^export interface (\w*(?:Envelope|PageDto|Page|Dto))(?: extends [\w,<>&|{} ]+)? \{([^}]*)\}/gm)]
/** 判据①的对照面 = 前端**全部**具名形状(含 `BatchResult` 这类未后缀化的载荷类型):
 *  该判据要问的是「后端发的这个键,前端有没有任何地方为它具过名」,与命名口径无关。 */
const allIfaces = [...typesSrc.matchAll(/^export (?:interface|type) (\w+)[^{\n]*\{([^}]*)\}/gm)]
const declaredKeys = new Set()
for (const [, , body] of allIfaces) {
  for (const k of propsOf(body)) declaredKeys.add(k)
}
const shapeKeys = declaredKeys
/** `*Envelope` 的属性 = 信封键(判据②的作用域;多键信封也一并计)。 */
const envelopeKeys = new Set()
for (const [, name, body] of shapes) {
  if (!name.endsWith('Envelope')) continue
  for (const k of propsOf(body)) envelopeKeys.add(k)
}

const RESP_KEY = /Json\s*\(\s*json!\s*\(\s*\{\s*"([a-z_]+)"\s*:/g
const ANY_KEY = /"([a-z_]+)"\s*:/g
const beResponseKeys = new Set()
const beAllKeys = new Set()
for (const dir of BACKEND_SRC) {
  for (const f of walk(path.join(ROOT, dir))) {
    const s = read(f)
    for (const m of s.matchAll(RESP_KEY)) beResponseKeys.add(m[1])
    for (const m of s.matchAll(ANY_KEY)) beAllKeys.add(m[1])
  }
}

let fail = 0
const say = (ok, msg) => {
  if (!ok) fail++
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${msg}`)
}

// ---- 采集下限自证(阈值为实测现值的安全下界:低于即解析器失效,不是「零违规」) ----
say(shapes.length >= 110, `采集下限 具名响应形状(*Envelope/*Dto/*PageDto/*Page)= ${shapes.length} (须 ≥110)`)
say(declaredKeys.size >= 240, `采集下限 前端具名形状键全集 = ${declaredKeys.size} (须 ≥240)`)
say(envelopeKeys.size >= 30, `采集下限 前端信封键 = ${envelopeKeys.size} (须 ≥30)`)
say(beResponseKeys.size >= 50, `采集下限 后端响应位首键 = ${beResponseKeys.size} (须 ≥50)`)
say(beAllKeys.size >= 320, `采集下限 后端 json! 键全集 = ${beAllKeys.size} (须 ≥320)`)

// ---- 判据①:后端响应位的每个首键,前端必须有具名承载 ----
for (const k of [...beResponseKeys].sort()) {
  if (shapeKeys.has(k) || BACKEND_NOT_ENVELOPE.has(k)) continue
  say(false, `后端响应信封键 ${k} 无前端具名形状承载(新增未跟上 / 改名残留)`)
}
// ---- 判据②:前端声明的每个信封键,后端必须真的发得出 ----
for (const k of [...envelopeKeys].sort()) {
  if (beAllKeys.has(k) || FRONTEND_NOT_JSON_LITERAL.has(k)) continue
  say(false, `前端信封键 ${k} 后端从未发出(死契约 / 后端改名未跟上)`)
}
// ---- 判据③:白名单条目必须**仍然必要**(形状消失即须删除,不留死豁免) ----
let keptBe = 0
for (const k of BACKEND_NOT_ENVELOPE.keys()) {
  if (beResponseKeys.has(k) && !shapeKeys.has(k)) { keptBe++; continue }
  say(false, `白名单条目已不必要:后端响应位 ${k}(删该豁免并复核)`)
}
let keptFe = 0
for (const k of FRONTEND_NOT_JSON_LITERAL.keys()) {
  if (envelopeKeys.has(k) && !beAllKeys.has(k)) { keptFe++; continue }
  say(false, `白名单条目已不必要:前端信封键 ${k}(删该豁免并复核)`)
}
console.log(`ok   白名单在册:后端 ${keptBe} 条 / 前端 ${keptFe} 条`)

console.log(fail === 0
  ? `契约对账通过:具名形状 ${shapes.length} 枚 / 后端响应键 ${beResponseKeys.size} 枚双向一致`
  : `契约对账失败 ${fail} 条`)
process.exit(fail === 0 ? 0 : 1)
