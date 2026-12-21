// Install before page scripts so even window capture handlers run after us.
// This hook retains no element between attempts.
(() => {
    if (globalThis.__prediqArm) return;
    let active, outcome, shield;
    function capture(event) {
        // A press meant for another document must not activate anything here.
        if (shield && event.isTrusted) {
            event.preventDefault();
            event.stopImmediatePropagation();
            return;
        }
        if (!active || !event.isTrusted) return;
        const {node, valid} = active;
        if (outcome === "StaleSnapshot" || !event.composedPath().includes(node) || !valid()) {
            outcome = "StaleSnapshot";
            event.preventDefault();
            event.stopImmediatePropagation();
        }
        if (event.type === "click") {
            outcome ??= true;
            clear();
        }
    }
    for (const type of ["pointerdown","mousedown","pointerup","mouseup","click"])
        window.addEventListener(type, capture, {capture:true, passive:false});
    // Proof that the browser routes input at this point to this document.
    window.addEventListener("mousemove", event => {
        if (active && event.isTrusted && event.composedPath().includes(active.node)) active.reached = true;
    }, {capture:true, passive:true});

    function clear() {
        if (active) clearTimeout(active.timer);
        active = undefined;
    }
    globalThis.__prediqArm = (node, valid) => {
        clear();
        globalThis.__prediqShield(false);
        outcome = undefined;
        active = {node, valid, timer:setTimeout(clear, 5000)};
    };
    globalThis.__prediqShield = on => {
        clearTimeout(shield);
        shield = on ? setTimeout(() => { shield = undefined; }, 5000) : undefined;
        return true;
    };
    globalThis.__prediqCheckClick = () => {
        if (active && !outcome && active.valid()) return true;
        clear();
        return false;
    };
    globalThis.__prediqReached = () => !!active?.reached;
    globalThis.__prediqFinishClick = () => {
        clear();
        return outcome === true ? true : {error:outcome ?? "ActionOutcomeUnknown"};
    };
})();
