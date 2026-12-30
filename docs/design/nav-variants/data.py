# data.py — кольори наборів, світло деталей і знаки очей із програми в data.js; запускати з кореня репозиторію
import json, re, os
H = os.path.dirname(os.path.abspath(__file__)); th = json.load(open('data/themes.json', encoding='utf-8'))
back = open('crates/opti-app/src/backdrop.rs', encoding='utf-8').read(); air = re.findall(r'accent: \[0x(\w+), 0x(\w+)\]', back)
sky = [re.findall(r'rgb\(0x(\w+)\)', b)[:14] for b in back.split('const AIRS')[1].split('    Air {')[1:]]
src = open('crates/opti-core/src/pclook.rs', encoding='utf-8').read(); lit = {i: [a, b] for i, a, b in re.findall(r'"(\w+)" => (?:\{\s*let mut look = )?lit\(0x(\w+), 0x(\w+)\)', src)}; lit['opti'] = ['38e6ff', 'ff3cc0']
N = dict(opti='Opti', flower='Жар-квіт', tide='Приплив', dawn='Світанок', eclipse='Затемнення', wings='Крила', shutter='Діафрагма'); K = ('text', 'text-2', 'bg-text', 'bg-text-2', 'card', 'invert', 'invert-text', 'bg')
out = {}
for (i, t), (l, d), c in zip(th.items(), air, sky):
    out[i] = dict(n=N[i], sky=[c[:7], c[7:]], lit=['#'+c for c in lit[i]], light={k: t['light'][k] for k in K} | {'on': '#'+l}, dark={k: t['dark'][k] for k in K} | {'on': '#'+d})
    f = f'crates/opti-app/src/eyes/{i}.txt'
    if os.path.exists(f):
        s = open(f, encoding='utf-8').read().split('sign ')[1].splitlines(); out[i]['eye'] = dict(c=s[0].split()[0], g=s[0].split()[1], m=s[1], w=s[2], t=s[5])
ic = {n: re.search(r'<svg[^>]*>(.*)</svg>', open(f'crates/opti-app/ui/icons/{n}.svg', encoding='utf-8').read(), re.S)[1].strip().replace('\n', '') for n in 'home sliders gamepad trash cpu power heart package settings sun moon'.split()}
open(H+'/data.js', 'w', encoding='utf-8', newline='\n').write('// Зібрано data.py із програми\nconst SETS='+json.dumps(out, ensure_ascii=False)+';\nconst IC='+json.dumps(ic)+';\n')
print({k: (v['lit'], 'eye' in v) for k, v in out.items()})
