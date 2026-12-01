// Run in Ego Lite's Node runtime; authored synthetic fixtures only.
import assert from 'node:assert/strict';
import {fileURLToPath} from 'node:url';
import {mkdir,writeFile} from 'node:fs/promises';
const root=new URL('../../../',import.meta.url);
export async function checkUX(task) {
 const page=task.page('p1');
 await page.goto('http://127.0.0.1:5173/');await page.waitForSelector('.brand');
 await page.cdp('Emulation.setEmulatedMedia',{media:'screen',features:[{name:'prefers-reduced-motion',value:'reduce'}]});
 await page.click('button[aria-label="단축키"]');await page.waitForSelector('[role=dialog]');await page.waitForFunction(()=>document.querySelector('.appbar').inert);
 assert.equal(await page.evaluate(()=>document.querySelector('.appbar').inert),true);
 await page.press('button[aria-label="단축키 닫기"]','Tab');
 assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('aria-label')),'단축키 닫기');
 await page.press('button[aria-label="단축키 닫기"]','Escape');await page.waitForFunction(()=>!document.querySelector('[role=dialog]')&&!document.querySelector('.appbar').inert);
 assert.equal(await page.evaluate(()=>document.querySelector('.appbar').inert),false);
 assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('aria-label')),'단축키');
 await page.setInputFiles('header input[type=file]',[fileURLToPath(new URL('fixtures/synthetic/geometry.numbers',root))]);
 await page.waitForFunction(()=>!!document.querySelector('.stage svg')&&!document.querySelector('.loading'));
 await page.click('.stage [data-lc-id="100"]');await page.waitForSelector('.lock-badge');
 // Enter on an action button must activate only that button, never canvas text editing.
 await page.focus('loc=role:button[name="잠금 풀기"]');await page.press('loc=role:button[name="잠금 풀기"]','Enter');
 await page.waitForFunction(()=>!document.querySelector('.lock-badge')&&!document.querySelector('.edit-toolbar > button:last-of-type')?.disabled);
 assert.equal(await page.evaluate(()=>!!document.querySelector('.inplace-editor')||!!document.querySelector('[role=alert]')),false);
 const overlap=await page.evaluate(()=>{const a=document.querySelector('.selection-actions').getBoundingClientRect(),b=document.querySelector('.toasts').getBoundingClientRect();return a.left<b.right&&a.right>b.left&&a.top<b.bottom&&a.bottom>b.top;});
 assert.equal(overlap,false,'edit notice must not cover selection actions');
 await page.cdp('Emulation.setDeviceMetricsOverride',{width:375,height:812,deviceScaleFactor:1,mobile:false});
 const narrow=await page.evaluate(()=>{const b=document.querySelector('.edit-toolbar > button:last-of-type').getBoundingClientRect();return {width:innerWidth,pageWidth:document.documentElement.scrollWidth,saveLeft:b.left,saveRight:b.right};});
 assert(narrow.pageWidth<=narrow.width+1);assert(narrow.saveLeft>=0&&narrow.saveRight<=narrow.width+1,'save stays reachable');
 await page.setInputFiles('header input[type=file]',[fileURLToPath(new URL('fixtures/synthetic/estimated.pages',root))]);
 await page.waitForSelector('.discard-dialog');await page.click('loc=role:button[name="변경을 버리고 열기"]');
 await page.waitForFunction(()=>!!document.querySelector('.estimated')&&!document.querySelector('.loading'));
 assert.equal(await page.evaluate(()=>getComputedStyle(document.querySelector('.estimated')).display!=='none'),true);
 await page.cdp('Emulation.setDeviceMetricsOverride',{width:700,height:800,deviceScaleFactor:1,mobile:false});
 await page.setInputFiles('header input[type=file]',[fileURLToPath(new URL('fixtures/synthetic/text.numbers',root))]);
 await page.waitForFunction(()=>document.querySelector('.filename')?.textContent==='text.numbers'&&!!document.querySelector('.stage svg')&&!document.querySelector('.loading'));
 await page.click('button[aria-label="지원하지 않는 요소"]');await page.click('button[aria-label="화면에 맞추기"]');
 await page.click('.stage [data-lc-id="102"]');await page.click('loc=role:button[name="글 고치기"]');await page.waitForSelector('.collapse-confirm');
 const panelLayout=await page.evaluate(()=>{const p=document.querySelector('.viewport').getBoundingClientRect(),d=document.querySelector('.collapse-confirm').getBoundingClientRect(),f=document.querySelector('.filename').getBoundingClientRect(),s=document.querySelector('.edit-toolbar > button:last-of-type').getBoundingClientRect();return {dialogLeft:d.left,dialogRight:d.right,portLeft:p.left,portRight:p.right,filenameWidth:f.width,saveRight:s.right,width:innerWidth};});
 assert(panelLayout.dialogLeft>=panelLayout.portLeft&&panelLayout.dialogRight<=panelLayout.portRight);assert(panelLayout.filenameWidth>40);assert(panelLayout.saveRight<=panelLayout.width+1);
 const result={panelLayout,modalFocusTrap:true,modalFocusReturn:true,keyboardUnlock:true,toastDoesNotOverlap:true,narrow,readOnlyVisible:true};
 const out=new URL('target/ui-ux-20261126/',root);await mkdir(out,{recursive:true});await writeFile(new URL('ux.json',out),JSON.stringify(result,null,2));
 await page.cdp('Emulation.clearDeviceMetricsOverride');console.log(result);console.log(await page.snapshot());
}
