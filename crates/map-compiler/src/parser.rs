use std::collections::BTreeMap;
use std::fmt;

/// Error returned while lexing or parsing a Quake / TrenchBroom `.map` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl ParseError {
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "map parse error at line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Texture alignment payload from either Standard Quake or Valve 220 brush faces.
#[derive(Clone, Debug, PartialEq)]
pub enum TextureMapping {
    Standard {
        offset_x: f64,
        offset_y: f64,
        rotation: f64,
        scale_x: f64,
        scale_y: f64,
    },
    Valve220 {
        u_axis: [f64; 3],
        u_offset: f64,
        v_axis: [f64; 3],
        v_offset: f64,
        rotation: f64,
        scale_x: f64,
        scale_y: f64,
    },
}

/// Single half-space face of a convex brush defined by 3 points in Quake CW outward winding.
#[derive(Clone, Debug, PartialEq)]
pub struct MapFace {
    pub points: [[f64; 3]; 3],
    pub texture: String,
    pub mapping: TextureMapping,
    pub q3_content_flags: Option<u32>,
    pub q3_surface_flags: Option<u32>,
    pub q3_value: Option<i32>,
}

/// A single convex solid brush inside an entity.
#[derive(Clone, Debug, PartialEq)]
pub struct MapBrush {
    pub faces: Vec<MapFace>,
}

/// A `.map` entity block (`worldspawn`, `info_player_start`, `func_detail`, etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct MapEntity {
    pub properties: BTreeMap<String, String>,
    pub brushes: Vec<MapBrush>,
}

impl MapEntity {
    pub fn classname(&self) -> Option<&str> {
        self.properties.get("classname").map(String::as_str)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.properties.get(key).map(String::as_str)
    }
}

/// Parsed TrenchBroom / Quake `.map` document.
#[derive(Clone, Debug, PartialEq)]
pub struct MapDocument {
    pub entities: Vec<MapEntity>,
}

#[derive(Clone, Debug, PartialEq)]
enum TokenKind {
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Quoted(String),
    Atom(String),
    Newline,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    line: usize,
}

fn tokenize(input: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;

    while i < len {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' => {
                i += 1;
            }
            b'\n' => {
                tokens.push(Token {
                    kind: TokenKind::Newline,
                    line,
                });
                line += 1;
                i += 1;
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                tokens.push(Token {
                    kind: TokenKind::LBrace,
                    line,
                });
                i += 1;
            }
            b'}' => {
                tokens.push(Token {
                    kind: TokenKind::RBrace,
                    line,
                });
                i += 1;
            }
            b'(' => {
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    line,
                });
                i += 1;
            }
            b')' => {
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    line,
                });
                i += 1;
            }
            b'[' => {
                tokens.push(Token {
                    kind: TokenKind::LBracket,
                    line,
                });
                i += 1;
            }
            b']' => {
                tokens.push(Token {
                    kind: TokenKind::RBracket,
                    line,
                });
                i += 1;
            }
            b'"' => {
                let start_line = line;
                i += 1;
                let mut val = String::new();
                let mut closed = false;
                while i < len {
                    let ch = bytes[i];
                    if ch == b'\\' && i + 1 < len {
                        let next = bytes[i + 1];
                        match next {
                            b'"' => val.push('"'),
                            b'\\' => val.push('\\'),
                            b'n' => val.push('\n'),
                            b't' => val.push('\t'),
                            other => {
                                val.push('\\');
                                val.push(other as char);
                            }
                        }
                        i += 2;
                        continue;
                    }
                    if ch == b'"' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    if ch == b'\n' {
                        line += 1;
                    }
                    let s = &input[i..];
                    let Some(c) = s.chars().next() else {
                        break;
                    };
                    val.push(c);
                    i += c.len_utf8();
                }
                if !closed {
                    return Err(ParseError::new(start_line, "unterminated quoted string"));
                }
                tokens.push(Token {
                    kind: TokenKind::Quoted(val),
                    line: start_line,
                });
            }
            _ => {
                let start = i;
                while i < len {
                    let c = bytes[i];
                    if matches!(
                        c,
                        b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'(' | b')' | b'[' | b']' | b'"'
                    ) {
                        break;
                    }
                    if c == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                        break;
                    }
                    i += 1;
                }
                let atom = input[start..i].to_string();
                tokens.push(Token {
                    kind: TokenKind::Atom(atom),
                    line,
                });
            }
        }
    }

    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek_kind(), Some(TokenKind::Newline)) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_kind(&self) -> Option<&TokenKind> {
        self.peek().map(|t| &t.kind)
    }

    fn current_line(&self) -> usize {
        self.peek()
            .map(|t| t.line)
            .or_else(|| self.tokens.last().map(|t| t.line))
            .unwrap_or(1)
    }

    fn next_token(&mut self) -> Option<Token> {
        if self.pos < self.tokens.len() {
            let tok = self.tokens[self.pos].clone();
            self.pos += 1;
            Some(tok)
        } else {
            None
        }
    }

    fn expect_kind(&mut self, expected: &TokenKind, label: &str) -> Result<usize, ParseError> {
        match self.next_token() {
            Some(tok) if &tok.kind == expected => Ok(tok.line),
            Some(tok) => Err(ParseError::new(
                tok.line,
                format!("expected {label}, found {:?}", tok.kind),
            )),
            None => Err(ParseError::new(
                self.current_line(),
                format!("unexpected EOF while expecting {label}"),
            )),
        }
    }

    fn parse_f64(&mut self, label: &str) -> Result<f64, ParseError> {
        match self.next_token() {
            Some(Token {
                kind: TokenKind::Atom(s),
                line,
            }) => s.parse::<f64>().map_err(|_| {
                ParseError::new(line, format!("expected numeric {label}, got '{s}'"))
            }),
            Some(tok) => Err(ParseError::new(
                tok.line,
                format!("expected numeric {label}, got {:?}", tok.kind),
            )),
            None => Err(ParseError::new(
                self.current_line(),
                format!("unexpected EOF while expecting numeric {label}"),
            )),
        }
    }

    fn parse_point(&mut self) -> Result<[f64; 3], ParseError> {
        self.expect_kind(&TokenKind::LParen, "'('")?;
        let x = self.parse_f64("x coordinate")?;
        let y = self.parse_f64("y coordinate")?;
        let z = self.parse_f64("z coordinate")?;
        self.expect_kind(&TokenKind::RParen, "')'")?;
        Ok([x, y, z])
    }

    fn parse_valve_axis(&mut self) -> Result<([f64; 3], f64), ParseError> {
        self.expect_kind(&TokenKind::LBracket, "'['")?;
        let x = self.parse_f64("axis x")?;
        let y = self.parse_f64("axis y")?;
        let z = self.parse_f64("axis z")?;
        let offset = self.parse_f64("axis offset")?;
        self.expect_kind(&TokenKind::RBracket, "']'")?;
        Ok(([x, y, z], offset))
    }

    fn parse_optional_q3_tail(&mut self) -> Result<(Option<u32>, Option<u32>, Option<i32>), ParseError> {
        let mut extras = Vec::new();
        while let Some(Token {
            kind: TokenKind::Atom(_),
            ..
        }) = self.peek()
        {
            if let Some(Token {
                kind: TokenKind::Atom(s),
                line,
            }) = self.next_token()
            {
                let v = s.parse::<i64>().map_err(|_| {
                    ParseError::new(line, format!("invalid Q3 surface flag integer '{s}'"))
                })?;
                extras.push(v);
            }
        }
        let content_flags = extras.first().map(|&v| v as u32);
        let surface_flags = extras.get(1).map(|&v| v as u32);
        let value = extras.get(2).map(|&v| v as i32);
        Ok((content_flags, surface_flags, value))
    }

    fn parse_face(&mut self) -> Result<MapFace, ParseError> {
        let p0 = self.parse_point()?;
        let p1 = self.parse_point()?;
        let p2 = self.parse_point()?;

        let texture = match self.next_token() {
            Some(Token {
                kind: TokenKind::Atom(s) | TokenKind::Quoted(s),
                ..
            }) => s,
            Some(tok) => {
                return Err(ParseError::new(
                    tok.line,
                    format!("expected texture name, found {:?}", tok.kind),
                ));
            }
            None => {
                return Err(ParseError::new(
                    self.current_line(),
                    "unexpected EOF while expecting texture name",
                ));
            }
        };

        let mapping = if matches!(self.peek_kind(), Some(TokenKind::LBracket)) {
            // Valve 220 format: [ ux uy uz uoff ] [ vx vy vz voff ] rot sx sy
            let (u_axis, u_offset) = self.parse_valve_axis()?;
            let (v_axis, v_offset) = self.parse_valve_axis()?;
            let rotation = self.parse_f64("texture rotation")?;
            let scale_x = self.parse_f64("texture scale_x")?;
            let scale_y = self.parse_f64("texture scale_y")?;
            TextureMapping::Valve220 {
                u_axis,
                u_offset,
                v_axis,
                v_offset,
                rotation,
                scale_x,
                scale_y,
            }
        } else {
            // Standard Quake format: x_off y_off rot sx sy
            let offset_x = self.parse_f64("texture offset_x")?;
            let offset_y = self.parse_f64("texture offset_y")?;
            let rotation = self.parse_f64("texture rotation")?;
            let scale_x = self.parse_f64("texture scale_x")?;
            let scale_y = self.parse_f64("texture scale_y")?;
            TextureMapping::Standard {
                offset_x,
                offset_y,
                rotation,
                scale_x,
                scale_y,
            }
        };

        let (q3_content_flags, q3_surface_flags, q3_value) = self.parse_optional_q3_tail()?;

        Ok(MapFace {
            points: [p0, p1, p2],
            texture,
            mapping,
            q3_content_flags,
            q3_surface_flags,
            q3_value,
        })
    }

    fn skip_braced_block(&mut self) -> Result<(), ParseError> {
        self.expect_kind(&TokenKind::LBrace, "'{'")?;
        let mut depth = 1usize;
        while depth > 0 {
            match self.next_token() {
                Some(Token {
                    kind: TokenKind::LBrace,
                    ..
                }) => depth += 1,
                Some(Token {
                    kind: TokenKind::RBrace,
                    ..
                }) => depth -= 1,
                Some(_) => {}
                None => {
                    return Err(ParseError::new(
                        self.current_line(),
                        "unterminated nested block inside brush",
                    ));
                }
            }
        }
        Ok(())
    }

    fn parse_brush(&mut self) -> Result<Option<MapBrush>, ParseError> {
        self.expect_kind(&TokenKind::LBrace, "'{' to start brush")?;
        self.skip_newlines();

        // Gracefully skip Quake 3 bezier patches (`patchDef2` / `patchDef3`) if encountered.
        if let Some(Token {
            kind: TokenKind::Atom(word),
            ..
        }) = self.peek()
        {
            if word.eq_ignore_ascii_case("patchDef2") || word.eq_ignore_ascii_case("patchDef3") {
                self.next_token();
                self.skip_newlines();
                self.skip_braced_block()?;
                self.skip_newlines();
                self.expect_kind(&TokenKind::RBrace, "'}' to end patch brush")?;
                return Ok(None);
            }
        }

        let mut faces = Vec::new();
        loop {
            self.skip_newlines();
            match self.peek_kind() {
                Some(TokenKind::RBrace) => {
                    self.next_token();
                    break;
                }
                Some(TokenKind::LParen) => {
                    faces.push(self.parse_face()?);
                }
                Some(other) => {
                    let line = self.current_line();
                    return Err(ParseError::new(
                        line,
                        format!("unexpected token {other:?} inside brush block"),
                    ));
                }
                None => {
                    return Err(ParseError::new(
                        self.current_line(),
                        "unexpected EOF inside brush block",
                    ));
                }
            }
        }

        Ok(Some(MapBrush { faces }))
    }

    fn parse_entity(&mut self) -> Result<MapEntity, ParseError> {
        self.expect_kind(&TokenKind::LBrace, "'{' to start entity")?;
        let mut properties = BTreeMap::new();
        let mut brushes = Vec::new();

        loop {
            self.skip_newlines();
            match self.peek_kind() {
                Some(TokenKind::RBrace) => {
                    self.next_token();
                    break;
                }
                Some(TokenKind::Quoted(_)) => {
                    let key = match self.next_token() {
                        Some(Token {
                            kind: TokenKind::Quoted(k),
                            ..
                        }) => k,
                        _ => unreachable!(),
                    };
                    let value = match self.next_token() {
                        Some(Token {
                            kind: TokenKind::Quoted(v),
                            ..
                        }) => v,
                        Some(tok) => {
                            return Err(ParseError::new(
                                tok.line,
                                format!("expected quoted entity value for '{key}', found {:?}", tok.kind),
                            ));
                        }
                        None => {
                            return Err(ParseError::new(
                                self.current_line(),
                                format!("unexpected EOF after entity key '{key}'"),
                            ));
                        }
                    };
                    properties.insert(key, value);
                }
                Some(TokenKind::LBrace) => {
                    if let Some(brush) = self.parse_brush()? {
                        brushes.push(brush);
                    }
                }
                Some(other) => {
                    let line = self.current_line();
                    return Err(ParseError::new(
                        line,
                        format!("unexpected token {other:?} inside entity block"),
                    ));
                }
                None => {
                    return Err(ParseError::new(
                        self.current_line(),
                        "unexpected EOF inside entity block",
                    ));
                }
            }
        }

        Ok(MapEntity {
            properties,
            brushes,
        })
    }

    fn parse_document(&mut self) -> Result<MapDocument, ParseError> {
        let mut entities = Vec::new();
        loop {
            self.skip_newlines();
            match self.peek_kind() {
                None => break,
                Some(TokenKind::LBrace) => entities.push(self.parse_entity()?),
                Some(other) => {
                    let line = self.current_line();
                    return Err(ParseError::new(
                        line,
                        format!("expected '{{' to start entity, found {other:?}"),
                    ));
                }
            }
        }
        Ok(MapDocument { entities })
    }
}

/// Parses a Quake / TrenchBroom (Standard or Valve 220) `.map` source string.
pub fn parse_map(input: &str) -> Result<MapDocument, ParseError> {
    let tokens = tokenize(input)?;
    let mut parser = Parser::new(tokens);
    parser.parse_document()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_quake_and_valve220_brushes() {
        let sample = r#"
// Game: Quake 3 / Urban Terror
// Format: Valve
{
    "classname" "worldspawn"
    "message" "sample_arena"
    // Standard Quake brush
    {
        ( 0 64 64 ) ( 64 64 64 ) ( 64 0 64 ) concrete_floor 0 0 0 1 1
        ( 0 0 0 ) ( 64 0 0 ) ( 64 64 0 ) concrete_floor 0 0 0 1 1 0 0 0
    }
    // Valve 220 brush
    {
        ( 0 64 64 ) ( 64 64 64 ) ( 64 0 64 ) walljump_steel [ 1 0 0 0 ] [ 0 -1 0 0 ] 0 1 1
    }
}
{
    "classname" "info_player_start"
    "origin" "32 32 96"
    "angle" "90"
}
"#;

        let doc = parse_map(sample).expect("sample .map should parse cleanly");
        assert_eq!(doc.entities.len(), 2);
        assert_eq!(doc.entities[0].classname(), Some("worldspawn"));
        assert_eq!(doc.entities[0].get("message"), Some("sample_arena"));
        assert_eq!(doc.entities[0].brushes.len(), 2);
        assert!(matches!(
            doc.entities[0].brushes[0].faces[0].mapping,
            TextureMapping::Standard { .. }
        ));
        assert!(matches!(
            doc.entities[0].brushes[1].faces[0].mapping,
            TextureMapping::Valve220 { .. }
        ));
        assert_eq!(doc.entities[1].classname(), Some("info_player_start"));
        assert_eq!(doc.entities[1].get("origin"), Some("32 32 96"));
    }
}
