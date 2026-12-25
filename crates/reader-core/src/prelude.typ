// Definitions for the helper names that MiTeX's LaTeX-to-Typst converter
// emits. MiTeX normally ships these in its Typst package; that package isn't
// reachable from here, so these are written from scratch to match what the
// converter outputs (see examples/cvt.rs and the tests in math.rs).

#let mitex-plain(c) = {
  if type(c) == str { c }
  else if c == none { "" }
  else if c.has("text") { c.text }
  else if c.has("children") { c.children.map(mitex-plain).join() }
  else if c.has("body") { mitex-plain(c.body) }
  else { "" }
}

// Square roots: \sqrt{x} -> mitexsqrt(x), \sqrt[n]{x} -> mitexsqrt(\[n \], x).
#let mitexsqrt(..args) = {
  let a = args.pos()
  if a.len() == 1 { math.sqrt(a.at(0)) } else {
    let idx = a.at(0)
    let inner = if idx.has("children") and idx.children.len() >= 2 {
      idx.children.slice(1, -1).join()
    } else { idx }
    math.root(inner, a.at(1))
  }
}

// Sized delimiters.
#let big(it) = math.lr(it, size: 1.2em)
#let Big(it) = math.lr(it, size: 1.8em)
#let bigg(it) = math.lr(it, size: 2.4em)
#let Bigg(it) = math.lr(it, size: 3em)

// Styles.
#let mitexdisplay(it) = math.display(it)
#let mitexinline(it) = math.inline(it)
#let mitexscript(it) = math.script(it)
#let mitexsscript(it) = math.sscript(it)
#let mitexmathbf(it) = math.upright(math.bold(it))
#let mitexbold(it) = math.bold(it)
#let mitexcal(it) = math.cal(it)
#let mitexfrak(it) = math.frak(it)
#let mitexmono(it) = math.mono(it)
#let mitexsans(it) = math.sans(it)
#let mitexitalic(it) = math.italic(it)
#let mitexupright(it) = math.upright(it)

// Braces with annotations attached as limits: \overbrace{x}^{n}.
#let mitexoverbrace(it) = math.limits(math.overbrace(it))
#let mitexunderbrace(it) = math.limits(math.underbrace(it))
#let mitexoverbracket(it) = math.limits(math.overbracket(it))
#let mitexunderbracket(it) = math.limits(math.underbracket(it))

#let operatornamewithlimits(it) = math.limits(math.op(math.upright(mitex-plain(it))))
#let negthinspace = h(-0.1667em)
#let atop(a, b) = math.vec(delim: none, a, b)
#let brack(a, b) = math.vec(delim: "[", a, b)

// Colours: \color{red} x -> mitexcolor(r e d, x).
#let mitex-colors = (
  red: red, blue: blue, green: green, black: black, white: white, gray: gray,
  grey: gray, orange: orange, purple: purple, yellow: yellow, cyan: aqua,
  magenta: fuchsia, teal: teal, navy: navy, maroon: maroon, olive: olive,
  lime: lime, brown: rgb("#8b4513"),
)
#let mitex-color(name) = mitex-colors.at(mitex-plain(name).replace(" ", ""), default: black)
#let mitexcolor(name, ..body) = text(fill: mitex-color(name), body.pos().join())
#let colortext(name, body) = text(fill: mitex-color(name), body)

// Environments.
#let aligned(it) = it
#let alignedat(arg0: none, it) = it
#let gathered(it) = it
#let split(it) = it
#let rcases(..args) = math.cases(reverse: true, ..args)
#let dcases(..args) = math.cases(..args.pos().map(r => math.display(r)))
#let matrix(..args) = math.mat(delim: none, ..args)
#let pmatrix(..args) = math.mat(delim: "(", ..args)
#let bmatrix(..args) = math.mat(delim: "[", ..args)
#let Bmatrix(..args) = math.mat(delim: "{", ..args)
#let vmatrix(..args) = math.mat(delim: "|", ..args)
#let Vmatrix(..args) = math.mat(delim: "‖", ..args)
#let smallmatrix(..args) = math.inline(math.mat(delim: none, ..args))
#let mitexarray(arg0: none, ..args) = math.mat(delim: none, ..args)

// Text inside math.
#let textmath(it) = text(font: "New Computer Modern", it)
#let textbf(it) = text(font: "New Computer Modern", weight: "bold", it)
#let textit(it) = text(font: "New Computer Modern", style: "italic", it)
#let emph(it) = textit(it)
#let textrm(it) = textmath(it)
#let textup(it) = textmath(it)
#let textmd(it) = textmath(it)
#let textnormal(it) = textmath(it)
#let textsf(it) = text(font: "New Computer Modern Sans", it)
#let texttt(it) = text(font: "DejaVu Sans Mono", size: 0.9em, it)

// Things that only make sense in a full document: drop them quietly.
#let mitexlabel(..args) = none
#let mitexcaption(..args) = none
#let toprule = none
#let midrule = none
#let bottomrule = none

// Operators and functions without a Typst builtin.
#let operatorname(it) = math.op(math.upright(mitex-plain(it)))
#let mitex-op(name) = math.op(name)
#let mitex-lim(name) = math.op(name, limits: true)
#let argmax = mitex-lim("arg max")
#let argmin = mitex-lim("arg min")
#let plim = mitex-lim("plim")
#let injlim = mitex-lim("inj lim")
#let projlim = mitex-lim("proj lim")
#let arctg = mitex-op("arctg")
#let arcctg = mitex-op("arcctg")
#let cosec = mitex-op("cosec")
#let cotg = mitex-op("cotg")
#let ch = mitex-op("ch")
#let sh = mitex-op("sh")
#let th = mitex-op("th")
#let cth = mitex-op("cth")
#let pmod(it) = $quad (mod it)$
#let pod(it) = $quad (it)$
#let mathop(it) = math.op(it)
#let mathbin(it) = it
#let mathrel(it) = it
#let mathord(it) = it
#let mathopen(it) = it
#let mathclose(it) = it
#let mathpunct(it) = it
#let mathinner(it) = it
#let mathclap(it) = box(width: 0pt, align(center, it))
#let middle(it) = it

// Fractions and binomials in fixed styles.
#let dfrac(a, b) = math.display(math.frac(a, b))
#let tfrac(a, b) = math.inline(math.frac(a, b))
#let cfrac(a, b) = math.display(math.frac(a, b))
#let dbinom(a, b) = math.display(math.binom(a, b))
#let tbinom(a, b) = math.inline(math.binom(a, b))

// Stacking.
#let overset(a, b) = math.attach(math.limits(b), t: a)
#let underset(a, b) = math.attach(math.limits(b), b: a)
#let stackrel(a, b) = math.attach(math.limits(b), t: a)
#let substack(it) = it
#let mitex-xarrow(sym, it) = math.attach(math.stretch(sym, size: 100% + 1em), t: it)
#let xrightarrow(it) = mitex-xarrow(sym.arrow.r, it)
#let xleftarrow(it) = mitex-xarrow(sym.arrow.l, it)
#let xRightarrow(it) = mitex-xarrow(sym.arrow.r.double, it)
#let xLeftarrow(it) = mitex-xarrow(sym.arrow.l.double, it)
#let xleftrightarrow(it) = mitex-xarrow(sym.arrow.l.r, it)
#let xLeftrightarrow(it) = mitex-xarrow(sym.arrow.l.r.double, it)
#let xhookrightarrow(it) = mitex-xarrow(sym.arrow.r.hook, it)
#let xhookleftarrow(it) = mitex-xarrow(sym.arrow.l.hook, it)
#let xmapsto(it) = mitex-xarrow(sym.arrow.r.bar, it)
#let xtwoheadrightarrow(it) = mitex-xarrow(sym.arrow.r.twohead, it)
#let xtwoheadleftarrow(it) = mitex-xarrow(sym.arrow.l.twohead, it)
#let xrightharpoonup(it) = mitex-xarrow(sym.harpoon.rt, it)
#let xrightharpoondown(it) = mitex-xarrow(sym.harpoon.rb, it)
#let xleftharpoonup(it) = mitex-xarrow(sym.harpoon.lt, it)
#let xleftharpoondown(it) = mitex-xarrow(sym.harpoon.lb, it)
#let xrightleftharpoons(it) = mitex-xarrow(sym.harpoons.rtlb, it)
#let xleftrightharpoons(it) = mitex-xarrow(sym.harpoons.ltrb, it)
#let xtofrom(it) = mitex-xarrow(sym.arrows.rl, it)
#let xlongequal(it) = mitex-xarrow(sym.eq, it)

// Accents and decorations.
#let overleftrightarrow(it) = math.accent(it, sym.arrow.l.r)
#let overleftharpoon(it) = math.accent(it, sym.harpoon.lt)
#let overrightharpoon(it) = math.accent(it, sym.harpoon.rt)
#let overlinesegment(it) = math.overline(it)
#let overgroup(it) = math.accent(it, "⏠")
#let undergroup(it) = math.underline(it)
#let underbar(it) = math.underline(it)
#let mathring(it) = math.accent(it, "∘")
#let boxed(it) = box(stroke: 0.5pt, inset: 3pt, it)
#let fbox(it) = boxed(it)
#let colorbox(name, it) = box(fill: mitex-color(name), inset: 2pt, it)
#let cancel(it) = math.cancel(it)
#let bcancel(it) = math.cancel(inverted: true, it)
#let xcancel(it) = math.cancel(cross: true, it)
#let sout(it) = strike(it)

// Spacing and phantoms.
#let enspace = h(0.5em)
#let negmedspace = h(-0.2222em)
#let negthickspace = h(-0.2778em)
#let negthinmedspace = h(-0.1667em)
#let hspace(it) = h(1em)
#let vspace(it) = none
#let phantom(it) = hide(it)
#let hphantom(it) = box(height: 0pt, hide(it))
#let vphantom(it) = box(width: 0pt, hide(it))
#let raisebox(amount, it) = it
#let hbox(it) = it
#let smallint = math.inline(sym.integral)
#let thickapprox = sym.approx
#let thicksim = sym.tilde.op

// Upright Greek capitals (\varGamma etc. are italic in LaTeX).
#let varGamma = math.italic(sym.Gamma)
#let varDelta = math.italic(sym.Delta)
#let varTheta = math.italic(sym.Theta)
#let varLambda = math.italic(sym.Lambda)
#let varXi = math.italic(sym.Xi)
#let varPi = math.italic(sym.Pi)
#let varSigma = math.italic(sym.Sigma)
#let varUpsilon = math.italic(sym.Upsilon)
#let varPhi = math.italic(sym.Phi)
#let varPsi = math.italic(sym.Psi)
#let varOmega = math.italic(sym.Omega)

// Physics-style brackets.
#let bra(it) = math.lr($chevron.l$ + it + $bar.v$)
#let ket(it) = math.lr($bar.v$ + it + $chevron.r$)
#let braket(it) = math.lr($chevron.l$ + it + $chevron.r$)
#let Bra(it) = bra(it)
#let Ket(it) = ket(it)
#let Braket(it) = braket(it)
#let mitexset(it) = math.lr($\{$ + it + $\}$)
#let Set(it) = mitexset(it)

#let TeX = text(font: "New Computer Modern", "TeX")
#let LaTeX = text(font: "New Computer Modern", "LaTeX")
#let KaTeX = text(font: "New Computer Modern", "KaTeX")
#let textwidth = 100%
#let itemize(..args) = none
#let enumerate(..args) = none
#let table(..args) = none
#let figure(..args) = none





#let mitextag(it) = h(1fr) + [(#it)]
#let mitexeqref(it) = [(#it)]
