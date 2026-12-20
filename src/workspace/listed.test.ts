import { describe, expect, it } from 'vitest'
import { listed } from './Workspace'

describe('listed', () => {
  it('shows a JSON list as its count and leaves the rest', () => {
    expect(listed('[{"a":1},{"a":2}]')).toBe(2)
    expect(listed('[]')).toBe(0)
    expect(listed('[not json')).toBe('[not json')
    expect(listed(4.5)).toBe(4.5)
  })
})
