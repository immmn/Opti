# pack.py <тека знімків> — сторінки програми без панелі для макета: PNG у img/*.webp
import sys, os, glob; from PIL import Image
from concurrent.futures import ThreadPoolExecutor
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'img')
def one(f): Image.open(f).convert('RGB').save(f'{out}/{os.path.basename(f)[:-4]}.webp', quality=84, method=5)
fs = [f for f in glob.glob(sys.argv[1]+'/*.png') if '_dark' in f or '_light' in f]; list(ThreadPoolExecutor(8).map(one, fs)); print(len(fs))
