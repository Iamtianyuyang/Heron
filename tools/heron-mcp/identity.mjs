import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { lstat, readFile, realpath } from "node:fs/promises";
import path from "node:path";

// Pairing is optional. Never take a key location from a tool argument or
// project content. A default key is private to one stdio process.
export async function identity(directory) {
  const root=await realpath(directory);
  const keyFile=process.env.HERON_MCP_SIGNING_KEY;
  let privateKey;
  if (keyFile) {
    if (!path.isAbsolute(keyFile)) throw new Error();
    const file=await realpath(keyFile);
    const s=await lstat(keyFile);
    const rel=path.relative(root,file);
    if ((!path.isAbsolute(rel) && !rel.startsWith(".."+path.sep)) || !s.isFile() || s.nlink!==1 ||
        s.size>8192 || process.platform!=="win32" && (s.mode&0o077)!==0) throw new Error();
    privateKey=createPrivateKey(await readFile(file));
    if (privateKey.asymmetricKeyType!=="ec" || privateKey.asymmetricKeyDetails?.namedCurve!=="prime256v1") throw new Error();
  } else privateKey=generateKeyPairSync("ec",{namedCurve:"prime256v1"}).privateKey;
  const pub=createPublicKey(privateKey).export({type:"spki",format:"der"});
  const hash=data=>createHash("sha256").update(data).digest("hex");
  const info={format:"heron-peer-v1",key:pub.toString("base64"),fingerprint:hash(pub),session:randomUUID(),
    project:hash(root.split(path.sep).join("/")),persistent:!!keyFile};
  function seal(packet,challenge) {
    const payload=JSON.stringify({project:info.project,session:info.session,challenge,issued:Date.now(),packet});
    const signature=sign("sha256",Buffer.from(payload),{key:privateKey,dsaEncoding:"ieee-p1363"}).toString("base64");
    return {format:"heron-signed-v1",payload,signature};
  }
  return {info,seal};
}
