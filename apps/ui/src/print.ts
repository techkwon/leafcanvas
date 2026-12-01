import type { Backend, PrintPicture } from './backend/types.ts';
import { MediaSession } from './media.ts';
import { safeSvg } from './view.ts';

export type PrintMode='original'|'a4';
const SVG='http://www.w3.org/2000/svg';
const PRINT_CANCELLED=new DOMException('인쇄 준비가 취소됐습니다.','AbortError');
function scopeIds(svg:SVGSVGElement, page:number) {
  const ids=new Map<string,string>();
  for(const element of svg.querySelectorAll('[id]')) {
    const old=element.id,newId=`lc-print-${page}-${ids.size}`;
    ids.set(old,newId);element.id=newId;
  }
  for(const element of [svg,...svg.querySelectorAll('*')])for(const attribute of [...element.attributes]) {
    const reference=/^url\(#([\w-]+)\)$/.exec(attribute.value);
    if(reference&&ids.has(reference[1]))element.setAttribute(attribute.name,`url(#${ids.get(reference[1])})`);
  }
}
export function pageSize(box:readonly number[], mode:PrintMode):[number,number] {
  if(box.length!==4||box.some(n=>!Number.isFinite(n))||box[2]<0||box[3]<0)throw new Error('인쇄할 시트 경계가 올바르지 않습니다.');
  if(mode!=='original'&&mode!=='a4')throw new Error('인쇄 크기가 올바르지 않습니다.');
  return mode==='a4'?[210*72/25.4,297*72/25.4]:[Math.max(1,box[2]),Math.max(1,box[3])];
}
function canPairPdf({media}:PrintPicture) {
  return media.kind==='PDF'&&!media.compressed&&Number.isSafeInteger(media.size)&&media.size>0&&media.size<=4*1024*1024;
}
async function printMedia(svg:SVGSVGElement, pictures:PrintPicture[], session:MediaSession, secondPdf:MediaSession|undefined, scale:number, signal?:AbortSignal) {
  const draw=async({id,size,media}:PrintPicture, session:MediaSession)=>{
    signal?.throwIfAborted();
    const owner=id==='preview'?svg.querySelector('[data-lc-preview]'):svg.querySelector(`[data-lc-id="${id}"]`);
    const group=id==='preview'?owner?.parentElement:owner?.querySelector('[data-lc-status]');
    if(!group)return ()=>1;
    const [w,h]=size??[200,120];
    try {
      let printSize:readonly [number,number]|undefined;
      if(media.kind==='PDF') {
        // SVG CTMs use CSS pixels. Convert the nested PDF scale to page points.
        const matrix=(owner as SVGGraphicsElement|null)?.getCTM?.();
        const sx=matrix?Math.hypot(matrix.a,matrix.b)*72/96:scale;
        const sy=matrix?Math.hypot(matrix.c,matrix.d)*72/96:scale;
        printSize=[Math.max(1,w*sx),Math.max(1,h*sy)];
      }
      const url=await session.printPicture(media,printSize,signal);
      signal?.throwIfAborted();
      return ()=>{
        let picture=id==='preview'?owner:group.querySelector('image');
        if(!picture) {
          picture=document.createElementNS(SVG,'image');picture.setAttribute('width',String(w));picture.setAttribute('height',String(h));picture.setAttribute('preserveAspectRatio','none');
          (group.querySelector('[clip-path]')??group).append(picture);
        }
        picture.setAttribute('href',url);
        for(const text of group.querySelectorAll(':scope > text'))if(!text.textContent?.startsWith('갤러리'))text.remove();
        return 0;
      };
    } catch {
      signal?.throwIfAborted();
      return ()=>{
        const text=document.createElementNS(SVG,'text');text.setAttribute('x','4');text.setAttribute('y','18');text.setAttribute('font-size','12');text.textContent='이미지 자리 표시';group.append(text);
        return 1;
      };
    }
  };
  let unavailable=0;
  for(let index=0;index<pictures.length;index++) {
    signal?.throwIfAborted();
    const first=pictures[index],next=pictures[index+1];
    if(secondPdf&&next&&first.id!==next.id&&canPairPdf(first)&&canPairPdf(next)) {
      // Each worker owns a single document. Settle both before cancellation can dispose either.
      const pair=await Promise.allSettled([draw(first,session),draw(next,secondPdf)]);
      signal?.throwIfAborted();
      for(const result of pair) {
        if(result.status==='rejected')throw result.reason;
        unavailable+=result.value();
      }
      index++;
    } else {
      const place=await draw(first,session);
      signal?.throwIfAborted();
      unavailable+=place();
    }
  }
  return unavailable;
}
export interface PrintDocument { pages:number; unavailablePictures:number; dispose():void }
export async function preparePrint(backend:Backend,file:File,mode:PrintMode,canCancel=true,cancelSave?:()=>Promise<boolean>):Promise<PrintDocument> {
  if(document.getElementById('lc-print'))throw new Error('인쇄 작업이 진행 중입니다.');
  const root=document.createElement('div');root.id='lc-print';root.setAttribute('aria-hidden','true');
  const style=document.createElement('style');root.append(style);
  // Keep the status accessible while the editor is inert and the print tree is hidden.
  const notices=document.createElement('div');notices.className='toasts';
  const notice=document.createElement('div');notice.className='toast';notices.append(notice);
  const progress=document.createElement('span');progress.className='msg';progress.setAttribute('role','status');
  progress.textContent='인쇄할 시트를 확인하는 중…';
  notice.append(progress);
  const controller=canCancel?new AbortController():undefined;
  const signal=controller?.signal;
  let cancel:HTMLButtonElement|undefined;
  let requestCancel:(()=>void)|undefined;
  if(controller) {
    const button=document.createElement('button');button.type='button';button.className='print-cancel';
    button.textContent='준비 취소';
    requestCancel=()=>{
      controller.abort(PRINT_CANCELLED);
      button.disabled=true;
      progress.textContent='인쇄 준비를 취소하는 중…';
    };
    button.addEventListener('click',()=>requestCancel?.());
    button.addEventListener('keydown',event=>{
      if(event.key==='Escape'){event.preventDefault();event.stopPropagation();button.click();}
    });
    notice.append(button);cancel=button;
  }
  document.body.append(root,notices);
  const session=new MediaSession(file,backend);
  const secondPdf=backend.mediaUrl&&backend.mediaRange?new MediaSession(file,backend):undefined;
  const app=document.getElementById('app'),wasInert=app?.inert;
  if(app)app.inert=true;
  cancel?.focus({preventScroll:true});
  const dispose=()=>{root.remove();notices.remove();session.dispose();secondPdf?.dispose();if(app)app.inert=wasInert??false;};
  try {
    const info=await backend.info();
    signal?.throwIfAborted();
    const total=info.sheets.length;
    if(!total)throw new Error('인쇄할 시트가 없습니다.');
    progress.textContent=`인쇄 준비 중 · 0/${total}쪽`;
    let unavailablePictures=0;
    for(let n=0;n<total;n++) {
      const {sheet:data,pictures}=await backend.printPage(n);
      signal?.throwIfAborted();
      const [width,height]=pageSize(data.viewBox,mode);
      const page=document.createElement('section');page.className='lc-print-page';page.style.page=`lcSheet${n}`;
      page.style.width=`${width}pt`;page.style.height=`${height}pt`;
      style.textContent+=`@page lcSheet${n}{size:${width}pt ${height}pt;margin:0}\n`;
      const svg=safeSvg(data.svg);scopeIds(svg,n);svg.setAttribute('width',`${width}pt`);svg.setAttribute('height',`${height}pt`);svg.setAttribute('preserveAspectRatio','xMidYMid meet');
      const [x,y,w,h]=data.viewBox;svg.setAttribute('viewBox',`${x} ${y} ${Math.max(1,w)} ${Math.max(1,h)}`);
      page.append(svg);root.append(page);
      unavailablePictures+=await printMedia(svg,pictures,session,secondPdf,Math.min(width/Math.max(1,w),height/Math.max(1,h)),signal);
      signal?.throwIfAborted();
      progress.textContent=`인쇄 준비 중 · ${n+1}/${total}쪽`;
    }
    await document.fonts.ready;
    signal?.throwIfAborted();
    root.getBoundingClientRect(); // Flush layout even in a hidden export webview.
    await new Promise<void>(resolve=>setTimeout(resolve,0));
    signal?.throwIfAborted();
    if(cancel&&cancelSave){
      const button=cancel;
      button.textContent='저장 취소';
      progress.textContent='PDF 저장 중…';
      requestCancel=()=>{
        button.disabled=true;
        progress.textContent='PDF 저장 취소를 요청하는 중…';
        void cancelSave().then(accepted=>{
          progress.textContent=accepted?'PDF 저장을 취소하는 중…':'PDF 저장을 마무리하는 중…';
        },()=>{
          progress.textContent='취소 요청을 보내지 못했습니다. 다시 시도할 수 있습니다.';
          button.disabled=false;
          if(button.isConnected)button.focus({preventScroll:true});
        });
      };
    } else {
      cancel?.remove();
      progress.textContent=`인쇄 준비 완료 · ${total}쪽`;
    }
    return {pages:total,unavailablePictures,dispose};
  } catch(error) {
    dispose();signal?.throwIfAborted();throw error;
  }
}
export async function printDocument(backend:Backend,file:File,mode:PrintMode,reportUnavailable?:(count:number)=>void):Promise<boolean> {
  const selection=await backend.pickPdf?.();
  if(selection===null)return false;
  let prepared:PrintDocument|undefined;
  try {
    prepared=await preparePrint(backend,file,mode,!selection?.automatic,selection?.cancel);
    if(selection){
      if(!await selection.save())return false;
    }else{
      // afterprint lets the editor clean up when the browser releases its preview.
      await new Promise<void>((resolve,reject)=>{
        const done=()=>{window.removeEventListener('afterprint',done);resolve();};
        window.addEventListener('afterprint',done,{once:true});
        try {window.print();}catch(error){window.removeEventListener('afterprint',done);reject(error);}
      });
    }
  } catch(error) {
    if(error===PRINT_CANCELLED)return false;
    throw error;
  } finally {
    prepared?.dispose();
    await selection?.discard();
  }
  if(prepared.unavailablePictures&&!selection?.automatic)reportUnavailable?.(prepared.unavailablePictures);
  return true;
}
