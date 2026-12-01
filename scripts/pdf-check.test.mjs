import test from 'node:test';import assert from 'node:assert/strict';
import {chromiumPageCount} from './pdf-check.mjs';
function pdf(content,count=2){return Buffer.from(`%PDF-1.7\n1 0 obj << /Type /Catalog >> endobj\n2 0 obj << /Type /Pages /Count ${count} >> endobj\n3 0 obj << /Type /Page >> endobj\n4 0 obj << /Type /Page >> endobj\n${content}\n%%EOF`,'latin1');}
test('쪽 사전만 세고 본문 문자열·주석·이미지 스트림의 표식은 무시',()=>{
 const marker='/Type /Page';const stream=`5 0 obj << /Length ${marker.length} >> stream\n${marker}\nendstream endobj`;
 assert.equal(chromiumPageCount(pdf(`% /Type /Page\n(/Type /Page) <2f54797065202f50616765> ${stream}`)),2);
});
test('잘못된 머리·끝·쪽 트리·스트림·압축 객체는 성공으로 간주하지 않음',()=>{
 for(const bytes of [Buffer.from('garbage'),pdf('',3),pdf('').subarray(0,-5),pdf('<< /Length 10000 >> stream\na'),pdf('<< /Type /ObjStm >>')])assert.throws(()=>chromiumPageCount(bytes));
});
