use super::*;
use prediq::{ProjectedRequest, Select, Selected};

pub trait Lookup<T> {
    fn lookup(self, page: &Browser, single: bool) -> Result<Vec<T>>;
}
impl<P: Predicate> Lookup<Element> for P {
    fn lookup(self, page: &Browser, single: bool) -> Result<Vec<Element>> {
        if single {
            Ok(vec![page.find_for(self, Duration::ZERO)?])
        } else {
            page.find_elements(self)
        }
    }
}

fn project(i: usize, f: impl FnOnce() -> Value) -> Result<Value> {
    prediq::project_value(i, f).map_err(|_| Error::ProjectionError(i))
}

impl Lookup<Value> for Selected {
    fn lookup(self, page: &Browser, single: bool) -> Result<Vec<Value>> {
        page.extract(&self, single, &mut Value::Null)
    }
}

impl Browser {
    /// Execute an extraction once, exposing timing and counts only.
    pub fn explain_selection(&self, selection: &Selected) -> Result<Value> {
        let start = Instant::now();
        let mut report = json!({"version":2,"backend":"dom","browser_requests":1,"snapshot_bytes":0,
            "output_shape":match selection.output(){Some(Select::Record{..})=>"record",Some(_)=>"scalar",None=>"local"}});
        // Aggregate counts would hide where a boundary failed, so add its trace.
        let mut traced = None;
        if self.scopes.iter().any(|s| matches!(s, Expr::Enter { .. })) {
            let trace = self.explain(selection.query())?;
            let last = trace["steps"].as_array().and_then(|s| s.last()).cloned();
            let last = last.ok_or(Error::Protocol)?;
            report["steps"] = trace["steps"].clone();
            traced = last["matches"].as_u64();
            report["browser_requests"] = json!(
                self.lookup_requests() + trace["browser_requests"].as_u64().unwrap_or_default()
            );
            if last["step"]["kind"] != "terminal" {
                report["code"] = trace["code"].clone();
                report["step"] = last["step"].clone();
                report["browser_requests"] = trace["browser_requests"].clone();
                report["rows_projected"] = json!(0);
                report["host_transforms"] = json!(0);
                report["strategy"] = Value::Null;
                report["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
                return Ok(report);
            }
        }
        let rows = match self.extract(selection, false, &mut report) {
            // The page changed between the trace and the extraction.
            Ok(rows) if traced.is_some_and(|n| n != rows.len() as u64) => {
                return Err(Error::StaleSnapshot);
            }
            Err(Error::Query(
                prediq::Error::NoMatch(_)
                | prediq::Error::AmbiguousMatch(_)
                | prediq::Error::BoundaryNotFound(_),
            )) if traced.is_some() => return Err(Error::StaleSnapshot),
            Err(Error::Query(prediq::Error::AmbiguousMatch(step))) => {
                report["step"] = json!(step);
                report["code"] = json!("AmbiguousMatch");
                0
            }
            result => result?.len(),
        };
        if report.get("code").is_none() {
            report["code"] = json!(match rows {
                0 => "NoMatch",
                1 => "Matched",
                _ => "MultipleMatches",
            });
        }
        report["rows_projected"] = json!(rows);
        report["host_transforms"] = json!(rows * selection.host_stages());
        report["strategy"] = json!(self.last_capture());
        report["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        Ok(report)
    }
    fn extract(
        &self,
        selection: &Selected,
        single: bool,
        report: &mut Value,
    ) -> Result<Vec<Value>> {
        let page = self;
        page.last_capture.set(None);
        // A missing scope is an empty collection, unless a trace just found it.
        let empty = !single && report.get("steps").is_none();
        let op = if single {
            Operation::Find
        } else {
            Operation::FindAll
        };
        let request = page.request(op, selection.query());
        request.validate()?;
        let mut filter = None;
        let mut typed = request.clone();
        let mut output = selection.output().cloned();
        if let Some(select) = &output {
            select.validate()?;
        }
        if let (Some(select), Some((cb @ Callback::Reads(fields, _), prefix))) =
            (&output, Browser::projection(&request))
        {
            // Reserve private positions for the predicate. Never add output
            // fields to the callback's checked map, even if the keys coincide.
            let mut columns: Vec<_> = fields
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("p{i}"), f.clone()))
                .collect();
            match select {
                Select::Scalar { source } => columns.push(("v0".into(), source.clone())),
                Select::Record { fields } => columns.extend(
                    fields
                        .iter()
                        .enumerate()
                        .map(|(i, f)| (format!("v{i}"), f.source.clone())),
                ),
            }
            if columns.len() <= 128 {
                typed = prefix;
                output = Some(Select::record(columns));
                filter = Some((cb, fields.len()));
            }
        }
        let Some(select) = output.filter(|_| {
            !typed
                .scopes
                .iter()
                .chain([&typed.predicate])
                .any(Expr::has_callback)
        }) else {
            page.last_capture.set(Some(prediq::Strategy::FullSnapshot));
            let (capture, rest, offset) = Browser::local(&request)?;
            let capture = match page.evaluate(&capture) {
                Err(Error::Query(prediq::Error::NoMatch(_))) if empty => return Ok(vec![]),
                result => result?,
            };
            let body = capture["json"].as_str().ok_or(Error::Protocol)?;
            if !report.is_null() {
                report["snapshot_bytes"] = json!(body.len());
                report["fallback_reason"] = json!("RequiresLocalEvaluation");
            }
            let snapshot = Snapshot::from_json(body, Limits::default())?;
            let views = snapshot
                .matched_views(None, &rest)
                .map_err(|e| Browser::at_step(e, offset))?;
            if views.is_empty() && !single && !empty {
                // No matches is only an answer while the last scope still exists.
                let mut scope = rest.clone();
                if let Some(predicate) = scope.scopes.pop() {
                    scope.operation = Operation::Find;
                    scope.predicate = predicate;
                    snapshot
                        .execute(None, &scope)
                        .map_err(|_| Error::StaleSnapshot)?;
                }
            }
            return views
                .into_iter()
                .enumerate()
                .map(|(i, e)| project(i, || selection.on_view(e)))
                .collect();
        };
        page.last_capture.set(Some(prediq::Strategy::Projection));
        let data = ProjectedRequest::new(typed, select).to_json()?;
        let batch = match page.evaluate(&data) {
            Err(Error::Query(prediq::Error::NoMatch(_))) if empty => return Ok(vec![]),
            other => other?,
        };
        if !report.is_null() {
            report["snapshot_bytes"] = batch["snapshot_bytes"].clone();
            report["browser_ms"] = batch["browser_ms"].clone();
        }
        let mut rows: Vec<Value> =
            serde_json::from_str(batch["json"].as_str().ok_or(Error::Protocol)?)
                .map_err(|_| Error::Protocol)?;
        if let Some((callback, count)) = filter {
            let inputs: Vec<Vec<_>> = rows
                .iter()
                .map(|r| (0..count).map(|i| &r[format!("p{i}")]).collect())
                .collect();
            let raw = serde_json::to_string(&inputs).map_err(|_| Error::Protocol)?;
            let hits = Browser::filter_batch(callback, &raw, single, Some(rows.len()))?;
            rows = hits
                .into_iter()
                .map(|i| match selection.output().unwrap() {
                    Select::Scalar { .. } => rows[i]["v0"].take(),
                    Select::Record { fields } => Value::Object(
                        fields
                            .iter()
                            .enumerate()
                            .map(|(j, f)| (f.key.clone(), rows[i][format!("v{j}")].take()))
                            .collect(),
                    ),
                })
                .collect();
        }
        rows.into_iter()
            .enumerate()
            .map(|(i, v)| project(i, || selection.transform(v)))
            .collect()
    }
}
