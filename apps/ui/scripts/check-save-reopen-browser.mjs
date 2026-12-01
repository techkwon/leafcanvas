// Run with Ego Lite against Vite. All fixtures and outputs are synthetic.
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';

const root=new URL('../../../',import.meta.url);
const fixture=name=>fileURLToPath(new URL(`fixtures/synthetic/${name}`,root));
const output=fileURLToPath(new URL('target/functionality/round-trip.numbers',root));

export async function checkSaveReopen(task,{url='http://127.0.0.1:5173/',outputPath=output}={}) {
 const page=task.page('p1');
 const click=name=>page.click(`loc=role:button[name="${name}"]`);
 const input='header input[type=file]';
 const stable=name=>page.waitForFunction(name=>document.querySelector('.filename')?.textContent===name&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading'),name);
 const selectText=async()=>{
  await page.click('.stage [data-lc-id="101"]');
  await click('글 고치기');
  await page.waitForSelector('textarea[aria-label="글 내용"]');
 };
 await page.goto(url);
 await page.waitForSelector('.brand');
 await page.setInputFiles(input,[fixture('text.numbers')]);
 await stable('text.numbers');
 await page.cdp('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]});
 await selectText();

 const text='한글 저장 후 다시 열기 😀\n두 번째 줄';
 const textarea='textarea[aria-label="글 내용"]';
 await page.fill(textarea,text);
 await page.press('.viewport','Enter');
 assert.deepEqual(await page.evaluate(()=>({value:document.querySelector('textarea')?.value,focused:document.activeElement?.matches('.inplace-editor textarea')})),{value:text,focused:true});

 await page.evaluate(()=>{
  const area=document.querySelector('.inplace-editor textarea');
  area.focus();area.setSelectionRange(0,0);
  document.documentElement.dataset.fixtureOpenDuringIme='0';
  document.querySelector('header input[type=file]').click=()=>{document.documentElement.dataset.fixtureOpenDuringIme='1';};
  const original=Object.getOwnPropertyDescriptor(window,'showOpenFilePicker');
  Object.defineProperty(window,'showOpenFilePicker',{configurable:true,value:async()=>{
   document.documentElement.dataset.fixtureOpenDuringIme='1';
   return [];
  }});
  window.restoreImeOpenPicker=()=>{
   if(original)Object.defineProperty(window,'showOpenFilePicker',original);
   else Reflect.deleteProperty(window,'showOpenFilePicker');
  };
  area.addEventListener('compositionstart',()=>{document.documentElement.dataset.fixtureIme='active';},{once:true});
  area.addEventListener('compositionend',()=>{document.documentElement.dataset.fixtureIme='ended';},{once:true});
 });
 await page.cdp('Input.imeSetComposition',{text:'한',selectionStart:1,selectionEnd:1});
 await page.waitForFunction(()=>document.documentElement.dataset.fixtureIme==='active');
 const prevented=await page.evaluate(()=>['o','p','s'].map(key=>{
  const event=new KeyboardEvent('keydown',{key,ctrlKey:true,isComposing:true,bubbles:true,cancelable:true});
  document.querySelector('.inplace-editor textarea').dispatchEvent(event);
  return event.defaultPrevented;
 }));
 assert.deepEqual(prevented,[true,true,true]);
 assert.equal(await page.evaluate(()=>{
  const event=new KeyboardEvent('keydown',{key:'o',ctrlKey:true,altKey:true,isComposing:true,bubbles:true,cancelable:true});
  document.querySelector('.inplace-editor textarea').dispatchEvent(event);
  return event.defaultPrevented;
 }),false);
 assert.equal(await page.evaluate(()=>document.documentElement.dataset.fixtureOpenDuringIme),'0');
 await page.evaluate(()=>{
  const editor=document.querySelector('.inplace-editor textarea');
  for(const key of ['Enter','Escape'])editor.dispatchEvent(new KeyboardEvent('keydown',{key,ctrlKey:key==='Enter',bubbles:true,cancelable:true}));
 });
 assert.equal(await page.evaluate(()=>!!document.querySelector('.inplace-editor textarea')&&!document.querySelector('[role=alert]')),true);
 await page.cdp('Input.insertText',{text:'한'});
 await page.waitForFunction(()=>document.documentElement.dataset.fixtureIme==='ended'&&document.querySelector('.inplace-editor textarea')?.value.startsWith('한한글'));
 await page.evaluate(()=>{
  delete document.querySelector('header input[type=file]').click;
  window.restoreImeOpenPicker();
  delete window.restoreImeOpenPicker;
 });
 await click('취소');

 await selectText();
 // Simulate replacement before a compositionend event can reach the textarea.
 await page.evaluate(()=>{
  window.print=()=>{document.documentElement.dataset.fixturePrint='called';};
  document.querySelector('.inplace-editor textarea').dispatchEvent(new CompositionEvent('compositionstart',{bubbles:true}));
 });
 await page.waitForFunction(()=>!!document.querySelector('.doc-title .badge.warn'));
 await page.click('.print-group > button');
 await page.waitForSelector('[role=alert]');
 assert.match(await page.evaluate(()=>document.querySelector('[role=alert]').textContent),/반영하거나 취소한 뒤 인쇄/);
 assert.equal(await page.evaluate(()=>document.documentElement.dataset.fixturePrint??null),null);
 await click('알림 닫기');
 await page.click('.sheets [role=tab] >> nth=1');
 await page.waitForSelector('.discard-dialog');
 await page.waitForFunction(()=>document.querySelector('.appbar').inert&&!!document.activeElement?.closest('.discard-dialog'));
 await page.press('.discard-dialog button >> nth=0','Escape');
 await page.waitForFunction(()=>!document.querySelector('.discard-dialog')&&!!document.querySelector('.inplace-editor textarea'));
 await page.setInputFiles(input,[fixture('tables.numbers')]);
 await page.waitForSelector('.discard-dialog');
 await click('계속 편집');
 await click('취소');
 await selectText();
 await page.fill(textarea,text);
 await page.press(textarea,'Control+p');
 await page.waitForSelector('[role=alert]');
 assert.match(await page.evaluate(()=>document.querySelector('[role=alert]').textContent),/반영하거나 취소한 뒤 인쇄/);
 await click('알림 닫기');
 await page.click('.sheets [role=tab] >> nth=1');
 await page.waitForSelector('.discard-dialog');
 await click('계속 편집');
 assert.equal(await page.evaluate(()=>document.querySelector('textarea')?.value),text);
 await page.setInputFiles(input,[fixture('tables.numbers')]);
 await page.waitForSelector('.discard-dialog');
 assert.equal(await page.evaluate(()=>document.querySelector('#discard-target strong')?.textContent),'tables.numbers');
 const dragDuringConfirmation=await page.evaluate(async()=>{
  const transfer=new DataTransfer();
  transfer.items.add(new File(['synthetic'],'ignored.numbers'));
  const backdrop=document.querySelector('.modal-backdrop');
  const dragOver=new DragEvent('dragover',{dataTransfer:transfer,bubbles:true,cancelable:true});
  backdrop.dispatchEvent(dragOver);
  await new Promise(resolve=>requestAnimationFrame(resolve));
  const highlighted=!!document.querySelector('.viewport.drag');
  const drop=new DragEvent('drop',{dataTransfer:transfer,bubbles:true,cancelable:true});
  backdrop.dispatchEvent(drop);
  return {highlighted,prevented:dragOver.defaultPrevented&&drop.defaultPrevented};
 });
 assert.deepEqual(dragDuringConfirmation,{highlighted:false,prevented:true});
 assert.equal(await page.evaluate(()=>document.querySelector('#discard-target strong')?.textContent),'tables.numbers');
 await page.press('.discard-dialog button >> nth=0','Escape');
 assert.equal(await page.evaluate(()=>document.querySelector('textarea')?.value),text);
 await click('반영');
 await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent.includes('한글 저장 후 다시 열기'));
 await page.waitForFunction(()=>!window.dispatchEvent(new Event('beforeunload',{cancelable:true})));

 // Confirming a switch only discards the current document if the new one opens.
 await page.setInputFiles(input,[fixture('truncated.numbers')]);
 await page.waitForSelector('.discard-dialog');
 await click('변경을 버리고 열기');
 await page.waitForSelector('[role=alert]');
 await stable('text.numbers');
 assert.match(await page.evaluate(()=>document.querySelector('.stage svg').textContent),/한글 저장 후 다시 열기/);
 await click('알림 닫기');

 // Block the first download at the anchor to simulate a canceled download.
 await page.evaluate(()=>{
  const originalClick=HTMLElement.prototype.click;
  HTMLElement.prototype.click=function(){
   if(this instanceof HTMLAnchorElement&&this.download&&this.protocol==='blob:'){
    HTMLElement.prototype.click=originalClick;
    document.documentElement.dataset.fixtureDownloadBlocked='true';
    return;
   }
   originalClick.call(this);
  };
 });
 await page.press('.sheets [role=tab] >> nth=0','Control+s');
 await page.waitForFunction(()=>document.documentElement.dataset.fixtureDownloadBlocked==='true'&&!document.querySelector('.edit-toolbar > button:last-of-type')?.disabled);
 assert.match(await page.evaluate(()=>document.querySelector('.doc-title').textContent),/저장 전/);
 await page.setInputFiles(input,[fixture('tables.numbers')]);
 await page.waitForSelector('.discard-dialog');
 await click('계속 편집');
 await stable('text.numbers');

 const pending=page.waitForEvent('download',{timeout:30_000});
 await click('편집본 저장');
 await (await pending).saveAs(outputPath);
 await page.waitForFunction(()=>!!document.querySelector('.toast .download-confirm:not(:disabled)'));
 assert.match(await page.evaluate(()=>document.querySelector('.doc-title').textContent),/저장 전/);
 assert.equal(await page.evaluate(()=>window.dispatchEvent(new Event('beforeunload',{cancelable:true}))),false);
 await click('다운로드 확인');
 await page.waitForFunction(()=>!document.querySelector('.doc-title .badge.warn'));
 await page.waitForFunction(()=>window.dispatchEvent(new Event('beforeunload',{cancelable:true})));
 await page.setInputFiles(input,[outputPath]);
 await stable(outputPath.split(/[/\\]/).at(-1));
 assert.equal(await page.evaluate(()=>!!document.querySelector('.discard-dialog')),false);
 await selectText();
 assert.equal(await page.evaluate(()=>document.querySelector('textarea')?.value),text);

 await page.fill(textarea,'버릴 임시 입력');
 await page.click('.sheets [role=tab] >> nth=1');
 await page.waitForSelector('.discard-dialog');
 await click('입력을 버리고 이동');
 await page.waitForFunction(()=>document.querySelectorAll('.sheets [role=tab]')[1]?.getAttribute('aria-selected')==='true'&&!document.querySelector('textarea'));

 await page.setInputFiles(input,[fixture('tables.numbers')]);
 await stable('tables.numbers');
 await page.click('.stage [data-lc-row="0"][data-lc-column="0"]');
 await page.waitForSelector(textarea);
 const cellText='캔버스로 초점을 옮긴 셀 입력';
 await page.fill(textarea,cellText);
 await page.press('.viewport','Enter');
 assert.deepEqual(await page.evaluate(()=>({value:document.querySelector('textarea')?.value,focused:document.activeElement?.matches('.inplace-editor textarea')})),{value:cellText,focused:true});
 await page.press(textarea,'Control+Enter');
 await page.waitForFunction(value=>document.querySelector('.stage svg')?.textContent.includes(value),cellText);
 console.log('캔버스 Enter와 IME 보호, 입력·문서 전환, 저장 취소, 다운로드 확인·재열기, 시트 이동 확인 통과');
}
