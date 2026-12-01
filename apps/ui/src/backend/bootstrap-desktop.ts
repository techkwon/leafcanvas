import { TauriBackend } from './tauri.ts';
import type { Backend } from './types.ts';

export function createBackend(): Backend {
  return new TauriBackend();
}
