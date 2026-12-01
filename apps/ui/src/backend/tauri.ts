import type {Backend, Info, SheetSvg, PrintPage, ObjectInfo, Unsupported, EditResult, SavePart, PdfSelection, IncomingFile} from './types.ts';

// Public, documented global bridge enabled by app.withGlobalTauri. There is no
// npm Tauri runtime in the browser bundle and no access to internal callbacks.
export interface TauriBridge {
  core: {invoke<T>(command:string,args?:Record<string,unknown>):Promise<T>; convertFileSrc(path:string,protocol:string):string};
  event: {listen(name:string,handler:()=>void,options?:{target:{kind:'Window';label:string}}):Promise<()=>void>};
}
declare global {interface Window {__TAURI__?:TauriBridge}}
export function isDesktop():boolean {return typeof window!=='undefined' && !!window.__TAURI__;}
interface Opened {token:string; revision:number; name:string; size:number; info:Info}
interface DroppedImage {name:string;mime:'image/png'|'image/jpeg';ticket:string;position?:readonly [number,number]|null}
export class TauriBackend implements Backend {
  private bridge:TauriBridge;
  private paths=new WeakMap<File,string>();
  private token:string|null=null;
  private revision=0;
  private generation=0;
  private picking=false;
  private opening:Promise<void>=Promise.resolve();
  private automaticPdfMode?:Promise<'original'|'a4'|null>;
  constructor(bridge: TauriBridge=window.__TAURI__!) {this.bridge=bridge;}
  private async invoke<T>(command:string,args:Record<string,unknown>={}):Promise<T> {
    try {return await this.bridge.core.invoke<T>(command,args);}
    catch(error) {const message=error instanceof Error?error.message:String(error);throw new Error(/[가-힣]/.test(message)?message:'문서 작업을 처리하지 못했습니다.');}
  }
  private descriptor(path:string|null):File|null {
    if(!path)return null;
    const name=path.split(/[\\/]/).at(-1) || '문서';
    const file=new File([],name);this.paths.set(file,path);return file;
  }
  async pickFile() {
    if(this.picking)return null;
    this.picking=true;
    try {return this.descriptor(await this.invoke<string|null>('desktop_pick_file'));}
    finally {this.picking=false;}
  }
  async takeFile():Promise<IncomingFile|null> {
    const pending=await this.invoke<string|DroppedImage|null>('desktop_take_path');
    if(!pending||typeof pending==='string'){
      const file=this.descriptor(pending);
      return file?{file}:null;
    }
    const bytes=await this.invoke<ArrayBuffer>('desktop_take_image',{ticket:pending.ticket});
    const position=pending.position;
    return {
      file:new File([bytes],pending.name,{type:pending.mime}),
      position:position?.length===2&&position.every(Number.isFinite)?position:undefined,
    };
  }
  onFile(ready:()=>void) {return this.bridge.event.listen('lc-path-ready',ready);}
  async onCloseRequested(ready:()=>void) {
    if(await this.autoPdf())return ()=>{};
    // A Window-targeted close listener is Tauri's handshake: the native runtime
    // prevents closing only while this listener exists, so failed/early JS does
    // not trap the window. The UI reads its latest dirty/busy state in `ready`.
    return this.bridge.event.listen('tauri://close-requested',ready,{target:{kind:'Window',label:'main'}});
  }
  closeWindow(){return this.invoke<void>('desktop_close_window');}
  async open(file:File):Promise<Info> {
    const path=this.paths.get(file);
    if(!path)throw new Error('파일 열기 버튼이나 창에 끌어다 놓기로 문서를 골라 주세요.');
    // Keep the current native token until a replacement has parsed successfully.
    // NativeService::open likewise keeps its old editor if the candidate fails.
    const generation=++this.generation;
    // Serialize native opens: executor scheduling must not let an older path
    // replace a newer document after the newer IPC response has arrived.
    const pending=this.opening.then(()=>this.invoke<Opened>('desktop_open',{path}));
    this.opening=pending.then(()=>{},()=>{});
    const opened=await pending;
    if(generation!==this.generation) {void this.invoke('desktop_close',{token:opened.token}).catch(()=>{});throw new Error('문서 작업이 종료되었습니다.');}
    this.token=opened.token;this.revision=opened.revision;
    // This is a UI descriptor, never a copy of the on-disk document. Native
    // media/save paths below prevent it from entering Blob range operations.
    Object.defineProperty(file,'size',{value:opened.size});
    // A ZIP around a document is shown and saved under the document's name.
    if(opened.name!==file.name)Object.defineProperty(file,'name',{value:opened.name});
    return opened.info;
  }
  private current():string {if(!this.token)throw new Error('열린 문서가 없습니다.');return this.token;}
  private async query<T>(method:string,n=0):Promise<T> {
    const token=this.current(),version=this.generation;
    const result=await this.invoke<T>('desktop_query',{token,method,n});
    if(version!==this.generation)throw new Error('문서 작업이 종료되었습니다.');
    return result;
  }
  info(){return this.query<Info>('info');}
  enableKeynoteMove(){return this.trialRequest<Info>('desktop_enable_keynote_move');}
  enableKeynotePlacement(id:string){return this.trialRequest<Info>('desktop_enable_keynote_placement',{id});}
  enableKeynoteResize(id:string){return this.trialRequest<Info>('desktop_enable_keynote_resize',{id});}
  enableLayoutText(){return this.trialRequest<Info>('desktop_enable_layout_text');}
  layoutText(id:string){return this.trialRequest<string>('desktop_layout_text',{id});}
  private async trialRequest<T>(command:string,args:Record<string,unknown>={}):Promise<T> {
    const token=this.current(),version=this.generation;
    const result=await this.invoke<T>(command,{...args,token});
    if(version!==this.generation||token!==this.token)throw new Error('문서 작업이 종료되었습니다.');
    return result;
  }
  sheetSvg(n:number){return this.query<SheetSvg>('sheet_svg',n);}
  printPage(n:number){return this.query<PrintPage>('print_page',n);}
  objects(n:number){return this.query<ObjectInfo[]>('objects',n);}
  unsupported(){return this.query<Unsupported[]>('unsupported');}
  async replay(ops:string):Promise<EditResult> {
    const token=this.current(),version=this.generation;
    const result=await this.invoke<EditResult&{revision:number}>('desktop_replay',{token,ops});
    if(version!==this.generation||token!==this.token)throw new Error('문서 작업이 종료되었습니다.');
    this.revision=result.revision;return result;
  }
  mediaUrl(entry:number):string {
    if(!Number.isSafeInteger(entry)||entry<0)throw new Error('미디어 번호가 올바르지 않습니다.');
    return this.bridge.core.convertFileSrc(this.current(),'lcmedia')+`/${this.revision}/${entry}`;
  }
  async mediaRange(entry:number,start:number,end:number):Promise<Uint8Array> {
    if(![entry,start,end].every(Number.isSafeInteger)||entry<0||start<0||end<=start)throw new Error('미디어 범위가 올바르지 않습니다.');
    const bytes=await this.invoke<ArrayBuffer>('desktop_media_range',{token:this.current(),revision:this.revision,entry,start,end});
    return new Uint8Array(bytes);
  }
  async saveNative(name:string):Promise<boolean> {
    return this.invoke<boolean>('desktop_save',{token:this.current(),name});
  }
  openLink(url:string){return this.invoke<void>('desktop_open_link',{url});}
  async pickPdf():Promise<PdfSelection|null> {
    const ticket=await this.invoke<string|null>('desktop_pick_pdf');
    if(ticket===null)return null;
    let settled=false;
    const cancel=ticket==='0'?undefined:()=>this.invoke<boolean>('desktop_cancel_pdf',{ticket});
    return {
      automatic:ticket==='0',
      save:async()=>{const result=await this.invoke<boolean>('desktop_print_pdf',{ticket});settled=true;return result;},
      cancel,
      discard:async()=>{
        if(!settled)await cancel?.().catch(()=>{});
      },
    };
  }
  autoPdf(){
    return this.automaticPdfMode??=this.invoke<'original'|'a4'|null>('desktop_auto_pdf').catch(error=>{
      this.automaticPdfMode=undefined;
      throw error;
    });
  }
  finishPdf(success:boolean,openFailed=false){return this.invoke<void>('desktop_finish_pdf',{success,openFailed});}
  async media(_entry:number):Promise<Uint8Array>{throw new Error('미디어는 기기 내부 전용 주소로 읽습니다.');}
  async tiff(_bytes:Uint8Array):Promise<Uint8Array>{throw new Error('이미지는 네이티브 코덱에서 변환합니다.');}
  async savePlan():Promise<SavePart[]>{throw new Error('파일은 네이티브 저장으로 처리합니다.');}
  close() {
    ++this.generation;
    const token=this.token;this.token=null;
    if(token)void this.invoke('desktop_close',{token}).catch(()=>{});
  }
}
