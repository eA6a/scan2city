# Data that is not in git

Large raw inputs and source media are kept out of the repository (`.gitignore`). The app runs
without them: the processed Port Waikato demo site (`public/gis/port-waikato`,
`public/tiles/port-waikato`) is committed.

| Local folder | What | How to get it again |
|---|---|---|
| `data-test-LiDAR/` | Waikato 2024 LiDAR point cloud (LAZ/COPC, ~3 GB) and aerial imagery (TIFF) | LINZ Data Service, "Waikato LiDAR Point Cloud (2024)" and the matching aerial imagery layer (CC BY 4.0) |
| `archive/*.mptpack` | packaged offline sites | `npm run mpt -- pack …` (see `docs/USER_GUIDE.md`) |
| `assets-src/` | Blender sources, renders, film | kept by the authors; not needed to build |
| `docs/video/` | demo video (~60 MB) | publish as a GitHub Release asset instead |

## Rebuilding the demo site from LiDAR

```bash
npm run mpt:build                       # once: builds the Rust converter
# then use "Upload LiDAR data" in `npm run dev`, or the CLI (docs/USER_GUIDE.md)
```

If large files must be versioned later, use Git LFS (`git lfs track "*.laz"`) rather than plain git:
GitHub refuses files over 100 MB.
