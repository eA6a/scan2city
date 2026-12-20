interface ImportMetaEnv {
  readonly BASE_URL: string
  readonly DEV: boolean
  readonly PROD: boolean
  readonly MODE: string
  /** build-time: the public demo sets these (see .github/workflows/pages.yml) */
  readonly PUBLIC_DEFAULT_LANG?: string
  readonly PUBLIC_APP_TITLE?: string
}

interface ImportMeta {
  readonly env: ImportMetaEnv
}
