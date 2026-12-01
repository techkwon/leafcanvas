// Build artifacts only. Dynamic PDF chunks are excluded from the initial JS budget.
import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { measureWebSize } from '../apps/ui/scripts/measure-web-size.mjs';

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex').toUpperCase();

async function webInventory(root, prefix = '') {
  const entries = await readdir(join(root, prefix), { withFileTypes: true });
  const groups = await Promise.all(entries.map(async entry => {
    const relative = `${prefix}${entry.name}`;
    if (entry.isDirectory()) return webInventory(root, `${relative}/`);
    if (!entry.isFile()) throw new Error('배포 웹에서 일반 파일이 아닌 항목을 찾았습니다.');
    return [[relative, sha256(await readFile(join(root, relative)))]];
  }));
  return groups.flat();
}

export async function measurePerfArtifacts(root) {
  const desktop = join(root, 'apps/desktop/src-tauri');
  const config = JSON.parse(await readFile(join(desktop, 'tauri.conf.json'), 'utf8'));
  const installerName = `${config.productName}_${config.version}_x64-setup.exe`;
  const dist = join(root, 'apps/ui/dist');
  const [cli, runner, installer, {core, codecs, initialJs}, web] = await Promise.all([
    readFile(join(root, 'target/release/leafcanvas.exe')),
    readFile(join(root, 'target/release/xtask.exe')),
    readFile(join(desktop, 'target/release/bundle/nsis', installerName)),
    measureWebSize(pathToFileURL(dist + '/')),
    webInventory(dist),
  ]);
  web.sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
  return {
    cli: cli.length, core, codecs, js: initialJs, installer: installer.length,
    installer_name: installerName,
    cli_sha256: sha256(cli), runner_sha256: sha256(runner), installer_sha256: sha256(installer),
    web_dist_sha256: sha256(JSON.stringify(web)),
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    console.log(JSON.stringify(await measurePerfArtifacts(fileURLToPath(new URL('../', import.meta.url)))));
  } catch {
    console.error('성능 측정용 빌드 산출물이 없거나 불완전합니다.');
    process.exitCode = 1;
  }
}
