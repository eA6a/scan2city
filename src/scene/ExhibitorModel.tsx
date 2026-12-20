import { useGLTF } from '@react-three/drei'
import { Component, useEffect, useMemo, type ReactNode } from 'react'
import * as THREE from 'three'
import { DRACO_PATH } from '../exhibitor/models'
import { isMptUrl, useMptModel } from '../mpt/loader'
import type { ModelRef } from '../exhibitor/pack'
import { touchShadows } from './ShadowManager'
import { prepareExhibitorModel, type PreparedExhibitorModel } from './modelTransform'

/** If a model file is broken, show the built-in building instead of taking the whole scene down. */
export class ModelBoundary extends Component<{ fallback: ReactNode; children: ReactNode }, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  componentDidCatch(e: unknown) {
    console.warn('Exhibitor model failed to load; showing the built-in building.', e)
  }
  render() {
    return this.state.failed ? this.props.fallback : this.props.children
  }
}

/**
 * An architect's model standing in for a building: centred on the plot, resting on the ground,
 * scaled to fit the plot (or at real size), rotated as placed in the studio.
 */
type ModelProps = { url: string; model: ModelRef; footprint: [number, number]; section?: readonly [number, number] }

export function ExhibitorModel(props: ModelProps) {
  // MPT3D (`.mpt` tile or model tileset.json) decodes in Rust/WASM on a worker; anything else is glTF
  return isMptUrl(props.url) ? <MptExhibitorModel {...props} /> : <GltfExhibitorModel {...props} />
}

function GltfExhibitorModel({ url, model, footprint, section }: ModelProps) {
  const gltf = useGLTF(url, DRACO_PATH, true)
  const prepared = useMemo(() => prepareExhibitorModel(gltf.scene, model, footprint, false), [gltf.scene, model, footprint])
  return <PreparedExhibitorModelView prepared={prepared} model={model} section={section} />
}

function MptExhibitorModel({ url, model, footprint, section }: ModelProps) {
  const scene = useMptModel(url)
  const prepared = useMemo(() => prepareExhibitorModel(scene, model, footprint, false), [scene, model, footprint])
  return <PreparedExhibitorModelView prepared={prepared} model={model} section={section} />
}

export function PreparedExhibitorModelView({
  prepared,
  model,
  section,
}: {
  prepared: PreparedExhibitorModel
  model: ModelRef
  section?: readonly [number, number]
}) {
  useEffect(() => {
    const planes = section
      ? [
          new THREE.Plane(new THREE.Vector3(0, 1, 0), -(model.y + section[0])),
          new THREE.Plane(new THREE.Vector3(0, -1, 0), model.y + section[1]),
        ]
      : []
    prepared.object.traverse((node) => {
      const mesh = node as THREE.Mesh
      if (!mesh.isMesh) return
      const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material]
      for (const material of materials) {
        material.clippingPlanes = planes
        material.clipShadows = !!section
        material.needsUpdate = true
      }
    })
    return () => {
      prepared.object.traverse((node) => {
        const mesh = node as THREE.Mesh
        if (!mesh.isMesh) return
        const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material]
        for (const material of materials) {
          material.clippingPlanes = []
          material.clipShadows = false
        }
      })
    }
  }, [prepared, model.y, section])
  useEffect(touchShadows, [prepared, model, section])
  useEffect(() => () => prepared.fitGeometry?.dispose(), [prepared])

  return (
    <group name={`exhibitor-model:${model.asset}`} rotation-y={model.rot} position-y={model.y}>
      <group scale={prepared.scale}>
        <primitive object={prepared.object} position={[-prepared.centre.x, -prepared.minY, -prepared.centre.z]} />
      </group>
    </group>
  )
}
