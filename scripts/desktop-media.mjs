// Desktop media/CSP check for synthetic fixtures only (scripts/Test-DesktopGui.ps1).
// Opens the page over CDP, waits for the first sheet, then checks that native
// lcmedia images decode under the page CSP and that no CSP violation was logged.
// Prints counts only.
const port = Number(process.argv[2]);
const sleep = ms => new Promise(r => setTimeout(r, ms));
let socket;
try {
  const deadline = Date.now() + 30000;
  let target;
  while (Date.now() < deadline && !target) {
    try { target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page' && t.webSocketDebuggerUrl); } catch {}
    if (!target) await sleep(100);
  }
  if (!target) throw new Error('no page');
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((res, rej) => { socket.onopen = res; socket.onerror = rej; });
  let seq = 0; const pending = new Map(); let violations = 0;
  socket.onmessage = e => {
    const v = JSON.parse(e.data);
    if (v.method === 'Log.entryAdded' && /Content Security Policy/.test(v.params?.entry?.text ?? '')) violations++;
    const p = pending.get(v.id); if (p) { pending.delete(v.id); v.error ? p.reject(new Error(v.error.message)) : p.resolve(v.result); }
  };
  const call = (method, params = {}) => new Promise((resolve, reject) => { const id = ++seq; pending.set(id, {resolve, reject}); socket.send(JSON.stringify({id, method, params})); });
  const evaluate = async expression => { const r = await call('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true}); if (r.exceptionDetails) throw new Error('page exception'); return r.result.value; };
  await call('Log.enable');
  while (Date.now() < deadline && !(await evaluate(`!!document.querySelector('.stage svg')&&!document.querySelector('.loading')`))) await sleep(100);
  await sleep(1500);
  const result = await evaluate(`(async()=>{const urls=[...new Set([...document.querySelectorAll('.stage image')].map(e=>e.getAttribute('href')||'').filter(h=>h.startsWith('http://lcmedia.localhost/')))];let loaded=0;for(const u of urls){try{const i=new Image();i.src=u;await i.decode();if(i.naturalWidth>0)loaded++;}catch{}}return {native:urls.length,loaded};})()`);
  result.cspViolations = violations;
  console.log(JSON.stringify(result));
  if (result.native === 0 || result.loaded === 0 || violations > 0) process.exitCode = 1;
} catch (e) { console.error('desktop media check failed: ' + (e?.message ?? '')); process.exitCode = 1; }
finally { socket?.close(); }
