//! Dev tool: list MiTeX command aliases that Typst doesn't know, so the
//! prelude can define them. Run: cargo run --example mitex_aliases
use mitex_spec::CommandSpecItem;
use reader_core::world::MathWorld;
use typst_layout::PagedDocument;

fn main() {
    let mut names: Vec<String> = Vec::new();
    for (name, item) in mitex_spec_gen::DEFAULT_SPEC.items() {
        let alias = match item {
            CommandSpecItem::Cmd(c) => c.alias.clone(),
            CommandSpecItem::Env(e) => e.alias.clone(),
        }
        .or_else(|| Some(name.to_string()));
        if let Some(a) = alias {
            names.push(a);
        }
    }
    names.sort();
    names.dedup();
    let prelude = std::env::args()
        .nth(1)
        .map(|p| std::fs::read_to_string(p).unwrap())
        .unwrap_or_default();
    let mut missing = Vec::new();
    for a in &names {
        if a.starts_with('#')
            || a.contains('(')
            || a.contains(' ')
            || a.contains('{')
            || a.is_empty()
        {
            println!("SKIP {a}");
            continue;
        }
        let src = format!("#set text(font: \"New Computer Modern\")\n{prelude}\n$ {a} $");
        let world = MathWorld::new(src);
        let r = typst::compile::<PagedDocument>(&world).output;
        if let Err(errs) = r {
            let msg: Vec<String> = errs.iter().map(|e| e.message.to_string()).collect();
            missing.push(format!("{a}: {}", msg.join("; ")));
        }
    }
    println!("{} aliases, {} fail", names.len(), missing.len());
    for m in missing {
        println!("MISSING {m}");
    }
}
