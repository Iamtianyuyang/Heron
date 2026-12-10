import assert from "node:assert/strict";

// Opening a project must not build the frontend algorithm index; only the
// 算法 surface or the 算法模块 tab asks for it. The index resolves
// `Validation:` docstring references by reading the test file, so a read of
// `code/tests/test_ddpm.py` proves the index was built. The DDPM seed's tests
// are never opened by the workspace on its own.
export default async function run({ page, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  page.on("crash", () => console.log("PAGE CRASHED"));
  page.on("close", () => console.log("PAGE CLOSED"));

  // `window.__TAURI_INTERNALS__` is frozen by Tauri, so wrap the generated
  // bridge command instead. The app calls `commands.readProjectFile` through
  // the same Vite module instance on every project-file read.
  const instrumented = await page.evaluate(async () => {
    window.__e2eProjectReads = [];
    const internals = window.__TAURI_INTERNALS__;
    const types = {
      internalsFrozen: Object.isFrozen(internals),
      invokeDescriptor: Object.getOwnPropertyDescriptor(internals, "invoke")?.writable ?? null,
    };
    const { commands } = await import(`${location.origin}/src/lib/bindings.ts`);
    const original = commands.readProjectFile;
    commands.readProjectFile = (path, options) => {
      window.__e2eProjectReads.push(path);
      return original(path, options);
    };
    return { ...types, bridgeWrapped: commands.readProjectFile !== original };
  });
  console.log(`instrumentation ${JSON.stringify(instrumented)}`);

  await page.locator(".recent-row").first().click();
  await page.locator(".unified-workspace").waitFor();
  await page.locator(".explorer-row").first().waitFor();
  // Give an eager build (the behavior before this change) time to start and
  // reach the validation reference read.
  await page.waitForTimeout(2000);

  const before = await page.evaluate(() => window.__e2eProjectReads.slice());
  assert.ok(
    before.length > 0,
    "the bridge wrapper recorded no project reads; the instrumentation is ineffective",
  );
  assert.ok(
    !before.includes("code/tests/test_ddpm.py"),
    `the algorithm index read a validation file before the 算法 surface was opened: ${before.join(", ")}`,
  );
  assert.equal(
    await page.locator(".module-item").count(),
    0,
    "no algorithm module list is rendered before the 算法 surface is opened",
  );
  console.log(
    `opening the project did not build the algorithm index (reads: ${before.join(", ")})`,
  );
  await page.screenshot({ path: `${shots}/algorithm-index-before.png` });

  await page.locator(".primary-nav-item").filter({ hasText: "算法" }).click();
  await page.locator(".module-item").first().waitFor();
  await page.screenshot({ path: `${shots}/algorithm-index-after.png` });
  await page.waitForFunction(() =>
    window.__e2eProjectReads.includes("code/tests/test_ddpm.py"),
  );
  const names = await page.locator(".module-item-name").allTextContents();
  assert.ok(names.includes("ddpm"), `module list shows ${names.join(", ")}`);
  const count = await page.locator(".view-count").textContent();
  assert.match(count ?? "", /1 个模块/, `surface count reads ${count}`);
  const after = await page.evaluate(() => window.__e2eProjectReads.slice());
  console.log(
    `opening 算法 built the index: modules ${names.join(", ")}, reads ${after.join(", ")}`,
  );
  await shot(`${shots}/algorithm-index-lazy.png`, 1440, 900);
}
