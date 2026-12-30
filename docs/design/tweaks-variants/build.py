# build.py [тека raw] — дані макета «Оптимізації»: тексти з data/locales/uk.json, прапорці з catalog.rs, кольори очей з
# data/themes.json і backdrop.rs → data.js; якщо дано теку raw (намальоване програмою), ще й картинки в img/
import json,re,os,sys,glob
R=os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../..'); rd=lambda p:open(os.path.join(R,p),encoding='utf-8').read()
uk=json.loads(rd('data/locales/uk.json')); s=rd('crates/opti-core/src/tweaks/catalog.rs'); s=s[s.index('pub const TWEAKS'):]; prof=s[s.index('PROFILES'):]
PART=dict(cpu='power_plan game_mode menu_delay animations',ram='widgets svc_rare diagtrack svc_xbox svc_print svc_bluetooth svc_biometric',gpu='windowed_opt game_dvr gpu_scheduling transparency',
 nvme='startup_delay hibernation delivery_opt',board='no_ducking sticky_keys mouse_accel',win='wu_no_reboot wu_no_drivers ads ad_id web_search recall copilot show_ext classic_menu dark_mode')
items,d,cur=[],0,''
for ch in s[s.index('= &[')+4:]:
    d+=(ch in '([{')-(ch in ')]}')
    if d<0: break
    if ch==',' and d==0: items.append(cur); cur=''
    else: cur+=ch
T={}
for i in items:
    m=re.search(r't\(\s*"(\w+)"',i)
    if m: n=re.search(r'Note::(\w+)',i); T[m[1]]=dict(rec='rec(' in i or 'NotOnBattery' in i,admin='admin(' in i,note=n[1].lower() if n else '')
assert sorted(T)==sorted(' '.join(PART.values()).split())
tw=[dict(id=k,part=p,n=uk[f'tweak.{k}.name'],d=uk[f'tweak.{k}.desc'],**T[k]) for p,l in PART.items() for k in l.split()]
pr=[]
for k in ('gaming','work','laptop','max'):
    b=prof[prof.index(f'id: "{k}"'):]; b=b[:b.index('off: &[')+200]; on=re.search(r'on: Some\(&\[(.*?)\]\)',b,re.S); off=re.search(r'off: &\[(.*?)\]',b,re.S)
    pr.append(dict(id=k,n=uk[f'profile.{k}.name'],d=uk[f'profile.{k}.desc'],on=re.findall(r'"(\w+)"',on[1]) if k!='max' else None,off=re.findall(r'"(\w+)"',off[1])))
air=rd('crates/opti-app/src/backdrop.rs'); air=air[air.index('const AIRS'):]; th=json.loads(rd('data/themes.json')); eyes=[]
for k in th:
    b=air[air.index(f'id: "{k}"'):]; h=re.findall(r'0x([0-9a-f]{6})',b)[:17]   # день 7, ніч 7, акцент 2, тінь
    eyes.append(dict(id=k,n=uk[f'appearance.eye.{k}'],light=dict(sky=h[:7],accent=h[14],p=th[k]['light']),dark=dict(sky=h[7:14],accent=h[15],p=th[k]['dark'])))
notes={k:uk['note.'+k] for k in('logoff','explorer','reboot')}
open(os.path.join(R,'docs/design/tweaks-variants/data.js'),'w',encoding='utf-8',newline='\n').write('// Зроблено build.py із даних програми\nconst TW='+json.dumps(tw,ensure_ascii=False)+';\nconst PROF='+json.dumps(pr,ensure_ascii=False)+';\nconst EYES='+json.dumps(eyes)+';\nconst NOTES='+json.dumps(notes,ensure_ascii=False)+';\n')
if len(sys.argv)>1:
    from PIL import Image
    out=os.path.join(R,'docs/design/tweaks-variants/img'); os.makedirs(out,exist_ok=True)
    for f in glob.glob(sys.argv[1]+'/*.raw'):
        n,wh=os.path.basename(f)[:-4].rsplit('_',1); w,h=map(int,wh.split('x')); im=Image.frombuffer('RGBa',(w,h),open(f,'rb').read(),'raw','RGBa',0,1).convert('RGBA')
        im.save(f'{out}/{n}.webp',quality=82,alpha_quality=88,method=5)
        if n.startswith('p-'): im.resize((168,round(h*168/w)),Image.LANCZOS).save(f'{out}/s{n[1:]}.webp',quality=88,method=5)   # дрібна копія для списків
