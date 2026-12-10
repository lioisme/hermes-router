#!/usr/bin/env node
/**
 * secret_input_single_eye.mjs — ASTATINE_V1 D5（第八十四次业主令⑤）
 *
 * 判据（两条独立输入，任一破即红）：
 *  ① **唯一实现**：`webui/src` 的 `.vue` 里出现 `type="password"`（含绑定形态）
 *    只允许住 `PasswordInput.vue` / `SecretTextarea.vue` / `SecretReveal.vue`。
 *     其余页面必须用这些件 —— 禁再手写「眼睛」按钮/裸密码框。
 *  ② **原生揭示按钮已抑制**：全局样式必须含 `::-ms-reveal` 隐藏规则；否则
 *     Edge 会在自定义眼睛旁再画一枚原生眼睛（业主所报「双眼睛」）。
 *
 * 只扫 `.vue` 模板/脚本，不扫 i18n 与测试字符串。结果级判据 = e2e 截图（本件
 * 是静态门禁，不能替代真浏览器渲染，但能阻止回潮）。
 *
 * 用法：node scripts/validation/secret_input_single_eye.mjs [root]
 */
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(process.argv[2] ?? ".");
const srcRoot = path.join(root, "webui", "src");
const ALLOW = new Set([
  "components/app/PasswordInput.vue",
  "components/app/SecretTextarea.vue",
  "components/app/SecretReveal.vue",
]);

function walk(dir) {
  const out = [];
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory()) out.push(...walk(p));
    else if (ent.isFile() && ent.name.endsWith(".vue")) out.push(p);
  }
  return out;
}

const failures = [];
for (const file of walk(srcRoot)) {
  const rel = path.relative(srcRoot, file).split(path.sep).join("/");
  if (ALLOW.has(rel)) continue;
  const code = fs.readFileSync(file, "utf8")
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "");
  if (/type\s*=\s*["']password["']/.test(code) || /:\s*type\s*=\s*["'][^"']*password/.test(code)) {
    failures.push(`${rel}: 裸密码框（必须使用 PasswordInput / SecretTextarea）`);
  }
}

const css = fs.readFileSync(path.join(srcRoot, "assets", "index.css"), "utf8");
if (!/::-ms-reveal/.test(css) || !/display:\s*none/.test(css)) {
  failures.push("assets/index.css: 缺 ::-ms-reveal { display:none }（Edge 原生眼睛会与自定义眼睛并存）");
}

if (failures.length > 0) {
  console.log("FAIL  密钥输入单眼门禁：");
  for (const f of failures) console.log(`  - ${f}`);
  process.exit(1);
}
console.log("PASS  密钥输入单眼门禁（唯一实现 + 原生揭示按钮已抑制）");
