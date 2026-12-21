//! Абстрактное синтаксическое дерево (AST) и парсер подмножества Lua.
//!
//! Преобразует поток токенов из `engine::lexer` в типизированный [`Chunk`]
//! с сохранением позиций [`SourcePos`](crate::error::SourcePos) для точной
//! диагностики ошибок компиляции и выполнения. Глубина рекурсивного разбора
//! ограничена [`MAX_PARSE_DEPTH`].

mod expr;
mod parser;
mod stmt;
mod types;

pub use parser::{MAX_PARSE_DEPTH, parse};
pub use types::{AssignTarget, BinOp, Chunk, Expr, FuncExpr, FuncName, Stmt, TableField, UnOp};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LuaErrorCode;

    #[test]
    fn parses_operator_precedence_and_right_assoc() {
        let chunk = parse("t.lua", "return 1 + 2 * 3, 2 ^ 3 ^ 2, 'a' .. 'b' .. 'c'");
        assert!(chunk.is_ok());
        if let Ok(chunk) = chunk {
            assert_eq!(chunk.body.len(), 1);
            if let Stmt::Return { values, .. } = &chunk.body[0] {
                assert_eq!(values.len(), 3);
                assert!(matches!(
                    &values[0],
                    Expr::Binary { op: BinOp::Add, right, .. }
                    if matches!(**right, Expr::Binary { op: BinOp::Mul, .. })
                ));
                assert!(matches!(
                    &values[1],
                    Expr::Binary { op: BinOp::Pow, right, .. }
                    if matches!(**right, Expr::Binary { op: BinOp::Pow, .. })
                ));
                assert!(matches!(
                    &values[2],
                    Expr::Binary { op: BinOp::Concat, right, .. }
                    if matches!(**right, Expr::Binary { op: BinOp::Concat, .. })
                ));
            }
        }
    }

    #[test]
    fn parses_unary_power_precedence() {
        let chunk = parse("p.lua", "return -2 ^ 2");
        assert!(chunk.is_ok());
        if let Ok(chunk) = chunk {
            if let Stmt::Return { values, .. } = &chunk.body[0] {
                assert!(matches!(
                    &values[0],
                    Expr::Unary { op: UnOp::Neg, expr, .. }
                    if matches!(**expr, Expr::Binary { op: BinOp::Pow, .. })
                ));
            }
        }
    }

    #[test]
    fn parses_calls_shorthand_and_methods() {
        let src = "f 'hi'\ng { 1, a = 2, [3] = 4 }\nobj:method(x, y)";
        let chunk = parse("c.lua", src);
        assert!(chunk.is_ok());
        if let Ok(chunk) = chunk {
            assert_eq!(chunk.body.len(), 3);
            assert!(matches!(
                &chunk.body[0],
                Stmt::ExprCall { expr: Expr::Call { args, .. }, .. } if args.len() == 1
            ));
            assert!(matches!(
                &chunk.body[1],
                Stmt::ExprCall { expr: Expr::Call { args, .. }, .. }
                if matches!(args.first(), Some(Expr::Table(fields)) if fields.len() == 3)
            ));
            assert!(matches!(
                &chunk.body[2],
                Stmt::ExprCall { expr: Expr::MethodCall { method, args, .. }, .. }
                if method == "method" && args.len() == 2
            ));
        }
    }

    #[test]
    fn parses_control_flow_and_loops() {
        let src = r#"
            local function add(a, b, ...) return a + b end
            function M:run(x) end
            if x then a = 1 elseif y then b = 2 else c = 3 end
            while ok do break end
            repeat x = x - 1 until x == 0
            for i = 1, 10, 2 do f(i) end
            for k, v in pairs(t) do g(k, v) end
            do ; end
        "#;
        let chunk = parse("cf.lua", src);
        assert!(chunk.is_ok());
        if let Ok(chunk) = chunk {
            assert_eq!(chunk.body.len(), 8);
            assert!(matches!(&chunk.body[0], Stmt::LocalFunc { name, .. } if name == "add"));
            assert!(
                matches!(&chunk.body[1], Stmt::FuncDecl { name, .. } if name.method.as_deref() == Some("run"))
            );
            assert!(
                matches!(&chunk.body[2], Stmt::If { branches, else_body: Some(_), .. } if branches.len() == 2)
            );
            assert!(matches!(&chunk.body[3], Stmt::While { .. }));
            assert!(matches!(&chunk.body[4], Stmt::Repeat { .. }));
            assert!(matches!(
                &chunk.body[5],
                Stmt::NumericFor { step: Some(_), .. }
            ));
            assert!(matches!(&chunk.body[6], Stmt::GenericFor { vars, .. } if vars.len() == 2));
            assert!(matches!(&chunk.body[7], Stmt::Do { .. }));
        }
    }

    #[test]
    fn parses_multi_assign_and_return_zero() {
        let chunk = parse("m.lua", "a, b.c, d[1] = 1, 2; return");
        assert!(chunk.is_ok());
        if let Ok(chunk) = chunk {
            assert_eq!(chunk.body.len(), 2);
            assert!(matches!(
                &chunk.body[0],
                Stmt::Assign { targets, values, .. } if targets.len() == 3 && values.len() == 2
            ));
            assert!(matches!(&chunk.body[1], Stmt::Return { values, .. } if values.is_empty()));
        }
    }

    #[test]
    fn enforces_max_parse_depth() {
        let nested = format!("return {}1{}", "(".repeat(70), ")".repeat(70));
        let err = parse("deep.lua", &nested);
        assert!(err.is_err());
        if let Err(err) = err {
            assert_eq!(err.code, LuaErrorCode::ParseError);
        }
    }
}
