import type { SiteMeta } from '../lib/osm'

/**
 * Real-world sites baked into /public/sites so the booth works offline.
 * Bake one with:  npm run site:fetch -- --id narjis --lat 24.834 --lon 46.680 --area "Al Narjis, North Riyadh" --find-vacant
 */
export interface SitePreset extends SiteMeta {
  file: string
}

export const SITE_PRESETS: SitePreset[] = [
  {
    id: 'narjis',
    label: 'North Riyadh sample plot',
    area: 'Al Narjis, North Riyadh',
    lat: 24.834,
    lon: 46.68,
    rotation: 0,
    cellMeters: 10,
    file: `${import.meta.env.BASE_URL}sites/narjis.json`,
    // after baking, convert to MPT3D (see docs/MPT3D_FORMAT.md) and list the tilesets, e.g.
    // tilesets: ['/tiles/narjis/tileset.json', '/tiles/narjis-lidar/tileset.json'],
  },
]

/** Which site the app opens on: 'demo' (fictional waterfront) or a preset id. */
export const DEFAULT_SITE: 'demo' | string = 'demo'

/** Metres per grid cell for live (exhibitor) sites. 20 cells x 10 m = a 200 m x 200 m plot. */
export const LIVE_CELL_METERS = 10
export const LIVE_RADIUS = 1000
