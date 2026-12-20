import { useLook, useSun } from './look'

/** The one golden-hour rig: warm low sun with soft shadows, sky/ground bounce and a cool rim. */
export function Lighting() {
  const look = useLook()
  const s0 = useSun()
  // keep the shadow camera above the ground when the sun sets
  const sun = [s0[0], Math.max(s0[1], 0.05), s0[2]]
  const d = 40
  return (
    <>
      <hemisphereLight args={[look.hemiSky, look.hemiGround, look.hemi]} />
      <ambientLight intensity={0.18} color="#ffe9d6" />
      <directionalLight
        position={[sun[0] * d, sun[1] * d, sun[2] * d]}
        intensity={look.sunIntensity}
        color={look.sun}
        castShadow
        shadow-mapSize={[2048, 2048]}
        shadow-camera-left={-19}
        shadow-camera-right={19}
        shadow-camera-top={19}
        shadow-camera-bottom={-19}
        shadow-camera-near={5}
        shadow-camera-far={90}
        shadow-bias={-0.0004}
        shadow-normalBias={0.025}
        shadow-radius={4}
      />
      <directionalLight position={[16, 10, -14]} intensity={0.45} color="#b5c8ff" />
      <fog attach="fog" args={[look.horizon, look.fog[0], look.fog[1]]} />
    </>
  )
}
