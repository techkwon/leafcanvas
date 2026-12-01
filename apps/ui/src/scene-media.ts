import type { Backend, ObjectInfo, Media } from './backend/types.ts';
import { MediaSession } from './media.ts';
import { externalLink } from './view.ts';
const SVG='http://www.w3.org/2000/svg', HTML='http://www.w3.org/1999/xhtml';
export function attachMedia(svg: SVGSVGElement, objects: ObjectInfo[], file: File, backend: Backend, viewport: HTMLElement): () => void {
  const session=new MediaSession(file,backend);
  let disposed=false;
  const cleanups: (()=>void)[]=[];
  const observer=new IntersectionObserver(entries=>{
    for(const entry of entries) if(entry.isIntersecting) { const activate=activations.get(entry.target); observer.unobserve(entry.target); activate?.(); }
  },{root:viewport,rootMargin:'160px'});
  const activations=new Map<Element,()=>void>();
  for(const object of objects) {
    const owner=object.id==='preview' ? svg.querySelector('[data-lc-preview]') : svg.querySelector(`[data-lc-id="${object.id}"]`);
    if(!owner) continue;
    const group=object.id==='preview' ? owner.parentElement! : owner.querySelector('[data-lc-status]');
    if(!group) continue;
    const [width,height]=object.size??[200,120];
    let picture=object.id==='preview'?owner as SVGImageElement:group.querySelector('image');
    let revision=0;
    let currentUrl: string | null=null;
    function notice(text:string) {
      const node=document.createElementNS(SVG,'text'); node.textContent=text;
      node.setAttribute('x','4'); node.setAttribute('y','18'); node.setAttribute('font-size','12');
      node.setAttribute('fill','#6b4d30'); group!.append(node);
    }
    async function show(media: Media) {
      const version=++revision;
      try {
        const url=await session.picture(media);
        if(disposed || version!==revision) { session.release(url); return; }
        if(currentUrl) session.release(currentUrl); currentUrl=url;
        if(!picture) {
          picture=document.createElementNS(SVG,'image'); picture.setAttribute('width',String(width)); picture.setAttribute('height',String(height)); picture.setAttribute('preserveAspectRatio','none');
          // Reuse the renderer's mask group when the original is a placeholder.
          (group!.querySelector('[clip-path]')??group!).append(picture);
        }
        picture.setAttribute('href',url);
        for(const text of group!.querySelectorAll(':scope > text')) if(!text.textContent?.startsWith('갤러리')) text.remove();
      } catch(error) { if(!disposed && version===revision) notice(error instanceof Error?error.message:'이미지 표시 실패'); }
    }
    function controls(y:number, rowHeight=48): HTMLDivElement {
      const foreign=document.createElementNS(SVG,'foreignObject'); foreign.setAttribute('width',String(Math.max(width,180))); foreign.setAttribute('height',String(rowHeight)); foreign.setAttribute('y',String(y));
      const row=document.createElementNS(HTML,'div') as HTMLDivElement; row.className='media-controls'; foreign.append(row); group!.append(foreign); return row;
    }
    function activate() {
      if(object.playable && object.source?.mime.startsWith('image/')) {
        // A moving picture plays by itself as an ordinary image; it needs no player.
        void show(object.source);
      } else if(object.playable && object.source) {
        if(object.poster) void show(object.poster);
        const media=object.source;
        const audio=media.mime.startsWith('audio/');
        const player=document.createElementNS(HTML, audio?'audio':'video') as HTMLMediaElement;
        player.preload='none';
        if(audio) {
          // A sound object is a round button of the object's own size, as in the original app.
          const side=Math.max(24,Math.min(width||48,height||48));
          const foreign=document.createElementNS(SVG,'foreignObject'); foreign.setAttribute('width',String(side)); foreign.setAttribute('height',String(side));
          const button=document.createElementNS(HTML,'button') as HTMLButtonElement; button.type='button'; button.className='audio-button'; button.setAttribute('aria-label','소리 재생'); button.setAttribute('aria-pressed','false');
          button.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M4 9v6h4l5 4V5L8 9H4z"/><path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M16 9.2a4 4 0 0 1 0 5.6M18.4 6.8a7.4 7.4 0 0 1 0 10.4"/></svg>';
          button.onclick=()=>{ if(player.paused) void player.play().catch(()=>notice('미디어를 재생할 수 없습니다.')); else player.pause(); };
          player.onplay=()=>button.setAttribute('aria-pressed','true'); player.onpause=player.onended=()=>button.setAttribute('aria-pressed','false');
          for(const label of group!.querySelectorAll(':scope > text')) label.remove();
          foreign.append(button,player); group!.append(foreign);
        } else {
          const row=controls(0);
          player.controls=true; player.style.width=`${Math.max(width,180)}px`; player.style.height=`${Math.max(height,48)}px`;
          row.append(player);
        }
        void session.playable(media).then(url=>{ if(!disposed) player.src=url; else session.release(url); }).catch(()=>notice('미디어를 재생할 수 없습니다.'));
        cleanups.push(()=>{player.pause();player.removeAttribute('src');player.load();});
      } else if(object.webUrl) {
        if(object.poster) void show(object.poster);
        // Keep the poster visible: a slim bar along its lower edge holds the link actions.
        const row=controls(Math.max(0,height-26),26); row.classList.add('web');
        const url=externalLink(object.webUrl);
        const address=document.createElementNS(HTML,'span'); address.textContent=object.webUrl; row.append(address);
        const copy=document.createElementNS(HTML,'button'); copy.textContent='주소 복사'; copy.onclick=()=>{void navigator.clipboard.writeText(object.webUrl!).then(()=>copy.textContent='복사됨').catch(()=>copy.textContent='주소를 선택해 복사');}; row.append(copy);
        if(url) {
          const button=document.createElementNS(HTML,'button') as HTMLButtonElement;
          button.textContent='링크 열기';
          button.onclick=()=>{
            button.disabled=true;
            void session.openLink(url)
              .catch(()=>{if(!disposed)notice('기본 브라우저를 열지 못했습니다.');})
              .finally(()=>{button.disabled=false;});
          };
          row.append(button);
        }
      } else if(object.source) {
        void show(object.source);
        if(object.gallery && object.gallery.length>1) {
          let index=0; const row=controls(Math.max(20,height-48));
          const label=document.createElementNS(HTML,'span'); label.textContent=`1 / ${object.gallery.length}`;
          for(const [text,delta] of [['이전',-1],['다음',1]] as const) {
            const button=document.createElementNS(HTML,'button'); button.textContent=text;
            button.onclick=()=>{index=(index+delta+object.gallery!.length)%object.gallery!.length;label.textContent=`${index+1} / ${object.gallery!.length}`;void show(object.gallery![index]);}; row.append(button);
          }
          row.append(label);
        }
      }
    }
    activations.set(owner,activate); observer.observe(owner);
  }
  return ()=>{disposed=true;observer.disconnect();for(const cleanup of cleanups) cleanup();session.dispose();};
}


