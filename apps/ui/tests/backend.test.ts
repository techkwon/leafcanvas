import test from 'node:test';
import assert from 'node:assert/strict';
import { WasmBackend } from '../src/backend/wasm.ts';
class WorkerStub {
 static all: WorkerStub[]=[];
 messages: any[]=[];
 terminated=false;
 onmessage: (event: any)=>void=()=>{};
 onerror: ()=>void=()=>{};
 onmessageerror: ()=>void=()=>{};
 constructor(){WorkerStub.all.push(this);}
 postMessage(value: unknown){this.messages.push(value);}
 terminate(){this.terminated=true;}
 reply(index:number,value:unknown){this.onmessage({data:{id:this.messages[index].id,value}});}
 fail(index:number,error:string){this.onmessage({data:{id:this.messages[index].id,error}});}
}
globalThis.Worker=WorkerStub as any;

test('미리 준비한 워커에는 파일을 보내지 않고 첫 열기에 한 번만 사용함', async () => {
 const backend = new WasmBackend();
 const initialCount = WorkerStub.all.length;
 backend.prepare();
 backend.prepare();
 assert.equal(WorkerStub.all.length, initialCount + 1);
 const prepared = WorkerStub.all.at(-1)!;
 assert.deepEqual(prepared.messages, []);

 const file = new File([], '합성 문서');
 const first = backend.open(file);
 assert.equal(WorkerStub.all.length, initialCount + 1);
 assert.equal(prepared.messages[0].method, 'open');
 assert.equal(prepared.messages[0].args[0], file);
 const info = { objectCount: 1, sheets: [] };
 prepared.reply(0, info);
 assert.deepEqual(await first, info);

 const replacement = backend.open(file);
 const next = WorkerStub.all.at(-1)!;
 assert.notEqual(next, prepared);
 assert.equal(prepared.terminated, false);
 next.reply(0, info);
 await replacement;
 assert.equal(prepared.terminated, true);
 backend.close();
});

test('준비 중 오류 뒤 새 워커로 열고, 사용하지 않은 준비 워커도 닫음', async () => {
 const backend = new WasmBackend();
 backend.prepare();
 const failed = WorkerStub.all.at(-1)!;
 failed.onerror();
 assert.equal(failed.terminated, true);

 const opened = backend.open(new File([], '합성 문서'));
 const fresh = WorkerStub.all.at(-1)!;
 assert.notEqual(fresh, failed);
 fresh.reply(0, { objectCount: 0, sheets: [] });
 await opened;
 backend.close();
 assert.equal(fresh.terminated, true);

 const unused = new WasmBackend();
 unused.prepare();
 const spare = WorkerStub.all.at(-1)!;
 unused.close();
 assert.equal(spare.terminated, true);
});

test('파일 교체는 이전 요청을 취소하고 이전 워커 오류가 새 문서를 닫지 않음',async()=>{
 const backend=new WasmBackend(),file=new File([],'자체 합성');
 const first=backend.open(file);const rejected=assert.rejects(first,/종료/);
 const old=WorkerStub.all.at(-1)!;
 const second=backend.open(file);const current=WorkerStub.all.at(-1)!;
 assert(old.terminated);old.onerror();old.onmessageerror();assert.equal(current.terminated,false);
 const info={objectCount:3,sheets:[]};current.reply(0,info);
 assert.deepEqual(await second,info);await rejected;
 const pending=backend.info();const closed=assert.rejects(pending,/종료/);backend.close();await closed;
 assert(current.terminated);
});
test('순서가 바뀐 워커 응답을 요청 ID로 연결',async()=>{
 const backend=new WasmBackend();const opened=backend.open(new File([],'자체 합성'));const worker=WorkerStub.all.at(-1)!;
 worker.reply(0,{objectCount:0,sheets:[]});await opened;
 const one=backend.sheetSvg(0),two=backend.objects(1);
 worker.reply(2,[{id:'20'}]);worker.reply(1,{svg:'자체 그림'});
 assert.deepEqual(await one,{svg:'자체 그림'});assert.deepEqual(await two,[{id:'20'}]);backend.close();
});
test('교체할 파일 열기가 실패해도 기존 문서를 조회하고 저장할 수 있음',async()=>{
 const backend=new WasmBackend();
 const original=backend.open(new File([],'원래 합성 문서'));
 const active=WorkerStub.all.at(-1)!;
 const info={objectCount:3,sheets:[]};active.reply(0,info);await original;
 const replacement=backend.open(new File([],'손상 합성 문서'));
 const failed=assert.rejects(replacement,/문서를 읽지 못했습니다/);
 const candidate=WorkerStub.all.at(-1)!;
 assert.equal(active.terminated,false);
 const duringOpen=backend.info();active.reply(1,info);
 assert.deepEqual(await duringOpen,info);
 candidate.fail(0,'문서를 읽지 못했습니다.');await failed;
 assert.equal(candidate.terminated,true);assert.equal(active.terminated,false);
 const afterFailure=backend.info();active.reply(2,info);
 assert.deepEqual(await afterFailure,info);
 const save=backend.savePlan();const plan=[{offset:0,len:42}];active.reply(3,plan);
 assert.deepEqual(await save,plan);backend.close();
});
test('실패한 후보의 늦은 오류·응답은 다음 후보나 기존 문서 요청에 영향을 주지 않음',async()=>{
 const backend=new WasmBackend();const original=backend.open(new File([],'원래 합성 문서'));
 const active=WorkerStub.all.at(-1)!;active.reply(0,{objectCount:1,sheets:[]});await original;
 const one=backend.open(new File([],'첫 합성 후보'));const rejected=assert.rejects(one,/종료/);
 const stale=WorkerStub.all.at(-1)!;
 const two=backend.open(new File([],'다음 합성 후보'));const candidate=WorkerStub.all.at(-1)!;
 await rejected;stale.onerror();stale.onmessageerror();
 // Deliver the current request ID through the wrong worker to prove isolation.
 stale.onmessage({data:{id:candidate.messages[0].id,value:{objectCount:999}}});
 const query=backend.info();stale.onmessage({data:{id:active.messages[1].id,error:'이전 오류'}});
 active.reply(1,{objectCount:1,sheets:[]});assert.deepEqual(await query,{objectCount:1,sheets:[]});
 const info={objectCount:2,sheets:[]};candidate.reply(0,info);assert.deepEqual(await two,info);
 assert.equal(active.terminated,true);assert.equal(candidate.terminated,false);
 active.onerror();active.onmessageerror();assert.equal(candidate.terminated,false);backend.close();
});
test('닫기는 기존 문서와 열기 후보를 함께 종료하고 후보 실행 오류는 기존 문서를 유지함',async()=>{
 const backend=new WasmBackend();const original=backend.open(new File([],'원래 합성 문서'));
 const active=WorkerStub.all.at(-1)!;active.reply(0,{objectCount:1,sheets:[]});await original;
 const failedOpen=backend.open(new File([],'오류 합성 후보'));const rejected=assert.rejects(failedOpen,/종료/);
 WorkerStub.all.at(-1)!.onerror();await rejected;assert.equal(active.terminated,false);
 const next=backend.open(new File([],'다음 합성 후보'));const closed=assert.rejects(next,/종료/);
 const candidate=WorkerStub.all.at(-1)!;
 const query=backend.info();const queryClosed=assert.rejects(query,/종료/);
 backend.close();await closed;await queryClosed;
 assert.equal(active.terminated,true);assert.equal(candidate.terminated,true);
 await assert.rejects(backend.savePlan(),/열린 문서가 없습니다/);
});

test('zip으로 감싼 문서는 워커가 돌려준 문서 파일을 범위 기준으로 삼음', async () => {
 const backend = new WasmBackend();
 const picked = new File(['zip'], '묶음.zip');
 const opening = backend.open(picked);
 const worker = WorkerStub.all.at(-1)!;
 const rebuilt = new File(['document'], '묶음.numbers');
 worker.onmessage({data:{id:worker.messages[0].id,value:{objectCount:1,sheets:[]},file:rebuilt}});
 await opening;
 assert.equal(backend.documentFile(), rebuilt);

 const plain = backend.open(new File([], '합성.numbers'));
 WorkerStub.all.at(-1)!.reply(0, {objectCount:0,sheets:[]});
 await plain;
 assert.equal(backend.documentFile(), null);
 backend.close();
 assert.equal(backend.documentFile(), null);
});
