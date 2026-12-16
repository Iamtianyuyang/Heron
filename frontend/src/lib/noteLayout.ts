export interface NoteLayout { x: number; offset: number; width: number; height: number }
export interface NoteSpace { width: number; height: number; y: number; margin: number }

export function validNoteLayout(input: unknown): input is NoteLayout {
  if (!input || typeof input !== "object") return false;
  return ["x", "offset", "width", "height"].every(key => Number.isFinite((input as Record<string, unknown>)[key]));
}

/** Keep user preferences separate from temporary clamps when a pane narrows. */
export function noteBox(layout: NoteLayout, space: NoteSpace) {
  const left = space.margin + 30;
  const room = Math.max(1, space.width - left - 10);
  const width = Math.min(room, Math.max(224,layout.width));
  const height = Math.min(Math.max(1,space.height - 12),Math.max(132,layout.height));
  return {
    left: Math.min(Math.max(left, space.margin + layout.x),left + room - width),
    top: Math.max(6,Math.min(space.height-height-6, space.y+layout.offset)),
    width,height,
  };
}

export function noteShift(layout: NoteLayout, space: NoteSpace, mode: "move" | "size", dx: number, dy: number) {
  const from = noteBox(layout,space);
  if (mode === "size") {
    return { ...layout,
      width: Math.max(224, Math.min(from.width+dx, space.width-from.left-10)),
      height: Math.max(132, Math.min(from.height+dy, space.height-from.top-6)),
    };
  }
  const box = noteBox({...layout,x:from.left-space.margin+dx, offset:from.top-space.y+dy},space);
  return {...layout,x:box.left-space.margin,offset:box.top-space.y};
}
