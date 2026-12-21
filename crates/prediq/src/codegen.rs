//! Generate SDK expressions for verified requests. Only a plan that reconstructs
//! the original wire bytes can reach the printer.
use crate::*;
#[cfg(test)]
mod parity;
mod print;

pub fn rust(request: &Request) -> Result<String> {
    generate(request, None, &request.to_json()?, false)
}
pub fn csharp(request: &Request) -> Result<String> {
    generate(request, None, &request.to_json()?, true)
}
pub fn rust_projected(request: &ProjectedRequest) -> Result<String> {
    generate(
        &request.request(),
        Some(&request.select),
        &request.to_json()?,
        false,
    )
}
pub fn csharp_projected(request: &ProjectedRequest) -> Result<String> {
    generate(
        &request.request(),
        Some(&request.select),
        &request.to_json()?,
        true,
    )
}

fn generate(r: &Request, select: Option<&Select>, canonical: &str, cs: bool) -> Result<String> {
    let plan = Plan::lower(r, select)?;
    plan.validate(canonical)?;
    if cs && let Some(Output::Record(fields)) = &plan.output {
        for (key, _) in fields {
            if !key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(Error::InvalidQuery(format!(
                    "unsupported C# record key {key:?}"
                )));
            }
        }
    }
    Ok(print::render(&plan, cs))
}

// Keep the coverage inventory tied to the enum definitions. Test builds
// record the actual nodes evaluated by the shared C# wire vectors.
macro_rules! nodes {
    ($ty:ident { $($variant:ident($($arg:ty),*)),+ $(,)? })=>{
        enum $ty { $($variant($($arg),*)),+ }
        impl $ty {
            #[cfg(test)]
            const KINDS:&'static [&'static str]=&[$(concat!(stringify!($ty),".",stringify!($variant))),+];
            #[cfg(test)]
            fn trace(&self){
                parity::record(match self {
                    $(Self::$variant(..)=>concat!(stringify!($ty),".",stringify!($variant))),+
                });
            }
        }
    }
}
nodes!(Start {
    AnyEl(), El(String), Input(), Text(String), Row(), Cell(), AnyButton(), AnyLink(),
    Button(String), Link(String), Dialog(String), Checkbox(String),
    AnyOf(Vec<Chain>), Not(Box<Chain>), AllOf(Vec<Chain>)
});
nodes!(Method {
    And(Chain), Text(String), Id(String), Attr(String,String), HasClass(String),
    Enabled(), Visible(), NthChild(u32), NthOfType(u32), TextContains(String), ClassContains(String),
    Exists(String), In(String,Vec<String>), AttrContains(String,String), AttrStartsWith(String,String),
    Parent(Chain), HasChild(Chain), Inside(Chain), Has(Chain), PrecededBy(Chain), FollowedBy(Chain),
    InRow(Chain), HasCell(Chain), FirstAfter(Chain), Siblings(Chain), All(Relation,Chain),
    Equal(Field,Literal), Contains(Field,String), StartsWith(Field,String)
});
nodes!(Output { Scalar(Field), Record(Vec<(String,Field)>) });
nodes!(Terminal { Find(), FindAll() });
nodes!(Scope { Within(Chain), Shadow(), Frame() });

struct Chain {
    start: Start,
    methods: Vec<Method>,
}
struct Plan {
    scopes: Vec<Scope>,
    terminal: Terminal,
    query: Chain,
    output: Option<Output>,
}

impl Plan {
    fn lower(r: &Request, select: Option<&Select>) -> Result<Self> {
        let terminal = match r.operation {
            Operation::Find => Terminal::Find(),
            Operation::FindAll => Terminal::FindAll(),
            op => {
                return Err(Error::InvalidQuery(format!(
                    "unsupported SDK operation {op:?}"
                )));
            }
        };
        let output = select.map(|s| match s {
            Select::Scalar { source } => Output::Scalar(source.clone()),
            Select::Record { fields } => Output::Record(
                fields
                    .iter()
                    .map(|f| (f.key.clone(), f.source.clone()))
                    .collect(),
            ),
        });
        Ok(Self {
            scopes: r
                .scopes
                .iter()
                .map(|e| match e {
                    Expr::Enter { boundary } => match boundary {
                        Boundary::Shadow => Scope::Shadow(),
                        Boundary::Frame => Scope::Frame(),
                    },
                    e => Scope::Within(Chain::lower(e)),
                })
                .collect(),
            terminal,
            query: Chain::lower(&r.predicate),
            output,
        })
    }

    fn rebuild(&self, predicate: Expr) -> Request {
        #[cfg(test)]
        self.terminal.trace();
        let operation = match self.terminal {
            Terminal::Find() => Operation::Find,
            Terminal::FindAll() => Operation::FindAll,
        };
        let scopes = self
            .scopes
            .iter()
            .map(|scope| {
                #[cfg(test)]
                scope.trace();
                match scope {
                    Scope::Within(q) => q.eval().into_expr(),
                    Scope::Shadow() => Expr::Enter {
                        boundary: Boundary::Shadow,
                    },
                    Scope::Frame() => Expr::Enter {
                        boundary: Boundary::Frame,
                    },
                }
            })
            .collect();
        Request {
            version: VERSION,
            operation,
            scopes,
            predicate,
        }
    }
    fn validate(&self, expected: &str) -> Result<()> {
        let query = self.query.eval();
        let actual = if let Some(output) = &self.output {
            #[cfg(test)]
            output.trace();
            let selected = match output {
                Output::Scalar(field) => query.select(field.clone()),
                Output::Record(fields) => query.select(Select::record(fields.clone())),
            };
            let request = self.rebuild(selected.query().into_predicate());
            serde_json::to_string(&ProjectedRequest::new(
                request,
                selected.output().unwrap().clone(),
            ))
        } else {
            serde_json::to_string(&self.rebuild(query.into_expr()))
        }
        .map_err(|e| Error::InvalidQuery(format!("code generation rebuild failed: {e}")))?;
        // The input has already passed the schema, size and depth checks.
        // The same canonical serializer is sufficient on the reconstructed side.
        if actual != expected {
            return Err(Error::InvalidQuery(
                "code generation validation failed: rebuilt query differs from verified request"
                    .into(),
            ));
        }
        Ok(())
    }
}

impl Start {
    fn eval(&self) -> Query {
        match self {
            Self::AnyEl() => any_el(),
            Self::El(s) => el(s),
            Self::Input() => input(),
            Self::Text(v) => text(v),
            Self::Row() => row(),
            Self::Cell() => cell(),
            Self::AnyButton() => any_button(),
            Self::AnyLink() => any_link(),
            Self::Button(v) => button(v),
            Self::Link(v) => link(v),
            Self::Checkbox(v) => checkbox(v),
            Self::Dialog(v) => dialog(v),
            Self::Not(q) => not_(q.eval()),
            Self::AnyOf(q) => any_of(q.iter().map(Chain::eval)),
            Self::AllOf(q) => all_of(q.iter().map(Chain::eval)),
        }
    }
}
impl Method {
    fn apply(&self, q: Query) -> Query {
        #[cfg(test)]
        self.trace();
        match self {
            Self::And(v) => q.and_(v.eval()),
            Self::Text(v) => q.text(v),
            Self::Id(v) => q.id(v),
            Self::Attr(k, v) => q.attr(k, v),
            Self::HasClass(v) => q.has_class(v),
            Self::Enabled() => q.enabled(),
            Self::Visible() => q.visible(),
            Self::NthChild(n) => q.nth_child(*n),
            Self::NthOfType(n) => q.nth_of_type(*n),
            Self::TextContains(v) => q.text_contains(v),
            Self::ClassContains(v) => q.class_contains(v),
            Self::Exists(k) => q.attribute(k).exists(),
            Self::In(k, v) => q.attribute(k).in_(v.iter()),
            Self::AttrContains(k, v) => q.attribute(k).contains(v),
            Self::AttrStartsWith(k, v) => q.attribute(k).starts_with(v),
            Self::Parent(v) => q.parent(v.eval()),
            Self::HasChild(v) => q.has_child(v.eval()),
            Self::Inside(v) => q.inside(v.eval()),
            Self::Has(v) => q.has(v.eval()),
            Self::PrecededBy(v) => q.preceded_by(v.eval()),
            Self::FollowedBy(v) => q.followed_by(v.eval()),
            Self::InRow(v) => q.in_row(v.eval()),
            Self::HasCell(v) => q.has_cell(v.eval()),
            Self::FirstAfter(v) => q.first_after(v.eval()),
            Self::Siblings(v) => q.any(Relation::Siblings, v.eval()),
            Self::All(r, v) => q.all(*r, v.eval()),
            Self::Equal(f, v) => q.condition(Expr::Eq {
                left: f.clone(),
                right: v.clone(),
            }),
            Self::Contains(f, v) => q.condition(Expr::Contains {
                left: f.clone(),
                value: v.clone(),
            }),
            Self::StartsWith(f, v) => q.condition(Expr::StartsWith {
                left: f.clone(),
                value: v.clone(),
            }),
        }
    }
}
impl Chain {
    fn eval(&self) -> Query {
        #[cfg(test)]
        self.start.trace();
        self.methods
            .iter()
            .fold(self.start.eval(), |q, m| m.apply(q))
    }
    fn new(start: Start) -> Self {
        Self {
            start,
            methods: vec![],
        }
    }
    fn lower(e: &Expr) -> Self {
        let mut parts = match e {
            // The fluent chain would flatten nested groups and elide unary AND.
            Expr::And { args }
                if args.len() == 1 || args.iter().any(|a| matches!(a, Expr::And { .. })) =>
            {
                return Self::new(Start::AllOf(args.iter().map(Self::lower).collect()));
            }
            Expr::And { args } => args.as_slice(),
            _ => std::slice::from_ref(e),
        };
        let mut result = None;
        if let [
            Expr::Or { .. },
            Expr::Eq {
                left: Field::Name {},
                right: Literal::String(name),
            },
            rest @ ..,
        ] = parts
        {
            let prefix = serde_json::to_value(&parts[..2]).unwrap();
            for make in [Start::Button, Start::Link, Start::Dialog, Start::Checkbox] {
                let start = make(name.clone());
                if let Expr::And { args } = start.eval().into_expr()
                    && serde_json::to_value(args).unwrap() == prefix
                {
                    result = Some(Self::new(start));
                    parts = rest;
                    break;
                }
            }
        }
        for part in parts {
            use Field::*;
            use Literal::{Boolean, Integer, String as Str};
            use Method as M;
            let mut start = |s| match &mut result {
                None => result = Some(Self::new(s)),
                Some(q) => q.methods.push(M::And(Self::new(s))),
            };
            let method = match part {
                Expr::Eq {
                    left: Tag {},
                    right: Str(v),
                } if *v == v.to_ascii_lowercase() => {
                    start(if v == "input" {
                        Start::Input()
                    } else {
                        Start::El(v.clone())
                    });
                    continue;
                }
                Expr::Eq {
                    left: Text {},
                    right: Str(v),
                } => {
                    if result.is_none() {
                        result = Some(Self::new(Start::Text(v.clone())));
                        continue;
                    }
                    M::Text(v.clone())
                }
                Expr::Eq {
                    left: Attr { name },
                    right: Str(v),
                } if name == "id" => M::Id(v.clone()),
                Expr::Eq {
                    left: Attr { name },
                    right: Str(v),
                } => M::Attr(name.clone(), v.clone()),
                Expr::Eq {
                    left: Enabled {},
                    right: Boolean(true),
                } => M::Enabled(),
                Expr::Eq {
                    left: Visible {},
                    right: Boolean(true),
                } => M::Visible(),
                Expr::Eq {
                    left: ChildIndex {},
                    right: Integer(n),
                } if u32::try_from(*n).is_ok() => M::NthChild(*n as u32),
                Expr::Eq {
                    left: TypeIndex {},
                    right: Integer(n),
                } if u32::try_from(*n).is_ok() => M::NthOfType(*n as u32),
                Expr::Eq { left, right } => M::Equal(left.clone(), right.clone()),
                Expr::HasClass { value } => M::HasClass(value.clone()),
                Expr::Contains {
                    left: Text {},
                    value,
                } => M::TextContains(value.clone()),
                Expr::Contains {
                    left: Attr { name },
                    value,
                } if name == "class" => M::ClassContains(value.clone()),
                Expr::Contains {
                    left: Attr { name },
                    value,
                } => M::AttrContains(name.clone(), value.clone()),
                Expr::StartsWith {
                    left: Attr { name },
                    value,
                } => M::AttrStartsWith(name.clone(), value.clone()),
                Expr::Contains { left, value } => M::Contains(left.clone(), value.clone()),
                Expr::StartsWith { left, value } => M::StartsWith(left.clone(), value.clone()),
                Expr::Not { arg } => {
                    if let Expr::Eq {
                        left: Attr { name },
                        right: Literal::Null,
                    } = arg.as_ref()
                    {
                        M::Exists(name.clone())
                    } else {
                        start(Start::Not(Box::new(Self::lower(arg))));
                        continue;
                    }
                }
                Expr::Or { args } => {
                    let tree = serde_json::to_value(part).unwrap();
                    if let Some(s) = [
                        Start::Row(),
                        Start::Cell(),
                        Start::AnyLink(),
                        Start::AnyButton(),
                    ]
                    .into_iter()
                    .find(|s| serde_json::to_value(s.eval().into_expr()).unwrap() == tree)
                    {
                        start(s);
                        continue;
                    }
                    if let Some((key, values)) = attribute_choices(args) {
                        M::In(key.into(), values.into_iter().map(str::to_owned).collect())
                    } else {
                        start(Start::AnyOf(args.iter().map(Self::lower).collect()));
                        continue;
                    }
                }
                Expr::Any {
                    relation,
                    predicate,
                } => {
                    let v = Self::lower(predicate);
                    match relation {
                        Relation::Parent => M::Parent(v),
                        Relation::Children => M::HasChild(v),
                        Relation::Ancestors => M::Inside(v),
                        Relation::Descendants => M::Has(v),
                        Relation::PreviousSiblings => M::PrecededBy(v),
                        Relation::NextSiblings => M::FollowedBy(v),
                        Relation::Row => M::InRow(v),
                        Relation::Cells => M::HasCell(v),
                        Relation::FirstAfter => M::FirstAfter(v),
                        Relation::Siblings => M::Siblings(v),
                    }
                }
                Expr::All {
                    relation,
                    predicate,
                } => M::All(*relation, Self::lower(predicate)),
                Expr::Enter { .. } | Expr::Host(_) | Expr::And { .. } => {
                    unreachable!("validated portable leaf")
                }
            };
            result
                .get_or_insert_with(|| Self::new(Start::AnyEl()))
                .methods
                .push(method);
        }
        result.unwrap_or_else(|| Self::new(Start::AnyEl()))
    }
}
fn attribute_choices(args: &[Expr]) -> Option<(&str, Vec<&str>)> {
    let Expr::Eq {
        left: Field::Attr { name },
        ..
    } = args.first()?
    else {
        return None;
    };
    let values = args
        .iter()
        .map(|arg| match arg {
            Expr::Eq {
                left: Field::Attr { name: key },
                right: Literal::String(value),
            } if key == name => Some(value.as_str()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((name, values))
}
