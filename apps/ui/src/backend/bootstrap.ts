import { TauriBackend, isDesktop } from './tauri.ts';
import type { Backend } from './types.ts';
import { WasmBackend } from './wasm.ts';

export function createBackend(): Backend {
  if (isDesktop()) return new TauriBackend();
  const backend = new WasmBackend();
  backend.prepare();
  return backend;
}
