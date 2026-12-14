//! Built-in real-time expression calculator, radix converter, and unit converter provider.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use gk_core::provider::{
    Provider, ProviderError, ProviderTier, ResultSink, SearchContext, Trigger,
};
use gk_core::types::{Action, ExecuteOutcome, IconRef, Query, ResultItem, ResultView};
use tokio_util::sync::CancellationToken;

use crate::local_windows::copy_text_to_clipboard;
use crate::triggers::default_trigger_for;

/// Real-time calculator supporting math expressions (`+ - * / ^ % ( ) sqrt sin cos tan abs log ln`),
/// base conversions (`0xff`, `255 to hex`), and common unit conversions (`10 km to mile`, `37 c to f`).
#[derive(Debug)]
pub struct SmartCalculatorProvider {
    triggers: Vec<Trigger>,
    last_answers: Arc<RwLock<HashMap<String, String>>>,
}

impl Default for SmartCalculatorProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SmartCalculatorProvider {
    /// Creates a new calculator provider attached to the `=` trigger and automatic math detection.
    #[must_use]
    pub fn new() -> Self {
        Self {
            triggers: default_trigger_for("calc").into_iter().collect(),
            last_answers: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

/// Evaluates a math expression, radix literal, or unit conversion into `(answer, description)`.
#[must_use]
pub fn evaluate_smart_calc(input: &str, explicit_trigger: bool) -> Option<(String, String)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Unit / radix conversion: "<value> <from> to <to>" or "<value><from> in <to>"
    if let Some(conv) = eval_conversion(trimmed) {
        return Some(conv);
    }

    // 2. Hex / binary / octal literal inspection (e.g. "0xff" -> "255")
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Ok(v) = u128::from_str_radix(hex, 16) {
                return Some((v.to_string(), format!("{trimmed} (十六进制 → 十进制)")));
            }
        }
    }
    if let Some(bin) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        if !bin.is_empty() && bin.chars().all(|c| c == '0' || c == '1') {
            if let Ok(v) = u128::from_str_radix(bin, 2) {
                return Some((v.to_string(), format!("{trimmed} (二进制 → 十进制)")));
            }
        }
    }

    // 3. Arithmetic expression (without explicit `=` trigger, require an operator or function call
    //    so plain numbers like "365" don't hijack app search).
    let has_math_syntax = trimmed
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')'));
    if !explicit_trigger && !has_math_syntax {
        return None;
    }

    let val = eval_math_expr(trimmed)?;
    if !val.is_finite() {
        return None;
    }
    let formatted = format_number(val);
    // Avoid echoing a bare number unchanged unless explicitly triggered via `=`.
    if !explicit_trigger && formatted == trimmed {
        return None;
    }
    Some((formatted, format!("计算结果 · {trimmed}")))
}

#[async_trait]
impl Provider for SmartCalculatorProvider {
    fn id(&self) -> &str {
        "calc"
    }

    fn display_name(&self) -> &str {
        "计算器"
    }

    fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    fn priority(&self) -> f32 {
        0.99
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    async fn search(
        &self,
        query: &Query,
        _ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let explicit = query.trigger.is_some();
        let Some((answer, subtitle)) = evaluate_smart_calc(&query.text, explicit) else {
            return Ok(());
        };
        let item_id = ResultItem::make_id(self.id(), &answer);
        {
            let mut guard = self
                .last_answers
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() > 32 {
                guard.clear();
            }
            guard.insert(item_id.clone(), answer.clone());
        }

        let item = ResultItem {
            id: item_id,
            provider_id: self.id().to_owned(),
            title: answer,
            subtitle: Some(subtitle),
            icon: Some(IconRef::Builtin {
                name: "calculator".to_owned(),
            }),
            score: 0.995,
            completion: None,
            actions: vec![Action::new("copy", "复制结果").with_shortcut("Enter")],
            view: ResultView::Inline,
            dedupe_key: None,
            match_indices: Vec::new(),
            provider_priority: 0.99,
        };
        let _ = sink.push(vec![item]).await;
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        _action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let answer = {
            let guard = self
                .last_answers
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard
                .get(item_id)
                .cloned()
                .or_else(|| item_id.split_once(':').map(|(_, v)| v.to_owned()))
        };
        if let Some(text) = answer {
            copy_text_to_clipboard(&text);
        }
        Ok(ExecuteOutcome::hide_and_restore())
    }
}

fn format_number(val: f64) -> String {
    if (val - val.round()).abs() < 1e-10 && val.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation)]
        return format!("{}", val.round() as i64);
    }
    let s = format!("{val:.8}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn eval_conversion(input: &str) -> Option<(String, String)> {
    let lower = input.to_lowercase();
    let (left, right) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
        .or_else(|| lower.split_once(" -> "))
        .or_else(|| lower.split_once(" 转 "))?;
    let target = right.trim();
    let left_trim = left.trim();

    // Base conversion: "255 to hex" / "255 to bin"
    if let Ok(int_val) = left_trim.parse::<u128>() {
        match target {
            "hex" | "16" | "十六进制" => {
                return Some((format!("0x{int_val:X}"), format!("{int_val} → 十六进制")));
            }
            "bin" | "2" | "二进制" => {
                return Some((format!("0b{int_val:b}"), format!("{int_val} → 二进制")));
            }
            "oct" | "8" | "八进制" => {
                return Some((format!("0o{int_val:o}"), format!("{int_val} → 八进制")));
            }
            _ => {}
        }
    }

    // Parse "<number><optional space><unit>"
    let split_idx = left_trim
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(left_trim.len());
    let num_str = left_trim[..split_idx].trim();
    let src_unit = left_trim[split_idx..].trim();
    if num_str.is_empty() || src_unit.is_empty() {
        return None;
    }
    let value: f64 = num_str.parse().ok()?;

    // Temperature
    if let Some(res) = convert_temperature(value, src_unit, target) {
        return Some((
            format!("{} {}", format_number(res), target.to_uppercase()),
            format!("温度换算 · {input}"),
        ));
    }

    // Length (meters)
    if let (Some(f_src), Some(f_dst)) = (length_to_m(src_unit), length_to_m(target)) {
        let res = value * f_src / f_dst;
        return Some((
            format!("{} {target}", format_number(res)),
            format!("长度换算 · {input}"),
        ));
    }

    // Mass (grams)
    if let (Some(f_src), Some(f_dst)) = (mass_to_g(src_unit), mass_to_g(target)) {
        let res = value * f_src / f_dst;
        return Some((
            format!("{} {target}", format_number(res)),
            format!("重量换算 · {input}"),
        ));
    }

    // Data size (bytes)
    if let (Some(f_src), Some(f_dst)) = (data_to_bytes(src_unit), data_to_bytes(target)) {
        let res = value * f_src / f_dst;
        return Some((
            format!("{} {}", format_number(res), target.to_uppercase()),
            format!("存储单位换算 · {input}"),
        ));
    }

    None
}

fn convert_temperature(v: f64, from: &str, to: &str) -> Option<f64> {
    let c = match from {
        "c" | "°c" | "celsius" | "摄氏度" => v,
        "f" | "°f" | "fahrenheit" | "华氏度" => (v - 32.0) * 5.0 / 9.0,
        "k" | "kelvin" => v - 273.15,
        _ => return None,
    };
    match to {
        "c" | "°c" | "celsius" | "摄氏度" => Some(c),
        "f" | "°f" | "fahrenheit" | "华氏度" => Some(c * 9.0 / 5.0 + 32.0),
        "k" | "kelvin" => Some(c + 273.15),
        _ => None,
    }
}

fn length_to_m(u: &str) -> Option<f64> {
    match u {
        "mm" => Some(0.001),
        "cm" => Some(0.01),
        "m" | "meter" | "meters" | "米" => Some(1.0),
        "km" | "公里" | "千米" => Some(1000.0),
        "in" | "inch" | "inches" | "英寸" => Some(0.0254),
        "ft" | "foot" | "feet" | "英尺" => Some(0.3048),
        "yd" | "yard" => Some(0.9144),
        "mi" | "mile" | "miles" | "英里" => Some(1609.344),
        _ => None,
    }
}

fn mass_to_g(u: &str) -> Option<f64> {
    match u {
        "mg" => Some(0.001),
        "g" | "克" => Some(1.0),
        "kg" | "千克" | "公斤" => Some(1000.0),
        "oz" | "盎司" => Some(28.349_523),
        "lb" | "lbs" | "磅" => Some(453.592_37),
        "jin" | "斤" => Some(500.0),
        _ => None,
    }
}

fn data_to_bytes(u: &str) -> Option<f64> {
    match u {
        "b" | "byte" | "bytes" => Some(1.0),
        "kb" => Some(1024.0),
        "mb" => Some(1024.0 * 1024.0),
        "gb" => Some(1024.0 * 1024.0 * 1024.0),
        "tb" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
        _ => None,
    }
}

// --- Recursive-descent arithmetic expression parser ---

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize_math(input: &str) -> Option<Vec<Tok>> {
    let mut chars = input.chars().peekable();
    let mut out = Vec::new();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() || c == '.' || c == '_' {
                    if c != '_' {
                        s.push(c);
                    }
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(Tok::Num(s.parse::<f64>().ok()?));
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_alphanumeric() {
                    s.push(c.to_ascii_lowercase());
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(Tok::Ident(s));
            continue;
        }
        chars.next();
        match ch {
            '+' => out.push(Tok::Plus),
            '-' => out.push(Tok::Minus),
            '*' | '×' => out.push(Tok::Star),
            '/' | '÷' => out.push(Tok::Slash),
            '%' => out.push(Tok::Percent),
            '^' => out.push(Tok::Caret),
            '(' | '（' => out.push(Tok::LParen),
            ')' | '）' => out.push(Tok::RParen),
            _ => return None,
        }
    }
    Some(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn parse_add_sub(&mut self) -> Option<f64> {
        let mut lhs = self.parse_mul_div()?;
        loop {
            match self.peek() {
                Some(Tok::Plus) => {
                    self.next();
                    lhs += self.parse_mul_div()?;
                }
                Some(Tok::Minus) => {
                    self.next();
                    lhs -= self.parse_mul_div()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_mul_div(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        loop {
            match self.peek() {
                Some(Tok::Star) => {
                    self.next();
                    lhs *= self.parse_power()?;
                }
                Some(Tok::Slash) => {
                    self.next();
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Some(Tok::Percent) => {
                    self.next();
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.next();
            let exp = self.parse_power()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Tok::Plus) => {
                self.next();
                self.parse_unary()
            }
            Some(Tok::Minus) => {
                self.next();
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()? {
            Tok::Num(n) => Some(*n),
            Tok::LParen => {
                let inner = self.parse_add_sub()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return None;
                }
                Some(inner)
            }
            Tok::Ident(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                fn_name => {
                    if !matches!(self.next(), Some(Tok::LParen)) {
                        return None;
                    }
                    let arg = self.parse_add_sub()?;
                    if !matches!(self.next(), Some(Tok::RParen)) {
                        return None;
                    }
                    match fn_name {
                        "sqrt" => Some(arg.sqrt()),
                        "abs" => Some(arg.abs()),
                        "sin" => Some(arg.sin()),
                        "cos" => Some(arg.cos()),
                        "tan" => Some(arg.tan()),
                        "ln" => Some(arg.ln()),
                        "log" | "log10" => Some(arg.log10()),
                        "log2" => Some(arg.log2()),
                        "round" => Some(arg.round()),
                        "floor" => Some(arg.floor()),
                        "ceil" => Some(arg.ceil()),
                        _ => None,
                    }
                }
            },
            _ => None,
        }
    }
}

fn eval_math_expr(expr: &str) -> Option<f64> {
    let toks = tokenize_math(expr)?;
    if toks.is_empty() {
        return None;
    }
    let mut parser = Parser {
        toks: &toks,
        pos: 0,
    };
    let val = parser.parse_add_sub()?;
    if parser.pos != toks.len() {
        return None;
    }
    Some(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_precedence_functions_radix_and_units() {
        assert_eq!(
            evaluate_smart_calc("2 + 3 * 4", false).map(|x| x.0),
            Some("14".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("(2 + 3) * 4", false).map(|x| x.0),
            Some("20".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("2^10", false).map(|x| x.0),
            Some("1024".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("sqrt(144)", false).map(|x| x.0),
            Some("12".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("0xff", false).map(|x| x.0),
            Some("255".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("255 to hex", false).map(|x| x.0),
            Some("0xFF".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("1024 mb to gb", false).map(|x| x.0),
            Some("1 GB".to_owned())
        );
        assert_eq!(
            evaluate_smart_calc("0 c to f", false).map(|x| x.0),
            Some("32 F".to_owned())
        );
        // Plain number without `=` does not hijack app search
        assert!(evaluate_smart_calc("365", false).is_none());
        assert_eq!(
            evaluate_smart_calc("365", true).map(|x| x.0),
            Some("365".to_owned())
        );
    }
}
