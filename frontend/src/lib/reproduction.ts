import type { Bridge, ProjectInfo, ProjectSnapshot, TheoryLinksView, TheoryRegion } from "./types";
import type { Paper } from "./paperLibrary";
import type { PaperNote } from "./paperNotebook";
import { digest,localResearch } from "./researchStore";
import { sourceCopies,type SourceCopy } from "./sourceScope";
import { githubName } from "./researchNetwork";
import { sha } from "./repositoryVersions";

const fingerprint=(value:unknown)=>digest(new TextEncoder().encode(JSON.stringify(value)).buffer);
const hash=/^[0-9a-f]{64}$/;

export function dependencyType(path:string) {
  const name=path.split("/").at(-1)?.toLowerCase()??"";
  if(/^(?:(?:npm-shrinkwrap|package-lock)\.json|(?:yarn|cargo|poetry|uv|pipfile|gemfile|composer|bun|gradle|flake)\.lock|pnpm-lock\.yaml|go\.sum|pixi\.lock|packages\.lock\.json|package\.resolved|pubspec\.lock|renv\.lock|pdm\.lock|deno\.lock)$/.test(name)) return "lock";
  if(/^(?:requirements[\w.-]*\.(?:txt|in)|constraints[\w.-]*\.txt|(?:package|composer|deno)\.json|(?:cargo|pyproject|pixi|project)\.toml|setup\.py|setup\.cfg|pipfile|go\.mod|gemfile|pom\.xml|(?:build|settings)\.gradle(?:\.kts)?|(?:environment|conda|pubspec)[\w.-]*\.ya?ml|package\.swift|description|cmakelists\.txt|dockerfile)$/.test(name)) return "declaration";
}

function relative(name:string){
  return name.length>0&&name.length<=2048&&!/[\\:\u0000-\u001f]/.test(name)&&
    name.split("/").every(s=>s!==""&&s!=="."&&s!=="..");
}

export function inspectCopy(copy:SourceCopy,files:ProjectSnapshot["files"]){
  const prefix=copy.path+"/";
  const rows=Object.entries(files).filter(([path,body])=>path.startsWith(prefix)&&hash.test(body));
  const current=new Map(rows.map(([path,body])=>[path.slice(prefix.length),body]));
  const before=new Map(copy.initial??[]);
  const known=before.size>0 && before.size===copy.files && before.size===copy.initial?.length &&
    [...before.entries()].every(([name,value])=>relative(name)&&hash.test(value));
  const paths=new Set([...current.keys(),...(known?before.keys():[])]);
  const content=[...paths].sort().map(path=>{
    const initial=known?before.get(path):undefined,now=current.get(path);
    const state=!known?"unknown":!now?"removed":!initial?"added":initial===now?"unchanged":"modified";
    return {path,initial,now,state,dependency:dependencyType(path)};
  });
  const changes=known?content.filter(f=>f.state!=="unchanged").length:undefined;
  const {url,revision,role,tag,branch,path,imported,paper,reason,skipped}=copy;
  return {url:url&&githubName(url)?"https://github.com/"+githubName(url):undefined,
    revision:revision&&sha.test(revision)?revision:undefined,role,tag,branch,path,imported,paper,reason,skipped,
    baseline:known?"imported":"unknown",changes,content};
}

async function cardSummary(card:TheoryRegion){
  return {id:card.id,parent:card.parentId,updated:card.updatedAt,review:card.review,
    sha256:await fingerprint(card)};
}

// No original source, text, credentials, absolute directory paths or agent
// authorizations are included. Each entry refers to a specific local version.
export async function describeProject(paper:Paper,project:ProjectInfo,inventory:ProjectSnapshot,registry:TheoryLinksView,copies:SourceCopy[]){
  const files=inventory.files;
  const checksum=registry.exists?registry.hash.replace(/^sha256:/,""):"";
  if((files[registry.path]??"")!==checksum) throw new Error("项目关联刚刚有变化，请重新核对。");
  const listed=Object.entries(files).filter(([name,id])=>relative(name)&&hash.test(id));
  const paths=listed.filter(([,id])=>paper.id===id).map(([name])=>name);
  const regions=registry.file.regions.filter(c=>paths.includes(c.theory.path));
  const ids=new Set(regions.map(c=>c.id));
  const links=registry.file.links.filter(l=>l.regionId&&ids.has(l.regionId));
  const dependencies=listed.flatMap(([path,sha256])=>{
    const kind=dependencyType(path);
    return kind?[{path,sha256,kind}]:[];
  });
  const documents=listed.filter(([name])=>/\.(?:md|mdx|markdown|refs\.json)$/i.test(name)
    && !copies.some(c=>name.startsWith(c.path+"/"))).map(([path,sha256])=>({path,sha256}));
  const states=copies.map(c=>inspectCopy(c,files));
  return {
    project:project.name,branch:inventory.branch,revision:inventory.revision,dirty:inventory.dirty,
    id:inventory.id,paths,dependencies,documents,copies:states,
    registry:{schema:registry.file.schema,sha256:checksum||null,omitted:registry.skippedRecords??0,warnings:registry.warnings.length,
      cards:await Promise.all(regions.map(cardSummary)),
      links:await Promise.all(links.map(async l=>({id:l.id,card:l.regionId,role:l.role,review:l.review,
        path:l.code.path,start:l.code.start,end:l.code.end,current:files[l.code.path]||null,
        sha256:await fingerprint(l),updated:l.updatedAt})))},
  };
}

export async function reproduction(bridge:Bridge,paper:Paper,project:ProjectInfo|undefined,valid:()=>boolean){
  const note=await localResearch.get<PaperNote>("writing",["paper-note",paper.id]);
  const identity={
    format:"heron.reproduction.v2",captured:new Date().toISOString(),title:paper.title,edition:paper.edition,sha256:paper.id,
    repositories:(paper.repos??[]).map(({url,revision,branch,tag,reason,role})=>({url,revision,branch,tag,reason,role})),
    library:{cards:await Promise.all(paper.cards.map(cardSummary)),
      notebook:note?{sha256:await fingerprint(note),terms:note.terms.length}:undefined},
  };
  if(!valid())throw new Error("论文或项目已切换。");
  if(!project)return {...identity,workspace:undefined};
  if(!bridge.captureProjectSnapshot||!bridge.loadTheoryLinks)throw new Error("请使用桌面版核对项目指纹。");
  const root=project.root;
  const [inventory,registry,copies]=await Promise.all([
    bridge.captureProjectSnapshot(root,true),bridge.loadTheoryLinks(),sourceCopies(root),
  ]);
  if(!registry||!valid())throw new Error("项目已变化，请重新核对。");
  const workspace=await describeProject(paper,project,inventory,registry,copies);
  if(!valid())throw new Error("项目已变化，请重新核对。");
  return {...identity,workspace};
}
export type ResearchManifest=Awaited<ReturnType<typeof reproduction>>;
