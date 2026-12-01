// Host harness. Never emits DOM text, paths, URLs, images or CDP errors.
const [port,mode,input]=process.argv.slice(2);let socket,blobStep=0;
const pause=ms=>new Promise(r=>setTimeout(r,ms));
try{
 const deadline=Date.now()+30000;let target;
 while(Date.now()<deadline){try{target=(await(await fetch(`http://127.0.0.1:${Number(port)}/json/list`)).json()).find(t=>t.type==='page'&&t.webSocketDebuggerUrl);if(target)break;}catch{}await pause(50);}
 if(!target)throw new Error();socket=new WebSocket(target.webSocketDebuggerUrl);
 await new Promise((r,j)=>{socket.onopen=r;socket.onerror=j;});
 let seq=0,onWorkerAttached;const pending=new Map();
 socket.onmessage=e=>{const v=JSON.parse(e.data);const p=pending.get(v.id);if(p){pending.delete(v.id);v.error?p.j(new Error()):p.r(v.result);}if(v.method==='Target.attachedToTarget'&&v.params.targetInfo.type==='worker')onWorkerAttached?.(v.params.sessionId);};
 const call=(method,params={},sessionId)=>new Promise((r,j)=>{const id=++seq;pending.set(id,{r,j});socket.send(JSON.stringify({id,method,params,sessionId}));setTimeout(()=>{if(pending.delete(id))j(new Error());},5000).unref();});
 const evaluate=async (expression,sessionId)=>{const r=await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true},sessionId);if(r.exceptionDetails)throw new Error();return r.result.value;};
 let ready=false;
 while(Date.now()<deadline){if(await evaluate('!!document.querySelector(".brand")')){ready=true;break;}await pause(50);}
 if(!ready)throw new Error();
 if(mode==='web'){
   const doc=await call('DOM.getDocument');
   const node=await call('DOM.querySelector',{nodeId:doc.root.nodeId,selector:'header input[type=file]'});
   if(!node.nodeId||!input)throw new Error();
   const blobPhases=process.env.LEAFCANVAS_WEB_PHASES==='blob';
   const phases=blobPhases||process.env.LEAFCANVAS_WEB_PHASES==='1';
   let workerSession;
   if(blobPhases){
     blobStep=1;
     const origin=new URL(target.url).origin;
     const attached=new Promise(resolve=>{onWorkerAttached=resolve;});
     await call('Target.setAutoAttach',{autoAttach:true,waitForDebuggerOnStart:false,flatten:true});
     blobStep=2;
     workerSession=await Promise.race([attached,pause(2000)]);
     onWorkerAttached=undefined;
     if(!workerSession||!await evaluate(`self.location.origin===${JSON.stringify(origin)}`,workerSession))throw new Error();
     blobStep=3;
     await evaluate('('+function(){
       const originalRead=FileReaderSync.prototype.readAsArrayBuffer;
       const originalSlice=Blob.prototype.slice;
       const originalPost=self.postMessage;
       const offsets=new WeakMap();
       const counts={blob_reads:0,blob_bytes:0,blob_read_ms:0,blob_adjacent_reads:0,blob_block_reads:0};
       let snapshot,lastEnd;
       Blob.prototype.slice=function(...args){
         const slice=Reflect.apply(originalSlice,this,args);
         const [start]=args;
         if(!snapshot && Number.isSafeInteger(start) && start>=0)offsets.set(slice,start);
         return slice;
       };
       FileReaderSync.prototype.readAsArrayBuffer=function(blob){
         if(snapshot)return Reflect.apply(originalRead,this,[blob]);
         const start=performance.now();
         const array=Reflect.apply(originalRead,this,[blob]);
         counts.blob_read_ms+=performance.now()-start;
         const offset=offsets.get(blob);
         if(offset!==undefined && offset===lastEnd)counts.blob_adjacent_reads++;
         lastEnd=offset===undefined?undefined:offset+array.byteLength;
         counts.blob_reads++;
         counts.blob_bytes+=array.byteLength;
         if(array.byteLength===32*1024)counts.blob_block_reads++;
         return array;
       };
       self.postMessage=function(...args){
         // The first reply after a file read completes the open. Retain only counters.
         if(!snapshot && counts.blob_reads)snapshot={...counts};
         return Reflect.apply(originalPost,this,args);
       };
       self.__lcBlobReadPhases=()=>snapshot??null;
     }.toString()+')()',workerSession);
   }
   if(phases)await evaluate('('+function(){
     const methods=['open','unsupported','sheetSvg','objects'];
     const requests=new WeakMap(),completed=new Map();
     const original=Worker.prototype.postMessage;
     Worker.prototype.postMessage=function(message,...transfer){
       let pending=requests.get(this);
       if(!pending){
         pending=new Map();requests.set(this,pending);
         // Record before the app handler can resolve promises and mark a frame.
         // IDs remain local; neither request arguments nor reply payloads leave.
         const receive=this.onmessage;
         this.onmessage=function(event){
           const request=pending.get(event.data?.id);
           if(request){
             pending.delete(event.data.id);
             if(!completed.has(request.method))completed.set(request.method,{sent:request.sent,reply:performance.now()});
           }
           return receive?.call(this,event);
         };
       }
       const method=message?.method,id=message?.id;
       if(methods.includes(method)&&Number.isSafeInteger(id))pending.set(id,{method,sent:performance.now()});
       return Reflect.apply(original,this,[message,...transfer]);
     };
     globalThis.__lcWebPhases=()=>{
       const start=performance.getEntriesByName('lc-open-start').at(-1)?.startTime;
       const first=performance.getEntriesByName('lc-first-sheet').at(-1)?.startTime;
       if(!Number.isFinite(start)||!Number.isFinite(first))return null;
       const result={};let last=start;
       for(const method of methods){
         const value=completed.get(method);if(!value)return null;
         result[method+'_request_ms']=value.sent-start;
         result[method+'_reply_ms']=value.reply-start;
         result[method+'_elapsed_ms']=value.reply-value.sent;
         if(method!=='unsupported')last=Math.max(last,value.reply);
       }
       result.first_sheet_ms=first-start;
       result.last_sheet_reply_ms=last-start;
       result.last_sheet_reply_to_first_sheet_ms=first-last;
       return result;
     };
   }.toString()+')()');
   if(blobPhases)blobStep=4;
   await call('DOM.setFileInputFiles',{nodeId:node.nodeId,files:[input]});
   let value;
   while(Date.now()<deadline){value=await evaluate('({ms:performance.getEntriesByName("lc-open-first-sheet").at(-1)?.duration??null,objects:document.querySelectorAll(".stage [data-lc-id]").length})');if(Number.isFinite(value.ms)&&value.ms>0&&value.objects>0)break;await pause(50);}
   if(!Number.isFinite(value?.ms)||value.ms<=0||!value.objects)throw new Error();
   if(phases){
     let profile;
     while(Date.now()<deadline){
       profile=await evaluate('globalThis.__lcWebPhases()');
       if(profile)break;
       await pause(50);
     }
     if(!profile||!Object.values(profile).every(v=>Number.isFinite(v)&&v>=0))throw new Error();
     if(blobPhases){
       blobStep=5;
       const reader=await evaluate('self.__lcBlobReadPhases()',workerSession);
       if(!reader||reader.blob_reads<1||!Object.values(reader).every(v=>Number.isFinite(v)&&v>=0))throw new Error();
       Object.assign(profile,reader);
     }
     console.log(JSON.stringify({ms:value.ms,phases:profile}));
   }else console.log(JSON.stringify({ms:value.ms}));
 }else if(mode==='startup'){
   await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))');
   console.log('{"ready":true}');
 }else throw new Error();
}catch{if(blobStep)console.log(JSON.stringify({blob_failure_step:blobStep}));console.error('화면 성능 계측 실패');process.exitCode=1;}finally{socket?.close();}
