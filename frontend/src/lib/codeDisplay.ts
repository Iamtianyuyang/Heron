import { extensionOf } from "./files";

const modes = new Map([
  ["py","python"],["pyi","python"],["pyw","python"],
  ["md","markdown"],["markdown","markdown"],["mdx","markdown"],
  ["c","c"],["h","c"],
  ["cc","cpp"],["cxx","cpp"],["cpp","cpp"],["hpp","cpp"],["hh","cpp"],["hxx","cpp"],
  ["cu","cpp"],["cuh","cpp"],
  ["rs","rust"],["go","go"],
  ["js","javascript"],["jsx","javascript"],["mjs","javascript"],["cjs","javascript"],
  ["ts","typescript"],["tsx","typescript"],["mts","typescript"],["cts","typescript"],
  ["html","html"],["htm","html"],["xhtml","html"],["vue","html"],["svelte","html"],
  ["css","css"],["scss","scss"],["less","less"],
  ["sh","shell"],["bash","shell"],["zsh","shell"],["ksh","shell"],["fish","shell"],
  ["yml","yaml"],["yaml","yaml"],
  ["json","json"],["jsonc","json"],["geojson","json"],["webmanifest","json"],
  ["xml","xml"],["xsl","xml"],["xslt","xml"],["svg","xml"],
  ["ini","ini"],["cfg","ini"],["conf","ini"],["properties","ini"],["env","ini"],
  ["java","java"],["kt","kotlin"],["kts","kotlin"],["scala","scala"],
  ["cs","csharp"],["fs","fsharp"],["fsi","fsharp"],["fsx","fsharp"],
  ["swift","swift"],["m","objective-c"],["mm","objective-c"],
  ["rb","ruby"],["rake","ruby"],["gemspec","ruby"],["php","php"],["phtml","php"],
  ["pl","perl"],["pm","perl"],["lua","lua"],["r","r"],["jl","julia"],
  ["dart","dart"],["ex","elixir"],["exs","elixir"],["clj","clojure"],["cljs","clojure"],
  ["hs","plaintext"],["ml","plaintext"],["mli","plaintext"],["zig","plaintext"],
  ["sql","sql"],["graphql","graphql"],["gql","graphql"],["proto","protobuf"],
  ["tf","hcl"],["tfvars","hcl"],["hcl","hcl"],["sol","solidity"],
  ["ps1","powershell"],["psm1","powershell"],["psd1","powershell"],
  ["bat","bat"],["cmd","bat"],["coffee","coffee"],["pug","pug"],["jade","pug"],
  ["hbs","handlebars"],["handlebars","handlebars"],["twig","twig"],["liquid","liquid"],
  ["rst","restructuredtext"],["tcl","tcl"],["vb","vb"],["pas","pascal"],["pp","pascal"],
  ["scm","scheme"],["ss","scheme"],["rq","sparql"],
  ["sv","systemverilog"],["svh","systemverilog"],["wgsl","wgsl"],
  ["tsp","typespec"],["cypher","cypher"],["redis","redis"],["abap","abap"],["apex","apex"],
  ["azcli","azcli"],["bicep","bicep"],["dax","plaintext"],["m3","m3"],["mips","mips"],
  ["msdax","msdax"],["mysql","mysql"],["pgsql","pgsql"],["razor","razor"],
  ["redshift","redshift"],["sb","sb"],["sophia","sophia"],["st","st"],
]);

const filenames = new Map([
  ["dockerfile", "dockerfile"],
  ["containerfile", "dockerfile"],
  ["cmakelists.txt", "plaintext"],
  ["makefile", "plaintext"],
  ["gnumakefile", "plaintext"],
  ["vagrantfile", "ruby"],
  ["gemfile", "ruby"],
  ["rakefile", "ruby"],
  ["package.json", "json"],
  ["tsconfig.json", "json"],
  ["jsconfig.json", "json"],
  [".env", "ini"],
  [".editorconfig", "ini"],
]);

export function languageFor(path:string) {
  const name = (path.replace(/\\/g, "/").split("/").pop() ?? "").toLowerCase();
  const byName = filenames.get(name);
  if (byName) return byName;
  if (name.startsWith("dockerfile.") || name.startsWith("containerfile.")) return "dockerfile";
  return modes.get(extensionOf(path)) ?? "plaintext";
}

export function codeMetrics(element: HTMLElement) {
  const style = getComputedStyle(element);
  return {
    fontSize: parseFloat(style.getPropertyValue("--type-code")) || 13,
    lineHeight: parseFloat(style.getPropertyValue("--line-code")) || 20,
  };
}
