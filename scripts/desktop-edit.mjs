// Local GUI acceptance harness for synthetic fixtures only (scripts/Test-DesktopGui.ps1).
// Drives WebView2 through opening, moving and editing text, and requesting a save.
// The PowerShell caller answers the native dialogs.
import {writeFile} from 'node:fs/promises';
const [port, opsPath, expectedName] = [Number(process.argv[2]), process.argv[3], process.argv[4]];
const useOpenDialog = process.argv[5] === '--open-dialog';
const sleep = ms => new Promise(r => setTimeout(r, ms));
let socket;
try {
  const deadline = Date.now() + 30000;
  let target;
  while (Date.now() < deadline) {
    try { target = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t => t.type === 'page' && t.webSocketDebuggerUrl); if (target) break; } catch {}
    await sleep(100);
  }
  if (!target) throw new Error('no page');
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((res, rej) => { socket.onopen = res; socket.onerror = rej; });
  let seq = 0; const pending = new Map();
  socket.onmessage = e => { const v = JSON.parse(e.data); const p = pending.get(v.id); if (p) { pending.delete(v.id); v.error ? p.reject(new Error(v.error.message)) : p.resolve(v.result); } };
  const call = (method, params) => new Promise((resolve, reject) => { const id = ++seq; pending.set(id, {resolve, reject}); socket.send(JSON.stringify({id, method, params})); setTimeout(() => { if (pending.delete(id)) reject(new Error('timeout ' + method)); }, 15000).unref(); });
  const evaluate = async expression => { const r = await call('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true}); if (r.exceptionDetails) throw new Error('page exception'); return r.result.value; };
  const waitFor = async (expression, ms = 20000) => { const end = Date.now() + ms; while (Date.now() < end) { if (await evaluate(expression)) return; await sleep(100); } throw new Error('wait failed: ' + expression.slice(0, 60)); };
  const center = sel => evaluate(`(()=>{const r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};})()`);
  const mouse = (type, x, y, buttons = 1) => call('Input.dispatchMouseEvent', {type, x, y, button: 'left', buttons, clickCount: 1});
  const click = async sel => { const p = await center(sel); await mouse('mousePressed', p.x, p.y); await mouse('mouseReleased', p.x, p.y, 0); };
  const drag = async (sel, dx, dy) => { const p = await center(sel); await mouse('mousePressed', p.x, p.y); for (let i = 1; i <= 5; i++) await mouse('mouseMoved', p.x + dx * i / 5, p.y + dy * i / 5); await mouse('mouseReleased', p.x + dx, p.y + dy, 0); };
  const button = text => `[...document.querySelectorAll('button')].find(b=>b.textContent.trim()===${JSON.stringify(text)})`;
  const clickButton = async text => { await waitFor(`!!${button(text)}&&!${button(text)}.disabled`); await evaluate(`${button(text)}.click()`); };
  const scene = () => evaluate(`document.querySelector('.stage svg')?.outerHTML`);
  const changed = async action => { const before = await scene(); await action(); const end = Date.now() + 20000; while (Date.now() < end) { const alert = await evaluate(`document.querySelector('[role=alert]')?.textContent??null`); if (alert) throw new Error('alert shown'); if (await scene() !== before) return; await sleep(100); } throw new Error('scene unchanged'); };

  const opened = `document.querySelector('.filename')?.textContent===${JSON.stringify(expectedName)}&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading')`;
  if (useOpenDialog) {
    await waitFor(`!!document.querySelector('.brand')&&!document.querySelector('.filename')`);
    const open = button('파일 열기');
    await waitFor(`!!${open}&&!${open}.disabled`);
    await evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
    const shortcutHandled = await evaluate(`(() => {
      ${open}.click();
      const shortcut = new KeyboardEvent('keydown', {key:'o', ctrlKey:true, cancelable:true});
      window.dispatchEvent(shortcut);
      return shortcut.defaultPrevented;
    })()`);
    if (!shortcutHandled) throw new Error('open shortcut was not handled');
  }
  await waitFor(opened, 30000);
  const result = useOpenDialog ? {nativeOpenDialog: true} : {launchArgumentShown: true};
  // 2. Move object 101, then replace its text.
  await changed(() => drag('.stage [data-lc-id="101"]', 27, 16));
  await click('.stage [data-lc-id="101"]');
  await clickButton('글 고치기');
  if (await evaluate(`!!document.querySelector('.collapse-confirm')`)) await clickButton('첫 구간 서식으로 합치기');
  await waitFor(`!!document.querySelector('textarea[aria-label="글 내용"]')`);
  await evaluate(`(()=>{const t=document.querySelector('textarea[aria-label="글 내용"]');const set=Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set;set.call(t,'데스크톱 시험 😀\\n둘째 줄');t.dispatchEvent(new Event('input',{bubbles:true}));})()`);
  await changed(() => clickButton('반영'));
  result.edits = ['Move', 'SetText'];
  if (useOpenDialog) {
    const editedText = JSON.stringify('데스크톱 시험 😀');
    const editVisible = `document.querySelector('.stage [data-lc-id="101"]')?.textContent.includes(${editedText})`;
    await waitFor(`${editVisible}&&!document.querySelector('[role=alert]')`);
    await clickButton('파일 열기');
    await waitFor(`!!document.querySelector('.discard-dialog')`);
    await clickButton('변경을 버리고 열기');
    await waitFor(`!!document.querySelector('[role=alert]')&&document.querySelector('.viewport').getAttribute('aria-busy')==='false'`);
    const save = button('편집본 저장');
    await waitFor(`${opened}&&${editVisible}&&!!${save}&&!${save}.disabled`);
    result.brokenReplacementPreservedEdit = true;
  }
  // 3. Capture the exported edit log (the page downloads it as a Blob).
  // The app CSP blocks fetching blob: URLs, so keep the Blob when it is created.
  await evaluate(`(()=>{window.__lcOps=null;const create=URL.createObjectURL;URL.createObjectURL=function(b){if(b&&b.type==='application/json')b.text().then(t=>{window.__lcOps=t;});return create.call(URL,b);};const orig=HTMLAnchorElement.prototype.click;HTMLAnchorElement.prototype.click=function(){if(/ops\\.json$/.test(this.download||''))return;return orig.call(this);};})()`);
  await clickButton('편집 기록 내보내기');
  await waitFor(`typeof window.__lcOps==='string'`);
  await writeFile(opsPath, await evaluate(`window.__lcOps`), 'utf8');
  // 4. Ask for the native save dialog; the caller fills it in.
  await evaluate(`window.__lcSaveDone=false;`);
  await clickButton('편집본 저장');
  result.saveRequested = true;
  console.log(JSON.stringify(result));
} catch (e) { console.error('desktop edit failed: ' + (e?.message ?? '')); process.exitCode = 1; }
finally { socket?.close(); }
