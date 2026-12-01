import { readFile } from 'node:fs/promises';
const lock=JSON.parse(await readFile(new URL('../package-lock.json',import.meta.url),'utf8'));
const permitted=new Set(['MIT','Apache-2.0','BSD-2-Clause','BSD-3-Clause','ISC','Zlib','Unicode-3.0']);
const failures=[];let count=0;
for(const [path,p] of Object.entries(lock.packages)) {if(!path)continue;count++;const license=p.license??'';if(!permitted.has(license)&&license!=='(MIT OR Apache-2.0)'&&license!=='(MIT AND Zlib)')failures.push({path,license});}
console.log({packages:count,failures});if(failures.length)process.exitCode=1;

