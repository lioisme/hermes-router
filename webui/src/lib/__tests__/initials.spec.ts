import { describe, expect, it } from 'vitest'
import { firstGrapheme } from '../initials'

// RUTHENIUM_V1 D8/V93:头像恒单字素。负控 = 还原「取前两字符」缩写 ⇒ 前 4 例红。
describe('firstGrapheme 单字素', () => {
  it('拉丁名取首字母大写', () => {
    expect(firstGrapheme('admin')).toBe('A')
    expect(firstGrapheme('lioisme')).toBe('L')
  })

  it('中文名取首汉字', () => {
    expect(firstGrapheme('张三')).toBe('张')
  })

  it('emoji 与组合字符按字素取一', () => {
    // 家族 emoji 是多码点单字素
    expect(firstGrapheme('👨‍👩‍👧‍👦bob')).toBe('👨‍👩‍👧‍👦'.toUpperCase())
    expect(firstGrapheme('e\u0301clair')).toBe('É')
  })

  it('大写化后非单字素(ß→SS)时保留原形', () => {
    expect(firstGrapheme('ßeta')).toBe('ß')
  })

  it('首尾空白不参与取字素', () => {
    expect(firstGrapheme('  admin ')).toBe('A')
  })

  it('空名回退占位符', () => {
    expect(firstGrapheme('')).toBe('·')
    expect(firstGrapheme('   ')).toBe('·')
  })
})
