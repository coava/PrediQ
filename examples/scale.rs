//! Steady-state timing of two strict queries against the same DOM identity.
use prediq::{Operation, Predicate, Request, VERSION, cell, el, row};
use prediq_browser::cdp::Cdp;
use serde_json::{Value, json};
use std::time::Instant;

fn summary(mut samples: Vec<f64>) -> Value {
    samples.sort_by(f64::total_cmp);
    json!({"median_ms":(samples[14]+samples[15])/2.,"p95_ms":samples[28]})
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut chrome = Cdp::launch(true)?;
    let queries = [
        el("button").id("winner"),
        el("button")
            .has_class("primary")
            .text("Approve")
            .enabled()
            .in_row(row().has_cell(cell().text("Pending"))),
    ];
    let mut results = vec![];
    for (fixture, rows, elements, markup) in [10, 100, 1000, 24998]
        .map(|rows| {
            (
                "compact",
                rows,
                8 + 4 * rows,
                "normal.repeat(count-1)+pending",
            )
        })
        .into_iter()
        // Seven elements per row, plus a span in every fourth row.
        .chain([(
            "realistic",
            13792,
            100000,
            r#"Array.from({length:count}, (_,i)=>`
            <tr>
                <td> Order ${1042+i} </td>
                <td> Jan ${1+i%28}, 2026 </td>
                <td>${i%4===0 ? '<span>West Coast</span>' : 'North East'}</td>
                <td> ${i===count-1 ? 'Pending' : 'Order closed'} </td>
                <td>
                    <button ${i===count-1 ? 'id="winner"' : ''} class="primary">Approve</button>
                </td>
            </tr>`).join('')"#,
        )])
    {
        let url = format!(
            r#"data:text/html,<!doctype html><body><main><article><table><tbody></tbody></table></article></main><script>
        const normal='<tr><td>Closed</td><td><button class="primary">Approve</button></td></tr>';
        const pending='<tr><td>Pending</td><td><button id="winner" class="primary">Approve</button></td></tr>';
        const count={rows};
        document.querySelector("tbody").innerHTML={markup};
        void document.body.offsetHeight;
        </script>"#
        );
        // Preserve literal line breaks and JS remainder operators in the data URL.
        chrome.navigate(&url.replace('%', "%25").replace('\n', "%0A"))?;
        let request = |i: usize, operation| {
            Request {
                version: VERSION,
                operation,
                scopes: vec![],
                predicate: (&queries[i]).into_predicate(),
            }
            .to_json()
        };
        let mut plans = vec![];
        for i in 0..2 {
            let plan = chrome.query(&request(i, Operation::Explain)?)?;
            assert_eq!(plan["code"], "Matched");
            assert_eq!(plan["steps"][0]["scope_size"], elements);
            plans.push(plan);
        }
        let identity = chrome.query(&request(0, Operation::Find)?)?["items"].clone();
        assert_eq!(identity.as_array().unwrap().len(), 1);
        let mut browser = [vec![], vec![]];
        let mut sdk = [vec![], vec![]];
        let mut seed = 731u32;
        for rep in 0..31 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let first = (seed >> 31) as usize;
            for i in [first, 1 - first] {
                let start = Instant::now();
                let result = chrome.query(&request(i, Operation::Find)?)?;
                let elapsed = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(result["items"], identity);
                if rep > 0 {
                    sdk[i].push(elapsed);
                    browser[i].push(result["browser_ms"].as_f64().unwrap());
                }
            }
        }
        for (i, name) in ["id", "approval"].iter().enumerate() {
            results.push(
                json!({"fixture":fixture,"rows":rows,"elements":elements,"query":name,"reps":30,
                "browser":summary(browser[i].clone()), "rust_cdp":summary(sdk[i].clone()),
                "plan":plans[i],"browser_ms":browser[i],"rust_cdp_ms":sdk[i]}),
            );
        }
    }
    println!("{}", serde_json::to_string_pretty(&results)?);
    Ok(())
}
