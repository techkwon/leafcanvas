// Tauri vendor platform.rs:344-360: the NSIS packager changes UNK to NSS.
// Require exactly that single marker patch; compare every other byte as well.
import {readFile} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
export function expectedNsisBinary(original){
  const marker=Buffer.from('__TAURI_BUNDLE_TYPE_VAR_UNK');
  const index=original.indexOf(marker);
  if(index<0||original.indexOf(marker,index+1)>=0)throw new Error('묶음 표식 개수 불일치');
  const expected=Buffer.from(original);
  expected.write('NSS',index+marker.length-3,'ascii');
  return expected;
}
export function verifyNsisBinary(original,bundled){
  return expectedNsisBinary(original).equals(bundled);
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  try{
    const pass=verifyNsisBinary(await readFile(process.argv[2]),await readFile(process.argv[3]));
    console.log(JSON.stringify({pass,marker_changes:3}));if(!pass)process.exitCode=1;
  }catch{console.log('{"pass":false}');process.exitCode=1;}
}
