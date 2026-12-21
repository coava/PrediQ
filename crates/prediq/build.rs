use serde_json::Value;
use std::{env, fmt::Write, fs, path::PathBuf};

fn variant(name: &Value) -> String {
    pascal(name.as_str().unwrap())
}

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|word| word[..1].to_ascii_uppercase() + &word[1..])
        .collect()
}

fn main() {
    let path = "../../protocol/query-v1.schema.json";
    println!("cargo:rerun-if-changed={path}");
    let schema: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let builders = &schema["x-builders"];
    let mut cs = String::from(
        "// Generated from protocol/query-v1.schema.json by crates/prediq/build.rs.\nnamespace PrediQ;\n\npublic sealed partial class Query\n{\n",
    );
    let mut code = String::from("impl Query {\n");
    for (name, rel) in builders["relationships"].as_object().unwrap() {
        assert!(
            schema["$defs"]["relation"]["enum"]
                .as_array()
                .unwrap()
                .contains(rel)
        );
        let relation = variant(rel);
        let property = if relation == "FirstAfter" {
            "PreviousThroughSameTag"
        } else {
            &relation
        };
        let items = match relation.as_str() {
            "Parent" | "Row" => format!("e.{property} is {{ }} item ? new[] {{ item }} : []"),
            _ => format!("e.{property}"),
        };
        writeln!(
            cs,
            "    public Query {}(Query query) => Related({rel}, query, e => {items});",
            pascal(name)
        )
        .unwrap();
        writeln!(
            code,
            "pub fn {name}(self, q: Query) -> Self {{ self.any(Relation::{relation}, q) }}"
        )
        .unwrap();
    }
    for (name, config) in builders["strings"].as_object().unwrap() {
        let cs_field = if config[1] == "attr" {
            format!("Field.Attr({})", config[2])
        } else {
            format!("Field.{}", variant(&config[1]))
        };
        let method = if config[0] == "eq" {
            "Equal"
        } else {
            "Contains"
        };
        writeln!(
            cs,
            "    public Query {}(string value) => {method}({cs_field}, value);",
            pascal(name)
        )
        .unwrap();
        let field = match config[1].as_str().unwrap() {
            "attr" => format!("attr({})", config[2]),
            _ => format!("Field::{} {{}}", variant(&config[1])),
        };
        let expr = match config[0].as_str().unwrap() {
            "eq" => format!("Expr::eq({field}, v)"),
            "contains" => format!("Expr::Contains {{ left: {field}, value: v.into() }}"),
            op => panic!("unknown builder operation {op}"),
        };
        writeln!(
            code,
            "pub fn {name}(self, v: impl Into<String>) -> Self {{ self.push({expr}) }}"
        )
        .unwrap();
    }
    for (group, params, value) in [
        ("flags", "", "Literal::Boolean(true)"),
        ("positions", ", n: u32", "Literal::Integer(i64::from(n))"),
    ] {
        for (name, field) in builders[group].as_object().unwrap() {
            let field = variant(field);
            let (args, literal) = if group == "flags" {
                ("", "true")
            } else {
                ("uint n", "(long)n")
            };
            writeln!(
                cs,
                "    public Query {}({args}) => Equal(Field.{field}, {literal});",
                pascal(name)
            )
            .unwrap();
            writeln!(
                code,
                "pub fn {name}(self{params}) -> Self {{
                self.push(Expr::Eq {{left: Field::{field} {{}}, right: {value}}})
            }}"
            )
            .unwrap();
        }
    }
    cs.push_str("}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("Builders.g.cs"),
        cs,
    )
    .unwrap();
    code.push_str("}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("builders.rs"),
        code,
    )
    .unwrap();
}
