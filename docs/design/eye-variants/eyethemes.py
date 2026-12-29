# eyethemes.py — палітри очей у data/themes.json: усі з «Припливу» (tide) зі зміненим відтінком і своїм небом;
# друкує рядки `Air` для crates/opti-app/src/backdrop.rs
import json,math,collections,os
F=os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../../data/themes.json')
lin=lambda c: c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
enc=lambda c: 12.92*c if c<=.0031308 else 1.055*c**(1/2.4)-.055
def lab(h):
    r,g,b=[lin(int(h[i:i+2],16)/255) for i in (1,3,5)]
    l=(.4122214708*r+.5363325363*g+.0514459929*b)**(1/3); m=(.2119034982*r+.6806995451*g+.1073969566*b)**(1/3); s=(.0883024619*r+.2817188376*g+.6299787005*b)**(1/3)
    return .2104542553*l+.793617785*m-.0040720468*s, 1.9779984951*l-2.428592205*m+.4505937099*s, .0259040371*l+.7827717662*m-.808675766*s
def rgb(L,a,b):
    l=(L+.3963377774*a+.2158037573*b)**3; m=(L-.1055613458*a-.0638541728*b)**3; s=(L-.0894841775*a-1.291485548*b)**3
    return 4.0767416621*l-3.3077115913*m+.2309699292*s, -1.2684380046*l+2.6097574011*m-.3413193965*s, -.0041960863*l-.7034186147*m+1.707614701*s
def hexed(L,C,h):
    while True:
        c=rgb(L,C*math.cos(math.radians(h)),C*math.sin(math.radians(h)))
        if all(-.0005<=v<=1.0005 for v in c) or C<.001: return '#'+''.join(f'{round(255*max(0,min(1,enc(max(0,min(1,v)))))):02x}' for v in c)
        C*=.97
def turn(h,hue,k):
    if hue is None: return h
    L,a,b=lab(h); C=math.hypot(a,b)
    return h if C<.004 else hexed(L,C*k,hue)+h[7:]
#      відтінок, насиченість, акцент день/ніч, небо день: основа×3, верх×2, низ×2; небо ніч так само
# Небо має лише відтінки свого ока: вдень світлі, вночі колір ока темніє майже до чорного
E=dict(
 opti=(283,1.15,'5a49d6','a99cff','cfdafb eef0fd dfdcfb 93a4f7 dfe3fe dfe0fd a9b2f8','3b3aa8 1b1750 0a0820 5259d6 2f2a92 1c1758 080618'),
 flower=(14,1.15,'c21f3c','ff8f92','f8d0d2 fcecec f6d6d9 f0838e fbdde0 f9d5d9 ee929c','96182f 3d0a18 140308 c62a43 86152c 460c1b 0e0205'),
 tide=(None,1,'0f7ad1','5fb4ff','bfe3f7 e9f3f8 d3e8f6 74c0ee d9eefa d5ebf8 8accf0','14619f 0a2b50 04101f 1c71b8 125a98 0b3058 030b16'),
 dawn=(45,1.2,'b8480b','ffb36b','ffe6c0 fff5e8 ffe0c4 ffb85c ffeacb ffe3bd ffbf74','a94a16 451a09 170803 b8531a 9c4213 4f1f0c 100502'),
 eclipse=(297,1.25,'6a35c9','c4a2ff','d8caf8 f1ecfc e4daf9 b299ef e8dffb e3d7fa bfa8f2','4f2a9e 210f4a 0b051b 7a47dc 472590 26124f 080314'),
 wings=(168,1.1,'0a7558','62dfaf','bfebd9 ebf8f2 d2f0e4 76d3b1 d6f3e6 cdf0e1 8adbbd','0c6b50 063326 02110d 0e7858 0a6349 083a2c 010c09'),
 shutter=(270,.12,'3a3d45','d9dbe2','e2e3e7 f5f5f7 e4e5e9 bcbfc7 e8e9ed e0e1e6 b9bcc5','4d5059 212328 0b0c0e 6d717c 474a53 292b31 070809'),
)
if __name__=='__main__':
    t=json.load(open(F,encoding='utf-8'),object_pairs_hook=collections.OrderedDict); base=t['tide']; out=collections.OrderedDict(); rust=[]
    lum=lambda h: sum(q*lin(int(h[i:i+2],16)/255) for q,i in ((.2126,1),(.7152,3),(.0722,5)))
    row=lambda s: 'SkyColors {{ base: [{}], top: [{}], bottom: [{}] }}'.format(*[', '.join(f'rgb(0x{c})' for c in q) for q in (s[:3],s[3:5],s[5:])])
    for e,(hue,k,day,night,sd,sn) in E.items():
        out[e]=collections.OrderedDict()
        for mode,sky in (('light',sd.split()),('dark',sn.split())):
            p=out[e][mode]=collections.OrderedDict((n,v if not isinstance(v,str) or n in ('ok','bad','warn','knob','border') else turn(v,hue,k)) for n,v in base[mode].items())
            for n,c in (('bg',0),('bg-2',2),('wave-1',3),('wave-2',6)): p[n]='#'+sky[c]
            # тьмяний рядок просто на тлі: не менш як 4,6 до кожного кольору неба
            under=[p[n] for n in ('bg','bg-2','wave-1','wave-2')]
            ratio=lambda h: min((max(lum(h),lum(u))+.05)/(min(lum(h),lum(u))+.05) for u in under)
            for n in ('bg-text-2','bg-text-3'):
                step=-.01 if lum(p[n])<.3 else .01
                for _ in range(100):
                    if ratio(p[n])>=4.6: break
                    L,a,b=lab(p[n]); p[n]=hexed(L+step,math.hypot(a,b),math.degrees(math.atan2(b,a)))
        rust.append(f'    Air {{ id: "{e}", day: {row(sd.split())}, night: {row(sn.split())}, accent: [0x{day}, 0x{night}], shade: rgb(0x{turn("#1b4568",hue,k)[1:]}) }},')
    open(F,'w',encoding='utf-8',newline='\r\n').write(json.dumps(out,indent=2)+'\n'); print('\n'.join(rust))
