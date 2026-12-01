// Restricted validator for Chromium-generated PDFs, not a general PDF reader.
// Skip streams by their direct byte Length, and ignore strings/comments, so
// document text and image bytes cannot inflate the page count. No content output.
import {readFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
export function chromiumPageCount(bytes) {
 if(bytes.length>256*1024*1024||!bytes.subarray(0,5).equals(Buffer.from('%PDF-')))throw Error('PDF 형식 오류');
 const data=bytes.toString('latin1');
 if(!data.trimEnd().endsWith('%%EOF'))throw Error('PDF 끝 기록 누락');
 const tokens=[];let i=0;
 const space=c=>c!==undefined&&/[\x00\t\n\f\r ]/.test(c);
 const delimiter=c=>c===undefined||space(c)||'()<>[]{}/%'.includes(c);
 while(i<data.length) {
  if(space(data[i])){i++;continue;}
  if(data[i]==='%'){while(i<data.length&&data[i]!=='\n'&&data[i]!=='\r')i++;continue;}
  if(data[i]==='('){let depth=1;i++;while(i<data.length&&depth){if(data[i]==='\\'){i+=2;continue;}if(data[i]==='(')depth++;if(data[i]===')')depth--;i++;}if(depth)throw Error('PDF 문자열 손상');tokens.push('string');continue;}
  if(data[i]==='<'&&data[i+1]!=='<'){const end=data.indexOf('>',i+1);if(end<0)throw Error('PDF 문자열 손상');i=end+1;tokens.push('string');continue;}
  if(data.startsWith('<<',i)||data.startsWith('>>',i)){tokens.push(data.slice(i,i+2));i+=2;continue;}
  if('[]{}'.includes(data[i])){tokens.push(data[i++]);continue;}
  const start=i++;
  while(i<data.length&&!delimiter(data[i]))i++;
  const token=data.slice(start,i);
  if(token==='stream') {
   // Chromium emits direct stream lengths. Refuse other writers rather than guess.
   const begin=tokens.lastIndexOf('<<'),lengthIndex=tokens.lastIndexOf('/Length');
   if(begin<0||lengthIndex<begin||!/^\d+$/.test(tokens[lengthIndex+1])||tokens[lengthIndex+2]==='0')throw Error('지원하지 않는 PDF 스트림');
   const length=Number(tokens[lengthIndex+1]);
   if(data[i]==='\r')i++;if(data[i]!=='\n')throw Error('PDF 스트림 손상');i++;
   i+=length;if(i>data.length)throw Error('PDF 스트림 크기 오류');
   while(space(data[i]))i++;
   if(!data.startsWith('endstream',i))throw Error('PDF 스트림 끝 오류');i+=9;
  } else tokens.push(token);
  if(tokens.length>4000000)throw Error('PDF 구조 크기 초과');
 }
 let pages=0,maxCount=0,catalog=false;
 for(let n=0;n<tokens.length;n++) {
  if(tokens[n]==='/ObjStm')throw Error('압축 객체 PDF는 지원하지 않습니다.');
  if(tokens[n]==='/Type'&&tokens[n+1]==='/Page')pages++;
  if(tokens[n]==='/Type'&&tokens[n+1]==='/Catalog')catalog=true;
  if(tokens[n]==='/Count'&&/^\d+$/.test(tokens[n+1]))maxCount=Math.max(maxCount,Number(tokens[n+1]));
 }
 if(!catalog||!pages||maxCount!==pages)throw Error('PDF 쪽 트리 불일치');
 return pages;
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href) {
 try {const pages=chromiumPageCount(await readFile(process.argv[2]));const expected=Number(process.argv[3]);if(!Number.isSafeInteger(expected)||expected<1||pages!==expected)throw Error('PDF 쪽 수 불일치');console.log(JSON.stringify({pages,pass:true}));}
 catch {console.log(JSON.stringify({pass:false}));process.exitCode=1;}
}
