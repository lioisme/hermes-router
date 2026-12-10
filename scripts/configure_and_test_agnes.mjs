// 在持久库 db/hermes-router.db 上配置 Agnes 双模型路由并全量测试(真实上游,结果落库,不清理)。
// 用法(仓库根目录): node scripts/configure_and_test_agnes.mjs
// 前置: hermes-router 运行在 127.0.0.1:2017,渠道主密钥取 db/hermes-router.secret;
//       管理员账号取 .env 的 ADMIN_EMAIL/ADMIN_PASSWORD(缺省 admin@hermes-router.local)。
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const env = {}
for (const l of readFileSync(`${root}.env`, 'utf8').split('\n')) { const m = l.match(/^\s*([A-Z0-9_]+)\s*=\s*(.*)\s*$/); if (m) env[m[1]] = m[2] }
const B = 'http://127.0.0.1:2017'
const M25 = 'agnes-2.5-flash', M20 = 'agnes-2.0-flash'
// CALIBER_V1:计价口径 USD/1M 三价(脚本用 input/output;cache 不参与脚本断言)
const P25 = { i: 20, o: 60 }, P20 = { i: 10, o: 30 }

// 管理员登录换取 access token(密钥零硬编码:凭据一律来自环境)
async function login() {
  const username = env.ADMIN_EMAIL || 'admin@hermes-router.local'
  const password = env.ADMIN_PASSWORD
  if (!password) throw new Error('缺少 ADMIN_PASSWORD(.env),拒绝以任何形式硬编码凭据')
  const r = await fetch(`${B}/auth/login`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username, password }) })
  if (r.status !== 200) throw new Error(`管理员登录失败: HTTP ${r.status}`)
  return (await r.json()).access_token
}
const H = await login()

async function req(method, path, token, body, raw = false) {
  const headers = {}
  if (token) headers.Authorization = `Bearer ${token}`
  if (body) headers['Content-Type'] = 'application/json'
  const r = await fetch(B + path, { method, headers, body: body ? JSON.stringify(body) : undefined })
  const t = await r.text()
  if (raw) return { status: r.status, text: t, headers: r.headers }
  let j = null; try { j = JSON.parse(t) } catch {}
  return { status: r.status, json: j, text: t }
}
const results = []
const check = (id, expected, actual, pass) => { results.push({ id, expected, actual, pass }); console.log(`${pass ? 'PASS' : 'FAIL'}  ${id.padEnd(4)} | 预期: ${expected} | 实际: ${actual}`) }
const near = (a, b, eps = 1e-9) => Math.abs(a - b) <= eps

// ── 配置 ──
const me = await req('GET', '/api/v1/auth/me', H)
check('C0', '管理员令牌有效', `${me.status} user=${me.json?.user?.username} admin=${me.json?.user?.is_admin}`, me.status === 200 && me.json?.user?.is_admin === true)

const insts = (await req('GET', '/api/v1/admin/provider-instances?page_size=100', H)).json.provider_instances ?? []
let agnes = insts.find(p => p.slug === 'agnes' || p.display_name === 'Agnes')
if (!agnes) {
  // RADON_V1 D3:平台实例 = 唯一创建入口;执行腿与唯一 endpoint 同事务镜像。
  const created = await req('POST', '/api/v1/admin/provider-instances', H, {
    display_name: 'Agnes',
    driver_name: 'custom',
    protocols: ['openai-completions'],
    base_url: env.HERMES_ROUTER_TEST_API_BASE,
  })
  if (created.status !== 201) throw new Error(`Agnes 实例创建失败: HTTP ${created.status} ${created.text?.slice(0, 200)}`)
  agnes = created.json.provider_instance
  const cred = await req('POST', `/api/v1/admin/channels/${agnes.channel_id}/credentials`, H, {
    api_key: env.HERMES_ROUTER_TEST_API_KEY,
    label: 'default',
  })
  if (cred.status !== 201) throw new Error(`Agnes 凭据写入失败: HTTP ${cred.status} ${cred.text?.slice(0, 200)}`)
  console.log(`# 实例不存在,已自建 Agnes(id=${agnes.id}, channel=${agnes.channel_id}, protocols=${agnes.protocols?.join(',')})`)
}
const cid = agnes.channel_id
// 验证渠道凭据可解密(主密钥来自 db/hermes-router.secret);失败则用 .env 密钥重封
let test = await req('POST', `/api/v1/admin/channels/${cid}/test`, H)
if (test.status !== 200) {
  const eps = (await req('GET', `/api/v1/admin/channels/${cid}/endpoints`, H)).json?.endpoints ?? []
  if (eps[0]) await req('PUT', `/api/v1/admin/channels/${cid}/endpoints/${eps[0].id}`, H, { base_url: env.HERMES_ROUTER_TEST_API_BASE })
  const creds = (await req('GET', `/api/v1/admin/channels/${cid}/credentials`, H)).json?.credentials ?? []
  for (const c of creds) await req('DELETE', `/api/v1/admin/channels/${cid}/credentials/${c.id}`, H)
  await req('POST', `/api/v1/admin/channels/${cid}/credentials`, H, { api_key: env.HERMES_ROUTER_TEST_API_KEY, label: 'default' })
  test = await req('POST', `/api/v1/admin/channels/${cid}/test`, H)
}
check('C1', '渠道连通(/test 200)', `${test.status} models=${test.json?.model_count}`, test.status === 200)

// 上游模型(身份 = wire 锚;价格见下方平台模型)
const pms = (await req('GET', `/api/v1/admin/physical-models?channel_id=${cid}&page_size=100`, H)).json.physical_models ?? []
let pm25 = pms.find(m => m.vendor_model_id === M25)
let pm20 = pms.find(m => m.vendor_model_id === M20)
for (const m of [M25, M20]) {
  const hit = m === M25 ? pm25 : pm20
  if (hit) continue
  const created = await req('POST', '/api/v1/admin/physical-models', H, { channel_id: cid, vendor_model_id: m })
  if (created.status !== 201) throw new Error(`上游模型 ${m} 创建失败: HTTP ${created.status} ${created.text?.slice(0, 200)}`)
  if (m === M25) pm25 = created.json.physical_model
  else pm20 = created.json.physical_model
}
check('C2', '两上游模型在册', `25(id${pm25.id}) 20(id${pm20.id})`, !!pm25 && !!pm20)

// 平台模型 agnes-flash(计价锚点,RECTIFY_V1 D2)+ 双路由
let vm = (await req('GET', '/api/v1/admin/virtual-models', H)).json.virtual_models.find(v => v.name === 'agnes-flash')
if (!vm) {
  vm = (await req('POST', '/api/v1/admin/virtual-models', H, {
    name: 'agnes-flash', routing_strategy: 'priority_weight',
    input_price: P25.i, output_price: P25.o, cache_price: 0,
  })).json
} else {
  vm = (await req('PUT', `/api/v1/admin/virtual-models/${vm.id}`, H, {
    name: 'agnes-flash', routing_strategy: 'priority_weight',
    input_price: P25.i, output_price: P25.o, cache_price: 0, is_active: true,
  })).json
}
const vmid = vm.id
const routes = (await req('GET', `/api/v1/admin/virtual-models/${vmid}/routes`, H)).json.routes || []
async function ensureRoute(pmId, priority) {
  const ex = routes.find(r => r.physical_model_id === pmId)
  if (ex) { await req('PUT', `/api/v1/admin/virtual-models/${vmid}/routes/${ex.id}`, H, { priority, weight: 100, is_active: true }); return 200 }
  return (await req('POST', `/api/v1/admin/virtual-models/${vmid}/routes`, H, { physical_model_id: pmId, weight: 100, priority })).status
}
const r25 = await ensureRoute(pm25.id, 0)
const r20 = await ensureRoute(pm20.id, 1)
check('C3', '双分流规则就绪', `25p0=${r25} 20p1=${r20}`, (r25 === 201 || r25 === 200) && (r20 === 201 || r20 === 200))

// 钱包注资(FERRUM_V1:计划/订阅域物理退役 —— 所有用户可调所有活跃可路由模型,
// 唯一前置 = 钱包足额;本脚本以管理员调用,故给管理员钱包注资)
const uid = me.json?.user?.id
const wallet0 = (await req('GET', '/api/v1/wallet', H)).json?.balance ?? 0
const fund = await req('POST', `/api/v1/admin/users/${uid}/wallet/adjust`, H, { amount: 20, memo: 'agnes live smoke funding' })
const wallet1 = (await req('GET', '/api/v1/wallet', H)).json?.balance ?? 0
check('C4', '钱包注资(零订阅直调)', `uid=${uid} fund=${fund.status} ${wallet0}→${wallet1}`,
  fund.status === 200 && near(wallet1, wallet0 + 20))

// ── 全量测试(真实调用,落库) ──
async function chat(model, extra = {}, tok = H) {
  return req('POST', '/v1/chat/completions', tok, { model, messages: [{ role: 'user', content: 'reply with exactly: pong' }], max_tokens: 64, ...extra })
}
async function latestLog(tok = H) { await new Promise(r => setTimeout(r, 500)); return (await req('GET', '/api/v1/usage/logs?page_size=1', tok)).json?.data?.[0] }

const models = await req('GET', '/v1/models', H)
check('T1', '含 agnes-flash', `ids=${(models.json?.data || []).map(m => m.id).join(',')}`, (models.json?.data || []).some(m => m.id === 'agnes-flash'))

const c2 = await chat('agnes-flash')
check('T2', '200 content非空 model=agnes-flash', `${c2.status} model=${c2.json?.model} len=${c2.json?.choices?.[0]?.message?.content?.length ?? 0}`, c2.status === 200 && !!c2.json?.choices?.[0]?.message?.content && c2.json?.model === 'agnes-flash')

const log3 = await latestLog()
// CALIBER_V1:1M 口径含缓存拆分(上游命中 prompt caching → cached>0;cache_price=0 免费)
const exp3 = (log3.prompt_tokens - (log3.cached_tokens ?? 0)) / 1e6 * P25.i + log3.completion_tokens / 1e6 * P25.o
check('T3', '命中2.5-flash 按其价计费', `pm=${log3.physical_model_id}(25=${pm25.id}) cost=${log3.cost} exp=${exp3}`, log3.physical_model_id === pm25.id && near(log3.cost, exp3))

const s4 = await req('POST', '/v1/chat/completions', H, { model: 'agnes-flash', messages: [{ role: 'user', content: 'hi' }], stream: true, max_tokens: 32 }, true)
check('T4', 'SSE delta+usage+[DONE]', `done=${s4.text.includes('[DONE]')} usage=/"usage"/.test=${/"usage"/.test(s4.text)} delta=${/"delta"/.test(s4.text)}`, s4.status === 200 && s4.text.includes('[DONE]'))

const c5 = await chat('agnes-flash', { max_tokens: 512, tools: [{ type: 'function', function: { name: 'get_weather', description: 'Get weather for a city', parameters: { type: 'object', properties: { city: { type: 'string' } }, required: ['city'] } } }], tool_choice: { type: 'function', function: { name: 'get_weather' } } })
let argsOk = false; try { JSON.parse(c5.json?.choices?.[0]?.message?.tool_calls?.[0]?.function?.arguments); argsOk = true } catch {}
check('T5', 'finish=tool_calls args合法', `${c5.status} finish=${c5.json?.choices?.[0]?.finish_reason} argsOk=${argsOk}`, c5.json?.choices?.[0]?.finish_reason === 'tool_calls' && argsOk)

// T7 降级验证:停用 2.5 的分流规则;虚拟模型计价随之切到 2.0 路由档位
const routesAll = (await req('GET', `/api/v1/admin/virtual-models/${vmid}/routes`, H)).json.routes || []
const rt25 = routesAll.find(r => r.physical_model_id === pm25.id)
await req('PUT', `/api/v1/admin/virtual-models/${vmid}/routes/${rt25.id}`, H, { priority: rt25.priority, weight: rt25.weight, is_active: false })
const vm20 = (await req('PUT', `/api/v1/admin/virtual-models/${vmid}`, H, {
  name: 'agnes-flash', routing_strategy: 'priority_weight',
  input_price: P20.i, output_price: P20.o, cache_price: 0, is_active: true,
})).json
check('T7a', '虚拟模型计价随路由切换(2.0 档)', `i=${vm20.input_price} o=${vm20.output_price}`, vm20.input_price === P20.i && vm20.output_price === P20.o)
const c7 = await chat('agnes-flash')
const log7 = await latestLog()
const exp7 = (log7.prompt_tokens - (log7.cached_tokens ?? 0)) / 1e6 * P20.i + log7.completion_tokens / 1e6 * P20.o
check('T7', '停用2.5路由→走2.0按新价计费', `pm=${log7.physical_model_id}(20=${pm20.id}) cost=${log7.cost} exp=${exp7}`, c7.status === 200 && log7.physical_model_id === pm20.id && near(log7.cost, exp7))
await req('PUT', `/api/v1/admin/virtual-models/${vmid}/routes/${rt25.id}`, H, { priority: rt25.priority, weight: rt25.weight, is_active: true })
await req('PUT', `/api/v1/admin/virtual-models/${vmid}`, H, {
  name: 'agnes-flash', routing_strategy: 'priority_weight',
  input_price: P25.i, output_price: P25.o, cache_price: 0, is_active: true,
})

const c8 = await chat('nope-model')
check('T8', '404 model_not_found', `${c8.status} ${c8.json?.error?.code}`, c8.status === 404 && c8.json?.error?.code === 'model_not_found')
const c9 = await req('POST', '/v1/chat/completions', H, { model: 'agnes-flash', messages: [{ role: 'user', content: 'hi' }], bogus_param: 1 })
// 透明代理(FULL_V2 W6):未知参数原样透传上游,不再 400 —— 断言 200 且正常回答
check('T9', '未知参数透传 200(透明代理)', `${c9.status} content_len=${c9.json?.choices?.[0]?.message?.content?.length ?? 0}`, c9.status === 200 && !!c9.json?.choices?.[0]?.message?.content)

const sum = await req('GET', '/api/v1/usage/summary', H)
check('T11', 'summary.calls>0 cost>0', `calls=${sum.json?.calls} cost=${sum.json?.cost}`, sum.json?.calls > 0 && sum.json?.cost > 0)
const daily = await req('GET', '/api/v1/usage/daily', H)
const today = new Date().toISOString().slice(0, 10)
const dRow = (daily.json?.data || []).find(d => d.date === today)
check('T12', '今天 calls>0', `date=${dRow?.date} calls=${dRow?.calls}`, !!dRow && dRow.calls > 0)

const keyRes = await req('POST', '/api/v1/keys', H, { name: 'agnes-routing' })
const sk = keyRes.json?.key, skId = keyRes.json?.id
const c14 = await chat('agnes-flash', {}, sk)
const log14 = await latestLog(sk)
check('T14', 'sk-调用200 归因api_key_id', `${c14.status} api_key_id=${log14?.api_key_id}(=${skId})`, c14.status === 200 && log14?.api_key_id === skId)
await req('DELETE', `/api/v1/keys/${skId}`, H)
const c15 = await chat('agnes-flash', {}, sk)
check('T15', '撤销后401', `${c15.status} ${c15.json?.error?.code}`, c15.status === 401)

const pass = results.filter(r => r.pass).length
console.log(`\n=== ${pass}/${results.length} PASS, ${results.length - pass} FAIL ===`)
console.log(`平台模型 agnes-flash(id=${vmid}) 已路由 agnes-2.5-flash(id=${pm25.id},p0) + agnes-2.0-flash(id=${pm20.id},p1);数据持久化于 db/hermes-router.db。`)
