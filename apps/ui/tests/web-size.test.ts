import assert from 'node:assert/strict';
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, sep } from 'node:path';
import test, { type TestContext } from 'node:test';
import { pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';
import { measureWebSize } from '../scripts/measure-web-size.mjs';

const core = Buffer.from('emitted core bytes\n'.repeat(100));
const codecs = Buffer.from('emitted codec bytes\n'.repeat(200));
const stale = Buffer.from('stale');
const entry = 'import "./shared.js";';
const shared = 'export const shared = 42;';

async function fixture(t: TestContext) {
  const tempRoot = await realpath(tmpdir());
  const folder = await mkdtemp(join(tempRoot, 'lc-web-size-'));
  t.after(async () => {
    const owned = await realpath(folder);
    assert.equal(dirname(owned), tempRoot);
    assert.equal(basename(owned), basename(folder));
    await rm(owned, { recursive: true });
  });
  const root = pathToFileURL(folder + sep);
  const dist = new URL('dist/', root);
  for (const directory of ['dist/.vite/', 'dist/assets/', 'generated/core/', 'generated/codecs/']) {
    await mkdir(new URL(directory, root), { recursive: true });
  }
  await writeFile(new URL('generated/core/lc_wasm_bg.wasm', root), stale);
  await writeFile(new URL('generated/codecs/lc_codecs_bg.wasm', root), stale);
  await writeFile(new URL('assets/lc_wasm_bg-current.wasm', dist), core);
  await writeFile(new URL('assets/lc_codecs_bg-current.wasm', dist), codecs);
  await writeFile(new URL('assets/index.js', dist), entry);
  await writeFile(new URL('assets/shared.js', dist), shared);
  await writeFile(new URL('assets/pdf.js', dist), 'export const pdf = 7;');
  await writeFile(new URL('.vite/manifest.json', dist), JSON.stringify({
    'index.html': { file: 'assets/index.js', imports: ['shared', 'shared'], dynamicImports: ['pdf'] },
    shared: { file: 'assets/shared.js' },
    pdf: { file: 'assets/pdf.js' },
  }));
  return dist;
}

test('배포된 WASM과 정적 JS만 크기에 반영한다', async t => {
  const dist = await fixture(t);
  assert.notEqual(gzipSync(core).length, gzipSync(stale).length);
  assert.notEqual(gzipSync(codecs).length, gzipSync(stale).length);
  assert.deepEqual(await measureWebSize(dist), {
    core: gzipSync(core).length,
    codecs: gzipSync(codecs).length,
    initialJs: gzipSync(entry).length + gzipSync(shared).length,
  });
});

test('배포된 코어 또는 코덱 WASM이 없거나 중복되면 거부한다', async t => {
  const dist = await fixture(t);
  for (const [family, bytes] of [['lc_wasm_bg', core], ['lc_codecs_bg', codecs]] as const) {
    const current = new URL(`assets/${family}-current.wasm`, dist);
    await rm(current);
    await assert.rejects(measureWebSize(dist), new RegExp(family));
    await writeFile(current, bytes);
    const duplicate = new URL(`assets/${family}-duplicate.wasm`, dist);
    await writeFile(duplicate, stale);
    await assert.rejects(measureWebSize(dist), new RegExp(family));
    await rm(duplicate);
  }
});
