import type { Op } from './backend/types.ts';
export async function imageOp(file:File,sheet:string,x:number,y:number):Promise<Op> {
  if(file.size>16*1024*1024)throw new Error('그림은 16MB 이하만 추가할 수 있습니다.');
  const bytes=new Uint8Array(await file.arrayBuffer());
  const png=bytes.length>=24&&bytes.slice(0,8).every((v,n)=>v===[137,80,78,71,13,10,26,10][n]);
  const jpeg=bytes[0]===255&&bytes[1]===216;
  if(!png&&!jpeg)throw new Error('PNG·JPEG 그림만 추가할 수 있습니다.');
  const bitmap=await createImageBitmap(new Blob([bytes],{type:png?'image/png':'image/jpeg'}));
  try {const ratio=Math.min(1,320/Math.max(bitmap.width,bitmap.height));return {op:'AddImage',sheet,x,y,w:bitmap.width*ratio,h:bitmap.height*ratio,source:Array.from(bytes)};}
  finally {bitmap.close();}
}
