import { expect, it, vi } from "vitest";
import { paperMarkBounds } from "../paperMarkBounds";

it("reads the page once per pass and reuses a fixed text fragment as the sheet moves", () => {
  const page = document.createElement("div");
  page.className="pdf-page";
  const a = document.createElement("span");
  const b = document.createElement("span");
  page.append(a,b);
  const sheet = vi.spyOn(page,"getBoundingClientRect").mockReturnValue(new DOMRect(20,40,600,800));
  const first = vi.spyOn(a,"getBoundingClientRect").mockReturnValue(new DOMRect(65,72,82,20));
  const second = vi.spyOn(b,"getBoundingClientRect").mockReturnValue(new DOMRect(72,95,90,20));
  const pass = paperMarkBounds();
  expect(pass(a).left).toBe(65);
  expect(pass(b).bottom).toBe(115);
  expect(sheet).toHaveBeenCalledOnce();
  sheet.mockReturnValue(new DOMRect(100,-160,600,800));
  const next = paperMarkBounds();
  expect(next(a)).toMatchObject({left:145,top:-128,right:227,bottom:-108});
  expect(next(b)).toMatchObject({left:152,top:-105,right:242,bottom:-85});
  expect(first).toHaveBeenCalledOnce();
  expect(second).toHaveBeenCalledOnce();
  expect(sheet).toHaveBeenCalledTimes(2);
  sheet.mockReturnValue(new DOMRect(20,40,900,1200));
  first.mockReturnValue(new DOMRect(87.5,88,123,30));
  expect(paperMarkBounds()(a).left).toBe(87.5);
  expect(first).toHaveBeenCalledTimes(2);
});

it("measures a moved or hidden fragment again and never caches flowing text", () => {
  const a=document.createElement("div"), b=document.createElement("div");
  const mark=document.createElement("span");
  a.className=b.className="pdf-page";
  for(const el of [a,b])vi.spyOn(el,"getBoundingClientRect").mockReturnValue(new DOMRect(0,0,500,650));
  const rect=vi.spyOn(mark,"getBoundingClientRect").mockReturnValue(new DOMRect(30,10,20,10));
  a.append(mark);
  paperMarkBounds()(mark);
  b.append(mark);
  rect.mockReturnValueOnce(new DOMRect()).mockReturnValue(new DOMRect(60,30,20,10));
  expect(paperMarkBounds()(mark).width).toBe(0);
  expect(paperMarkBounds()(mark).left).toBe(60);
  document.createElement("p").append(mark);
  expect(paperMarkBounds()(mark).left).toBe(60);
  rect.mockReturnValue(new DOMRect(5,5,5,5));
  expect(paperMarkBounds()(mark).left).toBe(5);
  expect(rect).toHaveBeenCalledTimes(5);
});
