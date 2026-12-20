# Surface textures: sources and licences

Diffuse maps from Poly Haven (CC0 1.0, no attribution required), downscaled to 512 px JPEG.
`src/scene/textures.ts` draws them over the procedural canvas textures used by the Realistic look.

| File | Original | Author |
|---|---|---|
| asphalt.jpg | [Clean Asphalt](https://polyhaven.com/a/clean_asphalt) | Dimitrios Savva |
| pavers.jpg | [Concrete Pavement](https://polyhaven.com/a/concrete_pavement) | Charlotte Baglioni |
| grass.jpg | [Leafy Grass](https://polyhaven.com/a/leafy_grass) | Charlotte Baglioni |

## Glass and windows

From ambientCG (CC0 1.0). `src/scene/facades.ts` draws the facades over the procedural atlas and derives a glass mask from them, and the interior-mapping shader uses the room panorama behind that glass.

| File | Original | Notes |
|---|---|---|
| facade-glass.jpg | [Facade001](https://ambientcg.com/view?id=Facade001) | blue curtain wall, cropped to 512 px |
| facade-office.jpg | [Facade006](https://ambientcg.com/view?id=Facade006) | office windows, cropped to 512 px |
| room.jpg | [IndoorEnvironmentHDRI001](https://ambientcg.com/view?id=IndoorEnvironmentHDRI001) | tone-mapped to a 1024x512 JPEG |

## Flag

flag-sa.svg: [Flag of Saudi Arabia](https://commons.wikimedia.org/wiki/File:Flag_of_Saudi_Arabia.svg), Wikimedia Commons, public domain. Used only by the dev-only `?finale=1` scene.

## LiDAR building facades (`facade/`)

All CC0 1.0. Used by `src/mpt/facade.ts` on the buildings reconstructed by `mpt lidar`.

| File | Original | Notes |
|---|---|---|
| facade_albedo.jpg, facade_normal.jpg, facade_orm.jpg | [Modular Urban Apartments Facade](https://polyhaven.com/a/modular_urban_apartments_facade), Poly Haven, by James Ray Cock | 16 modules (3 m x 3 m) baked into 4x4 atlases by `src/dev/bakeFacade.ts` |
| siding_normal.jpg, siding_rough.jpg | [WoodSiding008](https://ambientcg.com/view?id=WoodSiding008), ambientCG | weatherboard on houses, 512 px |
| roof_normal.jpg, roof_rough.jpg | [CorrugatedSteel005](https://ambientcg.com/view?id=CorrugatedSteel005), ambientCG | long-run iron roofs, 512 px |
| ../room.jpg | [IndoorEnvironmentHDRI001](https://ambientcg.com/view?id=IndoorEnvironmentHDRI001), ambientCG | rooms behind the windows (interior mapping) |
