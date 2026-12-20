# Plan: merge the components and build a unified interface (3D + Map)

## Decisions taken
- **One shell, two views:** the 3D view (Three.js) and the Map view (MapLibre, LoD2), with a switch between them that keeps the same location.
- **Weather:** a visual simulation, controlled manually.
- **Previous version:** older public aerial imagery of Port Waikato. I'll look for a source, then ask for permission to download (file name, source, size).

## 1. The shell and shared state (`src/workspace/`)
- **A new store, `useWorkspace` (zustand).** It holds:
  - `view: '3d' | 'map'`
  - the shared camera (lon, lat, zoom/height, bearing, pitch)
  - `site`
  - `layers[]` (id, kind, version, visible, opacity, order)
  - `selection` (site, building id, source layer)
  - `tool: 'inspect' | 'annotate' | 'measure'`
  - `time` (date and time)
  - `weather`
- **One URL:** `/?site=port-waikato&view=3d&layers=…&v=2019`.
  - Every dataset is found from `public/gis/<site>/` and `public/tiles/<site>/`, through a small manifest `site.json` (versions, layers, imagery).
  - The old flags (`tileset`, `gis`, `lod2`) keep working.
- **Layout (RTL in Arabic):**
  - top bar: site, view switch, time and weather, language;
  - left sidebar: layers;
  - right sidebar: inspector / annotation;
  - floating tool bar.
- **MapView** becomes a view inside the shell instead of a separate overlay.

## 2. Layer manager
Layer kinds:
- 3D tiles (buildings, terrain, points)
- aerial imagery (one per version)
- GIS (buildings, roads, trees, water, bridges)
- LoD2 (MLT)
- LINZ check
- labels
- OSM basemap

Each layer has:
- visibility, opacity, order and a legend;
- a version selector when it has several versions;
- a style for LoD2 (roof shape, height, fit error).

Every layer works in both views wherever that makes sense. Imagery is draped on the terrain in 3D and is a raster layer on the map.

## 3. Versions and time comparison
- **A versions timeline** at the bottom of the screen: 2019 / 2024 / current.
- **Compare modes:**
  - swipe, in both views;
  - fade (opacity);
  - side by side, on the map.
- **Old imagery:** draped on the terrain (DEM) in 3D, and as a raster source on the map. The site manifest says which layer belongs to which version.

## 4. Time of day and weather
- **Time slider:** a slider for the hour plus a date picker. The sun position is computed with SunCalc for the site.
  - It moves the light, shadows, sky colour and lighting intensity.
  - Night uses city lights and the building lights already there.
  - In the Map view: MapLibre `light` plus `sky`, and the LoD2 shader reads the same sun direction (it is currently fixed at 315°/50°).
- **Weather:** clear / partly cloudy / cloudy / fog / rain / snow, with an intensity.
  - Clouds in the sky shader; fog density; rain and snow as GPU particles around the camera; wet ground (lower roughness).
  - On the map: fog and less saturated colours.
- **Quality:** the effects respect `AdaptiveQuality`; particles are reduced on weak devices.

## 5. Shared features in every layer
- **Selection and the inspector:** one selection.
  - In 3D: raycast the tiles, then `featureAt` gives the building id.
  - In GIS and on the map: the existing click handlers.
  - The selection is highlighted in both views, and the inspector shows every attribute.
- **Annotation panel:** separated from MapLibre (`ValidationPanel` → `AnnotationPanel`, independent of the view). It works on a building picked in 3D, in GIS or on the map.
  - The ridge line and the footprint are drawn in 3D too.
  - Labels are saved per version.
  - First I'll check that the building ids in the 3D tiles match those in GIS/MLT; if they don't, I'll add an id mapping in the tiler.
- **Measure:** distance, area and height, in both views.
- **Search for a building by id**, and fly to it.

## 6. UX polish
- A single design system: tokens, glass panels, lucide icons, Cairo font.
- Panels can be collapsed; keyboard shortcuts.
- Loading and progress states.
- Empty states (e.g. "no versions — upload or download imagery").
- Arabic and English translation for every new string.
- Responsive for a tablet.

## 7. Verification
- `tsc`, vitest (store, URL, sun computation, ID mapping), Rust tests.
- In the browser:
  - switch views while keeping the location;
  - switch versions and swipe compare;
  - time slider (dawn → night);
  - every weather state;
  - picking and annotation in 3D and on the map;
  - Arabic RTL.
- Screenshots after every phase.

## Phases
1. Shell, store and URL; move MapView into it; layer panel.
2. Shared selection, the inspector, the annotation panel in both views, and 3D picking.
3. Time and weather (3D, then the map).
4. Versions: find old imagery → get download permission → drape it → timeline and compare.
5. UX polish, translation, docs (USER_GUIDE), final verification.
