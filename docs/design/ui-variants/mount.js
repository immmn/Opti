// Шрифти й показ варіанта в ізольованому дереві (shadow DOM), щоб стилі не змішувались.
const FONTS = ['Onest:wght@400;500;600;700', 'Golos+Text:wght@400;500;600', 'Geologica:wght@300;400;500', 'Inter:wght@400;500;600;700', 'Inter+Tight:wght@500;600;700;800', 'Manrope:wght@400;500;600;700;800', 'Rubik:wght@400;500;700;800', 'Jost:wght@400;500;600;700', 'Commissioner:wght@400;500;600;700', 'Exo+2:wght@400;500;600;700', 'Literata:opsz,wght@7..72,400;7..72,500;7..72,700', 'Nunito:wght@500;600;700;800', 'JetBrains+Mono:wght@400;500;700', 'Tektur:wght@400;500;600;700', 'Montserrat:wght@500;600;700', 'Pixelify+Sans:wght@500', 'Fira+Sans:wght@400;500;600', 'Roboto+Flex:wght@400;500;600;800'];
document.head.insertAdjacentHTML('beforeend', `<link rel="stylesheet" href="https://fonts.googleapis.com/css2?${FONTS.map(f => 'family=' + f).join('&')}&display=swap">`);

function mount(host, id, screen, onGo) {
  const root = host.shadowRoot || host.attachShadow({ mode: 'open' });
  root.innerHTML = `<style>${BASE}${V[id].css}</style>${V[id][screen]()}`;
  root.querySelector('.w').onclick = e => { // у ShadowRoot немає onclick
    const b = e.target.closest('button'); if (!b) return;
    if (b.getAttribute('role') === 'switch') b.setAttribute('aria-checked', b.getAttribute('aria-checked') !== 'true');
    if (b.dataset.go && b.dataset.go !== screen) onGo ? onGo(b.dataset.go) : mount(host, id, b.dataset.go);
  };
}
