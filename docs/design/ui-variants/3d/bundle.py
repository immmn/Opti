# Складає денні шари в один файл для програми: довжина заголовка (u32), заголовок JSON, самі WebP підряд.
# py -3.12 3d/bundle.py D:/opti-3d/webp D:/opti-3d/sprites.js ../../../crates/opti-app/assets/pc/day.bin
import json, re, struct, sys
webp, js, out = sys.argv[1:]
text = open(js, encoding='utf-8').read()
read = lambda n: json.loads(re.search(r'const ' + n + r' = (.*?);\n', text).group(1))
sprites, lanes = read('SPR'), read('LANES')
layers, blob = {}, b''
for n, box in sprites.items():
    if n.startswith('n_'): continue
    data = open(f'{webp}/{n}.webp', 'rb').read()
    layers[n] = box + [len(blob), len(data)]
    blob += data
head = json.dumps({'layers': layers, 'lanes': lanes}, separators=(',', ':')).encode()
open(out, 'wb').write(struct.pack('<I', len(head)) + head + blob)
print(len(layers), 'шарів,', (len(head) + len(blob)) // 1024, 'КБ')
