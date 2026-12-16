import Konva from "konva/lib/Core";
import { Circle } from "konva/lib/shapes/Circle";
import { Path } from "konva/lib/shapes/Path";
import { Rect } from "konva/lib/shapes/Rect";
import type { RectLike } from "./connectorGeometry";
import { isGlyphBox, type Point } from "./blockDrawing";

export interface DraftBox { rect: RectLike; label: string; tone?: number; word?: boolean }
export interface DraftWire {
  path: string;
  start: { rect: RectLike; portY?: number };
  end: Point;
  tone: number;
  inline?: boolean;
  target?: { rect: RectLike };
}

/** One non-interactive canvas for the current drag. The DOM owns pointer capture,
 * keyboard controls and hit testing, including the editor's glyph positions. */
export function gestureCanvas(host: HTMLDivElement, initialBox?: DraftBox) {
  // The outline travels with a small local surface. Grow in chunks while
  // resizing, so a one-pixel drag never reallocates a full workspace canvas.
  const extent = (size: number) => Math.ceil((size + 16) / 128) * 128;
  const stage = new Konva.Stage({
    container: host, listening: false,
    width: initialBox ? extent(initialBox.rect.width) : host.clientWidth,
    height: initialBox ? extent(initialBox.rect.height) : host.clientHeight,
  });
  const layer = new Konva.Layer({ listening: false });
  const wash = new Rect({ opacity: .10, cornerRadius: 4 });
  const rim = new Rect({ strokeWidth: 1.6, cornerRadius: 4 });
  const wire = new Path({ lineCap: "round", strokeWidth: 2 });
  const socket = new Circle({ strokeWidth: 2 });
  const dot = new Circle({ radius: 3 });
  const grips = Array.from({length:4}, () => new Rect({
    width: 7, height: 7, cornerRadius: 1.5, offsetX: 3.5, offsetY: 3.5, strokeWidth: 1.5,
  }));
  layer.add(wash, rim, wire, socket, dot, ...grips);
  stage.add(layer);
  const style = getComputedStyle(host);
  const surface = style.getPropertyValue("--surface").trim() || "#fff";
  let initial = true;
  let previous: DraftBox | undefined;
  function paint(box?: DraftBox, line?: DraftWire, refused = false) {
    const tone = box?.tone ?? line?.tone;
    if (box) {
      const { left, top, width, height } = box.rect;
      stage.getContent().style.transform = "translate("+ (left-8) +"px,"+ (top-8) +"px)";
      // Translation alone leaves the bitmap, grips and stroke untouched.
      if (previous && previous.tone === tone && previous.word === box.word &&
          previous.rect.width === width && previous.rect.height === height) return;
      const w = extent(width), h = extent(height);
      if (w > stage.width() || h > stage.height()) {
        stage.setSize({width: Math.max(w, stage.width()), height: Math.max(h, stage.height())});
      }
    } else if (previous) {
      stage.getContent().style.transform = "";
      stage.setSize({width: host.clientWidth, height: host.clientHeight});
    }
    previous = box;
    const token = refused ? "--muted" : tone == null ? "--accent" : "--region-" + tone;
    const color = style.getPropertyValue(token).trim() || "#4161ac";
    const target = refused ? undefined : line?.target;
    const frame = box?.rect ?? target?.rect;
    wash.visible(!!box);
    rim.visible(!!frame);
    if (frame) {
      const rect = { x:box ? 8 : frame.left, y:box ? 8 : frame.top, width:frame.width, height:frame.height };
      wash.setAttrs({...rect, fill:color});
      rim.setAttrs({...rect, stroke:color});
    }
    grips.forEach((grip, i) => {
      grip.visible(!!box && !box.word && !isGlyphBox(box.rect));
      if (box) grip.setAttrs({
        fill:surface, stroke:color,
        x: 8 + (i % 2 ? box.rect.width : 0), y: 8 + (i > 1 ? box.rect.height : 0),
      });
    });
    wire.visible(!!line && !line.inline);
    socket.visible(!!line && !line.inline);
    dot.visible(!!target && !line?.inline);
    if (line) {
      wire.setAttrs({ data: line.path, stroke:color, dash:target ? [] : [5,4] });
      socket.setAttrs({ x:line.end.x, y:line.end.y, radius:target ? 7 : 4, stroke:color, fill:surface });
      dot.setAttrs({ x:line.end.x, y:line.end.y, fill:color });
    }
    if (initial) layer.draw();
    else layer.batchDraw();
    initial = false;
  }
  return { paint, destroy: () => stage.destroy() };
}
