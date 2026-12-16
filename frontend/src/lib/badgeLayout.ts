import {nearestBadge, overlap} from "./blockTools";
import {coversInk, pageInk} from "./marginNotes";
import type {Bounds, Point} from "./blockDrawing";

/** Measure just the printed words on rows close enough to compete for a
 * marker. A line wrapper can be thousands of pixels wide in Monaco. */
function visibleWords(row:Element,origin:Bounds) {
  const words:Bounds[]=[];
  const walker=document.createTreeWalker(row,NodeFilter.SHOW_TEXT);
  const range=document.createRange();
  while(walker.nextNode()){
    const node=walker.currentNode;
    for(const match of (node.textContent ?? "").matchAll(/\S+/g)){
      range.setStart(node,match.index);
      range.setEnd(node,match.index+match[0].length);
      for (const r of range.getClientRects()) words.push(relative(r,origin));
    }
  }
  return words;
}
function relative(rect:Bounds,origin:Bounds):Bounds {
  return {left:rect.left-origin.left,top:rect.top-origin.top,
    right:rect.right-origin.left,bottom:rect.bottom-origin.top};
}

export function badgeLayout(pane:HTMLElement,origin:Bounds,obstacles:Bounds[]) {
  const occupied=obstacles.slice();
  const rect=(el:Element)=>relative(el.getBoundingClientRect(),origin);
  for(const el of pane.querySelectorAll(".margin-note,.pdf-link,.monaco-editor .margin")) occupied.push(rect(el));
  const layers=Array.from(pane.querySelectorAll<HTMLElement>(".pdf-page"),el=>({el,box:rect(el)}));
  const rows=Array.from(pane.querySelectorAll(".monaco-editor .view-line, .doc-markdown p, .doc-markdown li, .doc-markdown pre, .doc-markdown .katex-display"),
    el=>({el,box:rect(el)}));
  const printed=new Map<Element,Bounds[]>();
  function reserve(p:Point,width:number) {
    occupied.push({left:p.x-width/2,right:p.x+width/2,top:p.y-8,bottom:p.y+8});
    return p;
  }
  function place(word:Bounds,view:Bounds,width:number,onPaper:boolean) {
    const page=onPaper ? layers.find(({box})=>overlap(word,box)) : undefined;
    const ink=page && pageInk(page.el);
    if (page && !ink || onPaper && layers.length && !page) return;
    const nearby=(box:Bounds)=>overlap(box,word,62);
    const blocked=occupied.filter(nearby);
    if (page) {
      view={top:Math.max(page.box.top+2,view.top),left:Math.max(page.box.left+2,view.left),
        right:Math.min(page.box.right-2,view.right),bottom:Math.min(page.box.bottom-2,view.bottom)};
    } else for (const {el,box} of rows) {
      if (!nearby(box)) continue;
      let words=printed.get(el);
      if (!words) {
        words=visibleWords(el,origin);
        printed.set(el,words);
      }
      blocked.push(...words.filter(nearby));
    }
    const result=nearestBadge(word,view,box=>
      !!(page && ink && coversInk(box,page.box,ink,1.3)) || blocked.some(r=>overlap(box,r,2)),width);
    if (result) return reserve(result,width);
  }
  return {place,reserve};
}
