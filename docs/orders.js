const table = document.querySelector('.walkthrough table');
const original = [40, 250];
const alternatives = [300, 150];
const amounts = [...original];
const amountButtons = document.querySelectorAll('#two-orders [data-amount-index]');
const steps = document.querySelectorAll('[data-step]');
const tree = document.querySelector('#tree');
const explanation = document.querySelector('#step-result');
let step = 'refund';

function node(parent, tag, value = '') {
    const item = document.createElement('div');
    const label = document.createElement('code');
    label.textContent = '<' + tag + '>';
    item.append(label, value);
    parent.append(item);
    return item;
}

function hasRefund(row) {
    return row.querySelector('button')?.textContent === 'Refund';
}

function render() {
    const headers = Array.from(table.tHead.rows[0].cells, cell => cell.textContent);
    const rows = Array.from(table.tBodies[0].rows);
    const overLimit = row =>
        row.cells[headers.indexOf('Customer')].textContent === 'Alex Smith' &&
        amounts[row.sectionRowIndex] > 200;
    const candidates = rows.filter(overLimit);
    const matches = candidates.filter(hasRefund);
    const stopped = step === 'refund' && !matches.length;
    const active = stopped ? 'scope' : step;

    for (const panel of document.querySelectorAll('#two-orders .hero .panel')) {
        const result = panel.querySelector('output');
        const orders = Array.from(panel.querySelectorAll('tbody tr'));
        const eligible = orders.filter(overLimit).filter(hasRefund);
        const selected = eligible.length === 1 ? eligible[0] : null;
        result.classList.toggle('error', !selected);
        result.textContent = selected
            ? 'Refund found in the $' + amounts[selected.sectionRowIndex] + ' order.'
            : eligible.length ? 'AmbiguousMatch · Two orders above $200 have Refund buttons.'
            : 'NoMatch · No order above $200 has a Refund button. Final lookup skipped.';
        for (const row of panel.querySelectorAll('tbody tr')) {
            row.cells[headers.indexOf('Amount')].textContent = '$' + amounts[row.sectionRowIndex].toFixed(2);
            row.classList.toggle('chosen', row === selected);
        }
    }
    const changedIndex = amounts.findIndex((amount, i) => amount !== original[i]);
    for (const button of amountButtons) {
        const i = Number(button.dataset.amountIndex);
        button.disabled = changedIndex !== -1 && changedIndex !== i;
        button.textContent = amounts[i] === original[i]
            ? (i === 0 ? 'Change $40 to $300' : 'Lower $250 to $150')
            : 'Restore $' + original[i];
    }
    for (const button of steps) button.setAttribute('aria-pressed', button.dataset.step === step);
    for (const part of document.querySelectorAll('.walkthrough pre span')) {
        part.classList.toggle('highlight', part.id === active);
        part.classList.toggle('warning', stopped && part.id === active);
    }

    tree.replaceChildren();
    const body = node(tree, 'tbody');
    for (const row of rows) {
        const qualifies = matches.includes(row);
        const branch = node(body, 'tr');
        const candidate = step === 'customer' || (step === 'amount' ? candidates.includes(row) : qualifies);
        branch.classList.toggle('candidate', candidate);
        branch.classList.toggle('warning', stopped && candidate);
        for (const cell of row.cells) {
            const action = cell.querySelector('button');
            const leaf = node(branch, 'td', action ? '' : cell.textContent);
            const target = action ? node(leaf, 'button', cell.textContent) : leaf;
            if (candidate && !stopped && headers[cell.cellIndex] ===
                {customer: 'Customer', amount: 'Amount', presence: 'Action', refund: 'Action'}[step]) {
                target.classList.add('highlight');
            }
        }
    }
    explanation.classList.toggle('error', stopped);
    explanation.textContent = {
        customer: 'Both rows match “Alex Smith”. Check the amount next.',
        amount: candidates.length === 1 ? 'Only $' + amounts[candidates[0].sectionRowIndex] + ' exceeds $200.' :
            candidates.length ? 'Both orders exceed $200.' : 'Neither order exceeds $200.',
        presence: matches.length ? 'Only the $250 order exceeds $200 and contains Refund.' :
            candidates.length ? 'The $300 order has no Refund button.' : 'No rows passed the amount check.',
        refund: stopped ? 'NoMatch · within(order) found no eligible row. The button search never runs.' :
            'One row qualifies. find() selects Refund in the $250 order.'
    }[step];
}

for (const button of steps) {
    button.onclick = () => {
        step = button.dataset.step;
        render();
    };
}
for (const button of amountButtons) {
    button.onclick = () => {
        const i = Number(button.dataset.amountIndex);
        amounts[i] = amounts[i] === original[i] ? alternatives[i] : original[i];
        render();
    };
}
document.querySelector('#swap').onclick = document.querySelector('#query-swap').onclick = () => {
    for (const row of document.querySelectorAll('#two-orders tr')) row.prepend(row.cells[1]);
    render();
};
render();

const approval = document.querySelector('#approval');
const gold = approval.querySelector('[data-tier="Gold"]');
const silver = approval.querySelector('[data-tier="Silver"]');
const goldToggle = document.querySelector('#gold');
const silverToggle = document.querySelector('#silver');
const limits = {Gold: 300, Silver: 400, Platinum: 500};
// Tenths of a US cent per unit of the example currencies.
const rates = {USD: 1000, EUR: 1100, JPY: 7};
function dollars(row) {
    return row.dataset.amount * rates[row.dataset.currency] / 1000;
}

function showApproval() {
    const rows = Array.from(approval.querySelectorAll('tbody tr'));
    const eligible = rows.filter(row => row.dataset.status === 'pending' && hasRefund(row) &&
        dollars(row) > limits[row.dataset.tier]);
    for (const row of rows) row.classList.toggle('chosen', eligible.length === 1 && row === eligible[0]);
    const result = approval.querySelector('output');
    result.classList.toggle('error', eligible.length !== 1);
    if (eligible.length === 1) {
        const tier = eligible[0].dataset.tier;
        result.textContent = tier + ' qualifies · $' + dollars(eligible[0]) + ' exceeds $' + limits[tier] + '.';
    } else {
        result.textContent = eligible.length
            ? 'AmbiguousMatch · Gold and Silver both qualify. Lookup stopped.'
            : hasRefund(silver)
                ? 'NoMatch · Silver is worth $385. Neither pending order exceeds its limit.'
                : 'NoMatch · Silver exceeds its limit but has no Refund button.';
    }
}

const controls = approval.querySelectorAll('.controls button');
function bindChange(button, restore, update) {
    const label = button.textContent;
    let changed = false;
    button.onclick = () => {
        changed = !changed;
        for (const control of controls) control.disabled = changed && control !== button;
        button.textContent = changed ? restore : label;
        update(changed);
        showApproval();
    };
}

const silverButton = silver.querySelector('button');
bindChange(document.querySelector('#silver-action'), 'Restore Silver’s Refund button', removed => {
    silver.cells[3].replaceChildren(removed ? '—' : silverButton);
});

function bindAmount(button, row, alternative, symbol, restore) {
    const original = row.dataset.amount;
    bindChange(button, restore, changed => {
        row.dataset.amount = changed ? alternative : original;
        row.cells[2].firstChild.textContent = symbol + row.dataset.amount;
    });
}
bindAmount(goldToggle, gold, '301', '$', 'Restore Gold to $250');
bindAmount(silverToggle, silver, '350', '€', 'Restore Silver to €400');
showApproval();
for (const element of document.querySelectorAll('.controls, .walkthrough [hidden]')) element.hidden = false;
