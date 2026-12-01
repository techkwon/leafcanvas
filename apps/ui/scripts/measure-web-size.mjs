import { readFile, readdir } from 'node:fs/promises';
import { gzipSync } from 'node:zlib';

function emittedWasm(assets, name) {
  const pattern = new RegExp(`^${name}-[^/]+\\.wasm$`);
  const matches = assets.filter(asset => pattern.test(asset.name));
  if (matches.length !== 1 || !matches[0].isFile()) {
    throw new Error(`dist/assets에서 ${name} 배포 파일 한 개를 확인할 수 없습니다.`);
  }
  return `assets/${matches[0].name}`;
}

export async function measureWebSize(dist) {
  const read = file => readFile(new URL(file, dist));
  const [manifestBytes, assets] = await Promise.all([
    read('.vite/manifest.json'),
    readdir(new URL('assets/', dist), { withFileTypes: true }),
  ]);
  const manifest = JSON.parse(manifestBytes.toString('utf8'));
  const seen = new Set();
  async function initial(key) {
    if (seen.has(key)) return 0;
    seen.add(key);
    const entry = manifest[key];
    if (!entry) throw new Error(`빌드 항목 누락: ${key}`);
    let size = entry.file.endsWith('.js') ? gzipSync(await read(entry.file)).length : 0;
    for (const dependency of entry.imports ?? []) size += await initial(dependency);
    return size;
  }

  const coreFile = emittedWasm(assets, 'lc_wasm_bg');
  const codecsFile = emittedWasm(assets, 'lc_codecs_bg');
  const [core, codecs, initialJs] = await Promise.all([
    read(coreFile).then(bytes => gzipSync(bytes).length),
    read(codecsFile).then(bytes => gzipSync(bytes).length),
    initial('index.html'),
  ]);
  return { core, codecs, initialJs };
}
