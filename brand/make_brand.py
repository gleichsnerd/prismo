"""Write Prismo's logo files: the Wish mark, the wordmark and lockups, as SVG."""
import os
OUT = os.path.dirname(os.path.abspath(__file__))
INK_DARK, INK_LIGHT = '#eef0f6', '#14151b'
CREAM = '#fff4e6'

def grad(id_):
    return (f'<linearGradient id="{id_}" x1="0" y1="0" x2="1" y2="1">'
            '<stop offset="0" stop-color="#a7d8ff"/><stop offset=".5" stop-color="#cdb4ff"/><stop offset="1" stop-color="#ffb3d1"/>'
            '</linearGradient>')

def sparkle(cx, cy, r, fill):
    k = 0.18
    return (f'<path d="M{cx} {cy-r} Q{cx+r*k:.2f} {cy-r*k:.2f} {cx+r} {cy} Q{cx+r*k:.2f} {cy+r*k:.2f} {cx} {cy+r} '
            f'Q{cx-r*k:.2f} {cy+r*k:.2f} {cx-r} {cy} Q{cx-r*k:.2f} {cy-r*k:.2f} {cx} {cy-r} Z" fill="{fill}"/>')

def mark(fill, spark, dx=0, dy=0):
    """The Wish mark in a 100 x 100 box: a soft prism with two sparkles at its tip."""
    g = f'<g transform="translate({dx} {dy})">'
    g += f'<polygon points="46 30 78 84 14 84" fill="{fill}" stroke="{fill}" stroke-width="16" stroke-linejoin="round"/>'
    g += sparkle(74, 22, 14, spark) + sparkle(88, 44, 6, spark)
    return g + '</g>'

def wordmark(ink, dot, dx=0, dy=0):
    """prismo in soft, round strokes, on a 266 x 90 box (baseline 60); the i's dot is a sparkle."""
    s = f'stroke="{ink}" stroke-width="9" stroke-linecap="round" stroke-linejoin="round" fill="none"'
    p = [
        f'<path d="M10 26 L10 80" {s}/><circle cx="28" cy="42" r="18" {s}/>',                       # p
        f'<path d="M62 60 L62 42 Q62 25 82 25" {s}/>',                                                 # r
        f'<path d="M96 32 L96 60" {s}/>',                                                              # i
        f'<path d="M139 30 C133 23 113 22 112 33 C111 44 140 39 140 50 C140 62 115 63 110 55" {s}/>', # s
        f'<path d="M154 60 L154 40 Q154 24 167 24 Q180 24 180 40 L180 60 M180 40 Q180 24 193 24 Q206 24 206 40 L206 60" {s}/>',  # m
        f'<circle cx="238" cy="42" r="18" {s}/>',                                                     # o
    ]
    return f'<g transform="translate({dx} {dy})">' + ''.join(p) + sparkle(96, 13, 8, dot) + '</g>'

def svg(w, h, body, defs='', title='Prismo'):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="{title}">'
            f'<title>{title}</title><defs>{defs}</defs>{body}</svg>\n')

files = {}
files['prismo-mark.svg'] = svg(100, 100, mark('url(#g)', CREAM), grad('g'), 'Prismo')
files['prismo-mark-on-light.svg'] = svg(100, 100, mark('url(#g)', '#9b7bff'), grad('g'), 'Prismo')
files['prismo-mark-mono.svg'] = svg(100, 100, mark('currentColor', 'currentColor'), '', 'Prismo').replace('<svg ', '<svg style="color:#14151b" ', 1)
# lockups: mark 100 tall, wordmark scaled to sit on the mark's base
def lockup(ink, spark, dot):
    body = mark('url(#g)', spark) + f'<g transform="translate(112 6) scale(1.02)">{wordmark(ink, dot)}</g>'
    return svg(390, 100, body, grad('g'), 'Prismo')
files['prismo-lockup-dark.svg'] = lockup(INK_DARK, CREAM, 'url(#g)')
files['prismo-lockup-light.svg'] = lockup(INK_LIGHT, '#9b7bff', 'url(#g)')
files['prismo-wordmark-dark.svg'] = svg(266, 90, wordmark(INK_DARK, 'url(#g)'), grad('g'), 'Prismo')
files['prismo-wordmark-light.svg'] = svg(266, 90, wordmark(INK_LIGHT, 'url(#g)'), grad('g'), 'Prismo')
# app icon: the mark on a deep rounded square
files['prismo-app-icon.svg'] = svg(1024, 1024,
    '<rect width="1024" height="1024" rx="230" fill="url(#bg)"/>'
    '<g transform="translate(152 172) scale(7.2)">' + mark('url(#g)', CREAM) + '</g>',
    grad('g') + '<linearGradient id="bg" x1="0" y1="0" x2="0.6" y2="1"><stop offset="0" stop-color="#231b3d"/><stop offset="1" stop-color="#06070a"/></linearGradient>',
    'Prismo')
if __name__ == '__main__':
    for name, text in files.items():
        open(os.path.join(OUT, name), 'w').write(text)
    print('\n'.join(files))
