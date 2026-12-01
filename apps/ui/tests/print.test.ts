import test from 'node:test';
import assert from 'node:assert/strict';
import {JSDOM} from 'jsdom';
import {pageSize,preparePrint,printDocument} from '../src/print.ts';
import type {Backend,PrintPicture} from '../src/backend/types.ts';
import {MediaSession} from '../src/media.ts';
const dom=new JSDOM('<div id="app">편집 화면</div>');
globalThis.document=dom.window.document;globalThis.DOMParser=dom.window.DOMParser;globalThis.window=dom.window as any;
Object.defineProperty(document,'fonts',{value:{ready:Promise.resolve()},configurable:true});
let decoded:string[]=[];
globalThis.Image=class {src='';async decode(){decoded.push(this.src);}} as any;
const file=new File([],'합성.numbers');
function backend():Backend {
 return {info:async()=>({sheets:[{id:'1'},{id:'2'}]}),
  printPage:async(n:number)=>({sheet:{svg:`<svg xmlns="http://www.w3.org/2000/svg"><g data-lc-id="1"><g data-lc-status="ready"><image href="lcmedia:2" width="40" height="20"/></g></g><text>합성 시트 ${n}</text></svg>`,viewBox:n?[0,0,400,700]:[-30,-40,100,50],objectIds:['1']},pictures:[]}),
  objects:async()=>{throw new Error('인쇄 중 편집용 객체를 요청했습니다.');},
  mediaUrl:()=> 'http://lcmedia.localhost/1/0/2'} as any;
}
function withPictures(b:Backend,pictures:(n:number)=>PrintPicture[]) {
 const page=b.printPage;
 b.printPage=async n=>({...await page(n),pictures:pictures(n)});
}
test('원래 크기는 음수 원점과 무관하게 경계를 유지하고 빈 시트도 한 쪽',()=>{
 assert.deepEqual(pageSize([-30,-40,100,50],'original'),[100,50]);
 assert.deepEqual(pageSize([0,0,0,0],'original'),[1,1]);
 const a4=pageSize([0,0,3000,5000],'a4');assert(Math.abs(a4[0]-595.27559)<.001);assert(Math.abs(a4[1]-841.88976)<.001);
 for(const box of [[0,0,-1,2],[0,NaN,1,2],[0,0,Infinity,1]])assert.throws(()=>pageSize(box,'original'));
});
test('모든 시트를 순서대로 별도 쪽으로 준비하고 원래 쪽 크기를 지정',async()=>{
 const prepared=await preparePrint(backend(),file,'original');
 assert.equal(prepared.pages,2);const pages=[...document.querySelectorAll('.lc-print-page')];assert.equal(pages.length,2);
 assert.equal(pages[0].querySelector('svg')!.getAttribute('viewBox'),'-30 -40 100 50');
 const css=document.querySelector('#lc-print style')!.textContent!;assert(css.includes('size:100pt 50pt'));assert(css.includes('size:400pt 700pt'));
 assert(!document.querySelector('#app .lc-print-page'));await assert.rejects(preparePrint(backend(),file,'a4'),/진행 중/);
 prepared.dispose();assert.equal(document.getElementById('lc-print'),null);
});
test('화면 밖 이미지도 디코딩을 기다리고 HEIF는 자리 표시를 유지',async()=>{
 const b=backend();decoded=[];
 const png={entry:2,start:0,end:0,size:0,compressed:false,kind:'PNG',mime:'image/png'};
 withPictures(b,n=>n?[{id:'1',size:[40,20],media:{...png,kind:'HEIF'}},{id:'42',size:null,media:png}]:
  [{id:'1',size:[40,20],media:png}]);
 const prepared=await preparePrint(b,file,'a4');assert.deepEqual(decoded,['http://lcmedia.localhost/1/0/2']);
 assert.equal(document.querySelectorAll('#lc-print image[href]').length,1);
 assert.equal(prepared.unavailablePictures,2);
 assert(document.querySelector('#lc-print')!.textContent!.includes('이미지 자리 표시'));prepared.dispose();
});
test('두 쪽의 같은 작은 그림은 한 번 읽고 한 번 디코딩',async()=>{
 const b=backend(),reads:number[][]=[];decoded=[];
 const media={entry:2,start:0,end:3,size:3,compressed:false,kind:'PNG',mime:'image/png'};
 b.mediaRange=async(entry,start,end)=>{reads.push([entry,start,end]);return Uint8Array.of(1,2,3);};
 withPictures(b,()=>[{id:'1',size:[40,20],media}]);
 const prepared=await preparePrint(b,file,'a4');
 try {
  const urls=[...document.querySelectorAll('#lc-print image')].map(image=>image.getAttribute('href'));
  assert.equal(urls.length,2);
  assert(urls[0]?.startsWith('blob:'));
  assert.equal(urls[0],urls[1]);
  assert.deepEqual(reads,[[2,0,3]]);
  assert.deepEqual(decoded,[urls[0]]);
 } finally {prepared.dispose();}
});
test('작은 그림을 범위로 읽지 못하면 기존 주소에서 디코딩',async()=>{
 const b=backend();decoded=[];
 b.mediaRange=async()=>Uint8Array.of(1);
 const session=new MediaSession(file,b);
 try {
  const url=await session.printPicture({entry:2,start:0,end:3,size:3,compressed:false,kind:'PNG',mime:'image/png'});
  assert.equal(url,'http://lcmedia.localhost/1/0/2');
  assert.deepEqual(decoded,[url]);
 } finally {session.dispose();}
});
test('인쇄 그림 캐시가 8MiB를 채우면 다음 그림은 기존 주소 사용',async()=>{
 const b=backend(),reads:number[]=[];decoded=[];
 const size=1024*1024;
 b.mediaRange=async entry=>{reads.push(entry);return new Uint8Array(size);};
 const session=new MediaSession(file,b);
 const media={entry:0,start:0,end:size,size,compressed:false,kind:'PNG',mime:'image/png'};
 try {
  const first=await session.printPicture(media);
  for(let entry=1;entry<8;entry++)await session.printPicture({...media,entry});
  assert.equal(await session.printPicture({...media,entry:8}),'http://lcmedia.localhost/1/0/2');
  assert.equal(await session.printPicture(media),first);
  assert.deepEqual(reads,[0,1,2,3,4,5,6,7]);
 } finally {session.dispose();}
});
test('시트 실패 시 준비 화면과 URL 수명 정리',async()=>{
 const b=backend();b.printPage=async()=>{throw new Error('합성 실패');};
 await assert.rejects(preparePrint(b,file,'a4'),/합성 실패/);assert.equal(document.getElementById('lc-print'),null);
 assert.equal(document.querySelector('[role="status"]'),null);
});
test('Windows는 저장 위치를 먼저 고른 뒤 준비한 전체 시트를 넘김',async()=>{
 const b=backend();b.pickPdf=async()=>{
  assert.equal(document.getElementById('lc-print'),null);
  return {save:async()=>{assert.equal(document.querySelectorAll('.lc-print-page').length,2);return true;},discard:async()=>{}};
 };
 assert.equal(await printDocument(b,file,'a4'),true);assert.equal(document.getElementById('lc-print'),null);
});
test('Windows 저장 위치에서 취소하면 시트를 준비하지 않음',async()=>{
 const b=backend();b.pickPdf=async()=>null;
 b.info=async()=>{throw new Error('취소 뒤 문서 조회가 시작됐습니다.');};
 assert.equal(await printDocument(b,file,'a4'),false);
 assert.equal(document.getElementById('lc-print'),null);
 assert.equal(document.querySelector('[role="status"]'),null);
 assert(!document.getElementById('app')!.inert);
});
test('Windows 시트 준비 실패 시 선택한 저장 위치를 폐기',async()=>{
 const b=backend();let discarded=false;
 b.pickPdf=async()=>({save:async()=>{assert.fail('실패한 시트를 저장했습니다.');},discard:async()=>{discarded=true;}});
 b.printPage=async()=>{throw new Error('합성 시트 실패');};
 await assert.rejects(printDocument(b,file,'a4'),/합성 시트 실패/);
 assert(discarded);assert.equal(document.getElementById('lc-print'),null);
});
test('준비 중 Esc는 다음 시트와 저장을 건너뛰고 Windows 저장 위치를 폐기',async()=>{
 const b=backend(),page=b.printPage,requested:number[]=[];let discarded=false;
 let finish!:()=>void;
 const active=new Promise<void>(resolve=>{finish=resolve;});
 b.printPage=async n=>{requested.push(n);await active;return page(n);};
 b.pickPdf=async()=>({save:async()=>{assert.fail('취소 뒤 PDF를 저장했습니다.');},discard:async()=>{discarded=true;}});
 const printing=printDocument(b,file,'a4');
 try {
  await new Promise<void>(resolve=>setImmediate(resolve));
  const button=document.querySelector<HTMLButtonElement>('.print-cancel')!;
  assert.equal(document.activeElement,button);
  button.dispatchEvent(new dom.window.KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
  assert.equal(button.disabled,true);
  assert.equal(document.querySelector('[role="status"]')!.textContent,'인쇄 준비를 취소하는 중…');
  assert.deepEqual(requested,[0]);assert.equal(discarded,false);
  finish();
  assert.equal(await printing,false);
  assert.deepEqual(requested,[0]);assert(discarded);
  assert.equal(document.getElementById('lc-print'),null);
  assert(!document.getElementById('app')!.inert);
 } finally {
  finish();await printing.catch(()=>{});
 }
});
test('그림 처리 중 취소는 다음 그림과 브라우저 인쇄 창을 건너뜀',async()=>{
 const b=backend(),prepare=MediaSession.prototype.printPicture;
 let finish!:()=>void,preparations=0;
 const active=new Promise<void>(resolve=>{finish=resolve;});
 const media={entry:2,start:0,end:0,size:0,compressed:false,kind:'PNG',mime:'image/png'};
 withPictures(b,()=>[{id:'1',size:[40,20],media},{id:'1',size:[40,20],media}]);
 MediaSession.prototype.printPicture=async()=>{preparations++;await active;return 'blob:synthetic';};
 const print=window.print;window.print=()=>assert.fail('취소 뒤 인쇄 창을 열었습니다.');
 const printing=printDocument(b,file,'a4');
 try {
  await new Promise<void>(resolve=>setImmediate(resolve));
  assert.equal(preparations,1);
  document.querySelector<HTMLButtonElement>('.print-cancel')!.click();
  finish();
  assert.equal(await printing,false);
  assert.equal(preparations,1);
 } finally {
  finish();await printing.catch(()=>{});window.print=print;MediaSession.prototype.printPicture=prepare;
 }
});

test('Windows PDF 범위를 읽는 중 취소하면 진행 중인 두 응답만 정리함',async()=>{
 const b=backend(),chunk=1024*1024,size=3*chunk+9;
 const ranges:[number,number][]=[];
 const first=Promise.withResolvers<Uint8Array>();
 const second=Promise.withResolvers<Uint8Array>();
 let discarded=false;
 b.mediaRange=async(_entry,start,end)=>{
  ranges.push([start,end]);
  if(start===0)return first.promise;
  if(start===chunk)return second.promise;
  throw new Error('취소 뒤 다른 범위를 요청했습니다.');
 };
 b.pickPdf=async()=>({save:async()=>{assert.fail('취소 뒤 PDF를 저장했습니다.');},discard:async()=>{discarded=true;}});
 withPictures(b,()=>[{id:'1',size:[40,20],media:{entry:2,start:0,end:size,size,compressed:false,kind:'PDF',mime:'application/pdf'}}]);
 const printing=printDocument(b,file,'a4');
 try {
  await new Promise<void>(resolve=>setImmediate(resolve));
  assert.deepEqual(ranges,[[0,chunk],[chunk,2*chunk]]);
  document.querySelector<HTMLButtonElement>('.print-cancel')!.click();
  first.resolve(new Uint8Array(chunk));
  await new Promise<void>(resolve=>setImmediate(resolve));
  assert(document.getElementById('app')!.inert);
  assert.equal(discarded,false);
  second.resolve(new Uint8Array(chunk));
  assert.equal(await printing,false);
  assert.deepEqual(ranges,[[0,chunk],[chunk,2*chunk]]);
  assert.equal(discarded,true);
  assert.equal(document.getElementById('lc-print'),null);
  assert(!document.getElementById('app')!.inert);
 } finally {
  first.resolve(new Uint8Array(chunk));
  second.resolve(new Uint8Array(chunk));
  await printing.catch(()=>{});
 }
});
test('Windows PDF 저장 취소와 파일 교체가 겹쳐도 저장 명령이 끝날 때 편집 화면을 복원',async()=>{
 for(const accepted of [true,false]) {
  const b=backend();
  const saveStarted=Promise.withResolvers<void>();
  const save=Promise.withResolvers<boolean>();
  const cancellation=Promise.withResolvers<boolean>();
  let requests=0,discarded=false;
  b.pickPdf=async()=>({
   save:async()=>{saveStarted.resolve();return save.promise;},
   cancel:()=>{requests++;return cancellation.promise;},
   discard:async()=>{discarded=true;},
  });
  const printing=printDocument(b,file,'a4');
  try {
   await Promise.race([saveStarted.promise,printing]);
   const button=document.querySelector<HTMLButtonElement>('.print-cancel')!;
   const status=document.querySelector('[role="status"]')!;
   assert.equal(button.textContent,'저장 취소');
   assert.equal(document.activeElement,button);
   button.dispatchEvent(new dom.window.KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
   button.click();
   assert.equal(requests,1);
   assert.equal(status.textContent,'PDF 저장 취소를 요청하는 중…');
   cancellation.resolve(accepted);
   await cancellation.promise;
   assert.equal(status.textContent,accepted?'PDF 저장을 취소하는 중…':'PDF 저장을 마무리하는 중…');
   assert.equal(discarded,false);
   assert.equal(document.getElementById('app')!.inert,true);
   assert.equal(document.querySelectorAll('.lc-print-page').length,2);
   save.resolve(!accepted);
   assert.equal(await printing,!accepted);
   assert.equal(discarded,true);
   assert.equal(document.getElementById('lc-print'),null);
   assert.equal(document.getElementById('app')!.inert,false);
  } finally {
   cancellation.resolve(accepted);
   save.resolve(!accepted);
   await printing.catch(()=>{});
  }
 }
});
test('자동 PDF에는 준비 취소 단추 없이 시트를 저장',async()=>{
 const b=backend();
 b.pickPdf=async()=>({automatic:true,save:async()=>{
  assert.equal(document.querySelector('.print-cancel'),null);
  assert.equal(document.querySelectorAll('.lc-print-page').length,2);
  return true;
 },discard:async()=>{}});
 assert.equal(await printDocument(b,file,'a4'),true);
});
test('웹 인쇄 창 닫힘 뒤 준비 화면 정리',async()=>{
 window.print=()=>{assert.equal(document.querySelectorAll('.lc-print-page').length,2);window.dispatchEvent(new dom.window.Event('afterprint'));};
 assert.equal(await printDocument(backend(),file,'a4'),true);assert.equal(document.getElementById('lc-print'),null);
});
test('Windows 수동 저장 성공에만 정리 뒤 그림 표시 제한을 전달',async()=>{
 const heif={entry:2,start:0,end:0,size:0,compressed:false,kind:'HEIF',mime:'image/heif'};
 for(const [saved,automatic] of [[true,false],[false,false],[true,true]]) {
  const b=backend(),reported:number[]=[];
  let discarded=false;
  withPictures(b,()=>[{id:'1',size:[40,20],media:heif}]);
  b.pickPdf=async()=>({automatic,save:async()=>saved,discard:async()=>{discarded=true;}});
  const result=await printDocument(b,file,'a4',count=>{
   assert(discarded);
   assert.equal(document.getElementById('lc-print'),null);
   assert(!document.getElementById('app')!.inert);
   reported.push(count);
  });
  assert.equal(result,saved);
  assert.deepEqual(reported,saved&&!automatic?[2]:[]);
 }
});
test('브라우저 창이 닫힌 뒤에만 인쇄용 화면의 그림 표시 제한을 전달',async()=>{
 const b=backend(),reported:number[]=[],print=window.print;
 const opened=Promise.withResolvers<void>();
 withPictures(b,()=>[{id:'1',size:[40,20],media:{entry:2,start:0,end:0,size:0,compressed:false,kind:'JP2',mime:'image/jp2'}}]);
 window.print=()=>opened.resolve();
 const task=printDocument(b,file,'a4',count=>{
  assert.equal(document.getElementById('lc-print'),null);
  reported.push(count);
 });
 try {
  await Promise.race([opened.promise,task]);
  assert.deepEqual(reported,[]);
  assert(document.getElementById('lc-print'));
  window.dispatchEvent(new dom.window.Event('afterprint'));
  assert.equal(await task,true);
  assert.deepEqual(reported,[2]);
 } finally {
  window.dispatchEvent(new dom.window.Event('afterprint'));
  await task.catch(()=>{});
  window.print=print;
 }
});
test('화면과 다른 인쇄 시트의 마스크 참조가 섞이지 않음',async()=>{
 const b=backend();b.printPage=async()=>({sheet:{svg:'<svg xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="lc-mask-1"><rect width="10" height="10"/></clipPath></defs><g clip-path="url(#lc-mask-1)"><rect width="20" height="20"/></g></svg>',viewBox:[0,0,20,20],objectIds:[]},pictures:[]});
 const prepared=await preparePrint(b,file,'original');
 const pages=[...document.querySelectorAll('.lc-print-page')];
 assert.notEqual(pages[0].querySelector('clipPath')!.id,pages[1].querySelector('clipPath')!.id);
 for(const page of pages)assert.equal(page.querySelector('g')!.getAttribute('clip-path'),`url(#${page.querySelector('clipPath')!.id})`);
 prepared.dispose();
});
test('PDF 인쇄 해상도에 상위 그룹의 배율을 포함하고 실패해도 편집 화면 복원',async()=>{
 const b=backend(),picture=MediaSession.prototype.picture;
 const sizes:unknown[]=[];
 MediaSession.prototype.picture=async function(_media,size){sizes.push(size);return 'blob:synthetic';};
 const getCTM=(dom.window.SVGElement.prototype as any).getCTM;
 (dom.window.SVGElement.prototype as any).getCTM=()=>({a:0,b:8/3,c:-4,d:0});
 withPictures(b,()=>[{id:'1',size:[40,20],media:{entry:2,start:0,end:0,size:0,compressed:false,kind:'PDF',mime:'application/pdf'}}]);
 b.pickPdf=async()=>({save:async()=>{throw new Error('합성 인쇄 실패');},discard:async()=>{}});
 try {
  await assert.rejects(printDocument(b,file,'a4'),/합성 인쇄 실패/);
  assert.deepEqual(sizes,[[80,60],[80,60]]);
  assert.equal(document.getElementById('lc-print'),null);assert.equal(document.getElementById('app')!.inert,false);
 } finally {MediaSession.prototype.picture=picture;(dom.window.SVGElement.prototype as any).getCTM=getCTM;}
});

test('인쇄 중 완료한 쪽을 알리고 종료 뒤 상태를 정리',async()=>{
 const b=backend(),page=b.printPage;
 let finishSecond!:()=>void;
 const secondPage=new Promise<void>(resolve=>{finishSecond=resolve;});
 b.printPage=async n=>{if(n===1)await secondPage;return page(n);};
 const task=preparePrint(b,file,'original');
 try {
  await new Promise<void>(resolve=>setImmediate(resolve));
  const status=document.querySelector('[role="status"]')!;
  assert.equal(status.textContent,'인쇄 준비 중 · 1/2쪽');
  assert.equal(status.closest('#app, #lc-print'),null);
  assert.equal(document.getElementById('app')!.inert,true);
  finishSecond();
  await task;
  assert.equal(status.textContent,'인쇄 준비 완료 · 2쪽');
 } finally {
  finishSecond();
  await task.then(result=>result.dispose(),()=>{});
 }
 assert.equal(document.querySelector('[role="status"]'),null);
});

for(const cancel of [false,true])test(`Windows PDF 두 장의 ${cancel?'취소와 정리':'동시 준비와 배치'}를 확인`,async()=>{
 const b=backend(),first=Promise.withResolvers<string>(),second=Promise.withResolvers<string>();
 const original=MediaSession.prototype.printPicture;
 const calls:{entry:number;session:MediaSession}[]=[];
 let saved=false,discarded=false;
 b.info=async()=>({sheets:[{id:'1'}]}) as Awaited<ReturnType<Backend['info']>>;
 b.mediaRange=async()=>new Uint8Array();
 const page=b.printPage;
 b.printPage=async n=>{
  const original=await page(n);
  return {...original,sheet:{...original.sheet,svg:`<svg xmlns="http://www.w3.org/2000/svg">${[1,2,3].map(id=>`<g data-lc-id="${id}"><g data-lc-status="ready"/></g>`).join('')}</svg>`},
   pictures:[1,2,3].map(entry=>({id:String(entry),size:[40,20],media:{entry,start:0,end:32,size:32,compressed:false,kind:'PDF',mime:'application/pdf'}}))};
 };
 b.pickPdf=async()=>({save:async()=>{
  saved=true;
  assert.deepEqual([...document.querySelectorAll('#lc-print image')].map(image=>image.getAttribute('href')),['blob:first','blob:second','blob:third']);
  return true;
 },discard:async()=>{discarded=true;}});
 MediaSession.prototype.printPicture=function(media){
  calls.push({entry:media.entry,session:this});
  return media.entry===1?first.promise:media.entry===2?second.promise:Promise.resolve('blob:third');
 };
 const printing=printDocument(b,file,'a4');
 try {
  await new Promise<void>(resolve=>setImmediate(resolve));
  assert.deepEqual(calls.map(call=>call.entry),[1,2]);
  assert.notEqual(calls[0].session,calls[1].session);
  if(cancel)document.querySelector<HTMLButtonElement>('.print-cancel')!.click();
  second.resolve('blob:second');
  await new Promise<void>(resolve=>setImmediate(resolve));
  assert.deepEqual(calls.map(call=>call.entry),[1,2]);
  assert(document.getElementById('app')!.inert);
  assert.equal(discarded,false);
  first.resolve('blob:first');
  assert.equal(await printing,!cancel);
  assert.deepEqual(calls.map(call=>call.entry),cancel?[1,2]:[1,2,3]);
  assert.equal(saved,!cancel);
  assert.equal(discarded,true);
  assert.equal(document.getElementById('lc-print'),null);
  assert(!document.getElementById('app')!.inert);
 } finally {
  first.resolve('blob:first');second.resolve('blob:second');
  await printing.catch(()=>{});MediaSession.prototype.printPicture=original;
 }
});
