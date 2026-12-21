// Shared by the CDP isolated world and WebDriver.
// Inert or disabled hosts also cover the elements inside their shadow roots.
function blocked(node) {
    if (node.matches(":disabled")) return true;
    for (let e = node; e; e = e.getRootNode().host)
        if (e.closest('[inert],[aria-disabled="true" i]')) return true;
    return false;
}
function editControl(node, op, edit) {
    if (!node.isConnected || node.ownerDocument !== document) return {error:"StaleSnapshot"};
    const disabled = () => blocked(node);
    if (disabled()) return {error:"Disabled"};
    node.scrollIntoView({block:"center",inline:"center",behavior:"instant"});
    if (!node.getClientRects().length || getComputedStyle(node).visibility !== "visible")
        return {error:"NotVisible"};
    const editable = () => !node.readOnly && (node.matches("textarea") ||
        node.matches("input") && ["text","email","url","password","search","tel"].includes(node.type));
    if (!editable())
        return {error:"NotEditable"};
    node.focus();
    if (node.getRootNode().activeElement !== node || !node.isConnected) return {error:"StaleSnapshot"};
    if (edit) {
        // Focus handlers can replace a node or change its capabilities.
        if (disabled()) return {error:"Disabled"};
        if (!node.getClientRects().length || getComputedStyle(node).visibility !== "visible")
            return {error:"NotVisible"};
        if (!editable()) return {error:"NotEditable"};
        const next = op === "clear" ? "" : edit.text;
        if (node.value === next) return true;
        node.value = next;
        node.dispatchEvent(new Event("input",{bubbles:true,composed:true}));
        if (!node.isConnected || node.value !== next) return {error:"ActionOutcomeUnknown"};
        node.dispatchEvent(new Event("change",{bubbles:true}));
        if (!node.isConnected || node.value !== next) return {error:"ActionOutcomeUnknown"};
    }
    return true;
}
