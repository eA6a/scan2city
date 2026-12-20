import fs from 'node:fs'
import { describe, expect, it } from 'vitest'
import { BUILDINGS } from '../lib/buildings'
import { LIBRARY } from './ModelLibrary'

const src = (p: string) => fs.readFileSync(new URL(p, import.meta.url), 'utf8')

describe('model library', () => {
  it('lists every hand-made model with a thumbnail, a GLB and a toolbar entry', () => {
    const buildings = src('../scene/Buildings.tsx')
    const toolbar = src('./Toolbar.tsx')
    const ar = src('../i18n/ar.ts')
    expect(LIBRARY.length).toBe(11)
    for (const { type } of LIBRARY) {
      expect(BUILDINGS[type], type).toBeDefined()
      expect(fs.existsSync(new URL(`../../public/thumbs/${type}.jpg`, import.meta.url)), `thumb ${type}`).toBe(true)
      const glb = buildings.match(new RegExp(`${type}: builtinModel\\('${type}', '([\\w-]+\\.glb)'\\)`))?.[1]
      expect(glb, `builtin model for ${type}`).toBeTruthy()
      expect(fs.existsSync(new URL(`../../public/models/${glb}`, import.meta.url)), glb).toBe(true)
      expect(toolbar).toContain(`tool: '${type}'`)
      expect(ar, `Arabic label for ${type}`).toContain(`'${BUILDINGS[type].label}':`.replace("'Townhouses':", 'Townhouses:').replace("'Souq':", 'Souq:'))
    }
  })
})
