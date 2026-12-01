import type { Backend, SavePart } from './backend/types.ts';
const workbookExtension='.numbers';
const isWorkbookName=(name:string)=>name.length>workbookExtension.length&&name.toLowerCase().endsWith(workbookExtension);

export function buildBlob(file:File,parts:SavePart[]):Blob {
  const blobs:BlobPart[]=parts.map(p=>{
    if(p.bytes instanceof Uint8Array)return p.bytes as Uint8Array<ArrayBuffer>;
    if(typeof p.offset!=='number'||typeof p.len!=='number'||!Number.isSafeInteger(p.offset)||!Number.isSafeInteger(p.len)||p.offset<0||p.len<0||p.offset+p.len>file.size)throw new Error('저장 범위가 올바르지 않습니다.');
    return file.slice(p.offset,p.offset+p.len);
  });
  return new Blob(blobs,{type:'application/octet-stream'});
}
export function download(blob:Blob,name:string) {
  const url=URL.createObjectURL(blob),link=document.createElement('a');link.href=url;link.download=name;
  document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(url),1000);
}
export async function saveFile(file:File,backend:Backend,isCurrent=()=>true,options:{keynotePlacement?:boolean;keynoteResize?:boolean;keynoteMove?:boolean;layoutText?:boolean}={}):Promise<'saved'|'download-requested'> {
  const ensureCurrent=()=>{
    if(!isCurrent())throw new Error('저장 중 문서가 바뀌었습니다. 다시 저장해 주세요.');
  };
  if(options.keynotePlacement&&!/\.key$/i.test(file.name))throw new Error('그림 배치 시험본은 .key 사본으로 저장해야 합니다.');
  if(options.keynoteResize&&!/\.key$/i.test(file.name))throw new Error('그림 크기 시험본은 .key 사본으로 저장해야 합니다.');
  if(options.keynoteMove&&!/\.key$/i.test(file.name))throw new Error('이동 시험본은 .key 사본으로 저장해야 합니다.');
  if(options.layoutText&&!/\.(pages|key)$/i.test(file.name))throw new Error('글 편집 시험본은 원래 문서 형식으로 저장해야 합니다.');
  const name=options.keynotePlacement?file.name.replace(/(\.key)$/i,' - 그림 배치 시험본$1'):
    options.keynoteResize?file.name.replace(/(\.key)$/i,' - 그림 크기 시험본$1'):
    options.layoutText?file.name.replace(/(\.(?:pages|key))$/i,' - 글 편집 시험본$1'):
    options.keynoteMove?file.name.replace(/\.key$/i,' - 이동 시험본.key'):
    `${file.name.replace(/\.[^.]+$/,'')} - 편집본${isWorkbookName(file.name)?file.name.slice(-workbookExtension.length):workbookExtension}`;
  ensureCurrent();
  if(backend.saveNative) {
    const saved=await backend.saveNative(name);
    if(!saved)throw new DOMException('저장을 취소했습니다.','AbortError');
    return 'saved';
  }
  // A browser save picker can truncate the selected file before returning its handle.
  const parts=await backend.savePlan();
  ensureCurrent();
  download(buildBlob(file,parts),name);
  return 'download-requested';
}
