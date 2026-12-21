//! Set PREDIQ_CODEGEN_CASES for longer deterministic runs.
use prediq::*;
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn n(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }
    fn string(&mut self) -> String {
        [
            "button",
            "Save",
            "id",
            "A\"\\\nΩ",
            "\u{85}\u{2028}\u{2029}😀",
            "",
            "MiXeD",
            "a\0b",
            "a.b",
            "42",
        ][self.n(10)]
        .into()
    }
    fn field(&mut self) -> Field {
        match self.n(10) {
            0 => Field::Text {},
            1 => Field::Value {},
            2 => Field::Name {},
            3 => Field::Tag {},
            4 => Field::ChildIndex {},
            5 => Field::TypeIndex {},
            6 => Field::Visible {},
            7 => Field::Enabled {},
            _ => attr(["id", "class", "data-x", "href"][self.n(4)]),
        }
    }
    fn expr(&mut self, depth: usize) -> Expr {
        use Expr::*;
        match self.n(if depth == 0 { 5 } else { 10 }) {
            0 => Eq {
                left: self.field(),
                right: match self.n(4) {
                    0 => Literal::Integer([-1, 0, 2, 9007199254740991][self.n(4)]),
                    1 => Literal::Boolean(self.n(2) == 0),
                    2 => Literal::Null,
                    _ => Literal::String(self.string()),
                },
            },
            1 => Contains {
                left: self.field(),
                value: self.string(),
            },
            2 => StartsWith {
                left: self.field(),
                value: self.string(),
            },
            3 => HasClass {
                value: self.string(),
            },
            4 => match self.n(6) {
                0 => button(&self.string()),
                1 => row(),
                2 => link(&self.string()),
                3 => cell(),
                4 => input().attribute("type").in_(["text", "search"]),
                _ => any_el().attribute("href").exists(),
            }
            .into_expr(),
            5 => Not {
                arg: Box::new(self.expr(depth - 1)),
            },
            6 | 7 => {
                let args = (0..self.n(4)).map(|_| self.expr(depth - 1)).collect();
                if self.n(2) == 0 {
                    And { args }
                } else {
                    Or { args }
                }
            }
            _ => {
                use Relation::*;
                let relation = [
                    Parent,
                    Children,
                    Ancestors,
                    Descendants,
                    Siblings,
                    PreviousSiblings,
                    NextSiblings,
                    Row,
                    Cells,
                    FirstAfter,
                ][self.n(10)];
                let predicate = Box::new(self.expr(depth - 1));
                if self.n(2) == 0 {
                    Any {
                        relation,
                        predicate,
                    }
                } else {
                    All {
                        relation,
                        predicate,
                    }
                }
            }
        }
    }
}

#[test]
fn random_valid_requests() {
    let count = std::env::var("PREDIQ_CODEGEN_CASES")
        .map(|n| n.parse::<usize>().unwrap())
        .unwrap_or(256);
    let mut rng = Rng(0xf049_de71_b5a9_3d19);
    let mut stats = BTreeMap::<_, [usize; 3]>::new();
    for i in 0..count {
        let r = Request {
            version: VERSION,
            operation: if rng.n(2) == 0 {
                Operation::Find
            } else {
                Operation::FindAll
            },
            scopes: (0..rng.n(3)).map(|_| rng.expr(1)).collect(),
            predicate: rng.expr(3),
        };
        let root = match r.predicate {
            Expr::Eq { .. } => "eq",
            Expr::Contains { .. } => "contains",
            Expr::StartsWith { .. } => "starts_with",
            Expr::HasClass { .. } => "has_class",
            Expr::Not { .. } => "not",
            Expr::And { .. } => "and",
            Expr::Or { .. } => "or",
            Expr::Any { .. } => "any",
            Expr::All { .. } => "all",
            Expr::Enter { .. } | Expr::Host(_) => unreachable!(),
        };
        let shape = match i % 8 {
            0..=3 => "v1",
            4 | 5 => "scalar",
            6 => "record",
            _ => "nonidentifier",
        };
        let (rs, cs) = if shape == "v1" {
            (codegen::rust(&r), codegen::csharp(&r))
        } else {
            let select = if shape == "scalar" {
                rng.field().into()
            } else {
                let key = if shape == "record" { "class" } else { "2" };
                Select::record([(key, rng.field()), ("label", rng.field())])
            };
            let p = ProjectedRequest::new(r, select);
            (codegen::rust_projected(&p), codegen::csharp_projected(&p))
        };
        for bucket in [root, shape] {
            let totals = stats.entry(bucket).or_default();
            totals[0] += 1;
            totals[1] += usize::from(rs.is_err());
            totals[2] += usize::from(cs.is_err());
        }
        assert!(rs.is_ok(), "case {i}: {rs:?}");
        if shape == "nonidentifier" {
            assert!(
                matches!(cs,Err(Error::InvalidQuery(ref msg)) if msg.contains("record key")),
                "case {i}: {cs:?}"
            );
        } else {
            assert!(cs.is_ok(), "case {i}: {cs:?}");
        }
    }
    for (key, [n, r, c]) in stats {
        println!(
            "{key}: {n}, Rust errors {r} ({:.2}%), C# errors {c} ({:.2}%)",
            100.0 * r as f64 / n as f64,
            100.0 * c as f64 / n as f64
        );
    }
}
