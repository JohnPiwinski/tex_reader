// Opens the built site in headless Chrome, waits for the reader to draw,
// taps a few buttons, and checks each screen looks right by reading the
// canvas pixels. Prints a rough text picture of each screen into the log.
//
//   node web/smoke.mjs http://localhost:8000/ out-dir
import puppeteer from "puppeteer-core";
import fs from "node:fs";

const [url, out = "web-shots"] = process.argv.slice(2);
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

// Light/dark share of the canvas and a coarse picture of it.
async function look(name) {
  await new Promise((r) => setTimeout(r, 1500));
  await page.screenshot({ path: `${out}/${name}.png` });
  const s = await page.evaluate(() => {
    const c = document.getElementById("canvas");
    // The software renderer draws with a 2D context; read it back.
    const tmp = document.createElement("canvas");
    tmp.width = c.width; tmp.height = c.height;
    const g = tmp.getContext("2d");
    g.drawImage(c, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let ink = 0, paper = 0, n = 0;
    const lum = (i) => (d[i] * 299 + d[i + 1] * 587 + d[i + 2] * 114) / 1000;
    for (let y = 0; y < c.height; y += 4) for (let x = 0; x < c.width; x += 4) {
      const l = lum((y * c.width + x) * 4); n++;
      if (l < 90) ink++; else if (l > 200) paper++;
    }
    const ramp = "@%#*+=-:. ", cols = 45, rows = 50, lines = [];
    for (let r = 0; r < rows; r++) {
      let line = "";
      for (let q = 0; q < cols; q++) {
        let acc = 0, k = 0;
        for (let y = Math.floor(r * c.height / rows); y < (r + 1) * c.height / rows; y += 3)
          for (let x = Math.floor(q * c.width / cols); x < (q + 1) * c.width / cols; x += 3) { acc += lum((y * c.width + x) * 4); k++; }
        line += ramp[Math.min(9, Math.floor((acc / k) * 10 / 256))];
      }
      lines.push("|" + line + "|");
    }
    return { w: c.width, h: c.height, ink: ink / n, paper: paper / n, picture: lines.join("\n") };
  });
  console.log(`--- ${name}: ${s.w}x${s.h}, ${(100 * s.paper).toFixed(1)}% light, ${(100 * s.ink).toFixed(1)}% dark ink`);
  console.log(s.picture);
  return s;
}

const tap = async (x, y) => { await page.mouse.click(x, y); };

const open = await look("1-open");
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
