(() => {
    // The SDK inserts the evaluator once. Selector bodies carry query data only.
    function evaluate() {
        /* PREDIQ_EVALUATOR */
    }
    function queryAll(root, body) {
        if (root !== document)
            throw new Error("PrediQ UnsupportedCapability: use a page and within() for scoped locators");
        const bytes = atob(body.replace(/-/g, "+").replace(/_/g, "/"));
        const wire = new TextDecoder("utf-8", {fatal:true}).decode(
            Uint8Array.from(bytes, c => c.charCodeAt(0)));
        const result = evaluate(wire);
        // A missing scope or target can appear on the next Playwright retry.
        // Ambiguity must never look like a missing or unique match.
        // Components can attach their shadow root late, so keep waiting for it too.
        if (result.error === "NoMatch" || result.error === "BoundaryNotFound") return [];
        if (result.error)
            throw new Error("PrediQ " + result.error + " at step " + (result.step ?? -1));
        return result.items;
    }
    return {queryAll, query: (root, body) => queryAll(root, body)[0] ?? null};
})()
