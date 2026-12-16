// Reading and wiring keep wide, invisible hit strokes. If they overlap,
// test the visible curve at successively smaller widths. There is no pixel
// readback, and no scan of the whole list of links.
let probe:CanvasRenderingContext2D|null|undefined;
const strokes=new WeakMap<SVGPathElement,{d:string;path:Path2D}>();
function curve(element:SVGPathElement) {
  const d=element.getAttribute("d")??"";
  let cached=strokes.get(element);
  if(!cached || cached.d!==d){
    cached={d,path:new Path2D(d)};
    strokes.set(element,cached);
  }
  return cached.path;
}

export function wireAtPointer(event:PointerEvent, fallback:string) {
  const target=event.target;
  if(!(target instanceof SVGPathElement) || !target.matches(".rail-wire,.wire-hit") ||
      !target.parentElement || typeof Path2D==="undefined" || !document.elementsFromPoint)return fallback;
  const candidates=document.elementsFromPoint(event.clientX,event.clientY).filter(
    (node):node is SVGPathElement=>node instanceof SVGPathElement &&
      node.parentElement===target.parentElement && !!node.dataset.linkId
  );
  if(candidates.length<2)return fallback;
  const matrix=target.getScreenCTM();
  if(!matrix)return fallback;
  const point=new DOMPoint(event.clientX,event.clientY).matrixTransform(matrix.inverse());
  if(!Number.isFinite(point.x) || !Number.isFinite(point.y))return fallback;
  if(probe===undefined){
    const canvas=document.createElement("canvas");
    canvas.width=canvas.height=1;
    probe=canvas.getContext("2d");
  }
  const ctx=probe;
  if(!ctx)return fallback;
  // Seven tests resolve differences smaller than a tenth of a CSS pixel.
  // Exact ties retain the browser's hit order, including at a shared port.
  let best=fallback,limit=15;
  for(const path of candidates){
    const shape=curve(path);
    ctx.lineWidth=limit;
    if(!ctx.isPointInStroke(shape,point.x,point.y))continue;
    let low=0,high=limit;
    for(let i=0;i<7;i++){
      ctx.lineWidth=(low+high)/2;
      if(ctx.isPointInStroke(shape,point.x,point.y))high=ctx.lineWidth;
      else low=ctx.lineWidth;
    }
    best=path.dataset.linkId!;
    if(!low)break;
    limit=low;
  }
  return best;
}
