// Exercise original-file protection with a real browser and worker on authored data.
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';

const defaultFixture=fileURLToPath(new URL('../../../fixtures/synthetic/text.numbers',import.meta.url));
const defaultOutput=fileURLToPath(new URL('../../../target/functionality/source-protection-round-trip.numbers',import.meta.url));

export async function checkSourceSave(task,{url='http://127.0.0.1:5173/',fixturePath=defaultFixture,outputPath=defaultOutput}={}) {
 const page=task.page('p1');
 const input='header input[type=file]';
 const textarea='textarea[aria-label="글 내용"]';
 const object='.stage [data-lc-id="101"]';
 const click=name=>page.click(`loc=role:button[name="${name}"]`);
 const opened=name=>page.waitForFunction(name=>document.querySelector('.filename')?.textContent===name&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading'),name);
 const edit=async text=>{
  await page.click(object);
  await page.waitForSelector('.selection-actions');
  await page.press('.viewport','Enter');
  await page.waitForSelector(textarea);
  await page.fill(textarea,text);
  await page.press(textarea,'Control+Enter');
  await page.waitForFunction(text=>document.querySelector('.stage svg')?.textContent.includes(text)&&!!document.querySelector('.doc-title .badge.warn'),text);
 };
 const saveCopy=async name=>{
  const pending=page.waitForEvent('download',{timeout:30_000});
  await click('편집본 저장');
  const copy=await pending;
  assert.equal(copy.suggestedFilename(),name);
  await page.waitForFunction(()=>!!document.querySelector('.toast .download-confirm:not(:disabled)')&&!!document.querySelector('.doc-title .badge.warn'));
  assert.equal(await page.evaluate(()=>!window.dispatchEvent(new Event('beforeunload',{cancelable:true}))),true);
  await click('다운로드 확인');
  await page.waitForFunction(()=>!document.querySelector('.doc-title .badge.warn'));
  return copy;
 };

 await page.goto(url);
 await page.waitForSelector('.brand');
 await page.evaluate(()=>window.addEventListener('change',event=>{window.sourceSeed=event.target.files[0];},{once:true,capture:true}));
 await page.setInputFiles(input,[fixturePath]);
 const fixtureName=fixturePath.split(/[/\\]/).at(-1);
 await opened(fixtureName);
 await page.evaluate(async()=>{
  const root=await (await navigator.storage.getDirectory()).getDirectoryHandle('save-source-'+crypto.randomUUID(),{create:true});
  const source=await root.getFileHandle('source.numbers',{create:true});
  const writable=await source.createWritable();
  await writable.write(window.sourceSeed);
  await writable.close();
  const hash=async file=>JSON.stringify([...new Uint8Array(await crypto.subtle.digest('SHA-256',await file.arrayBuffer()))]);
  window.sourceQa={source,hash,original:await hash(await source.getFile()),pickerCalls:0};
  Object.defineProperty(window,'showOpenFilePicker',{configurable:true,value:async()=>[source]});
  Object.defineProperty(window,'showSaveFilePicker',{configurable:true,value:async()=>{
   window.sourceQa.pickerCalls++;
   // Chromium may clear an existing destination before returning the handle.
   const stream=await source.createWritable();
   await stream.close();
   return source;
  }});
 });
 await edit('파일 입력으로 연 학습지');
 await saveCopy(fixtureName.replace(/\.numbers$/i,' - 편집본.numbers'));

 await click('파일 열기');
 await opened('source.numbers');
 await edit('파일 선택기로 연 학습지');
 await saveCopy('source - 편집본.numbers');

 await page.evaluate(()=>{
  const transfer=new DataTransfer();
  transfer.items.add(new File([window.sourceSeed],'dropped.numbers'));
  document.querySelector('.app').dispatchEvent(new DragEvent('drop',{dataTransfer:transfer,bubbles:true,cancelable:true}));
 });
 await opened('dropped.numbers');
 const changed='끌어 놓아 연 학습지의 편집 내용';
 await edit(changed);
 const copy=await saveCopy('dropped - 편집본.numbers');
 await copy.saveAs(outputPath);
 assert.deepEqual(await page.evaluate(async()=>{
  const {source,hash,original,pickerCalls}=window.sourceQa;
  return {pickerCalls,originalPreserved:await hash(await source.getFile())===original};
 }),{pickerCalls:0,originalPreserved:true});

 await page.setInputFiles(input,[outputPath]);
 await opened(outputPath.split(/[/\\]/).at(-1));
 await page.waitForFunction(text=>document.querySelector('.stage svg')?.textContent.includes(text),changed);
 console.log('파일 입력·파일 선택·끌어놓기 사본 다운로드, 원본 보존과 저장본 재열기 통과');
}
