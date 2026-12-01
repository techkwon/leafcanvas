// Execute the real generated WASM in Node with a synchronous range-reader shim.
// This checks the ABI and CLI parity; it is NOT a browser/worker acceptance test.
import {readFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {inflateSync} from 'node:zlib';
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

