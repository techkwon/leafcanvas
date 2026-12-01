// Run in Ego Lite against the built app. The bridge represents a synthetic document.
import assert from 'node:assert/strict';

export function installSheetRecoveryBridge() {
  let pending=true;
  const probe=window.sheetRecoveryQa={opens:0,sheetAttempts:[],reviews:0,release:null};
  const info={format:'IWA',kind:'Spreadsheet',estimated:false,objectCount:2,sheets:[{id:'1',objectCount:1},{id:'2',objectCount:1}]};
  const sheet=label=>({svg:`<svg xmlns="http://www.w3.org/2000/svg"><text x="4" y="20">${label}</text></svg>`,viewBox:[0,0,180,90],objectIds:[]});
  window.__TAURI__={
    core:{async invoke(command,args) {
      if(command==='desktop_auto_pdf')return null;
      if(command==='desktop_take_path'){
        if(!pending)return null;
        pending=false;
        return 'C:/QA/sheet-recovery.numbers';
      }
      if(command==='desktop_open'){
        probe.opens++;
        return {token:'1',name:'sheet-recovery.numbers',revision:0,size:100,info};
      }
      if(command==='desktop_close')return;
      if(command==='desktop_query'){
        if(args.method==='objects')return [];
        if(args.method==='unsupported'){probe.reviews++;return [];}
        if(args.method==='sheet_svg'){
          probe.sheetAttempts.push(args.n);
          const attempt=probe.sheetAttempts.filter(n=>n===args.n).length;
          if(args.n===0&&attempt===1)throw new Error('합성 시트 응답 실패');
          if((args.n===0&&attempt===2)||(args.n===1&&attempt===1)){
            if(args.n===0)await new Promise(resolve=>{probe.release=resolve;});
            return {...sheet('표시할 수 없는 시트'),svg:'<svg>'};
          }
          return sheet(args.n===0?'복구한 첫 시트':'두 번째 시트');
        }
      }
      throw new Error(`Unexpected mock command ${command}`);
    },convertFileSrc(){throw new Error('This synthetic document has no media');}},
    event:{async listen(){return ()=>{};}}
  };
}

// An image read may finish after an overlapping sheet query commits a new canvas.
export function installNativeSheetDropBridge() {
  const info={format:'IWA',kind:'Spreadsheet',estimated:false,objectCount:0,sheets:[{id:'1',objectCount:0},{id:'2',objectCount:0}]};
  let pending='C:/QA/positioned-drop.numbers',fileReady;
  let revision=0;
  const canvas=document.createElement('canvas');
  canvas.width=canvas.height=2;
  const bytes=Uint8Array.from(atob(canvas.toDataURL('image/png').split(',')[1]),character=>character.charCodeAt(0));
  const probe=window.sheetDropQa={replays:[],sheetWaiting:false,imageWaiting:false,releaseSheet:null,releaseImage:null,
    drop(ticket) {
      pending={name:'positioned.png',mime:'image/png',ticket,position:[180*devicePixelRatio,130*devicePixelRatio]};
      fileReady();
    },
  };
  window.__TAURI__={
    core:{async invoke(command,args) {
      if(command==='desktop_auto_pdf')return null;
      if(command==='desktop_take_path'){
        const result=pending;pending=null;return result;
      }
      if(command==='desktop_take_image'){
        if(args.ticket==='delayed'){
          probe.imageWaiting=true;
          await new Promise(resolve=>{probe.releaseImage=resolve;});
        }
        return bytes.buffer.slice(0);
      }
      if(command==='desktop_open')return {token:'1',name:'positioned-drop.numbers',revision:0,size:100,info};
      if(command==='desktop_close')return;
      if(command==='desktop_replay'){
        probe.replays.push(JSON.parse(args.ops));
        return {revision:++revision,info,creationPaths:[]};
      }
      if(command==='desktop_query'){
        if(args.method==='objects'||args.method==='unsupported')return [];
        if(args.method==='sheet_svg'){
          if(args.n===1&&!probe.sheetWaiting){
            probe.sheetWaiting=true;
            await new Promise(resolve=>{probe.releaseSheet=resolve;});
          }
          return {svg:`<svg xmlns="http://www.w3.org/2000/svg"><text x="4" y="20">합성 시트 ${args.n+1}</text></svg>`,
            viewBox:[0,0,400,220],objectIds:[]};
        }
      }
      throw new Error(`Unexpected mock command ${command}`);
    },convertFileSrc(){throw new Error('This synthetic document has no media');}},
    event:{async listen(name,ready){if(name==='lc-path-ready')fileReady=ready;return ()=>{};}}
  };
}

export async function exerciseNativeSheetDrop(page) {
  await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent==='합성 시트 1');
  await page.evaluate(()=>document.querySelectorAll('.sheets [role=tab]')[1].click());
  await page.waitForFunction(()=>window.sheetDropQa.sheetWaiting&&document.querySelector('.stage svg')?.textContent==='합성 시트 1');
  await page.evaluate(()=>window.sheetDropQa.drop('delayed'));
  await page.waitForFunction(()=>window.sheetDropQa.imageWaiting);
  await page.evaluate(()=>window.sheetDropQa.releaseSheet());
  await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent==='합성 시트 2'&&
    document.querySelector('.sheets [aria-selected=true]')?.textContent==='시트 2'&&!document.querySelector('.edit-toolbar button:last-child')?.disabled);
  await page.evaluate(()=>window.sheetDropQa.releaseImage());
  await page.waitForFunction(()=>window.sheetDropQa.replays.length||document.querySelector('[role=alert]')?.textContent.includes('그림을 다시 놓아 주세요.'));
  const delayed=await page.evaluate(()=>({
    sheets:window.sheetDropQa.replays.flat().map(op=>op.sheet),
    message:document.querySelector('[role=alert]')?.textContent??'',
  }));
  await page.waitForFunction(()=>!document.querySelector('.edit-toolbar button:last-child')?.disabled);
  await page.evaluate(()=>window.sheetDropQa.drop('current'));
  await page.waitForFunction(count=>window.sheetDropQa.replays.flat().length>count,delayed.sheets.length);
  const current=await page.evaluate(()=>window.sheetDropQa.replays.at(-1).at(-1).sheet);
  return {delayed,current};
}

export async function checkNativeSheetDrop(task,url) {
  const page=task.page('p1');
  const {identifier}=await page.cdp('Page.addScriptToEvaluateOnNewDocument',{source:`(${installNativeSheetDropBridge.toString()})();`});
  try {
    await page.goto(url);
    const {delayed,current}=await exerciseNativeSheetDrop(page);
    assert.deepEqual(delayed.sheets,[]);
    assert.match(delayed.message,/시트가 바뀌었습니다/);
    assert.equal(current,2);
  } finally {
    await page.cdp('Page.removeScriptToEvaluateOnNewDocument',{identifier});
  }
}

export async function checkSheetRecovery(task,url) {
  const page=task.page('p1');
  const {identifier}=await page.cdp('Page.addScriptToEvaluateOnNewDocument',{source:`(${installSheetRecoveryBridge.toString()})();`});
  const retry='loc=role:button[name="시트 다시 불러오기"]';
  const tabs='.sheets [role=tab]';
  try {
    await page.goto(url);
    await page.waitForSelector(retry);
    await page.waitForFunction(()=>window.sheetRecoveryQa.reviews===1);
    assert.equal(await page.evaluate(()=>document.querySelector('.filename')?.textContent),'sheet-recovery.numbers');
    assert.equal(await page.evaluate(()=>document.querySelector('.edit-toolbar > button:last-of-type')?.disabled),true);
    await page.click(retry);
    await page.waitForFunction(()=>!!window.sheetRecoveryQa.release&&document.querySelector('.welcome button')?.disabled);
    assert.match(await page.evaluate(()=>document.querySelector('.welcome [role=status]')?.textContent),/불러오는 중/);
    await page.evaluate(()=>window.sheetRecoveryQa.release());
    await page.waitForFunction(()=>!document.querySelector('.welcome button')?.disabled);
    assert.equal(await page.evaluate(()=>!!document.querySelector('.stage svg')),false);
    await page.press(retry,'Enter');
    await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent==='복구한 첫 시트');
    assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('role')),'tab');
    assert.equal(await page.evaluate(()=>!!document.querySelector('#sheet-unavailable-title')),false);

    await page.click(`${tabs} >> nth=1`);
    await page.waitForSelector('[role=alert]');
    assert.equal(await page.evaluate(()=>document.querySelector('.stage svg')?.textContent),'복구한 첫 시트');
    assert.equal(await page.evaluate(()=>document.querySelector('[aria-selected=true]')?.textContent),'시트 1');
    await page.click(`${tabs} >> nth=1`);
    await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent==='두 번째 시트');
    assert.equal(await page.evaluate(()=>!!document.querySelector('[role=alert]')),false);
    assert.deepEqual(await page.evaluate(()=>({opens:window.sheetRecoveryQa.opens,attempts:window.sheetRecoveryQa.sheetAttempts})),{opens:1,attempts:[0,0,0,1,1]});
    console.log('첫 시트 오류·재시도, 정상 시트 보존, 문서 재열기 없는 복구 통과');
  } finally {
    await page.cdp('Page.removeScriptToEvaluateOnNewDocument',{identifier});
  }
}

export function installEditRefreshBridge() {
  const original='편집 전 합성 문장';
  const trial=new URL(location.href).searchParams.has('trial');
  let pending=true;
  const probe=window.editRefreshQa={value:original,replays:0,opens:0,infoCalls:0,saves:[],faults:[],rejectReplay:false,requestedSheets:[]};
  let info={format:'IWA',kind:'Spreadsheet',estimated:false,objectCount:1,sheets:[{id:'1',objectCount:1}]};
  if(trial)info={...info,kind:'Document',readOnly:true,layoutTextTargets:['10']};
  window.__TAURI__={
    core:{async invoke(command,args) {
      if(command==='desktop_auto_pdf')return null;
      if(command==='desktop_take_path'){
        if(!pending)return null;
        pending=false;
        return 'C:/QA/edit-refresh.numbers';
      }
      if(command==='desktop_open'){
        probe.opens++;
        return {token:'1',name:'edit-refresh.numbers',revision:0,size:100,info};
      }
      if(command==='desktop_pick_file')return 'C:/QA/unsaved-replacement.numbers';
      if(command==='desktop_replay'){
        if(probe.rejectReplay)throw new Error('합성 편집 반영 거부');
        probe.replays++;
        probe.value=JSON.parse(args.ops).at(-1)?.text??original;
        return {revision:probe.replays,info,creationPaths:[]};
      }
      if(command==='desktop_enable_layout_text'){
        info={...info,layoutTextEnabled:true,sheets:[{id:'2',objectCount:0},...info.sheets]};
        return info;
      }
      if(command==='desktop_save'){probe.saves.push(probe.value);return true;}
      if(command==='desktop_close')return;
      if(command==='desktop_query'){
        if(args.method==='sheet_svg')probe.requestedSheets.push(args.n);
        if(probe.faults[0]===args.method){probe.faults.shift();throw new Error('합성 화면 조회 실패');}
        if(args.method==='info'){probe.infoCalls++;return info;}
        if(args.method==='unsupported')return [];
        if(args.method==='objects')return [{id:'10',kind:'text',text:probe.value}];
        if(args.method==='sheet_svg')return {
          svg:`<svg xmlns="http://www.w3.org/2000/svg"><g data-lc-id="10"><rect width="180" height="90" fill="white"/><text x="4" y="20">${probe.value}</text></g></svg>`,
          viewBox:[0,0,180,90],objectIds:['10'],
        };
      }
      throw new Error(`Unexpected mock command ${command}`);
    },convertFileSrc(){throw new Error('This synthetic document has no media');}},
    event:{async listen(){return ()=>{};}}
  };
}

export async function checkEditRefreshRecovery(task,url) {
  const page=task.page('p1');
  const {identifier}=await page.cdp('Page.addScriptToEvaluateOnNewDocument',{source:`(${installEditRefreshBridge.toString()})();`});
  const text='편집을 반영한 합성 문장';
  const draft='textarea[aria-label="글 내용"]';
  const retry='loc=role:button[name="시트 다시 불러오기"]';
  const sheet='loc=role:tab[name="시트 1"]';
  const button=name=>`loc=role:button[name="${name}"]`;
  const scene='.stage [data-lc-id="10"]';
  try {
    await page.goto(url);
    await page.waitForSelector(scene);
    await page.click(scene);
    await page.click(button('글 고치기'));
    await page.fill(draft,text);
    await page.evaluate(()=>{window.editRefreshQa.rejectReplay=true;});
    await page.click(button('반영'));
    await page.waitForSelector('[role=alert]');
    assert.equal(await page.evaluate(()=>document.querySelector('textarea')?.value),text);
    assert.equal(await page.evaluate(()=>!!document.querySelector('#sheet-unavailable-title')),false);
    await page.evaluate(()=>{
      window.editRefreshQa.rejectReplay=false;
      window.editRefreshQa.faults=['sheet_svg'];
    });
    await page.click(button('반영'));
    await page.waitForSelector(retry);
    await page.waitForFunction(()=>!document.querySelector('.edit-toolbar > button:last-of-type')?.disabled);
    const state=await page.evaluate(()=>({
      canvas:!!document.querySelector('.stage svg'),draft:!!document.querySelector('textarea'),
      dirty:!!document.querySelector('.doc-title .badge.warn'),
      undo:document.querySelector('.edit-toolbar button[title^="실행 취소"]').disabled,
      add:document.querySelector('button[aria-label="글상자 넣기"]').disabled,
      replays:window.editRefreshQa.replays,
    }));
    assert.deepEqual(state,{canvas:false,draft:false,dirty:true,undo:true,add:true,replays:1});
    await page.click(button('파일 열기'));
    await page.waitForSelector('.discard-dialog');
    await page.click(button('계속 편집'));
    await page.waitForFunction(()=>!document.querySelector('.discard-dialog')&&!!document.querySelector('#sheet-unavailable-title'));
    await page.press(sheet,'Control+s');
    await page.waitForFunction(()=>window.editRefreshQa.saves.length===1&&!document.querySelector('.doc-title .badge.warn'));
    assert.deepEqual(await page.evaluate(()=>window.editRefreshQa.saves),[text]);
    await page.evaluate(()=>{window.editRefreshQa.faults=['objects'];});
    await page.click(retry);
    await page.waitForFunction(()=>window.editRefreshQa.faults.length===0&&document.querySelector('.welcome button')?.disabled===false);
    assert.equal(await page.evaluate(()=>!!document.querySelector('.stage svg')),false);
    await page.press(retry,'Enter');
    await page.waitForFunction(text=>document.querySelector('.stage svg')?.textContent===text,text);
    assert.equal(await page.evaluate(()=>!!document.querySelector('#sheet-unavailable-title')),false);
    assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('role')),'tab');
    await page.evaluate(()=>{window.editRefreshQa.faults=['sheet_svg'];});
    await page.click(button('실행 취소'));
    await page.waitForSelector(retry);
    assert.equal(await page.evaluate(()=>window.editRefreshQa.value),'편집 전 합성 문장');
    assert.equal(await page.evaluate(()=>!!document.querySelector('.doc-title .badge.warn')),true);
    await page.click(retry);
    await page.waitForFunction(()=>document.querySelector('.stage svg')?.textContent==='편집 전 합성 문장');
    await page.click(button('다시 실행'));
    await page.waitForFunction(text=>document.querySelector('.stage svg')?.textContent===text&&!document.querySelector('.doc-title .badge.warn'),text);
    assert.deepEqual(await page.evaluate(()=>({opens:window.editRefreshQa.opens,replays:window.editRefreshQa.replays,infoCalls:window.editRefreshQa.infoCalls})),{opens:1,replays:3,infoCalls:0});

    // Pages and Keynote are view-only: the experimental edit entry points stay hidden.
    await page.goto(new URL('?trial',url).href);
    await page.waitForSelector(scene);
    assert.equal(await page.evaluate(()=>[...document.querySelectorAll('button')].some(b=>/시험/.test(b.textContent))),false);
    console.log('편집 거부의 초안 보존, 반영·실행 취소 뒤 화면 실패, 사본 저장·복구, 시험 편집 진입점 숨김 통과');
  } finally {
    await page.cdp('Page.removeScriptToEvaluateOnNewDocument',{identifier});
  }
}
