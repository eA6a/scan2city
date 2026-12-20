import { useThree } from '@react-three/fiber'
import { useEffect } from 'react'
import { capture } from './capture'

/** Renders a fresh frame and reads it back immediately (no preserveDrawingBuffer needed). */
export function CaptureBridge() {
  const gl = useThree((s) => s.gl)
  const scene = useThree((s) => s.scene)
  const camera = useThree((s) => s.camera)
  useEffect(() => {
    capture.fn = (maxWidth, quality = 0.88) => {
      gl.render(scene, camera)
      const src = gl.domElement
      const scale = Math.min(1, maxWidth / src.width)
      const out = document.createElement('canvas')
      out.width = Math.round(src.width * scale)
      out.height = Math.round(src.height * scale)
      out.getContext('2d')!.drawImage(src, 0, 0, out.width, out.height)
      return out.toDataURL('image/jpeg', quality)
    }
    return () => {
      capture.fn = null
    }
  }, [gl, scene, camera])
  return null
}
