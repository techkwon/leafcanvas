export function hitObject(target:EventTarget|null):string|null {
  return target instanceof Element?target.closest('[data-lc-id]')?.getAttribute('data-lc-id')??null:null;
}
export function selectedBox(stage:HTMLElement,viewport:HTMLElement,id:string) {
  const element=stage.querySelector(`[data-lc-id="${id}"]`);if(!element)return null;
  const b=element.getBoundingClientRect(),v=viewport.getBoundingClientRect();
  return {left:b.left-v.left,top:b.top-v.top,width:b.width,height:b.height};
}
