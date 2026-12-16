import type {ComparisonSide} from "./implementationCompare";
import {modelPrompt} from "./aiPreferences";

export const aspects=["变量映射","形状与维度","计算顺序","数值稳定性","改进点"] as const;
export type Aspect=typeof aspects[number];
export interface EvidenceLine {path:string;line:number;quote:string}
export interface Remark {aspect:Aspect;left:EvidenceLine;right:EvidenceLine;text:string;time:string;assistant?:boolean}
const traits:Record<Aspect,RegExp>={
  变量映射:/\b(def|fn|return|function|const|let|auto)\b|\w+\s*=[^=]/,
  形状与维度:/\b(?:shape|reshape|ndim|flatten|view|axis|dim|size|unsqueeze|squeeze|expand_dims|permute|transpose|broadcast_to|keepdims|batch_size)\b/i,
  计算顺序:/\b(?:for|while|if|return|else|case|loop)\b|[\w.]+\s*\(/,
  数值稳定性:/\b(?:eps(?:ilon)?|log1p|logsumexp|maximum|minimum|clip|clamp|clip_by_value|nan_to_num|softplus|float64|double|rsqrt)\b|\b\d+(?:\.\d*)?e-\d+\b/i,
  改进点:/\S/,
};
export function lines(side:ComparisonSide):EvidenceLine[]{
  return side.text.split(/\r?\n/).map((quote,i)=>({path:side.link.code.path,line:i+side.start,quote}));
}
export function evidenceHints(rows:EvidenceLine[],aspect:Aspect,other:EvidenceLine[]){
  const elsewhere=new Set(other.map(r=>r.quote.trim()));
  return rows.filter(r=>!/^\s*(?:#|\/\/|\/\*|$)/.test(r.quote)&&traits[aspect].test(r.quote)&&
    (aspect!=="改进点"||!elsewhere.has(r.quote.trim()))).slice(0,24);
}
export function cited(rows:EvidenceLine[],line:number){
  const source=rows.find(r=>r.line===line&&!!r.quote.trim());
  if(!source)throw new Error("引用行不在本次对照的已保存源码中。");
  return source;
}
export function explained(text:string,aspect:Aspect,refs:EvidenceLine[][],assistant=true):Remark{
  let result:{text:string;left:number;right:number};
  try{result=JSON.parse(text.trim().replace(/^```(?:json)?\s*/i,"").replace(/\s*```$/,""));}
  catch{throw new Error("请返回含 left、right 和 text 的 JSON。");}
  if(typeof result?.text!=="string"||!result.text.trim()||result.text.length>2048||
    !Number.isSafeInteger(result.left)||!Number.isSafeInteger(result.right))
    throw new Error("请填写两侧实际行号和不超过 2048 字的说明。");
  return {aspect,text:result.text.trim(),left:cited(refs[0],result.left),
    right:cited(refs[1],result.right),time:new Date().toISOString(),assistant};
}
export function stillCited(note:Remark,refs:EvidenceLine[][]){
  return [note.left,note.right].every((item,i)=>refs[i].some(r=>r.path===item.path&&r.line===item.line&&r.quote===item.quote));
}
export function diffPrompt(title:string,aspect:Aspect,refs:EvidenceLine[][]){
  const format=(rows:EvidenceLine[])=>({file:rows[0]?.path,source:rows.map(r=>[r.line,r.quote])});
  return modelPrompt("code",JSON.stringify({title,left:format(refs[0]),right:format(refs[1])}),
    "根据两侧对应行对比"+aspect+"。只按给出的行号引用，每侧一行。返回一个 JSON 对象，left 与 right 是实际行号整数，text 是中文说明。不要假定已运行、执行顺序或数学等价。没有证据时请说明。");
}
