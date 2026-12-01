import test from 'node:test';
import assert from 'node:assert/strict';
import { JSDOM } from 'jsdom';
import { canvasPoint, fitView, openView, zoomAt, safeSvg, localBlob, externalLink } from '../src/view.ts';
import { MediaSession } from '../src/media.ts';
const dom=new JSDOM();
globalThis.DOMParser=dom.window.DOMParser;
const media={entry:1,start:3,end:6,size:3,compressed:false,kind:'PNG',mime:'image/png'};
test('음수 좌표의 맞춤과 포인터 기준 확대·제한',()=>{
 const view=fitView([-100,-50,200,100],800,600);
 assert.equal(view.x+(-100+100)*view.scale,400);
 const point={x:155,y:97};const next=zoomAt(view,2,point.x,point.y);
 assert.equal((point.x-next.x)/next.scale,(point.x-view.x)/view.scale);
 assert.equal(zoomAt(view,1e9,0,0).scale,8);
 assert.equal(zoomAt(view,1e-9,0,0).scale,.05);
});
test('놓은 화면 위치를 이동하고 확대된 시트 좌표로 변환',()=>{
 const bounds={left:40,top:72,right:800,bottom:600},view={x:-30,y:58,scale:2};
 assert.deepEqual(canvasPoint(bounds,view,120,210),{x:55,y:40});
 assert.equal(canvasPoint(bounds,view,120,55),undefined);
 assert.equal(canvasPoint(bounds,view,NaN,210),undefined);
});
test('로컬 미디어 범위·MIME·압축·범위 초과를 검증',async()=>{
 const file=new File([Uint8Array.from([0,1,2,3,4,5,6])],'합성');
 assert.deepEqual([...new Uint8Array(await localBlob(file,media).arrayBuffer())],[3,4,5]);
 assert.equal(localBlob(file,media).type,'image/png');
 for(const bad of [{start:-1},{end:8},{start:NaN},{compressed:true}])assert.throws(()=>localBlob(file,{...media,...bad}));
});
test('외부 링크는 명시적인 http(s) 주소만 허용',()=>{
 assert.equal(externalLink('https://example.test/a'),'https://example.test/a');
 for(const value of ['javascript:alert(1)','file:///tmp/a','data:text/html,x','https://user:password@example.test','/relative'])assert.equal(externalLink(value),null);
});
test('외부 링크는 네이티브 확인에 위임하거나 브라우저에서 직접 승인을 받는다',async t=>{
 const previous=Object.getOwnPropertyDescriptor(globalThis,'window');
 const answers=[false,Promise.resolve(false),true];
 const confirm=t.mock.fn(()=>answers.shift());
 const open=t.mock.fn();
 Object.defineProperty(globalThis,'window',{configurable:true,value:{confirm,open}});
 t.after(()=>{
   if(previous)Object.defineProperty(globalThis,'window',previous);
   else Reflect.deleteProperty(globalThis,'window');
 });
 const file=new File([],'합성');
 const url='https://example.test/media';
 const nativeOpen=t.mock.fn(async(_url:string)=>{});
 const native=new MediaSession(file,{openLink:nativeOpen} as any);
 await native.openLink(url);
 assert.deepEqual(nativeOpen.mock.calls[0].arguments,[url]);
 assert.equal(confirm.mock.callCount(),0);
 assert.equal(open.mock.callCount(),0);

 const web=new MediaSession(file,{} as any);
 await web.openLink(url);
 await web.openLink(url);
 assert.equal(open.mock.callCount(),0);
 await web.openLink(url);
 assert.deepEqual(open.mock.calls[0].arguments,[url,'_blank','noopener,noreferrer']);
 web.dispose();
 await web.openLink(url);
 assert.equal(confirm.mock.callCount(),3);
 assert.equal(open.mock.callCount(),1);
});
test('SVG는 외부 요청·실행을 거부하고 로컬 이미지 참조를 비활성화',()=>{
 const svg=safeSvg('<svg xmlns="http://www.w3.org/2000/svg"><g clip-path="url(#mask)"><image href="lcmedia:3"/></g></svg>');
 assert.equal(svg.querySelector('image').getAttribute('href'),null);
 assert.equal(svg.querySelector('image').getAttribute('data-lc-entry'),'3');
 for(const body of ['<script/>','<image href="https://example.test/a"/>','<g onclick="x()"/>','<g style="fill:url(https://example.test)"/>','<foreignObject><iframe xmlns="http://www.w3.org/1999/xhtml"/></foreignObject>'])assert.throws(()=>safeSvg(`<svg xmlns="http://www.w3.org/2000/svg">${body}</svg>`));
 assert.throws(()=>safeSvg('<!DOCTYPE svg [<!ENTITY x "x">]><svg xmlns="http://www.w3.org/2000/svg"/>'));
});
test('HEIF·JP2는 디코더나 파일 읽기 없이 자리 표시',async()=>{
 const session=new MediaSession(new File([],'합성'),{media(){throw new Error('읽으면 안 됨');},tiff(){throw new Error('해독하면 안 됨');}} as any);
 for(const kind of ['HEIF','JP2'])await assert.rejects(session.picture({...media,kind}),/자리 표시/);
 session.dispose();await assert.rejects(session.blob(media),/닫힌/);
});
test('문서·시트 교체 시 객체 URL 해제, 늦은 작업의 URL 생성 거부',()=>{
 const session=new MediaSession(new File([],'합성'),{} as any);
 const a=session.url(new Blob(['합성']));assert(a.startsWith('blob:'));
 session.dispose();session.dispose();assert.throws(()=>session.url(new Blob([])),/닫힌/);
});

test('손상 PDF의 외부 라이브러리 오류는 한국어 안내로 표시',async()=>{
 const session=new MediaSession(new File([new Uint8Array([37,80,68,70])],'합성'),{} as any);
 await assert.rejects(session.picture({...media,start:0,end:4,size:4,kind:'PDF',mime:'application/pdf'}),{message:'PDF를 표시할 수 없습니다.'});
 session.dispose();
});
test('큰 시트는 왼쪽 위에서 읽을 수 있는 배율로 처음 보인다',()=>{
 assert.deepEqual(openView([0,0,400,300],800,600),fitView([0,0,400,300],800,600));
 const large=openView([-200,100,20000,9000],800,600);
 assert.equal(large.scale,.25);
 assert.equal(large.x+(-200)*large.scale,40);
 assert.equal(large.y+100*large.scale,40);
 assert.ok(fitView([-200,100,20000,9000],800,600).scale<.25);
});
