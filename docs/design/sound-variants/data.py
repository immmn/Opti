# data.py — кольори, знаки очей, значки, пресети й тексти з програми в data.js; запускати з кореня репозиторію
import json, os, re
H = os.path.dirname(os.path.abspath(__file__)); nav = open(H+'/../nav-variants/data.js', encoding='utf-8').read(); sets = re.search(r'const SETS=(\{.*\});\nconst IC', nav, re.S)[1]
L = json.load(open('data/locales/uk.json', encoding='utf-8')); P = json.load(open('data/presets.json', encoding='utf-8'))
ic = {n: re.search(r'<svg[^>]*>(.*)</svg>', open(f'crates/opti-app/ui/icons/{n}.svg', encoding='utf-8').read(), re.S)[1].strip().replace('\n', '') for n in 'home sliders gamepad trash cpu power heart package settings sun moon search star star-fill import export plus minus x chevron-left chevron-right mic grip edit check'.split()}
K = dict(low_shelf='ls', high_shelf='hs', peak='pk', high_pass='hp', low_pass='lp', notch='no'); pre = [dict(id=p['id'], cat=p['category'], n=L[f"preset.{p['id']}.name"], d=L[f"preset.{p['id']}.desc"], gain=p.get('gain', 0), f=[[K[f['kind']], f['fc'], f.get('gain', 0), f['q']] for f in p['filters']]) for p in P]
open(H+'/data.js', 'w', encoding='utf-8', newline='\n').write(f'// Зібрано data.py із програми\nconst SETS={sets};\nconst IC={json.dumps(ic)};\nconst PRE={json.dumps(pre, ensure_ascii=False)};\n'); print(len(pre), len(ic))
