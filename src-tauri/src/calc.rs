//! Calculadora mínima: + - * / % ^ e parênteses. Aceita vírgula decimal.

pub fn eval(input: &str) -> Option<String> {
    let s: String = input
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            'x' | 'X' | '×' => '*',
            '÷' => '/',
            c => c,
        })
        .collect();
    let s = s.strip_prefix('=').unwrap_or(&s);
    const OPS: &str = "+-*/%^()";
    let ok_chars = s.chars().all(|c| c.is_ascii_digit() || c == '.' || OPS.contains(c));
    let has_op = s.chars().skip(1).any(|c| OPS.contains(c));
    if s.is_empty() || !ok_chars || !has_op || !s.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut p = Parser { c: s.as_bytes(), i: 0 };
    let v = p.expr()?;
    if p.i != p.c.len() || !v.is_finite() {
        return None;
    }
    Some(format(v))
}

fn format(v: f64) -> String {
    if v.fract().abs() < 1e-9 && v.abs() < 1e15 {
        return format!("{}", v.round() as i64);
    }
    let s = format!("{:.10}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct Parser<'a> {
    c: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.c.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.i += 1;
            let r = self.term()?;
            v = if op == b'+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        while let Some(op @ (b'*' | b'/' | b'%')) = self.peek() {
            self.i += 1;
            let r = self.unary()?;
            v = match op {
                b'*' => v * r,
                b'/' => v / r,
                _ => v % r,
            };
        }
        Some(v)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            b'+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if self.peek() == Some(b'^') {
            self.i += 1;
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn atom(&mut self) -> Option<f64> {
        if self.peek()? == b'(' {
            self.i += 1;
            let v = self.expr()?;
            if self.peek()? != b')' {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9' | b'.')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.c[start..self.i]).ok()?.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::eval;

    #[test]
    fn basics() {
        assert_eq!(eval("2+2").as_deref(), Some("4"));
        assert_eq!(eval("2 + 3 * 4").as_deref(), Some("14"));
        assert_eq!(eval("(2+3)*4").as_deref(), Some("20"));
        assert_eq!(eval("1/4").as_deref(), Some("0.25"));
        assert_eq!(eval("1,5*2").as_deref(), Some("3"));
        assert_eq!(eval("-2^2").as_deref(), Some("-4"));
        assert_eq!(eval("2^10").as_deref(), Some("1024"));
        assert_eq!(eval("10 x 3").as_deref(), Some("30"));
        assert_eq!(eval("chrome"), None);
        assert_eq!(eval("42"), None);
        assert_eq!(eval("1/0"), None);
    }
}
