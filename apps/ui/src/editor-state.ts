import { useCallback, useEffect, useRef, useState } from 'preact/hooks';
import type { RefObject } from 'preact';
import type { Backend, CellInfo, Info, ObjectInfo, SheetSvg } from './backend/types.ts';
import type { History } from './undo.ts';
import { selectedBox } from './select.ts';
import type { View } from './view.ts';

type EditorModule = typeof import('./editor.tsx');
let runtime:EditorModule|undefined;
let loading:Promise<EditorModule>|undefined;

export function loadEditor() {
  return loading ??= import('./editor.tsx').then(module=>{
    runtime=module;
    return module;
  },()=>{
    loading=undefined;
    throw new Error('편집 기능을 불러오지 못했습니다. 앱을 다시 연 뒤 파일을 열어 주세요.');
  });
}

export interface EditorContext {
  backend:Backend; file:File|null; info:Info|null; sheet:number; data:{sheet:SheetSvg;objects:ObjectInfo[]}|null;
  stage:RefObject<HTMLDivElement>; viewport:RefObject<HTMLDivElement>; view:View;
  refresh:(info:Info)=>Promise<boolean>; error:(message:string)=>void;
  blocked?:boolean; previewStale?:boolean;
}
interface Draft { id:string; value:string; initial:string; collapse:boolean; cell?:CellInfo }
export interface Operation { file:File; history:History; keynoteMove:boolean; resizeId:string|null; placementId:string|null; layoutText:boolean; targets:readonly string[] }
function useEditorState(c:EditorContext) {
  const history=useRef<History|null>(null),documentFile=useRef(c.file),operation=useRef<Operation|null>(null),picker=useRef<HTMLInputElement>(null),composing=useRef(false);
  if(documentFile.current!==c.file){
    documentFile.current=c.file;
    history.current=c.file&&runtime?new runtime.History():null;
    operation.current=null;
    composing.current=false;
  }
  const [version,tick]=useState(0),[selected,select]=useState<string|null>(null),[tool,setTool]=useState<'select'|'pan'>('select');
  const [working,setWorking]=useState(false),[draft,updateDraft]=useState<Draft|null>(null),[collapse,setCollapse]=useState<string|null>(null);
  const [notice,setNotice]=useState(''),[box,setBox]=useState<ReturnType<typeof selectedBox>>(null);
  const gesture=useRef<{pointer:number;x:number;y:number;id:string;resize:boolean;w:number;h:number;moved:boolean;cell?:CellInfo}|null>(null);
  const [target,setTarget]=useState('');
  const focusCellInput=useCallback((input:HTMLTextAreaElement|HTMLSelectElement|null)=>{
    input?.focus({preventScroll:true});
  },[]);
  function setDraft(next:Draft|null) {
    if(!next)composing.current=false;
    updateDraft(next);
  }
  useEffect(()=>{
    if(!c.file)return;
    select(null);setDraft(null);setCollapse(null);setNotice('');setWorking(false);gesture.current=null;tick(n=>n+1);
  },[c.file]);
  useEffect(()=>{select(null);setDraft(null);setCollapse(null);gesture.current=null;},[c.sheet]);
  useEffect(()=>{
    const viewport=c.viewport.current;
    if(!viewport)return;
    // Bind the native event names directly for both kinds of text editor.
    const track=(event:CompositionEvent)=>{
      if(!(event.target instanceof Element)||!event.target.matches('.inplace-editor textarea'))return;
      const active=event.type==='compositionstart';
      if(composing.current===active)return;
      composing.current=active;
      tick(n=>n+1);
    };
    viewport.addEventListener('compositionstart',track);
    viewport.addEventListener('compositionend',track);
    return ()=>{
      viewport.removeEventListener('compositionstart',track);
      viewport.removeEventListener('compositionend',track);
    };
  },[c.viewport]);
  // Holding the space bar pans the canvas; releasing it returns to the tool
  // that was in use. Controls and text fields keep the key for themselves.
  const toolNow=useRef(tool);
  toolNow.current=tool;
  useEffect(()=>{
    let held:'select'|'pan'|null=null;
    const busy=(target:EventTarget|null)=>target instanceof Element&&!!target.closest('button,input,textarea,select,a,[contenteditable],[role=dialog]');
    const down=(event:KeyboardEvent)=>{
      if(event.code!=='Space'||event.isComposing||event.ctrlKey||event.metaKey||event.altKey||busy(event.target))return;
      event.preventDefault();
      if(event.repeat||held!==null||gesture.current)return;
      held=toolNow.current;
      setTool('pan');
    };
    const release=()=>{
      if(held===null)return;
      const previous=held;
      held=null;
      setTool(previous);
    };
    const up=(event:KeyboardEvent)=>{if(event.code==='Space')release();};
    window.addEventListener('keydown',down);
    window.addEventListener('keyup',up);
    window.addEventListener('blur',release);
    return ()=>{
      window.removeEventListener('keydown',down);
      window.removeEventListener('keyup',up);
      window.removeEventListener('blur',release);
    };
  },[]);
  useEffect(()=>{if(!notice)return;const timer=setTimeout(()=>setNotice(''),6500);return ()=>clearTimeout(timer);},[notice]);
  useEffect(()=>{if(c.stage.current&&c.viewport.current&&selected)setBox(selectedBox(c.stage.current,c.viewport.current,selected));else setBox(null);},[c.data,c.view,selected,version]);
  return {
    history,documentFile,operation,picker,composing,tick,selected,select,tool,setTool,
    working,setWorking,draft,setDraft,collapse,setCollapse,notice,setNotice,box,setBox,gesture,target,setTarget,focusCellInput,
  };
}
export type EditorState = ReturnType<typeof useEditorState>;

const idleEditor = {
  toolbar:null,
  overlay:null,
  status:null,
  dirty:false,
  draftDirty:false,
  hasPendingDraft:()=>false,
  hasChanges:()=>false,
  isComposing:()=>false,
  confirming:false,
  working:false,
  isWorking:()=>false,
  down:()=>false,
  move:()=>false,
  up:()=>false,
  key:()=>{},
  paste:()=>{},
  image:async()=>{},
  save:async()=>{},
  cancel:()=>{},
  doubleClick:()=>{},
};

export function useEditor(c:EditorContext) {
  // Keep the hook state in this module across the first document open.
  const state=useEditorState(c);
  const history=state.history.current;
  return c.file&&runtime&&history?runtime.createEditor(c,state,history):{...idleEditor,tool:state.tool};
}
