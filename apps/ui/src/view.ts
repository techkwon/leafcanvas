import type { Media } from './backend/types.ts';
export interface View { x: number; y: number; scale: number }
export function canvasPoint(
  bounds:Pick<DOMRect,'left'|'top'|'right'|'bottom'>|undefined, view:View, x:number, y:number,
) {
  if(!bounds||!(x>=bounds.left&&x<=bounds.right&&y>=bounds.top&&y<=bounds.bottom))return;
  return {x:(x-bounds.left-view.x)/view.scale,y:(y-bounds.top-view.y)/view.scale};
}
export function zoomAt(view: View, factor: number, x: number, y: number): View {
  const scale = Math.min(8, Math.max(0.05, view.scale * factor));
  return { x: x - (x-view.x)*scale/view.scale, y: y - (y-view.y)*scale/view.scale, scale };
}
export function fitView(box: readonly number[], width: number, height: number): View {
  const scale = Math.min(2, Math.max(0.05, Math.min((width-80)/box[2],(height-80)/box[3])));
  return { x: (width-box[2]*scale)/2-box[0]*scale, y: (height-box[3]*scale)/2-box[1]*scale, scale };
}
// A sheet is first shown whole. One too large to read that way starts at its
// top-left corner at a quarter size instead; "화면에 맞추기" still shows all of it.
export function openView(box: readonly number[], width: number, height: number): View {
  const whole = fitView(box, width, height);
  if (whole.scale >= 0.25) return whole;
  return { x: 40-box[0]*0.25, y: 40-box[1]*0.25, scale: 0.25 };
}
export function localBlob(file: File, media: Media): Blob {
  if (media.compressed || !Number.isSafeInteger(media.start) || !Number.isSafeInteger(media.end) || media.start<0 || media.end<media.start || media.end>file.size) throw new Error('미디어 범위가 올바르지 않습니다.');
  return file.slice(media.start, media.end, media.mime);
}
export function externalLink(value: string): string | null {
  try { const url=new URL(value); return ['http:','https:'].includes(url.protocol) && !url.username && !url.password ? url.href : null; }
  catch { return null; }
}
// Reject active SVG rather than trying to repair arbitrary supplied markup.
export function safeSvg(xml: string): SVGSVGElement {
  if (/<!DOCTYPE|<!ENTITY/i.test(xml)) throw new Error('안전하지 않은 그림입니다.');
  const document = new DOMParser().parseFromString(xml,'image/svg+xml');
  const allowed=new Set(['svg','g','path','rect','ellipse','circle','line','polyline','polygon','defs','clipPath','linearGradient','stop','text','title','metadata','image','foreignObject','div','p','span','br']);
  if (document.querySelector('parsererror') || document.documentElement.localName!=='svg') throw new Error('그림 형식이 올바르지 않습니다.');
  for (const element of [document.documentElement,...document.documentElement.querySelectorAll('*')]) {
    if (!allowed.has(element.localName) || !['http://www.w3.org/2000/svg','http://www.w3.org/1999/xhtml'].includes(element.namespaceURI??'')) throw new Error('안전하지 않은 그림 요소입니다.');
    for (const attribute of [...element.attributes]) {
      const name=attribute.localName.toLowerCase();
      if (name.startsWith('on') || ['src','srcset','base'].includes(name)) throw new Error('안전하지 않은 그림 속성입니다.');
      if (name==='href') {
        if (!/^lcmedia:\d+$/.test(attribute.value)) throw new Error('외부 그림 주소를 차단했습니다.');
        element.setAttribute('data-lc-entry',attribute.value.slice(8)); element.removeAttributeNode(attribute);
      }
      if (/(?:url\s*\(|@import|expression\s*\(|-moz-binding)/i.test(attribute.value) && !/^url\(#[\w-]+\)$/.test(attribute.value)) throw new Error('외부 그림 자원을 차단했습니다.');
    }
  }
  return document.importNode(document.documentElement,true) as unknown as SVGSVGElement;
}
