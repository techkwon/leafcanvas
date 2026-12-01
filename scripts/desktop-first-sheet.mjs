// Local test harness only. Never return DOM text, URLs, screenshots or exceptions.
const port=Number(process.argv[2]);
let socket;
try {
  const deadline=Date.now()+30000;
  let target;
  while(Date.now()<deadline) {
    try {target=(await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(t=>t.type==='page'&&t.webSocketDebuggerUrl);if(target)break;}catch{}
    await new Promise(r=>setTimeout(r,100));
  }
  if(!target)throw new Error();
  socket=new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve,reject)=>{socket.onopen=resolve;socket.onerror=reject;});
  let sequence=0;
  const pending=new Map();
  socket.onmessage=event=>{const value=JSON.parse(event.data);const p=pending.get(value.id);if(p){pending.delete(value.id);value.error?p.reject(new Error()):p.resolve(value.result);}};
  const call=(method,params)=>new Promise((resolve,reject)=>{const id=++sequence;pending.set(id,{resolve,reject});socket.send(JSON.stringify({id,method,params}));setTimeout(()=>{if(pending.delete(id))reject(new Error());},5000).unref();});
  let result;
  while(Date.now()<deadline) {
    const response=await call('Runtime.evaluate',{expression:`(()=>{
      const measure=performance.getEntriesByName('lc-open-first-sheet').at(-1);
      return {
        ms:measure?.duration??null,
        firstSheetEpochMs:measure?performance.timeOrigin+measure.startTime+measure.duration:null,
        objects:document.querySelectorAll('.stage [data-lc-id]').length,
        ready:!!document.querySelector('.stage svg'),
      };
    })()`,returnByValue:true});
    if(response.exceptionDetails)throw new Error();
    result=response.result.value;
    if(result?.ready&&Number.isFinite(result.ms)&&result.objects>0)break;
    await new Promise(r=>setTimeout(r,100));
  }
  if(!result?.ready||!Number.isFinite(result.ms)||!result.objects)throw new Error();
  console.log(JSON.stringify(result));
} catch {console.error('첫 시트 계측 실패');process.exitCode=1;}
finally {socket?.close();}
