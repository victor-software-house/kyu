//! Lowers scalar, bound, and call expressions for `kyu-pure`.

use kyu_ir::{
    BoundEdge, Literal, RawAttribute, Scalar, SchemaId, Shape, StringRules, StructOpenness,
};
use rscue_core::Span;
use rscue_parser::{BinaryOp, Expr, ExprId, PostfixOp, UnaryOp};

use super::{CollapseMode, LoweredExpr, PureLowerer, StructDefault};
use crate::{
    PureExtractError,
    literal::{Sign, parse_signed_int, parse_unsigned_int, predeclared_scalar},
    unify::{BoundSide, float_bound_shape, int_bound_shape},
};

impl PureLowerer<'_> {
    pub(super) fn lower_expr(
        &mut self,
        path_id: &SchemaId,
        expr_id: ExprId,
        struct_default: StructDefault,
        collapse_mode: CollapseMode,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        self.check_deadline()?;
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "remaining AST variants are handled by reject_unsupported_expr"
        )]
        match self.arena.expr(expr_id) {
            Expr::Ident(ident) => self.lower_ident(self.arena.str(ident.name), ident.span),
            Expr::Null(_) => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Null,
            })),
            Expr::Bool { value, span: _ } => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Bool { flag: *value },
            })),
            Expr::Int(lit) => self.lower_int_lit(self.arena.str(lit.raw), Sign::Positive, lit.span),
            Expr::Float(lit) => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Float {
                    decimal: self.arena.str(lit.raw).replace('_', ""),
                },
            })),
            Expr::String(lit) => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::String {
                    text: self.arena.str(lit.value).to_owned(),
                },
            })),
            Expr::Bytes(lit) => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Bytes {
                    bytes: self.arena.bytes(lit.value).to_vec(),
                },
            })),
            Expr::Paren { inner, span: _ } => {
                self.lower_expr(path_id, *inner, struct_default, collapse_mode, extra_attrs)
            }
            Expr::Struct(st) => self.lower_struct(path_id, st, struct_default, extra_attrs),
            Expr::List(list) => self.lower_list(path_id, list, struct_default),
            Expr::Unary {
                op,
                expr,
                op_span: _,
                span,
            } => self.lower_unary(
                path_id,
                *op,
                *expr,
                *span,
                struct_default,
                collapse_mode,
                extra_attrs,
            ),
            Expr::Binary {
                op: BinaryOp::And,
                lhs,
                rhs,
                op_span: _,
                span,
            } => self.lower_conjunction(
                path_id,
                *lhs,
                *rhs,
                *span,
                struct_default,
                collapse_mode,
                extra_attrs,
            ),
            Expr::Binary {
                op: BinaryOp::Or,
                lhs,
                rhs,
                op_span: _,
                span,
            } => self.lower_disjunction(path_id, *lhs, *rhs, *span, struct_default, collapse_mode),
            Expr::Postfix {
                op: PostfixOp::Ellipsis,
                expr,
                op_span: _,
                span,
            } => self.lower_postfix_ellipsis(path_id, *expr, *span, collapse_mode, extra_attrs),
            Expr::Call {
                func,
                args,
                ellipsis: _,
                span,
            } => self.lower_call(
                path_id,
                *func,
                self.arena.expr_list(*args),
                *span,
                struct_default,
                collapse_mode,
                extra_attrs,
            ),
            other => self.reject_unsupported_expr(other),
        }
    }

    fn lower_postfix_ellipsis(
        &mut self,
        path_id: &SchemaId,
        expr: ExprId,
        span: Span,
        collapse_mode: CollapseMode,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        let mut inner = self.lower_expr(
            path_id,
            expr,
            StructDefault::Open,
            collapse_mode,
            extra_attrs,
        )?;
        if let Shape::Struct(ref mut st) = inner.shape {
            st.openness = StructOpenness::Open;
            Ok(inner)
        } else {
            Err(self.dynamic(span, "postfix `...` on a non-struct operand"))
        }
    }

    fn reject_unsupported_expr(&self, expr: &Expr) -> Result<LoweredExpr, PureExtractError> {
        let (span, detail) = match expr {
            Expr::Comprehension(comp) => (comp.span, "comprehension expression"),
            Expr::Interpolation(interp) => (interp.span, "string interpolation"),
            Expr::Selector {
                base: _,
                sel: _,
                span,
            } => (*span, "selector reference"),
            Expr::Index {
                base: _,
                index: _,
                span,
            } => (*span, "index expression"),
            Expr::Slice {
                base: _,
                low: _,
                high: _,
                span,
            } => (*span, "slice expression"),
            Expr::Binary {
                op: _,
                lhs: _,
                rhs: _,
                op_span: _,
                span,
            } => (*span, "binary operator expression"),
            Expr::Postfix {
                op: _,
                expr: _,
                op_span: _,
                span,
            } => (*span, "postfix optional reference"),
            Expr::Alias {
                name: _,
                value: _,
                eq_span: _,
                span,
            } => (*span, "value alias"),
            Expr::Bottom(span) => (*span, "bottom literal `_|_`"),
            Expr::Bad(span) => {
                return Err(PureExtractError::Parse {
                    file: self.file_name.to_owned(),
                    message: String::from("invalid expression"),
                    span: Some(self.lines.source_span(*span)),
                });
            }
            Expr::Ident(_)
            | Expr::Null(_)
            | Expr::Bool { value: _, span: _ }
            | Expr::Int(_)
            | Expr::Float(_)
            | Expr::String(_)
            | Expr::Bytes(_)
            | Expr::Paren { inner: _, span: _ }
            | Expr::Struct(_)
            | Expr::List(_)
            | Expr::Unary {
                op: _,
                expr: _,
                op_span: _,
                span: _,
            }
            | Expr::Call {
                func: _,
                args: _,
                ellipsis: _,
                span: _,
            } => return Err(self.dynamic(Span::dummy(), "unsupported expression")),
        };
        Err(self.dynamic(span, detail))
    }

    fn lower_ident(&self, name: &str, span: Span) -> Result<LoweredExpr, PureExtractError> {
        match name {
            "_" => Ok(LoweredExpr::plain(Shape::Any)),
            other => predeclared_scalar(other)
                .map(|(scalar, numeric_bounds)| {
                    LoweredExpr::plain(Shape::Primitive {
                        scalar,
                        numeric_bounds,
                        string_rules: None,
                    })
                })
                .or_else(|| {
                    self.top_defs.contains_key(other).then(|| {
                        LoweredExpr::plain(Shape::Ref {
                            target: self.qualify_id(other),
                        })
                    })
                })
                .ok_or_else(|| self.dynamic(span, format!("unresolved reference `{other}`"))),
        }
    }

    fn lower_int_lit(
        &self,
        raw: &str,
        sign: Sign,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        if matches!(sign, Sign::Positive)
            && let Some(val) = parse_unsigned_int(raw)
            && val > i128::MAX.unsigned_abs()
        {
            return Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Uint { number: val },
            }));
        }
        let number = parse_signed_int(raw, sign)
            .ok_or_else(|| self.dynamic(span, format!("unsupported integer literal `{raw}`")))?;
        Ok(LoweredExpr::plain(Shape::Literal {
            literal: Literal::Int { number },
        }))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors unary AST fields plus lowering mode context"
    )]
    fn lower_unary(
        &mut self,
        path_id: &SchemaId,
        op: UnaryOp,
        inner_id: ExprId,
        span: Span,
        struct_default: StructDefault,
        collapse_mode: CollapseMode,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        match op {
            UnaryOp::Plus => self.lower_expr(
                path_id,
                inner_id,
                struct_default,
                collapse_mode,
                extra_attrs,
            ),
            UnaryOp::Neg => self.lower_neg_unary(inner_id, span),
            UnaryOp::Default => {
                let mut lowered = self.lower_expr(
                    path_id,
                    inner_id,
                    struct_default,
                    collapse_mode,
                    extra_attrs,
                )?;
                if let Shape::Literal { ref literal } = lowered.shape {
                    lowered.default_literal = Some(literal.clone());
                }
                Ok(lowered)
            }
            UnaryOp::Lt | UnaryOp::Le | UnaryOp::Gt | UnaryOp::Ge => {
                self.lower_bound_unary(op, inner_id, span)
            }
            UnaryOp::Ne => self.lower_not_equal_unary(inner_id, span),
            UnaryOp::Match | UnaryOp::NotMatch => self.lower_regex_unary(op, inner_id, span),
            UnaryOp::Not => Err(self.dynamic(span, "boolean negation constraint")),
        }
    }

    fn lower_neg_unary(
        &self,
        inner_id: ExprId,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only numeric literals are valid operands for pure unary negation"
        )]
        match self.arena.expr(inner_id) {
            Expr::Int(lit) => self.lower_int_lit(self.arena.str(lit.raw), Sign::Negative, span),
            Expr::Float(lit) => Ok(LoweredExpr::plain(Shape::Literal {
                literal: Literal::Float {
                    decimal: format!("-{}", self.arena.str(lit.raw).replace('_', "")),
                },
            })),
            _ => Err(self.dynamic(span, "non-literal negation")),
        }
    }

    fn lower_not_equal_unary(
        &self,
        inner_id: ExprId,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        if let Expr::String(lit) = self.arena.expr(inner_id)
            && self.arena.str(lit.value).is_empty()
        {
            Ok(LoweredExpr::plain(Shape::Primitive {
                scalar: Scalar::String,
                numeric_bounds: None,
                string_rules: Some(StringRules {
                    min_chars: None,
                    max_chars: None,
                    non_empty: true,
                    patterns: Vec::new(),
                    negated_patterns: Vec::new(),
                }),
            }))
        } else {
            Err(self.dynamic(span, "general `!=` constraint"))
        }
    }

    fn lower_regex_unary(
        &self,
        op: UnaryOp,
        inner_id: ExprId,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        let Expr::String(lit) = self.arena.expr(inner_id) else {
            return Err(self.dynamic(span, "non-string regex pattern"));
        };
        let pattern = self.arena.str(lit.value).to_owned();
        let rules = if matches!(op, UnaryOp::Match) {
            StringRules {
                min_chars: None,
                max_chars: None,
                non_empty: false,
                patterns: vec![pattern],
                negated_patterns: Vec::new(),
            }
        } else {
            StringRules {
                min_chars: None,
                max_chars: None,
                non_empty: false,
                patterns: Vec::new(),
                negated_patterns: vec![pattern],
            }
        };
        Ok(LoweredExpr::plain(Shape::Primitive {
            scalar: Scalar::String,
            numeric_bounds: None,
            string_rules: Some(rules),
        }))
    }

    fn lower_bound_unary(
        &self,
        op: UnaryOp,
        inner_id: ExprId,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        let side = if matches!(op, UnaryOp::Gt | UnaryOp::Ge) {
            BoundSide::Min
        } else {
            BoundSide::Max
        };
        let edge = if matches!(op, UnaryOp::Ge | UnaryOp::Le) {
            BoundEdge::Inclusive
        } else {
            BoundEdge::Exclusive
        };
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only numeric literals and negated numeric literals are valid pure bounds"
        )]
        match self.arena.expr(inner_id) {
            Expr::Int(lit) => {
                let limit = parse_signed_int(self.arena.str(lit.raw), Sign::Positive)
                    .ok_or_else(|| self.dynamic(span, "out-of-range integer bound"))?;
                Ok(LoweredExpr::plain(int_bound_shape(limit, edge, side)))
            }
            Expr::Unary {
                op: UnaryOp::Neg,
                expr,
                op_span: _,
                span: _,
            } => self.lower_neg_bound(*expr, edge, side, span),
            Expr::Float(lit) => Ok(LoweredExpr::plain(float_bound_shape(
                self.arena.str(lit.raw).replace('_', ""),
                edge,
                side,
            ))),
            _ => Err(self.dynamic(span, "non-literal numeric bound")),
        }
    }

    fn lower_neg_bound(
        &self,
        expr: ExprId,
        edge: BoundEdge,
        side: BoundSide,
        span: Span,
    ) -> Result<LoweredExpr, PureExtractError> {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "only numeric literals are valid under unary negation in bounds"
        )]
        match self.arena.expr(expr) {
            Expr::Int(lit) => {
                let limit = parse_signed_int(self.arena.str(lit.raw), Sign::Negative)
                    .ok_or_else(|| self.dynamic(span, "out-of-range signed integer bound"))?;
                Ok(LoweredExpr::plain(int_bound_shape(limit, edge, side)))
            }
            Expr::Float(lit) => Ok(LoweredExpr::plain(float_bound_shape(
                format!("-{}", self.arena.str(lit.raw).replace('_', "")),
                edge,
                side,
            ))),
            _ => Err(self.dynamic(span, "non-literal numeric bound")),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "call lowering forwards scope and collapse mode to close()"
    )]
    fn lower_call(
        &mut self,
        path_id: &SchemaId,
        func: ExprId,
        args: &[ExprId],
        span: Span,
        struct_default: StructDefault,
        collapse_mode: CollapseMode,
        extra_attrs: &mut Vec<RawAttribute>,
    ) -> Result<LoweredExpr, PureExtractError> {
        if let Expr::Ident(ident) = self.arena.expr(func)
            && self.arena.str(ident.name) == "close"
            && let [only] = args
        {
            let mut lowered =
                self.lower_expr(path_id, *only, struct_default, collapse_mode, extra_attrs)?;
            if let Shape::Struct(ref mut st) = lowered.shape {
                st.openness = if st.patterns.is_empty() {
                    StructOpenness::Closed
                } else {
                    StructOpenness::ClosedWithPattern
                };
            }
            return Ok(lowered);
        }
        Err(self.dynamic(span, "function call expression"))
    }
}
