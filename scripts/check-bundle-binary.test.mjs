import test from 'node:test';
import assert from 'node:assert/strict';
import {expectedNsisBinary,verifyNsisBinary} from './check-bundle-binary.mjs';
const original=Buffer.from('prefix__TAURI_BUNDLE_TYPE_VAR_UNKsuffix__TAURI_BUNDLE_TYPE_VAR_NSS');
test('NSIS changes only the unique unknown marker, preserving other constants',()=>{
 const bundled=Buffer.from('prefix__TAURI_BUNDLE_TYPE_VAR_NSSsuffix__TAURI_BUNDLE_TYPE_VAR_NSS');
 assert(verifyNsisBinary(original,bundled));
 assert(!verifyNsisBinary(original,original));
 for(const offset of [0,original.length-1]){
   const changed=Buffer.from(bundled);changed[offset]^=1;
   assert(!verifyNsisBinary(original,changed));
 }
 assert(!verifyNsisBinary(original,Buffer.concat([bundled,Buffer.from([0])])));
});
test('absent or duplicate patch markers fail closed',()=>{
 assert.throws(()=>expectedNsisBinary(Buffer.from('other')));
 assert.throws(()=>expectedNsisBinary(Buffer.concat([original,original])));
});
