import { readdir, readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';

const webNotices: Plugin = {
  name: 'leafcanvas-web-notices',
  apply: 'build',
  async generateBundle() {
    const fileName = 'THIRD_PARTY_LICENSES.md';
    const source = await readFile(new URL(`../../${fileName}`, import.meta.url));
    if (!source.length) this.error('웹 배포용 제삼자 고지가 비어 있습니다.');
    this.emitFile({ type: 'asset', fileName, source });
  },
};

// PDF fonts refer to character maps by name; without them their text is not
// drawn. The maps ship beside the page as ordinary files of the app itself,
// and the PDF library reads them from there. Nothing leaves the app.
const pdfMapFolder = new URL('./node_modules/pdfjs-dist/cmaps/', import.meta.url);
const pdfMaps: Plugin = {
  name: 'leafcanvas-pdf-maps',
  async generateBundle() {
    const names = (await readdir(pdfMapFolder)).filter(name => /^[\w-]+\.bcmap$/.test(name));
    if (!names.length) this.error('PDF 문자 대응표를 찾지 못했습니다.');
    for (const name of names) {
      this.emitFile({ type: 'asset', fileName: `cmaps/${name}`, source: await readFile(new URL(name, pdfMapFolder)) });
    }
  },
  configureServer(server) {
    server.middlewares.use('/cmaps/', (request, response, next) => {
      const name = (request.url ?? '').replace(/^\//, '').split('?')[0];
      if (!/^[\w-]+\.bcmap$/.test(name)) { next(); return; }
      readFile(new URL(name, pdfMapFolder)).then(data => {
        response.setHeader('Content-Type', 'application/octet-stream');
        response.end(data);
      }, () => next());
    });
  },
};

// The web page keeps the strict CSP meta tag in index.html. The desktop shell
// gets its CSP from tauri.conf.json (Tauri injects it), and both policies would
// apply together, blocking the native lcmedia:/ipc: addresses. Remove the web
// tag only in the desktop build.
const desktopHtml = (): Plugin => ({
  name: 'leafcanvas-desktop-html',
  transformIndexHtml: {
    order: 'pre',
    handler(html) {
      const stripped = html.replace(/<meta http-equiv="Content-Security-Policy"[^>]*>/, '');
      if (stripped === html) throw new Error('웹 CSP 메타 태그를 찾지 못했습니다.');
      // Start reading the artwork used by the welcome screen alongside its scripts.
      return {
        html: stripped,
        tags: [{
          tag: 'link',
          attrs: { rel: 'preload', as: 'image', href: '/src/assets/cozy-startup-icons.webp' },
          injectTo: 'head-prepend',
        }],
      };
    },
  },
  generateBundle: {
    order: 'post',
    handler(_options, bundle) {
      const webAsset = Object.keys(bundle).find(file =>
        file.endsWith('.wasm') || /(?:^|\/)(?:worker-|lc_(?:wasm|codecs)[_-])/.test(file),
      );
      if (webAsset) this.error(`데스크톱 빌드에 웹 처리 자원이 포함되었습니다. ${webAsset}`);
    },
  },
});

export default defineConfig(({ mode }) => {
  const desktop = mode === 'desktop';
  return {
    // The web page is also served from a sub-path (a project page), so its own
    // files are addressed relative to the page.
    base: desktop ? '/' : './',
    plugins: desktop ? [desktopHtml(), pdfMaps] : [webNotices, pdfMaps],
    // Resolve before Vite discovers workers so the desktop graph never loads WASM.
    resolve: desktop ? {
      alias: [{
        find: './backend/bootstrap.ts',
        replacement: fileURLToPath(new URL('./src/backend/bootstrap-desktop.ts', import.meta.url)),
      }],
    } : undefined,
    worker: { format: 'es' },
    server: { host: '127.0.0.1', strictPort: true, hmr: false },
    build: { target: 'es2022', manifest: true, outDir: desktop ? 'dist-desktop' : 'dist' },
  };
});
