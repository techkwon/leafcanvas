// Local CDP driver for Test-DesktopLifecycle.ps1 and its authored fixture.
const port = Number(process.argv[2]);
const reopenSavedFixture = process.argv[3] === '--reopen-saved-fixture';
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
let socket;

try {
  if (!Number.isInteger(port) || port <= 0 || port > 65535) throw new Error('invalid test port');
  const deadline = Date.now() + 30000;
  let address;
  while (!address && Date.now() < deadline) {
    try {
      const response = await fetch(`http://127.0.0.1:${port}/json/list`, {signal: AbortSignal.timeout(1000)});
      const target = (await response.json()).find(item => item.type === 'page' && item.webSocketDebuggerUrl);
      if (target) address = new URL(target.webSocketDebuggerUrl);
    } catch {}
    if (!address) await sleep(100);
  }
  if (!address || address.protocol !== 'ws:' || address.hostname !== '127.0.0.1' || Number(address.port) !== port) {
    throw new Error('local test page unavailable');
  }

  const pending = new Map();
  let sequence = 0;
  socket = new WebSocket(address);
  socket.onmessage = event => {
    const message = JSON.parse(event.data);
    const request = pending.get(message.id);
    if (!request) return;
    pending.delete(message.id);
    clearTimeout(request.timer);
    if (message.error) request.reject(new Error('CDP request failed'));
    else request.resolve(message.result);
  };
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('CDP connection timed out')), 5000);
    socket.onopen = () => { clearTimeout(timer); resolve(); };
    socket.onerror = () => { clearTimeout(timer); reject(new Error('CDP connection failed')); };
  });

  const call = (method, params) => new Promise((resolve, reject) => {
    const id = ++sequence;
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error(`CDP ${method} timed out`));
    }, 5000);
    pending.set(id, {resolve, reject, timer});
    socket.send(JSON.stringify({id, method, params}));
  });
  const evaluate = async expression => {
    const response = await call('Runtime.evaluate', {expression, returnByValue: true});
    if (response.exceptionDetails) throw new Error('test page evaluation failed');
    return response.result.value;
  };
  const waitFor = async (expression, label) => {
    const deadline = Date.now() + 20000;
    while (Date.now() < deadline) {
      if (await evaluate(expression)) return;
      await sleep(100);
    }
    throw new Error(`test condition timed out: ${label}`);
  };
  const button = name => `[...document.querySelectorAll('button')].find(button => button.textContent.trim() === ${JSON.stringify(name)} && !button.disabled)`;
  const activate = async name => {
    const target = button(name);
    await waitFor(`!!${target}`, name);
    await evaluate(`${target}.click()`);
  };

  const name = reopenSavedFixture ? 'gui-edited.numbers' : 'text.numbers';
  const object = `document.querySelector('.stage [data-lc-id="101"]')`;
  await waitFor(`document.querySelector('.filename')?.textContent === ${JSON.stringify(name)} && !document.querySelector('.loading') && !!${object}`, 'fixture ready');
  if (reopenSavedFixture) {
    // Match the text written by desktop-edit.mjs before its native save dialog.
    const firstLine = JSON.stringify('데스크톱 시험 😀');
    const secondLine = JSON.stringify('둘째 줄');
    await waitFor(`${object}?.textContent.includes(${firstLine}) && ${object}?.textContent.includes(${secondLine})`, 'saved edit rendered after reopening');
  }
  const point = await evaluate(`(() => {const rect = document.querySelector('.stage [data-lc-id="101"]').getBoundingClientRect(); return {x: rect.x + rect.width / 2, y: rect.y + rect.height / 2};})()`);
  await call('Input.dispatchMouseEvent', {type:'mousePressed', ...point, button:'left', buttons:1, clickCount:1});
  await call('Input.dispatchMouseEvent', {type:'mouseReleased', ...point, button:'left', buttons:0, clickCount:1});
  await activate('글 고치기');
  const textarea = `document.querySelector('textarea[aria-label="글 내용"]')`;
  await waitFor(`!!${textarea}`, 'text editor ready');
  const edited = 'Windows 닫기 보호 시험';
  await evaluate(`(() => {
    const textarea = ${textarea};
    textarea.value = ${JSON.stringify(edited)};
    textarea.dispatchEvent(new Event('input', {bubbles: true}));
  })()`);
  await activate('반영');
  const editPresent = `document.querySelector('.stage svg')?.textContent.includes(${JSON.stringify(edited)})`;
  await waitFor(`${editPresent} && !${textarea} && !!${button('편집본 저장')}`, 'edit committed');

  console.log('edited'); // The caller now sends the first native close message.
  const dialog = `document.querySelector('.discard-dialog')`;
  await waitFor(`!!${dialog} && !!${button('변경을 버리고 닫기')}`, 'first close confirmation');
  await activate('계속 편집');
  await waitFor(`!${dialog} && ${editPresent}`, 'cancel preserves the edit');

  console.log('cancelled'); // The caller now sends a second native close message.
  await waitFor(`!!${dialog} && !!${button('변경을 버리고 닫기')}`, 'second close confirmation');
  // Reply to CDP before the button destroys its own webview.
  await evaluate(`setTimeout(() => ${button('변경을 버리고 닫기')}?.click(), 50)`);
  console.log('discarded');
} catch (error) {
  console.error(`desktop lifecycle failed: ${error.message}`);
  process.exitCode = 1;
} finally {
  socket?.close();
}
