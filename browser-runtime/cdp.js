// Called in an isolated world. The fixed evaluate() body is included by Rust.
function dispatch(op, data) {
    if (op === "capabilities") return {
        version:1, operations:["find","find_all","capture","explain"],
        fields:["id","parent","tag","attributes","text","value","visible","enabled","bounds"]
    };
    if (op === "title") return document.title;
    // Authoring only. Neither query requests nor element operations select this branch.
    if (op === "captureWithSource") {
        const {kind,locator,capture}=JSON.parse(data);
        const batch=evaluate(capture);
        if (batch.error) return batch;
        const matches=new Set();
        try {
            if (kind==="XPath") {
                const nodes=document.evaluate(locator,document,null,XPathResult.ORDERED_NODE_SNAPSHOT_TYPE,null);
                for (let i=0;i<nodes.snapshotLength;i++) {
                    const node=nodes.snapshotItem(i);
                    if (node.nodeType!==Node.ELEMENT_NODE)
                        return {error:"XPath expected elements, found "+node.constructor.name+" (node type "+node.nodeType+")"};
                    matches.add(node);
                }
            } else if (kind==="CSS") {
                for (const node of document.querySelectorAll(locator)) matches.add(node);
            } else return {error:"Unknown source kind"};
        } catch (e) {
            return {error:"Invalid "+kind+" locator: "+e.message};
        }
        const ids=[];
        batch.items.forEach((node,i)=>{ if (matches.has(node)) ids.push(String(i)); });
        return {json:batch.json,ids};
    }
    const state = globalThis.__prediqV1 ??= {
        generation: Array.from(crypto.getRandomValues(new Uint32Array(4))).join("-"),
        next: 0, ids: new WeakMap(), refs: new Map(),
        cleanup: new FinalizationRegistry(key => state.refs.delete(key))
    };
    function remember(node) {
        let key = state.ids.get(node);
        if (!key) {
            key = state.generation + "." + ++state.next;
            state.ids.set(node, key);
            state.refs.set(key, new WeakRef(node));
            state.cleanup.register(node, key);
        }
        return key;
    }
    // Was this identity issued by the document that is loaded now?
    if (op === "current") return data.startsWith(state.generation + ".");
    if (op === "query") {
        const delay=JSON.parse(data).wait_ms;
        if (delay) return new Promise((resolve,reject)=>{
            let timer,deadline,done=false;
            const observer=new MutationObserver(attempt);
            function finish() {
                done=true;
                observer.disconnect();
                clearInterval(timer);
                clearTimeout(deadline);
            }
            function attempt(last) {
                if (done) return;
                try {
                    const result=query();
                    if (last===true || !["NoMatch","BoundaryNotFound"].includes(result.error)) {
                        finish();
                        resolve(result);
                    }
                } catch (err) { finish(); reject(err); }
            }
            observer.observe(document,{subtree:true,childList:true,attributes:true,characterData:true});
            timer=setInterval(attempt,100);
            deadline=setTimeout(()=>attempt(true),delay);
            attempt();
        });
        return query();
        function query() {
        const result = evaluate(data);
        if (result.items) result.items = result.items.map(e => e && remember(e));
        if (result.owners) result.owners = result.owners.map(remember);
        return result;
        }
    }
    if (op === "checkClick") return globalThis.__prediqCheckClick();
    if (op === "reached") return globalThis.__prediqReached();
    if (op === "finishClick") return globalThis.__prediqFinishClick();
    const edit = ["fill","clear","framePoint"].includes(op) ? JSON.parse(data) : null;
    const node = state.refs.get(edit ? edit.id : data)?.deref();
    if (!node?.isConnected || node.ownerDocument !== document) return {error:"StaleSnapshot"};
    if (op === "node") return node;
    if (op === "text") return node.innerText ?? node.textContent ?? "";
    if (op === "read_value") return {value: ["input","textarea","select"].includes(node.localName) &&
        !["password","file"].includes(node.type) ? node.value : null};
    // Start at the deepest open target and follow slots and hosts outward.
    const receives = (x, y) => {
        let hit = document.elementFromPoint(x, y);
        while (hit?.shadowRoot) {
            const inner = hit.shadowRoot;
            // Slotted text reports its host, above the element that renders it.
            const next = inner.elementsFromPoint(x, y).find(e => e !== hit);
            if (!inner.contains(next) && !hit.contains(next)) break;
            hit = next;
        }
        for (let e = hit; e; e = e.assignedSlot ?? e.parentElement ?? e.getRootNode().host)
            if (e === node) return true;
        return false;
    };
    if (op === "framePoint") {
        // Map a point in the child document to this one and check it is not covered.
        if (blocked(node)) return {error:"Disabled"};
        const rect = node.getBoundingClientRect();
        if (!rect.width || !rect.height) return {error:"NotVisible"};
        const style = getComputedStyle(node);
        const left = node.clientLeft + parseFloat(style.paddingLeft);
        const top = node.clientTop + parseFloat(style.paddingTop);
        const x = rect.left + (left + edit.x) * rect.width / node.offsetWidth;
        const y = rect.top + (top + edit.y) * rect.height / node.offsetHeight;
        return receives(x, y) ? {x,y} : {error:"ClickIntercepted"};
    }
    if (op !== "click") return editControl(node, op, edit);
    const disabled = () => blocked(node);
    if (disabled()) return {error:"Disabled"};
    node.scrollIntoView({block:"center",inline:"center",behavior:"instant"});
    if (!node.getClientRects().length || getComputedStyle(node).visibility !== "visible")
        return {error:"NotVisible"};
    if (op === "click") {
        if (!(node instanceof HTMLElement)) return {error:"UnsupportedCapability"};
        const rect = node.getBoundingClientRect();
        const x = (Math.max(0,rect.left) + Math.min(innerWidth,rect.right)) / 2;
        const y = (Math.max(0,rect.top) + Math.min(innerHeight,rect.bottom)) / 2;
        const hit = () => receives(x, y);
        if (!hit()) return {error:"ClickIntercepted"};
        // Focus may synchronously replace, disable, move or cover the target.
        HTMLElement.prototype.focus.call(node,{preventScroll:true});
        const live = () => node.isConnected && node.ownerDocument === document &&
            state.refs.get(data)?.deref() === node;
        if (!live()) return {error:"StaleSnapshot"};
        if (disabled()) return {error:"Disabled"};
        if (!hit()) return {error:"StaleSnapshot"};
        globalThis.__prediqArm(node, () => live() && !disabled() && hit());
        return {x,y};
    }

}
