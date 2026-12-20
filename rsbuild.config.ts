import { defineConfig } from '@rsbuild/core'
import { pluginReact } from '@rsbuild/plugin-react'
import tailwindcss from '@tailwindcss/postcss'
// @ts-expect-error plain ESM script without types
import { createLidarService } from './scripts/lidar-service.mjs'
// @ts-expect-error plain ESM script without types
import { createLabelsService } from './scripts/labels-service.mjs'

export default defineConfig({
  plugins: [pluginReact()],
  source: {
    entry: {
      index: './src/main.tsx',
    },
  },
  html: {
    template: './index.html',
  },
  server: {
    // GitHub Pages serves the app under /<repo>/: BASE_PATH=/scan2city/ npm run build
    base: process.env.BASE_PATH || '/',
    host: true,
    port: 5173,
    // LiDAR upload + processing API (/api/lidar/*), dev and preview; see scripts/lidar-service.mjs
    setup: (ctx) => {
      ctx.server.middlewares.use(createLidarService())
      // manual LoD2 labels from the map view (/api/gis/labels)
      ctx.server.middlewares.use(createLabelsService())
    },
  },
  output: {
    distPath: {
      root: './dist',
    },
  },
  tools: {
    postcss: {
      postcssOptions: {
        plugins: [tailwindcss()],
      },
    },
  },
})
