/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_ANDANDO_API_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv & {
    readonly PROD: boolean;
    readonly DEV: boolean;
  };
}
