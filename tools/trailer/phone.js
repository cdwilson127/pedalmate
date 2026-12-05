// The phone remote for the trailer: opens the app's phone page in a phone's
// frame, presses its gear buttons at the frames given, and takes a picture of
// the phone each time the filmed app writes a frame, named the same.
//
//   node phone.js <url> <frames dir> <out dir> <frames> [frame:action ...]
//
// e.g. `30:shift_up` presses + as frame 30 is written. Needs Playwright
// (npm i playwright, with its Chromium).
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const [url, framesDir, outDir, total, ...presses] = process.argv.slice(2);
const at = new Map(presses.map((p) => [Number(p.split(':')[0]), p.split(':')[1]]));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
  fs.mkdirSync(outDir, { recursive: true });
  const browser = await chromium.launch();
  const page = await browser.newPage({
    viewport: { width: 440, height: 900 },
    deviceScaleFactor: 2,
  });
  // A phone: the page at a phone's width in a dark frame with round corners,
  // on a clear background.
  await page.setContent(`<!doctype html><html><body style="margin:0;background:transparent">
    <div style="position:absolute;left:12px;top:12px;width:390px;height:844px;padding:13px;
      border-radius:58px;background:#05060a;box-shadow:0 0 0 2px #3a3f4b, 0 0 0 4px #11131a">
      <iframe id="f" src="${url}" style="width:390px;height:844px;border:0;border-radius:46px;
        background:#0f1115;display:block"></iframe>
    </div></body></html>`);
  const frame = () => page.frame({ url: /api|\?k=/ }) || page.frames()[1];
  // The app's server starts with the app: try until the page has its numbers.
  for (let i = 0; i < 600; i++) {
    try {
      const f = frame();
      if (f && (await f.locator('#toggle').count()) > 0) break;
    } catch (e) {}
    await sleep(500);
    if (i % 10 === 9) await page.reload().catch(() => {});
  }
  for (let n = 0; n < Number(total); n++) {
    const name = String(n).padStart(5, '0');
    while (!fs.existsSync(path.join(framesDir, `${name}.ppm`))) await sleep(50);
    const act = at.get(n);
    if (act) {
      await frame().evaluate((a) => act(a), act).catch((e) => console.error(e));
    }
    // The page asks the app for its numbers four times a second.
    await sleep(300);
    await page.screenshot({
      path: path.join(outDir, `${name}.png`),
      omitBackground: true,
      clip: { x: 0, y: 0, width: 440, height: 900 },
    });
  }
  await browser.close();
})();
