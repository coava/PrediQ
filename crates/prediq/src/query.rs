use prediq_core::{Callback, ElementView, Expr, Field, Literal, Projection, Relation};
use std::rc::Rc;

/// Conditions and callbacks are kept apart so builder order cannot accidentally
/// run a business rule before its typed preconditions.
#[derive(Clone)]
pub struct Query {
    conditions: Vec<Expr>,
    filters: Vec<Callback>,
}

include!(concat!(env!("OUT_DIR"), "/builders.rs"));

impl Query {
    /// Serialize a standalone typed lookup. Page::request also includes deferred scopes.
    pub fn to_json(&self) -> prediq_core::Result<String> {
        prediq_core::Request {
            version: prediq_core::VERSION,
            operation: prediq_core::Operation::Find,
            scopes: vec![],
            predicate: self.into_predicate(),
        }
        .to_json()
    }

    pub fn from_json(input: &str) -> prediq_core::Result<Self> {
        let request = prediq_core::Request::from_json(input)?;
        if !request.scopes.is_empty() || request.operation != prediq_core::Operation::Find {
            return Err(prediq_core::Error::InvalidQuery(
                "use Request::from_json for scoped or non-find operations".into(),
            ));
        }
        Ok(any_el().push(request.predicate))
    }
    /// Append a typed condition without a dedicated shorthand.
    pub fn condition(self, expr: Expr) -> Self {
        self.push(expr)
    }
    fn push(mut self, expr: Expr) -> Self {
        self.conditions.push(expr);
        self
    }
    pub fn into_expr(self) -> Expr {
        let mut args = self.conditions;
        args.extend(self.filters.into_iter().map(Expr::Host));
        if args.len() == 1 {
            args.pop().unwrap()
        } else {
            Expr::And { args }
        }
    }
    pub fn and_(mut self, other: Self) -> Self {
        self.conditions.extend(other.conditions);
        self.filters.extend(other.filters);
        self
    }
    pub fn any(self, relation: Relation, q: Query) -> Self {
        self.push(Expr::Any {
            relation,
            predicate: Box::new(q.into_expr()),
        })
    }
    pub fn all(self, relation: Relation, q: Query) -> Self {
        self.push(Expr::All {
            relation,
            predicate: Box::new(q.into_expr()),
        })
    }
    pub fn attr(self, name: &str, value: impl Into<String>) -> Self {
        self.push(Expr::eq(attr(name), value))
    }
    pub fn attribute(self, name: &str) -> Attribute {
        Attribute {
            query: self,
            field: attr(name),
        }
    }
    pub fn has_class(self, name: impl Into<String>) -> Self {
        self.push(Expr::HasClass { value: name.into() })
    }
    pub fn filter(mut self, f: impl Fn(&ElementView<'_>) -> bool + 'static) -> Self {
        self.filters.push(Callback::Filter(Rc::new(f)));
        self
    }
    pub fn reads(self, fields: impl IntoIterator<Item = Field>) -> Reads {
        Reads {
            query: self,
            fields: fields.into_iter().collect(),
        }
    }
}

#[must_use = "reads(...) must be followed by .filter(...)"]
pub struct Reads {
    query: Query,
    fields: Vec<Field>,
}
impl Reads {
    pub fn filter(mut self, f: impl Fn(&Projection) -> bool + 'static) -> Query {
        self.query
            .filters
            .push(Callback::Reads(self.fields, Rc::new(f)));
        self.query
    }
}

pub struct Attribute {
    query: Query,
    field: Field,
}
impl Attribute {
    pub fn exists(self) -> Query {
        self.query.push(Expr::Not {
            arg: Box::new(Expr::Eq {
                left: self.field,
                right: Literal::Null,
            }),
        })
    }
    pub fn in_(self, values: impl IntoIterator<Item = impl Into<String>>) -> Query {
        let args = values
            .into_iter()
            .map(|v| Expr::eq(self.field.clone(), v))
            .collect();
        self.query.push(Expr::Or { args })
    }
    pub fn contains(self, v: impl Into<String>) -> Query {
        self.query.push(Expr::Contains {
            left: self.field,
            value: v.into(),
        })
    }
    pub fn starts_with(self, v: impl Into<String>) -> Query {
        self.query.push(Expr::StartsWith {
            left: self.field,
            value: v.into(),
        })
    }
}

pub fn attr(name: &str) -> Field {
    Field::Attr { name: name.into() }
}
pub fn any_el() -> Query {
    Query {
        conditions: vec![],
        filters: vec![],
    }
}
/// Preserve an explicit conjunction, even a nested or unary group.
pub fn all_of(queries: impl IntoIterator<Item = Query>) -> Query {
    any_el().push(Expr::And {
        args: queries.into_iter().map(Query::into_expr).collect(),
    })
}
pub fn any_of(queries: impl IntoIterator<Item = Query>) -> Query {
    any_el().push(Expr::Or {
        args: queries.into_iter().map(Query::into_expr).collect(),
    })
}
pub fn not_(q: Query) -> Query {
    any_el().push(Expr::Not {
        arg: Box::new(q.into_expr()),
    })
}
pub fn el(tag: &str) -> Query {
    any_el().push(Expr::eq(Field::Tag {}, tag.to_ascii_lowercase()))
}
pub fn text(v: &str) -> Query {
    any_el().text(v)
}
pub fn input() -> Query {
    el("input")
}
pub fn row() -> Query {
    any_of([el("tr"), role("row")])
}
pub fn cell() -> Query {
    any_of([el("td"), el("th"), role("cell")])
}
fn role(r: &str) -> Query {
    any_el().attr("role", r)
}
fn named(q: Query, name: &str) -> Query {
    q.push(Expr::eq(Field::Name {}, name))
}
pub fn dialog(name: &str) -> Query {
    named(any_of([el("dialog"), role("dialog")]), name)
}
pub fn checkbox(name: &str) -> Query {
    named(
        any_of([input().attr("type", "checkbox"), role("checkbox")]),
        name,
    )
}
pub fn any_button() -> Query {
    any_of([
        el("button"),
        input().attribute("type").in_(["button", "submit", "reset"]),
        role("button"),
    ])
}
pub fn button(name: &str) -> Query {
    named(any_button(), name)
}
pub fn any_link() -> Query {
    any_of([el("a").attribute("href").exists(), role("link")])
}
pub fn link(name: &str) -> Query {
    named(any_link(), name)
}

pub trait Predicate {
    fn into_predicate(self) -> Expr;
}
impl Predicate for Query {
    fn into_predicate(self) -> Expr {
        self.into_expr()
    }
}
impl Predicate for &Query {
    fn into_predicate(self) -> Expr {
        self.clone().into_expr()
    }
}
impl<F: Fn(&ElementView<'_>) -> bool + 'static> Predicate for F {
    fn into_predicate(self) -> Expr {
        Expr::Host(Callback::Pure(Rc::new(self)))
    }
}
