// WebDriver execute/sync body. The caller supplies query data and, optionally,
// a native element as the explicit search root. CDP passes query data only.
"use strict";
const request = JSON.parse(arguments[0]);
const boundary = arguments[1] ?? null;
if (request.version !== 1 && !(request.version === 2 && request.select)) return {error: "ProtocolMismatch"};
if (boundary && (!boundary.isConnected || boundary.ownerDocument !== document)) return {error:"StaleScope"};
const normalize = s => s.replace(/[\p{White_Space}]+/gu, " ").trim();
// An entered shadow root is the parent of its top-level elements. It has no
// attributes, text or box, so it can never be a result.
const SHADOW = "#shadow-root";
const fragment = e => e.nodeType === 11;
const tag = e => e.localName ?? SHADOW;
const text = e => fragment(e) ? "" : normalize(e.innerText ?? e.textContent ?? "");
const protectedInput = e => tag(e) === "input" && ["password", "file"].includes(e.type);
const value = e => !protectedInput(e) && ["input","textarea","select"].includes(tag(e)) ? e.value : null;
const visible = e => !fragment(e) && e.getClientRects().length > 0 &&
    !["hidden","collapse"].includes(getComputedStyle(e).visibility);
const enabled = e => !fragment(e) && !e.matches(":disabled");
const attribute = (e, name) => fragment(e) ? null : e.getAttribute(name);

const capturing = request.operation === "capture";
if (capturing && !request.scopes?.length) return capture(boundary
    ? [boundary,...boundary.querySelectorAll("*")] : Array.from(document.querySelectorAll("*")));
function capture(elements, included) {
    if (elements.length > 100000) return {error:"SnapshotLimit"};
    const ids = new Map(elements.map((e,i) => [e, String(i)]));
    const records = [];
    let size = 2;
    for (const e of elements) {
        // Empty boundary records make attempts to read outside a view detectable.
        if (included && !included.has(e)) {
            records.push(JSON.stringify({id:ids.get(e),parent:ids.get(e.parentNode),tag:tag(e)}));
            continue;
        }
        const r = fragment(e) ? {x:0,y:0,width:0,height:0} : e.getBoundingClientRect();
        const attributes = Object.fromEntries(Array.from(e.attributes ?? [])
            .filter(a => !(protectedInput(e) && a.name === "value"))
            .map(a => [a.name,a.value]));
        const record = JSON.stringify({
            id:ids.get(e), parent:ids.get(e.parentNode), tag:tag(e), attributes,
            text:text(e), value:value(e), visible:visible(e), enabled:enabled(e),
            bounds:[r.x,r.y,r.width,r.height]
        });
        size += record.length + 1;
        if (size > 33554432) return {error:"SnapshotLimit"};
        records.push(record);
    }
    const json = "[" + records.join(",") + "]";
    if (new TextEncoder().encode(json).length > 33554432) return {error:"SnapshotLimit"};
    return {json, items:elements.map(live)};
}

// A transport may not be able to return a shadow root as an element.
function live(e) { return fragment(e) ? null : e; }

let root = boundary ?? document.documentElement;
const parent = e => e === root ? null : e.parentElement ?? (e.parentNode === root ? root : null);
function* related(e, relation) {
    const p = parent(e);
    switch (relation) {
        case "parent": if (p) yield p; return;
        case "children": yield* e.children; return;
        case "descendants": yield* e.querySelectorAll("*"); return;
        case "ancestors": case "row":
            for (let a=p; a; a=parent(a)) {
                if (relation === "ancestors") yield a;
                else if (tag(a) === "tr") { yield a; return; }
            }
            return;
        case "cells":
            if (tag(e) === "tr") for (const c of e.children) if (["th","td"].includes(tag(c))) yield c;
            return;
        case "siblings": if (p) for (const c of p.children) if (c !== e) yield c; return;
        case "previous_siblings": case "first_after":
            if (p) for (let s=e.previousElementSibling; s; s=s.previousElementSibling) {
                yield s;
                if (relation === "first_after" && tag(e) === tag(s)) return;
            }
            return;
        case "next_siblings":
            if (p) for (let s=e.nextElementSibling; s; s=s.nextElementSibling) yield s;
            return;
        default: throw Error("Unsupported relation");
    }
}
function read(e, f) {
    switch (f.field) {
        case "tag": return tag(e);
        case "text": return text(e);
        case "value": return value(e);
        case "name": return attribute(e,"aria-label") ?? text(e);
        case "enabled": return enabled(e);
        case "visible": return visible(e);
        case "attr": return protectedInput(e) && f.name.toLowerCase() === "value" ? null : attribute(e,f.name);
        case "child_index": case "type_index": {
            if (!parent(e)) return null;
            let n = 1;
            for (const s of related(e,"previous_siblings"))
                if (f.field === "child_index" || tag(s) === tag(e)) ++n;
            return n;
        }
        default: throw Error("Unsupported field");
    }
}
function test(e,q) {
    switch (q.op) {
        case "eq": return read(e,q.left) === (q.right.value ?? null);
        case "contains": return read(e,q.left)?.includes(q.value) ?? false;
        case "starts_with": return read(e,q.left)?.startsWith(q.value) ?? false;
        case "has_class": return !fragment(e) && e.classList.contains(q.value);
        case "and": return q.args.every(a => test(e,a));
        case "or": return q.args.some(a => test(e,a));
        case "not": return !test(e,q.arg);
        case "any": case "all":
            for (const r of related(e,q.relation)) if (test(r,q.predicate) === (q.op === "any")) return q.op === "any";
            return q.op === "all";
        default: throw Error("Unsupported operation");
    }
}
// Narrow the scan only when the tag is mandatory for every matching branch.
function requiredTag(q) {
    if (q.op === "eq" && q.left.field === "tag" && q.right.type === "string") return q.right.value;
    if (q.op === "and") {
        for (const child of q.args) {
            const name = requiredTag(child);
            if (name) return name;
        }
    }
}
// CSS narrows the candidate set only. Recheck every predicate, including
// case-sensitive comparisons, duplicate IDs and visibility, on the actual node.
// includeSelf adds an explicit root, which precedes its descendants in order.
function scan(scope,q,plan,includeSelf=false) {
    const collect=(nodes,self)=>includeSelf && self ? [scope,...nodes] : nodes;
    let name="", selector="";
    const filters=[];
    for (const path of plan?.paths ?? []) {
        const part=path.reduce((node,i)=>node.args[i],q);
        const v=part.op==="eq" ? part.right.value : part.value;
        if (v.includes("\0")) continue;
        if (part.left?.field==="tag") {
            if (/^[a-z][a-z0-9-]*$/.test(v)) name=v;
        } else if (part.op==="has_class") {
            if (!v || /[\t\n\f\r ]/.test(v)) continue;
            selector+="."+CSS.escape(v);
            filters.push("class");
        } else {
            const attr=part.left.name;
            if (!/^[a-z_][a-z0-9_-]*$/.test(attr)) continue;
            const op={eq:"=",contains:"*=",starts_with:"^="}[part.op];
            if (!v && op!=="=") continue;
            selector+="["+attr+op+'"'+CSS.escape(v)+'"]';
            filters.push(attr==="id" && op==="=" ? "id" : "attribute");
        }
    }
    if (name) filters.unshift("tag");
    if (selector || name) {
        try {
            const css=name+selector;
            return {nodes:collect(scope.querySelectorAll(css),includeSelf && scope.matches(css)), filters};
        }
        catch { /* unsupported CSS must widen the scan */ }
    }
    const fallback=requiredTag(q);
    return {nodes:collect(fragment(scope) ? scope.querySelectorAll(fallback ? CSS.escape(fallback) : "*")
            : scope.getElementsByTagName(fallback || "*"),!fallback || tag(scope)===fallback),
        filters:fallback?["tag"]:[]};
}
// For ASCII input, whitespace normalization and case changes preserve
// alphanumeric order. Check a necessary subsequence rather than assuming
// exact folded equality (e.g. ::first-letter may hide part of the text).
// Skip punctuation and whitespace on both sides and defer Unicode to innerText.
function containsInOrder(source,required) {
    let pos=0;
    for (let k=0;k<required.length;k++) {
        pos=source.indexOf(required[k],pos);
        if (pos===-1) return false;
        ++pos;
    }
    return true;
}
function impossible(node,required) {
    const source=node.textContent;
    return !/[^\x00-\x7f]/.test(source) && !containsInOrder(source.toLowerCase(),required);
}
// Only for a mandatory direct-cell text equality. Disjoint rows let us
// scan surviving subtrees once each in document order. Scoped roots and
// explain use the full scan to preserve boundaries and candidate counts.
function sparseRows(q,plan,expected) {
    if (!expected || /[^\x00-\x7f]/.test(expected) || document.querySelector("tr tr")) return;
    const required=expected.toLowerCase().replace(/[^a-z0-9]/g,"");
    if (!required) return;
    // Only allow ordinary markup that cannot host a shadow root. This
    // excludes even span (closed roots are invisible), plus custom elements,
    // slots, value-bearing controls, SVG and MathML. Chrome innerText ignores
    // generated content and image alt text. Batch the checks per attempt.
    const unsafe=":not(td,th,button,b,i,em,strong,small,br,wbr,img,a,code,mark,sub,sup)";
    const excluded=document.querySelectorAll("tr "+unsafe);
    const uncertain=new Set();
    for (let i=0;i<excluded.length;i++) {
        let node=excluded.item(i).parentElement;
        while (node && tag(node)!=="tr") {
            if (tag(node)==="td" || tag(node)==="th") uncertain.add(node);
            node=node.parentElement;
        }
        if (node) uncertain.add(node);
    }
    const rows=document.querySelectorAll("tr");
    const possible=[];
    for (let j=0,n=rows.length;j<n;++j) {
        const row=rows.item(j);
        const safe=!uncertain.has(row);
        // Each cell's textContent is a substring of the row's. A failed
        // subsequence test therefore rejects every safe cell at once.
        if (safe && impossible(row,required)) continue;
        for (let c=row.firstElementChild;c;c=c.nextElementSibling) {
            if (tag(c)!=="td" && tag(c)!=="th") continue;
            if ((safe || !uncertain.has(c)) && impossible(c,required)) continue;
            if (!matchesCell(c,expected)) continue;
            possible.push(row);
            // Limit local selectors only. The full scan gives the same results.
            if (possible.length>64) return;
            break;
        }
    }
    const nodes=[];
    for (const row of possible) for (const e of scan(row,q,plan).nodes) nodes.push(e);
    return {nodes};
}
function matchesCell(c,expected) {
    const raw=c.innerText ?? c.textContent ?? "";
    return raw===expected || ((!expected || raw.includes(expected[0])) &&
        /[\p{White_Space}\uFEFF]/u.test(raw) && normalize(raw)===expected);
}
// Evaluate a necessary row condition once per nearest row. The original
// predicate still checks scope boundaries, ownership and every other clause.
function rowFilter(expected) {
    let lastRow, lastResult;
    return e=>{
        let row=e.parentElement;
        while (row && tag(row)!=="tr") row=row.parentElement;
        if (!row) return false;
        if (lastRow===row) return lastResult;
        let match=false;
        for (let c=row.firstElementChild;c;c=c.nextElementSibling) {
            if (tag(c)!=="td" && tag(c)!=="th") continue;
            if (matchesCell(c,expected)) { match=true; break; }
        }
        lastRow=row;
        lastResult=match;
        return match;
    };
}
const owners = [];
const explain = request.operation === "explain";
const steps = [];
const started = performance.now();
function report(code, json) {
    const elapsed = performance.now()-started;
    const result = {version:1,code,backend:"dom",steps,browser_requests:1,
        browser_ms:elapsed,elapsed_ms:elapsed,snapshot_bytes:0};
    if (json !== undefined) {
        result.snapshot_bytes=new TextEncoder().encode(json).length;
        // Private capture for the local callback. SDKs strip this before export.
        result.json=json;
    }
    if (request.select) {
        result.version=2;
        result.output_shape=request.select.kind;
        result.rows_projected=steps.at(-1)?.step.kind==="terminal" ? steps.at(-1).matches : 0;
        result.host_transforms=0;
    }
    return result;
}
for (const [i,q] of [...request.scopes,...(capturing ? [] : [request.predicate])].entries()) {
    const terminal = i === request.scopes.length;
    if (q.op === "enter") {
        // Chrome sessions enter frames in the transport, one document at a time.
        if (q.boundary !== "shadow") return {error:"UnsupportedCapability",step:i};
        const inner = root.shadowRoot;
        if (explain) {
            steps.push({step:{kind:"scope",index:i},strategy:"boundary",boundary:"shadow",
                candidates:1,matches:inner?1:0,callbacks:[]});
            if (!inner) return report("BoundaryNotFound");
        }
        if (!inner) return {error:"BoundaryNotFound",step:i};
        root = inner;
        continue;
    }
    const hosting = request.scopes[i+1]?.boundary === "shadow";
    const items = [];
    const plan=request.plan?.steps[i];
    const expected=plan?.row_text?.slice(1).split("/").reduce((node,k)=>node[k],q).right.value;
    const initial=i===0;
    const includeSelf=initial && boundary!==null;
    const scope=initial ? boundary ?? document : root;
    const sparse=initial && !boundary && !explain && expected!==undefined ? sparseRows(q,plan,expected) : null;
    const {nodes:candidates,filters}=sparse ?? scan(scope,q,plan,includeSelf);
    const stepStarted=performance.now();
    const acceptsRow=sparse || expected===undefined ? null : rowFilter(expected);
    let rowRejected=0;
    const examples=[];
    let typedMatches=0;
    for (const e of candidates) {
        if (i && tag(root) === "tr" && (e.closest("tr") !== root || e.closest("table") !== root.closest("table"))) continue;
        if (acceptsRow && !acceptsRow(e)) { ++rowRejected; continue; }
        if (test(e,q)) {
            ++typedMatches;
            // A display:contents host has no box of its own.
            if (visible(e) || hosting && getComputedStyle(e).display === "contents") {
                items.push(e);
                if (explain && !request.select && !request.views && !request.reads && examples.length<3)
                    examples.push({ordinal:items.length,child_count:e.childElementCount});
            }
        }
        if (terminal && (request.reads || request.select) && items.length > 100000) return {error:"SnapshotLimit"};
        if (!explain && items.length === 2 && (!terminal || request.operation === "find"))
            return {error:"AmbiguousMatch",step:i};
    }
    if (explain) {
        steps.push({step: terminal ? {kind:"terminal"} : {kind:"scope",index:i},
            strategy:"browser_predicate", scan:filters.includes("id")?"id":filters.at(-1) ?? "all",
            row_prefilter:!!acceptsRow, row_rejected:rowRejected,
            filters, cache_hit:request.plan?.hit ?? false, residual:plan?.residual ?? [],
            rejected:filters.length?[]:["NoSafeNativeFilter"],
            scope_size:scope.querySelectorAll("*").length+(includeSelf?1:0),
            candidates:candidates.length, typed_matches:typedMatches, matches:items.length,
            examples, callbacks:[], elapsed_ms:performance.now()-stepStarted});
        if (terminal ? !(request.views || request.reads || request.select) : items.length !== 1) {
            const code = !items.length ? "NoMatch" : items.length === 1 ? "Matched" :
                terminal ? "MultipleMatches" : "AmbiguousMatch";
            return report(code);
        }
    }
    if (!items.length && (!terminal || request.operation === "find")) return {error:"NoMatch",step:i};
    if (terminal && request.select) {
        const {kind,source,fields}=request.select;
        const rows=[];
        const encoder=new TextEncoder();
        let bytes=2;
        for (const e of items) {
            const values=new Map();
            function field(f) {
                const key=f.field==="attr" ? "attr:"+f.name : f.field;
                if (!values.has(key)) values.set(key,read(e,f));
                return values.get(key);
            }
            // JS objects enumerate integer-like aliases first. Encode each
            // pair directly in descriptor order, including numeric aliases.
            const row=kind==="scalar" ? JSON.stringify(field(source)) :
                "{" + fields.map(f=>JSON.stringify(f.key)+":"+JSON.stringify(field(f.source))).join(",") + "}";
            bytes+=encoder.encode(row).length+(rows.length?1:0);
            if (bytes>33554432) return {error:"SnapshotLimit"};
            rows.push(row);
        }
        if (explain) {
            const result=report(!items.length?"NoMatch":items.length===1?"Matched":"MultipleMatches");
            result.output_bytes=bytes;
            return result;
        }
        return {items:[],json:"["+rows.join(",")+"]",snapshot_bytes:bytes,browser_ms:performance.now()-started};
    }
    if (terminal && request.views) {
        const included=new Set();
        for (const e of items) {
            if (included.has(e)) continue;
            included.add(e);
            for (let a=parent(e); a && !included.has(a); a=parent(a)) included.add(a);
            for (const child of e.querySelectorAll("*")) included.add(child);
            if (included.size>100000) return {error:"SnapshotLimit"};
        }
        const ordered=new Set(included);
        for (const e of included) {
            if (!parent(e)) continue;
            if (e.previousElementSibling) ordered.add(e.previousElementSibling);
            if (e.nextElementSibling) ordered.add(e.nextElementSibling);
        }
        const nodes=[...ordered].sort((a,b)=>a===b?0:a.compareDocumentPosition(b)&4?-1:1);
        const batch=capture(nodes,included);
        if (batch.error) return batch;
        const index=new Map(nodes.map((e,i)=>[e,i]));
        const json='{"targets":'+JSON.stringify(items.map(e=>index.get(e)))+',"nodes":'+batch.json+'}';
        if (new TextEncoder().encode(json).length>33554432) return {error:"SnapshotLimit"};
        return explain ? report("PendingCallback",json) : {items:nodes.map(live),owners,json};
    }
    if (terminal && request.reads) {
        // Positional arrays preserve null, empty strings and exact declared order.
        const rows = [];
        let bytes = 2;
        const encoder = new TextEncoder();
        for (const e of items) {
            const row = JSON.stringify(request.reads.map(f => read(e,f)));
            bytes += encoder.encode(row).length + (rows.length ? 1 : 0);
            if (bytes > 33554432) return {error:"SnapshotLimit"};
            rows.push(row);
        }
        const json="[" + rows.join(",") + "]";
        return explain ? report("PendingCallback",json) : {items, owners, json};
    }
    if (terminal) return {items,browser_ms:performance.now()-started};
    root = items[0];
    owners.push(root);
}
// Only a capture that enters a boundary reaches the end of its scopes.
const entered = capture([root,...root.querySelectorAll("*")]);
// The root itself is not a returnable element. Its hosts carry its identity.
return entered.error ? entered : {...entered, owners};
