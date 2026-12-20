import { Bloom, EffectComposer, N8AO, SMAA } from '@react-three/postprocessing'
import { useStore } from '../store/useStore'
import { useLook } from './look'

/** Ambient occlusion + soft bloom on lit windows/headlights + crisp edges (AdaptiveQuality may turn it off). */
export default function PostFx() {
  const look = useLook()
  const enabled = useStore((s) => s.postFx)
  return (
    <>
      {enabled && look.realistic && (
        <EffectComposer multisampling={0} enableNormalPass={false}>
          <N8AO halfRes quality="medium" aoRadius={1.2} distanceFalloff={0.6} intensity={2.2} color="#2a2018" />
          <Bloom intensity={0.35} luminanceThreshold={0.92} mipmapBlur />
          <SMAA />
        </EffectComposer>
      )}
    </>
  )
}
