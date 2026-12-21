//! Syntax only. Receivers, shorthands, grouping and fallbacks are fixed by the plan.
use super::*;

pub(super) fn render(plan: &Plan, cs: bool) -> String {
    let p = Printer { cs };
    let mut page = String::from("page");
    for scope in &plan.scopes {
        page.push_str(&match scope {
            Scope::Within(q) => p.method("within", p.chain(q)),
            Scope::Shadow() => p.method("shadow", String::new()),
            Scope::Frame() => p.method("frame", String::new()),
        });
    }
    let mut q = p.chain(&plan.query);
    if let Some(output) = &plan.output {
        let arg = match output {
            Output::Scalar(f) => p.field(f),
            Output::Record(fields) if cs => format!(
                "e => new {{ {} }}",
                fields
                    .iter()
                    .map(|(k, f)| format!("@{k} = {}", p.member(f)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Output::Record(fields) => format!(
                "Select::record([{}])",
                fields
                    .iter()
                    .map(|(k, f)| format!("({k:?}, {})", p.field(f)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        q.push_str(&p.method("select", arg));
    }
    page + &p.method(
        match plan.terminal {
            Terminal::Find() => "find",
            Terminal::FindAll() => "find_all",
        },
        q,
    )
}

#[cfg(test)]
pub(super) fn quote_cs(s: &str) -> String {
    Printer { cs: true }.quote(s)
}
struct Printer {
    cs: bool,
}
impl Printer {
    fn quote(&self, s: &str) -> String {
        if !self.cs {
            return format!("{s:?}");
        }
        serde_json::to_string(s)
            .unwrap()
            .replace('\u{85}', "\\u0085")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029")
    }
    fn field(&self, f: &Field) -> String {
        match (self.cs, f) {
            (true, Field::Attr { name }) => format!("Field.Attr({})", self.quote(name)),
            (false, Field::Attr { name }) => format!("attr({name:?})"),
            (true, _) => format!("Field.{f:?}"),
            (false, _) => format!("Field::{f:?} {{}}"),
        }
    }
    fn member(&self, f: &Field) -> String {
        match f {
            Field::Enabled {} => "e.IsEnabled".into(),
            Field::Visible {} => "e.IsVisible".into(),
            Field::Attr { name } => format!("e.Attr({})", self.quote(name)),
            _ => format!("e.{f:?}"),
        }
    }
    fn call(&self, name: &str, args: String) -> String {
        let name = if self.cs {
            name.split('_')
                .filter(|x| !x.is_empty())
                .map(|s| s[..1].to_ascii_uppercase() + &s[1..])
                .collect()
        } else {
            name.to_owned()
        };
        format!("{name}({args})")
    }
    fn method(&self, name: &str, args: String) -> String {
        format!(".{}", self.call(name, args))
    }
    fn list(&self, items: impl Iterator<Item = String>) -> String {
        let s = items.collect::<Vec<_>>().join(", ");
        if self.cs { s } else { format!("[{s}]") }
    }
    fn chain(&self, q: &Chain) -> String {
        use Start::*;
        let mut s = match &q.start {
            AnyEl() => self.call("any_el", String::new()),
            El(v) => self.call("el", self.quote(v)),
            Input() => self.call("input", String::new()),
            Text(v) => self.call("text", self.quote(v)),
            Row() => self.call("row", String::new()),
            Cell() => self.call("cell", String::new()),
            AnyButton() => self.call("any_button", String::new()),
            AnyLink() => self.call("any_link", String::new()),
            Button(v) => self.call("button", self.quote(v)),
            Link(v) => self.call("link", self.quote(v)),
            Dialog(v) => self.call("dialog", self.quote(v)),
            Checkbox(v) => self.call("checkbox", self.quote(v)),
            Not(v) => self.call("not_", self.chain(v)),
            AnyOf(v) => self.call("any_of", self.list(v.iter().map(|c| self.chain(c)))),
            AllOf(v) => self.call("all_of", self.list(v.iter().map(|c| self.chain(c)))),
        };
        for m in &q.methods {
            s.push_str(&self.step(m));
        }
        s
    }
    fn step(&self, m: &Method) -> String {
        use Method::*;
        let a = |key: &str| self.method("attribute", self.quote(key));
        let child = |name, v| self.method(name, self.chain(v));
        let one = |name, v| self.method(name, self.quote(v));
        match m {
            And(v) => child("and_", v),
            Text(v) => one("text", v),
            Id(v) => one("id", v),
            Attr(k, v) => self.method("attr", format!("{}, {}", self.quote(k), self.quote(v))),
            HasClass(v) => one("has_class", v),
            Enabled() => self.method("enabled", String::new()),
            Visible() => self.method("visible", String::new()),
            NthChild(n) => self.method("nth_child", n.to_string()),
            NthOfType(n) => self.method("nth_of_type", n.to_string()),
            TextContains(v) => one("text_contains", v),
            ClassContains(v) => one("class_contains", v),
            Exists(k) => a(k) + &self.method("exists", String::new()),
            In(k, vs) => a(k) + &self.method("in_", self.list(vs.iter().map(|s| self.quote(s)))),
            AttrContains(k, v) => a(k) + &one("contains", v),
            AttrStartsWith(k, v) => a(k) + &one("starts_with", v),
            Parent(v) => child("parent", v),
            HasChild(v) => child("has_child", v),
            Inside(v) => child("inside", v),
            Has(v) => child("has", v),
            PrecededBy(v) => child("preceded_by", v),
            FollowedBy(v) => child("followed_by", v),
            InRow(v) => child("in_row", v),
            HasCell(v) => child("has_cell", v),
            FirstAfter(v) => child("first_after", v),
            Siblings(v) if self.cs => child("has_sibling", v),
            Siblings(v) => format!(".any(Relation::Siblings, {})", self.chain(v)),
            All(r, v) if self.cs => format!(".All(Relation.{r:?}, {})", self.chain(v)),
            All(r, v) => format!(".all(Relation::{r:?}, {})", self.chain(v)),
            Equal(f, v) if self.cs => {
                let value = match v {
                    Literal::String(s) => self.quote(s),
                    Literal::Boolean(b) => b.to_string(),
                    Literal::Integer(n) => format!("{n}L"),
                    Literal::Null => "null".into(),
                };
                match f {
                    Field::Attr { name } => {
                        format!(".Attribute({}).Equal({value})", self.quote(name))
                    }
                    _ => format!(".Equal({}, {value})", self.field(f)),
                }
            }
            Equal(f, v) => {
                let value = match v {
                    Literal::String(s) => format!("String({s:?}.into())"),
                    _ => format!("{v:?}"),
                };
                format!(
                    ".condition(Expr::Eq {{ left: {}, right: Literal::{value} }})",
                    self.field(f)
                )
            }
            Contains(f, v) if self.cs => {
                format!(".Contains({}, {})", self.field(f), self.quote(v))
            }
            StartsWith(f, v) if self.cs => {
                format!(".StartsWith({}, {})", self.field(f), self.quote(v))
            }
            Contains(f, v) => format!(
                ".condition(Expr::Contains {{ left: {}, value: {v:?}.into() }})",
                self.field(f)
            ),
            StartsWith(f, v) => format!(
                ".condition(Expr::StartsWith {{ left: {}, value: {v:?}.into() }})",
                self.field(f)
            ),
        }
    }
}
