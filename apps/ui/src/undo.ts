import type { Op } from './backend/types.ts';
// A history entry is a successful user transaction. The core always replays the
// complete prefix against the original, keeping legacy logical IDs stable.
export class History {
  private entries: {id:number;ops:Op[]}[]=[];
  private cursor=0;
  // IDs never repeat after branching: a reused cursor index is not a saved edit.
  private nextId=1;
  private savedId=0;
  private downloadId:number|null=null;
  private get positionId() { return this.cursor===0?0:this.entries[this.cursor-1].id; }
  get dirty() { return this.positionId!==this.savedId; }
  markSaved() { this.savedId=this.positionId;this.downloadId=null; }
  get awaitingDownload() { return this.dirty&&this.downloadId===this.positionId; }
  recordDownloadRequest() { this.downloadId=this.positionId; }
  dismissDownloadRequest() { this.downloadId=null; }
  confirmDownload() {
    if(!this.awaitingDownload)return false;
    this.markSaved();
    return true;
  }
  get canUndo() { return this.cursor>0; }
  get canRedo() { return this.cursor<this.entries.length; }
  get ops():Op[] { return this.entries.slice(0,this.cursor).flatMap(entry=>entry.ops); }
  candidate(ops:Op[]) { return [...this.ops,...ops]; }
  commit(ops:Op[]) { this.entries=this.entries.slice(0,this.cursor);this.entries.push({id:this.nextId++,ops});this.cursor++; }
  undoCandidate() { return this.entries.slice(0,Math.max(0,this.cursor-1)).flatMap(entry=>entry.ops); }
  redoCandidate() { return this.entries.slice(0,Math.min(this.entries.length,this.cursor+1)).flatMap(entry=>entry.ops); }
  undo() { if(this.canUndo)this.cursor--; }
  redo() { if(this.canRedo)this.cursor++; }
}
export function encodeOps(ops:Op[]):string {
  // IDs are strings in JS so that u64 IDs never lose precision. Emit only these
  // validated identifier properties as JSON integers for serde's u64 fields.
  for(const op of ops) for(const key of ['id','sheet','table']) if(op[key]!==undefined&&!/^[1-9][0-9]{0,19}$/.test(String(op[key])))throw new Error('객체 식별자가 올바르지 않습니다.');
  return JSON.stringify(ops).replace(/"(id|sheet|table)":"([1-9][0-9]{0,19})"/g,'"$1":$2');
}
