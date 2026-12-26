// Opens the built site in headless Chrome, waits for the reader to draw,
// taps a few buttons, and checks each screen looks right by reading the
// canvas pixels. Prints a rough text picture of each screen into the log.
//
//   node web/smoke.mjs http://localhost:8000/ out-dir
import puppeteer from "puppeteer-core";
import fs from "node:fs";
import { execFileSync } from "node:child_process";

const [url, out = "web-shots", checker = "tools/screen-check.py"] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const chrome = process.env.CHROME || "/usr/bin/google-chrome";
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  args: ["--no-sandbox", "--enable-unsafe-swiftshader"],
});
const page = await browser.newPage();
await page.setViewport({ width: 412, height: 860, deviceScaleFactor: 2 });
const problems = [];
page.on("console", (m) => {
  const t = m.text();
  console.log(`[console.${m.type()}] ${t}`);
  if (m.type() === "error" && !t.includes("Using exceptions for control flow")) problems.push(t);
});
page.on("pageerror", (e) => {
  const t = String(e);
  console.log(`[pageerror] ${t}`);
  if (!t.includes("Using exceptions for control flow")) problems.push(t);
});

const t0 = Date.now();
await page.goto(url, { waitUntil: "load" });
await page.waitForSelector("#loading.done", { timeout: 120000 });
console.log(`app started in ${((Date.now() - t0) / 1000).toFixed(1)} s`);

// Light/dark share of the screen and a coarse picture of it.
async function look(name) {
  await new Promise((r) => setTimeout(r, 1500));
  await page.screenshot({ path: `${out}/${name}.png` });
  const outp = execFileSync("python3", [checker, `${out}/${name}.png`], {
    env: { ...process.env, SCREEN_CHECK_NO_FAIL: "1" },
  }).toString();
  const [, w, h, paper, ink] = outp.match(/(\d+)x(\d+): ([\d.]+)% light page, ([\d.]+)% dark ink/);
  console.log(`--- ${name}`);
  console.log(outp);
  const s = { w: +w, h: +h, paper: paper / 100, ink: ink / 100 };
  return s;
}

const tap = async (x, y) => { await page.mouse.click(x, y); };

console.log("page:", JSON.stringify(await page.evaluate(() => {
  const c = document.getElementById("canvas");
  return { dpr: devicePixelRatio, cssW: c.clientWidth, cssH: c.clientHeight, w: c.width, h: c.height, inner: [innerWidth, innerHeight] };
})));
const open = await look("1-open");
// A closer look at the toolbar: icons, title and zoom.
console.log("--- toolbar, close up\n" + execFileSync("python3", [checker, `${out}/1-open.png`, "100"], {
  env: { ...process.env, SCREEN_CHECK_NO_FAIL: "1" },
}).toString());
if (open.paper < 0.5 || !(open.ink > 0.005 && open.ink < 0.4)) problems.push("the page doesn't look like text");

await tap(26, 24); // contents
const toc = await look("2-contents");
await tap(26, 24); // close it again
await tap(74, 24); // file menu
const files = await look("3-file-menu");
if (Math.abs(files.ink - open.ink) < 0.001 && Math.abs(files.paper - open.paper) < 0.001)
  problems.push("the file menu button changed nothing on screen");
if (Math.abs(toc.ink - open.ink) < 0.001 && Math.abs(toc.paper - open.paper) < 0.001)
  problems.push("the contents button changed nothing on screen");

await browser.close();
if (problems.length) {
  console.log("PROBLEMS:\n" + problems.join("\n"));
  process.exit(1);
}
console.log("web demo OK");
