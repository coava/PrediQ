const table = document.querySelector('.walkthrough table');
const price = document.querySelector('#price');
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

function render() {
    document.querySelector('#query-price').textContent = price.textContent;
    const headers = Array.from(table.tHead.rows[0].cells, cell => cell.textContent);
    const rows = Array.from(table.tBodies[0].rows);
    // The illustration has two fixed prices and a toggle, all in US dollars.
    const matches = rows.filter(row =>
        row.cells[headers.indexOf('Customer')].textContent === 'Alex Smith' &&
        Number(row.cells[headers.indexOf('Amount')].textContent.slice(1)) > 200);
    const both = matches.length === 2;
    const stopped = both && step === 'refund';
    const active = stopped ? 'scope' : step;

    for (const panel of document.querySelectorAll('#two-orders .hero .panel')) {
        const result = panel.querySelector('output');
        result.classList.toggle('error', both);
        result.textContent = both ? 'AmbiguousMatch · 2 rows above $200. Lookup stopped.' : 'One qualifying row · $250.00';
        panel.querySelector('.controls button:last-child').textContent = both ? 'Restore $40' : 'Change $40 to $300';
        for (const row of panel.querySelectorAll('tbody tr')) {
            row.classList.toggle('chosen', !both && row.sectionRowIndex === matches[0].sectionRowIndex);
        }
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
        const candidate = step === 'customer' || qualifies;
        branch.classList.toggle('candidate', candidate);
        branch.classList.toggle('warning', stopped);
        for (const cell of row.cells) {
            const action = cell.querySelector('button');
            const leaf = node(branch, 'td', action ? '' : cell.textContent);
            const target = action ? node(leaf, 'button', cell.textContent) : leaf;
            if (candidate && !stopped && headers[cell.cellIndex] ===
                {customer: 'Customer', amount: 'Amount', refund: 'Action'}[step]) {
                target.classList.add('highlight');
            }
        }
    }
    explanation.classList.toggle('error', stopped);
    explanation.textContent = {
        customer: 'Both rows match “Alex Smith”. Check the amount next.',
        amount: both ? 'Both $300 and $250 exceed $200. Two rows qualify.' : 'Only $250 exceeds $200. One row qualifies.',
        refund: both ? 'AmbiguousMatch · within(order) found two rows. The button lookup never runs.' : 'One row qualifies. find() selects Refund in the $250 order.'
    }[step];
}

for (const button of steps) {
    button.onclick = () => {
        step = button.dataset.step;
        render();
    };
}
document.querySelector('#more').onclick = document.querySelector('#query-more').onclick = () => {
    price.textContent = price.textContent === '$40.00' ? '$300.00' : '$40.00';
    render();
};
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
    const eligible = rows.filter(row => row.dataset.status === 'pending' &&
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
            : 'NoMatch · Neither pending order exceeds its limit.';
    }
}

function bindAmount(button, row, alternative, symbol, restore) {
    const original = row.dataset.amount;
    const label = button.textContent;
    button.onclick = () => {
        const changed = row.dataset.amount === original;
        row.dataset.amount = changed ? alternative : original;
        row.cells[2].firstChild.textContent = symbol + row.dataset.amount;
        button.textContent = changed ? restore : label;
        showApproval();
    };
}
bindAmount(goldToggle, gold, '301', '$', 'Restore Gold to $250');
bindAmount(silverToggle, silver, '350', '€', 'Restore Silver to €400');
showApproval();
for (const element of document.querySelectorAll('.controls, .walkthrough [hidden]')) element.hidden = false;
