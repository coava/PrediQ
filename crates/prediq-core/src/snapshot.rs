use crate::{Error, Result};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{SeqAccess, Visitor},
};
use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub nodes: usize,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            nodes: 100_000,
            bytes: 32 * 1024 * 1024,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    parent: Option<String>,
    tag: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    attributes: BTreeMap<String, String>,
    value: Option<String>,
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default = "yes")]
    enabled: bool,
    bounds: Option<[f64; 4]>,
}

pub const SNAPSHOT_VERSION: u32 = 1;
pub const SNAPSHOT_SCHEMA: &str = include_str!("../../../protocol/snapshot-v1.schema.json");
static SNAPSHOT_VALIDATOR: std::sync::LazyLock<jsonschema::Validator> =
    std::sync::LazyLock::new(|| {
        let schema =
            serde_json::from_str(SNAPSHOT_SCHEMA).expect("embedded snapshot schema is JSON");
        jsonschema::validator_for(&schema).expect("valid snapshot schema")
    });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved<'a> {
    version: u32,
    root: String,
    #[serde(borrow)]
    nodes: &'a serde_json::value::RawValue,
}

fn yes() -> bool {
    true
}

// Stop decoding as soon as the capture overflows, even for a large input
// consisting of individually tiny nodes. No partial tree is returned.
struct Records {
    limit: usize,
    overflow: bool,
}

impl<'de> Visitor<'de> for &mut Records {
    type Value = Vec<Record>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an array of snapshot nodes")
    }

    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut records = Vec::new();
        while let Some(record) = seq.next_element()? {
            if records.len() == self.limit {
                self.overflow = true;
                return Err(serde::de::Error::custom("node limit exceeded"));
            }
            records.push(record);
        }
        Ok(records)
    }
}

struct Node {
    data: Record,
    parent: Option<usize>,
    children: Vec<usize>,
    end: usize,
    ordinal: usize,
    of_type: usize,
}

/// One immutable, ordered tree. An identity belongs to this capture only.
pub struct Snapshot {
    nodes: Vec<Node>,
    index: HashMap<String, usize>,
    pub(crate) bytes: usize,
}

impl Snapshot {
    /// Input is a versioned snapshot or a legacy JSON array in preorder. Visibility, enabled state and rendered
    /// text are supplied by the capture provider, including for non-leaf nodes.
    pub fn from_json(input: &str, limits: Limits) -> Result<Self> {
        if input.len() > limits.bytes {
            return Err(Error::SnapshotLimit);
        }
        let saved = if input.trim_start().starts_with('{') {
            let file: Saved =
                serde_json::from_str(input).map_err(|e| Error::InvalidSnapshot(e.to_string()))?;
            if file.version != SNAPSHOT_VERSION {
                return Err(Error::ProtocolMismatch(file.version));
            }
            Some(file)
        } else {
            None
        };
        let mut decoder =
            serde_json::Deserializer::from_str(saved.as_ref().map_or(input, |s| s.nodes.get()));
        let mut visitor = Records {
            limit: limits.nodes,
            overflow: false,
        };
        let records = decoder.deserialize_seq(&mut visitor).map_err(|e| {
            if visitor.overflow {
                Error::SnapshotLimit
            } else {
                Error::InvalidSnapshot(e.to_string())
            }
        })?;
        decoder
            .end()
            .map_err(|e| Error::InvalidSnapshot(e.to_string()))?;
        if records.is_empty() {
            return Err(Error::InvalidSnapshot("missing root".into()));
        }
        if saved.is_some()
            && !SNAPSHOT_VALIDATOR.is_valid(
                &serde_json::from_str(input).map_err(|e| Error::InvalidSnapshot(e.to_string()))?,
            )
        {
            return Err(Error::InvalidSnapshot(
                "does not conform to snapshot-v1.schema.json".into(),
            ));
        }
        if saved.is_some_and(|s| s.root != records[0].id) {
            return Err(Error::InvalidSnapshot(
                "root does not match first node".into(),
            ));
        }
        let mut nodes: Vec<Node> = Vec::with_capacity(records.len());
        let mut index = HashMap::new();
        let mut path = Vec::<usize>::new();
        let mut positions = HashMap::new();
        for (i, mut data) in records.into_iter().enumerate() {
            if data.id.is_empty() || data.tag.is_empty() || index.contains_key(&data.id) {
                return Err(Error::InvalidSnapshot(
                    "empty tag or invalid identity".into(),
                ));
            }
            let parent = match &data.parent {
                None if i == 0 => None,
                Some(id) if index.contains_key(id) => Some(index[id]),
                _ => return Err(Error::InvalidSnapshot("missing or invalid parent".into())),
            };
            // A closed subtree cannot be reopened later in the input.
            while path.last().copied() != parent {
                let prev = path
                    .pop()
                    .ok_or_else(|| Error::InvalidSnapshot("invalid preorder".into()))?;
                nodes[prev].end = i;
            }
            data.tag.make_ascii_lowercase();
            data.text = data.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if data
                .attributes
                .keys()
                .any(|k| k.bytes().any(|b| b.is_ascii_uppercase()))
            {
                let attrs = std::mem::take(&mut data.attributes);
                for (name, value) in attrs {
                    if data
                        .attributes
                        .insert(name.to_ascii_lowercase(), value)
                        .is_some()
                    {
                        return Err(Error::InvalidSnapshot("duplicate HTML attribute".into()));
                    }
                }
            }
            if data.tag == "input" {
                match data
                    .attributes
                    .get("type")
                    .map(|v| v.to_ascii_lowercase())
                    .as_deref()
                {
                    Some("password" | "file") => {
                        data.value = None;
                        data.attributes.remove("value");
                    }
                    Some("hidden") => data.visible = false,
                    _ => {}
                }
            }
            let ordinal = parent.map_or(1, |p| {
                nodes[p].children.push(i);
                nodes[p].children.len()
            });
            let count = positions.entry((parent, data.tag.clone())).or_insert(0);
            *count += 1;
            index.insert(data.id.clone(), i);
            path.push(i);
            nodes.push(Node {
                data,
                parent,
                ordinal,
                of_type: *count,
                children: vec![],
                end: i + 1,
            });
        }
        let end = nodes.len();
        for i in path {
            nodes[i].end = end;
        }
        Ok(Self {
            nodes,
            index,
            bytes: input.len(),
        })
    }

    /// One line per node, sorted HTML attributes and no transient live handles.
    pub fn to_json(&self) -> String {
        use std::fmt::Write;
        let mut output = format!(
            "{{\n  \"version\": {SNAPSHOT_VERSION},\n  \"root\": {},\n  \"nodes\": [\n",
            serde_json::json!(self.root().identity())
        );
        for (n, node) in self.nodes.iter().enumerate() {
            if n > 0 {
                output.push_str(",\n");
            }
            write!(
                output,
                "    {}",
                serde_json::to_string(&node.data).expect("serializable record")
            )
            .unwrap();
        }
        output.push_str("\n  ]\n}\n");
        output
    }
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<()> {
        std::fs::write(path, self.to_json()).map_err(|e| Error::SnapshotIo(e.to_string()))
    }
    pub fn load(path: impl AsRef<std::path::Path>, limits: Limits) -> Result<Self> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|e| Error::SnapshotIo(e.to_string()))?;
        let mut bytes = Vec::new();
        file.take((limits.bytes as u64).saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| Error::SnapshotIo(e.to_string()))?;
        if bytes.len() > limits.bytes {
            return Err(Error::SnapshotLimit);
        }
        Self::from_json(
            std::str::from_utf8(&bytes).map_err(|e| Error::InvalidSnapshot(e.to_string()))?,
            limits,
        )
    }
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        format!("sha256:{:x}", Sha256::digest(self.to_json().as_bytes()))
    }
    pub fn root(&self) -> ElementView<'_> {
        self.view(0)
    }
    pub fn get(&self, id: &str) -> Option<ElementView<'_>> {
        self.index.get(id).map(|&i| self.view(i))
    }
    /// Resolve an identity while retaining the capture root for ancestor reads.
    pub fn in_root(&self, id: &str) -> Option<ElementView<'_>> {
        self.root().related(*self.index.get(id)?)
    }
    fn view(&self, i: usize) -> ElementView<'_> {
        ElementView {
            snapshot: self,
            root: i,
            i,
            restricted: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ElementView<'a> {
    snapshot: &'a Snapshot,
    root: usize,
    pub(crate) i: usize,
    // A strategy 3b view exposes the subtree and ancestor chain only.
    restricted: Option<(usize, &'a Cell<bool>)>,
}

impl<'a> ElementView<'a> {
    fn node(self) -> &'a Node {
        &self.snapshot.nodes[self.i]
    }
    fn data(self) -> &'a Record {
        &self.node().data
    }
    pub fn identity(self) -> &'a str {
        &self.data().id
    }
    pub fn tag(self) -> Option<&'a str> {
        Some(&self.data().tag)
    }
    pub fn text(self) -> Option<&'a str> {
        Some(&self.data().text)
    }
    pub fn value(self) -> Option<&'a str> {
        self.data().value.as_deref()
    }
    pub fn bounds(self) -> Option<[f64; 4]> {
        self.data().bounds
    }
    pub fn is_visible(self) -> bool {
        self.data().visible
    }
    pub fn is_enabled(self) -> bool {
        self.data().enabled
    }
    pub fn attributes(self) -> &'a BTreeMap<String, String> {
        &self.data().attributes
    }
    pub fn attr(self, name: &str) -> Option<&'a str> {
        self.attributes().get(name).map(String::as_str)
    }
    pub fn has_class(self, name: &str) -> bool {
        self.attr("class")
            .is_some_and(|s| s.split_ascii_whitespace().any(|c| c == name))
    }

    pub(crate) fn scoped(self) -> Self {
        Self {
            root: self.i,
            ..self
        }
    }
    pub(crate) fn restrict(self, denied: &'a Cell<bool>) -> Self {
        Self {
            restricted: Some((self.i, denied)),
            ..self
        }
    }
    pub(crate) fn position(self, same_tag: bool) -> Option<usize> {
        (self.i != self.root).then(|| {
            if same_tag {
                self.node().of_type
            } else {
                self.node().ordinal
            }
        })
    }
    fn related(self, i: usize) -> Option<Self> {
        let node = &self.snapshot.nodes[i];
        if let Some((focus, denied)) = self.restricted {
            let descendant = (focus..self.snapshot.nodes[focus].end).contains(&i);
            let ancestor = (i..node.end).contains(&focus);
            if !descendant && !ancestor {
                denied.set(true);
                return None;
            }
        }
        Some(Self { i, ..self })
    }
    pub fn parent(self) -> Option<Self> {
        if self.i == self.root {
            None
        } else {
            self.related(self.node().parent?)
        }
    }
    pub fn children(self) -> impl DoubleEndedIterator<Item = Self> + 'a {
        self.node()
            .children
            .iter()
            .filter_map(move |&i| self.related(i))
    }
    pub fn ancestors(self) -> impl Iterator<Item = Self> + 'a {
        std::iter::successors(self.parent(), |p| p.parent())
    }
    pub fn descendants(self) -> impl Iterator<Item = Self> + 'a {
        (self.i + 1..self.node().end).filter_map(move |i| self.related(i))
    }
    fn peers(self) -> &'a [usize] {
        self.parent().map_or(&[], |p| p.node().children.as_slice())
    }
    pub fn siblings(self) -> impl Iterator<Item = Self> + 'a {
        self.peers()
            .iter()
            .filter(move |&&i| i != self.i)
            .filter_map(move |&i| self.related(i))
    }
    pub fn previous_siblings(self) -> impl Iterator<Item = Self> + 'a {
        let end = self.position(false).unwrap_or(1) - 1;
        self.peers()[..end]
            .iter()
            .rev()
            .filter_map(move |&i| self.related(i))
    }
    pub fn next_siblings(self) -> impl Iterator<Item = Self> + 'a {
        let start = self.position(false).unwrap_or(0);
        self.peers()[start..]
            .iter()
            .filter_map(move |&i| self.related(i))
    }
    pub fn row(self) -> Option<Self> {
        self.ancestors().find(|p| p.tag() == Some("tr"))
    }
    pub fn cells(self) -> impl Iterator<Item = Self> + 'a {
        self.children()
            .filter(move |c| self.tag() == Some("tr") && matches!(c.tag(), Some("th" | "td")))
    }
    pub(crate) fn candidates(self, include_root: bool) -> impl Iterator<Item = Self> + 'a {
        let row = self.tag() == Some("tr") && !include_root;
        let mut i = self.i + usize::from(!include_root);
        std::iter::from_fn(move || {
            while i < self.node().end {
                let e = Self { i, ..self };
                if row && matches!(e.tag(), Some("table" | "tr")) {
                    i = e.node().end;
                    continue;
                }
                i += 1;
                if e.is_visible() {
                    return Some(e);
                }
            }
            None
        })
    }
}
