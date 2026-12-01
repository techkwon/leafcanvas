import assert from 'node:assert/strict';
import { measureWebSize } from './measure-web-size.mjs';
const sizes=await measureWebSize(new URL('../dist/',import.meta.url));
for(const [key,limit] of [['core',650000],['codecs',400000],['initialJs',200000]]) {
 console.log(`${key}: ${sizes[key]} / ${limit} 바이트(gzip)`);
 assert(sizes[key]<=limit,`${key} 크기 예산 초과`);
}
