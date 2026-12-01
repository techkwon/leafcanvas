import type { CellInfo, ObjectInfo, Op } from './backend/types.ts';
import { History, encodeOps } from './undo.ts';
import { download, saveFile } from './save.ts';
import { editError, refusalReason } from './textedit.ts';
import { imageOp } from './insert.ts';
import { hitObject, selectedBox } from './select.ts';
import { screenDelta } from './transform.ts';
import type { EditorContext, EditorState, Operation } from './editor-state.ts';
import { MousePointer2, Hand, Type, ImagePlus, Undo2, Redo2, Download, Save, LockKeyhole, Unlock, Pencil, Trash2, Check, X, CircleCheck } from './icons.tsx';

export { History };

export function createEditor(c:EditorContext,state:EditorState,history:History) {
  const {
    history:historyRef,documentFile,operation,picker,composing,tick,selected,select,tool,setTool,
    working,setWorking,draft,setDraft,collapse,setCollapse,notice,setNotice,box,setBox,gesture,target,setTarget,focusCellInput,
  }=state;
  const keynoteMove=c.info?.kind==='Presentation'&&c.info.keynoteMoveEnabled===true;
  const layoutText=!!c.info&&!c.info.savedPreviewOnly&&c.info.layoutTextEnabled===true;
  const resizeId=c.info?.kind==='Presentation'&&!c.info.savedPreviewOnly?c.info.keynoteResizeTarget??null:null;
  const placementId=c.info?.kind==='Presentation'&&!c.info.savedPreviewOnly?c.info.keynotePlacementTarget??null:null;
  const pinnedId=placementId??resizeId;
  const pinnedImage=pinnedId?c.data?.objects.find(o=>o.id===pinnedId):null;
  const imageSize=pinnedImage?.size;
  const targets=c.info?.layoutTextTargets??[];
  const activeTarget=targets.includes(target)?target:targets[0];
  const readOnly=!!c.info&&(c.info.savedPreviewOnly||(!pinnedId&&!layoutText&&(c.info.readOnly||(!keynoteMove&&c.info.kind!=='Spreadsheet'))));
  const saveDisabled=!c.info||!!readOnly||working||!!c.blocked;
  const disabled=saveDisabled||!!c.previewStale;
  const isComposing=()=>composing.current;
  const hasPendingDraft=()=>isComposing()||!!draft&&draft.value!==draft.initial;
  const hasChanges=()=>history.dirty||hasPendingDraft();
  const draftDirty=hasPendingDraft();
  const insertions=c.info?.sheets[c.sheet]?.insertions;
  const insertionTrialReason=layoutText?'글 편집 시험에서는 확인된 기존 글을 편집합니다.':
    pinnedId?'그림 시험에서는 선택한 그림을 편집합니다.':
    keynoteMove?'이동 시험에서는 허용된 기존 객체를 이동합니다.':'';
  const textInsertReason=insertionTrialReason||refusalReason(insertions?.text);
  const imageInsertReason=insertionTrialReason||refusalReason(insertions?.image);
  const sharedInsertReason=!!textInsertReason&&textInsertReason===imageInsertReason;
  const object=c.data?.objects.find(o=>o.id===selected);
  function begin(mode:'edit'|'draft'|'save'='edit') {
    if(hasPendingDraft()&&mode!=='draft'){c.error('입력 중인 내용을 먼저 반영하거나 취소해 주세요.');return null;}
    if((mode==='save'?saveDisabled:disabled)||operation.current||!c.file||documentFile.current!==c.file||historyRef.current!==history)return null;
    const ticket={file:c.file,history,keynoteMove,resizeId,placementId,layoutText,targets};operation.current=ticket;setWorking(true);c.error('');return ticket;
  }
  function current(ticket:Operation) {return operation.current===ticket&&documentFile.current===ticket.file&&historyRef.current===ticket.history;}
  function finish(ticket:Operation) {if(current(ticket)){operation.current=null;setWorking(false);}}
  async function replayOwned(ticket:Operation,ops:Op[],commit:()=>void) {
    if(!current(ticket))return;
    if(ticket.placementId&&ops.some(op=>op.id!==ticket.placementId||(op.op!=='Move'&&op.op!=='Resize')))
      throw new Error('그림 배치 시험에서는 선택한 그림의 위치와 크기만 바꿀 수 있습니다.');
    if(ticket.resizeId&&ops.some(op=>op.op!=='Resize'||op.id!==ticket.resizeId))
      throw new Error('그림 크기 시험에서는 선택한 그림의 크기만 바꿀 수 있습니다.');
    if(ticket.layoutText&&ops.some(op=>op.op!=='SetText'||!op.id||!ticket.targets.includes(op.id)||op.collapse_runs!==false))
      throw new Error('글 편집 시험에서는 확인된 글만 고칠 수 있습니다.');
    if(ticket.keynoteMove&&ops.some(op=>op.op!=='Move'))throw new Error('이동 시험에서는 허용된 객체의 이동만 사용할 수 있습니다.');
    const result=await c.backend.replay(encodeOps(ops));
    if(!current(ticket))return;
    commit();closeDraft();setCollapse(null);setNotice('');
    const displayed=await c.refresh(result.info);
    if(!current(ticket))return;
    tick(n=>n+1);
    if(displayed)setNotice(ticket.placementId?'그림 배치를 반영했습니다. 새 .key 사본으로 저장해 주세요.':ticket.resizeId?'그림 크기를 반영했습니다. 새 .key 사본으로 저장해 주세요.':ticket.layoutText?'글을 반영했습니다. 저장된 미리보기에는 이전 내용이 표시됩니다.':ticket.keynoteMove?'이동을 반영했습니다. 새 .key 사본으로 저장해 주세요.':result.creationPaths.some(p=>p.l4==='unconfirmed')?'추가한 객체의 저장은 시험 중입니다. 실제 앱에서 다시 열어 확인하세요.':'편집을 반영했습니다.');
  }
  async function replay(ops:Op[],commit:(savedHistory:History)=>void,allowDraft=false) {
    const ticket=begin(allowDraft?'draft':'edit');if(!ticket)return;
    try {await replayOwned(ticket,ops,()=>commit(ticket.history));}
    catch(error){if(current(ticket))c.error(editError(error));}
    finally{finish(ticket);}
  }
  async function apply(ops:Op[],allowDraft=false) {await replay(history.candidate(ops),savedHistory=>savedHistory.commit(ops),allowDraft);}
  function trialDenied(op:string,o=object) {return placementId?(op!=='Move'||o?.id!==placementId):!!resizeId||layoutText||keynoteMove&&(op!=='Move'||o?.permissions?.Move!==null);}
  function permitted(op:string,o=object) {
    if(placementId&&trialDenied(op,o)){c.error('선택한 그림만 이동할 수 있습니다.');return false;}
    if(trialDenied(op,o)){const code=op==='Move'?o?.permissions?.Move:null;c.error(code?refusalReason(code):'이동 시험에서는 허용된 객체의 이동만 사용할 수 있습니다.');return false;}
    const reason=o?.permissions?.[op];if(reason){c.error(refusalReason(reason));return false;}return !!o;
  }
  async function openTrialDraft() {
    if(!layoutText||!activeTarget||draft)return;
    const ticket=begin();if(!ticket)return;
    try {
      const value=await c.backend.layoutText(activeTarget);
      if(current(ticket))setDraft({id:activeTarget,value,initial:value,collapse:false});
    } catch(error){if(current(ticket))c.error(editError(error));}
    finally{finish(ticket);}
  }
  function editText(o:ObjectInfo,allowCollapse=false) {
    if(draft||layoutText||pinnedId)return;
    if(keynoteMove){c.error('이동 시험에서는 객체 이동과 사본 저장을 사용할 수 있습니다.');return;}
    if(disabled||operation.current)return;
    const code=o.permissions?.SetText;
    if(code==='mixed-run'&&!allowCollapse){setCollapse(o.id);return;}
    if(code&&!(code==='mixed-run'&&allowCollapse)){c.error(refusalReason(code));return;}
    if(o.text!==undefined)setDraft({id:o.id,value:o.text,initial:o.text,collapse:allowCollapse});
  }
  function editCell(o:ObjectInfo,cell:CellInfo) {
    if(draft||disabled||operation.current||keynoteMove||layoutText||pinnedId)return;
    if(cell.refusal){c.error(refusalReason(cell.refusal));return;}
    if(cell.control?.kind==='checkbox')void apply([{op:'SetCellControl',table:o.id,row:cell.row,col:cell.col,value:!cell.control.value}]);
    else {const value=cell.control?String(cell.control.value??0):cell.text;setDraft({id:o.id,value,initial:value,collapse:false,cell});}
  }
  function closeDraft() {
    const viewport=c.viewport.current;
    const focused=viewport?.ownerDocument.activeElement;
    if(draft?.cell&&viewport&&(focused===viewport.ownerDocument.body||
        viewport.contains(focused?.closest('.inplace-editor')??null))){
      viewport.focus({preventScroll:true});
    }
    setDraft(null);
  }
  function submit() {
    if(!draft||composing.current||operation.current)return;
    if(draft.value===draft.initial&&!draft.collapse){
      closeDraft();
      return;
    }
    const cell=draft.cell;
    void apply([cell?{op:cell.control?'SetCellControl':'SetCell',table:draft.id,row:cell.row,col:cell.col,value:cell.control?Number(draft.value):draft.value}:
      {op:'SetText',id:draft.id,text:draft.value,collapse_runs:draft.collapse}],true);
  }
  function down(event:PointerEvent) {
    if(resizeId||layoutText||tool==='pan'||disabled||operation.current||draft||(event.target as Element).closest('button,input,textarea,select,a,video,audio'))return false;
    if(event.button!==0)return false;
    const id=hitObject(event.target);if(placementId&&id!==placementId)return false;if(!id){select(null);return false;}
    const o=c.data?.objects.find(o=>o.id===id);if(!o)return false;
    select(id);c.viewport.current?.focus();
    const cellElement=(event.target as Element).closest('[data-lc-row]');
    const cell=cellElement&&!placementId&&!keynoteMove?o.cells?.find(cell=>cell.row===Number(cellElement.getAttribute('data-lc-row'))&&cell.col===Number(cellElement.getAttribute('data-lc-column'))):undefined;
    gesture.current={pointer:event.pointerId,x:event.clientX,y:event.clientY,id,resize:false,w:o.size?.[0]??0,h:o.size?.[1]??0,moved:false,cell};
    c.viewport.current?.setPointerCapture(event.pointerId);event.preventDefault();return true;
  }
  function resizeDown(event:PointerEvent) {
    if(!object||disabled||!permitted('Resize'))return;
    gesture.current={pointer:event.pointerId,x:event.clientX,y:event.clientY,id:object.id,resize:true,w:object.size?.[0]??0,h:object.size?.[1]??0,moved:false};
    event.currentTarget instanceof Element&&event.currentTarget.setPointerCapture(event.pointerId);event.stopPropagation();event.preventDefault();
  }
  function move(event:PointerEvent) {
    const g=gesture.current;if(!g||g.pointer!==event.pointerId)return false;
    const dx=event.clientX-g.x,dy=event.clientY-g.y;g.moved ||=Math.hypot(dx,dy)>3;
    if(g.moved){const o=c.data?.objects.find(o=>o.id===g.id);if(trialDenied(g.resize?'Resize':'Move',o)||o?.permissions?.[g.resize?'Resize':'Move'])return true;
      const element=c.stage.current?.querySelector<SVGElement>(`[data-lc-id="${g.id}"]`);if(element&&c.viewport.current){
        // The object follows the pointer while it is dragged; the outline is measured after that shift.
        if(!g.resize){const [ux,uy]=screenDelta(dx,dy,c.view.scale);element.style.translate=`${ux}px ${uy}px`;}
        const b=element.getBoundingClientRect(),v=c.viewport.current.getBoundingClientRect();setBox({left:b.left-v.left,top:b.top-v.top,width:Math.max(12,b.width+(g.resize?dx:0)),height:Math.max(12,b.height+(g.resize?dy:0))});}}
    return true;
  }
  function settle(id:string) {
    // A sheet that was drawn again has new elements; one that was kept returns to its place.
    const element=c.stage.current?.querySelector<SVGElement>(`[data-lc-id="${id}"]`);
    if(element)element.style.translate='';
  }
  function up(event:PointerEvent) {
    const g=gesture.current;if(!g||g.pointer!==event.pointerId)return false;gesture.current=null;
    if(disabled||operation.current){settle(g.id);return true;}
    const o=c.data?.objects.find(o=>o.id===g.id);if(!o){settle(g.id);return true;}
    if(g.moved){if(permitted(g.resize?'Resize':'Move',o)){let [dx,dy]=screenDelta(event.clientX-g.x,event.clientY-g.y,c.view.scale);if(g.resize){const angle=(o.rotation??0)*Math.PI/180,cos=Math.cos(angle),sin=Math.sin(angle);[dx,dy]=[(cos*dx+sin*dy)*(o.flips?.[0]?-1:1),(-sin*dx+cos*dy)*(o.flips?.[1]?-1:1)];}
      void apply([g.resize?{op:'Resize',id:g.id,w:Math.max(1,g.w+dx),h:Math.max(1,g.h+dy)}:{op:'Move',id:g.id,dx,dy}]).finally(()=>settle(g.id));}else settle(g.id);}
    else if(g.cell)editCell(o,g.cell);
    else if(o.locked)c.error(refusalReason('locked'));
    return true;
  }
  function key(event:KeyboardEvent) {
    if((event.target as Element).closest('button,a,input,textarea,select,[contenteditable=true]'))return;
    if(event.isComposing||isComposing())return;
    if(event.key==='Escape'){select(null);setDraft(null);setCollapse(null);return;}
    if(disabled)return;
    if((event.ctrlKey||event.metaKey)&&event.key.toLowerCase()==='z'){event.preventDefault();if(event.shiftKey)redo();else undo();}
    if((event.ctrlKey||event.metaKey)&&event.key.toLowerCase()==='y'){event.preventDefault();redo();}
    if((event.key==='Delete'||event.key==='Backspace')&&selected){event.preventDefault();if(permitted('Delete'))void apply([{op:'Delete',id:selected}]);}
    const nudges:Record<string,[number,number]>={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]};
    if(nudges[event.key]&&selected&&!draft&&!event.ctrlKey&&!event.metaKey&&!event.altKey){
      // One point per press, ten with Shift; the canvas itself does not scroll then.
      event.preventDefault();
      const step=event.shiftKey?10:1;
      if(!operation.current&&permitted('Move'))void apply([{op:'Move',id:selected,dx:nudges[event.key][0]*step,dy:nudges[event.key][1]*step}]);
      return;
    }
    if(event.key==='Enter'){
      if(draft){
        event.preventDefault();
        c.viewport.current?.querySelector<HTMLElement>('.inplace-editor textarea, .inplace-editor select')?.focus();
      } else if(object)editText(object);
    }
  }
  function undo(){if(history.canUndo)void replay(history.undoCandidate(),savedHistory=>savedHistory.undo());}
  function redo(){if(history.canRedo)void replay(history.redoCandidate(),savedHistory=>savedHistory.redo());}
  async function save(){
    if(hasPendingDraft()){c.error('입력 중인 내용을 먼저 반영하거나 취소한 뒤 저장해 주세요.');return;}
    const ticket=begin('save');if(!ticket)return;
    try {
      const result=await saveFile(ticket.file,c.backend,()=>current(ticket),{keynoteMove:ticket.keynoteMove,layoutText:ticket.layoutText,keynoteResize:!!ticket.resizeId,keynotePlacement:!!ticket.placementId});
      if(!current(ticket))return;
      if(result==='download-requested') {
        ticket.history.recordDownloadRequest();
        tick(n=>n+1);
        setNotice(ticket.history.awaitingDownload?'':'편집본 다운로드를 요청했습니다.');
        return;
      }
      ticket.history.markSaved();
      const message=ticket.placementId?'그림 배치 시험본을 새 .key 사본으로 저장했습니다.':ticket.resizeId?'그림 크기 시험본을 새 .key 사본으로 저장했습니다.':ticket.layoutText?'글 편집 사본을 저장했습니다. 저장된 미리보기는 이전 상태입니다.':ticket.keynoteMove?'이동 시험본을 새 .key 사본으로 저장했습니다. 원본 화면과의 일치는 확인 대기입니다.':'편집본을 저장했습니다. 원본 미리보기는 이전 상태입니다.';
      setNotice(c.info?.hasFormulaResults?message+' 수식 결과는 기존 저장값입니다.':message);
    }
    catch(e){if(current(ticket)&&!(e instanceof DOMException&&e.name==='AbortError'))c.error(editError(e));}
    finally{finish(ticket);}
  }
  function confirmDownload() {
    if(saveDisabled||hasPendingDraft()||operation.current||documentFile.current!==c.file)return;
    if(history.confirmDownload()){
      setNotice(c.info?.hasFormulaResults?'편집본 다운로드를 확인했습니다. 수식 결과는 기존 저장값입니다.':'편집본 다운로드를 확인했습니다.');
      tick(n=>n+1);
    }
  }
  function dismissDownload() {
    history.dismissDownloadRequest();
    setNotice('');
    tick(n=>n+1);
  }
  function resizeImage(factor:number) {
    if(!pinnedId||!imageSize||disabled)return;
    const w=imageSize[0]*factor,h=imageSize[1]*factor;
    if(![w,h].every(v=>Number.isFinite(v)&&v>0)){c.error('그림 크기가 허용 범위를 벗어났습니다.');return;}
    void apply([{op:'Resize',id:pinnedId,w,h}]);
  }
  function center(){const p=c.viewport.current;return {x:p?(p.clientWidth/2-c.view.x)/c.view.scale:0,y:p?(p.clientHeight/2-c.view.y)/c.view.scale:0};}
  async function image(file:File,x?:number,y?:number){
    if(layoutText||pinnedId)return;
    if(keynoteMove){c.error('이동 시험에서는 객체 이동과 사본 저장을 사용할 수 있습니다.');return;}
    const sheet=c.info?.sheets[c.sheet]?.id;if(!sheet)return;
    const ticket=begin();if(!ticket)return;
    try {const point=center(),op=await imageOp(file,sheet,x??point.x,y??point.y);if(current(ticket))await replayOwned(ticket,ticket.history.candidate([op]),()=>ticket.history.commit([op]));}
    catch(e){if(current(ticket))c.error(editError(e));}
    finally{finish(ticket);}
  }
  function paste(event:ClipboardEvent){const file=Array.from(event.clipboardData?.files??[]).find(f=>f.type.startsWith('image/'));if(file&&!disabled){event.preventDefault();void image(file);}}
  function draftKey(event:KeyboardEvent) {
    const shortcut=event.ctrlKey||event.metaKey;
    const key=event.key.toLowerCase();
    // File commands bubble to the app; saving still checks the active draft.
    if(shortcut&&(key==='o'||key==='p'||key==='s'))return;
    event.stopPropagation();
    if(event.isComposing||composing.current)return;
    if(event.key==='Escape')closeDraft();
    if(shortcut&&event.key==='Enter'){event.preventDefault();submit();}
  }
  const activeDraftObject=c.data?.objects.find(o=>o.id===draft?.id);
  const draftBox=activeDraftObject&&c.stage.current&&c.viewport.current?selectedBox(c.stage.current,c.viewport.current,activeDraftObject.id):box;
  const draftWidth=Math.min(500,Math.max(220,draftBox?.width??220),Math.max(100,(c.viewport.current?.clientWidth??500)-8));
  const formulaNoticeId=draft?.cell&&c.info?.hasFormulaResults?'cell-formula-notice':undefined;
  const draftHeight=formulaNoticeId?224:190;
  const toolbar=c.info&&<section class="edit-toolbar" aria-label="편집 도구">
    <div class="tool-group segmented" role="group" aria-label="캔버스 도구">
      <button title="객체 선택" aria-pressed={tool==='select'} onClick={()=>setTool('select')}><MousePointer2 size={18}/><span class="label">선택</span></button>
      <button title="캔버스를 끌어서 이동" aria-pressed={tool==='pan'} onClick={()=>setTool('pan')}><Hand size={18}/><span class="label">화면 이동</span></button>
    </div>
    <span class="divider" aria-hidden="true"/>
    <button disabled={disabled||!!textInsertReason} aria-label="글상자 넣기" title={textInsertReason||'글상자 넣기 · 저장 기능 베타'} aria-describedby={textInsertReason?'insert-text-reason':undefined} onClick={()=>{const sheet=c.info?.sheets[c.sheet]?.id,p=center();if(sheet)void apply([{op:'AddTextBox',sheet,...p,w:240,h:80,text:'글을 입력하세요.'}]);}}><Type size={18}/><span class="label">글상자 넣기</span><small class="tag">베타</small></button>
    <button disabled={disabled||!!imageInsertReason} aria-label="그림 넣기" title={imageInsertReason||'그림 넣기 · PNG, JPEG'} aria-describedby={imageInsertReason?(sharedInsertReason?'insert-text-reason':'insert-image-reason'):undefined} onClick={()=>picker.current?.click()}><ImagePlus size={18}/><span class="label">그림 넣기</span><small class="tag">베타</small></button>
    <input ref={picker} type="file" accept="image/png,image/jpeg" hidden aria-label="추가할 그림" onChange={e=>{const f=e.currentTarget.files?.[0];if(f)void image(f);e.currentTarget.value='';}}/>
    <span class="divider" aria-hidden="true"/>
    <button title="실행 취소 · Ctrl+Z" disabled={disabled||!history.canUndo} onClick={undo}><Undo2 size={18}/><span class="label">실행 취소</span></button>
    <button title="다시 실행 · Ctrl+Shift+Z" disabled={disabled||!history.canRedo} onClick={redo}><Redo2 size={18}/><span class="label">다시 실행</span></button>
    {pinnedId&&<div class="tool-group image-size-tools" role="group" aria-label="그림 크기">
      <button disabled={disabled||!imageSize} onClick={()=>resizeImage(0.5)}>절반 크기</button>
      <button disabled={disabled||!imageSize} onClick={()=>resizeImage(2)}>두 배 크기</button>
      {placementId&&pinnedImage?.position&&<output aria-label="현재 그림 위치">{pinnedImage.position.join(', ')}</output>}
      <output aria-label="현재 그림 크기">{imageSize?imageSize.join(' × '):'선택한 그림의 슬라이드로 이동하세요'}</output>
    </div>}
    {layoutText&&<><select aria-label="편집할 글" disabled={disabled||!!draft} value={activeTarget} onChange={e=>setTarget(e.currentTarget.value)}>{targets.map((id,n)=><option key={id} value={id}>{c.info?.kind==='Presentation'?`도형 글 ${n+1}`:'본문'}</option>)}</select><button disabled={disabled||!!draft||!activeTarget} onClick={()=>void openTrialDraft()}><Pencil size={18}/><span class="label">글 고치기</span></button></>}
    <span class="toolbar-spacer"/>
    {placementId?<span class="beta-note">그림을 끌어서 이동 · 새 .key 사본 저장</span>:resizeId?<span class="beta-note">그림 크기 시험 · 새 .key 사본 저장</span>:layoutText?<span class="beta-note">글 편집 시험 · 새 사본 저장</span>:keynoteMove?<span class="beta-note" role="status" title="허용된 객체만 이동할 수 있습니다. 새 .key 사본으로 저장하고 원래 앱에서 확인해 주세요.">이동 시험 · 새 .key 사본 저장</span>:readOnly?<span class="beta-note" role="status">읽기 전용 문서</span>:<span class="beta-note" title="저장 기능은 시험 중입니다. 원본을 보관하세요. 새 펜 입력은 다음 버전에서 지원합니다.">저장 베타 · 원본 보관</span>}
    {textInsertReason&&<span id="insert-text-reason" class="insert-refusal sr-only">{textInsertReason}</span>}
    {imageInsertReason&&!sharedInsertReason&&<span id="insert-image-reason" class="insert-refusal sr-only">{imageInsertReason}</span>}
    <button title="편집 기록 내보내기" disabled={saveDisabled||!!pinnedId||layoutText} onClick={()=>download(new Blob([encodeOps(history.ops)],{type:'application/json'}),'ops.json')}><Download size={18}/><span class="label">편집 기록 내보내기</span></button>
    <button class="primary" title={draftDirty?'입력 중인 내용을 먼저 반영하거나 취소해 주세요.':keynoteMove?'이동 시험본 저장 · Ctrl+S · 새 .key 사본':'편집본 저장 · Ctrl+S'} disabled={saveDisabled||draftDirty} onClick={()=>void save()}><Save size={18}/><span class="label">편집본 저장</span></button>
  </section>;
  const status=history.awaitingDownload
    ?<div class="toast" role="status"><Download size={18}/><div class="msg">
      <div>내려받은 편집본 파일을 확인해 주세요.</div>
      <button class="download-confirm" disabled={saveDisabled||draftDirty} onClick={confirmDownload}>다운로드 확인</button>
    </div><button aria-label="다운로드 안내 닫기" onClick={dismissDownload}><X size={18}/></button></div>
    :notice&&<div class="toast success" role="status"><CircleCheck size={18}/><span class="msg">{notice}</span><button aria-label="편집 안내 닫기" onClick={()=>setNotice('')}><X size={18}/></button></div>;
  const overlay=<>
    {!resizeId&&!layoutText&&box&&selected&&<div class="selection-outline" aria-label="선택 테두리" style={box}>{object?.locked&&<span class="lock-badge"><LockKeyhole size={18}/>잠김</span>}{!placementId&&!keynoteMove&&<button class="resize-handle" aria-label="크기 조절" disabled={disabled||!!object?.permissions?.Resize} onPointerDown={resizeDown} onPointerMove={move} onPointerUp={up} onPointerCancel={()=>{gesture.current=null;tick(n=>n+1);}}/>}</div>}
    {!pinnedId&&!layoutText&&object&&!draft&&!collapse&&<div class="selection-actions" aria-label="선택한 객체" onPointerDown={e=>e.stopPropagation()} onWheel={e=>e.stopPropagation()}>
      <strong class="kind">{object.kind}</strong>
      {object.locked&&<><span class="state"><LockKeyhole size={18}/>잠김</span><button disabled={disabled||keynoteMove||!!object.permissions?.SetLocked} title={refusalReason(object.permissions?.SetLocked)} onClick={()=>void apply([{op:'SetLocked',id:object.id,locked:false}])}><Unlock size={18}/><span class="label">잠금 풀기</span></button></>}
      {object.text!==undefined&&<button disabled={disabled||keynoteMove} onClick={()=>editText(object)}><Pencil size={18}/><span class="label">글 고치기</span></button>}
      <button class="danger-text" disabled={disabled||keynoteMove} onClick={()=>{if(permitted('Delete'))void apply([{op:'Delete',id:object.id}]);}}><Trash2 size={18}/><span class="label">삭제</span></button>
      {(object.permissions?.Move||trialDenied('Move'))&&<span class="why" title={object.permissions?.Move?refusalReason(object.permissions.Move):'이 객체는 이동 시험 대상이 아닙니다.'}>{object.permissions?.Move?refusalReason(object.permissions.Move):'이 객체는 이동 시험 대상이 아닙니다.'}</span>}
    </div>}
    {collapse&&<section class="collapse-confirm" role="dialog" aria-labelledby="collapse-title" onPointerDown={e=>e.stopPropagation()} onWheel={e=>e.stopPropagation()} onKeyDown={e=>{if(e.key==='Escape'){e.stopPropagation();setCollapse(null);}}}>
      <h2 id="collapse-title">글 서식을 합칠까요?</h2><p>서식이 섞인 글입니다. 첫 구간 서식으로 합치면 나머지 서식은 사라집니다.</p>
      <div><button autoFocus onClick={()=>setCollapse(null)}>취소</button><button class="primary" disabled={disabled} onClick={()=>{const o=c.data?.objects.find(o=>o.id===collapse);setCollapse(null);if(o)editText(o,true);}}>첫 구간 서식으로 합치기</button></div>
    </section>}
    {layoutText&&draft&&<section class="inplace-editor" role="dialog" aria-label="글 고치기" style={{top:'12%',left:'8%',width:'min(84%, 36rem)'}} onPointerDown={e=>e.stopPropagation()} onWheel={e=>e.stopPropagation()} onKeyDown={draftKey}>
      <label>글 내용<textarea aria-label="글 내용" autoFocus disabled={disabled} value={draft.value} onInput={e=>setDraft({...draft,value:e.currentTarget.value})}/></label>
      <div><span class="hint">저장된 미리보기는 이전 상태입니다.</span><button disabled={disabled} onClick={()=>setDraft(null)}>취소</button><button class="primary" disabled={disabled} onClick={submit}>반영</button></div>
    </section>}
    {!layoutText&&draft&&draftBox&&<section class="inplace-editor" style={{left:Math.max(4,Math.min(draftBox.left,(c.viewport.current?.clientWidth??500)-draftWidth-4)),top:Math.max(4,Math.min(draftBox.top,(c.viewport.current?.clientHeight??400)-draftHeight)),width:draftWidth}} onPointerDown={e=>e.stopPropagation()} onWheel={e=>e.stopPropagation()} onKeyDown={draftKey}>
      <label>{draft.cell?(draft.cell.control?'셀 컨트롤 값 · 시험 중':'셀 값'):'글 내용'}
        {draft.cell?.control?<select ref={focusCellInput} aria-label="셀 컨트롤 값" aria-describedby={formulaNoticeId} disabled={disabled} value={draft.value} onChange={e=>setDraft({...draft,value:e.currentTarget.value})}>
          {Array.from({length:draft.cell.control.kind==='rating'?6:draft.cell.control.count??0},(_,n)=><option value={n}>{draft.cell?.control?.kind==='rating'?`${n}점`:`항목 ${n+1}`}</option>)}
        </select>:<textarea ref={draft.cell?focusCellInput:undefined} aria-label="글 내용" aria-describedby={formulaNoticeId} disabled={disabled} autoFocus={!draft.cell} value={draft.value} onInput={e=>setDraft({...draft,value:e.currentTarget.value})}/>}
      </label>
      {formulaNoticeId&&<p id={formulaNoticeId} class="cell-note">셀 값을 바꿔도 수식 결과는 기존 저장값으로 표시됩니다.</p>}
      <div><span class="hint">Ctrl+Enter로 반영</span><button onClick={closeDraft}>취소</button><button class="primary" disabled={disabled} onClick={submit}><Check size={18}/><span class="label">반영</span></button></div>
    </section>}
  </>;
  return {toolbar,overlay,status,dirty:hasChanges(),draftDirty,hasPendingDraft,hasChanges,isComposing,confirming:!!collapse,isWorking:()=>operation.current!==null,down,move,up,key,paste,image,save,tool,working,cancel:()=>{if(gesture.current)settle(gesture.current.id);gesture.current=null;tick(n=>n+1);},doubleClick:(event:MouseEvent)=>{const id=hitObject(event.target),o=c.data?.objects.find(o=>o.id===id);if(!pinnedId&&!layoutText&&o&&!draft){select(o.id);editText(o);}}};
}
