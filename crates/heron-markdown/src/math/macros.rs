//! A bounded control-word expander for paper inserts. No TeX execution or file access.
use super::{MathDiagnostic, MathDiagnosticKind, MAX_MATH_TOKENS};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    at: usize,
}

type Tokens<'a> = VecDeque<Token<'a>>;
type Result<T> = std::result::Result<T, MathDiagnostic>;

struct Definition<'a> {
    count: usize,
    default: Option<Vec<Token<'a>>>,
    body: Vec<Token<'a>>,
}

#[derive(Default, Clone)]
pub(super) struct Macros<'a>(HashMap<&'a str, std::rc::Rc<Definition<'a>>>);

pub(super) struct Expansion {
    pub chars: Vec<char>,
    pub offsets: Vec<usize>,
    pub declared: bool,
}

fn error(t: Token<'_>, msg: impl Into<String>) -> MathDiagnostic {
    MathDiagnostic {
        offset: t.at,
        kind: MathDiagnosticKind::InvalidMacro,
        message: msg.into(),
        command: None,
    }
}

// Keep control words and escaped punctuation atomic. Offsets count Unicode characters.
fn tokenize(source: &str) -> Tokens<'_> {
    let mut result = Tokens::new();
    let mut iter = source.char_indices().enumerate().peekable();
    while let Some((at, (begin, ch))) = iter.next() {
        if ch == '%' {
            for (_, (_, c)) in iter.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            continue;
        }
        if ch == '\\' {
            if let Some((_, (_, c))) = iter.next() {
                if c.is_ascii_alphabetic() {
                    while iter
                        .next_if(|(_, (_, c))| c.is_ascii_alphabetic())
                        .is_some()
                    {}
                }
            }
        }
        let end = iter.peek().map_or(source.len(), |(_, (i, _))| *i);
        result.push_back(Token {
            text: &source[begin..end],
            at,
        });
    }
    result
}

fn skip(input: &mut Tokens<'_>) {
    while input.front().is_some_and(|t| t.text.trim().is_empty()) {
        input.pop_front();
    }
}

fn group<'a>(input: &mut Tokens<'a>, call: Token<'a>, open: &str) -> Result<Vec<Token<'a>>> {
    skip(input);
    let close = if open == "{" { "}" } else { "]" };
    if input.pop_front().is_none_or(|t| t.text != open) {
        return Err(error(
            call,
            format!("{} 缺少 {open}…{close} 参数", call.text),
        ));
    }
    let mut depth = 0;
    let mut out = vec![];
    while let Some(t) = input.pop_front() {
        if t.text == close && depth == 0 {
            return Ok(out);
        }
        match t.text {
            "{" => depth += 1,
            "}" if depth > 0 => depth -= 1,
            _ => {}
        }
        out.push(t);
    }
    Err(error(call, format!("{} 缺少 {close}", call.text)))
}

fn word(s: &str) -> bool {
    s.len() > 1 && s.starts_with('\\') && s[1..].bytes().all(|c| c.is_ascii_alphabetic())
}

fn parameter(token: Token<'_>, count: usize) -> Option<usize> {
    let d = token.text.parse::<usize>().ok()?;
    (1..=count).contains(&d).then(|| d - 1)
}

impl<'a> Macros<'a> {
    fn define(&mut self, input: &mut Tokens<'a>, call: Token<'a>) -> Result<()> {
        skip(input);
        let starred = input.front().is_some_and(|t| t.text == "*");
        if starred {
            input.pop_front();
            skip(input);
        }
        let name = if input.front().is_some_and(|t| t.text == "{") {
            let name = group(input, call, "{")?;
            if name.len() != 1 {
                return Err(error(call, "请用单个命令名定义宏"));
            }
            name[0]
        } else {
            input.pop_front().ok_or_else(|| error(call, "缺少宏名称"))?
        };
        if !word(name.text) {
            return Err(error(name, "宏名称应为反斜杠和英文字母"));
        }
        skip(input);
        let mut count = 0;
        let mut default = None;
        if call.text == r"\def" {
            while input.front().is_some_and(|t| t.text == "#") {
                input.pop_front();
                count += 1;
                if input.pop_front().and_then(|t| parameter(t, 9)) != Some(count - 1) {
                    return Err(error(call, "宏参数应按 #1 到 #9 顺序定义"));
                }
            }
        } else if input.front().is_some_and(|t| t.text == "[") {
            let n = group(input, call, "[")?;
            let [digit] = n.as_slice() else {
                return Err(error(call, "宏参数个数须为 0 到 9"));
            };
            count = digit
                .text
                .parse()
                .map_err(|_| error(*digit, "宏参数个数须为 0 到 9"))?;
            skip(input);
            if count > 0 && input.front().is_some_and(|t| t.text == "[") {
                default = Some(group(input, call, "[")?);
            }
        }
        let mut body = group(input, call, "{")?;
        if call.text == r"\DeclareMathOperator" {
            let mut wrapped = vec![Token {
                text: r"\operatorname",
                ..call
            }];
            if starred {
                wrapped.push(Token { text: "*", ..call });
            }
            wrapped.push(Token { text: "{", ..call });
            wrapped.append(&mut body);
            wrapped.push(Token { text: "}", ..call });
            body = wrapped;
        }
        for (i, t) in body.iter().enumerate() {
            if t.text == "#" && body.get(i + 1).and_then(|p| parameter(*p, count)).is_none() {
                return Err(error(*t, "宏参数超出了声明的个数"));
            }
        }
        let key = name.text;
        if self.0.contains_key(key) {
            match call.text {
                r"\providecommand" => return Ok(()),
                r"\renewcommand" | r"\def" => {}
                _ => return Err(error(name, format!("{key} 已定义，请使用 \\renewcommand"))),
            }
        }
        self.0.insert(
            key,
            std::rc::Rc::new(Definition {
                count,
                default,
                body,
            }),
        );
        Ok(())
    }

    pub fn expand(&mut self, source: &'a str) -> Result<Expansion> {
        let mut out = Expansion {
            chars: vec![],
            offsets: vec![],
            declared: false,
        };
        let mut input = tokenize(source);
        let mut budget = MAX_MATH_TOKENS;
        let mut calls = 0;
        let mut after_word = false;
        while let Some(t) = input.pop_front() {
            if matches!(
                t.text,
                r"\newcommand"
                    | r"\renewcommand"
                    | r"\providecommand"
                    | r"\def"
                    | r"\DeclareMathOperator"
            ) {
                self.define(&mut input, t)?;
                out.declared = true;
                continue;
            }
            if let Some(def) = self.0.get(t.text) {
                calls += 1;
                if calls > 1024 {
                    return Err(error(t, "宏调用过多，请检查循环定义"));
                }
                let mut args = vec![];
                if let Some(default) = &def.default {
                    skip(&mut input);
                    args.push(if input.front().is_some_and(|p| p.text == "[") {
                        group(&mut input, t, "[")?
                    } else {
                        budget = budget
                            .checked_sub(default.len())
                            .ok_or_else(|| error(t, "宏展开超过上限"))?;
                        default.iter().map(|p| Token { at: t.at, ..*p }).collect()
                    });
                }
                while args.len() < def.count {
                    skip(&mut input);
                    let Some(arg) = input
                        .front()
                        .copied()
                        .filter(|p| !matches!(p.text, "}" | "&" | r"\\" | r"\end" | "$" | r"\]"))
                    else {
                        return Err(error(
                            t,
                            format!("{} 缺少第 {} 个参数", t.text, args.len() + 1),
                        ));
                    };
                    args.push(if arg.text == "{" {
                        group(&mut input, t, "{")?
                    } else {
                        input.pop_front();
                        vec![arg]
                    });
                }
                let mut replacement = vec![];
                let mut body = def.body.iter();
                while let Some(part) = body.next() {
                    let mut push = |p: Token<'a>| -> Result<()> {
                        budget = budget
                            .checked_sub(p.text.len())
                            .ok_or_else(|| error(t, "宏展开超过上限，请检查循环定义"))?;
                        replacement.push(p);
                        Ok(())
                    };
                    if part.text == "#" {
                        let i = body
                            .next()
                            .and_then(|p| parameter(*p, args.len()))
                            .ok_or_else(|| error(t, "宏参数无效"))?;
                        for &a in &args[i] {
                            push(a)?;
                        }
                    } else {
                        push(Token { at: t.at, ..*part })?;
                    }
                }
                for p in replacement.into_iter().rev() {
                    input.push_front(p);
                }
                continue;
            }
            if after_word && t.text.as_bytes()[0].is_ascii_alphabetic() {
                out.chars.push(' ');
                out.offsets.push(t.at);
            }
            after_word = word(t.text);
            for c in t.text.chars() {
                out.chars.push(c);
                out.offsets.push(t.at);
            }
        }
        out.offsets.push(source.chars().count());
        Ok(out)
    }
}
