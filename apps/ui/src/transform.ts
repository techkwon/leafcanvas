export function screenDelta(dx:number,dy:number,scale:number):[number,number] {
  if(!Number.isFinite(scale)||scale<=0)throw new Error('확대 비율이 올바르지 않습니다.');
  return [dx/scale,dy/scale];
}
