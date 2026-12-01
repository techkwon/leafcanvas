import { render } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { FolderOpen, Leaf, Minus, Plus, Maximize, Info as InfoIcon, X, FileText, Printer, ListChecks, Keyboard, ShieldCheck, Pencil as PenLine, FileDown, CircleAlert, CircleCheck, Lock, Shapes } from './icons.tsx';
import { createBackend } from './backend/bootstrap.ts';
import { isDesktop } from './backend/tauri.ts';
import type { Backend, Info, Unsupported, SheetSvg, ObjectInfo, IncomingFile } from './backend/types.ts';
import { canvasPoint, fitView, openView, zoomAt, safeSvg, type View } from './view.ts';
import { loadEditor, useEditor } from './editor-state.ts';
import { browserOpenPicker } from './browser-files.ts';
import type { PrintMode } from './print.ts';
import './style.css';

// Pages and Keynote documents are view-only (decided 2026-11-30). The entry
// points of their experimental edits stay hidden while this is false.
const EDIT_TRIALS: boolean = false;

type PendingChange =
  | {kind:'open';fileName:string;proceed:()=>void}
  | {kind:'sheet'|'close';proceed:()=>void};

interface DropPosition { x:number; y:number }
type Review = {status:'ready';items:Unsupported[]} | {status:'loading'|'failed'};
type SheetData = {
  sheet: SheetSvg;
  svg: SVGSVGElement;
  objects: ObjectInfo[];
  attachMedia: typeof import('./scene-media.ts').attachMedia;
};

function restoreAppFocus(focused:Element|null) {
  if(focused instanceof HTMLElement&&focused.closest('#app'))requestAnimationFrame(()=>{
    if(document.activeElement===document.body&&focused.isConnected)focused.focus({preventScroll:true});
  });
}

function App() {
  const [backend] = useState<{current: Backend}>(() => ({current: createBackend()}));
  const generation=useRef(0), sheetRequest=useRef(0), reviewRequest=useRef(0);
  const viewport=useRef<HTMLDivElement>(null), stage=useRef<HTMLDivElement>(null), picker=useRef<HTMLInputElement>(null);
  const [file,setFile]=useState<File|null>(null),[info,setInfo]=useState<Info|null>(null),[sheet,setSheet]=useState(0);
  const [data,setData]=useState<SheetData|null>(null),[review,setReview]=useState<Review>({status:'ready',items:[]});
  const [sheetFailure,setSheetFailure]=useState<'open'|'refresh'|null>(null);
  const unsupported=review.status==='ready'?review.items:[];
  const [view,setView]=useState<View>({x:0,y:0,scale:1}),[error,setError]=useState(''),[busy,setBusy]=useState(false),[about,setAbout]=useState(false),[keys,setKeys]=useState(false),[panel,setPanel]=useState(false),[drag,setDrag]=useState(false);
  const nativeDropView=useRef({view,svg:data?.svg??null});
  nativeDropView.current={view,svg:data?.svg??null};
  const pointers=useRef(new Map<number,{x:number;y:number}>());
  const pendingJump=useRef<string|null>(null);
  const [printMode,setPrintMode]=useState<PrintMode>('a4');
  const [printing,setPrinting]=useState(false);
  const [printNotice,setPrintNotice]=useState('');
  const printActive=useRef(false);
  const [picking,setPicking]=useState(false);
  const pickActive=useRef(false);
  const resumeNativeOpen=useRef<()=>void>(()=>{});
  const [pendingChange,setPendingChange]=useState<PendingChange|null>(null);
  const modalOpen=about||keys||pendingChange!==null;
  const receiveFile=useRef<(file:File,position?:DropPosition)=>void>(()=>{});
  const receiveClose=useRef<()=>void>(()=>{});
  const saveDocument=useRef<{run:()=>Promise<void>;blocked:boolean}|null>(null);
  const openActive=useRef(false);
  const [switchingSheet,setSwitchingSheet]=useState(false);
  const sheetSwitchActive=useRef(false);
  const moveActivation=useRef(false);
  const [activatingMove,setActivatingMove]=useState(false);
  async function print(fileToPrint=file,mode:PrintMode=printMode) {
    if(!fileToPrint||moveActivation.current||sheetSwitchActive.current||printActive.current||editing.isWorking())throw new Error('진행 중인 작업이 끝난 뒤 인쇄해 주세요.');
    if(editing.hasPendingDraft()){setError('입력 중인 내용을 먼저 반영하거나 취소한 뒤 인쇄해 주세요.');return;}
    const focused=document.activeElement;
    printActive.current=true;setPrinting(true);setError('');setPrintNotice('');
    try {
      const {printDocument}=await import('./print.ts').catch(()=>{throw new Error('인쇄 기능을 불러오지 못했습니다.');});
      let unavailable=0;
      const completed=await printDocument(backend.current,fileToPrint,mode,count=>{unavailable=count;});
      if(completed){
        const details:string[]=[];
        if(unavailable)details.push(`그림 ${unavailable}곳에 표시 제한이 있습니다.`);
        if(fileToPrint===file&&info?.hasFormulaResults)details.push('수식 결과는 기존 저장값입니다.');
        if(details.length)setPrintNotice((isDesktop()?'PDF를 저장했습니다. ':'인쇄용 화면의 ')+details.join(' '));
      }
    }
    finally {
      printActive.current=false;setPrinting(false);
      restoreAppFocus(focused);
    }
  }
  function reportPrintError(error:unknown) {
    setError(isDesktop()&&error instanceof Error?error.message:'인쇄 또는 PDF 저장을 완료하지 못했습니다.');
  }
  async function load(n:number,version:number,fit=true) {
    const request=++sheetRequest.current;
    const [sheetData,objects,{attachMedia}]=await Promise.all([
      backend.current.sheetSvg(n),backend.current.objects(n),
      import('./scene-media.ts').catch(()=>{throw new Error('시트 표시 기능을 불러오지 못했습니다.');}),
    ]);
    if(version!==generation.current || request!==sheetRequest.current) return;
    const svg=safeSvg(sheetData.svg);
    setSheet(n);setData({sheet:sheetData,svg,objects,attachMedia});
    setSheetFailure(null);
    const port=viewport.current;
    if(port&&fit) setView(openView(sheetData.viewBox,port.clientWidth,port.clientHeight));
  }
  function prepareReview() {
    setReview({status:'loading'});
    return ++reviewRequest.current;
  }
  async function loadReview(request=prepareReview()) {
    if(request!==reviewRequest.current)return;
    try {
      const items=await backend.current.unsupported();
      if(request===reviewRequest.current)setReview({status:'ready',items});
    } catch {
      if(request===reviewRequest.current)setReview({status:'failed'});
    }
  }
  async function open(picked:File) {
    if(moveActivation.current){setError('이동 시험 준비가 끝난 뒤 파일을 열어 주세요.');return;}
    if(printActive.current){setError('인쇄가 끝난 뒤 파일을 열어 주세요.');return;}
    if(openActive.current)return;
    openActive.current=true;
    const version=++generation.current;
    pendingJump.current=null;
    pointers.current.clear();
    setBusy(true);setError('');
    performance.clearMarks('lc-first-sheet'); performance.clearMeasures('lc-open-first-sheet'); performance.mark('lc-open-start');
    let reviewTicket:number|undefined;
    try {
      const automaticMode=backend.current.autoPdf?await backend.current.autoPdf():null;
      if(version!==generation.current)return;
      if(!automaticMode)await loadEditor();
      if(version!==generation.current)return;
      const value=await backend.current.open(picked);
      if(version!==generation.current) return;
      const file=backend.current.documentFile?.()??picked;
      if(!value.sheets.length)setError('표시할 시트가 없습니다.');
      if(automaticMode) {
        try {
          await print(file,automaticMode);
          if(version===generation.current)await backend.current.finishPdf?.(true);
        } catch {
          if(version===generation.current)await backend.current.finishPdf?.(false);
        }
        return;
      }
      setData(null);setSheetFailure(null);setFile(file);setInfo(value);setSheet(0);setPrintNotice('');
      reviewTicket=prepareReview();
      if(value.sheets.length){
        try {await load(0,version);}
        catch {if(version===generation.current)setSheetFailure('open');}
      }
      void loadReview(reviewTicket);
    } catch(e) {
      if(version!==generation.current)return;
      if(reviewTicket===reviewRequest.current)setReview({status:'failed'});
      setError(e instanceof Error?e.message:'파일을 열지 못했습니다.');
      if(await backend.current.autoPdf?.().catch(()=>null)&&version===generation.current)await backend.current.finishPdf?.(false,true);
    }
    finally {
      openActive.current=false;
      if(version===generation.current)setBusy(false);
    }
  }
  async function choose() {
    if(pickActive.current||openActive.current||moveActivation.current||sheetSwitchActive.current||printActive.current||editing.isWorking())return;
    const current=backend.current;
    const pickFile=current.pickFile?.bind(current)??browserOpenPicker();
    if(!pickFile){picker.current?.click();return;}
    const focused=document.activeElement;
    pickActive.current=true;setPicking(true);setError('');
    let selected:File|null=null;
    let useFileInput=false;
    try {
      selected=await pickFile();
    } catch(e) {
      if(!current.pickFile&&e instanceof DOMException&&e.name==='SecurityError')useFileInput=true;
      else setError(e instanceof Error?e.message:'파일을 열지 못했습니다.');
    }
    finally {
      pickActive.current=false;setPicking(false);
      if(!selected)restoreAppFocus(focused);
    }
    if(useFileInput)picker.current?.click();
    else if(selected)receiveFile.current(selected);
    resumeNativeOpen.current();
  }
  useEffect(()=>{
    const current=backend.current;if(!current.takeFile||!current.onFile)return;
    let disposed=false,unlisten:(()=>void)|undefined;
    type Target={version:number;sheetRevision:number;canvas:SVGSVGElement|null;view:View;bounds?:DOMRect;ratio:number};
    let reading=false, requested:Target|null=null;
    let next:{incoming:IncomingFile;target:Target}|null=null;
    async function drain() {
      if(reading||pickActive.current||disposed)return;
      reading=true;
      try {
        while(requested&&!disposed&&!pickActive.current){
          const target=requested;
          requested=null;
          try {
            const incoming=await current.takeFile!();
            if(incoming)next={incoming,target};
          } catch(error) {
            next=null;
            if(!disposed&&!requested&&target.version===generation.current){
              setError(error instanceof Error?error.message:'받은 파일을 열지 못했습니다.');
            }
          }
        }
        if(next&&!disposed&&!pickActive.current){
          const {incoming,target}=next;
          next=null;
          if(target.version!==generation.current)return;
          if(incoming.position&&(target.sheetRevision!==sheetRequest.current||target.canvas!==nativeDropView.current.svg||
            (target.canvas!==null&&target.canvas!==stage.current?.firstElementChild))){
            setError('시트가 바뀌었습니다. 그림을 다시 놓아 주세요.');
            return;
          }
          const position=incoming.position&&canvasPoint(
            target.bounds,target.view,incoming.position[0]/target.ratio,incoming.position[1]/target.ratio,
          );
          receiveFile.current(incoming.file,position);
        }
      } finally {reading=false;}
    }
    const ready=()=>{
      const {view,svg}=nativeDropView.current;
      // A sheet request can start before its SVG replaces the visible canvas.
      const canvas=svg&&stage.current?.firstElementChild===svg?svg:null;
      requested={version:generation.current,sheetRevision:sheetRequest.current,canvas,view,
        bounds:canvas?viewport.current?.getBoundingClientRect():undefined,ratio:devicePixelRatio};
      void drain();
    };
    resumeNativeOpen.current=()=>{void drain();};
    void current.onFile(ready).then(stop=>{if(disposed)stop();else {unlisten=stop;ready();}}).catch(()=>setError('파일 알림을 시작하지 못했습니다.'));
    return ()=>{disposed=true;resumeNativeOpen.current=()=>{};unlisten?.();};
  },[]);
  useEffect(()=>{
    const current=backend.current;
    if(!current.onCloseRequested||!current.closeWindow)return;
    let disposed=false,unlisten:(()=>void)|undefined;
    void current.onCloseRequested(()=>{if(!disposed)receiveClose.current();}).then(stop=>{
      if(disposed)stop();else unlisten=stop;
    }).catch(()=>{if(!disposed)setError('창 닫기 확인을 준비하지 못했습니다.');});
    return ()=>{disposed=true;unlisten?.();};
  },[]);
  function jump(id:string) {
    const element=stage.current?.querySelector(`[data-lc-id="${id}"]`);
    if(!element || !viewport.current) return false;
    const box=element.getBoundingClientRect(),port=viewport.current.getBoundingClientRect();
    setView(v=>({...v,x:v.x+port.x+port.width/2-box.x-box.width/2,y:v.y+port.y+port.height/2-box.y-box.height/2}));
    element.classList.add('jump-highlight'); setTimeout(()=>element.classList.remove('jump-highlight'),1800); return true;
  }
  async function locate(item:Unsupported) {
    const version=generation.current;
    if(data&&jump(item.objectId)) return;
    const target=item.sheetId?info?.sheets.findIndex(s=>s.id===item.sheetId):-1;
    try {
      if(target!==undefined && target>=0) {pendingJump.current=item.objectId;await load(target,version);return;}
      for(let n=0;n<(info?.sheets.length??0);n++) {
        const objects=await backend.current.objects(n);
        if(version!==generation.current)return;
        if(objects.some(o=>o.id===item.objectId)) {pendingJump.current=item.objectId;await load(n,version);return;}
      }
      setError('이 요소의 위치는 해석되지 않았습니다.');
    } catch {if(version===generation.current){pendingJump.current=null;setError('요소 위치를 찾지 못했습니다.');}}
  }
  useEffect(()=>{
    if(!data || !stage.current || !file || !viewport.current) { stage.current?.replaceChildren(); return; }
    const {svg}=data;
    stage.current.replaceChildren(svg);
    const [x,y,width,height]=data.sheet.viewBox;
    svg.setAttribute('width',String(width));svg.setAttribute('height',String(height));svg.style.display='block';
    const cleanup=data.attachMedia(svg,data.objects,file,backend.current,viewport.current);
    if(pendingJump.current) {jump(pendingJump.current);pendingJump.current=null;}
    if(!performance.getEntriesByName('lc-first-sheet').length) {
      performance.mark('lc-first-sheet');
      if(performance.getEntriesByName('lc-open-start').length) performance.measure('lc-open-first-sheet','lc-open-start','lc-first-sheet');
    }
    return cleanup;
  },[data,file]);
  useEffect(()=>()=>{generation.current++;reviewRequest.current++;backend.current.close();},[]);
  const editing=useEditor({backend:backend.current,file,info,sheet,data,stage,viewport,view,refresh,error:setError,blocked:busy||printing||switchingSheet||activatingMove||sheetFailure==='open',previewStale:sheetFailure==='refresh'});
  saveDocument.current=file?{run:editing.save,blocked:modalOpen||editing.confirming}:null;
  const [resizeChoice,setResizeChoice]=useState('');
  const eligibleImages=data?.objects.filter(o=>info?.keynoteResizeTargets?.includes(o.id)&&o.size?.every(v=>Number.isFinite(v)&&v>0))??[];
  const chosenImage=eligibleImages.find(o=>o.id===resizeChoice)??eligibleImages[0];
  const [placementChoice,setPlacementChoice]=useState('');
  const placementImages=data?.objects.filter(o=>info?.keynotePlacementTargets?.includes(o.id))??[];
  const placementImage=placementImages.find(o=>o.id===placementChoice)??placementImages[0];
  async function startTrial(mode:'move'|'text'|'resize'|'placement') {
    if(!file||!info||!data||info.savedPreviewOnly||info.layoutTextEnabled||info.keynoteMoveEnabled||info.keynoteResizeTarget||info.keynotePlacementTarget)return;
    if(mode==='text'&&!info.layoutTextTargets?.length)return;
    if(mode==='move'&&(info.kind!=='Presentation'||!info.keynoteMoveAvailable))return;
    if(mode==='placement'&&(info.kind!=='Presentation'||!placementImage))return;
    if(mode==='resize'&&(info.kind!=='Presentation'||!chosenImage))return;
    if(moveActivation.current||openActive.current||sheetSwitchActive.current||printActive.current||editing.isWorking()||pendingChange)return;
    if(editing.hasChanges()){setError('현재 변경을 저장하거나 취소한 뒤 편집 시험을 시작해 주세요.');return;}
    const version=generation.current,currentSheet=info.sheets[sheet]?.id;
    moveActivation.current=true;setActivatingMove(true);setError('');
    pointers.current.clear();editing.cancel();
    try {
      const enabled=mode==='placement'?await backend.current.enableKeynotePlacement(placementImage.id):mode==='resize'?await backend.current.enableKeynoteResize(chosenImage.id):
        mode==='text'?await backend.current.enableLayoutText():await backend.current.enableKeynoteMove();
      if(version!==generation.current)return;
      if(mode==='placement'?enabled.keynotePlacementTarget!==placementImage.id:mode==='resize'?enabled.keynoteResizeTarget!==chosenImage.id:mode==='text'?enabled.layoutTextEnabled!==true:enabled.kind!=='Presentation'||enabled.keynoteMoveEnabled!==true)throw new Error('이 문서의 편집 시험을 시작하지 못했습니다.');
      pendingJump.current=null;
      const next=Math.max(0,enabled.sheets.findIndex(item=>item.id===currentSheet));
      await refresh(enabled,next,true);
    } catch(error) {
      if(version===generation.current)setError(error instanceof Error?error.message:'편집 시험을 시작하지 못했습니다.');
    } finally {
      moveActivation.current=false;
      if(version===generation.current)setActivatingMove(false);
    }
  }
  receiveFile.current=(nextFile,position)=>{
    if(modalOpen)return;
    if(pickActive.current||moveActivation.current||openActive.current||sheetSwitchActive.current||printActive.current||editing.isWorking()){
      setError('진행 중인 작업이 끝난 뒤 파일을 열어 주세요.');
      return;
    }
    if(nextFile.type.startsWith('image/')||/\.(png|jpe?g)$/i.test(nextFile.name)){
      if(!info){setError('학습지를 먼저 열고 그림을 넣어 주세요.');return;}
      if(info.readOnly||info.kind!=='Spreadsheet'){setError('읽기 전용 문서에는 그림을 넣을 수 없습니다.');return;}
      void editing.image(nextFile,position?.x,position?.y);
      return;
    }
    const proceed=()=>{void open(nextFile);};
    if(editing.hasChanges())setPendingChange({kind:'open',fileName:nextFile.name,proceed});
    else proceed();
  };
  receiveClose.current=()=>{
    if(pendingChange)return;
    if(moveActivation.current||openActive.current||sheetSwitchActive.current||printActive.current||editing.isWorking()){
      setError('진행 중인 작업이 끝난 뒤 창을 닫아 주세요.');
      return;
    }
    const proceed=()=>{void backend.current.closeWindow?.().catch(()=>setError('창을 닫지 못했습니다.'));};
    if(editing.hasChanges()){
      setAbout(false);setKeys(false);
      setPendingChange({kind:'close',proceed});
    } else proceed();
  };
  function changeSheet(action:()=>Promise<void>) {
    if(busy||moveActivation.current||sheetSwitchActive.current||printActive.current||editing.isWorking()||pendingChange)return;
    const proceed=()=>{
      sheetSwitchActive.current=true;
      setSwitchingSheet(true);
      void action().finally(()=>{
        sheetSwitchActive.current=false;
        setSwitchingSheet(false);
      });
    };
    if(editing.hasPendingDraft())setPendingChange({kind:'sheet',proceed});
    else proceed();
  }
  function selectSheet(next:number,focus=false) {
    if(next===sheet&&data)return;
    changeSheet(async()=>{
      const version=generation.current;
      setError('');
      try {
        await load(next,version);
        if(focus&&version===generation.current)document.querySelectorAll<HTMLButtonElement>('.sheets [role=tab]')[next]?.focus();
      } catch {
        if(version!==generation.current)return;
        if(data)setError('시트를 열지 못했습니다.');
        else if(!sheetFailure)setSheetFailure('open');
      }
    });
  }
  useEffect(()=>{
    if(!editing.dirty||isDesktop())return;
    const protect=(event:BeforeUnloadEvent)=>{
      event.preventDefault();
      event.returnValue='';
    };
    window.addEventListener('beforeunload',protect);
    return ()=>window.removeEventListener('beforeunload',protect);
  },[editing.dirty]);
  useEffect(()=>{
    const shortcut=(event:KeyboardEvent)=>{
      const typing=(event.target as Element|null)?.closest?.('input,textarea,select,[contenteditable=true]');
      const command=event.ctrlKey||event.metaKey;
      const key=event.key.toLowerCase();
      const composing=event.isComposing||editing.isComposing();
      if(event.key==='Escape'&&!event.isComposing&&(modalOpen||!composing)){
        setAbout(false);setKeys(false);setPendingChange(null);return;
      }
      if(composing){
        if(command&&!event.altKey&&(key==='o'||key==='p'||key==='s'))event.preventDefault();
        return;
      }
      const save=saveDocument.current;
      if(save&&!event.defaultPrevented&&command&&!event.altKey&&!event.shiftKey&&key==='s'){
        event.preventDefault();
        if(!save.blocked&&!event.repeat)void save.run();
        return;
      }
      if(modalOpen)return;
      if(event.key==='?'&&!typing){event.preventDefault();setKeys(true);}
      if(command&&key==='o'){event.preventDefault();if(!busy&&!printing&&!editing.working&&!moveActivation.current)void choose();}
      if(command&&key==='p'&&file){event.preventDefault();if(!busy&&!printing&&!editing.working&&!moveActivation.current)void print().catch(reportPrintError);}};
    window.addEventListener('keydown',shortcut);return ()=>window.removeEventListener('keydown',shortcut);
  },[file,printMode,printing,busy,editing.working,editing.draftDirty,modalOpen]);
  useEffect(()=>{
    if(!about&&!keys&&!pendingChange)return;
    setDrag(false);
    const previous=document.activeElement as HTMLElement|null;
    const dialog=document.querySelector<HTMLElement>('.modal-backdrop [role=dialog]');
    if(!dialog)return;
    const background=[...document.querySelectorAll<HTMLElement>('.app > :not(.modal-backdrop)')];
    background.forEach(element=>element.inert=true);
    dialog.querySelector<HTMLButtonElement>('button')?.focus();
    const trap=(event:KeyboardEvent)=>{
      if(event.key!=='Tab')return;
      const controls=[...dialog.querySelectorAll<HTMLElement>('button:not(:disabled),a[href],input,select,textarea,[tabindex="0"]')];
      const first=controls[0],last=controls.at(-1);
      if(event.shiftKey&&document.activeElement===first){event.preventDefault();last?.focus();}
      else if(!event.shiftKey&&document.activeElement===last){event.preventDefault();first?.focus();}
    };
    document.addEventListener('keydown',trap);
    return ()=>{background.forEach(element=>element.inert=false);document.removeEventListener('keydown',trap);previous?.focus();};
  },[about,keys,pendingChange]);
  function zoom(factor:number) {const p=viewport.current;if(p)setView(v=>zoomAt(v,factor,p.clientWidth/2,p.clientHeight/2));}
  function fit() {const p=viewport.current;if(p&&data)setView(fitView(data.sheet.viewBox,p.clientWidth,p.clientHeight));}
  function drop(event:DragEvent) {
    event.preventDefault();
    setDrag(false);
    const transfer=event.dataTransfer;
    if(!transfer)return;
    const dropped=transfer.files[0];
    if(!dropped)return;
    const position=canvasPoint(viewport.current?.getBoundingClientRect(),view,event.clientX,event.clientY);
    receiveFile.current(dropped,position);
  }
  function move(event:PointerEvent) {
    const points=pointers.current,old=points.get(event.pointerId);if(!old)return;
    const before=[...points.values()];points.set(event.pointerId,{x:event.clientX,y:event.clientY});
    const after=[...points.values()];
    if(before.length===1)setView(v=>({...v,x:v.x+event.clientX-old.x,y:v.y+event.clientY-old.y}));
    else if(before.length===2 && viewport.current) {
      const dist=(p:{x:number;y:number}[])=>Math.hypot(p[0].x-p[1].x,p[0].y-p[1].y);
      const port=viewport.current.getBoundingClientRect();
      const center={x:(after[0].x+after[1].x)/2-port.x,y:(after[0].y+after[1].y)/2-port.y};
      const dx=(after[0].x+after[1].x-before[0].x-before[1].x)/2,dy=(after[0].y+after[1].y-before[0].y-before[1].y)/2;
      if(dist(before)>0)setView(v=>zoomAt({...v,x:v.x+dx,y:v.y+dy},dist(after)/dist(before),center.x,center.y));
    }
  }
  async function refresh(value:Info,next=sheet,fit=false) {
    const version=generation.current;
    const reviewTicket=prepareReview();
    setInfo(value);
    try {
      if(value.sheets.length){
        await load(next,version,fit);
        return version===generation.current;
      }
      setData(null);setSheet(0);setSheetFailure(null);setError('표시할 문서 화면이 없습니다.');
      return false;
    } catch {
      if(version===generation.current){
        pendingJump.current=null;
        pointers.current.clear();
        setData(null);setSheet(next);setSheetFailure('refresh');
      }
      return false;
    } finally {
      if(version===generation.current)void loadReview(reviewTicket);
    }
  }
  const box=data?.sheet.viewBox??[0,0,1,1];
  const keynoteMove=info?.kind==='Presentation'&&info.keynoteMoveEnabled===true;
  const savedPreview=info?.savedPreviewOnly===true;
  const textTrial=!savedPreview&&info?.layoutTextEnabled===true;
  const placementTrial=!savedPreview&&!!info?.keynotePlacementTarget;
  const resizeTrial=!savedPreview&&!!info?.keynoteResizeTarget;
  const showImageTrials=info?.kind==='Presentation'&&!savedPreview&&!placementTrial&&!resizeTrial&&!textTrial&&!keynoteMove&&!!(placementImage||chosenImage);
  const readOnly=!!info&&(savedPreview||(!placementTrial&&!resizeTrial&&!textTrial&&(info.readOnly||(!keynoteMove&&info.kind!=='Spreadsheet'))));
  const pageLabel=savedPreview?'미리보기':info?.primarySlides?'슬라이드':'시트';
  const viewLabel=savedPreview?'저장된 미리보기 · 읽기 전용':
    placementTrial?'그림 배치 시험':resizeTrial?'그림 크기 시험':textTrial?'글 편집 시험':keynoteMove?'추정 보기 · 이동 시험':info?.estimated?'추정 보기 · 읽기 전용':null;
  const groups=new Map<string,Unsupported[]>();
  for(const u of unsupported){const key=reason(u.reason);const items=groups.get(key);if(items)items.push(u);else groups.set(key,[u]);}
  const discardCopy=pendingChange&&{
    open:{title:'저장하지 않은 변경이 있어요',body:'다른 파일을 열면 현재 변경이 사라져요. 편집본을 먼저 저장할 수 있어요.',action:'변경을 버리고 열기'},
    sheet:{title:'입력 중인 내용이 있어요',body:'시트를 이동하면 아직 반영하지 않은 입력이 사라져요.',action:'입력을 버리고 이동'},
    close:{title:'저장하지 않은 변경이 있어요',body:'창을 닫으면 현재 변경이 사라져요. 편집본을 먼저 저장할 수 있어요.',action:'변경을 버리고 닫기'},
  }[pendingChange.kind];
  const choosingDisabled=picking||busy||printing||switchingSheet||editing.working||activatingMove;
  const trialDisabled=!data||busy||printing||switchingSheet||editing.working||activatingMove;
  return <div class="app" onDragOver={e=>{e.preventDefault();if(!modalOpen&&e.dataTransfer?.types.includes('Files'))setDrag(true);}} onDragLeave={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))setDrag(false);}} onDrop={drop}>
    <header class={showImageTrials?'appbar appbar-with-image-trials':'appbar'}>
      <div class="brand"><span class="brand-mark"><Leaf size={26}/></span><strong>leafcanvas</strong></div>
      {file?<div class="doc-title"><FileText size={18}/><span class="filename" title={file.name}>{file.name}</span>{viewLabel?<span class="estimated">{viewLabel}</span>:readOnly?<span class="badge neutral"><Lock size={18}/>읽기 전용</span>:null}{info?.hasFormulaResults&&<span class="badge neutral formula-results" title="수식 결과는 파일에 저장된 값입니다.">수식 저장값</span>}{editing.dirty&&<span class="badge warn">저장 전</span>}</div>:<span class="privacy"><ShieldCheck size={18}/>기기 안에서 여는 학습지</span>}
      <div class="actions">
        <button class="ghost" disabled={choosingDisabled} aria-busy={picking} onClick={()=>void choose()} title="파일 열기 (Ctrl+O)"><FolderOpen size={18}/><span class="label">파일 열기</span></button>
        {EDIT_TRIALS&&!placementTrial&&!resizeTrial&&!!info?.layoutTextTargets?.length&&!savedPreview&&!textTrial&&!keynoteMove&&<button class="ghost" disabled={trialDisabled} onClick={()=>void startTrial('text')}><PenLine size={18}/><span class="label">글 편집 시험</span></button>}
        {EDIT_TRIALS&&!savedPreview&&!placementTrial&&!resizeTrial&&!textTrial&&info?.kind==='Presentation'&&info.keynoteMoveAvailable===true&&!info.keynoteMoveEnabled&&<button class="ghost" disabled={trialDisabled} onClick={()=>void startTrial('move')} title="허용된 주 슬라이드 객체의 이동을 시험하고 새 .key 사본으로 저장합니다. 실제 앱 재열기는 확인 대기입니다."><Shapes size={18}/><span class="label">{activatingMove?'편집 시험 준비 중…':'이동 시험 시작'}</span></button>}
        {info&&<div class="print-group"><button disabled={printing||busy||editing.working||activatingMove} onClick={()=>void print().catch(reportPrintError)} title="인쇄 · PDF로 저장 (Ctrl+P)"><Printer size={18}/><span class="label">{isDesktop()?(printing?'PDF 저장 중…':'PDF로 저장'):(printing?'인쇄 준비 중…':'인쇄 · PDF')}</span></button><select aria-label="인쇄 크기" disabled={printing||busy||editing.working||activatingMove} value={printMode} onChange={e=>setPrintMode(e.currentTarget.value as PrintMode)}><option value="a4">A4에 맞춤</option><option value="original">원래 크기</option></select></div>}
        <button class="ghost" aria-label="지원하지 않는 요소" aria-expanded={panel} aria-controls="review-panel" onClick={()=>setPanel(!panel)} title="검토 패널"><ListChecks size={18}/><span class="label">검토</span>{unsupported.length>0&&<span class="count warn">{unsupported.length}</span>}</button>
        <span class="divider"/>
        <button class="ghost icon" aria-label="단축키" onClick={()=>{setAbout(false);setKeys(true);}} title="단축키 (?)"><Keyboard size={18}/></button>
        <button class="ghost icon" aria-label="정보" onClick={()=>{setKeys(false);setAbout(true);}} title="정보"><InfoIcon size={18}/></button>
      </div>
      {EDIT_TRIALS&&showImageTrials&&<div class="image-trials">
        {placementImage&&<div class="image-trial">
          <select aria-label="배치할 그림" value={placementImage.id} disabled={trialDisabled} onChange={e=>setPlacementChoice(e.currentTarget.value)}>{placementImages.map((o,i)=><option key={o.id} value={o.id}>그림 {i+1} · {o.size?.join(' × ')}</option>)}</select>
          <button class="ghost" disabled={trialDisabled} onClick={()=>void startTrial('placement')}><Shapes size={18}/><span class="label">그림 배치 시험</span></button>
        </div>}
        {chosenImage&&<div class="image-trial">
          <select aria-label="크기를 바꿀 그림" value={chosenImage.id} disabled={trialDisabled} onChange={e=>setResizeChoice(e.currentTarget.value)}>{eligibleImages.map((o,i)=><option key={o.id} value={o.id}>그림 {i+1} · {o.size?.join(' × ')}</option>)}</select>
          <button class="ghost" disabled={trialDisabled} onClick={()=>void startTrial('resize')}><Shapes size={18}/><span class="label">그림 크기 시험</span></button>
        </div>}
      </div>}
      <input ref={picker} type="file" accept=".numbers,.pages,.key,.zip" hidden onChange={e=>{const file=e.currentTarget.files?.[0];if(file)receiveFile.current(file);e.currentTarget.value='';}}/>
    </header>
    {editing.toolbar}
    <main><div ref={viewport} class={`viewport ${editing.tool==='select'?'select-tool':''} ${drag&&!modalOpen?'drag':''}`} aria-label="문서 캔버스" tabIndex={0} aria-busy={busy||printing||activatingMove}
      onWheel={e=>{e.preventDefault();const rect=e.currentTarget.getBoundingClientRect();setView(v=>zoomAt(v,Math.exp(-e.deltaY*.001),e.clientX-rect.x,e.clientY-rect.y));}}
      onPointerDown={e=>{if(editing.down(e))return;if((e.target as Element).closest('button,input,textarea,select,a,video,audio,.selection-actions,.inplace-editor,.collapse-confirm'))return;pointers.current.set(e.pointerId,{x:e.clientX,y:e.clientY});e.currentTarget.setPointerCapture(e.pointerId);}}
      onPointerMove={e=>{if(!editing.move(e))move(e);}} onPointerUp={e=>{editing.up(e);pointers.current.delete(e.pointerId);}} onPointerCancel={e=>{editing.cancel();pointers.current.delete(e.pointerId);}} onDblClick={editing.doubleClick} onPaste={editing.paste}
      onKeyDown={e=>{editing.key(e);if(e.defaultPrevented||e.target!==e.currentTarget)return;if(e.key==='+'||e.key==='=')zoom(1.2);if(e.key==='-')zoom(1/1.2);if(e.key==='0')fit();const shifts:Record<string,number[]>={ArrowLeft:[40,0],ArrowRight:[-40,0],ArrowUp:[0,40],ArrowDown:[0,-40]};if(shifts[e.key]){e.preventDefault();setView(v=>({...v,x:v.x+shifts[e.key][0],y:v.y+shifts[e.key][1]}));}}}>
      {!info&&!busy&&<section class="welcome"><div class="welcome-card"><div class="dropzone"><span class="leaf-mark"><Leaf size={36}/></span><h1>오늘의 학습지, 편안하게 펼쳐요</h1><p class="lead">파일을 여기에 놓거나 직접 골라 주세요.<br/>수업을 준비하는 작은 여유, 여기서 시작해요.</p><button class="primary" disabled={choosingDisabled} aria-busy={picking} onClick={()=>void choose()}><FolderOpen size={18}/>파일 고르기</button><small class="formats">.numbers 편집 · .pages / .key 보기·일부 글 편집 시험</small></div><ul class="features"><li><ShieldCheck size={19}/><div><strong>기기 안에서만 처리</strong><span>파일을 서버로 보내지 않아요</span></div></li><li><PenLine size={19}/><div><strong>글·표·그림 편집</strong><span>학습지에 맞춰 수정해요</span></div></li><li><FileDown size={19}/><div><strong>PDF로 저장</strong><span>수업에 바로 활용하세요</span></div></li></ul><small class="note">광고·추적·네트워크 없음</small></div></section>}
      {sheetFailure&&!busy&&!activatingMove&&<section class="welcome" aria-labelledby="sheet-unavailable-title"><div class="welcome-card">
        <h1 id="sheet-unavailable-title">시트를 표시하지 못했습니다</h1>
        <p class="lead" role="status">{switchingSheet?'시트를 불러오는 중…':sheetFailure==='refresh'&&editing.dirty?'변경을 반영했습니다. 시트를 다시 불러오거나 편집본을 저장할 수 있습니다.':'문서는 열려 있습니다. 시트 표시를 다시 시도해 주세요.'}</p>
        <button class="primary" disabled={switchingSheet||printing||editing.working} onClick={()=>selectSheet(sheet,true)}>시트 다시 불러오기</button>
      </div></section>}
      {(busy||activatingMove)&&<div class="loading" role="status"><span class="spinner"/>{activatingMove?'편집 시험을 준비하고 있습니다…':'학습지를 펼치고 있습니다…'}</div>}
      <div ref={stage} class="stage" style={{transform:`translate(${view.x+box[0]*view.scale}px, ${view.y+box[1]*view.scale}px) scale(${view.scale})`}}/>
      {!sheetFailure&&editing.overlay}
    </div>{panel&&<aside class="review" id="review-panel" aria-label="문서 검토">
      <header><h2><ListChecks size={18}/>문서 검토 {review.status==='ready'&&<span class="count">{unsupported.length}</span>}</h2><button class="ghost icon" aria-label="검토 닫기" onClick={()=>setPanel(false)}><X size={18}/></button></header>
      <p class="intro">표시가 달라지거나 편집이 제한되는 요소입니다. 항목을 누르면 해당 위치로 이동합니다.</p>
      <div class="body">
        {review.status==='loading'?<div class="empty" role="status"><strong>검토할 요소를 불러오는 중…</strong></div>:
          review.status==='failed'?<div class="empty"><CircleAlert size={32}/><strong role="status">검토 목록을 불러오지 못했습니다.</strong><button disabled={busy||printing||editing.working||activatingMove} onClick={()=>void loadReview()}>다시 확인</button></div>:
          unsupported.length===0?<div class="empty"><CircleCheck size={32}/><strong>{info?'검토할 요소가 없습니다':'학습지를 먼저 열어 주세요'}</strong><span>{info?'해석된 범위에서 추가 안내가 없습니다.':'파일을 열면 확인할 요소를 안내합니다.'}</span></div>:
          [...groups].map(([title,items])=><section key={title}><h3>{title}<span class="count">{items.length}</span></h3><ol>{items.map((u,n)=><li key={`${u.objectId}-${n}`}><button disabled={busy||printing||editing.working||activatingMove} onClick={()=>changeSheet(()=>locate(u))}><Shapes size={18}/><span><strong>{u.kind}</strong><small>위치로 이동</small></span></button></li>)}</ol></section>)}
      </div>
    </aside>}</main>
    <footer class="statusbar">{info?<nav class="sheets" aria-label={pageLabel}><div role="tablist" aria-label={`문서 ${pageLabel}`}>{info.sheets.map((s,n)=><button key={s.id} role="tab" aria-selected={sheet===n} tabIndex={sheet===n?0:-1} disabled={busy||printing||editing.working||activatingMove} onKeyDown={e=>{const count=info.sheets.length;const next=e.key==='ArrowRight'?(n+1)%count:e.key==='ArrowLeft'?(n+count-1)%count:e.key==='Home'?0:e.key==='End'?count-1:null;if(next!==null){e.preventDefault();selectSheet(next,true);}}} onClick={()=>selectSheet(n)} title={s.name??undefined}>{s.name?<span class="sheet-name">{s.name}</span>:<>{pageLabel} {n+1}</>}</button>)}</div></nav>:<span class="privacy"><ShieldCheck size={18}/>파일은 이 기기에만 머물러요</span>}<span class="status-text">{info?`객체 ${info.objectCount}개`:'로컬 학습지 편집기'}</span><div class="zoom"><button aria-label="축소" title="축소 (-)" disabled={!data} onClick={()=>zoom(1/1.2)}><Minus size={18}/></button><output aria-label="배율">{Math.round(view.scale*100)}%</output><button aria-label="확대" title="확대 (+)" disabled={!data} onClick={()=>zoom(1.2)}><Plus size={18}/></button><span class="divider"/><button aria-label="화면에 맞추기" title="화면에 맞추기 (0)" disabled={!data} onClick={fit}><Maximize size={18}/></button></div></footer>
    <div class="toasts">
      <div aria-live="polite" aria-atomic="true" class={picking?'toast':'sr-only'}>{picking&&<><span class="spinner" aria-hidden="true"/><span class="msg">파일 선택 중…</span></>}</div>
      {error&&<div role="alert" class="toast error"><CircleAlert size={18}/><span class="msg">{error}</span><button aria-label="알림 닫기" onClick={()=>setError('')}><X size={18}/></button></div>}{editing.status}
      {printNotice&&<div role="status" class="toast print-notice"><CircleAlert size={18}/><span class="msg">{printNotice}</span><button aria-label="인쇄 안내 닫기" onClick={()=>setPrintNotice('')}><X size={18}/></button></div>}
    </div>
    {about&&<div class="modal-backdrop" onClick={e=>{if(e.target===e.currentTarget)setAbout(false);}}><section role="dialog" aria-modal="true" aria-labelledby="about-title" class="dialog about"><button class="close" aria-label="정보 닫기" onClick={()=>setAbout(false)}><X/></button><Leaf size={32}/><h2 id="about-title">leafcanvas 정보</h2><p>광고·추적·네트워크 없음</p><p>파일은 서버로 보내지 않습니다. 정적 앱 파일만 같은 출처에서 읽습니다.</p><p>학습지를 기기 안에서 열고 편집하는 독립 오픈소스 교육용 도구입니다. Apple의 Numbers에서 쓰는 .numbers 파일을 열고 편집해 저장하며, .pages와 .key 파일은 보기만 지원합니다.</p><p>비공식·독립 구현입니다. 편집하기 전에 원본 파일을 따로 보관해 주세요. 보증 없이 있는 그대로 제공합니다.</p><p>Apple, Numbers, Pages, Keynote는 미국 및 기타 국가에서 등록된 Apple Inc.의 상표입니다. leafcanvas는 독립적으로 개발되었으며 Apple Inc.와 제휴 관계가 없고, Apple Inc.의 후원이나 승인을 받지 않았습니다.</p><p>스프레드시트를 편집하고 새 파일로 저장합니다. 확인된 본문과 발표 도형의 글은 시험 편집 후 사본으로 저장할 수 있습니다. 확인된 발표는 이동 시험 후 새 .key 사본으로 저장할 수 있습니다. HEIF·JP2는 자리 표시로 보입니다.</p><small>MIT 또는 Apache-2.0 라이선스의 오픈소스입니다.</small></section></div>}
    {keys&&<div class="modal-backdrop" onClick={e=>{if(e.target===e.currentTarget)setKeys(false);}}><section role="dialog" aria-modal="true" aria-labelledby="keys-title" class="dialog"><button class="close" aria-label="단축키 닫기" onClick={()=>setKeys(false)}><X size={20}/></button><Keyboard size={28}/><h2 id="keys-title">단축키</h2><p>객체 편집 단축키는 문서 캔버스에 초점이 있을 때 사용할 수 있습니다.</p><dl class="shortcuts"><dt>파일 열기</dt><dd><kbd>Ctrl</kbd><kbd>O</kbd></dd><dt>편집본 저장</dt><dd><kbd>Ctrl</kbd><kbd>S</kbd></dd><dt>인쇄 · PDF</dt><dd><kbd>Ctrl</kbd><kbd>P</kbd></dd><dt>실행 취소 / 다시 실행</dt><dd><kbd>Ctrl</kbd><kbd>Z</kbd> / <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>Z</kbd></dd><dt>선택한 글 고치기</dt><dd><kbd>Enter</kbd></dd><dt>선택한 객체 삭제</dt><dd><kbd>Delete</kbd></dd><dt>글 편집 반영</dt><dd><kbd>Ctrl</kbd><kbd>Enter</kbd></dd><dt>확대 / 축소 / 화면에 맞추기</dt><dd><kbd>+</kbd><kbd>−</kbd><kbd>0</kbd></dd><dt>화면 이동</dt><dd><kbd>Space</kbd> 누른 채 끌기 · <kbd>방향키</kbd></dd><dt>선택한 객체 조금 옮기기</dt><dd><kbd>방향키</kbd> · <kbd>Shift</kbd>와 함께 10배</dd><dt>닫기 / 선택 해제</dt><dd><kbd>Esc</kbd></dd><dt>단축키 도움말</dt><dd><kbd>?</kbd></dd></dl></section></div>}
    {pendingChange&&discardCopy&&<div class="modal-backdrop"><section role="dialog" aria-modal="true" aria-labelledby="discard-title" aria-describedby={pendingChange.kind==='open'?'discard-body discard-target':'discard-body'} class="dialog discard-dialog"><CircleAlert size={28}/><h2 id="discard-title">{discardCopy.title}</h2><p id="discard-body">{discardCopy.body}</p>{pendingChange.kind==='open'&&<p id="discard-target" class="discard-target">열 파일 <strong>{pendingChange.fileName}</strong></p>}<div><button onClick={()=>setPendingChange(null)}>계속 편집</button><button class="primary" onClick={()=>{const {proceed}=pendingChange;setPendingChange(null);proceed();}}>{discardCopy.action}</button></div></section></div>}
  </div>;
}
function reason(code:string):string {return ({'decoder-needed':'이미지 디코더 필요','decoder-missing':'이 형식은 자리 표시로 보입니다','render-in-ui':'앱에서 표시','playable-in-ui':'앱에서 재생','not-in-v1':'이번 버전에서 미지원','parse-error':'해석 오류','unknown-type':'모르는 형식','unknown-z-order':'쌓임 순서 미해석','unsupported-text':'글 표현 미지원','unsupported-table':'표 표현 미지원','unsupported-cell':'셀 표현 미지원','unsupported-shape':'도형 표현 미지원','media-parse-error':'미디어 해석 오류'} as Record<string,string>)[code]??'해석하지 않은 요소';}
render(<App/>,document.getElementById('app')!);


