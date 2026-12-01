import type { Backend, Media } from './backend/types.ts';
import { localBlob } from './view.ts';
/** Bytes per desktop media range call (matches the native MEDIA_CHUNK). */
const MEDIA_CHUNK=1024*1024;
const PRINT_RASTER_LIMIT=8*1024*1024;
const PRINT_RASTER_COUNT=128;
// URLs belong to a sheet, are revoked on replacement, and are never disk cached.
export class MediaSession {
  private urls=new Set<string>();
  private disposed=false;
  private printPdfWorker?:import('pdfjs-dist').PDFWorker;
  private printRasterUrls=new Map<number,string>();
  private printRasterBytes=0;
  private file: File;
  private backend: Backend;
  constructor(file: File, backend: Backend) { this.file=file; this.backend=backend; }
  dispose() {
    this.disposed=true;
    for(const url of this.urls) URL.revokeObjectURL(url);
    this.urls.clear();
    this.printRasterUrls.clear();
    this.printRasterBytes=0;
    this.printPdfWorker?.destroy();
    this.printPdfWorker=undefined;
  }
  url(blob: Blob): string {
    if(this.disposed) throw new Error('닫힌 문서입니다.');
    const url=URL.createObjectURL(blob); this.urls.add(url); return url;
  }
  release(url: string) { if(this.urls.delete(url)) URL.revokeObjectURL(url); }
  async blob(media: Media): Promise<Blob> {
    if(this.disposed) throw new Error('닫힌 문서입니다.');
    if(this.backend.mediaUrl)throw new Error('미디어는 기기 내부 전용 주소로 읽습니다.');
    if (media.compressed) {
      const bytes=await this.backend.media(media.entry);
      return new Blob([bytes as Uint8Array<ArrayBuffer>],{type:media.mime});
    }
    return localBlob(this.file,media);
  }
  async picture(media: Media, printSize?: readonly [number,number], signal?:AbortSignal): Promise<string> {
    signal?.throwIfAborted();
    if(this.disposed)throw new Error('닫힌 문서입니다.');
    if(['HEIF','JP2'].includes(media.kind)) throw new Error('이 이미지 형식은 자리 표시로 보입니다.');
    if(!['PNG','JPEG','GIF','TIFF','PDF'].includes(media.kind)) throw new Error('표시할 수 없는 이미지입니다.');
    if(this.backend.mediaUrl) {
      if(media.kind==='PDF'&&media.size>64*1024*1024)throw new Error('PDF 처리 크기 제한을 초과했습니다.');
      // Read stored PDFs in 1 MiB pieces so the native process never builds a
      // whole-file response; the bytes are assembled here, as on the web.
      if(media.kind==='PDF'&&this.backend.mediaRange&&!media.compressed&&media.size>0) {
        const bytes=new Uint8Array(media.size);
        const readRange=this.backend.mediaRange.bind(this.backend);
        const read=async(start:number)=>{
          const end=Math.min(media.size,start+MEDIA_CHUNK);
          const part=await readRange(media.entry,start,end);
          if(part.length!==end-start)throw new Error('PDF를 표시할 수 없습니다.');
          return {start,part};
        };
        const concurrent=printSize?2:1;
        for(let at=0;at<media.size;at+=concurrent*MEDIA_CHUNK) {
          const pending=[read(at)];
          if(concurrent===2&&at+MEDIA_CHUNK<media.size)pending.push(read(at+MEDIA_CHUNK));
          // Wait for the full pair even on an error, so no read outlives this picture.
          const replies=await Promise.allSettled(pending);
          signal?.throwIfAborted();
          if(this.disposed)throw new Error('닫힌 문서입니다.');
          for(const reply of replies) {
            if(reply.status==='rejected')throw reply.reason;
            bytes.set(reply.value.part,reply.value.start);
          }
        }
        // This array belongs to the request. PDF.js can transfer it to its worker.
        return this.pdf(bytes,printSize,signal).catch(()=>{throw new Error('PDF를 표시할 수 없습니다.');});
      }
      const url=this.backend.mediaUrl(media.entry);
      return media.kind==='PDF'?this.pdf(url,printSize,signal).catch(()=>{throw new Error('PDF를 표시할 수 없습니다.');}):url;
    }
    const blob=await this.blob(media);
    signal?.throwIfAborted();
    if(media.kind==='TIFF') {
      if(blob.size>64*1024*1024) throw new Error('이미지 처리 크기 제한을 초과했습니다.');
      const png=await this.backend.tiff(new Uint8Array(await blob.arrayBuffer()));
      return this.url(new Blob([png as Uint8Array<ArrayBuffer>],{type:'image/png'}));
    }
    if(media.kind==='PDF') return this.pdf(blob,printSize,signal).catch(()=>{throw new Error('PDF를 표시할 수 없습니다.');});
    return this.url(blob);
  }
  async printPicture(media:Media,printSize?:readonly [number,number],signal?:AbortSignal):Promise<string> {
    signal?.throwIfAborted();
    const cached=this.printRasterUrls.get(media.entry);
    if(cached)return cached;
    const cacheable=(media.kind==='PNG'||media.kind==='JPEG')&&!media.compressed&&
      Number.isSafeInteger(media.size)&&media.size>0&&media.size<=MEDIA_CHUNK&&
      this.printRasterUrls.size<PRINT_RASTER_COUNT&&this.printRasterBytes+media.size<=PRINT_RASTER_LIMIT;
    let url:string|undefined;
    if(cacheable&&this.backend.mediaRange) {
      // A job-local blob lets repeated placements share the same bytes and decode.
      const bytes=await this.backend.mediaRange(media.entry,0,media.size).catch(()=>null);
      signal?.throwIfAborted();
      if(bytes?.length===media.size) {
        url=this.url(new Blob([bytes as Uint8Array<ArrayBuffer>],{type:media.kind==='PNG'?'image/png':'image/jpeg'}));
      }
    }
    url??=await this.picture(media,printSize,signal);
    try {
      signal?.throwIfAborted();
      const loaded=new Image();loaded.src=url;await loaded.decode();
      signal?.throwIfAborted();
      if(this.disposed)throw new Error('닫힌 문서입니다.');
    } catch(error) {
      this.release(url);
      throw error;
    }
    if(cacheable&&this.urls.has(url)) {
      this.printRasterBytes+=media.size;
      this.printRasterUrls.set(media.entry,url);
    }
    return url;
  }
  async playable(media:Media):Promise<string> {
    if(this.disposed)throw new Error('닫힌 문서입니다.');
    return this.backend.mediaUrl?this.backend.mediaUrl(media.entry):this.url(await this.blob(media));
  }
  async openLink(url:string) {
    if(this.disposed)return;
    if(this.backend.openLink)await this.backend.openLink(url);
    else if(window.confirm('외부 브라우저에서 이 주소를 열까요?')===true) {
      window.open(url,'_blank','noopener,noreferrer');
    }
  }
  private async pdf(input: Blob|string|Uint8Array<ArrayBuffer>, printSize?: readonly [number,number], signal?:AbortSignal): Promise<string> {
    const size=typeof input==='string'?0:input instanceof Uint8Array?input.byteLength:input.size;
    if(size>64*1024*1024) throw new Error('PDF 처리 크기 제한을 초과했습니다.');
    const pdfjs=await import('pdfjs-dist');
    const worker=await import('pdfjs-dist/build/pdf.worker.min.mjs?url');
    pdfjs.GlobalWorkerOptions.workerSrc=worker.default;
    const source=typeof input==='string'?{url:input,rangeChunkSize:65536}:
      {data:input instanceof Uint8Array?input:new Uint8Array(await input.arrayBuffer())};
    signal?.throwIfAborted();
    if(this.disposed)throw new Error('닫힌 문서입니다.');
    // Print visits pictures sequentially. Each loading task releases its own
    // document, while the print session keeps the supplied worker alive.
    if(printSize&&(!this.printPdfWorker||this.printPdfWorker.destroyed))this.printPdfWorker=pdfjs.PDFWorker.create({});
    const task=pdfjs.getDocument({...source,worker:printSize?this.printPdfWorker:undefined,
      cMapUrl:new URL('cmaps/',document.baseURI).href,cMapPacked:true,
      useSystemFonts:true,disableFontFace:true,stopAtErrors:true,enableXfa:false,useWasm:false,useWorkerFetch:false,maxImageSize:16777216,canvasMaxAreaInBytes:67108864});
    try {
      let cancelLoading:(()=>void)|undefined;
      const cancelled=signal?new Promise<never>((_,reject)=>{
        cancelLoading=()=>reject(signal.reason);
        signal.addEventListener('abort',cancelLoading,{once:true});
        if(signal.aborted)cancelLoading();
      }):undefined;
      const pageRequest=task.promise.then(pdf=>{
        signal?.throwIfAborted();
        return pdf.getPage(1);
      });
      const page=cancelled?await Promise.race([pageRequest,cancelled]).finally(()=>{
        if(cancelLoading)signal?.removeEventListener('abort',cancelLoading);
      }):await pageRequest;
      signal?.throwIfAborted();
      const base=page.getViewport({scale:1});
      // Print at 300 dpi in final page points, retaining the existing allocation cap.
      const requested=printSize?Math.max(printSize[0]/base.width,printSize[1]/base.height)*300/72:2;
      const scale=Math.min(requested,4096/Math.max(base.width,base.height),Math.sqrt(16*1024*1024/(base.width*base.height)));
      const viewport=page.getViewport({scale});
      const canvas=document.createElement('canvas'); canvas.width=Math.ceil(viewport.width); canvas.height=Math.ceil(viewport.height);
      try {
        const rendering=page.render({canvas,viewport});
        const cancelRendering=()=>rendering.cancel();
        signal?.addEventListener('abort',cancelRendering,{once:true});
        try {await rendering.promise;}
        finally {signal?.removeEventListener('abort',cancelRendering);}
        signal?.throwIfAborted();
        const png=await new Promise<Blob>((resolve,reject)=>canvas.toBlob(blob=>blob?resolve(blob):reject(new Error('PDF 표시 실패')),'image/png'));
        signal?.throwIfAborted();
        return this.url(png);
      } finally {canvas.width=canvas.height=0;}
    } finally { await task.destroy(); }
  }
}



