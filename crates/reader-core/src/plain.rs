//! LaTeX math as plain Unicode text, for places that show text, not a
//! typeset equation (the table of contents). Best effort: common symbols,
//! blackboard bold and simple sub/superscripts; anything else is kept as
//! written, minus braces.

pub fn latex_to_plain(latex: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = latex.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let start = i + 1;
                let mut j = start;
                while j < chars.len() && chars[j].is_ascii_alphabetic() {
                    j += 1;
                }
                if j == start {
                    // Escaped symbol like \{ or a spacing command like \,.
                    if let Some(&n) = chars.get(start) {
                        if !matches!(n, ',' | ';' | ':' | '!' | ' ') {
                            out.push(n);
                        }
                    }
                    i = start + 1;
                    continue;
                }
                let name: String = chars[start..j].iter().collect();
                i = j;
                // Font commands: \mathbb{Z} -> ℤ, \mathrm{x} -> x.
                if matches!(
                    name.as_str(),
                    "mathbb" | "mathrm" | "mathbf" | "mathcal" | "text" | "mathit" | "operatorname"
                ) {
                    let (arg, next) = group(&chars, i);
                    i = next;
                    if name == "mathbb" {
                        out.extend(arg.chars().map(blackboard));
                    } else {
                        out.push_str(&latex_to_plain(&arg));
                    }
                    continue;
                }
                match symbol(&name) {
                    Some(s) => out.push_str(s),
                    None => out.push_str(&name),
                }
            }
            '^' | '_' => {
                let (arg, next) = group(&chars, i + 1);
                i = next;
                let plain = latex_to_plain(&arg);
                let mapped: Option<String> = plain
                    .chars()
                    .map(|ch| {
                        if c == '^' {
                            superscript(ch)
                        } else {
                            subscript(ch)
                        }
                    })
                    .collect();
                match mapped {
                    Some(m) => out.push_str(&m),
                    None => {
                        out.push(c);
                        out.push_str(&plain);
                    }
                }
            }
            '{' | '}' => i += 1,
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The argument at `i`: a `{...}` group or a single character.
fn group(chars: &[char], mut i: usize) -> (String, usize) {
    while i < chars.len() && chars[i] == ' ' {
        i += 1;
    }
    if chars.get(i) == Some(&'{') {
        let mut depth = 0;
        let start = i + 1;
        while i < chars.len() {
            match chars[i] {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return (chars[start..i].iter().collect(), i + 1);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        (chars[start..].iter().collect(), chars.len())
    } else if chars.get(i) == Some(&'\\') {
        let mut j = i + 1;
        while j < chars.len() && chars[j].is_ascii_alphabetic() {
            j += 1;
        }
        (
            chars[i..j.max(i + 2).min(chars.len())].iter().collect(),
            j.max(i + 2).min(chars.len()),
        )
    } else {
        (
            chars.get(i).map(|c| c.to_string()).unwrap_or_default(),
            (i + 1).min(chars.len()),
        )
    }
}

fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "partial" => "∂",
        "nabla" => "∇",
        "infty" => "∞",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "mapsto" => "↦",
        "times" => "×",
        "cdot" => "·",
        "circ" => "∘",
        "otimes" => "⊗",
        "oplus" => "⊕",
        "cong" => "≅",
        "simeq" => "≃",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "in" => "∈",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "smile" => "⌣",
        "wedge" => "∧",
        "vee" => "∨",
        "ldots" | "dots" | "cdots" => "…",
        "bullet" => "•",
        "ast" => "∗",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "quad" | "qquad" => " ",
        "langle" => "⟨",
        "rangle" => "⟩",
        "mid" => "|",
        "left" | "right" | "big" | "Big" | "displaystyle" => "",
        _ => return None,
    })
}

fn blackboard(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        'A'..='Z' => char::from_u32('𝔸' as u32 + (c as u32 - 'A' as u32)).unwrap_or(c),
        _ => c,
    }
}

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'k' => 'ᵏ',
        'm' => 'ᵐ',
        'p' => 'ᵖ',
        'q' => 'ᑫ',
        'T' => 'ᵀ',
        '∗' => '*',
        '*' => '*',
        _ => return None,
    })
}

fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'n' => 'ₙ',
        'i' => 'ᵢ',
        'k' => 'ₖ',
        'm' => 'ₘ',
        'p' => 'ₚ',
        'j' => 'ⱼ',
        'x' => 'ₓ',
        'a' => 'ₐ',
        'e' => 'ₑ',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::latex_to_plain as p;

    #[test]
    fn common_heading_math() {
        assert_eq!(p("(D^n, S^{n-1})"), "(Dⁿ, Sⁿ⁻¹)");
        assert_eq!(p(r"H^\bullet(T^2; \mathbb{Z})"), "H^•(T²; ℤ)");
        assert_eq!(p(r"\mathbb{RP}^2"), "ℝℙ²");
        assert_eq!(p(r"x_{i,j}"), "x_i,j");
        assert_eq!(p(r"\alpha \smile \beta"), "α ⌣ β");
    }
}
