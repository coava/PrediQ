const price = document.querySelector('#price');
const rows = document.querySelectorAll('tbody tr');
const result = document.querySelector('output');
const more = document.querySelector('#more');
function render() {
    const both = price.textContent === '$300.00';
    rows[1].classList.toggle('chosen', !both);
    result.classList.toggle('error', both);
    result.textContent = both ? 'AmbiguousMatch · 2 rows above $200. Lookup stopped.' : 'One qualifying row · $250.00';
    more.textContent = both ? 'Restore $40' : 'Change $40 to $300';
}
more.onclick = () => {
    price.textContent = price.textContent === '$40.00' ? '$300.00' : '$40.00';
    render();
};
document.querySelector('#swap').onclick = () => {
    for (const row of document.querySelectorAll('tr')) row.prepend(row.cells[1]);
};
render();
document.querySelector('.controls').hidden = false;
