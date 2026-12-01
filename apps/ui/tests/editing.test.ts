import test from 'node:test';
import assert from 'node:assert/strict';
import { History, encodeOps } from '../src/undo.ts';
import { buildBlob, saveFile } from '../src/save.ts';
import { browserOpenPicker } from '../src/browser-files.ts';
import { editError, refusalReason } from '../src/textedit.ts';
import type { Backend } from '../src/backend/types.ts';

test('transaction history branches only after successful replay and preserves u64 op IDs',()=>{
 const history=new History(),first={op:'Move',id:'18446744073709551615',dx:1,dy:2};
 assert.equal(history.canUndo,false);history.candidate([first]);assert.equal(history.canUndo,false);
 history.commit([first]);history.commit([{op:'Delete',id:'42'}]);history.undo();assert.equal(history.canRedo,true);
 history.commit([{op:'SetText',id:'42',text:'한글 😀\n둘째 줄'}]);assert.equal(history.canRedo,false);
 assert.equal(history.ops.length,2);assert.match(encodeOps(history.ops),/"id":18446744073709551615/);
 assert.match(encodeOps(history.ops),/한글 😀\\n둘째 줄/);assert.throws(()=>encodeOps([{op:'Delete',id:'1,"op":"Move"'}]));
});
test('Blob uses unchanged ranges and changed bytes in exact order, rejects unsafe ranges',async()=>{
 const file=new File(['abcdefghij'],'합성.numbers');
 assert.equal(await buildBlob(file,[{offset:0,len:3},{bytes:new Uint8Array([88,89])},{offset:7,len:3}]).text(),'abcXYhij');
 assert.equal(await buildBlob(file,[{offset:0,len:10}]).text(),await file.text());
 for(const part of [{offset:-1,len:1},{offset:0,len:11},{offset:0.5,len:1},{offset:0,len:Infinity}])assert.throws(()=>buildBlob(file,[part]));
});
test('saved history is clean only at the saved transaction through undo and redo',()=>{
 const history=new History();
 assert.equal(history.dirty,false);
 history.candidate([{op:'Delete',id:'42'}]);
 assert.equal(history.dirty,false,'an attempted or failed edit is not a transaction');
 history.commit([{op:'Move',id:'42',dx:1,dy:2}]);
 assert.equal(history.dirty,true);
 history.markSaved();assert.equal(history.dirty,false);
 history.commit([{op:'SetText',id:'42',text:'수정'}]);assert.equal(history.dirty,true);
 history.undo();assert.equal(history.dirty,false);
 history.undo();assert.equal(history.dirty,true,'the original differs from the saved edit');
 history.redo();assert.equal(history.dirty,false);
 history.redo();assert.equal(history.dirty,true);
 history.markSaved();assert.equal(history.dirty,false);
});
test('branching never reuses a discarded saved transaction identity',()=>{
 const history=new History(),first={op:'Move',id:'42',dx:1,dy:0},second={op:'Move',id:'42',dx:2,dy:0};
 history.commit([first]);history.commit([second]);history.markSaved();
 history.undo();history.commit([second]);
 assert.equal(history.canRedo,false);
 assert.equal(history.dirty,true,'the same cursor and operation on a new branch are not the saved node');
 history.undo();history.undo();assert.equal(history.dirty,true);
 history.markSaved();assert.equal(history.dirty,false);
 history.redo();assert.equal(history.dirty,true);
 history.undo();assert.equal(history.dirty,false,'returning to a saved root is clean');
});
test('an unconfirmed download keeps changes protected and confirms only its own transaction',()=>{
 const history=new History();
 const move={op:'Move',id:'42',dx:1,dy:0};
 history.commit([move]);
 history.recordDownloadRequest();
 assert.equal(history.dirty,true);
 assert.equal(history.awaitingDownload,true);
 history.dismissDownloadRequest();
 assert.equal(history.awaitingDownload,false);
 assert.equal(history.dirty,true);
 history.recordDownloadRequest();
 history.commit([{op:'Delete',id:'42'}]);
 assert.equal(history.awaitingDownload,false);
 assert.equal(history.confirmDownload(),false);
 assert.equal(history.dirty,true);
 history.undo();
 assert.equal(history.confirmDownload(),true);
 assert.equal(history.dirty,false);
 assert.equal(history.awaitingDownload,false);
 history.redo();
 assert.equal(history.dirty,true);
 history.recordDownloadRequest();
 history.undo();
 history.commit([{op:'Delete',id:'42'}]);
 assert.equal(history.confirmDownload(),false,'a new branch cannot confirm an old download');
 assert.equal(history.dirty,true);
 history.markSaved();
 assert.equal(history.dirty,false);
 assert.equal(history.awaitingDownload,false);
});
test('web save downloads a new copy even with browser write access available',async t=>{
 const previous=Object.getOwnPropertyDescriptor(globalThis,'window');
 const previousDocument=Object.getOwnPropertyDescriptor(globalThis,'document');
 const restore=(key:string,descriptor:PropertyDescriptor|undefined)=>{
  if(descriptor)Object.defineProperty(globalThis,key,descriptor);
  else Reflect.deleteProperty(globalThis,key);
 };
 t.after(()=>{restore('window',previous);restore('document',previousDocument);});
 const original=new File(['abc'],'합성.NUMBERS');
 let directPickerCalls=0;
 const sourceHandle={getFile:async()=>original,isSameEntry:async()=>true};
 Object.defineProperty(globalThis,'window',{configurable:true,value:{
  showOpenFilePicker:async()=>[sourceHandle],
  showSaveFilePicker:async()=>{directPickerCalls++;return sourceHandle;},
 }});
 const requests:{name:string;url:string}[]=[];
 const link={href:'',download:'',click(){requests.push({name:this.download,url:this.href});},remove(){}};
 Object.defineProperty(globalThis,'document',{configurable:true,value:{createElement:()=>link,body:{append(){}}}});
 const file=await browserOpenPicker()?.();
 assert.equal(file,original);
 if(!file)throw new Error('Missing fixture');
 const backend={savePlan:async()=>[{bytes:new Uint8Array([88,89])}]} as Backend;
 assert.equal(await saveFile(file,backend),'download-requested');
 assert.equal(directPickerCalls,0);
 assert.equal(requests.length,1);
 assert.equal(requests[0].name,'합성 - 편집본.NUMBERS');
 assert.equal(await (await fetch(requests[0].url)).text(),'XY');
 assert.equal(await original.text(),'abc');
});
test('a replaced document cancels a web download before publication',async()=>{
 const file=new File(['abc'],'합성.numbers');
 let planned=false;
 const backend={savePlan:async()=>{planned=true;return[];}} as Backend;
 await assert.rejects(saveFile(file,backend,()=>false),/저장 중 문서가 바뀌었습니다/);
 assert.equal(planned,false);

 let current=true;
 const swapping={savePlan:async()=>{current=false;return[];}} as Backend;
 await assert.rejects(saveFile(file,swapping,()=>current),/저장 중 문서가 바뀌었습니다/);
});
test('Windows save keeps the native success and cancellation contract',async()=>{
 const file=new File(['abc'],'합성.numbers');
 const requests:string[]=[];
 let saved=true;
 const backend={saveNative:async(name:string)=>{requests.push(name);return saved;}} as Backend;
 assert.equal(await saveFile(file,backend),'saved');
 saved=false;
 await assert.rejects(saveFile(file,backend),{name:'AbortError'});
 assert.deepEqual(requests,['합성 - 편집본.numbers','합성 - 편집본.numbers']);
});
test('refusal and unexpected errors remain Korean',()=>{
 for(const code of ['no-safe-exemplar','locked','formula-cell','locked-content','group-child','kind-read-only'])assert.match(refusalReason(code),/[가-힣]/);
 assert.match(editError(new Error('편집 거부: no-safe-exemplar')),/최소 구성 저장은 차단/);
 assert.match(editError(new Error('편집 거부: text-shape')),/줄바꿈·탭/);
 assert.match(editError(new Error('편집 거부: word-body-single-change')),/본문 한 글자/);
 assert.equal(editError(new Error('unexpected English codec failure')),'편집을 처리하지 못했습니다.');
});
