use std::{fs, path::Path};

fn verify(path: &str, expected: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    if std::env::var_os("PREDIQ_REFRESH_CODEGEN").is_some() {
        fs::write(file, expected).unwrap();
    } else {
        assert_eq!(
            fs::read_to_string(file).unwrap().replace("\r\n", "\n"),
            expected,
            "stale {path}"
        );
    }
}

#[test]
fn schema_builders() {
    verify(
        "sdk/csharp/PrediQ/Builders.g.cs",
        include_str!(concat!(env!("OUT_DIR"), "/Builders.g.cs")),
    );
}
