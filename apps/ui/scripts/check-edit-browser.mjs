// Run only in ego-browser's documented Node runtime. All inputs are authored
// synthetic files. Downloads and logs go under the ignored target directory.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdir,readFile,writeFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
const root=new URL('../../../',import.meta.url),defaultOutput=new URL('target/phase15-browser/',root);
const local=url=>fileURLToPath(new URL(url,root));
export async function suite(task,kind,{url='http://127.0.0.1:5173/',out=defaultOutput,cli=local('target/release/leafcanvas.exe'),pageLabel='p1'}={}) {
 const page=task.page(pageLabel);await mkdir(out,{recursive:true});
 const name={text:'text.numbers',tables:'tables.numbers',images:'media.numbers',legacy:'legacy-model.numbers',refusals:'geometry.numbers'}[kind];
 await page.goto(url);await page.waitForSelector('.brand');
 await page.setInputFiles('header input[type=file]',[local(`fixtures/synthetic/${name}`)]);
 await page.waitForFunction(name=>document.querySelector('.filename')?.textContent===name&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading'),name);
 // Exercise the supported download fallback without opening a native picker.
 const scene=()=>page.evaluate(()=>document.querySelector('.stage svg')?.outerHTML);
 async function changed(action) {
  const before=await scene();await action();
  await page.waitForFunction(before=>document.querySelector('.stage svg')?.outerHTML!==before||!!document.querySelector('[role=alert]'),before);
  const error=await page.evaluate(()=>document.querySelector('[role=alert]')?.textContent??null);assert.equal(error,null);
  await page.waitForFunction(()=>!document.querySelector('.edit-toolbar > button:last-of-type')?.disabled);
 }
 const click=text=>page.click(`loc=role:button[name="${text}"]`);
 async function coords(selector) {return page.evaluate(selector=>{const r=document.querySelector(selector).getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2};},selector);}
 async function drag(selector,dx,dy) {const p=await coords(selector);await page.mouse.move(p.x,p.y);await page.mouse.down();await page.mouse.move(p.x+dx,p.y+dy);await page.mouse.up();}
 async function transform(id) {
  await changed(()=>drag(`[data-lc-id="${id}"]`,27,16));
  await page.waitForSelector('.resize-handle');
  await changed(()=>drag('.resize-handle',23,15));
 }
 async function text(id,value,ime=false) {
  await page.click(`.stage [data-lc-id="${id}"]`);await click('글 고치기');
  if(await page.evaluate(()=>!!document.querySelector('.collapse-confirm')))await click('첫 구간 서식으로 합치기');
  await page.waitForSelector('textarea[aria-label="글 내용"]');
  if(ime){await page.fill('textarea','');await page.focus('textarea');await page.cdp('Input.imeSetComposition',{text:'한',selectionStart:1,selectionEnd:1});await page.press('textarea','Control+Enter');assert.equal(await page.evaluate(()=>!!document.querySelector('textarea')),true);await page.cdp('Input.insertText',{text:value});}
  else await page.fill('textarea',value);
  await changed(()=>click('반영'));
 }
 async function addText(){const before=await page.evaluate(()=>[...document.querySelectorAll('.stage [data-lc-id]')].map(e=>e.getAttribute('data-lc-id')));await changed(()=>page.click('button:has-text("글상자 넣기")'));const ids=await page.evaluate(()=>[...document.querySelectorAll('.stage [data-lc-id]')].map(e=>e.getAttribute('data-lc-id')));return ids.find(id=>!before.includes(id));}
 async function openCell(selector) {
  await page.click(selector);
  await page.waitForSelector('.inplace-editor');
  assert(await page.evaluate(()=>document.activeElement?.matches('.inplace-editor textarea, .inplace-editor select')));
 }
 async function waitForCanvasFocus() {
  await page.waitForFunction(()=>!document.querySelector('.inplace-editor')&&document.activeElement?.matches('.viewport'));
 }
 async function cell(selector,value) {
  await openCell(selector);
  if(await page.evaluate(()=>!!document.querySelector('.inplace-editor select')))await page.selectOption('.inplace-editor select',String(value));
  else await page.fill('.inplace-editor textarea',String(value));
  await changed(()=>click('반영'));
  await waitForCanvasFocus();
 }
 if(kind==='text') {
  const redoText='다시 실행 확인용 편집';
  await text('101',redoText);
  await changed(()=>click('실행 취소'));
  await page.click('.stage [data-lc-id="101"]');
  await click('글 고치기');
  await page.waitForSelector('.inplace-editor textarea');
  await click('반영');
  await page.waitForFunction(()=>!document.querySelector('.inplace-editor'));
  assert.equal(await page.evaluate(()=>!!document.querySelector('.doc-title .badge.warn')),false);
  await changed(()=>click('다시 실행'));
  assert((await scene()).includes(redoText));
  await changed(()=>click('실행 취소'));
  await transform('101');await text('101','한글 입력 😀\n둘째 줄',true);await text('102','서식 합친 글 😀');
  await page.click('.stage [data-lc-id="103"]');await click('글 고치기');await page.waitForSelector('[role=alert]');assert.match(await page.evaluate(()=>document.querySelector('[role=alert]').textContent),/링크·첨부·필드/);await page.click('button[aria-label="알림 닫기"]');
  const before=await scene();await click('실행 취소');await page.waitForFunction(before=>document.querySelector('.stage svg')?.outerHTML!==before,before);await changed(()=>click('다시 실행'));
  const added=await addText();await text(added,'추가한 답안 😀');await page.click(`.stage [data-lc-id="${added}"]`);await changed(()=>page.press('.viewport','Delete'));
 }
 if(kind==='tables') {
  await openCell('[data-lc-row="0"][data-lc-column="0"]');
  await page.fill('.inplace-editor textarea','취소할 입력');
  await page.press('.inplace-editor textarea','Escape');
  await waitForCanvasFocus();
  assert.equal(await page.evaluate(()=>!!document.querySelector('.doc-title .badge.warn')),false);
  await cell('[data-lc-row="0"][data-lc-column="0"]','표 답안 😀');
  await changed(()=>page.click('[data-lc-control="checkbox"]'));
  await cell('[data-lc-control="rating"]',5);await cell('[data-lc-control="popup"]',2);
  await page.click('[data-lc-row="1"][data-lc-column="3"]');await page.waitForSelector('[role=alert]');assert.match(await page.evaluate(()=>document.querySelector('[role=alert]').textContent),/수식 셀/);await page.click('button[aria-label="알림 닫기"]');
  assert.equal(await page.evaluate(()=>[...document.querySelectorAll("button")].find(b=>b.textContent.includes("글상자 넣기"))?.disabled),true);
 }
 if(kind==='images'||kind==='legacy') {
  const image=fileURLToPath(new URL('pixel.png',out));
  await changed(()=>page.setInputFiles('input[aria-label="추가할 그림"]',[image]));
  if(kind==='images') {
   const bytes=[...await readFile(image)];
   await changed(()=>page.evaluate(bytes=>{const data=new DataTransfer();data.items.add(new File([new Uint8Array(bytes)],'붙임.png',{type:'image/png'}));document.querySelector('.viewport').dispatchEvent(new ClipboardEvent('paste',{clipboardData:data,bubbles:true}));},bytes));
   await changed(()=>page.evaluate(bytes=>{const data=new DataTransfer();data.items.add(new File([new Uint8Array(bytes)],'놓기.png',{type:'image/png'}));document.querySelector('.viewport').dispatchEvent(new DragEvent('drop',{dataTransfer:data,bubbles:true,cancelable:true}));},bytes));
  }else{
   const id=await page.evaluate(()=>[...document.querySelectorAll('.stage [data-lc-id]')].find(e=>e.textContent.includes('English'))?.getAttribute('data-lc-id'));
   assert(id);await transform(id);await text(id,'구형 한글 😀\n둘째 줄');
   await cell('[data-lc-row="0"][data-lc-column="0"]','구형 셀 😀');
   const added=await addText();await text(added,'구형 새 글');await page.click(`.stage [data-lc-id="${added}"]`);await changed(()=>page.press('.viewport','Delete'));
  }
 }
 if(kind==='refusals') {
  await page.click('.stage [data-lc-id="100"]');await page.waitForSelector('.lock-badge');
  assert.match(await page.evaluate(()=>document.querySelector('.selection-actions').textContent),/잠김/);
  await changed(()=>click('잠금 풀기'));assert.equal(await page.evaluate(()=>!!document.querySelector('.lock-badge')),false);
  assert.equal(await page.evaluate(()=>[...document.querySelectorAll('button')].find(b=>b.textContent.includes('글상자 넣기'))?.disabled),true);
  assert.match(await page.evaluate(()=>document.querySelector('.insert-refusal').textContent),/최소 구성 저장은 차단/);
  console.log(await page.snapshot());
  await page.setInputFiles('header input[type=file]',[local('fixtures/synthetic/estimated.pages')]);
 await page.waitForSelector('.discard-dialog');await page.click('loc=role:button[name="변경을 버리고 열기"]');
  await page.waitForFunction(()=>document.querySelector('.filename')?.textContent==='estimated.pages'&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading')&&!!document.querySelector('.edit-toolbar'));
  assert.equal(await page.evaluate(()=>[...document.querySelectorAll('.edit-toolbar button')].filter(b=>/넣기|저장|실행|내보내기/.test(b.textContent)).every(b=>b.disabled)),true);
  assert.match(await page.evaluate(()=>document.querySelector('.edit-toolbar').textContent),/읽기 전용/);
  const external=await page.evaluate(()=>performance.getEntriesByType('resource').map(r=>r.name).filter(url=>!url.startsWith(location.origin+'/')&&!url.startsWith('blob:')&&!url.startsWith('data:')));assert.deepEqual(external,[]);
  await writeFile(new URL('refusals.json',out),JSON.stringify({lockedBadge:true,explicitUnlock:true,failedMinimumDisabled:true,readOnlyDisabled:true,externalResources:external},null,2));
  console.log({kind,lockedBadge:true,explicitUnlock:true,failedMinimumDisabled:true,readOnlyDisabled:true,externalResources:external});console.log(await page.snapshot());return;
 }
 console.log(await page.snapshot());
 const saved=fileURLToPath(new URL(`${kind}.numbers`,out)),ops=fileURLToPath(new URL(`${kind}.ops.json`,out));
 let pending=page.waitForEvent('download');await click('편집 기록 내보내기');await (await pending).saveAs(ops);
 pending=page.waitForEvent('download');await click('편집본 저장');await (await pending).saveAs(saved);
 const log=JSON.parse(await readFile(ops,'utf8'));assert(log.length>0);
 const result=execFileSync(cli,['verify',local(`fixtures/synthetic/${name}`),saved,'--expect',ops,'--json'],{encoding:'utf8'});
 await writeFile(new URL(`${kind}.verify.json`,out),result);
 console.log({kind,ops:log.map(op=>op.op),verify:JSON.parse(result)});
}
