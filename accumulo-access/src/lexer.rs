// Copyright 2024 Lars Wilhelmsen <sral-backwards@sral.org>. All rights reserved.
// Use of this source code is governed by the MIT or Apache-2.0 license that can be found in the LICENSE_MIT or LICENSE_APACHE files.

use std::fmt::Display;
use std::iter::Peekable;
use std::str::Chars;
use thiserror::Error;

#[derive(Debug, PartialEq, Clone)]
pub enum Token {
    #[allow(clippy::enum_variant_names)]
    AccessToken(String),
    OpenParen,
    CloseParen,
    And,
    Or,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Operator {
    Conjunction,
    Disjunction,
}

impl Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Token::AccessToken(token) => write!(f, "{:?}", token),
            Token::OpenParen => write!(f, "("),
            Token::CloseParen => write!(f, ")"),
            Token::And => write!(f, "&"),
            Token::Or => write!(f, "|"),
        }
    }
}

/// `Lexer` is a lexical analyzer (tokenizer) for authorization expressions.
#[derive(Debug, Clone)]
pub struct Lexer<'a> {
    inner_peekable_iterator: Peekable<Chars<'a>>,
    position: usize,
}

#[derive(Error, Debug, PartialEq, Clone)]
pub enum LexerError {
    UnexpectedCharacter(char, usize),
    /// The input ended inside the quoted access token starting at the given position.
    UnterminatedQuotedAccessToken(usize),
}

impl Display for LexerError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            LexerError::UnexpectedCharacter(c, position) => {
                write!(f, "Unexpected character '{}' at position {}", c, position)
            }
            LexerError::UnterminatedQuotedAccessToken(position) => write!(
                f,
                "Unterminated quoted access token starting at position {}",
                position
            ),
        }
    }
}

impl<'a> Lexer<'a> {
    /// Creates a new `Lexer` instance.
    ///
    /// # Arguments
    ///
    /// * `input` - The authorization expression to tokenize.
    pub fn new(input: &'a str) -> Self {
        let inner_peekable_iterator = input.chars().peekable();
        Lexer {
            inner_peekable_iterator,
            position: 0,
        }
    }

    fn read_char(&mut self) -> Option<char> {
        let c = self.inner_peekable_iterator.next();
        if c.is_some() {
            self.position += 1;
        }
        c
    }

    fn peek_char(&mut self) -> Option<&char> {
        self.inner_peekable_iterator.peek()
    }
}

pub(crate) fn is_allowed_char_for_unquoted_access_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || c == ':' || c == '/'
}

impl Iterator for Lexer<'_> {
    type Item = Result<Token, LexerError>;

    fn next(&mut self) -> Option<Self::Item> {
        let c = self.read_char()?;
        let r = match c {
            '(' => {
                //self.read_char();
                Ok(Token::OpenParen)
            }

            ')' => {
                //self.read_char();
                Ok(Token::CloseParen)
            }
            '&' => {
                //self.read_char();
                Ok(Token::And)
            }
            '|' => {
                //self.read_char();
                Ok(Token::Or)
            }
            '"' => self.handle_quoted_access_token(),
            _ if is_allowed_char_for_unquoted_access_token(c) => {
                self.handle_unquoted_access_token(c)
            }
            _ => {
                //self.read_char();
                Err(LexerError::UnexpectedCharacter(c, self.position))
            }
        };
        Some(r)
    }
}

impl Lexer<'_> {
    /// Reads a quoted access token, whose opening quote has already been read. From
    /// SPECIFICATION.md:
    ///
    /// ```text
    /// access-token   =/ DQUOTE 1*(unicode-subset / escaped) DQUOTE
    /// unicode-subset = %x00-21 / %x23-5B / %x5D-7F / unicode-beyond-ascii ; unicode minus '"' and '\'
    /// escaped        = "\" DQUOTE / "\\"
    /// ```
    ///
    /// So every character other than `"` and `\`, control characters included, stands for itself.
    fn handle_quoted_access_token(&mut self) -> Result<Token, LexerError> {
        self.read_quoted_access_token().map(Token::AccessToken)
    }

    /// Reads the value of a quoted access token, whose opening quote has already been read.
    fn read_quoted_access_token(&mut self) -> Result<String, LexerError> {
        let start = self.position;
        let mut value = String::new();
        while let Some(c) = self.read_char() {
            match c {
                '\\' => match self.read_char() {
                    Some(escaped @ ('"' | '\\')) => value.push(escaped),
                    Some(other) => {
                        return Err(LexerError::UnexpectedCharacter(other, self.position))
                    }
                    None => break,
                },
                // A quoted access token must contain at least one character.
                '"' if value.is_empty() => {
                    return Err(LexerError::UnexpectedCharacter(c, self.position))
                }
                '"' => return Ok(value),
                _ => value.push(c),
            }
        }
        Err(LexerError::UnterminatedQuotedAccessToken(start))
    }

    fn handle_unquoted_access_token(&mut self, first_char: char) -> Result<Token, LexerError> {
        let mut value = String::new();
        value.push(first_char);
        while let Some(c) = self.peek_char() {
            if is_allowed_char_for_unquoted_access_token(*c) {
                let c = self.read_char().unwrap();
                value.push(c);
            } else {
                break;
            }
        }
        Ok(Token::AccessToken(value))
    }
}

/// Reads a comma-separated list of access tokens, such as `label1,"a,b",label2`.
///
/// An entry whose first character is `"` is a quoted access token, read as in an expression: it
/// is unquoted, `\"` and `\\` are its only escapes, and a comma inside the quotes does not end
/// it. The closing quote must be followed by a comma or by the end of the list.
///
/// Any other entry is taken as it is, up to the next comma. An empty entry, as in an empty list,
/// `a,` or `a,,b`, is not an access token and is skipped. A quoted entry must not be empty: `""`
/// is an error, as in an expression.
///
/// Positions in errors count the characters of the list, from 1.
pub(crate) fn parse_access_token_list(input: &str) -> Result<Vec<String>, LexerError> {
    let mut lexer = Lexer::new(input);
    let mut tokens = Vec::new();
    loop {
        if lexer.peek_char() == Some(&'"') {
            lexer.read_char();
            tokens.push(lexer.read_quoted_access_token()?);
            match lexer.read_char() {
                Some(',') => continue,
                Some(c) => return Err(LexerError::UnexpectedCharacter(c, lexer.position)),
                None => return Ok(tokens),
            }
        }
        let mut token = String::new();
        let at_end = loop {
            match lexer.read_char() {
                Some(',') => break false,
                Some(c) => token.push(c),
                None => break true,
            }
        };
        if !token.is_empty() {
            tokens.push(token);
        }
        if at_end {
            return Ok(tokens);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lexer_valid() {
        let input = "label1&\"label 🕺\"|(\"hello \\\\ \\\"world\"|label4|(label5&label6)))";
        let lexer = Lexer::new(input);
        let tokens: Vec<Result<Token, LexerError>> = lexer.collect();
        assert_eq!(
            tokens,
            vec![
                Ok(Token::AccessToken("label1".to_string())),
                Ok(Token::And),
                Ok(Token::AccessToken("label 🕺".to_string())),
                Ok(Token::Or),
                Ok(Token::OpenParen),
                Ok(Token::AccessToken("hello \\ \"world".to_string())),
                Ok(Token::Or),
                Ok(Token::AccessToken("label4".to_string())),
                Ok(Token::Or),
                Ok(Token::OpenParen),
                Ok(Token::AccessToken("label5".to_string())),
                Ok(Token::And),
                Ok(Token::AccessToken("label6".to_string())),
                Ok(Token::CloseParen),
                Ok(Token::CloseParen),
                Ok(Token::CloseParen),
            ]
        );
    }

    #[test]
    fn test_lexer_valid2() {
        let input = "\"abc!12\"&\"abc\\\\xyz\"&GHI";

        let lexer = Lexer::new(input);
        let tokens: Vec<Result<Token, LexerError>> = lexer.collect();

        assert_eq!(
            tokens,
            vec![
                Ok(Token::AccessToken("abc!12".to_string())),
                Ok(Token::And),
                Ok(Token::AccessToken("abc\\xyz".to_string())),
                Ok(Token::And),
                Ok(Token::AccessToken("GHI".to_string())),
            ]
        );
    }

    #[test]
    fn test_lexer_invalid() {
        let input = "label1 & [";
        let lexer = Lexer::new(input);
        let tokens: Vec<Result<Token, LexerError>> = lexer.collect();
        assert_eq!(
            tokens,
            vec![
                Ok(Token::AccessToken("label1".to_string())),
                Err(LexerError::UnexpectedCharacter(' ', 7)),
                Ok(Token::And),
                Err(LexerError::UnexpectedCharacter(' ', 9)),
                Err(LexerError::UnexpectedCharacter('[', 10)),
            ]
        );
    }

    #[test]
    fn test_lexer_unicode_quoted_token() {
        let input = "\"标签A\"";
        let lexer = Lexer::new(input);
        let tokens: Vec<_> = lexer.collect();
        assert_eq!(tokens, vec![Ok(Token::AccessToken("标签A".to_string()))]);
    }

    #[test]
    fn test_lexer_unquoted_token_with_dash_and_colon() {
        let input = "abc-def:ghi";
        let lexer = Lexer::new(input);
        let tokens: Vec<_> = lexer.collect();
        assert_eq!(
            tokens,
            vec![Ok(Token::AccessToken("abc-def:ghi".to_string()))]
        );
    }

    #[test]
    fn test_lexer_quoted_token_with_control_characters() {
        let tokens: Vec<_> = Lexer::new("\"a\tb\n\r\0\u{7f}c\"").collect();
        assert_eq!(
            tokens,
            vec![Ok(Token::AccessToken("a\tb\n\r\0\u{7f}c".to_string()))]
        );
    }

    #[test]
    fn test_lexer_control_characters_outside_quotes() {
        let tokens: Vec<_> = Lexer::new("a\tb").collect();
        assert_eq!(
            tokens,
            vec![
                Ok(Token::AccessToken("a".to_string())),
                Err(LexerError::UnexpectedCharacter('\t', 2)),
                Ok(Token::AccessToken("b".to_string())),
            ]
        );
    }

    #[test]
    fn test_lexer_quoted_token_with_escape() {
        let input = "\"abc\\\"def\"";
        let lexer = Lexer::new(input);
        let tokens: Vec<_> = lexer.collect();
        assert_eq!(tokens, vec![Ok(Token::AccessToken("abc\"def".to_string()))]);
    }

    #[test]
    fn test_lexer_invalid_escape_in_quoted_token() {
        let input = "\"abc\\qdef\"";
        let mut lexer = Lexer::new(input);
        assert_eq!(
            lexer.next(),
            Some(Err(LexerError::UnexpectedCharacter('q', 6)))
        );
    }

    #[test]
    fn test_lexer_empty_quoted_token() {
        let tokens: Vec<_> = Lexer::new("\"\"").collect();
        assert_eq!(tokens, vec![Err(LexerError::UnexpectedCharacter('"', 2))]);
    }

    #[test]
    fn test_lexer_unterminated_quoted_token() {
        for input in ["\"", "\"abc", "\"abc\\"] {
            let tokens: Vec<_> = Lexer::new(input).collect();
            assert_eq!(
                tokens,
                vec![Err(LexerError::UnterminatedQuotedAccessToken(1))],
                "{}",
                input
            );
        }
    }

    #[test]
    fn test_parse_access_token_list() {
        let cases: &[(&str, &[&str])] = &[
            ("", &[]),
            (",,", &[]),
            ("a", &["a"]),
            ("a,b", &["a", "b"]),
            ("a,,b,", &["a", "b"]),
            (" a , b ", &[" a ", " b "]),
            ("label 🕺", &["label 🕺"]),
            (r#""a,b""#, &["a,b"]),
            (r#"x,"a,b",y"#, &["x", "a,b", "y"]),
            (r#""a,b","c""#, &["a,b", "c"]),
            (r#""a,b","#, &["a,b"]),
            (r#""a\"b","c\\d""#, &[r#"a"b"#, r"c\d"]),
            (r#""a b""#, &["a b"]),
            (r#"a"b,c""#, &[r#"a"b"#, r#"c""#]),
            (r#" "a,b""#, &[r#" "a"#, r#"b""#]),
            ("\"a\tb\"", &["a\tb"]),
        ];
        for (input, expected) in cases {
            assert_eq!(
                parse_access_token_list(input),
                Ok(expected.iter().map(|t| t.to_string()).collect()),
                "{input}"
            );
        }
    }

    #[test]
    fn test_parse_access_token_list_invalid() {
        let cases = [
            (r#"""#, LexerError::UnterminatedQuotedAccessToken(1)),
            (r#""a,b"#, LexerError::UnterminatedQuotedAccessToken(1)),
            (r#"a,"b\"#, LexerError::UnterminatedQuotedAccessToken(3)),
            (r#""a"b"#, LexerError::UnexpectedCharacter('b', 4)),
            (r#""a""b""#, LexerError::UnexpectedCharacter('"', 4)),
            (r#""""#, LexerError::UnexpectedCharacter('"', 2)),
            (r#""a\qb""#, LexerError::UnexpectedCharacter('q', 4)),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_access_token_list(input), Err(expected), "{input}");
        }
    }

    #[test]
    fn test_lexer_empty_string() {
        let input = "";
        let lexer = Lexer::new(input);
        let tokens: Vec<_> = lexer.collect();
        assert!(tokens.is_empty());
    }
}
