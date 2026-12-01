// Execute the real generated WASM in Node with a synchronous range-reader shim.
// This checks the ABI and CLI parity; it is NOT a browser/worker acceptance test.
import {readFile,writeFile,mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {inflateSync,inflateRawSync,deflateRawSync,crc32} from 'node:zlib';
import init,{open} from '../generated/core/lc_wasm.js';
import initCodec,{tiff_png} from '../generated/codecs/lc_codecs.js';
const root=new URL('../../../',import.meta.url);
// Test slices expose bytes directly so the worker-style reader can stay synchronous.
globalThis.Blob=class {constructor(parts){this.bytes=Buffer.concat(parts.map(part=>part.bytes));}};
globalThis.FileReaderSync=class {readAsArrayBuffer(blob){return Uint8Array.from(blob.bytes).buffer;}};
await init({module_or_path:await readFile(new URL('../generated/core/lc_wasm_bg.wasm',import.meta.url))});
for(const name of ['media.numbers','legacy-model.numbers','estimated.pages','estimated.key']) {
 const file=new URL(`fixtures/synthetic/${name}`,root);
 const bytes=await readFile(file);let reads=0;
 const viewer=open({name,size:bytes.length,slice(start,end){reads++;assert(start>=0&&end<=bytes.length);return {bytes:bytes.subarray(start,end)};}});
 try {
  const info=JSON.parse(viewer.info());
  const cli=JSON.parse(execFileSync(fileURLToPath(new URL('target/release/leafcanvas.exe',root)),['info',fileURLToPath(file),'--json','--redact'],{encoding:'utf8'}));
  const model=cli['문서'];
  const count=['도형수','이미지수','그룹수','표수','동영상·소리수','차트수'].reduce((n,key)=>n+model[key],0);
  assert.equal(info.objectCount,count);assert.equal(info.sheets.length,model['시트수']);assert.equal(info.estimated,cli['추정 보기']);
  for(let n=0;n<info.sheets.length;n++) {
   const rendered=JSON.parse(viewer.sheetSvg(n));assert(rendered.svg.includes('<svg'));
   const objects=JSON.parse(viewer.objects(n));assert(Array.isArray(objects));
   const printed=JSON.parse(viewer.printPage(n));
   assert.deepEqual(printed.sheet,rendered);
   assert.deepEqual(printed.pictures,objects.flatMap(({id,size,source,poster,playable,webUrl})=>{
    const media=playable||webUrl?poster:source;
    return media?[{id,size,media}]:[];
   }));
  }
  assert.throws(()=>viewer.sheetSvg(9999));assert.throws(()=>viewer.printPage(9999));assert.throws(()=>viewer.media(999999));
  console.log(`${name}: WASM/CLI 객체 ${count}개·시트 ${info.sheets.length}개 일치, 범위읽기 ${reads}회`);
 }finally{viewer.free();}
}
// A document delivered inside an ordinary ZIP: the worker rebuilds it and the
// page slices media and unchanged save ranges from the rebuilt File.
globalThis.File=class {constructor(parts,name){this.bytes=Buffer.concat(parts.map(part=>Buffer.from(part.buffer??part,part.byteOffset??0,part.byteLength)));this.name=name;this.size=this.bytes.length;}slice(start,end){assert(start>=0&&end<=this.size);return {bytes:this.bytes.subarray(start,end)};}};
function zipEntries(bytes){
 const end=bytes.lastIndexOf(Buffer.from('PK','latin1'));const count=bytes.readUInt16LE(end+10);let p=bytes.readUInt32LE(end+16);const out=[];
 for(let n=0;n<count;n++){
  const method=bytes.readUInt16LE(p+10),packed=bytes.readUInt32LE(p+20),nameLength=bytes.readUInt16LE(p+28),extra=bytes.readUInt16LE(p+30),comment=bytes.readUInt16LE(p+32),local=bytes.readUInt32LE(p+42);
  const name=bytes.toString('utf8',p+46,p+46+nameLength);const data=local+30+bytes.readUInt16LE(local+26)+bytes.readUInt16LE(local+28);
  const stored=bytes.subarray(data,data+packed);out.push({name,bytes:method===8?inflateRawSync(stored):stored});p+=46+nameLength+extra+comment;
 }
 return out;
}
function zip(items){
 const locals=[],central=[];let offset=0;
 for(const {name,bytes} of items){
  const title=Buffer.from(name,'utf8'),packed=deflateRawSync(bytes),head=Buffer.alloc(30);
  head.write('PK','latin1');head.writeUInt16LE(20,4);head.writeUInt16LE(8,8);head.writeUInt16LE(0x21,12);head.writeUInt32LE(crc32(bytes),14);head.writeUInt32LE(packed.length,18);head.writeUInt32LE(bytes.length,22);head.writeUInt16LE(title.length,26);
  const entry=Buffer.alloc(46);entry.write('PK','latin1');entry.writeUInt16LE(20,4);entry.writeUInt16LE(20,6);head.copy(entry,8,6,30);entry.writeUInt32LE(offset,42);
  locals.push(head,title,packed);central.push(entry,title);offset+=30+title.length+packed.length;
 }
 const directory=Buffer.concat(central),end=Buffer.alloc(22);end.write('PK','latin1');end.writeUInt16LE(items.length,8);end.writeUInt16LE(items.length,10);end.writeUInt32LE(directory.length,12);end.writeUInt32LE(offset,16);
 return Buffer.concat([...locals,directory,end]);
}
const scratch=await mkdtemp(join(tmpdir(),'lc-wasm-wrapped-'));
try {
 const cli=fileURLToPath(new URL('target/release/leafcanvas.exe',root));
 for(const [name,target] of [['text.numbers',101],['media.numbers',null]]) {
  const plain=await readFile(new URL(`fixtures/synthetic/${name}`,root));
  const direct=open(new File([plain],name));
  const expected=JSON.parse(direct.info());assert.equal(direct.unwrappedFile(),undefined);direct.free();
  const junk=[{name:'__MACOSX/._x',bytes:Buffer.from('x')},{name:'.DS_Store',bytes:Buffer.from('y')}];
  const index=zipEntries(plain).filter(item=>item.name.startsWith('Index/'));
  const forms={
   file:[{name:'안쪽.numbers',bytes:plain},...junk],
   folder:[...zipEntries(plain).map(item=>({name:`안쪽.numbers/${item.name}`,bytes:item.bytes})),...junk],
   bundle:[{name:'안쪽.numbers/Index.zip',bytes:zip(index)},...zipEntries(plain).filter(item=>!item.name.startsWith('Index/')).map(item=>({name:`안쪽.numbers/${item.name}`,bytes:item.bytes})),...junk],
  };
  for(const [form,items] of Object.entries(forms)) {
   const wrapper=zip(items);
   const viewer=open(new File([wrapper],'받은 파일.zip'));
   try {
    const file=viewer.unwrappedFile();
    assert(file,'감싼 문서는 다시 만든 문서 파일을 돌려줌');assert.equal(file.name,'받은 파일.numbers');
    if(form==='file')assert(file.bytes.equals(plain));
    assert.deepEqual(JSON.parse(viewer.info()),expected);
    const pictures=JSON.parse(viewer.objects(0)).filter(object=>object.source&&!object.source.compressed);
    for(const {source} of pictures) {
     const bytes=file.slice(source.start,source.end).bytes;
     assert.equal(bytes.length,source.size);
     if(source.kind==='PNG')assert.deepEqual([...bytes.subarray(0,4)],[137,80,78,71]);
    }
    if(name==='media.numbers')assert(pictures.length>0);
    if(target) {
     const ops=[{op:'SetText',id:target,text:'감싼 문서 편집',collapse_runs:true}];
     viewer.replay(JSON.stringify(ops));
     const saved=Buffer.concat(viewer.savePlan().map(part=>part.bytes?Buffer.from(part.bytes):file.slice(part.offset,part.offset+part.len).bytes));
     const input=join(scratch,`${form}.zip`),output=join(scratch,`${form}.numbers`),expect=join(scratch,`${form}.json`);
     await writeFile(input,wrapper);await writeFile(output,saved);await writeFile(expect,JSON.stringify(ops));
     const report=JSON.parse(execFileSync(cli,['verify',input,output,'--expect',expect,'--json'],{encoding:'utf8'}));
     assert.equal(report.L0,false);for(const level of ['L1','L2','L3'])assert.equal(report[level],true);
     const reopened=JSON.parse(execFileSync(cli,['info',output,'--json','--redact'],{encoding:'utf8'}));
     assert.equal(reopened['형식'],'IWA');assert.equal(reopened['감싼 형태'],undefined);
     // An empty log restores the rebuilt original as one unchanged range.
     viewer.replay('[]');
     assert.deepEqual(viewer.savePlan().map(part=>[part.offset,part.len]),[[0,file.size]]);
    }
   } finally {viewer.free();}
   console.log(`${name} zip(${form}): 다시 만든 문서로 열기·미디어 범위${target?'·편집 저장 L1–L3':''} 통과`);
  }
 }
 const text=await readFile(new URL('fixtures/synthetic/text.numbers',root));
 assert.throws(()=>open(new File([zip([{name:'a.numbers',bytes:text},{name:'b.numbers',bytes:text}])],'둘.zip')),/여러 개/);
 const damaged=zip([{name:'a.numbers',bytes:text}]);damaged[50]^=0x40;
 assert.throws(()=>open(new File([damaged],'손상.zip')),/손상/);
 console.log('zip 안 문서 여러 개·손상: 한국어 오류로 거부');
} finally {await rm(scratch,{recursive:true,force:true});}
await initCodec({module_or_path:await readFile(new URL('../generated/codecs/lc_codecs_bg.wasm',import.meta.url))});
const bytes=Buffer.alloc(124);bytes.write('II');bytes.writeUInt16LE(42,2);bytes.writeUInt32LE(8,4);bytes.writeUInt16LE(9,8);
let offset=10;
for(const [tag,type,value] of [[256,4,2],[257,4,1],[258,3,8],[259,3,1],[262,3,1],[273,4,122],[277,3,1],[278,4,1],[279,4,2]]) {
 bytes.writeUInt16LE(tag,offset);bytes.writeUInt16LE(type,offset+2);bytes.writeUInt32LE(1,offset+4);bytes.writeUInt32LE(value,offset+8);offset+=12;
}
bytes[122]=40;bytes[123]=180;
const png=Buffer.from(tiff_png(bytes));assert.deepEqual([...png.subarray(0,8)],[137,80,78,71,13,10,26,10]);
assert.equal(png.readUInt32BE(16),2);assert.equal(png.readUInt32BE(20),1);
const idat=[];for(let p=8;p<png.length;){const length=png.readUInt32BE(p);if(png.toString('ascii',p+4,p+8)==='IDAT')idat.push(png.subarray(p+8,p+8+length));p+=length+12;}
const row=inflateSync(Buffer.concat(idat));assert.equal(row.length,3);
const pixels=[];
assert(row[0]<=4,'PNG 필터 범위');
for(let x=0;x<2;x++){const left=pixels[x-1]??0;const predictor=row[0]===1||row[0]===4?left:row[0]===3?Math.floor(left/2):0;pixels.push((row[x+1]+predictor)%256);}
assert.deepEqual(pixels,[40,180]);assert.throws(()=>tiff_png(Uint8Array.from([0,0,0,0])));
console.log('별도 코덱 WASM: TIFF→PNG 크기·픽셀 일치, 미지원 거부 통과');

