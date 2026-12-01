import { atlasDimensions, iconCell, iconLocations } from './icon-atlases.ts';

const atlases=[
  new URL('./assets/cozy-startup-icons.webp',import.meta.url).href,
  new URL('./assets/cozy-editor-icons.webp',import.meta.url).href,
];

interface IconProps { size?:number; class?:string }

function icon(index:number) {
  const [group,x,y]=iconLocations[index];
  const [width,height]=atlasDimensions[group];
  return function CozyIcon({size=24,class:className=''}:IconProps) {
    return <span aria-hidden="true" class={`cozy-icon ${className}`.trim()} style={{
      display:'inline-block',flexShrink:0,width:size,height:size,verticalAlign:'middle',pointerEvents:'none',
      backgroundImage:`url(${atlases[group]})`,backgroundRepeat:'no-repeat',
      backgroundSize:`${width/iconCell*100}% ${height/iconCell*100}%`,
      backgroundPosition:`${(x-iconCell/2)/(width-iconCell)*100}% ${(y-iconCell/2)/(height-iconCell)*100}%`,
    }}/>;
  };
}

export const Leaf=icon(0);
export const FolderOpen=icon(1);
export const FileText=icon(2);
export const Printer=icon(3);
export const ListChecks=icon(4);
export const X=icon(5);
export const Keyboard=icon(6);
export const Info=icon(7);
export const MousePointer2=icon(8);
export const Hand=icon(9);
export const Type=icon(10);
export const Shapes=icon(11);
export const ImagePlus=icon(12);
export const Undo2=icon(13);
export const Redo2=icon(14);
export const Save=icon(15);
export const Download=icon(16);
export const FileDown=icon(17);
export const Lock=icon(18);
export const Unlock=icon(19);
export const Pencil=icon(20);
export const Trash2=icon(21);
export const ShieldCheck=icon(22);
export const LockKeyhole=icon(23);
export const Minus=icon(24);
export const Plus=icon(25);
export const Maximize=icon(26);
export const CircleAlert=icon(27);
export const Check=icon(28);
export const CircleCheck=icon(29);
