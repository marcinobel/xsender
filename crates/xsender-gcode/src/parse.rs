//! Tokenizing one line of G-code into words.

use serde::{Deserialize, Serialize};

/// One letter-number pair, such as `G1` or `X-1.5`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub letter: char,
    pub value: f64,
}

impl Word {
    /// True if this is the given G or M code (`G38.2` is `is('G', 38.2)`).
    pub fn is(&self, letter: char, code: f64) -> bool {
        self.letter == letter && (self.value - code).abs() < 1e-6
    }
}

/// A parsed line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub words: Vec<Word>,
    /// Text of `( ... )` and `; ...` comments, joined.
    pub comment: Option<String>,
    /// `/` at the start of the line (optional block delete).
    pub block_delete: bool,
    /// True when the line holds a token that is not a valid word.
    pub invalid: Option<String>,
}

impl Block {
    pub fn get(&self, letter: char) -> Option<f64> {
        self.words.iter().find(|w| w.letter == letter).map(|w| w.value)
    }
    pub fn has_code(&self, letter: char, code: f64) -> bool {
        self.words.iter().any(|w| w.is(letter, code))
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// Removes comments and surrounding whitespace, keeping the line ready to send
/// to the controller. `%` program markers become empty lines.
pub fn clean_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0u32;
    for c in line.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ';' if depth == 0 => break,
            '\r' | '\n' => {}
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let t = out.trim();
    if t == "%" { String::new() } else { t.to_string() }
}

/// Parses one line. Never fails: bad tokens are reported in `Block::invalid`.
pub fn parse_line(line: &str) -> Block {
    let mut block = Block::default();
    let mut comments: Vec<String> = Vec::new();
    let mut code = String::with_capacity(line.len());
    let mut depth = 0u32;
    let mut cur_comment = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                depth += 1;
                if depth > 1 {
                    cur_comment.push(c)
                }
            }
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    comments.push(std::mem::take(&mut cur_comment).trim().to_string());
                } else {
                    cur_comment.push(c)
                }
            }
            ';' if depth == 0 => {
                let rest: String = chars.by_ref().collect();
                comments.push(rest.trim().to_string());
                break;
            }
            _ if depth > 0 => cur_comment.push(c),
            _ => code.push(c),
        }
    }
    if !comments.is_empty() {
        block.comment = Some(comments.join(" "));
    }
    let bytes: Vec<char> = code.trim().chars().collect();
    let mut i = 0;
    if bytes.first() == Some(&'/') {
        block.block_delete = true;
        i = 1;
    }
    if bytes.len() == 1 && bytes[0] == '%' {
        return block;
    }
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if !c.is_ascii_alphabetic() {
            // grblHAL and gSender accept a checksum suffix like `*57`; ignore it.
            if c == '*' {
                break;
            }
            block.invalid.get_or_insert_with(|| c.to_string());
            i += 1;
            continue;
        }
        let letter = c.to_ascii_uppercase();
        i += 1;
        // Optional whitespace between letter and number.
        while i < bytes.len() && bytes[i].is_whitespace() {
            i += 1;
        }
        let start = i;
        if i < bytes.len() && (bytes[i] == '-' || bytes[i] == '+') {
            i += 1;
        }
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == '.') {
            i += 1;
        }
        let num: String = bytes[start..i].iter().collect();
        match num.parse::<f64>() {
            Ok(v) => block.words.push(Word { letter, value: v }),
            Err(_) => {
                // `$`-style system commands and words like "Fx" land here.
                block.invalid.get_or_insert_with(|| format!("{letter}{num}"));
            }
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_words_and_comments() {
        let b = parse_line("N10 G1 X-1.5 y2 (cut) F500 ; tail");
        assert_eq!(b.get('X'), Some(-1.5));
        assert_eq!(b.get('Y'), Some(2.0));
        assert_eq!(b.get('F'), Some(500.0));
        assert!(b.has_code('G', 1.0));
        assert_eq!(b.comment.as_deref(), Some("cut tail"));
        assert!(b.invalid.is_none());
    }

    #[test]
    fn decimal_codes_and_spaces() {
        let b = parse_line("G38.2 Z -10 F 100");
        assert!(b.has_code('G', 38.2));
        assert_eq!(b.get('Z'), Some(-10.0));
        assert_eq!(b.get('F'), Some(100.0));
    }

    #[test]
    fn clean_line_strips() {
        assert_eq!(clean_line("  G0 X1 (a) Y2 ; b\r"), "G0 X1  Y2");
        assert_eq!(clean_line("%"), "");
        assert_eq!(clean_line("(only)"), "");
    }

    #[test]
    fn invalid_token_flagged() {
        let b = parse_line("G1 X1 #5");
        assert!(b.invalid.is_some());
    }
}
