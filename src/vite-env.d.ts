/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_E2E_SOURCE_DIR: string | undefined;
  readonly VITE_E2E_DESTINATION_DIR: string | undefined;
}
