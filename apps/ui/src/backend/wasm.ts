import type { Backend, Info, SheetSvg, PrintPage, ObjectInfo, Unsupported, Method, Reply, EditResult, SavePart } from './types.ts';
interface Session {
  worker: Worker;
  pending: Map<number, { resolve: (value: any) => void; reject: (error: Error) => void }>;
  file?: File;
}
export class WasmBackend implements Backend {
  private active: Session | null = null;
  private candidate: Session | null = null;
  private spare: Session | null = null;
  private next = 0;
  private call<T>(method: Method, ...args: unknown[]): Promise<T> {
    if (!this.active) return Promise.reject(new Error('열린 문서가 없습니다.'));
    return this.request(this.active, method, ...args);
  }
  private request<T>(session: Session, method: Method, ...args: unknown[]): Promise<T> {
    return new Promise((resolve, reject) => {
      const id = ++this.next;
      session.pending.set(id, { resolve, reject });
      try { session.worker.postMessage({ id, method, args }); }
      catch { session.pending.delete(id); reject(new Error('문서 요청을 전달하지 못했습니다.')); }
    });
  }
  private createSession(): Session {
    const worker = new Worker(new URL('../worker.ts', import.meta.url), { type: 'module' });
    const session: Session = { worker, pending: new Map() };
    worker.onmessage = ({data}: MessageEvent<Reply>) => {
      const request = session.pending.get(data.id);
      if (!request) return;
      session.pending.delete(data.id);
      if (data.file) session.file = data.file;
      if (data.error) request.reject(new Error(data.error)); else request.resolve(data.value);
    };
    worker.onerror = () => this.dispose(session);
    worker.onmessageerror = () => this.dispose(session);
    return session;
  }
  prepare() {
    if (this.spare || this.active || this.candidate) return;
    try { this.spare = this.createSession(); }
    catch { /* File opening can still create a worker on demand. */ }
  }
  async open(file: File): Promise<Info> {
    if (this.candidate) this.dispose(this.candidate);
    const session = this.spare ?? this.createSession();
    this.spare = null;
    this.candidate = session;
    try {
      const info = await this.request<Info>(session, 'open', file);
      if (this.candidate !== session) throw new Error('문서 작업이 종료되었습니다.');
      // Commit only after parsing succeeds; failed replacements retain the
      // original document and its edits in their existing worker.
      const previous = this.active;
      this.active = session;
      this.candidate = null;
      if (previous) this.dispose(previous);
      return info;
    } catch (error) {
      this.dispose(session);
      throw error;
    }
  }
  documentFile() { return this.active?.file ?? null; }
  info() { return this.call<Info>('info'); }
  enableKeynotePlacement(id:string) { return this.call<Info>('enableKeynotePlacement',id); }
  enableKeynoteResize(id:string) { return this.call<Info>('enableKeynoteResize',id); }
  enableLayoutText() { return this.call<Info>('enableLayoutText'); }
  layoutText(id:string) { return this.call<string>('layoutText',id); }
  enableKeynoteMove() { return this.call<Info>('enableKeynoteMove'); }
  sheetSvg(n: number) { return this.call<SheetSvg>('sheetSvg', n); }
  objects(n: number) { return this.call<ObjectInfo[]>('objects', n); }
  printPage(n: number) { return this.call<PrintPage>('printPage', n); }
  unsupported() { return this.call<Unsupported[]>('unsupported'); }
  media(entry: number) { return this.call<Uint8Array>('media', entry); }
  tiff(bytes: Uint8Array) { return this.call<Uint8Array>('tiff', bytes); }
  replay(ops: string) { return this.call<EditResult>('replay', ops); }
  savePlan() { return this.call<SavePart[]>('savePlan'); }
  private dispose(session: Session) {
    if (this.active === session) this.active = null;
    if (this.candidate === session) this.candidate = null;
    if (this.spare === session) this.spare = null;
    session.worker.terminate();
    for (const request of session.pending.values()) request.reject(new Error('문서 작업이 종료되었습니다.'));
    session.pending.clear();
  }
  close() {
    if (this.candidate) this.dispose(this.candidate);
    if (this.active) this.dispose(this.active);
    if (this.spare) this.dispose(this.spare);
  }
}

