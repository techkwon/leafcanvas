type OpenPicker=(options:{
  multiple:boolean;
  types:{description:string;accept:Record<string,string[]>}[];
})=>Promise<FileSystemFileHandle[]>;

export function browserOpenPicker() {
  const pick=(window as Window&{showOpenFilePicker?:OpenPicker}).showOpenFilePicker;
  if(!pick)return;
  return async():Promise<File|null>=>{
    const [handle]=await pick.call(window,{
      multiple:false,
      types:[{description:'호환 문서',accept:{'application/octet-stream':['.numbers','.pages','.key','.zip']}}],
    }).catch(error=>{
      if(error instanceof DOMException&&error.name==='AbortError')return [];
      throw error;
    });
    return handle?handle.getFile():null;
  };
}
