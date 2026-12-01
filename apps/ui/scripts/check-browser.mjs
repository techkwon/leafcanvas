// Run in ego-browser's Node runtime; only original synthetic fixtures are opened.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {mkdir, writeFile} from 'node:fs/promises';

export async function checkBrowser(task, capture=async(page,path)=>{await page.screenshot({path});return path;}) {
 const root=new URL('../../../',import.meta.url);
 const page=task.page('p1');
 const evidence=new URL('target/phase14-browser/',root);
 await mkdir(evidence,{recursive:true});
 await page.goto('http://127.0.0.1:5173/');await page.waitForSelector('.brand');
 console.log(await page.snapshot());
 const results=[];
 for(const name of ['media.numbers','legacy-model.numbers','estimated.pages','estimated.key']) {
  const path=fileURLToPath(new URL(`fixtures/synthetic/${name}`,root));
  const cli=JSON.parse(execFileSync(fileURLToPath(new URL('target/release/leafcanvas.exe',root)),['info',path,'--json','--redact'],{encoding:'utf8'}));
  const model=cli['문서'];
  const count=['도형수','이미지수','그룹수','표수','동영상·소리수','차트수'].reduce((n,key)=>n+model[key],0);
  await page.setInputFiles('header input[type=file]',[path]);
  await page.waitForFunction(({name,count})=>document.querySelector('.filename')?.textContent===name&&document.querySelector('footer')?.textContent.includes(`객체 ${count}개`)&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading'),{name,count},{timeout:20000});
  const state=await page.evaluate(()=>({tabs:document.querySelectorAll('[role=tab]').length,estimated:!!document.querySelector('.estimated'),alert:document.querySelector('[role=alert]')?.textContent??null}));
  assert.equal(state.tabs,model['시트수']);
  assert.equal(state.estimated,cli['추정 보기']);
  assert.equal(state.alert,null);
  for(let n=0;n<state.tabs;n++) {
   await page.click(`button[role=tab] >> nth=${n}`);
   await page.waitForFunction(n=>document.querySelectorAll('[role=tab]')[n]?.getAttribute('aria-selected')==='true'&&!!document.querySelector('.stage svg'),n,{timeout:10000});
  }
  const before=await page.evaluate(()=>document.querySelector('.stage').style.transform);
  await page.click('button[aria-label="확대"]');
  await page.waitForFunction(old=>document.querySelector('.stage').style.transform!==old,before);
  await page.click('button[aria-label="화면에 맞추기"]');
  await page.focus('.viewport');
  const fitted=await page.evaluate(()=>document.querySelector('.stage').style.transform);
  await page.press('.viewport','ArrowRight');
  await page.waitForFunction(old=>document.querySelector('.stage').style.transform!==old,fitted);
  const screenshot=fileURLToPath(new URL(`${name}.png`,evidence));
  const captured=await capture(page,screenshot);
  results.push({fixture:name,objects:count,sheets:state.tabs,estimated:state.estimated,panZoom:true,screenshot:captured});
  console.log(results.at(-1));
 }
 await page.click('button[aria-label="정보"]');
 await page.waitForSelector('[role=dialog]');
 assert.match(await page.evaluate(()=>document.querySelector('[role=dialog]').textContent),/광고·추적·네트워크 없음/);
 await page.click('button[aria-label="정보 닫기"]');
 await page.setInputFiles('header input[type=file]',[fileURLToPath(new URL('fixtures/synthetic/truncated.numbers',root))]);
 await page.waitForSelector('[role=alert]');
 assert.match(await page.evaluate(()=>document.querySelector('[role=alert]').textContent),/[가-힣]/);
  assert.equal(await page.evaluate(()=>document.querySelector('.filename')?.textContent),'estimated.key');
  assert.equal(await page.evaluate(()=>!!document.querySelector('.stage svg')),true);
 const external=await page.evaluate(()=>performance.getEntriesByType('resource').map(r=>r.name).filter(url=>!url.startsWith(location.origin+'/')&&!url.startsWith('blob:')&&!url.startsWith('data:')));
 assert.deepEqual(external,[]);
 await writeFile(new URL('results.json',evidence),JSON.stringify({results,corruptError:true,externalResources:external},null,2));
 console.log(await page.snapshot());
 console.log('실제 브라우저·워커: 합성4개 CLI 개수·전체 시트·확대·이동·손상 안내·외부 자원 없음 통과');
}
