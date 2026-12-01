import test from 'node:test';
import assert from 'node:assert/strict';
import {TauriBackend, type TauriBridge} from '../src/backend/tauri.ts';
import {MediaSession} from '../src/media.ts';
import {saveFile} from '../src/save.ts';
const info={format:'IWA',kind:'Spreadsheet',estimated:false,objectCount:1,sheets:[]};
function mock() {
 const calls:{command:string;args:any}[]=[];let handler=()=>{};
 const bridge:TauriBridge={core:{invoke:async(command,args)=>{
  calls.push({command,args});
  const values:Record<string,unknown>={desktop_pick_file:'C:\\자체 합성\\문서.numbers',desktop_take_path:'C:\\자체 합성\\시작.numbers',desktop_open:{token:'7',revision:0,name:'문서.numbers',size:92303224,info},desktop_query:info,desktop_replay:{info,creationPaths:[],revision:1},desktop_save:true};
  return values[command] as any;
 },convertFileSrc:(path,protocol)=>`http://${protocol}.localhost/${encodeURIComponent(path)}`},event:{listen:async(_name,ready)=>{handler=ready;return ()=>{handler=()=>{}};}}};
 return {bridge,calls,ready:()=>handler()};
}
test('Windows PDF 취소는 선택한 저장 요청만 취소하고 자동 저장에는 나타나지 않음',async()=>{
 for(const ticket of ['25','0']) {
  const {bridge,calls}=mock();
  bridge.core.invoke=async(command,args)=>{
   calls.push({command,args});
   const responses:Record<string,unknown>={desktop_pick_pdf:ticket,desktop_cancel_pdf:true,desktop_print_pdf:ticket==='0'};
   return responses[command] as any;
  };
  const selection=(await new TauriBackend(bridge).pickPdf())!;
  if(ticket==='0') {
   assert.equal(selection.automatic,true);
   assert.equal(selection.cancel,undefined);
  } else {
   assert.equal(await selection.cancel?.(),true);
  }
  assert.equal(await selection.save(),ticket==='0');
  await selection.discard();
  assert.deepEqual(calls.slice(1),ticket==='0'?[{command:'desktop_print_pdf',args:{ticket}}]:[
   {command:'desktop_cancel_pdf',args:{ticket}},{command:'desktop_print_pdf',args:{ticket}},
  ]);
 }
});
test('네이티브 경로·실행 인자·미디어·저장은 파일 전체를 UI로 복사하지 않음',async()=>{
 const m=mock(),backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;
 assert.equal(file.name,'문서.numbers');assert.deepEqual(await backend.open(file),info);assert.equal(file.size,92303224);
 assert.equal(backend.mediaUrl(3),'http://lcmedia.localhost/7/0/3');
 await backend.replay('[]');assert.equal(backend.mediaUrl(3),'http://lcmedia.localhost/7/1/3');
 Object.defineProperty(file,'slice',{value:()=>{throw new Error('UI 파일 범위 읽기 금지');}});
 const session=new MediaSession(file,backend),media={entry:3,start:0,end:1,size:1,compressed:false,kind:'TIFF',mime:'image/tiff'};
 assert.equal(await session.picture(media),'http://lcmedia.localhost/7/1/3');assert.equal(await session.playable(media),'http://lcmedia.localhost/7/1/3');
 await assert.rejects(session.picture({...media,kind:'HEIF'}),/자리 표시/);
 assert.equal(await saveFile(file,backend),'saved');assert.equal(m.calls.at(-1)?.command,'desktop_save');
 assert.equal((await backend.takeFile())?.file.name,'시작.numbers');
 let events=0;const stop=await backend.onFile(()=>events++);m.ready();stop();m.ready();assert.equal(events,1);
 session.dispose();await assert.rejects(session.picture(media),/닫힌/);
 backend.close();assert.throws(()=>backend.mediaUrl(3),/열린 문서/);
 assert(m.calls.some(c=>c.command==='desktop_close'&&c.args.token==='7'));
 assert(!m.calls.some(c=>['media','savePlan','tiff'].includes(c.command)));
});
test('네이티브 파일 선택 중에는 중복 요청을 무시하고 완료·취소·오류 뒤 다시 선택할 수 있음',async()=>{
 const m=mock(),real=m.bridge.core.invoke;
 let complete:((path:string)=>void)|undefined,picks=0;
 m.bridge.core.invoke=async(command,args)=>{
  if(command!=='desktop_pick_file')return real(command,args);
  picks++;
  if(picks===1)return new Promise(resolve=>{complete=resolve;});
  if(picks===2)return null as any;
  if(picks===3)throw new Error('파일 선택을 완료하지 못했습니다.');
  return real(command,args);
 };
 const backend=new TauriBackend(m.bridge);
 const first=backend.pickFile(),duplicate=backend.pickFile();
 try {
  assert.equal(picks,1,'선택 창이 열려 있는 동안 IPC 호출은 한 번만 실행되어야 합니다.');
  const unresolved=Symbol('미완료');
  const nextTurn=new Promise(resolve=>setImmediate(()=>resolve(unresolved)));
  assert.equal(await Promise.race([duplicate,nextTurn]),null);
 } finally {complete!('C:\\자체 합성\\첫 문서.numbers');}
 assert.equal((await first)?.name,'첫 문서.numbers');
 assert.equal(await backend.pickFile(),null);
 await assert.rejects(backend.pickFile(),/파일 선택을 완료하지 못했습니다/);
 assert.equal((await backend.pickFile())?.name,'문서.numbers');
 assert.equal(picks,4);
});
test('네이티브 열기 순서를 보장하고 오래된 응답과 임의 File을 거부',async()=>{
 const m=mock(),real=m.bridge.core.invoke;let complete:((value:any)=>void)|undefined,opens=0;
 m.bridge.core.invoke=async(command,args)=>{
  if(command==='desktop_open'&&++opens===1)return new Promise(resolve=>{complete=resolve;});
  return real(command,args);
 };
 const backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;
 await assert.rejects(backend.open(new File([],'모르는 파일')),/파일 열기/);
 const first=backend.open(file);const rejected=assert.rejects(first,/종료/);
 await Promise.resolve();const second=backend.open(file);await Promise.resolve();assert.equal(opens,1);
 complete!({token:'6',revision:0,size:1,info});await rejected;await second;
 assert.equal(backend.mediaUrl(2),'http://lcmedia.localhost/7/0/2');
 assert(m.calls.some(c=>c.command==='desktop_close'&&c.args.token==='6'));
 assert.throws(()=>backend.mediaUrl(-1),/미디어 번호/);
 backend.close();
});
test('네이티브 저장 취소와 외국어 오류를 한국어로 처리',async()=>{
 const m=mock(),backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;await backend.open(file);
 m.bridge.core.invoke=async(command)=>{if(command==='desktop_save')return false as any;throw 'internal English error';};
 await assert.rejects(saveFile(file,backend),{name:'AbortError'});
 await assert.rejects(backend.info(),/문서 작업을 처리하지 못했습니다/);
 backend.close();
});
test('데스크톱 PDF는 1MiB 범위로만 읽고 길이가 틀리면 거부',async()=>{
 const m=mock(),real=m.bridge.core.invoke,ranges:[number,number][]=[];let short=false;
 m.bridge.core.invoke=async(command,args:any)=>{
  if(command!=='desktop_media_range')return real(command,args);
  assert.equal(args.token,'7');assert.equal(args.revision,0);ranges.push([args.start,args.end]);
  return new Uint8Array(short?1:args.end-args.start).buffer as any;
 };
 const backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;await backend.open(file);
 const session=new MediaSession(file,backend),size=2*1024*1024+5;
 const pdf={entry:4,start:0,end:size,size,compressed:false,kind:'PDF',mime:'application/pdf'};
 // The synthetic bytes are not a real PDF, so rendering fails after reading.
 await assert.rejects(session.picture(pdf),/PDF/);
 assert.deepEqual(ranges,[[0,1048576],[1048576,2097152],[2097152,size]]);
 assert(ranges.every(([a,b])=>b-a<=1048576));
 short=true;ranges.length=0;
 await assert.rejects(session.picture(pdf),/PDF를 표시할 수 없습니다/);
 assert.equal(ranges.length,1);
 await assert.rejects(backend.mediaRange(4,5,5),/범위/);
 session.dispose();backend.close();
});

test('Windows 인쇄 PDF는 한 번에 최대 두 범위를 읽고 응답을 모두 정리함',async t=>{
 for(const firstValid of [true,false])await t.test(firstValid?'다음 범위 진행':'길이가 틀린 범위',async()=>{
  const chunk=1024*1024,size=2*chunk+5;
  const {bridge}=mock(),invoke=bridge.core.invoke;
  const requests:[number,number][]=[];
  const reads=Array.from({length:3},()=>Promise.withResolvers<ArrayBuffer>());
  bridge.core.invoke=async(command,args:any)=>{
   if(command!=='desktop_media_range')return invoke(command,args);
   requests.push([args.start,args.end]);
   return await reads[requests.length-1].promise as any;
  };
  const backend=new TauriBackend(bridge),file=(await backend.pickFile())!;await backend.open(file);
  const session=new MediaSession(file,backend);
  const media={entry:4,start:0,end:size,size,compressed:false,kind:'PDF',mime:'application/pdf'};
  let settled=false;
  const attempt=assert.rejects(session.picture(media,[60,60]),/PDF를 표시할 수 없습니다/)
   .then(()=>{settled=true;});
  try {
   const pair:[[number,number],[number,number]]=[[0,chunk],[chunk,2*chunk]];
   assert.deepEqual(requests,pair);
   reads[0].resolve(new ArrayBuffer(firstValid?chunk:1));
   await new Promise<void>(resolve=>setImmediate(resolve));
   assert.equal(settled,false);
   assert.deepEqual(requests,pair);
   reads[1].resolve(new ArrayBuffer(chunk));
   await new Promise<void>(resolve=>setImmediate(resolve));
   assert.deepEqual(requests,firstValid?[...pair,[2*chunk,size]]:pair);
   reads[2].resolve(new ArrayBuffer(1));
   await attempt;
  } finally {
   for(const read of reads)read.resolve(new ArrayBuffer(1));
   await attempt;
   session.dispose();backend.close();
  }
 });
});

test('교체 문서 열기 실패 뒤에도 현재 네이티브 편집본을 조회하고 저장할 수 있음',async()=>{
 const m=mock(),backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;
 await backend.open(file);await backend.replay('[]');
 const replacement=(await backend.pickFile())!,real=m.bridge.core.invoke;
 m.bridge.core.invoke=async(command,args)=>{
  if(command==='desktop_open')throw new Error('문서 형식을 읽지 못했습니다.');
  return real(command,args);
 };
 await assert.rejects(backend.open(replacement),/문서 형식/);
 assert.equal(backend.mediaUrl(3),'http://lcmedia.localhost/7/1/3');
 assert.deepEqual(await backend.info(),info);
 await saveFile(file,backend);
 assert.equal(m.calls.at(-1)?.command,'desktop_save');
 assert.equal(m.calls.at(-1)?.args.token,'7');
 assert(!m.calls.some(c=>c.command==='desktop_close'));
 backend.close();
});

test('창 닫기 확인은 현재 창 대상 리스너로 등록하고 자동 PDF 창은 제외',async()=>{
 const m=mock(),real=m.bridge.core.invoke,listeners:{name:string;options:unknown}[]=[];
 let callback=()=>{},events=0,stopped=false;
 m.bridge.event.listen=async(name,handler,options)=>{listeners.push({name,options});callback=handler;return ()=>{stopped=true;callback=()=>{};};};
 const backend=new TauriBackend(m.bridge);
 const stop=await backend.onCloseRequested(()=>events++);
 assert.deepEqual(listeners,[{name:'tauri://close-requested',options:{target:{kind:'Window',label:'main'}}}]);
 callback();assert.equal(events,1);
 // Registering or receiving a request never closes before the UI has approved.
 assert(!m.calls.some(c=>c.command==='desktop_close_window'));
 await backend.closeWindow();assert.equal(m.calls.at(-1)?.command,'desktop_close_window');
 stop();callback();assert(stopped);assert.equal(events,1);
 m.bridge.core.invoke=async(command,args)=>command==='desktop_auto_pdf'?'a4' as any:real(command,args);
 await new TauriBackend(m.bridge).onCloseRequested(()=>events++);
 assert.equal(listeners.length,1);
});

test('자동 PDF 모드 조회는 창 단위로 공유하고 실패하면 다시 요청',async()=>{
 const m=mock(),real=m.bridge.core.invoke;
 let requests=0;
 m.bridge.core.invoke=async(command,args)=>{
  if(command!=='desktop_auto_pdf')return real(command,args);
  requests++;
  if(requests===1)throw new Error('합성 조회 실패');
  return null as any;
 };
 const backend=new TauriBackend(m.bridge);
 await assert.rejects(backend.autoPdf(),/합성 조회 실패/);
 assert.deepEqual(await Promise.all([backend.autoPdf(),backend.autoPdf()]),[null,null]);
 assert.equal(await backend.autoPdf(),null);
 assert.equal(requests,2);
});

test('네이티브 그림 놓기는 일회용 티켓의 이미지와 물리 위치를 함께 전달',async()=>{
 const m=mock(),real=m.bridge.core.invoke,bytes=new Uint8Array([137,80,78,71,13,10,26,10]);
 m.bridge.core.invoke=async(command,args)=>{
  if(command==='desktop_take_path')return {name:'붙임.png',mime:'image/png',ticket:'12',position:[301,183]} as any;
  if(command==='desktop_take_image'){
   m.calls.push({command,args});assert.deepEqual(args,{ticket:'12'});return bytes.buffer as any;
  }
  return real(command,args);
 };
 const backend=new TauriBackend(m.bridge),{file,position}=(await backend.takeFile())!;
 assert.deepEqual(position,[301,183]);
 assert.equal(file.name,'붙임.png');assert.equal(file.type,'image/png');
 assert.deepEqual(new Uint8Array(await file.arrayBuffer()),bytes);
 assert(!m.calls.some(c=>c.command==='desktop_open'));
 await assert.rejects(backend.open(file),/파일 열기/);
 m.bridge.core.invoke=async(command)=>{
  if(command==='desktop_take_path')return {name:'붙임.png',mime:'image/png',ticket:'13'} as any;
  throw new Error('그림은 16MB 이하만 추가할 수 있습니다.');
 };
 await assert.rejects(backend.takeFile(),/16MB/);
});
test('zip으로 감싼 문서는 네이티브가 알려 준 문서 이름으로 표시하고 저장함',async()=>{
 const m=mock(),invoke=m.bridge.core.invoke;
 m.bridge.core.invoke=async(command,args)=>command==='desktop_pick_file'?'C:\\자체 합성\\묶음.zip' as any:command==='desktop_open'?{token:'9',revision:0,name:'묶음.numbers',size:321,info} as any:invoke(command,args);
 const backend=new TauriBackend(m.bridge),file=(await backend.pickFile())!;
 assert.equal(file.name,'묶음.zip');await backend.open(file);
 assert.equal(file.name,'묶음.numbers');assert.equal(file.size,321);
 await saveFile(file,backend);
 assert.deepEqual(m.calls.at(-1),{command:'desktop_save',args:{token:'9',name:'묶음 - 편집본.numbers'}});
});
