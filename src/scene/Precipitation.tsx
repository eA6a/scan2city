/** Rain or snow: a box of falling points that follows the camera (visual only). */
import { useFrame, useThree } from '@react-three/fiber'
import { useMemo } from 'react'
import * as THREE from 'three'

import { useSky } from '../workspace/sky'
import { useSkyDerived } from './skyDerived'

const N = 9000
const BOX = 40

export function Precipitation() {
  const weather = useSky((s) => s.weather)
  const on = useSkyDerived() != null && (weather === 'rain' || weather === 'snow')
  const snow = weather === 'snow'
  const invalidate = useThree((s) => s.invalidate)
  const { geo, mat } = useMemo(() => {
    const p = new Float32Array(N * 3)
    for (let i = 0; i < p.length; i++) p[i] = (Math.random() - 0.5) * BOX
    const geo = new THREE.BufferGeometry()
    geo.setAttribute('position', new THREE.BufferAttribute(p, 3))
    const mat = new THREE.PointsMaterial({ transparent: true, depthWrite: false, sizeAttenuation: true, fog: true })
    return { geo, mat }
  }, [])
  mat.color.set(snow ? '#ffffff' : '#a9bdd1')
  mat.size = snow ? 0.09 : 0.05
  mat.opacity = snow ? 0.9 : 0.55
  useFrame(({ camera }, dt) => {
    if (!on) return
    const a = geo.attributes.position as THREE.BufferAttribute
    const p = a.array as Float32Array
    const fall = (snow ? 1.2 : 9) * Math.min(dt, 0.1)
    const t = performance.now() / 1000
    for (let i = 0; i < N; i++) {
      p[i * 3 + 1] -= fall
      if (snow) p[i * 3] += Math.sin(t + i) * 0.004
      if (p[i * 3 + 1] < -BOX / 2) p[i * 3 + 1] += BOX
    }
    a.needsUpdate = true
    points.position.copy(camera.position)
    invalidate()
  })
  const points = useMemo(() => new THREE.Points(geo, mat), [geo, mat])
  points.frustumCulled = false
  return on ? <primitive object={points} /> : null
}
