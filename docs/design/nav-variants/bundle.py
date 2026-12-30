# bundle.py <файл> — увесь макет одним HTML, з картинками всередині
import sys, os, base64, json, glob, re
H = os.path.dirname(os.path.abspath(__file__)); R = lambda n: open(f'{H}/{n}', encoding='utf-8').read()
img = {'img/'+os.path.basename(f): 'data:image/webp;base64,'+base64.b64encode(open(f, 'rb').read()).decode() for f in glob.glob(H+'/img/*.webp')}
js = R('app.js'); n = 0
for a, b in (('i.src = src;', 'i.src = IMG[src] || src;'), ("`url(img/cap${white ? 'w' : 'k'}.webp)`", "`url(${IMG[`img/cap${white ? 'w' : 'k'}.webp`]})`"), ("src=\"img/base${st.own ? 'w' : 'k'}.webp\"", "src=\"${IMG[`img/base${st.own ? 'w' : 'k'}.webp`]}\"")):
    assert js.count(a) == 1, a; js = js.replace(a, b)
h = R('index.html').replace('<link rel="stylesheet" href="style.css">', f'<style>{R("style.css")}</style>').replace('<script src="data.js"></script>', f'<script>const IMG={json.dumps(img)};\n{R("data.js")}</script>').replace('<script src="app.js"></script>', f'<script>{js}</script>')
open(sys.argv[1], 'w', encoding='utf-8', newline='\n').write(h); print(round(len(h)/1e6, 1), 'МБ')
