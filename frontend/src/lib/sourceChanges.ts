// One conservative span, including any unchanged lines between two edits.
// Callers must not attribute a split edit to just the block at the cursor.
export function sourceChanges(before:string,after:string) {
  const a=before.split("\n"), b=after.split("\n");
  let first=0,i=a.length,j=b.length;
  while(first<i && first<j && a[first]===b[first]) first++;
  while(i>first && j>first && a[i-1]===b[j-1]) {i--;j--;}
  return {first:first+1,oldEnd:i,end:j,deleted:a.slice(first,i),inserted:b.slice(first,j)};
}

export function asPatch(change:ReturnType<typeof sourceChanges>) {
  return [...change.deleted.map(line=>"-"+line),...change.inserted.map(line=>"+"+line)].join("\n");
}

