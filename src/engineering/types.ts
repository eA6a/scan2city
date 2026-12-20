/** JSON shapes of the Rust engineering calls (rust/crates/wasm-bindings/src/engineering.rs). */
export interface TerrainReport {
  vertices: number
  triangles: number
  area_2d: number
  area_3d: number
  z_min: number
  z_max: number
  datum: number
  volume_above_datum: number
  volume_below_datum: number
  cell_size: number
  contours: { z: number; index: boolean; coords: [number, number][] }[]
}

export interface Checkpoint {
  id: string
  x: number
  y: number
  z: number
}

export interface CheckpointReport {
  used: number
  outside: number
  tolerance: number
  rmse_z: number
  mean_dz: number
  std_dz: number
  max_abs_dz: number
  p95_abs_dz: number
  nssda_95: number
  /** parts of the surface without checkpoints, largest first */
  voids: { area: number; x: number; y: number }[]
  passes: boolean
  residuals: { id: string; surface_z: number | null; dz: number | null }[]
}

export interface Sampled {
  tiles: number
  /** Classified LiDAR ground points, or the terrain mesh when the tileset has no point cloud. */
  source: 'ground points' | 'terrain mesh'
  groundPoints: number
  used: number
}

export interface TraverseLeg {
  id: string
  /** Clockwise from the previous station to the next, degrees. */
  angle: number
  distance: number
  zenith?: number
}

export interface TraverseInput {
  easting: number
  northing: number
  height?: number
  azimuth: number
  stations: TraverseLeg[]
  transit: boolean
  method?: 'compass' | 'transit' | 'crandall' | 'least_squares'
}

export interface TraverseReport {
  length: number
  angular_misclosure: number
  linear_misclosure: number
  /** N of 1:N; null when the loop closes exactly. */
  precision: number | null
  passes: boolean
  area: number
  points: { id: string; easting: number; northing: number; height: number | null; correction: number }[]
}

/** A LandXML, CityGML or IFC file (rust/crates/wasm-bindings/src/import.rs). */
export interface ImportReport {
  format: string
  crs: string | null
  /** The first two are drawn where the file says, the others at the area's centre. */
  placement: 'crs' | 'coordinates' | 'other_crs' | 'elsewhere'
  min: [number, number, number]
  max: [number, number, number]
  local_min: [number, number, number]
  local_max: [number, number, number]
  warnings: string[]
  without_height: number
  surface_count: number
  has_lines: boolean
  has_points: boolean
  groups: { kind: string; count: number }[]
  /** `faces`: first and past-the-last triangle of an open surface, which cut and fill can use. */
  items: { kind: string; name: string; value: number; unit: string; faces: [number, number] | null }[]
}

/** In the tileset's local frame (x, y up, z). */
export interface ImportGeometry {
  positions: Float32Array
  indices: Uint32Array
  lines: Float32Array
}

/** An entry of `FORMATS` in rust/crates/engineering-interop/src/export/mod.rs. */
export interface ExportFormat {
  id: string
  label: string
  extension: string
  surfaces: 'none' | 'terrain' | 'any'
  lines: boolean
  points: boolean
  raster: boolean
  /** Buildings with their parts and attributes, not only their surfaces. */
  buildings: boolean
}

/** Design − ground at cell centres, rows from north to south (west, north = local x, −z). */
export interface DifferenceMap {
  west: number
  north: number
  cell: number
  columns: number
  rows: number
  dz: (number | null)[]
  design: (number | null)[]
}

/** Distances from the scan's building points to the models, metres. */
export interface ScanFit {
  points: number
  rmse: number
  median: number
  p95: number
  within_10cm: number
  within_20cm: number
}

export interface BuildingsReport {
  buildings: { name: string; x: number; z: number; base: number; height: number; footprint: number; roofs: number; walls: number; closed: boolean; volume: number; scan: ScanFit | null }[]
  closed: number
  footprint: number
  volume: number
  scan: ScanFit | null
  /** Share of the building points over 1 m from any model. */
  unmodelled: number
}

export interface EarthworkReport {
  cut: number
  fill: number
  net: number
  cut_area: number
  fill_area: number
  max_cut: number
  max_fill: number
  design_area: number
  compared_area: number
  map: DifferenceMap
}

type OnTileset = { tilesetUrl: string; area: import('./ground').Area; maxPoints?: number }

export type EngineeringRequest =
  | (OnTileset & { kind: 'terrain'; datum?: number; contourInterval: number })
  /** `projected`: checkpoints are easting, northing, height in the tileset's CRS. */
  | (OnTileset & { kind: 'checkpoints'; checkpoints: Checkpoint[]; projected: boolean; tolerance: number })
  | { kind: 'formats' }
  | (OnTileset & { kind: 'export'; format: string; contourInterval: number; cell?: number })
  /** An imported file in another format, in its own coordinates. */
  | { kind: 'convert'; file: File; format: string; cell?: number }
  | { kind: 'exportMap'; tilesetUrl: string; map: DifferenceMap; format: string; name: string }
  /** The buildings modelled from the scan; an export repeats the area of the report. */
  | (OnTileset & { kind: 'buildings' })
  | (OnTileset & { kind: 'exportBuildings'; format: string; thickness: number; ground: boolean; edits?: BuildingEditOut[] })
  /** Cut and fill to a design surface in the tileset's frame, as drawn. */
  | { kind: 'earthwork'; tilesetUrl: string; positions: Float32Array; indices: Uint32Array }
  | (OnTileset & { kind: 'import'; file: File })
  | { kind: 'traverse'; traverse: TraverseInput }
  | { kind: 'site'; site: SiteInput }

export type EngineeringResult =
  | { kind: 'terrain'; sampled: Sampled; report: TerrainReport }
  | { kind: 'checkpoints'; sampled: Sampled; report: CheckpointReport }
  | { kind: 'formats'; formats: ExportFormat[] }
  | { kind: 'file'; name: string; extension: string; bytes: Uint8Array<ArrayBuffer>; notes: string[] }
  | { kind: 'earthwork'; sampled: Sampled; report: EarthworkReport }
  | { kind: 'buildings'; report: BuildingsReport }
  | { kind: 'import'; report: ImportReport; geometry: ImportGeometry }
  | { kind: 'traverse'; report: TraverseReport }
  | { kind: 'site'; report: SiteReport }

/** A parcel (easting, northing corners) with setbacks and rational-method inputs, for `site_report_json`. */
export type SiteInput = { ring: [number, number][]; front_edge: number; front: number; rear: number; side: number; runoff_coefficient: number; intensity: number; slope: number }
export type SiteReport = {
  area: number
  perimeter: number
  frontage: number
  depth: number
  shape_index: number
  buildable_area: number
  envelope: [number, number][]
  flow_length: number
  /** Kirpich, minutes. */
  time_of_concentration: number
  /** m³/s */
  peak_flow: number
}

/** A viewer edit of one building for the export (see `src/workspace/buildingEdits.ts`). */
export type BuildingEditOut = { building_id: string; pivot: [number, number, number]; east: number; north: number; turn: number; height: number }
