# Що в ноутбуці лежить ближче за деталі на місці: край корпусу, дріт антени, стійки, верх гнізд.
import numpy as np
from PIL import Image, ImageFilter
def over(d, meta, n):
    # Прозорість такого шматка для деталі n, на картинці корпусу
    read = lambda f: np.asarray(Image.open(f'{d}/{f}.png').convert('RGBA'), float)[..., 3]/255
    g = read('_over'); part = np.zeros(g.shape); p = read(f'_only_{n}'); a, b = (int(meta[f'_only_{n}'][i]-meta['lap'][i]) for i in (0, 1)); part[b:b+p.shape[0], a:a+p.shape[1]] = p
    # Справжнє перекриття — там, де деталь є вся; край шматка беремо на дві точки ширше
    core = Image.fromarray(((part > .98) & (g > .9)).astype('uint8')*255).filter(ImageFilter.MinFilter(3)).filter(ImageFilter.MaxFilter(7)); return g*(np.asarray(core) > 0)*(part > 0)
