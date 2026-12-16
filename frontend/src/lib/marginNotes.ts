import type { Bounds } from "./blockDrawing";
import type { TheoryRegion } from "./types";
import { overlap } from "./blockTools";
import { MAX_NOTE_LINES, fitNoteAt, noteHeight, preferredBox, type MarginPosition, type NoteSurface } from "./notePlacement";

interface InkBands {
  // One occupancy bit per 2×2 sample cell. Used for labels and internal whitespace.
  bits?: Uint8Array;
  // Cumulative occupied cells per sampled row. Clearance checks touch one entry
  // per row instead of walking every 2×2 cell in a note-sized rectangle.
  prefix?: Uint32Array;
  // 2D prefix sum of occupied cells. A clearance check is O(1) even on dense
  // math pages where columns of text would otherwise scan many sampled rows.
  sum?: Uint32Array;
  // Longest ink-free horizontal run (in 2×2 cells) for each sampled cell row.
  // A rectangle can only fit when every row it spans has a run at least as
  // wide, which lets placement skip hundreds of hopeless x probes.
  freeRun?: Uint16Array;
  width: number;
  left: Uint16Array;
  right: Uint16Array;
}

/** The text layer omits diagrams and scans. Keep a small occupancy map, never the original pixels. */
export function inkBands(rgba:Uint8ClampedArray, width:number, height:number):InkBands {
  const left = new Uint16Array(height).fill(width);
  const right = new Uint16Array(height);
  const stride = Math.ceil(width/2);
  const bits = new Uint8Array(Math.ceil(stride*Math.ceil(height/2)/8));
  for (let y=0; y<height; y++) {
    for (let x=0, i=4*y*width; x<width; x++,i+=4) {
      if (rgba[i+3] < 8 || Math.min(rgba[i],rgba[i+1],rgba[i+2]) >= 248) continue;
      if (x<left[y]) left[y]=x;
      right[y]=x+1;
      const index=(y>>1)*stride+(x>>1);
      bits[index>>3] |= 1 << (index&7);
    }
  }
  const rows = Math.ceil(height/2);
  const prefix = new Uint32Array(rows*(stride+1));
  const sum = new Uint32Array((rows+1)*(stride+1));
  const freeRun = new Uint16Array(rows);
  for (let y=0;y<rows;y++) {
    let count=0;
    let rowCount=0;
    let run=0;
    let longest=0;
    for (let x=0;x<stride;x++) {
      const index=y*stride+x;
      const occupied = (bits[index>>3] & (1<<(index&7))) ? 1 : 0;
      if (occupied) count++;
      rowCount += occupied;
      if (occupied) {
        run = 0;
      } else {
        run += 1;
        if (run > longest) longest = run;
      }
      prefix[y*(stride+1)+x+1]=count;
      sum[(y+1)*(stride+1)+x+1] = sum[y*(stride+1)+x+1] + rowCount;
    }
    freeRun[y] = longest;
  }
  return {width,left,right,bits,prefix,sum,freeRun};
}

/** Both the tested box and the PDF page use the same coordinate space. */
export function coversInk(box:Bounds, page:Bounds, bands:InkBands, gap=2) {
  if (!bands.bits) return true;
  const sx=bands.width/(page.right-page.left)/2;
  const sy=bands.left.length/(page.bottom-page.top)/2;
  const stride=Math.ceil(bands.width/2);
  const x0=Math.max(0,Math.floor((box.left-gap-page.left)*sx));
  const x1=Math.min(stride,Math.ceil((box.right+gap-page.left)*sx));
  const y0=Math.max(0,Math.floor((box.top-gap-page.top)*sy));
  const y1=Math.min(Math.ceil(bands.left.length/2),Math.ceil((box.bottom+gap-page.top)*sy));
  if (bands.bits && bands.sum) {
    if (x0 >= x1 || y0 >= y1) return false;
    const width = stride+1;
    const sum = bands.sum;
    return sum[y1*width+x1] - sum[y0*width+x1] - sum[y1*width+x0] + sum[y0*width+x0] > 0;
  }
  if (bands.prefix) {
    const row=bands.prefix;
    for (let y=y0;y<y1;y++) {
      const base=y*(stride+1);
      if (row[base+x1]-row[base+x0]>0) return true;
    }
    return false;
  }
  for (let y=y0;y<y1;y++) for(let x=x0;x<x1;x++) {
    const index=y*stride+x;
    if (bands.bits[index>>3] & (1 << (index&7))) return true;
  }
  return false;
}

const measured = new WeakMap<HTMLCanvasElement, {width:number;height:number;bands:InkBands}>();
export function pageInk(page:HTMLElement):InkBands | undefined {
  const paper = page.querySelector<HTMLCanvasElement>("canvas[data-paper-ready=true]");
  if (!paper?.width || !paper.height) return;
  const cached = measured.get(paper);
  if (cached && cached.width === paper.width && cached.height === paper.height) return cached.bands;
  const sample = document.createElement("canvas");
  const scale = Math.min(1, 512 / paper.width, 820 / paper.height);
  const width = sample.width = Math.max(1, Math.round(paper.width*scale));
  const height = sample.height = Math.max(1, Math.round(paper.height*scale));
  try {
    const ctx = sample.getContext("2d", {willReadFrequently:true});
    if (!ctx) return;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(paper,0,0,width,height);
    const bands = inkBands(ctx.getImageData(0,0,width,height).data,width,height);
    measured.set(paper,{width:paper.width,height:paper.height,bands});
    return bands;
  } catch {
    // If the raster cannot be read, never guess that a margin is empty.
    return;
  } finally {
    sample.width = sample.height = 0;
  }
}

export interface MarginBox extends Bounds { lines:number; inline?:boolean }
const GAP = 8;
const MIN = 70;
const MAX = 204;
const SEARCH_STEP = 4;
const WIDTHS = [204,196,188,180,172,164,156,148,140,132,124,116,108,100,92,84,78,70];
const INLINE_MIN = 240;
const INLINE_MAX = 640;
const INLINE_LEAD = 90;

function characterWidth(char:string) {
  if (char===" ") return 3.8;
  if (char==="\t") return 15;
  if (/[A-Z]/.test(char)) return 7.7;
  if (/[a-z0-9_]/.test(char)) return 6.7;
  return char.charCodeAt(0)>255 ? 12.2 : 7;
}

/**
 * Estimate the same wrap CardPins will perform at the proposed width. Latin
 * words stay intact, as they do with normal wrapping, while CJK phrases may
 * break between glyphs.
 */
export function estimateNoteLines(text:string,width:number,inline=false) {
  // Reserve two extra pixels for subpixel glyph widths and line-breaking
  // rules. Underestimating here would clip a line the user actually wrote.
  const capacity=Math.max(12,width-16);
  let lines=0;
  for (const paragraph of text.split(/\r?\n/)) {
    lines++;
    let used=inline ? INLINE_LEAD : 0;
    for (const token of paragraph.match(/[A-Za-z0-9_]+|[ \t]+|./gu) ?? []) {
      const width=Math.min(capacity*2,[...token].reduce((n,char)=>n+characterWidth(char),0));
      if (width<=capacity) {
        if (used>0 && used+width>capacity) { lines++; used=0; }
        used+=width;
      } else {
        for (const char of token) {
          const unit=characterWidth(char);
          const next=Math.min(capacity,unit);
          if (used>0 && used+next>capacity) { lines++; used=0; }
          used+=next;
        }
      }
    }
  }
  return Math.max(1,lines);
}

function textWidth(text:string) {
  return [...text].reduce((width,char)=>width+characterWidth(char),0);
}

function linesAt(text:string|undefined, requested:number, width:number) {
  return Math.min(MAX_NOTE_LINES,Math.max(2,text ? estimateNoteLines(text,width) : requested));
}

function wireSegments(path:SVGPathElement):Bounds[] {
  try {
    const total=path.getTotalLength();
    const matrix=path.getScreenCTM();
    if (!total || !matrix) return [];
    let previous=path.getPointAtLength(0).matrixTransform(matrix);
    const segments:Bounds[]=[];
    const count=Math.max(1,Math.ceil(total/6));
    for (let index=1;index<=count;index++) {
      const next=path.getPointAtLength(total*index/count).matrixTransform(matrix);
      segments.push({left:Math.min(previous.x,next.x),right:Math.max(previous.x,next.x),
        top:Math.min(previous.y,next.y),bottom:Math.max(previous.y,next.y)});
      previous=next;
    }
    return segments;
  } catch {
    return [path.getBoundingClientRect()];
  }
}

function wireBlockers(segments: Bounds[], view: Bounds): (box: Bounds) => boolean {
  if (!segments.length) return () => false;
  const CELL = 4;
  const GAP = 8;
  const originLeft = Math.floor((view.left - GAP) / CELL) * CELL - CELL;
  const originTop = Math.floor((view.top - GAP) / CELL) * CELL - CELL;
  const width = Math.min(1024, Math.max(1, Math.ceil((view.right - view.left + GAP * 2 + CELL * 2) / CELL)));
  const height = Math.min(1024, Math.max(1, Math.ceil((view.bottom - view.top + GAP * 2 + CELL * 2) / CELL)));
  const bits = new Uint8Array(width * height);
  for (const segment of segments) {
    const x0 = Math.max(0, Math.floor((Math.min(segment.left, segment.right) - originLeft) / CELL));
    const x1 = Math.min(width - 1, Math.floor((Math.max(segment.left, segment.right) - originLeft) / CELL));
    const y0 = Math.max(0, Math.floor((Math.min(segment.top, segment.bottom) - originTop) / CELL));
    const y1 = Math.min(height - 1, Math.floor((Math.max(segment.top, segment.bottom) - originTop) / CELL));
    for (let y = y0; y <= y1; y += 1) {
      for (let x = x0; x <= x1; x += 1) bits[y * width + x] = 1;
    }
  }
  const stride = width + 1;
  const prefix = new Uint32Array((height + 1) * stride);
  for (let y = 0; y < height; y += 1) {
    let row = 0;
    for (let x = 0; x < width; x += 1) {
      row += bits[y * width + x];
      prefix[(y + 1) * stride + x + 1] = prefix[y * stride + x + 1] + row;
    }
  }
  return (box: Bounds) => {
    const x0 = Math.max(0, Math.floor((box.left - GAP - originLeft) / CELL));
    const x1 = Math.min(width, Math.ceil((box.right + GAP - originLeft) / CELL));
    const y0 = Math.max(0, Math.floor((box.top - GAP - originTop) / CELL));
    const y1 = Math.min(height, Math.ceil((box.bottom + GAP - originTop) / CELL));
    if (x0 >= x1 || y0 >= y1) return false;
    return prefix[y1 * stride + x1] - prefix[y0 * stride + x1] -
      prefix[y1 * stride + x0] + prefix[y0 * stride + x0] > 0;
  };
}

/**
 * Coordinates are all client pixels. Search the actual rendered sheet, not
 * just its outer edges: a wide gap above a diagram or between columns gives a
 * more readable annotation than a five-character vertical strip. Width and
 * distance trade off in the score, and occupied notes and wires are opaque.
 */
export function placeMarginNote(
  anchor:number, page:Bounds, view:Bounds, bands:InkBands, occupied:Bounds[], requested:number, keepWireLane = false,
  text?:string, blocked?: (box: Bounds) => boolean,
):MarginBox | undefined {
  const left = Math.max(view.left+6, page.left+2);
  const right = Math.min(view.right-26, page.right-GAP);
  const top = Math.max(view.top,page.top)+GAP;
  const bottom = Math.min(view.bottom,page.bottom)-GAP;
  const sx = (page.right-page.left)/bands.width;
  const sy = bands.left.length/(page.bottom-page.top);
  const cellRows = bands.freeRun?.length ?? 0;
  const sxCells = bands.width/(page.right-page.left)/2;
  function canFitHorizontally(width:number, y:number, height:number, gap=4) {
    if (!bands.freeRun || !cellRows) return true;
    const y0 = Math.max(0, Math.floor((y-gap-page.top)*sy/2));
    const y1 = Math.min(cellRows, Math.ceil((y+height+gap-page.top)*sy/2));
    if (y0 >= y1) return true;
    // Expanded box spans at least floor(width * cellsPerPx) cells. A shorter
    // free run in any row proves no x position in that band can be clear.
    const need = Math.max(1, Math.floor(width*sxCells) - 1);
    for (let row=y0; row<y1; row++) {
      if (bands.freeRun[row] < need) return false;
    }
    return true;
  }
  if (sx<=0 || sy<=0 || right-left<MIN) return;
  let best:MarginBox|undefined;
  let bestScore=Infinity;
  for (const width of WIDTHS) {
    if (width>right-left) continue;
    const lines=linesAt(text,requested,width);
    const height=noteHeight(lines);
    if (bottom-top<height) continue;
    const hidden=text ? Math.max(0,estimateNoteLines(text,width)-MAX_NOTE_LINES) : 0;
    const penalty=(MAX-width)*4+hidden*120;
    if (penalty>=bestScore) break;
    const ideal=Math.max(top,Math.min(anchor,bottom-height));
    const ys=new Set<number>([top,bottom-height,ideal]);
    for(let y=top;y<=bottom-height+.01;y+=SEARCH_STEP) ys.add(y);
    for(const rect of occupied) {
      ys.add(rect.bottom+GAP);
      ys.add(rect.top-height-GAP);
    }
    const order=[...ys].filter(y=>y>=top-.01 && y+height<=bottom+.01)
      .sort((a,b)=>Math.abs(a-ideal)-Math.abs(b-ideal) || a-b);
    for (const y of order) {
      const distance=Math.abs(y-ideal);
      if (distance+penalty>=bestScore) continue;
      const start = Math.max(0,Math.floor((y-page.top-4)*sy));
      const end = Math.min(bands.left.length,Math.ceil((y+height-page.top+4)*sy));
      const band=occupied.filter(rect=>rect.top<y+height+GAP && rect.bottom>y-GAP);
      let leftEdge = left+MAX;
      let rightEdge = right-MAX;
      for (let row=start;row<end;row++) {
        leftEdge = Math.min(leftEdge,page.left + bands.left[row]*sx - GAP);
        rightEdge = Math.max(rightEdge,page.left + bands.right[row]*sx + GAP);
      }
      const fits=(x:number) => {
        const candidate={left:x,right:x+width,top:y,bottom:y+height};
        for (let i=0;i<band.length;i++) {
          if (overlap(band[i],candidate,GAP)) return false;
        }
        if (blocked?.(candidate)) return false;
        return !(bands.bits && coversInk(candidate,page,bands,4));
      };
      // Outer margins first. In a split view the right lane is reserved for
      // connectors, so a wider clean area inside the sheet may still win.
      if (Math.min(right,leftEdge)-left>=width-.01 && fits(left)) {
        best={left,right:left+width,top:y,bottom:y+height,lines};
        bestScore=distance+penalty;
        break;
      }
      if (!keepWireLane && right-Math.max(left,rightEdge)>=width-.01 && fits(right-width)) {
        best={left:right-width,right,top:y,bottom:y+height,lines};
        bestScore=distance+penalty;
        break;
      }
      if (!bands.bits) continue;
      if (!canFitHorizontally(width, y, height)) continue;
      for (let x=left;x<=right-width+.01;x+=SEARCH_STEP) {
        if (keepWireLane && x>=rightEdge-1) break;
        if (!fits(x)) continue;
        best={left:x,right:x+width,top:y,bottom:y+height,lines};
        bestScore=distance+penalty;
        break;
      }
      if (best && bestScore===distance+penalty) break;
    }
  }
  // Dense papers often have no 200px-wide column, but still leave a clean
  // editorial line between paragraphs. A compact single-line annotation keeps
  // the full sentence readable without turning it into a vertical strip.
  if (text && !text.includes("\n") && bands.bits) {
    const preferred=Math.ceil((16+INLINE_LEAD+textWidth(text)+16)/8)*8;
    if (preferred<=INLINE_MAX) {
      const width=Math.min(INLINE_MAX,Math.max(INLINE_MIN,preferred));
      const lines=estimateNoteLines(text,width,true);
      const height=noteHeight(lines,true);
      const penalty=(INLINE_MAX-width)*2+Math.max(0,lines-1)*240;
      if (width<=right-left && height<=bottom-top && penalty<bestScore) {
        const ideal=Math.max(top,Math.min(anchor,bottom-height));
        const ys=new Set<number>([top,bottom-height,ideal]);
        for(let y=top;y<=bottom-height+.01;y+=SEARCH_STEP/2) ys.add(y);
        for(const rect of occupied) {
          ys.add(rect.bottom+GAP);
          ys.add(rect.top-height-GAP);
        }
        const order=[...ys].filter(y=>y>=top-.01 && y+height<=bottom+.01)
          .sort((a,b)=>Math.abs(a-ideal)-Math.abs(b-ideal) || a-b);
        for (const y of order) {
          const distance=Math.abs(y-ideal);
          if (distance+penalty>=bestScore) continue;
          const centered=Math.max(left,Math.min(right-width,(page.left+page.right-width)/2));
          if (!canFitHorizontally(width, y, height, 0)) continue;
          for (let shift=0;shift<=right-left-width;shift+=SEARCH_STEP) {
            for (const x of shift ? [centered+shift,centered-shift] : [centered]) {
              if (x<left || x>right-width+.01) continue;
              const candidate={left:x,right:x+width,top:y,bottom:y+height};
              // The occupancy map samples 2×2 pixels. Requiring it to stay
              // wholly clear of this already-inset one-line box uses the
              // natural few-pixel breathing room between printed lines.
              if (occupied.some(rect=>overlap(rect,candidate,GAP)) ||
                  blocked?.(candidate) || coversInk(candidate,page,bands,0)) continue;
              best={...candidate,lines,inline:true};
              bestScore=distance+penalty;
              break;
            }
            if (best?.inline && bestScore===distance+penalty) break;
          }
          if (best?.inline && bestScore===distance+penalty) break;
        }
      }
    }
  }
  return best;
}

interface NotePoint { id:string; y:number; page:number; offscreen?:boolean }
export interface InsetNote { id:string; box:MarginBox; clip?:string }

/** One read pass per visible page. Positions are relative to the same overlay as the pins. */
export function layoutNotes(
  reader:HTMLElement, bounds:DOMRect, viewport:DOMRect,
  points:NotePoint[], cards:Map<string,TheoryRegion>,
  measured?:ReadonlyMap<string,{width:number;height:number}>,
  positions?:ReadonlyMap<string,MarginPosition>,
) {
  const placed:InsetNote[] = [];
  const overflow:string[] = [];
  const surfaces=new Map<string,NoteSurface>();
  if (!points.length) return {placed,overflow,surfaces};
  const panes = reader.closest(".unified-panes");
  const split = !!panes?.querySelector<HTMLElement>("#unified-code-pane")?.offsetWidth;
  const occupied:Bounds[] = Array.from(panes?.querySelectorAll<HTMLElement>(".region-frame.is-theory,.parameter-badge[data-side=theory]") ?? [],
    el => el.getBoundingClientRect());
  // Reserve only the pixels traversed by actual wires. A path's rectangular
  // bounds can span an entire diagonal and wrongly hide whitespace far from
  // the stroke, so sample short segments in screen coordinates.
  const wires=Array.from(panes?.querySelectorAll<SVGPathElement>(".unified-connectors path[data-link-id]") ?? [], wireSegments).flat();
  const pages = new Map<number,{rect:DOMRect; ink?:InkBands}>();
  const view = {
    left:Math.max(viewport.left,bounds.left+27), right:viewport.right,
    top:Math.max(viewport.top,bounds.top), bottom:Math.min(viewport.bottom,bounds.bottom),
  };
  const hitsWire = wireBlockers(wires, view);
  const column = reader.querySelector(".doc-markdown")?.getBoundingClientRect();
  // Reserve the real Markdown column, leaving both narrow margins usable.
  const plain = column && {width:Math.max(1,viewport.width),
    left:new Uint16Array([Math.max(0,Math.floor(column.left-viewport.left))]),
    right:new Uint16Array([Math.max(0,Math.ceil(column.right-viewport.left))])};
  if (column) occupied.push(column);
  const notes:Bounds[]=[];
  // Allocate manually placed notes before flowing the other notes around them.
  const ordered=positions?.size ? [...points].sort((a,b)=>
    Number(positions.get(b.id)?.page===b.page)-Number(positions.get(a.id)?.page===a.page)) : points;
  for (const {id,page,y,offscreen} of ordered) {
    const saved=positions?.get(id);
    if (offscreen && saved?.page!==page) continue;
    const note = cards.get(id)?.summary.trim();
    if (!note) continue;
    if (!pages.has(page)) {
      const sheet = reader.querySelector<HTMLElement>(`.pdf-page[data-page="${page-1}"]`);
      if (sheet) {
        pages.set(page,{rect:sheet.getBoundingClientRect(),ink:pageInk(sheet)});
        for (const link of sheet.querySelectorAll(".pdf-link")) occupied.push(link.getBoundingClientRect());
      }
      else if (column && plain) pages.set(0,{rect:viewport,ink:plain});
    }
    const surface = pages.get(page);
    if (!surface || !surface.ink) {
      // Reserve no space while the page is still painting.
      if (!offscreen && (!page || reader.querySelector(`.pdf-page[data-page="${page-1}"] canvas[data-paper-ready=true]`))) overflow.push(id);
      continue;
    }
    const {rect,ink} = surface;
    const anchor = y+bounds.top;
    const obstacles=occupied;
    const area:NoteSurface={page,paper:rect,view,anchor,inline:saved?.inline===true,blocked:box=>
      obstacles.some(obstacle=>overlap(box,obstacle,GAP)) ||
      hitsWire(box) ||
      (page!==0 && coversInk(box,rect,ink,area.inline ? 0 : 5))};
    surfaces.set(id,area);
    const wanted=saved?.page===page ? preferredBox(saved,area) : undefined;
    const rendered=measured?.get(id);
    const minimum=area.inline ? 1 : 2;
    const count=wanted
      ? Math.min(MAX_NOTE_LINES,Math.max(minimum,estimateNoteLines(note,wanted.width,!!area.inline)))
      : Math.min(MAX_NOTE_LINES,Math.max(minimum,estimateNoteLines(note,MAX)));
    const measuredHeight=(width:number)=>rendered && Math.abs(rendered.width-width)<.25
      ? Math.min(noteHeight(count,!!area.inline),rendered.height) : noteHeight(count,!!area.inline);
    // Use page coordinates for saved notes. Clamping to the viewport here
    // would make them stick to its edges as the user scrolls the sheet.
    if (wanted && (wanted.top>=view.bottom || wanted.top+measuredHeight(wanted.width)<=view.top)) continue;
    const sheet=page ? {...area,view:{...view,top:rect.top,bottom:rect.bottom}} : area;
    const manual=wanted && fitNoteAt(sheet,notes,wanted,count,rendered,view);
    if (!manual && offscreen && !wanted) continue;
    const blocked=[...obstacles,...notes];
    const box: MarginBox | undefined = manual
      ?? placeMarginNote(anchor,rect,view,ink,blocked,count,split,note,hitsWire)
      ?? (split ? placeMarginNote(anchor,rect,view,ink,blocked,count,false,note,hitsWire) : undefined);
    if (!box) { overflow.push(id); continue; }
    if (!manual) area.inline=box.inline===true;
    const actual=rendered && Math.abs(rendered.width-(box.right-box.left))<0.1
      ? Math.min(box.bottom,box.top+rendered.height) : box.bottom;
    if (actual<=view.top || box.top>=view.bottom) continue;
    notes.push({...box,bottom:actual});
    const clip=box.top<view.top || actual>view.bottom
      ? `inset(${Math.max(0,view.top-box.top)}px 0 ${Math.max(0,actual-view.bottom)}px -10px)` : undefined;
    placed.push({id,clip,box:{left:box.left-bounds.left,right:box.right-bounds.left,
      top:box.top-bounds.top,bottom:box.bottom-bounds.top,lines:box.lines,inline:box.inline}});
  }
  return {placed,overflow,surfaces};
}
