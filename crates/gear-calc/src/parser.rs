// Copyright (c) 2026 GearOffice Contributors (2Gear).
// Internal independent crate — license to be finalized by the project owner.
//! Recursive-Descent Excel Formula Parser with exact ECMA-376 operator precedence.

use crate::ast::{BinaryOp, Expr, RangeRef, UnaryOp, parse_cell_ref, parse_col_only};
use crate::error::CalcError;
use crate::lexer::{Token, tokenize};

const MAX_EXCEL_ROW_0: u32 = 1_048_575;
const MAX_EXCEL_COL_0: u32 = 16_383;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn next(&mut self) -> Token {
        if self.pos < self.tokens.len() {
            let t = self.tokens[self.pos].clone();
            self.pos += 1;
            t
        } else {
            Token::Eof
        }
    }

    fn parse_comparison(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.parse_concat()?;
        loop {
            let op = match self.peek() {
                Token::Eq => BinaryOp::Eq,
                Token::Ne => BinaryOp::Ne,
                Token::Lt => BinaryOp::Lt,
                Token::Le => BinaryOp::Le,
                Token::Gt => BinaryOp::Gt,
                Token::Ge => BinaryOp::Ge,
                _ => break,
            };
            self.next();
            let rhs = self.parse_concat()?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_concat(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.parse_add_sub()?;
        while matches!(self.peek(), Token::Amp) {
            self.next();
            let rhs = self.parse_add_sub()?;
            lhs = Expr::Binary {
                op: BinaryOp::Concat,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add_sub(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.parse_mul_div()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.next();
            let rhs = self.parse_mul_div()?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.parse_power()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                _ => break,
            };
            self.next();
            let rhs = self.parse_power()?;
            lhs = Expr::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<Expr, CalcError> {
        let mut lhs = self.parse_percent()?;
        while matches!(self.peek(), Token::Caret) {
            self.next();
            let rhs = self.parse_percent()?;
            lhs = Expr::Binary {
                op: BinaryOp::Pow,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_percent(&mut self) -> Result<Expr, CalcError> {
        let mut expr = self.parse_unary()?;
        while matches!(self.peek(), Token::Percent) {
            self.next();
            expr = Expr::Unary {
                op: UnaryOp::Percent,
                expr: Box::new(expr),
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, CalcError> {
        match self.peek() {
            Token::Plus => {
                self.next();
                let inner = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Plus,
                    expr: Box::new(inner),
                })
            }
            Token::Minus => {
                self.next();
                let inner = self.parse_unary()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Minus,
                    expr: Box::new(inner),
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, CalcError> {
        match self.next() {
            Token::Number(n) => Ok(Expr::Number(n)),
            Token::String(s) => Ok(Expr::String(s)),
            Token::Boolean(b) => Ok(Expr::Boolean(b)),
            Token::Error(e) => Ok(Expr::Error(e)),
            Token::LParen => {
                let inner = self.parse_comparison()?;
                if !matches!(self.next(), Token::RParen) {
                    return Err(CalcError::Value);
                }
                Ok(inner)
            }
            Token::SheetPrefix(sheet) => self.parse_ref_after_sheet(Some(sheet)),
            Token::Ident(name) => {
                // Function call
                if matches!(self.peek(), Token::LParen) {
                    self.next(); // consume '('
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Token::RParen) {
                        loop {
                            if matches!(self.peek(), Token::Comma | Token::RParen) {
                                // Omitted optional argument -> Blank
                                args.push(Expr::String(String::new()));
                            } else {
                                args.push(self.parse_comparison()?);
                            }
                            if matches!(self.peek(), Token::Comma) {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if !matches!(self.next(), Token::RParen) {
                        return Err(CalcError::Value);
                    }
                    let canonical = name
                        .strip_prefix("_xlfn.")
                        .or_else(|| name.strip_prefix("_xlws."))
                        .unwrap_or(&name)
                        .to_ascii_uppercase();
                    return Ok(Expr::Call {
                        name: canonical,
                        args,
                    });
                }
                self.finish_ident_ref(None, &name)
            }
            _ => Err(CalcError::Value),
        }
    }

    fn parse_ref_after_sheet(&mut self, sheet: Option<String>) -> Result<Expr, CalcError> {
        match self.next() {
            Token::Ident(tok) => self.finish_ident_ref(sheet, &tok),
            Token::Number(n) if matches!(self.peek(), Token::Colon) => {
                self.next(); // ':'
                let Token::Number(n2) = self.next() else {
                    return Err(CalcError::Ref);
                };
                let r0 = (n as u32).saturating_sub(1);
                let r1 = (n2 as u32).saturating_sub(1);
                Ok(Expr::Range(RangeRef {
                    sheet,
                    r0: r0.min(r1),
                    c0: 0,
                    r1: r0.max(r1),
                    c1: MAX_EXCEL_COL_0,
                }))
            }
            _ => Err(CalcError::Ref),
        }
    }

    fn finish_ident_ref(&mut self, sheet: Option<String>, tok: &str) -> Result<Expr, CalcError> {
        // Whole-column range `A:A` or `$A:$C`
        if matches!(self.peek(), Token::Colon) {
            if let Some(c0) = parse_col_only(tok) {
                self.next(); // ':'
                let Token::Ident(tok2) = self.next() else {
                    return Err(CalcError::Ref);
                };
                let c1 = parse_col_only(&tok2).ok_or(CalcError::Ref)?;
                return Ok(Expr::Range(RangeRef {
                    sheet,
                    r0: 0,
                    c0: c0.min(c1),
                    r1: MAX_EXCEL_ROW_0,
                    c1: c0.max(c1),
                }));
            }
        }

        let cell1 = parse_cell_ref(tok, sheet.clone()).ok_or(CalcError::Name)?;
        if matches!(self.peek(), Token::Colon) {
            self.next(); // ':'
            let Token::Ident(tok2) = self.next() else {
                return Err(CalcError::Ref);
            };
            let cell2 = parse_cell_ref(&tok2, sheet.clone()).ok_or(CalcError::Ref)?;
            Ok(Expr::Range(RangeRef {
                sheet,
                r0: cell1.row.min(cell2.row),
                c0: cell1.col.min(cell2.col),
                r1: cell1.row.max(cell2.row),
                c1: cell1.col.max(cell2.col),
            }))
        } else {
            Ok(Expr::Cell(cell1))
        }
    }
}

pub fn parse_formula(formula: &str) -> Result<Expr, CalcError> {
    let tokens = tokenize(formula)?;
    let mut parser = Parser::new(tokens);
    let expr = parser.parse_comparison()?;
    if !matches!(parser.peek(), Token::Eof) {
        return Err(CalcError::Value);
    }
    Ok(expr)
}
