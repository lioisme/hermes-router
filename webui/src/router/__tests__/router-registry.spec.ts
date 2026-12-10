import { describe, expect, it } from 'vitest'
import router from '@/router'

describe('router registry', () => {
  it('registers the public and console surfaces', () => {
    const paths = router.getRoutes().map(route => route.path)
    expect(paths).toContain('/login')
    expect(paths).toContain('/console/payments')
    expect(paths).toContain('/console/users')
    expect(router.resolve('/login').matched.length).toBeGreaterThan(0)
  })
})
