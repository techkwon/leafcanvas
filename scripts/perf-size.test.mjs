import assert from 'node:assert/strict';
import { mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { measurePerfArtifacts } from './perf-size.mjs';

test('ties performance to the configured installer and the contents of the whole web build', async t => {
  const parent = await realpath(tmpdir());
  const root = await mkdtemp(join(parent, 'leafcanvas-perf-artifacts-'));
  t.after(async () => {
    assert.equal(await realpath(root), root);
    assert.equal(dirname(root), parent);
    await rm(root, { recursive: true, force: true });
  });
  const put = async (relative, contents) => {
    const file = join(root, relative);
    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, contents);
  };
  const desktop = 'apps/desktop/src-tauri';
  const bundle = `${desktop}/target/release/bundle/nsis`;
  const web = 'apps/ui/dist';
  await put(`${desktop}/tauri.conf.json`, JSON.stringify({ productName: 'leafcanvas', version: '1.2.3' }));
  await put(`${bundle}/leafcanvas_1.2.3_x64-setup.exe`, 'candidate');
  await put(`${bundle}/leafcanvas_1.2.2_x64-setup.exe`, 'previous candidate');
  await put('target/release/leafcanvas.exe', 'cli');
  await put('target/release/xtask.exe', 'runner');
  await put(`${web}/.vite/manifest.json`, JSON.stringify({ 'index.html': { file: 'assets/index.js' } }));
  await put(`${web}/assets/index.js`, 'console.log(1)');
  await put(`${web}/assets/lc_wasm_bg-core.wasm`, 'core');
  await put(`${web}/assets/lc_codecs_bg-codecs.wasm`, 'codecs');
  await put(`${web}/assets/pdf-dynamic.js`, 'dynamic-a');

  const before = await measurePerfArtifacts(root);
  assert.equal(before.installer_name, 'leafcanvas_1.2.3_x64-setup.exe');
  assert.equal(before.installer, 9);
  assert.deepEqual(await measurePerfArtifacts(root), before);
  await put(`${web}/assets/pdf-dynamic.js`, 'dynamic-b');
  await put(`${bundle}/leafcanvas_1.2.3_x64-setup.exe`, 'different');
  const after = await measurePerfArtifacts(root);
  assert.equal(after.js, before.js);
  assert.equal(after.installer, before.installer);
  assert.notEqual(after.installer_sha256, before.installer_sha256);
  assert.notEqual(after.web_dist_sha256, before.web_dist_sha256);
  assert.equal(after.cli_sha256, before.cli_sha256);
  assert.equal(after.runner_sha256, before.runner_sha256);
});
