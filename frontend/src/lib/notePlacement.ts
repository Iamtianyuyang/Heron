import type { Bounds } from "./blockDrawing";
import { overlap } from "./blockTools";

/** Page fractions for PDF, offsets from the source for flowing text. No note content. */
export interface MarginPosition {
  page: number;
  x: number;
  y: number;
  width: number;
  inline?: boolean;
}

export interface NoteSurface {
  page: number;
  paper: Bounds;
  view: Bounds;
  anchor: number;
  blocked: (box:Bounds) => boolean;
  inline?: boolean;
}

// Keep ordinary research notes readable in a printed margin. Extremely long
// cards still have the dock and the explicit expand control.
export const MAX_NOTE_LINES = 14;

export function readMarginPositions(entries:unknown) {
  const result=new Map<string,MarginPosition>();
  if (!Array.isArray(entries)) return result;
  for (const entry of entries) {
    if (!Array.isArray(entry) || typeof entry[0] !== "string" || !entry[0] || entry[0].length>512) continue;
    const value=entry[1];
    if (!value || ![value.page,value.x,value.y,value.width].every(Number.isFinite)) continue;
    const {page,x,y,width}=value;
    if (!Number.isSafeInteger(page) || page<0 || x<0 || x>1 || width<=0 || width>1) continue;
    if (page===0 ? Math.abs(y)>1 : y<0 || y>1) continue;
    result.set(entry[0],{page,x,y,width,...(value.inline===true ? {inline:true} : {})});
  }
  return result;
}

export function saveMarginPosition(box:Bounds, area:NoteSurface):MarginPosition {
  const {paper,page}=area;
  const width=paper.right-paper.left;
  return {
    page, x:(box.left-paper.left)/width, width:(box.right-box.left)/width,
    y:(box.top-(page===0 ? area.anchor : paper.top))/(paper.bottom-paper.top),
    ...(area.inline ? {inline:true} : {}),
  };
}

export function preferredBox(position:MarginPosition,area:NoteSurface) {
  const {paper,page}=area;
  const width=paper.right-paper.left;
  return {
    left:paper.left+position.x*width,
    top:(page===0 ? area.anchor : paper.top)+position.y*(paper.bottom-paper.top),
    width:area.inline ? Math.min(640,Math.max(240,position.width*width)) : Math.min(204,Math.max(70,position.width*width)),
  };
}

const clamp=(n:number,lo:number,hi:number)=>Math.max(lo,Math.min(n,hi));

/** Find the nearest clear sheet space. Check the exact drop first, then the
 * two margins, nearby rows and obstacle edges. This only samples cached ink. */
export function fitMarginDrop(area:NoteSurface, others:Bounds[], wanted:{left:number;top:number;width:number},
  heightFor:(width:number)=>number, visible?:Bounds) {
  const {paper,view}=area;
  const left=Math.max(paper.left+2,view.left+6);
  const right=Math.min(paper.right-8,view.right-26);
  const top=Math.max(paper.top,view.top)+8;
  const bottom=Math.min(paper.bottom,view.bottom)-8;
  let best:Bounds|undefined;
  let score=Infinity;
  const ideal=area.inline ? clamp(wanted.width,240,640) : clamp(wanted.width,70,204);
  if (area.inline) {
    const width=ideal;
    const height=heightFor(width);
    if (width>right-left || height>bottom-top) return;
    const xLimit=right-width;
    const yLimit=bottom-height;
    const xBase=clamp(wanted.left,left,xLimit);
    const yBase=clamp(wanted.top,top,yLimit);
    const withinViewport=(top:number)=>
      !visible || (top>=visible.top-.01 && top+height<=visible.bottom+.01);
    const isFree=(l:number,t:number)=>withinViewport(t) &&
      !others.some(r=>overlap({left:l,top:t,right:l+width,bottom:t+height},r,8)) &&
      !area.blocked({left:l,top:t,right:l+width,bottom:t+height});
    if (isFree(xBase,yBase)) return {left:xBase,top:yBase,right:xBase+width,bottom:yBase+height};
    // A one-line editorial callout must sit in a narrow gap between printed
    // lines. An 8px drag grid can skip every legal row, so search this shape
    // at pixel precision, nearest first. The loops stop once their remaining
    // distance cannot beat the best landing already found.
    const xs:number[]=[left,right-width];
    const ys:number[]=[top,bottom-height];
    for(let d=0;xBase-d>=left-.01;d+=2)xs.push(xBase-d);
    for(let d=2;xBase+d<=right-width+.01;d+=2)xs.push(xBase+d);
    for(let d=0;yBase-d>=top-.01;d++)ys.push(yBase-d);
    for(let d=1;yBase+d<=bottom-height+.01;d++)ys.push(yBase+d);
    xs.sort((a,b)=>Math.abs(a-xBase)-Math.abs(b-xBase));
    ys.sort((a,b)=>Math.abs(a-yBase)-Math.abs(b-yBase));
    for(const t of ys) {
      const vertical=Math.abs(t-wanted.top);
      if(vertical>=score) break;
      if(!withinViewport(t)) continue;
      for(const l of xs) {
        const cost=Math.hypot(l-wanted.left,t-wanted.top);
        if(cost>=score) continue;
        if(l<left || l>right-width || t<top || t>bottom-height) continue;
        const box={left:l,top:t,right:l+width,bottom:t+height};
        if(others.some(r=>overlap(box,r,8)) || area.blocked(box)) continue;
        if(cost<.01) return box;
        best=box;
        score=cost;
      }
    }
    return best;
  }
  // Shrink to a legible column only when the original width will not fit.
  const widths=new Set([ideal,Math.max(70,ideal-16),Math.max(70,ideal-32),70]);
  for (const width of widths) {
    const penalty=(ideal-width)*.72;
    if (width>right-left || penalty>=score) continue;
    const height=heightFor(width);
    if (height>bottom-top) continue;
    const x=clamp(wanted.left,left,right-width);
    const y=clamp(wanted.top,top,bottom-height);
    const xs=new Set([x,left,right-width]);
    const ys=new Set([y,top,bottom-height]);
    for (const r of others) {
      ys.add(r.top-height-8); ys.add(r.bottom+8);
      xs.add(r.left-width-8); xs.add(r.right+8);
    }
    for(let d=8;d<=112;d+=8) {
      xs.add(x+d); xs.add(x-d);
      ys.add(y+d); ys.add(y-d);
    }
    for (const t of ys) {
      if(t<top || t>bottom-height || Math.abs(t-wanted.top)+penalty>=score) continue;
      // During a drag the whole note must remain under the reader's scroll
      // viewport. Merely intersecting it would allow the card to hide behind
      // the document header, where its centre and controls are unreachable.
      if(visible && (t<visible.top-.01 || t+height>visible.bottom+.01))continue;
      for (const l of xs) {
        if(l<left || l>right-width) continue;
        const cost=Math.hypot(l-wanted.left,t-wanted.top)+penalty;
        if(cost>=score) continue;
        const box={left:l,top:t,right:l+width,bottom:t+height};
        if (others.some(r=>overlap(box,r,8)) || area.blocked(box)) continue;
        if (cost<.01) return box;
        best=box;
        score=cost;
      }
    }
  }
  return best;
}

// CardPins uses a single 18px title, 3px gap and 2px + 4px padding.
// Use this same bound for live, clamped and restored note bodies.
export function noteHeight(lines:number, inline=false) { return (inline ? 6 : 27) + 18*lines; }

/** Preserve a drop if a shorter preview fits there. Search other slots only
 * after trying the exact point, both during the drag and after a reload. */
export function fitNoteAt(area:NoteSurface, others:Bounds[], wanted:{left:number;top:number;width:number},
  lines:number, measured?:{width:number;height:number}, visible?:Bounds) {
  const minimum=area.inline ? 1 : 2;
  const count=clamp(lines,minimum,MAX_NOTE_LINES);
  const height=(width:number,n:number)=>measured && Math.abs(measured.width-width)<.25
    ? Math.min(noteHeight(n,!!area.inline),measured.height) : noteHeight(n,!!area.inline);
  const {paper,view}=area;
  const {left,top,width}=wanted;
  const right=left+width;
  const bottom=Math.min(paper.bottom,view.bottom)-8;
  if (left>=Math.max(paper.left+2,view.left+6)-.01 && right<=Math.min(paper.right-8,view.right-26)+.01 &&
      top>=Math.max(paper.top,view.top)+8-.01 && (!visible || top<visible.bottom)) {
    for(let n=count;n>=minimum;n--){
      const box={left,top,right,bottom:top+height(width,n),lines:n};
      if(box.bottom>bottom+.01 || (visible && box.bottom<=visible.top))continue;
      if(!others.some(r=>overlap(box,r,8)) && !area.blocked(box))return {...box,...(area.inline ? {inline:true} : {})};
    }
  }
  for(const n of count>minimum && !area.inline ? [count,minimum] : [count]){
    const box=fitMarginDrop(area,others,wanted,w=>height(w,n),visible);
    if(box)return {...box,lines:n,...(area.inline ? {inline:true} : {})};
  }
}
