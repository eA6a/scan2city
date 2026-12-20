import { useStore } from '../store/useStore'

/** In showcase, tapping open ground (not a drag) closes the unit card. */
export function ShowcaseGround() {
  return (
    <mesh
      rotation-x={-Math.PI / 2}
      position={[0, 0.02, 0]}
      onClick={(e) => {
        if (e.delta > 8) return
        const s = useStore.getState()
        if (s.lead === null) s.select(null)
      }}
    >
      <planeGeometry args={[80, 80]} />
      <meshBasicMaterial transparent opacity={0} depthWrite={false} />
    </mesh>
  )
}
