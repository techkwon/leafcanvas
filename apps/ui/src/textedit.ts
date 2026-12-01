export function refusalReason(code:string|null|undefined):string {
  if(!code)return '';
  if(code==='text-shape')return '글자 수와 줄바꿈·탭을 유지하고, 길이가 같은 글자로 바꿔 주세요.';
  if(code==='word-body-single-change')return '이 Pages 문서는 사본당 본문 한 글자만 바꿀 수 있습니다.';
  return ({'locked':'잠긴 객체입니다. 먼저 잠금을 풀어 주세요.','group-child':'그룹 안의 개별 객체는 편집할 수 없습니다.','merge-archive':'병합 또는 중복 기록이 있는 객체입니다.','locked-content':'링크·첨부·필드가 든 글은 편집할 수 없습니다.','mixed-run':'서식이 섞인 글입니다. 첫 구간 서식으로 합친 뒤 고칠 수 있습니다.','formula-cell':'수식 셀은 편집할 수 없습니다.','out-of-domain':'입력 값이 허용 범위를 벗어났습니다.','no-evidence':'이 객체의 편집 방법은 확인되지 않았습니다.','no-safe-exemplar':'안전하게 본뜰 객체가 없어 추가할 수 없습니다. 최소 구성 저장은 차단되었습니다.','kind-read-only':'이 문서 종류는 읽기 전용입니다.','invalid-image':'올바른 PNG·JPEG 파일을 골라 주세요.','file-bytes-required':'그림 파일을 다시 골라 주세요.'} as Record<string,string>)[code]??'이 편집은 지원하지 않습니다.';
}
export function editError(error:unknown):string {
  const message=typeof error==='string'?error:error instanceof Error?error.message:'';
  const code=message.match(/편집 거부: ([a-z-]+)/)?.[1];
  return code?refusalReason(code):/[가-힣]/.test(message)?message:'편집을 처리하지 못했습니다.';
}
