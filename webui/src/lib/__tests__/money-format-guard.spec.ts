import { describe, expect, it } from 'vitest'

// 扫描实际业务源码；注释里的回归示例不是呈现代码。
function stripComments(code: string): string {
  return code.replace(
    /<!--[\s\S]*?-->|\/\*[\s\S]*?\*\/|\/\/[^\r\n]*|'(?:\\[\s\S]|[^'\\])*'|"(?:\\[\s\S]|[^"\\])*"|`(?:\\[\s\S]|[^`\\])*`/g,
    text => /^(?:<!--|\/\*|\/\/)/.test(text) ? ' ' : text,
  )
}

const SOURCES = Object.entries(
  import.meta.glob<string>([
    '/src/**/*.{vue,ts}',
    '!**/{__tests__,tests,node_modules}/**',
    '!**/*.{spec,test}.ts',
  ], {
    eager: true,
    query: '?raw',
    import: 'default',
  }),
).map(([file, code]) => ({ file, code: stripComments(code) }))

const RULES = [
  {
    name: 'no-template-dollar-prefix: 插值之间禁手拼 $',
    pattern: /\}\}\s*\$\s*\{\{/,
    samples: ['{{ sign }}${{ formatUsd(1) }}', '{{ sign }} $ {{ formatSignedUsd(kind, 1) }}'],
  },
  {
    name: 'no-standalone-dollar-prefix: 金额插值前禁独立 $',
    pattern: /\$\s*\{\{\s*format(?:Usd|SignedUsd|DeltaUsd)\s*\(/,
    samples: ['${{ formatUsd(1) }}', '$ {{ formatSignedUsd(kind, 1) }}', '${{ formatDeltaUsd(1) }}'],
  },
  {
    name: 'no-concat-dollar: JS 面禁单双引号 dollar 串拼金额',
    pattern: /(['"])\$\1\s*\+\s*format(?:Usd|SignedUsd|DeltaUsd)\s*\(/,
    samples: [
      `'$' + formatUsd(1)`,
      '"$" + formatUsd(1)',
      `'$' + formatSignedUsd(kind, 1)`,
      '"$" + formatDeltaUsd(1)',
    ],
  },
]

describe('金额呈现单源（令⑪ / T2）', () => {
  it(`采集 src 全业务 vue/ts，排除测试（${SOURCES.length} 文件）`, () => {
    expect(SOURCES.length).toBeGreaterThan(100)
    expect(SOURCES.some(({ file }) => file === '/src/api/types.ts')).toBe(true)
    expect(SOURCES.some(({ file }) => file === '/src/components/console/WalletLedgerPanel.vue')).toBe(true)
    expect(SOURCES.filter(({ file }) => /\/(?:__tests__|tests|node_modules)\/|\.(?:spec|test)\.ts$/.test(file))).toEqual([])
  })

  for (const rule of RULES) {
    it.each(rule.samples)(`负控 ${rule.name}: %s`, (sample) => {
      expect(rule.pattern.test(stripComments(sample))).toBe(true)
    })

    it(`${rule.name}，业务代码零命中`, () => {
      expect(SOURCES.filter(({ code }) => rule.pattern.test(code)).map(({ file }) => file)).toEqual([])
    })
  }

  it.each(RULES.flatMap(rule => rule.samples))('注释示例不触发: %s', (sample) => {
    for (const comment of [`<!-- ${sample} -->`, `/* ${sample} */`, `// ${sample}`, `const n = 1 // ${sample}`]) {
      const code = stripComments(comment)
      expect(RULES.some(rule => rule.pattern.test(code)), comment).toBe(false)
    }
  })

  it('字符串中的 URL 和注释标记不会吞掉后续违规代码', () => {
    const code = stripComments(`const url = 'https://example.com/*path*/'; const amount = "$" + formatUsd(1)`)
    expect(code).toContain('https://example.com/*path*/')
    expect(RULES[2]!.pattern.test(code)).toBe(true)
  })
})
