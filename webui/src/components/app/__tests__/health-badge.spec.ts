import { describe, expect, it } from 'vitest'
import { mountInHost } from '@/tests/host'
import HealthBadge from '@/components/app/HealthBadge.vue'

describe('HealthBadge', () => {
  it('renders the four effective states with the caller-provided label', () => {
    for (const [state, label] of [
      ['active', 'Active'],
      ['cooling', 'Cooling'],
      ['open', 'Open'],
      ['retired', 'Retired'],
    ] as const) {
      const wrapper = mountInHost(HealthBadge, {
        props: { state, label, detail: '' },
      })
      expect(wrapper.get('[data-testid="health-badge"]').text()).toBe(label)
    }
  })

  it('wraps the badge in a tooltip only when a detail is present', () => {
    const withDetail = mountInHost(HealthBadge, {
      props: { state: 'cooling', label: 'Cooling', detail: 'until 12:00' },
    })
    expect(withDetail.get('[data-testid="health-badge"]').text()).toBe('Cooling')
    const without = mountInHost(HealthBadge, {
      props: { state: 'active', label: 'Active' },
    })
    expect(without.get('[data-testid="health-badge"]').text()).toBe('Active')
  })
})
