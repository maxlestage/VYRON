//! Calculate, in the editor: a selected expression such as `12*3+4`
//! replaced by its value, or the value of the calculation before the
//! caret written after it.

use crate::workbench::Workbench;
use vyron_core::log::Level;

/// Reads a calculation, counting its steps: a number alone is not one.
struct Parser {
    chars: Vec<char>,
    at: usize,
    steps: usize,
}

impl Parser {
    fn new(text: &str) -> Self {
        Parser {
            chars: text.chars().collect(),
            at: 0,
            steps: 0,
        }
    }

    fn spaces(&mut self) {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.spaces();
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Option<f64> {
        let mut x = self.product()?;
        loop {
            if self.eat('+') {
                x += self.product()?;
            } else if self.eat('-') || self.eat('−') {
                x -= self.product()?;
            } else {
                return Some(x);
            }
            self.steps += 1;
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut x = self.unary()?;
        loop {
            // `**` is a power, not two products.
            if self.peek() == Some('*') && self.chars.get(self.at + 1) != Some(&'*') {
                self.at += 1;
                x *= self.unary()?;
            } else if self.eat('×') || self.eat('·') {
                x *= self.unary()?;
            } else if self.eat('/') || self.eat('÷') {
                x /= self.unary()?;
            } else if self.eat('%') {
                x %= self.unary()?;
            } else {
                return Some(x);
            }
            self.steps += 1;
        }
    }

    fn unary(&mut self) -> Option<f64> {
        if self.eat('-') || self.eat('−') {
            return Some(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Option<f64> {
        let x = self.atom()?;
        let starred = self.peek() == Some('*') && self.chars.get(self.at + 1) == Some(&'*');
        if starred || self.peek() == Some('^') {
            self.at += if starred { 2 } else { 1 };
            self.steps += 1;
            return Some(x.powf(self.unary()?));
        }
        Some(x)
    }

    fn atom(&mut self) -> Option<f64> {
        let c = self.peek()?;
        if c == '(' {
            self.at += 1;
            let x = self.sum()?;
            return self.eat(')').then_some(x);
        }
        if c.is_ascii_digit() || c == '.' {
            return self.number();
        }
        if c.is_alphabetic() {
            return self.name();
        }
        None
    }

    fn number(&mut self) -> Option<f64> {
        let rest: String = self.chars[self.at..].iter().collect();
        let radix = match rest.get(..2) {
            Some("0x" | "0X") => 16,
            Some("0b" | "0B") => 2,
            Some("0o" | "0O") => 8,
            _ => 10,
        };
        if radix != 10 {
            let digits: String = rest[2..]
                .chars()
                .take_while(|c| c.is_digit(radix) || *c == '_')
                .collect();
            self.at += 2 + digits.chars().count();
            let clean: String = digits.chars().filter(|c| *c != '_').collect();
            return u64::from_str_radix(&clean, radix).ok().map(|n| n as f64);
        }
        let mut end = 0;
        let bytes = rest.as_bytes();
        let digits = |end: &mut usize| {
            while *end < bytes.len()
                && (bytes[*end].is_ascii_digit()
                    || bytes[*end] == b'_' && *end > 0 && bytes[*end - 1].is_ascii_digit())
            {
                *end += 1;
            }
        };
        digits(&mut end);
        if bytes.get(end) == Some(&b'.') {
            end += 1;
            digits(&mut end);
        }
        // An exponent only when digits follow it.
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let mut e = end + 1;
            if matches!(bytes.get(e), Some(b'+' | b'-')) {
                e += 1;
            }
            if bytes.get(e).is_some_and(u8::is_ascii_digit) {
                end = e;
                digits(&mut end);
            }
        }
        let text: String = rest[..end].chars().filter(|c| *c != '_').collect();
        self.at += end;
        text.parse().ok()
    }

    fn name(&mut self) -> Option<f64> {
        let start = self.at;
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
        {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at].iter().collect();
        let name = name.to_lowercase();
        let constant = match name.as_str() {
            "pi" | "π" => Some(std::f64::consts::PI),
            "tau" | "τ" => Some(std::f64::consts::TAU),
            "e" => Some(std::f64::consts::E),
            _ => None,
        };
        if constant.is_some() && self.peek() != Some('(') {
            return constant;
        }
        if !self.eat('(') {
            return None;
        }
        let mut args = vec![self.sum()?];
        while self.eat(',') || self.eat(';') {
            args.push(self.sum()?);
        }
        if !self.eat(')') {
            return None;
        }
        self.steps += 1;
        let one = |f: fn(f64) -> f64| (args.len() == 1).then(|| f(args[0]));
        match name.as_str() {
            "sqrt" => one(f64::sqrt),
            "cbrt" => one(f64::cbrt),
            "abs" => one(f64::abs),
            "round" => one(f64::round),
            "floor" => one(f64::floor),
            "ceil" => one(f64::ceil),
            "trunc" => one(f64::trunc),
            "ln" => one(f64::ln),
            "log" | "log10" => one(f64::log10),
            "log2" => one(f64::log2),
            "exp" => one(f64::exp),
            "sin" => one(f64::sin),
            "cos" => one(f64::cos),
            "tan" => one(f64::tan),
            "min" => args.iter().copied().reduce(f64::min),
            "max" => args.iter().copied().reduce(f64::max),
            "pow" if args.len() == 2 => Some(args[0].powf(args[1])),
            _ => None,
        }
    }
}

/// The value of a calculation, or None when the text is not one (or the
/// result is not a number: a division by zero).
pub fn evaluate(text: &str) -> Option<f64> {
    let mut p = Parser::new(text);
    let x = p.sum()?;
    p.spaces();
    (p.at == p.chars.len() && p.steps > 0 && x.is_finite()).then_some(x)
}

/// A value written short: whole numbers as they are, others to twelve
/// significant digits.
pub fn format(x: f64) -> String {
    if x == 0.0 {
        return "0".to_owned();
    }
    if x.fract() == 0.0 && x.abs() < 1e15 {
        return format!("{}", x as i64);
    }
    let magnitude = x.abs().log10().floor() as i32;
    if !(-6..15).contains(&magnitude) {
        let s = format!("{x:.11e}");
        let (mantissa, exponent) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{exponent}");
    }
    let decimals = (11 - magnitude).clamp(0, 17) as usize;
    let s = format!("{x:.decimals$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// A selection calculated: its value in its place, or after it when it
/// ends with `=`; the spaces around kept.
pub fn calculated(text: &str) -> Option<String> {
    let start = text.len() - text.trim_start().len();
    let end = text.trim_end().len().max(start);
    let (before, body, after) = (&text[..start], &text[start..end], &text[end..]);
    if let Some(expression) = body.strip_suffix('=') {
        let value = format(evaluate(expression)?);
        return Some(format!("{before}{body} {value}{after}"));
    }
    Some(format!("{before}{}{after}", format(evaluate(body)?)))
}

/// What to write at the caret after `before`, the text of its line up to
/// it: the value of the longest calculation that ends there, ` = 40`, or
/// ` 40` after a `=` already written.
pub fn after_caret(before: &str) -> Option<String> {
    let trimmed = before.trim_end();
    let (source, equals) = match trimmed.strip_suffix('=') {
        Some(s) => (s, true),
        None => (trimmed, false),
    };
    let value = source
        .char_indices()
        .map(|(i, _)| &source[i..])
        .find_map(evaluate)?;
    let value = format(value);
    Some(match (equals, before.ends_with(' ')) {
        (true, true) => value,
        (true, false) => format!(" {value}"),
        (false, _) => format!("{}= {value}", if before.ends_with(' ') { "" } else { " " }),
    })
}

impl Workbench {
    /// Calculates each selection, or the calculation before the caret.
    pub(crate) fn calculate(&mut self) {
        let t = self.strings();
        let Some(d) = self.active_document_mut() else {
            return;
        };
        let any_selected = d.buffer.selections().iter().any(|s| !s.is_empty());
        let done = if any_selected {
            d.buffer.rewrite_selections(&calculated) > 0
        } else {
            let at = d.buffer.selection().head;
            let rope = d.buffer.rope();
            let line_start = rope.line_to_char(rope.char_to_line(at));
            let before = rope.slice(line_start, at).to_string();
            match after_caret(&before) {
                Some(text) => {
                    // The caret after the value.
                    let caret = text.chars().count();
                    d.buffer.replace_with_caret(at..at, &text, caret);
                    true
                }
                None => false,
            }
        };
        if done {
            d.view.scroll_to_caret = true;
        } else {
            self.say(Level::Info, t.calc_nothing.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculations_follow_the_order_of_operations() {
        assert_eq!(evaluate("12*3+4"), Some(40.0));
        assert_eq!(evaluate("12 * (3 + 4)"), Some(84.0));
        assert_eq!(evaluate("2^3^2"), Some(512.0));
        assert_eq!(evaluate("2**10"), Some(1024.0));
        assert_eq!(evaluate("-2^2"), Some(-4.0));
        assert_eq!(evaluate("7 % 3 + 10 / 4"), Some(3.5));
        assert_eq!(evaluate("6 × 7 ÷ 2"), Some(21.0));
        assert_eq!(evaluate("0xff + 0b101 + 1_000"), Some(1260.0));
        assert_eq!(evaluate("1.5e3 / 2"), Some(750.0));
        assert_eq!(evaluate("sqrt(16) + max(1, 5, 3) + round(2.5)"), Some(12.0));
        assert_eq!(evaluate("2pi"), None, "no products without a sign");
        assert!((evaluate("2*pi").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn what_is_not_a_calculation_is_left() {
        assert_eq!(evaluate("42"), None, "a number alone");
        assert_eq!(evaluate("1/0"), None);
        assert_eq!(evaluate("2 +"), None);
        assert_eq!(evaluate("(1 + 2"), None);
        assert_eq!(evaluate("total + 1"), None);
        assert_eq!(evaluate("nope(3)"), None);
        assert_eq!(evaluate(""), None);
    }

    #[test]
    fn values_are_written_short() {
        assert_eq!(format(40.0), "40");
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(-2.5), "-2.5");
        assert_eq!(format(1.0 / 3.0), "0.333333333333");
        assert_eq!(format(2e20), "2e20");
        assert_eq!(format(1.5e-9), "1.5e-9");
    }

    #[test]
    fn a_selection_or_the_text_before_the_caret() {
        assert_eq!(calculated(" 12*3+4 ").as_deref(), Some(" 40 "));
        assert_eq!(calculated("12*3 =").as_deref(), Some("12*3 = 36"));
        assert_eq!(calculated("Nora Petit"), None);
        assert_eq!(after_caret("price: 19.99 * 3").as_deref(), Some(" = 59.97"));
        assert_eq!(after_caret("total = 12 * 3 = ").as_deref(), Some("36"));
        assert_eq!(after_caret("(2 + 3) * 4=").as_deref(), Some(" 20"));
        assert_eq!(after_caret("let x = 5"), None);
    }
}
