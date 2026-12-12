/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** "1" swaps the core for the fake one in lib/mock.ts (dev builds only). */
  readonly VITE_OMNIA_MOCK?: string;
}
