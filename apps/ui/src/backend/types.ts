export interface Media { entry: number; start: number; end: number; size: number; compressed: boolean; kind: string; mime: string }
export type Op = { op: string; id?: string; sheet?: string; table?: string; [key: string]: unknown };
export interface CellInfo { row:number; col:number; text:string; formula:boolean; control?:{kind:'checkbox'|'rating'|'popup'; value:boolean|number|null; count?:number}|null; refusal:string|null }
export interface SaveRange { offset:number; len:number; bytes?:never }
export interface SaveBytes { bytes:Uint8Array; offset?:never; len?:never }
export type SavePart = SaveRange | SaveBytes;
export interface EditResult { info:Info; creationPaths:{id:string;path:string;strategy:string;l4:string}[] }
export interface ObjectInfo { rotation?:number; flips?:[boolean,boolean]; position?:[number,number]|null; permissions?:Record<string,string|null>; text?:string; cells?:CellInfo[]; id: string; kind: string; size: [number,number] | null; locked: boolean; source?: Media | null; poster?: Media | null; gallery?: Media[] | null; webUrl?: string | null; playable?: boolean }
export interface Info { format: string; kind: string; estimated: boolean; hasFormulaResults?:boolean; readOnly?:boolean; savedPreviewOnly?:boolean; primarySlides?:boolean; keynotePlacementTargets?:string[]; keynotePlacementTarget?:string|null; keynoteResizeTargets?:string[]; keynoteResizeTarget?:string|null; layoutTextTargets?:string[]; layoutTextEnabled?:boolean; keynoteMoveAvailable?:boolean; keynoteMoveEnabled?:boolean; objectCount: number; sheets: { id: string; objectCount: number; name?: string|null; insertions?:{text:string|null;image:string|null} }[] }
export interface SheetSvg { svg: string; viewBox: [number,number,number,number]; objectIds: string[] }
export interface PrintPicture { id: string; size: [number,number] | null; media: Media }
export interface PrintPage { sheet: SheetSvg; pictures: PrintPicture[] }
export interface Unsupported { objectId: string; sheetId: string | null; kind: string; reason: string; bbox: [number,number,number,number] | null }
export interface PdfSelection { automatic?:boolean; save(): Promise<boolean>; cancel?(): Promise<boolean>; discard(): Promise<void> }
export interface IncomingFile { file:File; position?:readonly [number,number] }
export interface Backend {
  pickPdf?(): Promise<PdfSelection|null>;
  autoPdf?(): Promise<'original'|'a4'|null>;
  finishPdf?(success:boolean,openFailed?:boolean): Promise<void>;
  pickFile?(): Promise<File|null>;
  takeFile?(): Promise<IncomingFile|null>;
  onFile?(ready:()=>void): Promise<()=>void>;
  onCloseRequested?(ready:()=>void): Promise<()=>void>;
  closeWindow?(): Promise<void>;
  saveNative?(name:string): Promise<boolean>;
  mediaUrl?(entry:number): string;
  /** Desktop: `[start, end)` of a stored media entry, at most 1 MiB per call. */
  mediaRange?(entry:number,start:number,end:number): Promise<Uint8Array>;
  openLink?(url:string): Promise<void>;
  open(file: File): Promise<Info>;
  /** Web: the rebuilt document when the opened file was a ZIP around it. Media and save ranges refer to this file. */
  documentFile?(): File|null;
  info(): Promise<Info>;
  enableKeynotePlacement(id:string): Promise<Info>;
  enableKeynoteResize(id:string): Promise<Info>;
  enableLayoutText(): Promise<Info>;
  layoutText(id:string): Promise<string>;
  enableKeynoteMove(): Promise<Info>;
  sheetSvg(n: number): Promise<SheetSvg>;
  printPage(n: number): Promise<PrintPage>;
  objects(n: number): Promise<ObjectInfo[]>;
  unsupported(): Promise<Unsupported[]>;
  media(entry: number): Promise<Uint8Array>;
  tiff(bytes: Uint8Array): Promise<Uint8Array>;
  replay(ops: string): Promise<EditResult>;
  savePlan(): Promise<SavePart[]>;
  close(): void;
}
export type Method = 'open' | 'info' | 'enableKeynotePlacement' | 'enableKeynoteResize' | 'enableLayoutText' | 'layoutText' | 'enableKeynoteMove' | 'sheetSvg' | 'printPage' | 'objects' | 'unsupported' | 'media' | 'tiff' | 'replay' | 'savePlan';
export interface Request { id: number; method: Method; args: unknown[] }
export interface Reply { id: number; value?: unknown; error?: string; file?: File }
